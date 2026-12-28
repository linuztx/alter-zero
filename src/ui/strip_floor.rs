//! The strip's floor: the rows the streaming strip keeps open while a turn
//! runs, so the composer under it never rises
//! (`docs/architecture/slow-stream.md` *The strip never gives the composer's
//! rows back*).
//!
//! The strip holds what is live, and what is live settles shorter than it
//! ran: a thinking block of four rows becomes one line, a group's cell loses
//! its hint, a lost connection's row goes. Each of those lifted the box, and
//! the next cell pushed it down again — a frame or two later on a fast turn,
//! which is a flicker, and for as long as the model took to answer on a slow
//! one. So the strip keeps the rows it had, less what moved to scrollback, as
//! blank rows for the next cell to land on. [`StreamRender`]'s own floor is
//! this rule inside one reply, whose rows only it can count.
//!
//! In a batch the next cell is up already, and it may be a call that prints
//! nothing for a minute. So under a running call the rows are kept for
//! [`STRIP_HOLD`] and then let go, rather than stand as a hole between its
//! batch and the status line.

use std::time::Duration;

use super::App;
use super::layout::{
    content_preview_rows, fitted_preview_rows, hang_rows, region_is_modal, strip_has_status,
    strip_rows,
};
use super::live::front_call_has_a_cell;
use super::theme::{GAP_ROWS, STRIP_HOLD};

/// How tall the last painted frame's strip stood: what the next one is held
/// to ([`settle`](Self::settle)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StripFloor {
    /// The preview and status slots of the last frame, their gaps included;
    /// 0 when that frame had no turn to hold rows for.
    rows: u16,
    /// The frame clock's reading when the running call was first drawn over
    /// held rows it wasn't using, while it still is.
    idle_since: Option<Duration>,
}

impl StripFloor {
    /// Settle the strip of the frame about to be drawn at `width` × `height`,
    /// which will move `committed` rows to scrollback first: tell `app` how
    /// many rows the preview slot must keep open
    /// ([`App::set_strip_floor`]), then remember how tall the strip comes
    /// out. Called once a frame, after the reply's own preview has said its
    /// height and before anything is sized.
    ///
    /// The rows are held **above the status line**, in the preview slot, so
    /// the status line stands still with the box and the next cell takes
    /// them rather than stacking under them. A single row to hold costs one
    /// more, the slot's gap: the box may step down by a row there, never up.
    /// It steps up in one case, over the rows a running call has left empty
    /// for `STRIP_HOLD`, by the frame clock ([`App::set_pulse`]).
    pub fn settle(&mut self, app: &mut App, width: u16, height: u16, committed: usize) {
        // A prompt over the region paints no strip, and what comes back after
        // it is laid out afresh; a finished turn holds nothing.
        let steady = strip_has_status(app) && !region_is_modal(app);
        let hang = hang_rows(app, width);
        let held = if steady {
            self.rows
                .saturating_sub(u16::try_from(committed).unwrap_or(u16::MAX))
                .saturating_sub(strip_rows(true, 0, hang))
        } else {
            0
        };
        let floor = match held {
            0 => 0,
            rows => rows.saturating_sub(GAP_ROWS).max(1),
        };
        let let_go = self.running_call_leaves_empty(app, width, floor);
        app.set_strip_floor(if let_go { 0 } else { floor });
        self.rows = if steady {
            strip_rows(true, fitted_preview_rows(app, width, height), hang)
        } else {
            0
        };
    }

    /// Whether the rows held at `floor` have stood empty under a running call
    /// for all of [`STRIP_HOLD`]. The call's own cell is what they are held
    /// for: a command that prints as it starts is on them well within that.
    /// The collapsed group's cell never lets go: its row is as tall as the
    /// call it names, so the box would bob as it steps through them.
    fn running_call_leaves_empty(&mut self, app: &App, width: u16, floor: u16) -> bool {
        if floor <= content_preview_rows(app, width) || !front_call_has_a_cell(app) {
            self.idle_since = None;
            return false;
        }
        let since = *self.idle_since.get_or_insert(app.pulse());
        app.pulse().saturating_sub(since) >= STRIP_HOLD
    }

    /// Settle the strip of a screen laid out afresh — a purge rebuild, whose
    /// box has no last place to keep.
    pub fn restart(&mut self, app: &mut App, width: u16, height: u16) {
        self.rows = 0;
        self.settle(app, width, height, 0);
    }
}
