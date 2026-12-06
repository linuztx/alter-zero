//! Goal notes' `◎` lines (`docs/slash-commands/goal.md` *Notes*).

use super::*;
use crate::app::GoalNote;
use crate::goal::{BlockReason, Goal, GoalEvent, GoalStatus, PauseReason};
use crate::ui::theme::{bg_notice_ok_color, bg_notice_waiting_color, system_color, tool_dim_color};
use crate::ui::wrap::cols;

fn note(event: GoalEvent, goal: Option<Goal>) -> GoalNote {
    GoalNote {
        event,
        goal,
        text: String::new(),
        timestamp: String::new(),
    }
}

fn goal_at(status: GoalStatus, turns: u32) -> Goal {
    let mut goal = Goal::new("Fix the importer", 20);
    goal.status = status;
    goal.turns = turns;
    goal
}

fn rows(note: &GoalNote, width: u16) -> Vec<String> {
    goal_note_lines(note, width).iter().map(plain).collect()
}

#[test]
fn a_set_goal_shows_its_budget_and_objective() {
    let set = note(
        GoalEvent::Set { replaced: false },
        Some(goal_at(GoalStatus::Active, 0)),
    );
    assert_eq!(rows(&set, 80), ["◎ Goal set · 20 turns: Fix the importer"]);
    let replaced = note(
        GoalEvent::Set { replaced: true },
        Some(goal_at(GoalStatus::Active, 0)),
    );
    assert_eq!(
        rows(&replaced, 80),
        ["◎ Goal replaced · 20 turns: Fix the importer"]
    );
    let mut unlimited = goal_at(GoalStatus::Active, 0);
    unlimited.max_turns = 0;
    assert_eq!(
        rows(
            &note(GoalEvent::Set { replaced: false }, Some(unlimited)),
            80
        ),
        ["◎ Goal set: Fix the importer"]
    );
}

#[test]
fn a_long_objective_wraps_under_its_text() {
    let mut goal = goal_at(GoalStatus::Active, 0);
    goal.objective = "Make the importer idempotent and cover every path with tests".into();
    let lines = rows(&note(GoalEvent::Set { replaced: false }, Some(goal)), 30);
    assert!(lines.len() > 1, "{lines:?}");
    assert!(lines[0].starts_with("◎ Goal set"), "{lines:?}");
    for line in &lines[1..] {
        assert!(line.starts_with("  "), "hangs under the text: {lines:?}");
    }
    for line in &lines {
        assert!(cols(line) <= 30, "{line:?} is wider than 30");
    }
}

#[test]
fn a_multi_line_objective_keeps_its_lines() {
    let mut goal = goal_at(GoalStatus::Active, 0);
    goal.objective = "Fix the importer\n- keep the flags".into();
    assert_eq!(
        rows(&note(GoalEvent::Set { replaced: false }, Some(goal)), 80),
        [
            "◎ Goal set · 20 turns: Fix the importer",
            "  - keep the flags"
        ]
    );
}

#[test]
fn turns_after_the_first_show_their_counter() {
    assert!(
        rows(
            &note(
                GoalEvent::Turn { full: true },
                Some(goal_at(GoalStatus::Active, 1))
            ),
            80
        )
        .is_empty(),
        "the set line already said it"
    );
    assert_eq!(
        rows(
            &note(
                GoalEvent::Turn { full: false },
                Some(goal_at(GoalStatus::Active, 2))
            ),
            80
        ),
        ["◎ Goal turn 2 of 20"]
    );
    let mut unlimited = goal_at(GoalStatus::Active, 7);
    unlimited.max_turns = 0;
    assert_eq!(
        rows(&note(GoalEvent::Turn { full: false }, Some(unlimited)), 80),
        ["◎ Goal turn 7"]
    );
}

#[test]
fn each_stop_says_why_and_how_to_go_on() {
    for (event, status, expected) in [
        (
            GoalEvent::Resumed { granted: 0 },
            GoalStatus::Active,
            "◎ Goal resumed",
        ),
        (
            GoalEvent::Resumed { granted: 20 },
            GoalStatus::Active,
            "◎ Goal resumed · 20 more turns",
        ),
        (
            GoalEvent::Paused(PauseReason::User),
            GoalStatus::Paused,
            "◎ Goal paused — /goal resume continues it",
        ),
        (
            GoalEvent::Paused(PauseReason::Interrupted),
            GoalStatus::Paused,
            "◎ Goal paused · interrupted — /goal resume continues it",
        ),
        (
            GoalEvent::Paused(PauseReason::Failed),
            GoalStatus::Paused,
            "◎ Goal paused · the request failed — /goal resume continues it",
        ),
        (
            GoalEvent::Paused(PauseReason::Agent),
            GoalStatus::Paused,
            "◎ Goal paused · at your request — /goal resume continues it",
        ),
        (
            GoalEvent::Paused(PauseReason::ToolsOff),
            GoalStatus::Paused,
            "◎ Goal paused · tools are off — turn Tools on in /settings, then /goal resume",
        ),
        (
            GoalEvent::Paused(PauseReason::Reloaded),
            GoalStatus::Paused,
            "◎ Goal paused · the conversation was reloaded — /goal resume continues it",
        ),
        (
            GoalEvent::Paused(PauseReason::Rewound),
            GoalStatus::Paused,
            "◎ Goal paused · the conversation was rewound — /goal resume continues it",
        ),
        (
            GoalEvent::Blocked(BlockReason::Agent),
            GoalStatus::Blocked,
            "◎ Goal blocked · needs your input — /goal resume retries it",
        ),
        (
            GoalEvent::Blocked(BlockReason::Stalled),
            GoalStatus::Blocked,
            "◎ Goal blocked · 3 turns in a row ran no tool — /goal resume retries it",
        ),
        (
            GoalEvent::Limited,
            GoalStatus::Limited,
            "◎ Goal out of turns · 20 of 20 used — /goal resume grants more",
        ),
    ] {
        assert_eq!(
            rows(&note(event, Some(goal_at(status, 20))), 100),
            [expected],
            "{event:?}"
        );
    }
    assert_eq!(
        rows(&note(GoalEvent::Cleared, None), 80),
        ["◎ Goal cleared"]
    );
}

#[test]
fn an_achieved_goal_sums_its_turns_time_and_tokens() {
    let mut goal = goal_at(GoalStatus::Complete, 3);
    goal.secs = 252;
    goal.tokens = 63_900;
    assert_eq!(
        rows(&note(GoalEvent::Achieved, Some(goal)), 80),
        ["◎ Goal achieved · 3 turns · 4m 12s · 63.9k tokens"]
    );
    let mut one = goal_at(GoalStatus::Complete, 1);
    one.secs = 41;
    assert_eq!(
        rows(&note(GoalEvent::Achieved, Some(one)), 80),
        ["◎ Goal achieved · 1 turn · 41s"]
    );
}

#[test]
fn the_bullet_wears_the_events_colour() {
    let bullet = |note: &GoalNote| goal_note_lines(note, 80)[0].spans[0].style.fg;
    let active = Some(goal_at(GoalStatus::Active, 2));
    assert_eq!(
        bullet(&note(GoalEvent::Set { replaced: false }, active.clone())),
        Some(system_color())
    );
    assert_eq!(
        bullet(&note(GoalEvent::Turn { full: false }, active)),
        Some(system_color())
    );
    assert_eq!(
        bullet(&note(
            GoalEvent::Achieved,
            Some(goal_at(GoalStatus::Complete, 2))
        )),
        Some(bg_notice_ok_color())
    );
    assert_eq!(
        bullet(&note(
            GoalEvent::Paused(PauseReason::User),
            Some(goal_at(GoalStatus::Paused, 2))
        )),
        Some(bg_notice_waiting_color())
    );
    assert_eq!(
        bullet(&note(GoalEvent::Cleared, None)),
        Some(tool_dim_color())
    );
}

#[test]
fn a_goal_note_is_its_line_inline_and_a_first_turn_shows_none() {
    let mut first = note(
        GoalEvent::Turn { full: true },
        Some(goal_at(GoalStatus::Active, 1)),
    );
    first.text = "[Goal turn 1 of 20] Work toward the goal.".into();
    let history = [
        HistoryItem::Goal(note(
            GoalEvent::Set { replaced: false },
            Some(goal_at(GoalStatus::Active, 0)),
        )),
        HistoryItem::Goal(first),
        msg(Role::Assistant, "On it."),
    ];
    let inline: Vec<String> = conversation_lines(&history, 80, &PathDisplay::VERBATIM, true)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert_eq!(
        inline,
        [
            "◎ Goal set · 20 turns: Fix the importer",
            "",
            "● On it.",
            "",
        ],
        "the first turn's note is cell-less, spacer included"
    );
}

#[test]
fn the_transcript_shows_what_each_goal_turn_was_told() {
    let mut first = note(
        GoalEvent::Turn { full: true },
        Some(goal_at(GoalStatus::Active, 1)),
    );
    first.text = "[Goal turn 1 of 20] Work toward the goal.\nCall the tool when done.".into();
    let mut app = crate::app::App::new();
    app.history.push(HistoryItem::Goal(first));
    let lines = transcript_lines(&app, 80);
    let rows: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let at = rows
        .iter()
        .position(|row| row == "◎ Goal turn 1 of 20")
        .unwrap_or_else(|| panic!("a first turn's counter heads its prompt: {rows:?}"));
    assert_eq!(
        rows[at + 1..at + 3],
        [
            "  [Goal turn 1 of 20] Work toward the goal.",
            "  Call the tool when done.",
        ],
        "{rows:?}"
    );
    assert_eq!(
        lines[at + 1].spans.last().and_then(|span| span.style.fg),
        Some(tool_dim_color()),
        "the prompt is dim under its line"
    );
}
