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

use super::App;
use super::layout::{
    fitted_preview_rows, hang_rows, region_is_modal, strip_has_status, strip_rows,
};
use super::theme::GAP_ROWS;

/// How tall the last painted frame's strip stood: what the next one is held
/// to ([`settle`](Self::settle)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StripFloor {
    /// The preview and status slots of the last frame, their gaps included;
    /// 0 when that frame had no turn to hold rows for.
    rows: u16,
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
        app.set_strip_floor(match held {
            0 => 0,
            rows => rows.saturating_sub(GAP_ROWS).max(1),
        });
        self.rows = if steady {
            strip_rows(true, fitted_preview_rows(app, width, height), hang)
        } else {
            0
        };
    }

    /// Settle the strip of a screen laid out afresh — a purge rebuild, whose
    /// box has no last place to keep.
    pub fn restart(&mut self, app: &mut App, width: u16, height: u16) {
        self.rows = 0;
        self.settle(app, width, height, 0);
    }
}
