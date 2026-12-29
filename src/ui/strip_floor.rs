//! The strip's floor: the rows the streaming strip keeps open while a turn
//! runs, so the composer under it doesn't rise and drop again
//! (`docs/architecture/slow-stream.md` *The strip holds the rows a settled
//! cell gives back*).
//!
//! The strip holds what is live, and what is live settles shorter than it
//! ran: a thinking block of four rows becomes one line, a group's cell loses
//! its hint, a forming table is laid out again, a lost connection's row goes.
//! Each of those lifted the box, and the next cell pushed it down again a
//! frame or two later. So the strip keeps the rows it had, less what moved to
//! scrollback, as blank rows for the next cell to land on.
//!
//! They are only worth keeping while something is about to land. A model takes
//! seconds over its next step and a quiet call minutes, and the rows stood all
//! that time as a hole over the status line, where one blank row belongs. So
//! they go once nothing has landed on them for [`STRIP_HOLD`], or for
//! [`WRITING_STRIP_HOLD`] while the model is writing what will.

use std::time::Duration;

use super::App;
use super::layout::{
    content_slot_rows, fitted_preview_rows, hang_rows, region_is_modal, slot_room,
    status_hang_rows, strip_has_status, strip_rows,
};
use super::live::{group_will_step, tail_is_opening, written_so_far};
use super::theme::{GROUP_STRIP_HOLD, STRIP_HOLD, WRITING_STRIP_HOLD};

/// How tall the last painted frame's strip stood: what the next one is held
/// to ([`settle`](Self::settle)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StripFloor {
    /// The preview and status slots of the last frame, their gaps included;
    /// 0 when that frame had no turn to hold rows for.
    rows: u16,
    /// The held rows nothing has landed on yet, while there are any.
    waiting: Option<Waiting>,
    /// What the model is writing for the strip.
    writing: Writing,
}

/// Rows held open, waiting for something to land on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Waiting {
    blank: u16,
    /// The frame clock's reading when there came to be that many.
    since: Duration,
}

/// Something on its way: how far the model is into it ([`written_so_far`]),
/// and the frame clock's reading when that last moved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Writing {
    so_far: u64,
    at: Duration,
}

impl Writing {
    /// Take the reading the frame at `now` finds. Answers whether the model
    /// is at it, or was a moment ago: some was written within the last
    /// [`STRIP_HOLD`]. That the reading has gone back to 0 is no reason to
    /// stop waiting, since a round is announced a step ahead of its cells.
    fn goes_on(&mut self, so_far: u64, now: Duration) -> bool {
        if self.so_far != so_far {
            *self = Self { so_far, at: now };
        }
        now.saturating_sub(self.at) < STRIP_HOLD
    }
}

impl StripFloor {
    /// Settle the strip of the frame about to be drawn at `width` × `height`,
    /// which will move `committed` rows to scrollback first: tell `app` how
    /// many rows the preview slot must keep open, its gap included
    /// ([`App::set_strip_floor`]), then remember how tall the strip comes
    /// out. Called once a frame, after the reply's own preview has said its
    /// height and before anything is sized.
    ///
    /// The rows are held **above the status line**, in the preview slot, so
    /// the status line stands still with the box and the next cell takes
    /// them rather than stacking under them. The box steps up in one case:
    /// over rows nothing has landed on for the length of their hold, by the
    /// frame clock ([`App::set_pulse`]).
    pub fn settle(&mut self, app: &mut App, width: u16, height: u16, committed: usize) {
        // A prompt over the region paints no strip, and what comes back after
        // it is laid out afresh; a finished turn holds nothing.
        if !strip_has_status(app) || region_is_modal(app) {
            app.set_strip_floor(0);
            *self = Self::default();
            return;
        }
        let stood = self
            .rows
            .saturating_sub(u16::try_from(committed).unwrap_or(u16::MAX))
            .saturating_sub(strip_rows(true, 0, status_hang_rows(app, width)));
        let needed = content_slot_rows(app, width);
        let floor = if self.waited_out(app, stood.saturating_sub(needed)) {
            needed
        } else {
            stood.max(needed)
        };
        app.set_strip_floor(floor.min(slot_room(app, width, height)));
        self.rows = strip_rows(
            true,
            fitted_preview_rows(app, width, height),
            hang_rows(app, width),
        );
    }

    /// Whether the `blank` rows held open have stood as they are for all of
    /// their hold. It starts again with every row that is taken, so a reply
    /// fills them at its own pace, and with every one a settling cell adds,
    /// which is there for the cell after it. It is longest while the model is
    /// still writing what lands on them, a line or the next calls. A command
    /// whose first output is in is waited for as well: letting go just before
    /// its tail opens would bounce the box.
    fn waited_out(&mut self, app: &App, blank: u16) -> bool {
        let now = app.pulse();
        let writing = self.writing.goes_on(written_so_far(app), now);
        if blank == 0 {
            self.waiting = None;
            return false;
        }
        let waiting = self
            .waiting
            .filter(|waiting| waiting.blank == blank)
            .unwrap_or(Waiting { blank, since: now });
        self.waiting = Some(waiting);
        let hold = if writing {
            WRITING_STRIP_HOLD
        } else if group_will_step(app) {
            GROUP_STRIP_HOLD
        } else {
            STRIP_HOLD
        };
        now.saturating_sub(waiting.since) >= hold && !tail_is_opening(app)
    }

    /// Settle the strip of a screen laid out afresh — a purge rebuild, whose
    /// box has no last place to keep.
    pub fn restart(&mut self, app: &mut App, width: u16, height: u16) {
        *self = Self::default();
        self.settle(app, width, height, 0);
    }
}
