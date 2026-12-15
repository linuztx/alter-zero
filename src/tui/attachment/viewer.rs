//! The terminal end of a live session (`docs/agents/agent-center.md`).
//! No local draft, file reader, gate or backend for the joined chat.

use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use alter_zero::session::SessionSummary;
use alter_zero::stream::CancelToken;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use tokio::sync::mpsc;

use super::{Input, Job, Notice, Press, Session, Size, Snapshot, Stamp, socket, wire};

impl Size {
    fn new(area: Rect, font: Option<alter_zero::images::FontSize>) -> Self {
        Self {
            width: area.width.clamp(1, 320),
            height: area.height.clamp(1, 160),
            font,
        }
    }
}

/// One outstanding batch. Keep its text alive until the writer tells us
/// exactly how much it consumed; the socket job shares it by reference.
#[derive(Default)]
struct Keyboard {
    stamp: Option<Stamp>,
    receipt: u64,
    pending: VecDeque<Press>,
    pending_paste_bytes: usize,
    flight: Option<Arc<Input>>,
    // Insert any unapplied prefix before text retired while awaiting its
    // receipt. None for a prompt, menu, pager, shell or previous chat.
    recover_at: Option<usize>,
    held: String,
    // Don't let an Enter immediately behind a refused paste send the
    // previous, incomplete draft. A new edit releases the guard.
    refused: bool,
}

const PASTE_BUDGET: usize = 2 * wire::MAX_PASTE;
const MAX_EVENTS: usize = 2048;
const BATCH: usize = 128;
// Each queued key may become one UTF-8 character on a conflict.
const MAX_HELD: usize = PASTE_BUDGET + 4 * (MAX_EVENTS + BATCH);

impl Keyboard {
    fn composer(stamp: &Stamp, overlay: bool) -> bool {
        !overlay && stamp.gate.is_none() && stamp.menu.is_none() && !stamp.shell
    }

    fn acknowledge(
        &mut self,
        stamp: Stamp,
        receipt: u64,
        accepted: bool,
        applied: usize,
        overlay: bool,
    ) -> bool {
        let replied = self.receipt != receipt;
        self.receipt = receipt;
        let Some(before) = self.stamp.replace(stamp) else {
            return false;
        };
        let now = self.stamp.as_ref().unwrap();
        let changed_chat = before.history != now.history || before.agent != now.agent;
        if changed_chat {
            self.held = String::new();
            self.recover_at = None;
        }
        let same_page = before.same_page(now);
        if !same_page || before.shell != now.shell {
            self.refused = false;
        }
        let prior = self.held.len();
        // The writer may have applied some (or all) of this batch before
        // someone else edited. Only a receipt can retire its prefix.
        if replied
            && let (Some(batch), Some(at)) = (self.flight.take(), self.recover_at.take())
            && let Input::Act(_, presses) = batch.as_ref()
            && applied < presses.len()
        {
            let later = self.held.split_off(at);
            Self::save(&mut self.held, presses.iter().skip(applied));
            self.held.push_str(&later);
        }
        // Retire queued input against the screen it came from immediately.
        // Otherwise a key typed into an intervening prompt can be mistaken
        // for part of the previous draft when its receipt arrives.
        let interrupted = if replied {
            !accepted || !same_page
        } else {
            &before != now
        };
        let editable = Self::composer(now, overlay);
        if interrupted {
            if !changed_chat && Self::composer(&before, overlay) {
                Self::save(&mut self.held, self.pending.iter());
            }
            self.clear_pending();
        }
        editable
            && !self.held.is_empty()
            && (prior != self.held.len() || !Self::composer(&before, false))
    }

    /// Keep literal text only. Never replay Enter, tab, shortcuts or an
    /// answer. Recovery is an explicit paste, not a synthetic key sequence.
    fn save<'a>(held: &mut String, presses: impl Iterator<Item = &'a Press>) {
        for press in presses {
            match press {
                Press::Paste(s) => held.push_str(s),
                Press::Key(k)
                    if !k
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    if let KeyCode::Char(c) = k.code
                        && !c.is_control()
                    {
                        held.push(c);
                    }
                }
                _ => {}
            }
        }
    }

    fn clear_pending(&mut self) {
        self.pending.clear();
        self.pending_paste_bytes = 0;
    }

    fn queue_paste(&mut self, text: String) {
        self.pending_paste_bytes += text.len();
        self.pending.push_back(Press::Paste(text));
    }

    // A batch is either one paste or keys. No queue walk per keystroke.
    fn paste_bytes(&self) -> usize {
        let mut bytes = self.held.len() + self.pending_paste_bytes;
        if let Some(Input::Act(_, presses)) = self.flight.as_deref()
            && let [Press::Paste(text)] = presses.as_slice()
        {
            bytes += text.len();
        }
        bytes
    }

    /// Check both limits before copying a bracketed paste from the event.
    fn enqueue(&mut self, event: &Event, overlay: bool) -> Result<(), Notice> {
        let Some(stamp) = &self.stamp else {
            return Ok(());
        };
        match event {
            Event::Key(k) if k.kind == KeyEventKind::Press => {
                if k.code == KeyCode::Char('y') && k.modifiers == KeyModifiers::CONTROL {
                    if !Self::composer(stamp, overlay)
                        || self.held.is_empty()
                        || self.flight.is_some()
                        || !self.pending.is_empty()
                    {
                        return Ok(());
                    }
                    // Each paste must still fit the wire after recovery.
                    let mut text = std::mem::take(&mut self.held);
                    while text.len() > wire::MAX_PASTE {
                        let rest = text.split_off(text.floor_char_boundary(wire::MAX_PASTE));
                        self.queue_paste(text);
                        text = rest;
                    }
                    self.queue_paste(text);
                    self.refused = false;
                    return Ok(());
                }
                if self.refused && matches!(k.code, KeyCode::Enter | KeyCode::Tab) {
                    return Ok(());
                }
                if self.pending.len() >= MAX_EVENTS
                    || (Self::composer(stamp, overlay)
                        && matches!(k.code, KeyCode::Char(_))
                        && !k
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        && self.paste_bytes() + 4 * (self.pending.len() + BATCH + 1) > MAX_HELD)
                {
                    return Err(Notice::Full);
                }
                self.pending.push_back(Press::Key(*k));
            }
            Event::Paste(text) => {
                if text.len() > wire::MAX_PASTE {
                    return Err(Notice::PasteLimit);
                }
                if self.pending.len() >= MAX_EVENTS
                    || self.paste_bytes() + text.len() > PASTE_BUDGET
                {
                    return Err(Notice::Full);
                }
                self.queue_paste(text.clone());
            }
            _ => return Ok(()),
        };
        self.refused = false;
        Ok(())
    }

    fn flush(&mut self, tx: &mpsc::Sender<Arc<Input>>, overlay: bool) {
        let Some(stamp) = &self.stamp else { return };
        if self.flight.is_some() || self.pending.is_empty() {
            return;
        }
        let Ok(slot) = tx.try_reserve() else { return };
        // One atomic paste or up to 128 ordered keys.
        let count = self
            .pending
            .iter()
            .take(BATCH)
            .take_while(|p| matches!(p, Press::Key(_)))
            .count()
            .max(1);
        if let Some(Press::Paste(text)) = self.pending.front() {
            self.pending_paste_bytes -= text.len();
        }
        let batch = Arc::new(Input::Act(
            stamp.clone(),
            self.pending.drain(..count).collect(),
        ));
        self.recover_at = Self::composer(stamp, overlay).then_some(self.held.len());
        self.flight = Some(batch.clone());
        slot.send(batch);
    }
}

pub(super) struct Viewer {
    job: Job,
    input: mpsc::Sender<Arc<Input>>,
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
            applied,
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
                viewer.keyboard.clear_pending();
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
        if viewer
            .keyboard
            .acknowledge(stamp, receipt, accepted, applied, viewer.overlay)
        {
            let _ = viewer.input.try_send(Arc::new(Input::Notice(Notice::Held)));
        }
        viewer.keyboard.flush(&viewer.input, viewer.overlay);
        Ok(())
    }

    pub(in crate::tui) fn attachment_input(&mut self, event: &Event) -> io::Result<bool> {
        let Some(viewer) = &mut self.attachments.viewer else {
            return Ok(false);
        };
        match event {
            Event::Resize(w, h) => {
                let size = Size::new(Rect::new(0, 0, *w, *h), self.term.image_capability().1);
                if viewer.size != size {
                    if viewer
                        .input
                        .try_send(Arc::new(Input::Resize(size)))
                        .is_err()
                    {
                        self.leave_viewer()?;
                    } else {
                        viewer.size = size;
                        viewer.resizing = true;
                    }
                }
                return Ok(false);
            }
            Event::Key(key)
                if key.kind == KeyEventKind::Press
                    && ((key.code == KeyCode::Char('g')
                        && key.modifiers == KeyModifiers::CONTROL)
                        || (viewer.keyboard.stamp.is_none()
                            && matches!(key.code, KeyCode::Left | KeyCode::Esc))) =>
            {
                self.leave_viewer()?;
                return Ok(true);
            }
            _ => {}
        }
        if let Err(notice) = viewer.keyboard.enqueue(event, viewer.overlay) {
            if !viewer.keyboard.refused {
                let _ = viewer.input.try_send(Arc::new(Input::Notice(notice)));
            }
            viewer.keyboard.refused = true;
        } else if !viewer.resizing {
            viewer.keyboard.flush(&viewer.input, viewer.overlay);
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
    use ratatui::crossterm::event::KeyEvent;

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
    fn a_stalled_writer_cannot_accumulate_a_gigabyte_of_pastes() {
        let mut keyboard = Keyboard::default();
        let (tx, _rx) = mpsc::channel(2);
        keyboard.acknowledge(
            Stamp::current(&alter_zero::app::App::new(), 1),
            0,
            false,
            0,
            false,
        );
        let paste = Event::Paste("x".repeat(wire::MAX_PASTE));
        for i in 0..4 {
            assert_eq!(keyboard.enqueue(&paste, false).is_ok(), i < 2);
            keyboard.flush(&tx, false);
        }
        assert_eq!(
            keyboard.pending.len(),
            1,
            "two MiB including the in-flight paste"
        );
        assert!(
            keyboard
                .enqueue(
                    &Event::Key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)),
                    false
                )
                .is_ok()
        );
    }

    #[test]
    fn a_rejected_paste_and_queued_text_are_recoverable_but_enter_is_not() {
        let mut keyboard = Keyboard::default();
        let (tx, mut rx) = mpsc::channel(2);
        let app = alter_zero::app::App::new();
        keyboard.acknowledge(Stamp::current(&app, 1), 0, false, 0, false);
        keyboard.queue_paste("Review".into());
        keyboard.flush(&tx, false);
        rx.try_recv().unwrap();
        keyboard.pending.push_back(key(KeyCode::Char('!')));
        keyboard.pending.push_back(key(KeyCode::Enter));
        // An unsolicited end-of-turn frame can precede the rejection.
        keyboard.acknowledge(Stamp::current(&app, 2), 0, false, 0, false);
        keyboard.acknowledge(Stamp::current(&app, 2), 1, false, 0, false);
        keyboard.flush(&tx, false);
        assert!(rx.try_recv().is_err(), "no automatic replay");
        // Recovery must be literal text against the new stamp, not keys.
        assert!(
            keyboard
                .enqueue(
                    &Event::Key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL)),
                    false
                )
                .is_ok()
        );
        keyboard.flush(&tx, false);
        let batch = rx.try_recv().unwrap();
        let Input::Act(seen, edits) = batch.as_ref() else {
            panic!()
        };
        assert_eq!(seen.turn, 2);
        assert!(
            matches!(edits.as_slice(), [Press::Paste(text)] if text == "Review!"),
            "lost rejected text or replayed an action"
        );
    }

    #[test]
    fn an_intervening_prompt_cannot_turn_an_answer_into_draft_text() {
        let mut keyboard = Keyboard::default();
        let (tx, _rx) = mpsc::channel(2);
        let chat = Stamp::current(&alter_zero::app::App::new(), 1);
        keyboard.acknowledge(chat.clone(), 0, false, 0, false);
        keyboard.queue_paste("Draft".into());
        keyboard.flush(&tx, false);
        keyboard.acknowledge(permission(0), 0, false, 0, false);
        let answer = Event::Key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
        let _ = keyboard.enqueue(&answer, false);
        keyboard.acknowledge(permission(0), 1, false, 0, false);
        keyboard.acknowledge(chat, 1, false, 0, false);
        assert_eq!(keyboard.held, "Draft");
    }

    #[test]
    fn a_receipt_recovers_only_the_unapplied_suffix_until_a_clear() {
        let mut keyboard = Keyboard::default();
        let (tx, _rx) = mpsc::channel(2);
        let mut stamp = Stamp::current(&alter_zero::app::App::new(), 1);
        keyboard.acknowledge(stamp.clone(), 0, false, 0, false);
        keyboard.pending.extend([
            key(KeyCode::Char('a')),
            key(KeyCode::Char('b')),
            key(KeyCode::Enter),
        ]);
        keyboard.flush(&tx, false);
        keyboard.queue_paste("c".into());
        stamp.draft += 1;
        assert!(keyboard.acknowledge(stamp.clone(), 1, false, 1, false));
        assert_eq!(keyboard.held, "bc");
        keyboard.queue_paste("not twice".into());
        keyboard.flush(&tx, false);
        stamp.draft += 2;
        assert!(!keyboard.acknowledge(stamp.clone(), 2, false, 1, false));
        assert_eq!(keyboard.held, "bc", "accepted then superseded");
        stamp.history += 1;
        keyboard.acknowledge(stamp, 2, false, 1, false);
        assert!(keyboard.held.is_empty());
    }

    #[test]
    fn repeated_conflicts_cannot_grow_held_text_without_limit() {
        let mut keyboard = Keyboard {
            held: "x".repeat(PASTE_BUDGET),
            ..Keyboard::default()
        };
        let (tx, _rx) = mpsc::channel(2);
        let mut stamp = Stamp::current(&alter_zero::app::App::new(), 1);
        keyboard.acknowledge(stamp.clone(), 0, false, 0, false);
        let note = Event::Key(KeyEvent::new(KeyCode::Char('📝'), KeyModifiers::NONE));
        // Fill the paste budget, then recover all the queued keys. Never
        // accept a key only to silently lose it during recovery.
        for _ in 0..MAX_EVENTS {
            assert!(keyboard.enqueue(&note, false).is_ok());
        }
        keyboard.flush(&tx, false);
        for _ in 0..BATCH {
            assert!(keyboard.enqueue(&note, false).is_ok());
        }
        stamp.draft += 1;
        keyboard.acknowledge(stamp.clone(), 1, false, 0, false);
        assert_eq!(keyboard.held.len(), MAX_HELD);
        assert!(matches!(keyboard.enqueue(&note, false), Err(Notice::Full)));
        let restore = Event::Key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
        assert!(keyboard.enqueue(&restore, false).is_ok());
        assert!(keyboard.held.is_empty());
        assert!(
            keyboard
                .pending
                .iter()
                .all(|p| matches!(p, Press::Paste(text) if text.len() <= wire::MAX_PASTE))
        );
        assert_eq!(keyboard.paste_bytes(), MAX_HELD);
        // Re-rejecting a multi-part recovery must not open a second
        // allowance for typed text behind those chunks.
        keyboard.flush(&tx, false);
        assert!(matches!(keyboard.enqueue(&note, false), Err(Notice::Full)));
        stamp.draft += 1;
        keyboard.acknowledge(stamp, 2, false, 0, false);
        assert_eq!(keyboard.held.len(), MAX_HELD);
    }

    #[test]
    fn refusing_a_paste_never_disables_enter_on_a_new_prompt() {
        let mut keyboard = Keyboard::default();
        keyboard.acknowledge(
            Stamp::current(&alter_zero::app::App::new(), 1),
            0,
            false,
            0,
            false,
        );
        keyboard.refused = true;
        let enter = Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(keyboard.enqueue(&enter, false).is_ok());
        assert!(keyboard.pending.is_empty());
        keyboard.acknowledge(permission(0), 0, false, 0, false);
        assert!(keyboard.enqueue(&enter, false).is_ok());
        assert_eq!(keyboard.pending.len(), 1);
    }

    #[test]
    fn an_unsolicited_move_cannot_redirect_the_enter_queued_behind_a_key() {
        let mut keyboard = Keyboard::default();
        let (tx, mut rx) = mpsc::channel(2);
        keyboard.acknowledge(permission(0), 0, false, 0, false);
        keyboard.pending.push_back(key(KeyCode::Down));
        keyboard.flush(&tx, false);
        keyboard.pending.push_back(key(KeyCode::Enter));
        // The other keyboard moved to a different answer BEFORE our Down
        // reached the host. Its repaint does not acknowledge the Down.
        keyboard.acknowledge(permission(2), 0, false, 0, false);
        keyboard.acknowledge(permission(2), 1, false, 0, false);
        keyboard.flush(&tx, false);
        assert!(rx.try_recv().is_ok());
        assert!(
            rx.try_recv().is_err(),
            "replayed Enter on an unseen approval"
        );
    }
}
