//! The `/goal` cells — one line per goal note, wrapped under its glyph — and
//! their plain text for the headless log. See `docs/slash-commands/goal.md`
//! *On screen*.

use crate::app::GoalNote;
use crate::goal::{Goal, GoalEvent, GoalStatus};

use super::theme::*;
use super::wrap::wrap_text;
use super::*;

/// How a goal note reads: its glyph, the glyph's colour, whether the words
/// are dim, and the words.
struct Parts {
    glyph: &'static str,
    color: Color,
    dim: bool,
    words: String,
}

/// The words after a stopped goal's reason: what brings it back.
fn stopped(reason: &str) -> String {
    format!("Goal {reason}{GOAL_RESUME_HINT}")
}

fn parts(note: &GoalNote) -> Parts {
    let goal = note.goal.as_ref();
    let started = |words: String| Parts {
        glyph: TOOL_BULLET,
        color: goal_color(),
        dim: false,
        words,
    };
    let halted = |words: String| Parts {
        glyph: TOOL_BULLET,
        color: goal_stopped_color(),
        dim: false,
        words,
    };
    let turns = goal.map(Goal::turn_label).unwrap_or_default();
    let objective = goal.map(Goal::objective_line).unwrap_or_default();
    match note.event {
        GoalEvent::Set => started(format!("Goal set: {objective}")),
        GoalEvent::Resumed => started(format!("Goal resumed (turn {turns}): {objective}")),
        GoalEvent::Continued => Parts {
            glyph: GOAL_CONTINUE_GLYPH,
            color: tool_dim_color(),
            dim: true,
            words: format!("Continuing toward the goal (turn {turns})"),
        },
        GoalEvent::Paused => halted(stopped("paused")),
        GoalEvent::Interrupted => halted(stopped("paused: the turn was interrupted")),
        GoalEvent::Failed => halted(stopped("paused: the turn failed")),
        GoalEvent::BudgetSpent => halted(stopped(&format!(
            "paused: its {}-turn budget is spent",
            goal.map_or(0, |goal| goal.limit)
        ))),
        GoalEvent::Stalled => halted(stopped(&format!(
            "blocked: {} turns in a row ran no tool",
            crate::goal::STALL_TURNS
        ))),
        GoalEvent::Reported => match goal.map(|goal| goal.status) {
            Some(GoalStatus::Complete) => {
                let count = goal.map_or(0, |goal| goal.turns);
                let plural = if count == 1 { "" } else { "s" };
                Parts {
                    glyph: GOAL_ACHIEVED_GLYPH,
                    color: goal_achieved_color(),
                    dim: false,
                    words: format!("Goal achieved in {count} turn{plural}"),
                }
            }
            Some(GoalStatus::Blocked) => halted(stopped("blocked: the agent needs you")),
            _ => halted(stopped("paused by the agent")),
        },
        GoalEvent::Cleared => Parts {
            glyph: TOOL_BULLET,
            color: tool_dim_color(),
            dim: true,
            words: "Goal cleared".to_string(),
        },
    }
}

/// The cell of a goal note at `width`: the glyph in the note's colour, the
/// words wrapped under it.
#[must_use]
pub fn goal_note_lines(note: &GoalNote, width: u16) -> Vec<Line<'static>> {
    let parts = parts(note);
    let room = width.saturating_sub(BULLET_WIDTH).max(1);
    let words = if parts.dim {
        Style::new().fg(tool_dim_color())
    } else {
        Style::new()
    };
    wrap_text(&parts.words, room)
        .into_iter()
        .enumerate()
        .map(|(row, text)| {
            let lead = if row == 0 {
                Span::styled(
                    parts.glyph,
                    Style::new().fg(parts.color).add_modifier(Modifier::BOLD),
                )
            } else {
                Span::raw(" ".repeat(usize::from(BULLET_WIDTH)))
            };
            Line::from(vec![lead, Span::styled(text, words)])
        })
        .collect()
}

/// The cell's words with its glyph, unstyled and unwrapped — the headless
/// log's line for the note.
#[must_use]
pub fn goal_note_text(note: &GoalNote) -> String {
    let parts = parts(note);
    format!("{}{}", parts.glyph, parts.words)
}

/// The **expanded** cell, in the Ctrl+O transcript: the inline cell, then
/// the text the note gave the model, dim and indented under it — the
/// prompt a goal turn ran on, readable in place. Returned with how many of
/// its rows are the cell, which the transcript pins over a window opening
/// inside it.
pub(super) fn goal_note_full_cell(note: &GoalNote, width: u16) -> (Vec<Line<'static>>, usize) {
    let mut lines = goal_note_lines(note, width);
    let header = lines.len();
    let dim = Style::new().fg(tool_dim_color());
    let room = width.saturating_sub(BULLET_WIDTH).max(1);
    let text = note.text.trim();
    if !text.is_empty() {
        lines.extend(wrap_text(text, room).into_iter().map(|row| {
            Line::from(vec![
                Span::raw(" ".repeat(usize::from(BULLET_WIDTH))),
                Span::styled(row, dim),
            ])
        }));
    }
    (lines, header)
}
