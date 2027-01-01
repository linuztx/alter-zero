//! What a rebuild still owes the terminal's scrollback
//! (`docs/architecture/scrollback-refill.md`).
//!
//! A rebuild paints the screen first and writes the rows above it later, a
//! slice between two frames. A scrollback takes rows in one order only, the
//! oldest first, so until the last of those is in, no frame may let a row of
//! the screen off its top. What a frame moves off is deleted from the screen
//! and kept here instead, to be written in its turn.
//!
//! This is the pure half: which rows stand on the screen, and which are
//! owed, in order. The escapes are
//! [`InlineViewport`](super::InlineViewport)'s.

use std::collections::VecDeque;

use ratatui::text::Line;

use crate::ui::ScrollbackRows;

/// The rows a screen-first rebuild has not written yet, and the ones on the
/// screen under them. In order they are `older`, `left`, `page`.
pub(super) struct Backlog {
    /// The rows above everything the rebuild was given: `None` while they
    /// are being rendered, when nothing may be written yet.
    older: Option<ScrollbackRows>,
    /// The ones under those that are not on the screen: what the rebuild was
    /// given and had no room for, then what has left the screen since.
    left: VecDeque<Line<'static>>,
    /// The committed rows on the screen, down to the live region.
    page: VecDeque<Line<'static>>,
}

impl Backlog {
    /// What a rebuild owes that wrote `page` to the screen and had `surplus`
    /// above it, under rows still to come where `awaits` says so.
    pub(super) fn new(awaits: bool, surplus: Vec<Line<'static>>, page: &[Line<'static>]) -> Self {
        Self {
            older: (!awaits).then(ScrollbackRows::default),
            left: surplus.into(),
            page: page.iter().cloned().collect(),
        }
    }

    /// `rows` go in above the live region, under the ones that are there.
    pub(super) fn commit(&mut self, rows: &[Line<'static>]) {
        self.page.extend(rows.iter().cloned());
    }

    /// The frame left the live region at row `top`: the rows that no longer
    /// fit over it have left the screen, and are owed. Whether any did.
    pub(super) fn keep(&mut self, top: u16) -> bool {
        let gone = self.page.len().saturating_sub(usize::from(top));
        self.left.extend(self.page.drain(..gone));
        gone > 0
    }

    /// The committed rows on the screen, its first one first.
    pub(super) fn page(&self) -> impl Iterator<Item = &Line<'static>> {
        self.page.iter()
    }

    /// The rows the rebuild left to be rendered are here.
    pub(super) fn hand(&mut self, rows: ScrollbackRows) {
        self.older = Some(rows);
    }

    /// Whether the oldest rows are here, so that the next can be written.
    pub(super) const fn is_here(&self) -> bool {
        self.older.is_some()
    }

    /// Stop waiting for rows that were never handed over.
    pub(super) fn give_up(&mut self) {
        self.older.get_or_insert_default();
    }

    /// Take the next rows to write, about `bytes` of them on the wire and
    /// one at least — none while the oldest are still being rendered.
    pub(super) fn next(&mut self, bytes: usize) -> Vec<Line<'static>> {
        let mut rows = Vec::new();
        let Some(older) = &mut self.older else {
            return rows;
        };
        let mut written = 0;
        while written < bytes
            && let Some(row) = older.next().or_else(|| self.left.pop_front())
        {
            written += row_bytes(&row);
            rows.push(row);
        }
        rows
    }

    /// Whether every row above the screen has been written.
    pub(super) fn is_paid(&self) -> bool {
        self.left.is_empty() && self.older.as_ref().is_some_and(ScrollbackRows::is_empty)
    }
}

/// About what `row` comes to on the wire: its text, the colour of every span
/// that shows one (`super::cells`), and what places it and scrolls it off.
fn row_bytes(row: &Line<'_>) -> usize {
    let color = |text: &str| if text.trim().is_empty() { 0 } else { 18 };
    let spans = row.spans.iter().map(|span| &*span.content);
    14 + spans.map(|text| color(text) + text.len()).sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::super::InlineViewport;
    use super::super::rig::{BOX, Dice, Rig, committed, region, turn};
    use crate::ui::ScrollbackRows;

    /// `count` rows of a conversation, no two of them alike.
    fn conversation(count: usize) -> Vec<String> {
        (0..count)
            .map(|row| match row % 7 {
                6 => String::new(),
                _ => format!("row {row}"),
            })
            .collect()
    }

    /// The rows above the screen, as the worker hands them over.
    fn above(rows: &[String]) -> ScrollbackRows {
        ScrollbackRows::from(committed(rows))
    }

    /// `owing` shows what `whole` does, and its scrollback holds the oldest
    /// of the rows `whole`'s holds: all of them, once nothing is owed.
    fn assert_same(owing: &Rig, whole: &Rig, when: &str) {
        assert_eq!(owing.terminal.text(), whole.terminal.text(), "{when}");
        assert_eq!(owing.terminal.rows(), whole.terminal.rows(), "{when}");
        assert_eq!(
            owing.terminal.parser.screen().cursor_position(),
            whole.terminal.parser.screen().cursor_position(),
            "{when}"
        );
        assert_eq!(owing.terminal.margins, None, "{when}: margins left set");
        assert_eq!(owing.term.view, whole.term.view, "{when}");
        assert_eq!(owing.term.painted_bottom, whole.term.painted_bottom);
        let (in_part, in_whole) = (&owing.terminal.scrollback, &whole.terminal.scrollback);
        assert!(
            in_whole.starts_with(in_part),
            "{when}: a row lost, doubled or out of its turn"
        );
        if !owing.term.owes_scrollback() {
            assert_eq!(in_part.len(), in_whole.len(), "{when}: nothing is owed");
        }
    }

    #[test]
    fn a_rebuild_screen_first_ends_as_a_whole_one_does() {
        // The whole rebuild is the reference. Whatever is committed after
        // it, however the region grows and whenever the rows above come in,
        // the screen and the cursor are the same after every frame and every
        // slice, and the scrollback only ever grows towards the same rows.
        let mut owed = 0;
        for seed in 1..=200u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let (width, height) = (8 + dice.roll(20), 3 + dice.roll(12));
            let steps = turn(&mut dice, width, height, seed % 2 == 0);
            let size = (
                u16::try_from(width).expect("small"),
                u16::try_from(height).expect("small"),
            );
            let mut owing = Rig::new(size.0, size.1);
            let mut whole = Rig::new(size.0, size.1);
            let mut said = conversation(dice.roll(150));
            let mut to_come = Vec::new();
            for (at, step) in steps.iter().enumerate() {
                let when =
                    |what: &str| format!("seed {seed}, frame {at}, {width}x{height}: {what}");
                if at == 0 || dice.roll(12) == 0 {
                    // Another rebuild may overtake one that still owes.
                    let screen = height - step.region.len();
                    let cut =
                        dice.roll(4).min(1) * dice.roll(said.len().saturating_sub(screen) + 1);
                    whole.rebuild(&said, &step.region);
                    owing.rebuild_screen(&said[cut..], cut > 0, &step.region);
                    to_come = said[..cut].to_vec();
                    assert_same(&owing, &whole, &when("rebuilt"));
                }
                if !to_come.is_empty() && dice.roll(3) == 0 {
                    owing
                        .term
                        .hand_scrollback(above(&std::mem::take(&mut to_come)));
                }
                owed += usize::from(owing.term.owes_scrollback());
                if dice.roll(2) == 0 {
                    owing.refill(dice.roll(500));
                    assert_same(&owing, &whole, &when("refilled"));
                }
                if dice.roll(10) == 0 {
                    // The return from an overlay: the region's rows are not
                    // taken as known.
                    owing.term.prev = None;
                }
                said.extend(step.commit.iter().cloned());
                let owes = owing.term.owes_scrollback();
                let deleted = owing.terminal.deleted_from_the_first;
                owing.frame(&step.commit, &step.region, |_, _| {});
                whole.frame(&step.commit, &step.region, |_, _| {});
                assert_same(&owing, &whole, &when("painted"));
                if owes {
                    assert_eq!(
                        owing.terminal.deleted_from_the_first,
                        deleted,
                        "{}",
                        when("rows deleted where some terminals would keep them")
                    );
                }
            }
            if !to_come.is_empty() {
                owing.term.hand_scrollback(above(&to_come));
            }
            while owing.term.owes_scrollback() {
                assert!(owing.refill(300) > 0, "seed {seed}: owed and not written");
                assert_same(&owing, &whole, &format!("seed {seed}, at the end"));
            }
            assert_same(&owing, &whole, &format!("seed {seed}, paid"));
        }
        assert!(owed > 500, "only {owed} frames were drawn owing rows");
    }

    #[test]
    fn a_long_rebuild_s_first_frame_is_a_screenful() {
        // What made a rewind lag: three megabytes went out before the screen
        // was right, and over ssh the next keystroke's echo went behind them.
        let said = conversation(5_000);
        let mut whole = Rig::new(40, 24);
        let all = whole.rebuild(&said, &region(&[]));
        let mut rig = Rig::new(40, 24);
        let first = rig.rebuild_screen(&said[4_960..], true, &region(&[]));
        assert!(first * 50 < all, "{first} bytes first, of {all}");
        assert_eq!(rig.terminal.text(), whole.terminal.text());
        assert!(rig.terminal.scrollback.is_empty());
        assert!(rig.term.owes_scrollback());
    }

    #[test]
    fn a_short_conversation_is_written_at_once() {
        // A screenful above the screen is not worth a second frame.
        let said = conversation(40);
        let mut rig = Rig::new(40, 24);
        rig.rebuild_screen(&said, false, &region(&[]));
        assert!(!rig.term.owes_scrollback());
        assert_eq!(rig.terminal.scrollback.len(), 20);
        // More than that is, though all of it is at hand.
        let said = conversation(60);
        rig.rebuild_screen(&said, false, &region(&[]));
        assert!(rig.term.owes_scrollback());
        assert!(rig.terminal.scrollback.is_empty());
        while rig.term.owes_scrollback() {
            rig.refill(200);
        }
        assert_eq!(rig.terminal.scrollback.len(), 40);
    }

    #[test]
    fn nothing_is_written_before_the_rows_above_it_are_in() {
        let said = conversation(300);
        let mut rig = Rig::new(40, 24);
        rig.rebuild_screen(&said[200..], true, &region(&[]));
        assert_eq!(rig.refill(4_000), 0, "the worker is not done");
        rig.term.hand_scrollback(above(&said[..200]));
        assert!(rig.refill(4_000) > 0);
        assert!(!rig.terminal.scrollback.is_empty());
    }

    #[test]
    fn a_slice_is_about_as_long_as_it_was_asked_to_be() {
        // It is what a keystroke waits behind on a slow link.
        let said = conversation(3_000);
        let mut rig = Rig::new(40, 24);
        rig.rebuild_screen(&said[2_900..], true, &region(&[]));
        rig.term.hand_scrollback(above(&said[..2_900]));
        let mut slices = 0;
        while rig.term.owes_scrollback() {
            let written = rig.refill(8_000);
            assert!(written < 16_000, "{written} bytes for a slice of 8,000");
            slices += 1;
        }
        assert!((8..40).contains(&slices), "{slices} slices");
        assert_eq!(rig.terminal.scrollback.len(), 3_000 - 20);
    }

    #[test]
    fn a_slice_waits_for_a_screen_it_knows() {
        // Under an overlay the terminal shows another screen, and the rows
        // would go there.
        let said = conversation(300);
        let mut rig = Rig::new(40, 24);
        rig.rebuild_screen(&said, false, &region(&[]));
        rig.term.prev = None;
        assert_eq!(rig.refill(4_000), 0);
        rig.frame(&[], &region(&[]), |_, _| {});
        assert!(rig.refill(4_000) > 0);
    }

    #[test]
    fn a_slice_sets_its_margins_once() {
        // tmux sends its own terminal what stands at each change of them,
        // and nothing of a row that has come and gone since the last. Over
        // ssh to it, that is a few rows of a slice or all of them.
        let said = conversation(300);
        let mut rig = Rig::new(40, 24);
        rig.rebuild_screen(&said, false, &region(&[]));
        rig.term.refill_scrollback(4_000).expect("the refill");
        let mut margins = Vec::new();
        rig.show(|_, token| {
            if token.starts_with("\x1b[") && token.ends_with('r') {
                margins.push(token.to_string());
            }
        });
        assert!(rig.terminal.scrollback.len() > 50, "a slice of many rows");
        assert_eq!(margins, ["\x1b[1;2r", "\x1b[r"]);
    }

    #[test]
    fn a_slice_draws_nothing_on_the_box() {
        // On a terminal that draws as it reads, only the two rows the slice
        // passes through may show anything but what stands there.
        let said = conversation(300);
        let mut rig = Rig::new(40, 24);
        rig.rebuild_screen(&said, false, &region(&["reply"]));
        let before = rig.terminal.text();
        rig.term.refill_scrollback(4_000).expect("the refill");
        rig.show(|terminal, token| {
            assert_eq!(terminal.text()[2..], before[2..], "after {token:?}");
        });
        assert_eq!(rig.terminal.text(), before);
        assert_eq!(before[20..], BOX);
    }

    #[test]
    fn a_resize_and_a_whole_rebuild_let_go_of_what_is_owed() {
        let said = conversation(300);
        let mut rig = Rig::new(40, 24);
        rig.rebuild_screen(&said, false, &region(&[]));
        assert!(!rig.term.resized(40, 24), "the size it had");
        assert!(rig.term.owes_scrollback(), "no rebuild follows that");
        assert!(rig.term.resized(30, 24));
        assert!(!rig.term.owes_scrollback(), "one follows this");

        let mut rig = Rig::new(40, 24);
        rig.rebuild_screen(&said, false, &region(&[]));
        rig.rebuild(&said[..100], &region(&[]));
        assert!(!rig.term.owes_scrollback());
        assert_eq!(rig.terminal.scrollback.len(), 80, "its own rows alone");
    }

    #[test]
    fn leaving_writes_what_is_still_owed_and_then_what_was_queued() {
        let said = conversation(300);
        let queued = committed(&["one more".to_string(), "and the last".to_string()]);
        let mut whole = Rig::new(40, 24);
        whole.rebuild(&said, &region(&["working", ""]));
        let mut owing = Rig::new(40, 24);
        owing.rebuild_screen(&said[200..], true, &region(&["working", ""]));
        owing.term.hand_scrollback(above(&said[..200]));
        owing.refill(1_000);
        for rig in [&mut owing, &mut whole] {
            rig.term.insert_before(queued.clone());
            rig.term.restore().expect("the terminal back");
            rig.show(|_, _| {});
        }
        assert_eq!(owing.terminal.scrollback, whole.terminal.scrollback);
        assert_eq!(owing.terminal.text(), whole.terminal.text());
        // An exit that never got the older rows keeps the ones it has.
        let mut cut_short = Rig::new(40, 24);
        cut_short.rebuild_screen(&said[200..], true, &region(&["working", ""]));
        cut_short.term.restore().expect("the terminal back");
        cut_short.show(|_, _| {});
        let kept = cut_short.terminal.scrollback.len();
        assert_eq!(kept, 100 - 18 + 1, "and the row the prompt pushes off");
    }

    #[test]
    fn a_terminal_that_loses_rows_inside_margins_gets_them_all_at_once() {
        let mut rig = Rig::new(40, 24);
        assert!(rig.term.can_refill_scrollback());
        rig.term.margins = false;
        assert!(!rig.term.can_refill_scrollback());
        // Nor is there a row to spare for the slices on a screen this low.
        for (width, height) in [(40, 2), (0, 24)] {
            let term = InlineViewport::offscreen(width, height);
            assert!(!term.can_refill_scrollback(), "{width}x{height}");
        }
    }

    #[test]
    fn rows_left_for_later_are_owed_though_there_is_no_later_for_them() {
        // The screen's rows can bring the first picture, in a terminal that
        // draws those over its cells: it could be refilled when the rest was
        // left for later, and can't be any more. Nothing kept note of the
        // rest then, so nobody rebuilt the screen with it.
        let said = conversation(300);
        let mut rig = Rig::new(40, 24);
        rig.term.margins = false;
        rig.rebuild_screen(&said[260..], true, &region(&["box"]));
        assert!(rig.term.owes_scrollback());
        // All there is can go out in the rebuild that follows.
        rig.rebuild_screen(&said, false, &region(&["box"]));
        assert!(!rig.term.owes_scrollback());
        let mut whole = Rig::new(40, 24);
        whole.rebuild(&said, &region(&["box"]));
        assert_same(&rig, &whole, "rebuilt whole");
    }
}
