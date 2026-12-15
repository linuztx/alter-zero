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
    // While guarded, count presses queued *before* the last refusal,
    // including the flight. None of their receipts can release the guard.
    refused: Option<usize>,
    // A search, menu or tool prompt has its own input while it covers a
    // refused draft. Editing that field cannot authorize the draft below.
    covered_refusal: bool,
}

const PASTE_BUDGET: usize = 2 * wire::MAX_PASTE;
const MAX_EVENTS: usize = 2048;
const BATCH: usize = 128;
// Each queued key may become one UTF-8 character on a conflict.
const MAX_HELD: usize = PASTE_BUDGET + 4 * (MAX_EVENTS + BATCH);

impl Keyboard {
    fn composer(stamp: &Stamp, overlay: bool) -> bool {
        !overlay && stamp.draft_visible() && !stamp.shell
    }

    fn flight_len(&self) -> usize {
        match self.flight.as_deref() {
            Some(Input::Act(_, keys)) => keys.len(),
            _ => 0,
        }
    }

    fn refuse(&mut self) {
        self.refused = Some(self.flight_len() + self.pending.len());
    }

    fn acknowledge(
        &mut self,
        stamp: Stamp,
        receipt: u64,
        accepted: bool,
        applied: usize,
        last_edit: usize,
        overlay: bool,
    ) -> bool {
        let replied = self.receipt != receipt;
        let retired = self.flight_len();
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
        // Pending keys belong to `before`: a receipt for an older screen
        // must neither discard the new keys nor retarget their selection.
        let own_burst = match self.flight.as_deref() {
            Some(Input::Act(seen, presses)) if seen == &before => Some(presses),
            _ => None,
        };
        let same_page = before.same_page(now);
        if changed_chat || before.turn != now.turn {
            self.refused = None;
            self.covered_refusal = false;
        } else if !same_page {
            // A new prompt must take Enter immediately. Keep the refusal,
            // not keys or answers, on the draft (including a shell draft).
            if before.draft_visible() {
                self.covered_refusal = self.refused.is_some();
            }
            self.refused = None;
            if now.draft_visible() && std::mem::take(&mut self.covered_refusal) {
                // Only Enter accepting a match replaces the draft. Esc,
                // Ctrl+C and Ctrl+O restore it, even after a query edit.
                let last = own_burst.and_then(|keys| keys.get(..applied)?.last());
                let recalled = replied
                    && accepted
                    && before.is_history_search()
                    && matches!(last, Some(Press::Key(key)) if key.code == KeyCode::Enter);
                if !recalled {
                    // An outstanding receipt still belongs to the old field.
                    self.refused = Some(if replied { 0 } else { retired });
                }
            }
        } else if replied && let Some(earlier) = self.refused {
            self.refused = if accepted && last_edit > earlier {
                None
            } else {
                Some(earlier.saturating_sub(retired))
            };
        }
        let own_burst = own_burst.is_some();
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
        // Only this burst's own accepted prefix can move its highlight.
        let interrupted = if replied && own_burst {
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
        if let Some(earlier) = self.refused {
            self.refused = Some(earlier.min(self.flight_len()));
        }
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
                    return Ok(());
                }
                if !overlay
                    && self
                        .refused
                        .is_some_and(|n| n == self.pending.len() + self.flight_len())
                    && matches!(k.code, KeyCode::Enter | KeyCode::Tab)
                {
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
                if !text.is_empty() && !overlay {
                    self.queue_paste(text.clone());
                }
            }
            _ => return Ok(()),
        };
        Ok(())
    }

    fn flush(&mut self, tx: &mpsc::Sender<Arc<Input>>, overlay: bool) {
        let Some(stamp) = &self.stamp else { return };
        if self.flight.is_some() || self.pending.is_empty() {
            return;
        }
        // A quick edit + Enter must work, but a quick Left + Enter must
        // not. Split before the submission and wait for the edit receipt.
        // Tab navigates Ctrl+D; the writer stops a pager batch on close.
        let submits = |press: &Press| {
            !overlay
                && matches!(press, Press::Key(k) if matches!(k.code, KeyCode::Enter | KeyCode::Tab))
        };
        if let Some(earlier) = &mut self.refused {
            while self.pending.front().is_some_and(submits) {
                self.pending.pop_front();
                *earlier = earlier.saturating_sub(1);
            }
            if self.pending.is_empty() {
                return;
            }
        }
        let Ok(slot) = tx.try_reserve() else { return };
        // One atomic paste or up to 128 ordered keys.
        let count = self
            .pending
            .iter()
            .take(BATCH)
            .take_while(|p| matches!(p, Press::Key(_)) && (self.refused.is_none() || !submits(p)))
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
    shown: Option<String>,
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
            shown: None,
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
            last_edit,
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
        // A published frame can be discarded or never reach this terminal.
        // Acknowledge only after the draw succeeded, ahead of any answer.
        // If the queue is full, its pending inputs will cause another frame.
        if paint.modal
            && !paint.overlay
            && let Some(super::Gate::Permission { id, .. }) = &stamp.gate
            && viewer.shown.as_ref() != Some(id)
            && let Ok(slot) = viewer.input.try_reserve()
        {
            slot.send(Arc::new(Input::Shown(id.clone())));
            viewer.shown = Some(id.clone());
        }
        viewer.resizing = false;
        if viewer
            .keyboard
            .acknowledge(stamp, receipt, accepted, applied, last_edit, viewer.overlay)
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
            if viewer.keyboard.refused.is_none() {
                let _ = viewer.input.try_send(Arc::new(Input::Notice(notice)));
            }
            viewer.keyboard.refuse();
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
        keyboard.acknowledge(Stamp::current(&app, 1), 0, false, 0, 0, false);
        keyboard.queue_paste("Review".into());
        keyboard.flush(&tx, false);
        rx.try_recv().unwrap();
        keyboard.pending.push_back(key(KeyCode::Char('!')));
        keyboard.pending.push_back(key(KeyCode::Enter));
        // An unsolicited end-of-turn frame can precede the rejection.
        keyboard.acknowledge(Stamp::current(&app, 2), 0, false, 0, 0, false);
        keyboard.acknowledge(Stamp::current(&app, 2), 1, false, 0, 0, false);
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
        keyboard.acknowledge(chat.clone(), 0, false, 0, 0, false);
        keyboard.queue_paste("Draft".into());
        keyboard.flush(&tx, false);
        keyboard.acknowledge(permission(0), 0, false, 0, 0, false);
        let answer = Event::Key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
        let _ = keyboard.enqueue(&answer, false);
        keyboard.acknowledge(permission(0), 1, false, 0, 0, false);
        keyboard.acknowledge(chat, 1, false, 0, 0, false);
        assert_eq!(keyboard.held, "Draft");
    }

    #[test]
    fn a_rejected_draft_cannot_swallow_an_answer_to_a_newly_painted_prompt() {
        for changed in [false, true] {
            let mut keyboard = Keyboard::default();
            let (tx, mut rx) = mpsc::channel(2);
            let chat = Stamp::current(&alter_zero::app::App::new(), 1);
            keyboard.acknowledge(chat, 0, false, 0, 0, false);
            keyboard.queue_paste("Draft".into());
            keyboard.flush(&tx, false);
            rx.try_recv().unwrap();
            keyboard.acknowledge(permission(0), 0, false, 0, 0, false);
            let answer = Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            assert!(keyboard.enqueue(&answer, false).is_ok());
            keyboard.flush(&tx, false);
            assert!(rx.try_recv().is_err());
            keyboard.acknowledge(permission(usize::from(changed)), 1, false, 0, 0, false);
            keyboard.flush(&tx, false);
            assert_eq!(keyboard.held, "Draft");
            if changed {
                assert!(
                    rx.try_recv().is_err(),
                    "Enter followed another keyboard's move"
                );
            } else {
                let batch = rx.try_recv().expect("answer to the same prompt was lost");
                assert!(matches!(batch.as_ref(), Input::Act(seen, presses)
                    if seen == &permission(0) && matches!(presses.as_slice(), [Press::Key(k)] if k.code == KeyCode::Enter)));
            }
        }
    }

    #[test]
    fn a_receipt_recovers_only_the_unapplied_suffix_until_a_clear() {
        let mut keyboard = Keyboard::default();
        let (tx, _rx) = mpsc::channel(2);
        let mut stamp = Stamp::current(&alter_zero::app::App::new(), 1);
        keyboard.acknowledge(stamp.clone(), 0, false, 0, 0, false);
        keyboard.pending.extend([
            key(KeyCode::Char('a')),
            key(KeyCode::Char('b')),
            key(KeyCode::Enter),
        ]);
        keyboard.flush(&tx, false);
        keyboard.queue_paste("c".into());
        stamp.draft += 1;
        assert!(keyboard.acknowledge(stamp.clone(), 1, false, 1, 0, false));
        assert_eq!(keyboard.held, "bc");
        keyboard.queue_paste("not twice".into());
        keyboard.flush(&tx, false);
        stamp.draft += 2;
        assert!(!keyboard.acknowledge(stamp.clone(), 2, false, 1, 0, false));
        assert_eq!(keyboard.held, "bc", "accepted then superseded");
        stamp.history += 1;
        keyboard.acknowledge(stamp, 2, false, 1, 0, false);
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
        keyboard.acknowledge(stamp.clone(), 0, false, 0, 0, false);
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
        keyboard.acknowledge(stamp.clone(), 1, false, 0, 0, false);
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
        keyboard.acknowledge(stamp, 2, false, 0, 0, false);
        assert_eq!(keyboard.held.len(), MAX_HELD);
    }

    #[test]
    fn navigation_cannot_release_a_refused_paste_even_after_the_writer_repaints() {
        let mut keyboard = Keyboard::default();
        let (tx, mut rx) = mpsc::channel(2);
        let mut app = alter_zero::app::App::new();
        app.on_paste("draft");
        keyboard.acknowledge(Stamp::current(&app, 1), 0, false, 0, 0, false);
        keyboard.refuse();
        for code in [KeyCode::Left, KeyCode::Enter, KeyCode::Tab] {
            assert!(
                keyboard
                    .enqueue(&Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), false)
                    .is_ok()
            );
        }
        keyboard.flush(&tx, false);
        let sent = rx.try_recv().unwrap();
        assert!(
            matches!(sent.as_ref(), Input::Act(_, presses) if presses.len() == 1),
            "navigation submitted the partial draft"
        );
        app.input.move_left();
        keyboard.acknowledge(Stamp::current(&app, 1), 1, true, 1, 0, false);
        keyboard.flush(&tx, false);
        assert!(
            rx.try_recv().is_err(),
            "cursor receipt released a queued submission"
        );
        assert!(
            keyboard
                .enqueue(&Event::Paste(" retry".into()), false)
                .is_ok()
        );
        keyboard.flush(&tx, false);
        assert!(
            matches!(rx.try_recv().unwrap().as_ref(), Input::Act(_, presses)
            if matches!(presses.as_slice(), [Press::Paste(text)] if text == " retry"))
        );
    }

    #[test]
    fn a_replacement_cannot_release_an_earlier_enter_waiting_on_a_cursor_move() {
        for retry in [false, true] {
            let mut keyboard = Keyboard::default();
            let (tx, mut rx) = mpsc::channel(2);
            let mut app = alter_zero::app::App::new();
            app.on_paste("draft");
            keyboard.acknowledge(Stamp::current(&app, 1), 0, false, 0, 0, false);
            keyboard.refuse();
            let press = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
            assert!(keyboard.enqueue(&press(KeyCode::Left), false).is_ok());
            keyboard.flush(&tx, false);
            rx.try_recv().unwrap();
            assert!(keyboard.enqueue(&press(KeyCode::Enter), false).is_ok());
            if retry {
                assert!(
                    keyboard
                        .enqueue(&Event::Paste("more".into()), false)
                        .is_ok()
                );
            } else {
                keyboard.refuse();
            }
            app.input.move_left();
            keyboard.acknowledge(Stamp::current(&app, 1), 1, true, 1, 0, false);
            keyboard.flush(&tx, false);
            if retry {
                assert!(
                    matches!(rx.try_recv().unwrap().as_ref(), Input::Act(_, presses)
                    if matches!(presses.as_slice(), [Press::Paste(_)])),
                    "Enter went ahead of the paste"
                );
            } else {
                assert!(rx.try_recv().is_err(), "a second refusal released Enter");
            }
        }
    }

    #[test]
    fn only_an_edit_after_refusal_can_release_a_fast_submission() {
        let mut keyboard = Keyboard::default();
        let (tx, mut rx) = mpsc::channel(2);
        let mut app = alter_zero::app::App::new();
        keyboard.acknowledge(Stamp::current(&app, 1), 0, false, 0, 0, false);
        let press = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        assert!(keyboard.enqueue(&press(KeyCode::Char('a')), false).is_ok());
        keyboard.flush(&tx, false);
        rx.try_recv().unwrap();
        keyboard.refuse();
        app.input.insert_char('a');
        keyboard.acknowledge(Stamp::current(&app, 1), 1, true, 1, 1, false);
        assert!(keyboard.enqueue(&press(KeyCode::Enter), false).is_ok());
        assert!(keyboard.enqueue(&press(KeyCode::Char('b')), false).is_ok());
        assert!(keyboard.enqueue(&press(KeyCode::Enter), false).is_ok());
        keyboard.flush(&tx, false);
        assert!(
            matches!(rx.try_recv().unwrap().as_ref(), Input::Act(_, presses)
            if matches!(presses.as_slice(), [Press::Key(k)] if k.code == KeyCode::Char('b')))
        );
        app.input.insert_char('b');
        keyboard.acknowledge(Stamp::current(&app, 1), 2, true, 1, 1, false);
        keyboard.flush(&tx, false);
        assert!(
            matches!(rx.try_recv().unwrap().as_ref(), Input::Act(_, presses)
            if matches!(presses.as_slice(), [Press::Key(k)] if k.code == KeyCode::Enter))
        );
    }

    #[test]
    fn a_covered_draft_keeps_its_refusal_when_a_different_field_is_edited() {
        let mut app = alter_zero::app::App::new();
        app.on_paste("!echo partial");
        let draft = Stamp::current(&app, 1);
        assert!(draft.shell);
        let enter = Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.on_shared_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
        let search = Stamp::current(&app, 1);
        assert!(!search.shell);
        let mut page = alter_zero::app::App::new();
        page.open_settings();
        // The search, a prompt and a menu can all cover the composer. Their
        // own inputs and even a second paste refusal have independent lives.
        for covered in [search, permission(0), Stamp::current(&page, 1)] {
            let mut keyboard = Keyboard::default();
            keyboard.acknowledge(draft.clone(), 0, false, 0, 0, false);
            keyboard.refuse();
            keyboard.acknowledge(covered.clone(), 0, false, 0, 0, false);
            assert!(keyboard.enqueue(&enter, false).is_ok());
            assert_eq!(keyboard.pending.len(), 1);
            keyboard.clear_pending();
            keyboard.refuse();
            keyboard.acknowledge(covered, 1, true, 1, 1, false);
            assert!(keyboard.refused.is_none());
            keyboard.acknowledge(draft.clone(), 2, true, 1, 0, false);
            assert_eq!(keyboard.refused, Some(0));
            keyboard.acknowledge(Stamp::current(&app, 2), 2, false, 0, 0, false);
            assert!(keyboard.refused.is_none());
        }
    }

    #[test]
    fn accepting_a_history_match_replaces_a_refused_draft_but_cancelling_does_not() {
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        for finish in [
            enter,
            ctrl('c'),
            ctrl('o'),
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        ] {
            let mut keyboard = Keyboard::default();
            let (tx, mut rx) = mpsc::channel(1);
            let mut app = alter_zero::app::App::new();
            app.input_history.record("apple");
            app.on_paste("peach");
            keyboard.acknowledge(Stamp::current(&app, 1), 0, false, 0, 0, false);
            keyboard.refuse();
            for (i, press) in [
                ctrl('r'),
                KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE),
                finish,
            ]
            .into_iter()
            .enumerate()
            {
                assert!(keyboard.enqueue(&Event::Key(press), false).is_ok());
                keyboard.flush(&tx, false);
                rx.try_recv().expect("the search must own its keys");
                app.on_shared_key(press);
                keyboard.acknowledge(Stamp::current(&app, 1), i as u64 + 1, true, 1, 1, false);
            }
            assert_eq!(
                app.input.text(),
                if finish == enter { "apple" } else { "peach" }
            );
            assert!(keyboard.enqueue(&Event::Key(enter), false).is_ok());
            assert_eq!(
                keyboard.pending.len(),
                usize::from(finish == enter),
                "{finish:?}"
            );
        }
    }

    #[test]
    fn neither_an_unsolicited_shell_change_nor_a_late_menu_edit_can_release_a_draft() {
        let mut app = alter_zero::app::App::new();
        let mut keyboard = Keyboard::default();
        keyboard.acknowledge(Stamp::current(&app, 1), 0, false, 0, 0, false);
        keyboard.refuse();
        app.on_paste("!echo other keyboard");
        let draft = Stamp::current(&app, 1);
        keyboard.acknowledge(draft.clone(), 0, false, 0, 0, false);
        assert!(keyboard.refused.is_some());
        app.open_settings();
        keyboard.acknowledge(Stamp::current(&app, 1), 0, false, 0, 0, false);
        let (tx, _rx) = mpsc::channel(1);
        keyboard.pending.push_back(key(KeyCode::Char('t')));
        keyboard.flush(&tx, false);
        keyboard.acknowledge(draft.clone(), 0, false, 0, 0, false);
        keyboard.acknowledge(draft, 1, true, 1, 1, false);
        assert_eq!(keyboard.refused, Some(0));
    }

    #[test]
    fn refusing_a_paste_never_disables_enter_on_a_new_prompt() {
        let mut keyboard = Keyboard::default();
        keyboard.acknowledge(
            Stamp::current(&alter_zero::app::App::new(), 1),
            0,
            false,
            0,
            0,
            false,
        );
        keyboard.refuse();
        let enter = Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(keyboard.enqueue(&enter, false).is_ok());
        assert!(keyboard.pending.is_empty());
        keyboard.acknowledge(permission(0), 0, false, 0, 0, false);
        assert!(keyboard.enqueue(&enter, false).is_ok());
        assert_eq!(keyboard.pending.len(), 1);
    }

    #[test]
    fn an_unsolicited_move_cannot_redirect_the_enter_queued_behind_a_key() {
        let mut keyboard = Keyboard::default();
        let (tx, mut rx) = mpsc::channel(2);
        keyboard.acknowledge(permission(0), 0, false, 0, 0, false);
        keyboard.pending.push_back(key(KeyCode::Down));
        keyboard.flush(&tx, false);
        keyboard.pending.push_back(key(KeyCode::Enter));
        // The other keyboard moved to a different answer BEFORE our Down
        // reached the host. Its repaint does not acknowledge the Down.
        keyboard.acknowledge(permission(2), 0, false, 0, 0, false);
        keyboard.acknowledge(permission(2), 1, false, 0, 0, false);
        keyboard.flush(&tx, false);
        assert!(rx.try_recv().is_ok());
        assert!(
            rx.try_recv().is_err(),
            "replayed Enter on an unseen approval"
        );
    }
}
