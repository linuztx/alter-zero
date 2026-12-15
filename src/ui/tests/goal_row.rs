//! The goal's strip row (`docs/slash-commands/goal.md` *What the user
//! sees*): its words for each status, the row hanging off the status line
//! in a turn and sitting above the box at rest, and the strip reserving
//! exactly the rows it paints.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::goal::{Goal, GoalChange, GoalStatus};
use crate::ui::goal_row::{goal_lines, goal_row_label, goal_rows};
use crate::ui::theme::{TOOL_RESULT_PREFIX, tool_dim_color};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

/// A goal in `status` with `tokens` spent against `budget`, 6m 13s in.
fn goal(status: GoalStatus, budget: Option<u64>, tokens: u64) -> Goal {
    let mut goal = Goal::new("Ship it").expect("a valid objective");
    goal.status = status;
    goal.token_budget = budget;
    goal.tokens_used = tokens;
    goal.time_used_seconds = 373;
    goal
}

/// An app whose goal is `objective`, set through the real command.
fn app_with_goal(objective: &str) -> App {
    let mut app = App::new();
    app.input = TextArea::from_text(&format!("/goal {objective}"));
    app.on_key(key(KeyCode::Enter));
    assert!(app.goal().is_some());
    app
}

fn texts(lines: &[Line<'static>]) -> Vec<String> {
    lines.iter().map(plain).collect()
}

fn buffer(width: u16, height: u16) -> Buffer {
    Buffer::empty(Rect::new(0, 0, width, height))
}

fn row(buf: &Buffer, y: u16, width: u16) -> String {
    (0..width)
        .map(|x| buf[(x, y)].symbol().to_string())
        .collect::<String>()
        .trim_end()
        .to_string()
}

#[test]
fn an_active_goal_reads_its_clock_or_its_budget() {
    let active = goal(GoalStatus::Active, None, 38_200);
    assert_eq!(goal_row_label(&active, 373), "Pursuing goal (6m 13s)");
    assert_eq!(
        goal_row_label(&active, 0),
        "Pursuing goal (0s)",
        "codex's clock shows from the start"
    );
    let budgeted = goal(GoalStatus::Active, Some(80_000), 38_200);
    assert_eq!(
        goal_row_label(&budgeted, 373),
        "Pursuing goal (38.2k / 80k)"
    );
}

#[test]
fn a_goal_that_waits_says_how_to_go_on() {
    let paused = goal(GoalStatus::Paused, Some(80_000), 38_200);
    assert_eq!(goal_row_label(&paused, 373), "Goal paused (/goal resume)");
    let stalled = goal(GoalStatus::Blocked, None, 0);
    assert_eq!(goal_row_label(&stalled, 373), "Goal stalled (/goal resume)");
}

#[test]
fn a_goal_that_ended_says_how_it_ended() {
    let unmet = goal(GoalStatus::BudgetLimited, Some(80_000), 81_400);
    assert_eq!(
        goal_row_label(&unmet, 373),
        "Goal unmet (81.4k / 80k tokens)"
    );
    let abandoned = goal(GoalStatus::BudgetLimited, None, 81_400);
    assert_eq!(goal_row_label(&abandoned, 373), "Goal abandoned");
    let done = goal(GoalStatus::Complete, Some(80_000), 38_200);
    assert_eq!(goal_row_label(&done, 373), "Goal achieved (38.2k tokens)");
    let timed = goal(GoalStatus::Complete, None, 38_200);
    assert_eq!(goal_row_label(&timed, 373), "Goal achieved (6m 13s)");
}

#[test]
fn in_a_turn_the_row_hangs_off_the_status_line_dim() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    app.set_status_times(Duration::from_secs(12), None);
    let lines = goal_lines(&app, 80);
    assert_eq!(
        texts(&lines),
        vec![format!("{TOOL_RESULT_PREFIX}Pursuing goal (12s)")],
        "the clock runs with the turn"
    );
    for span in lines.iter().flat_map(|line| line.spans.iter()) {
        assert_eq!(span.style.fg, Some(tool_dim_color()), "{span:?}");
    }
}

#[test]
fn at_rest_the_row_sits_on_the_composers_inset_until_the_goal_is_done() {
    let mut app = app_with_goal("Ship it");
    app.input = TextArea::from_text("/goal pause");
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        texts(&goal_lines(&app, 80)),
        vec!["  Goal paused (/goal resume)"]
    );
    app.apply_goal_change(GoalChange::Status(GoalStatus::Complete));
    assert!(
        goal_lines(&app, 80).is_empty(),
        "finished work leaves the resting screen"
    );
    app.begin_stream();
    assert_eq!(
        texts(&goal_lines(&app, 80)),
        vec![format!("{TOOL_RESULT_PREFIX}Goal achieved (0s)")],
        "but the turn that finished it still says so"
    );
}

#[test]
fn there_is_no_row_without_a_goal_or_in_an_agent_view() {
    let mut app = App::new();
    app.begin_stream();
    assert_eq!(goal_rows(&app, 80), 0);
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    assert_eq!(goal_rows(&app, 80), 1);
    app.start_agent_group(
        false,
        &[crate::stream::AgentSpec {
            id: "a1".into(),
            description: "Fetch Warsaw".into(),
            agent_type: "general-purpose".into(),
            prompt: "warsaw?".into(),
            background: false,
            call_id: None,
            arguments: None,
        }],
    );
    assert_eq!(goal_rows(&app, 80), 1, "the main screen still shows it");
    app.open_agent_view("a1");
    assert_eq!(goal_rows(&app, 80), 0, "the status line there is another's");
}

#[test]
fn a_narrow_row_wraps_under_its_gutter() {
    let mut app = app_with_goal("Ship it");
    app.input = TextArea::from_text("/goal pause");
    app.on_key(key(KeyCode::Enter));
    app.begin_stream();
    let lines = goal_lines(&app, 20);
    let rows = texts(&lines);
    assert!(rows.len() > 1, "{rows:?}");
    assert!(rows[0].starts_with(TOOL_RESULT_PREFIX), "{rows:?}");
    let lead = " ".repeat(crate::ui::wrap::cols(TOOL_RESULT_PREFIX));
    assert!(
        rows[1..].iter().all(|row| row.starts_with(&lead)),
        "{rows:?}"
    );
    assert_eq!(goal_rows(&app, 20), u16::try_from(rows.len()).unwrap());
}

#[test]
fn the_strip_reserves_the_row_beside_the_others_in_its_slot() {
    let mut app = App::new();
    app.begin_stream();
    let without = hang_rows(&app, 80);
    app.input = TextArea::from_text("/goal Ship it");
    app.on_key(key(KeyCode::Enter));
    assert_eq!(hang_rows(&app, 80), without + 1, "one more row hangs");
}

#[test]
fn render_live_hangs_the_row_under_the_status_line() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    app.set_status_times(Duration::from_secs(3), None);
    let width = 60;
    let h = live_height(
        &app.input,
        width,
        24,
        true,
        0,
        hang_rows(&app, width),
        0,
        0,
        0,
        0,
        0,
    );
    let mut buf = buffer(width, h);
    render_live(buf.area, &mut buf, &app);
    assert!(row(&buf, 0, width).contains("esc to interrupt"));
    assert_eq!(row(&buf, 1, width), "  ⎿  Pursuing goal (3s)");
    assert_eq!(row(&buf, 2, width), "", "the status slot's gap");
    assert!(row(&buf, 3, width).starts_with('─'));
}

#[test]
fn render_live_paints_the_resting_row_above_the_box() {
    let mut app = app_with_goal("Ship it");
    app.input = TextArea::from_text("/goal pause");
    app.on_key(key(KeyCode::Enter));
    let width = 60;
    let rows = hang_rows(&app, width);
    assert_eq!(rows, 1);
    let h = live_height(&app.input, width, 24, false, 0, rows, 0, 0, 0, 0, 0);
    let mut buf = buffer(width, h);
    render_live(buf.area, &mut buf, &app);
    assert_eq!(row(&buf, 0, width), "  Goal paused (/goal resume)");
    assert_eq!(row(&buf, 1, width), "", "a gap clears the box's rule");
    assert!(row(&buf, 2, width).starts_with('─'));
}
