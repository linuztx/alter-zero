//! `/goal`'s app side (`docs/slash-commands/goal.md`): the goal notes history
//! keeps — what the user sees of a goal's life, what the agent read, and the
//! snapshot every rewind restores the goal from.

use crate::goal::{Goal, GoalEvent};

/// A goal event in the conversation (`docs/slash-commands/goal.md` *Notes*):
/// its one `◎` line (`ui::goal_note_lines`), the goal **after** it — what
/// `/resume` and the rewinds restore the goal from — and the text the agent
/// read, if any. Recorded only between turns, so it never splits a round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalNote {
    pub event: GoalEvent,
    /// The goal after the event; `None` once cleared.
    pub goal: Option<Goal>,
    /// What the agent reads — a goal turn's prompt, a stop's notice —
    /// replayed by [`crate::context::context_messages`] as a user-role
    /// message where the note sits; empty when it tells the agent nothing.
    pub text: String,
    /// Wall-clock stamp (recorded like every item's; never displayed).
    pub timestamp: String,
}
