//! The `/goal` cells and the footer's goal segment
//! (`docs/slash-commands/goal.md` *On screen*).

use super::*;
use crate::app::GoalNote;
use crate::goal::{Goal, GoalEvent, GoalStatus};
use crate::ui::goal_cell::goal_note_full_cell;
use crate::ui::theme::{goal_achieved_color, goal_color, goal_stopped_color};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn goal(status: GoalStatus, turns: u32, limit: u32) -> Goal {
    Goal {
        objective: "make the tests pass".to_string(),
        status,
        turns,
        limit,
    }
}

fn note(event: GoalEvent, goal: Option<Goal>) -> GoalNote {
    GoalNote {
        event,
        goal,
        text: String::new(),
        timestamp: String::new(),
    }
}

fn cell(event: GoalEvent, goal: Option<Goal>) -> String {
    goal_note_lines(&note(event, goal), 80)
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn each_event_has_its_line() {
    let active = || Some(goal(GoalStatus::Active, 1, 20));
    let paused = || Some(goal(GoalStatus::Paused, 3, 20));
    let blocked = || Some(goal(GoalStatus::Blocked, 3, 20));
    assert_eq!(
        cell(GoalEvent::Set, active()),
        "● Goal set: make the tests pass"
    );
    assert_eq!(
        cell(GoalEvent::Resumed, Some(goal(GoalStatus::Active, 4, 23))),
        "● Goal resumed (turn 4/23): make the tests pass"
    );
    assert_eq!(
        cell(GoalEvent::Continued, Some(goal(GoalStatus::Active, 3, 20))),
        "↻ Continuing toward the goal (turn 3/20)"
    );
    assert_eq!(
        cell(GoalEvent::Paused, paused()),
        "● Goal paused · /goal resume to continue"
    );
    assert_eq!(
        cell(GoalEvent::Interrupted, paused()),
        "● Goal paused: the turn was interrupted · /goal resume to continue"
    );
    assert_eq!(
        cell(GoalEvent::Failed, paused()),
        "● Goal paused: the turn failed · /goal resume to continue"
    );
    assert_eq!(
        cell(
            GoalEvent::BudgetSpent,
            Some(goal(GoalStatus::Paused, 20, 20))
        ),
        "● Goal paused: its 20-turn budget is spent · /goal resume to continue"
    );
    assert_eq!(
        cell(GoalEvent::Stalled, blocked()),
        "● Goal blocked: 3 turns in a row ran no tool · /goal resume to continue"
    );
    assert_eq!(
        cell(GoalEvent::Reported, blocked()),
        "● Goal blocked: the agent needs you · /goal resume to continue"
    );
    assert_eq!(
        cell(GoalEvent::Reported, paused()),
        "● Goal paused by the agent · /goal resume to continue"
    );
    assert_eq!(
        cell(GoalEvent::Reported, Some(goal(GoalStatus::Complete, 3, 20))),
        "✔ Goal achieved in 3 turns"
    );
    assert_eq!(
        cell(GoalEvent::Reported, Some(goal(GoalStatus::Complete, 1, 20))),
        "✔ Goal achieved in 1 turn"
    );
    assert_eq!(cell(GoalEvent::Cleared, None), "● Goal cleared");
}

#[test]
fn a_long_objective_wraps_under_its_bullet() {
    let mut long = goal(GoalStatus::Active, 1, 20);
    long.objective = "word ".repeat(30).trim_end().to_string();
    let lines = goal_note_lines(&note(GoalEvent::Set, Some(long)), 40);
    assert!(lines.len() > 1, "{lines:?}");
    for line in &lines {
        assert!(cols(&plain(line)) <= 40, "{:?}", plain(line));
    }
    for line in &lines[1..] {
        assert!(
            plain(line).starts_with("  "),
            "hangs under the bullet: {line:?}"
        );
    }
}

#[test]
fn the_cells_take_the_goal_colours() {
    let set = goal_note_lines(
        &note(GoalEvent::Set, Some(goal(GoalStatus::Active, 1, 20))),
        80,
    );
    assert_eq!(set[0].spans[0].style.fg, Some(goal_color()));
    let paused = goal_note_lines(
        &note(GoalEvent::Paused, Some(goal(GoalStatus::Paused, 1, 20))),
        80,
    );
    assert_eq!(paused[0].spans[0].style.fg, Some(goal_stopped_color()));
    let done = goal_note_lines(
        &note(GoalEvent::Reported, Some(goal(GoalStatus::Complete, 2, 20))),
        80,
    );
    assert_eq!(done[0].spans[0].style.fg, Some(goal_achieved_color()));
}

#[test]
fn the_plain_text_is_the_cell_without_its_colours() {
    let set = note(GoalEvent::Set, Some(goal(GoalStatus::Active, 1, 20)));
    assert_eq!(goal_note_text(&set), "● Goal set: make the tests pass");
}

fn set_goal(app: &mut App, objective: &str) {
    for c in format!("/goal {objective}").chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
}

fn footer_text(app: &App) -> String {
    plain(&footer_line(app, 120))
}

#[test]
fn the_footer_counts_an_active_goals_turns() {
    let mut app = with_session();
    assert!(!footer_text(&app).contains("goal"), "no goal, no segment");
    set_goal(&mut app, "ship it");
    let line = footer_line(&app, 120);
    assert!(
        footer_text(&app).ends_with(" · goal 1/20"),
        "{:?}",
        footer_text(&app)
    );
    let segment = line.spans.last().expect("the goal segment");
    assert_eq!(segment.content, "goal 1/20");
    assert_eq!(segment.style.fg, Some(goal_color()));
}

#[test]
fn the_footer_says_when_the_goal_waits_for_the_user() {
    let mut app = with_session();
    set_goal(&mut app, "ship it");
    set_goal(&mut app, "pause");
    let line = footer_line(&app, 120);
    let segment = line.spans.last().expect("the goal segment");
    assert_eq!(segment.content, "goal paused");
    assert_eq!(segment.style.fg, Some(goal_stopped_color()));
    app.report_goal(GoalStatus::Complete);
    assert!(
        !footer_text(&app).contains("goal"),
        "an achieved goal leaves the footer"
    );
}

#[test]
fn the_transcript_shows_what_the_model_read_under_the_cell() {
    let mut set = note(GoalEvent::Set, Some(goal(GoalStatus::Active, 1, 20)));
    set.text = "<system-reminder>\nWork toward it.\n</system-reminder>".to_string();
    let (rows, header) = goal_note_full_cell(&set, 80);
    assert_eq!(header, 1);
    let text: Vec<String> = rows.iter().map(plain).collect();
    assert_eq!(text[0], "● Goal set: make the tests pass");
    assert!(
        text[1..].iter().any(|row| row.contains("Work toward it.")),
        "{text:?}"
    );
    assert!(
        text[1..].iter().all(|row| row.starts_with("  ")),
        "{text:?}"
    );
    // A note that told the model nothing is its cell alone.
    let paused = note(GoalEvent::Paused, Some(goal(GoalStatus::Paused, 1, 20)));
    assert_eq!(
        goal_note_full_cell(&paused, 80).0,
        goal_note_lines(&paused, 80)
    );
}
