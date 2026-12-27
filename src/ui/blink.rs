//! The live bullets' blink, started over whenever a live cell opens
//! (`docs/rendering/tool-pulse.md` *A cell opens lit*).
//!
//! Every live bullet blinks on one clock, so a round's cells blink in step.
//! That clock runs from the start of the loop, so a cell opened in whichever
//! half of the cycle it happened to be in: a call over in a tenth of a second
//! was as likely as not on screen without its bullet for the whole of it, and
//! on a fast turn the dots came and went at random. So the cycle starts over,
//! lit, on the frame a cell opens — for all of them together, which keeps
//! them in step.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::App;
use super::live::{strip_drafts, strip_thought};
use crate::app::{ToolCall, ToolStatus};

/// Which live cells blinked on the last frame: a cell that was not among
/// them has just opened ([`settle`](Self::settle)).
#[derive(Debug, Clone, Copy, Default)]
pub struct BulletBlink {
    cells: u64,
}

impl BulletBlink {
    /// Start the blink over ([`App::restart_blink`]) when a live cell has
    /// opened since the last frame. Called once a frame, after the frame
    /// clock is injected ([`App::set_pulse`]) and before the strip is built.
    pub fn settle(&mut self, app: &mut App) {
        let cells = blinking_cells(app);
        if cells != self.cells {
            self.cells = cells;
            app.restart_blink();
        }
    }
}

/// What the strip's blinking cells are *of*, hashed: equal while the same
/// cells stay up, whatever streams under them.
///
/// A cell is told from the one before it by where its record will land — the
/// length of the history it will join — so two calls that read alike are two
/// cells. The open collapsed group is one cell from its first call to its
/// last (`docs/tools/tool-groups.md`), told by where its first record landed:
/// the calls joining it change its words, never its rhythm.
fn blinking_cells(app: &App) -> u64 {
    fn running<'a>(queue: impl IntoIterator<Item = &'a ToolCall>) -> bool {
        queue
            .into_iter()
            .any(|call| call.status == ToolStatus::Running)
    }
    let mut hasher = DefaultHasher::new();
    app.agent_view.hash(&mut hasher);
    app.cd_is_slow().hash(&mut hasher);
    if let Some(run) = app.viewed_agent() {
        run.history.len().hash(&mut hasher);
        running(&run.tool_queue).hash(&mut hasher);
        strip_drafts(app).count().hash(&mut hasher);
        run.live_thought().is_some().hash(&mut hasher);
        return hasher.finish();
    }
    let group = app.tool_group_range();
    group
        .as_ref()
        .map_or(app.history.len(), |held| held.start)
        .hash(&mut hasher);
    (group.is_some() || running(app.tool_queue())).hash(&mut hasher);
    strip_drafts(app)
        .filter(|draft| !app.is_group_draft(draft))
        .count()
        .hash(&mut hasher);
    strip_thought(app).is_some().hash(&mut hasher);
    app.agent_group()
        .map(|live| live.ids.as_slice())
        .hash(&mut hasher);
    app.loading_prompt().is_some().hash(&mut hasher);
    app.recapping().hash(&mut hasher);
    hasher.finish()
}
