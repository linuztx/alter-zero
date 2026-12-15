//! The terminal end of a live session (`docs/agents/agent-center.md`).
//! No local draft, file reader, gate or backend for the joined chat.

use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;

use alter_zero::session::SessionSummary;
use alter_zero::stream::CancelToken;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::layout::Rect;
use tokio::sync::mpsc;

use super::{Input, Job, Press, Session, Size, Snapshot, Stamp, socket, wire};

impl Size {
    fn new(area: Rect, font: Option<alter_zero::images::FontSize>) -> Self {
        Self {
            width: area.width.clamp(1, 320),
            height: area.height.clamp(1, 160),
            font,
        }
    }
}

/// Wait for the first keyboard event's acknowledgement, then send the
/// burst behind it in order. Never carry a burst across an unobserved gate.
#[derive(Default)]
struct Keyboard {
    stamp: Option<Stamp>,
    sent: u64,
    receipt: u64,
    pending: VecDeque<Press>,
}

impl Keyboard {
    fn acknowledge(&mut self, stamp: Stamp, receipt: u64, accepted: bool) {
        // Only our own accepted move can advance a burst to another
        // highlight. A stale/rejected move must also retire its queued Enter.
        let replied = self.receipt != receipt;
        if (replied && !accepted)
            || self.stamp.as_ref().is_some_and(|last| {
                if replied {
                    !last.same_page(&stamp)
                } else {
                    last != &stamp
                }
            })
        {
            self.pending.clear();
        }
        self.stamp = Some(stamp);
        self.receipt = receipt;
    }

    fn flush(&mut self, tx: &mpsc::Sender<Input>) {
        let Some(stamp) = &self.stamp else { return };
        if self.receipt != self.sent || self.pending.is_empty() {
            return;
        }
        let Ok(slot) = tx.try_reserve() else { return };
        // One atomic paste or up to 128 ordered keys.
        let count = self
            .pending
            .iter()
            .take(128)
            .take_while(|p| matches!(p, Press::Key(_)))
            .count()
            .max(1);
        slot.send(Input::Act(
            stamp.clone(),
            self.pending.drain(..count).collect(),
        ));
        self.sent = self.sent.wrapping_add(1);
    }
}

pub(super) struct Viewer {
    job: Job,
    input: mpsc::Sender<Input>,
    size: Size,
    resizing: bool,
    keyboard: Keyboard,
    overlay: bool,
}

impl Session<'_> {
    pub(in crate::tui) fn attach_viewer(&mut self) {
        let Some(row) = self.app.center_session() else {
            return;
        };
        let size = Size::new(self.term.screen(), self.term.image_capability().1);
        let (input, rx) = mpsc::channel(8);
        let job = wire::attach(
            row.path.clone(),
            row.id.clone(),
            size,
            rx,
            self.session_read_tx.clone(),
        );
        self.attachments.viewer = Some(Viewer {
            job,
            input,
            size,
            resizing: false,
            keyboard: Keyboard::default(),
            overlay: true,
        });
    }

    pub(in crate::tui) fn watch_offers(&mut self, mut offers: Vec<(PathBuf, String)>) {
        offers.retain(|(_, id)| !self.app.has_live_chat(id));
        self.attachments.inventory =
            (!offers.is_empty()).then(|| wire::subscribe(offers, self.session_read_tx.clone()));
    }

    fn leave_viewer(&mut self) -> io::Result<()> {
        if let Some(viewer) = self.attachments.viewer.take()
            && !viewer.overlay
        {
            self.term.enter_overlay()?;
        }
        self.app.return_to_center();
        self.attachments.inventory = None;
        self.refresh_center_inventory();
        self.frame.schedule_input_frame();
        Ok(())
    }

    pub(super) fn receive_screen(
        &mut self,
        token: CancelToken,
        frame: Option<Snapshot>,
    ) -> io::Result<()> {
        let Some(viewer) = self
            .attachments
            .viewer
            .as_mut()
            .filter(|v| v.job.token == token)
        else {
            return Ok(());
        };
        let Some(Snapshot {
            stamp,
            receipt,
            accepted,
            paint,
        }) = frame
        else {
            if viewer.keyboard.stamp.is_some() {
                return self.leave_viewer();
            }
            // Only a failed initial join falls back to the saved transcript.
            self.attachments.viewer = None;
            self.start_follow();
            self.frame.schedule_frame();
            return Ok(());
        };
        // An obsolete frame cannot authorize input. The next frame at our
        // size carries the cumulative receipt, even if there are no keys.
        if paint.size != viewer.size {
            return Ok(());
        }
        let screen = viewer.size.screen();
        let height = paint.region.len().min(usize::from(screen.height)) as u16;
        if height == 0 {
            return self.leave_viewer();
        }
        if viewer.overlay != paint.overlay {
            if paint.overlay {
                self.term.enter_overlay()?;
            } else {
                // q followed by Enter must not act on a menu or prompt
                // that wasn't visible when the user typed it.
                viewer.keyboard.pending.clear();
                self.term.exit_overlay()?;
                // The source's old inline contents are no longer on the
                // primary screen. Rebuild them when it regains focus.
                self.overlay_resized = true;
            }
            viewer.overlay = paint.overlay;
        }
        let pictures = paint.local_pictures();
        let render = |buf: &mut Buffer| {
            for (y, row) in (0..height).zip(paint.region) {
                buf.set_line(0, y, &row.line(&pictures), screen.width);
            }
        };
        if paint.overlay {
            self.term.draw_overlay(|_, buf| render(buf))
        } else {
            let mut region = Buffer::empty(Rect::new(0, 0, screen.width, height));
            render(&mut region);
            let rows = paint
                .rows
                .into_iter()
                .map(|row| row.line(&pictures))
                .collect();
            self.term
                .draw_shared(paint.reset, rows, region, paint.cursor, paint.modal)
        }?;
        viewer.resizing = false;
        viewer.keyboard.acknowledge(stamp, receipt, accepted);
        viewer.keyboard.flush(&viewer.input);
        Ok(())
    }

    pub(in crate::tui) fn attachment_input(&mut self, event: &Event) -> io::Result<bool> {
        let Some(viewer) = &mut self.attachments.viewer else {
            return Ok(false);
        };
        let press = match event {
            Event::Resize(w, h) => {
                let size = Size::new(Rect::new(0, 0, *w, *h), self.term.image_capability().1);
                if viewer.size != size {
                    if viewer.input.try_send(Input::Resize(size)).is_err() {
                        self.leave_viewer()?;
                    } else {
                        viewer.size = size;
                        viewer.resizing = true;
                    }
                }
                return Ok(false);
            }
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                if viewer.keyboard.stamp.is_none()
                    && matches!(key.code, KeyCode::Left | KeyCode::Esc)
                {
                    self.leave_viewer()?;
                    return Ok(true);
                }
                Press::Key(*key)
            }
            Event::Paste(text) if text.len() <= wire::MAX_PASTE => Press::Paste(text.clone()),
            Event::Paste(_) => {
                self.leave_viewer()?;
                return Ok(true);
            }
            _ => return Ok(true),
        };
        if viewer.keyboard.stamp.is_some() {
            if viewer.keyboard.pending.len() >= 2048 {
                self.leave_viewer()?;
                return Ok(true);
            }
            viewer.keyboard.pending.push_back(press);
            if !viewer.resizing {
                viewer.keyboard.flush(&viewer.input);
            }
        }
        Ok(true)
    }
}

/// The scan worker checks names; an actual status needs the checked socket.
pub(in crate::tui) fn offered(rows: &[SessionSummary]) -> Vec<(PathBuf, String)> {
    rows.iter()
        .filter(|row| socket::offered(&row.path))
        .map(|row| (row.path.clone(), row.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::Gate;
    use super::*;
    use ratatui::crossterm::event::{KeyEvent, KeyModifiers};

    fn permission(row: usize) -> Stamp {
        Stamp {
            gate: Some(Gate::Permission {
                id: "gate".into(),
                row,
                amend: false,
            }),
            ..Stamp::current(&alter_zero::app::App::new(), 1)
        }
    }

    fn key(code: KeyCode) -> Press {
        Press::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn an_unsolicited_move_cannot_redirect_the_enter_queued_behind_a_key() {
        let mut keyboard = Keyboard::default();
        let (tx, mut rx) = mpsc::channel(2);
        keyboard.acknowledge(permission(0), 0, false);
        keyboard.pending.push_back(key(KeyCode::Down));
        keyboard.flush(&tx);
        keyboard.pending.push_back(key(KeyCode::Enter));
        // The other keyboard moved to a different answer BEFORE our Down
        // reached the host. Its repaint does not acknowledge the Down.
        keyboard.acknowledge(permission(2), 0, false);
        keyboard.acknowledge(permission(2), 1, false);
        keyboard.flush(&tx);
        assert!(rx.try_recv().is_ok());
        assert!(
            rx.try_recv().is_err(),
            "replayed Enter on an unseen approval"
        );
    }
}
