//! A goal note's `◎` line, and its Ctrl+O expansion
//! (`docs/slash-commands/goal.md` *Notes*).

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::format_elapsed;
use super::status::format_token_count;
use super::theme::{
    BULLET_WIDTH, GOAL_BULLET, INDENT, bg_notice_ok_color, bg_notice_waiting_color, system_color,
    tool_dim_color,
};
use super::wrap::wrap_text;
use crate::app::GoalNote;
use crate::goal::{BlockReason, GoalEvent, PauseReason, STALL_TURNS};

/// The note's line in the conversation: `◎ Goal set · 20 turns: …`, wrapped
/// under its text. Empty for a goal's first turn, which the `Goal set` line
/// already announced — the note is then cell-less inline, its prompt shown
/// only in Ctrl+O (`goal_note_full_lines`).
#[must_use]
pub fn goal_note_lines(note: &GoalNote, width: u16) -> Vec<Line<'static>> {
    match goal_note_headline(note) {
        Some(headline) => bulleted(&headline, goal_note_color(note.event), width),
        None => Vec::new(),
    }
}

/// The Ctrl+O expansion: the note's line — a first turn's too — over the
/// text the agent read, dim, so the transcript shows what each goal turn
/// was told.
#[must_use]
pub(super) fn goal_note_full_lines(note: &GoalNote, width: u16) -> Vec<Line<'static>> {
    let headline = goal_note_headline(note).or_else(|| {
        note.goal
            .as_ref()
            .map(|goal| turn_counter(goal.turns, goal.max_turns))
    });
    let mut lines = headline
        .map(|headline| bulleted(&headline, goal_note_color(note.event), width))
        .unwrap_or_default();
    let dim = Style::new().fg(tool_dim_color());
    let body_width = width.saturating_sub(BULLET_WIDTH).max(1);
    for row in wrap_text(&note.text, body_width) {
        lines.push(Line::from(vec![
            Span::raw(INDENT.to_string()),
            Span::styled(row, dim),
        ]));
    }
    lines
}

/// The note's line as text, `None` for a note that shows none: a goal's
/// first turn, or a note missing the goal its line needs.
fn goal_note_headline(note: &GoalNote) -> Option<String> {
    let goal = note.goal.as_ref();
    Some(match note.event {
        GoalEvent::Set { replaced } => {
            let goal = goal?;
            let verb = if replaced { "replaced" } else { "set" };
            if goal.max_turns == 0 {
                format!("Goal {verb}: {}", goal.objective)
            } else {
                format!("Goal {verb} · {} turns: {}", goal.max_turns, goal.objective)
            }
        }
        GoalEvent::Turn { .. } => {
            let goal = goal.filter(|goal| goal.turns > 1)?;
            turn_counter(goal.turns, goal.max_turns)
        }
        GoalEvent::Resumed { granted: 0 } => "Goal resumed".to_string(),
        GoalEvent::Resumed { granted } => format!("Goal resumed · {granted} more turns"),
        GoalEvent::Paused(reason) => {
            let why = match reason {
                PauseReason::User => "",
                PauseReason::Interrupted => " · interrupted",
                PauseReason::Failed => " · the request failed",
                PauseReason::Agent => " · at your request",
                PauseReason::ToolsOff => " · tools are off",
                PauseReason::Reloaded => " · the conversation was reloaded",
                PauseReason::Rewound => " · the conversation was rewound",
            };
            // `/goal resume` refuses while the tools are off: say what comes
            // first.
            let how = if reason == PauseReason::ToolsOff {
                "turn Tools on in /settings, then /goal resume"
            } else {
                "/goal resume continues it"
            };
            format!("Goal paused{why} — {how}")
        }
        GoalEvent::Cleared => "Goal cleared".to_string(),
        GoalEvent::Achieved => {
            let goal = goal?;
            let mut line = format!(
                "Goal achieved · {} turn{} · {}",
                goal.turns,
                if goal.turns == 1 { "" } else { "s" },
                format_elapsed(goal.secs)
            );
            if goal.tokens > 0 {
                let tokens = usize::try_from(goal.tokens).unwrap_or(usize::MAX);
                line.push_str(&format!(" · {} tokens", format_token_count(tokens)));
            }
            line
        }
        GoalEvent::Blocked(BlockReason::Agent) => {
            "Goal blocked · needs your input — /goal resume retries it".to_string()
        }
        GoalEvent::Blocked(BlockReason::Stalled) => format!(
            "Goal blocked · {STALL_TURNS} turns in a row ran no tool — /goal resume retries it"
        ),
        GoalEvent::Limited => {
            let goal = goal?;
            format!(
                "Goal out of turns · {} of {} used — /goal resume grants more",
                goal.turns, goal.max_turns
            )
        }
    })
}

/// `Goal turn 3 of 20`, or `Goal turn 3` with no limit.
fn turn_counter(turns: u32, max_turns: u32) -> String {
    if max_turns == 0 {
        format!("Goal turn {turns}")
    } else {
        format!("Goal turn {turns} of {max_turns}")
    }
}

/// The bullet's colour: the system notices' while the goal runs, green once
/// achieved, the waiting colour for every stop, dim once cleared.
fn goal_note_color(event: GoalEvent) -> Color {
    match event {
        GoalEvent::Set { .. } | GoalEvent::Turn { .. } | GoalEvent::Resumed { .. } => {
            system_color()
        }
        GoalEvent::Achieved => bg_notice_ok_color(),
        GoalEvent::Paused(_) | GoalEvent::Blocked(_) | GoalEvent::Limited => {
            bg_notice_waiting_color()
        }
        GoalEvent::Cleared => tool_dim_color(),
    }
}

/// `text` wrapped under a bold `◎ ` in `color`, later rows hanging under the
/// text — the background notice's shape.
fn bulleted(text: &str, color: Color, width: u16) -> Vec<Line<'static>> {
    let bullet = Style::new().fg(color).add_modifier(Modifier::BOLD);
    let content_width = width.saturating_sub(BULLET_WIDTH).max(1);
    wrap_text(text, content_width)
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            if i == 0 {
                Line::from(vec![
                    Span::styled(GOAL_BULLET.to_string(), bullet),
                    Span::raw(row),
                ])
            } else {
                Line::from(vec![Span::raw(INDENT.to_string()), Span::raw(row)])
            }
        })
        .collect()
}
