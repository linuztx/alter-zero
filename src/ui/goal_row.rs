//! The goal's strip row (`docs/slash-commands/goal.md` *What the user
//! sees*): the state of the conversation's goal on one dim row. While a turn
//! runs it hangs off the status line in the gutter a tool's output hangs
//! from — the background compaction row's sibling
//! ([`super::compaction_row`]) — its clock running with the turn's; at rest
//! it sits above the box on the composer's inset — the idle task block's
//! sibling ([`super::tasks`]) — for every status but complete.
//!
//! ```text
//! ⣤⣀⣀⣀ Hatching… (2m 3s · ↓ 3.1k tokens · esc to interrupt)
//!   ⎿  Pursuing goal (6m 13s)
//! ```
//!
//! The words are codex's footer's, in the app's formatters
//! ([`format_elapsed`], [`format_token_count`]). What the goal is lives on
//! `App` ([`App::goal`], [`App::goal_time_used`]); this module only dresses
//! it.

use super::layout::strip_has_status;
use super::theme::*;
use super::wrap::cols;
use super::*;
use crate::goal::{Goal, GoalStatus};

/// How many strip rows the goal's row takes for `app` at `width` — exactly
/// [`goal_lines`]' count. Its share of
/// [`hang_rows`](super::layout::hang_rows).
#[must_use]
pub fn goal_rows(app: &App, width: u16) -> u16 {
    u16::try_from(goal_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// What the strip draws for the goal at `width`: the row in the tool gutter
/// under a turn's status line, or on the composer's inset at rest. None
/// without a goal, at rest once the goal is complete (finished work leaves
/// the resting screen), or in an agent session view, whose strip is another
/// conversation's.
pub(super) fn goal_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let Some(goal) = app.goal() else {
        return Vec::new();
    };
    if app.viewed_agent().is_some() {
        return Vec::new();
    }
    let in_turn = strip_has_status(app);
    if !in_turn && goal.status == GoalStatus::Complete {
        return Vec::new();
    }
    let gutter = if in_turn {
        TOOL_RESULT_PREFIX
    } else {
        TASK_IDLE_INDENT
    };
    gutter_lines(&goal_row_label(goal, app.goal_time_used()), gutter, width)
}

/// `text` wrapped at `width` under `gutter`, the later rows indented by the
/// gutter's width, all dim — the compaction row's dress.
fn gutter_lines(text: &str, gutter: &str, width: u16) -> Vec<Line<'static>> {
    let dim = Style::new().fg(tool_dim_color());
    let lead = cols(gutter);
    let room = u16::try_from(usize::from(width).saturating_sub(lead).max(1)).unwrap_or(u16::MAX);
    wrap_text(text, room)
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let gutter = if i == 0 {
                gutter.to_string()
            } else {
                " ".repeat(lead)
            };
            Line::from(vec![Span::styled(gutter, dim), Span::styled(row, dim)])
        })
        .collect()
}

/// The row's words for `goal`, `elapsed` its time so far in seconds:
/// `Pursuing goal (6m 13s)` — or `(38.2k / 80k)` with a budget —,
/// `Goal paused (/goal resume)`, `Goal stalled (/goal resume)`, `Goal unmet
/// (81.4k / 80k tokens)` and `Goal achieved (38.2k tokens)` — or its clock
/// without a budget. Codex's footer, which shows the clock from `0s`.
#[must_use]
pub fn goal_row_label(goal: &Goal, elapsed: u64) -> String {
    let used = token_count(goal.tokens_used);
    match (goal.status, goal.token_budget) {
        (GoalStatus::Active, Some(budget)) => {
            format!("{GOAL_ROW_ACTIVE} ({used} / {})", token_count(budget))
        }
        (GoalStatus::Active, None) => format!("{GOAL_ROW_ACTIVE} ({})", format_elapsed(elapsed)),
        (GoalStatus::Paused, _) => GOAL_ROW_PAUSED.to_string(),
        (GoalStatus::Blocked, _) => GOAL_ROW_STALLED.to_string(),
        (GoalStatus::BudgetLimited, Some(budget)) => format!(
            "{GOAL_ROW_UNMET} ({used} / {} {})",
            token_count(budget),
            tokens_noun(budget)
        ),
        (GoalStatus::BudgetLimited, None) => GOAL_ROW_ABANDONED.to_string(),
        (GoalStatus::Complete, Some(_)) => format!(
            "{GOAL_ROW_ACHIEVED} ({used} {})",
            tokens_noun(goal.tokens_used)
        ),
        (GoalStatus::Complete, None) => {
            format!("{GOAL_ROW_ACHIEVED} ({})", format_elapsed(elapsed))
        }
    }
}

/// A token count as the app writes one (`38.2k`).
fn token_count(count: u64) -> String {
    format_token_count(usize::try_from(count).unwrap_or(usize::MAX))
}

/// The noun a token count takes, agreeing with it.
const fn tokens_noun(count: u64) -> &'static str {
    if count == 1 { "token" } else { "tokens" }
}
