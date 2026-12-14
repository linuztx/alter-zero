//! Viewer-local scrolling and typing over the saved prefix, separate from
//! both the hosting App and the local one (`docs/agents/agent-center.md`).

use std::collections::VecDeque;
use std::path::PathBuf;

use alter_zero::app::View;
use alter_zero::session::SessionSummary;
use alter_zero::textarea::TextArea;
use alter_zero::ui::{self, MirrorView};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use tokio::sync::mpsc;

use super::{Attachments, Command, Gate, Input, Job, Session, Size, Snapshot, socket, wire};

// Bound before JSON escaping. Reject an oversized paste rather than silently
// dispatching a truncated prompt or letting part of it reach the local chat.
const TEXT_LIMIT: usize = 20 * 1024;
const INPUT_LIMIT: usize = 16;

enum Field {
    Draft,
    Answer,
}

pub(super) struct Viewer {
    pub(super) job: Job,
    input: mpsc::Sender<Input>,
    size: Size,
    frame: Option<Snapshot>,
    draft: TextArea,
    answer: TextArea,
    /// Both ends count successfully queued non-resize commands from zero.
    /// A coalesced snapshot can acknowledge several in one step.
    sent: u64,
    pending: Option<(u64, Field)>,
    choices: VecDeque<Command>,
    notice: Option<&'static str>,
}

impl Viewer {
    pub(super) fn update(&mut self, frame: Snapshot) {
        let Some(previous) = self.frame.replace(frame) else {
            return;
        };
        let frame = self.frame.as_ref().expect("just installed");
        if previous.stamp.epoch != frame.stamp.epoch
            || previous.stamp.turn != frame.stamp.turn
            || previous.stamp.gate.as_ref().map(Gate::page)
                != frame.stamp.gate.as_ref().map(Gate::page)
        {
            self.answer.clear();
            self.choices.clear();
        }
        if previous.receipt == frame.receipt {
            return;
        }
        self.notice = frame.refused.then_some("Not accepted — check the host");
        if frame.refused {
            self.choices.clear();
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|(id, _)| *id == frame.receipt)
            && let Some((_, field)) = self.pending.take()
            && !frame.refused
        {
            match field {
                Field::Draft => self.draft.clear(),
                Field::Answer => self.answer.clear(),
            }
        }
        if frame.receipt == self.sent
            && let Some(command) = self.choices.pop_front()
        {
            self.send(Input::Act(frame.stamp.clone(), command));
        }
    }

    fn field(&mut self) -> Option<&mut TextArea> {
        let frame = self.frame.as_ref()?;
        if !frame.controlling || self.pending.is_some() {
            return None;
        }
        if frame.editing() {
            Some(&mut self.answer)
        } else if frame.stamp.gate.is_none() {
            Some(&mut self.draft)
        } else {
            None
        }
    }

    fn paste(&mut self, text: &str) {
        let Some(field) = self.field() else { return };
        if text.len() > TEXT_LIMIT.saturating_sub(field.text().len()) {
            self.notice = Some("Message too long — send less text");
            return;
        }
        field.insert_str(&text.replace("\r\n", "\n").replace('\r', "\n"));
        self.notice = None;
    }

    fn send(&mut self, input: Input) {
        let submission = match input {
            Input::Act(_, Command::Message(_)) => Some(Field::Draft),
            Input::Act(_, Command::Answer(_)) => Some(Field::Answer),
            _ => None,
        };
        if self.input.try_send(input).is_ok() {
            self.sent = self.sent.wrapping_add(1);
            self.pending = submission.map(|field| (self.sent, field));
        } else {
            self.choices.clear();
            self.notice = Some("Not sent — try again");
        }
    }

    /// False leaves navigation to the existing center preview. In particular
    /// Left and Esc always unwind to the same list, without a host key.
    fn key(&mut self, key: KeyEvent) -> bool {
        let Some(frame) = &self.frame else {
            return false;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if matches!(key.code, KeyCode::Esc | KeyCode::Left)
            || matches!(
                key.code,
                KeyCode::PageUp | KeyCode::PageDown | KeyCode::End | KeyCode::Home
            )
        {
            return false;
        }
        // No later request (including release) may overwrite the send's
        // refusal bit before the matching acknowledgement arrives.
        if self.pending.is_some() {
            return true;
        }
        if ctrl && key.code == KeyCode::Char('t') {
            self.choices.clear();
            self.send(Input::Toggle(frame.stamp.epoch));
            return true;
        }
        if !frame.controlling {
            return !matches!(key.code, KeyCode::Up | KeyCode::Down | KeyCode::Char('f'));
        }
        let command = if frame.stamp.gate.is_some() && !frame.editing() {
            match key.code {
                KeyCode::Up => Command::Up,
                KeyCode::Down => Command::Down,
                KeyCode::Tab | KeyCode::Right => Command::Next,
                KeyCode::BackTab => Command::Previous,
                KeyCode::Enter if key.modifiers.is_empty() => Command::Enter,
                KeyCode::Char(c @ '1'..='9') if key.modifiers.is_empty() => Command::Choose(c),
                _ => return true,
            }
        } else if ctrl && key.code == KeyCode::Char('c') {
            Command::Interrupt
        } else if key.code == KeyCode::Enter && key.modifiers.is_empty() {
            if frame.editing() {
                Command::Answer(self.answer.text().to_string())
            } else if self.draft.text().trim().is_empty() {
                return true;
            } else {
                Command::Message(self.draft.text().to_string())
            }
        } else {
            let Some(field) = self.field() else {
                return true;
            };
            match key.code {
                KeyCode::Char('u') if ctrl => field.clear(),
                KeyCode::Char('b') if ctrl => field.move_left(),
                KeyCode::Char('a') if ctrl => field.move_home(),
                KeyCode::Char('e') if ctrl => field.move_end(),
                KeyCode::Char('j') if ctrl => self.paste("\n"),
                KeyCode::Enter => self.paste("\n"),
                KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                    self.paste(c.encode_utf8(&mut [0; 4]))
                }
                KeyCode::Right => field.move_right(),
                KeyCode::Backspace => field.delete_backward(),
                KeyCode::Delete => field.delete_forward(),
                KeyCode::Up | KeyCode::Down => return false,
                _ => {}
            }
            return true;
        };
        // Dispatch a burst of choices one ACK at a time. Each Enter must
        // identify the row reached by the preceding navigation keys.
        if frame.stamp.gate.is_some() && !frame.editing() && frame.receipt != self.sent {
            if self.choices.len() < INPUT_LIMIT {
                self.choices.push_back(command);
            } else {
                self.notice = Some("Not sent — try again");
            }
        } else {
            self.send(Input::Act(frame.stamp.clone(), command));
        }
        true
    }
}

impl Snapshot {
    fn editing(&self) -> bool {
        matches!(self.stamp.gate, Some(Gate::Ask { editing: true, .. }))
    }
}

impl Attachments {
    pub(in crate::tui) fn mirror(&mut self, width: u16, height: u16) -> Option<MirrorView<'_>> {
        let viewer = self.viewer.as_mut()?;
        let size = Size { width, height };
        if viewer.size != size && viewer.input.try_send(Input::Resize(size)).is_ok() {
            viewer.size = size;
        }
        let frame = viewer.frame.as_ref()?;
        Some(MirrorView {
            lines: &frame.lines,
            controlling: frame.controlling,
            gated: frame.stamp.gate.is_some(),
            editing: frame.editing(),
            draft: if frame.editing() {
                &viewer.answer
            } else {
                &viewer.draft
            },
            status: frame.status,
            notice: viewer.notice,
        })
    }
}

impl Session<'_> {
    pub(in crate::tui) fn attach_viewer(&mut self) {
        let Some(row) = self.app.center_session() else {
            return;
        };
        let screen = self.term.screen();
        let size = Size {
            width: ui::resume_preview_width(screen.width),
            height: screen.height,
        };
        let (input, rx) = mpsc::channel(INPUT_LIMIT);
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
            frame: None,
            draft: TextArea::new(),
            answer: TextArea::new(),
            sent: 0,
            pending: None,
            choices: VecDeque::new(),
            notice: None,
        });
    }

    pub(in crate::tui) fn watch_offers(&mut self, mut offers: Vec<(PathBuf, String)>) {
        offers.retain(|(_, id)| !self.app.has_live_chat(id));
        self.attachments.inventory =
            (!offers.is_empty()).then(|| wire::subscribe(offers, self.session_read_tx.clone()));
    }

    /// Called before normal modal dispatch and the thinking-level shortcut.
    pub(in crate::tui) fn attachment_input(&mut self, event: &Event) -> bool {
        let key = match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => *key,
            Event::Paste(text) => {
                if let Some(viewer) = &mut self.attachments.viewer {
                    viewer.paste(text);
                    self.frame.schedule_frame();
                    return true;
                }
                return self.app.controlled_elsewhere() && self.app.view != View::AgentCenter;
            }
            _ => return false,
        };
        if let Some(viewer) = &mut self.attachments.viewer {
            if viewer.key(key) {
                self.schedule_for_key(&key);
                return true;
            }
        } else if self.app.controlled_elsewhere()
            && key.code == KeyCode::Char('t')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && let Some(host) = &mut self.attachments.host
            && let Some(controller) = host.lease.controller
        {
            host.lease.depart(controller);
            self.app.set_controlled_elsewhere(false);
            self.frame.schedule_input_frame();
            return true;
        }
        false
    }
}

/// On the inventory worker: don't start a task or open a connection for
/// every saved chat. A socket name is only a candidate, never a status.
pub(in crate::tui) fn offered(rows: &[SessionSummary]) -> Vec<(PathBuf, String)> {
    rows.iter()
        .filter(|row| socket::offered(&row.path))
        .map(|row| (row.path.clone(), row.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::attachment::{ChatStatus, Stamp};

    fn snapshot(receipt: u64, refused: bool) -> Snapshot {
        Snapshot {
            status: ChatStatus::Working,
            controlling: true,
            stamp: Stamp {
                epoch: 1,
                turn: 1,
                gate: None,
            },
            lines: vec![],
            receipt,
            refused,
        }
    }

    fn setup() -> (Viewer, mpsc::Receiver<Input>) {
        let size = Size {
            width: 80,
            height: 24,
        };
        let (input, rx) = mpsc::channel(INPUT_LIMIT);
        let (tx, _events) = mpsc::unbounded_channel();
        let (_unused, empty) = mpsc::channel(1);
        let viewer = Viewer {
            job: wire::attach(PathBuf::new(), String::new(), size, empty, tx),
            input,
            size,
            frame: Some(snapshot(0, false)),
            draft: TextArea::from_text("retry this"),
            answer: TextArea::new(),
            sent: 0,
            pending: None,
            choices: VecDeque::new(),
            notice: None,
        };
        (viewer, rx)
    }

    #[tokio::test]
    async fn a_newline_or_modified_shortcut_never_confirms_an_approval() {
        let (mut viewer, mut rx) = setup();
        let mut frame = snapshot(0, false);
        frame.stamp.gate = Some(Gate::Permission {
            id: "write".into(),
            row: 0,
        });
        viewer.update(frame);
        for modifier in [
            KeyModifiers::ALT,
            KeyModifiers::SHIFT,
            KeyModifiers::CONTROL,
        ] {
            for code in [KeyCode::Enter, KeyCode::Char('1')] {
                assert!(viewer.key(KeyEvent::new(code, modifier)));
                assert!(rx.try_recv().is_err(), "{modifier:?} + {code:?}");
            }
        }
        assert!(viewer.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
        assert!(matches!(rx.try_recv(), Ok(Input::Act(_, Command::Enter))));
    }

    #[tokio::test]
    async fn a_burst_of_gate_keys_waits_for_navigation_and_never_crosses_a_gate() {
        let (mut viewer, mut rx) = setup();
        let gate = |id: &str, receipt| {
            let mut frame = snapshot(receipt, false);
            frame.stamp.gate = Some(Gate::Permission {
                id: id.into(),
                row: receipt as usize,
            });
            frame
        };
        viewer.update(gate("first", 0));
        for code in [KeyCode::Down, KeyCode::Down, KeyCode::Enter] {
            viewer.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
        assert!(matches!(rx.try_recv(), Ok(Input::Act(_, Command::Down))));
        assert!(
            rx.try_recv().is_err(),
            "wait for the acknowledgment before dispatching another choice"
        );
        viewer.update(gate("first", 1));
        assert!(matches!(rx.try_recv(), Ok(Input::Act(_, Command::Down))));
        viewer.update(gate("second", 2));
        assert!(
            rx.try_recv().is_err(),
            "Enter must never apply to a second gate"
        );
    }

    #[tokio::test]
    async fn a_delayed_interrupt_receipt_never_discards_a_refused_message() {
        let (mut viewer, _rx) = setup();
        viewer.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        viewer.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        viewer.update(snapshot(1, false));
        assert_eq!(viewer.draft.text(), "retry this");
        viewer.update(snapshot(2, true));
        assert_eq!(viewer.draft.text(), "retry this");
        assert!(viewer.pending.is_none());
        viewer.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        viewer.update(snapshot(3, false));
        assert!(viewer.draft.is_empty());
    }
}
