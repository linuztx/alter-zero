//! `/goal` (`docs/slash-commands/goal.md`): the typed command, the turn-end
//! decision, and the goal's state through interrupts, failures and rewinds.

use super::*;
use crate::goal::{DEFAULT_TURN_LIMIT, Goal, GoalEvent, GoalStatus, STALL_TURNS, note_text};

fn run(app: &mut App, line: &str) -> Action {
    type_str(app, line);
    app.on_key(key(KeyCode::Enter))
}

/// An app whose goal was just set, its first turn streaming.
fn working_on(objective: &str) -> App {
    let mut app = App::new();
    let action = run(&mut app, &format!("/goal {objective}"));
    assert!(matches!(action, Action::StartGoalTurn(_)), "{action:?}");
    app.settle_goal();
    app.begin_stream();
    app
}

/// End the running turn as `StreamDone` does — the reply, then the
/// summary that clears the status line — after it ran a tool when `worked`.
fn end_turn(app: &mut App, worked: bool) {
    if worked {
        app.start_tool("bash", "cargo test", None);
        app.end_tool("ok", true);
    }
    app.push_chunk("Progress.");
    app.finish_stream();
    let summary = app.take_turn_summary(1).expect("a turn was active");
    app.record_turn_summary(summary);
}

/// Start the goal's next turn, as the loop does at a turn end.
fn next_turn(app: &mut App) {
    assert!(app.continue_goal().is_some(), "the goal continues");
    app.settle_goal();
    app.begin_stream();
}

fn events(app: &App) -> Vec<GoalEvent> {
    app.history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::Goal(note) => Some(note.event),
            _ => None,
        })
        .collect()
}

fn settled_events(app: &mut App) -> Vec<GoalEvent> {
    app.settle_goal().iter().map(|note| note.event).collect()
}

fn status(app: &App) -> GoalStatus {
    app.goal().expect("a goal").status
}

#[test]
fn setting_a_goal_starts_its_first_turn_on_the_set_note() {
    let mut app = App::new();
    let action = run(&mut app, "/goal make the tests pass");
    let goal = app.goal().cloned().expect("a goal is set");
    assert_eq!(goal, Goal::new("make the tests pass", DEFAULT_TURN_LIMIT));
    let Action::StartGoalTurn(prompt) = action else {
        panic!("{action:?}")
    };
    assert_eq!(prompt, note_text(GoalEvent::Set, Some(&goal)));
    assert!(app.input.text().is_empty());
    // The note waits for the boundary, which records it with its cell.
    assert!(events(&app).is_empty());
    let settled = app.settle_goal();
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].event, GoalEvent::Set);
    assert_eq!(settled[0].text, prompt);
    assert_eq!(settled[0].goal.as_ref(), Some(&goal));
    assert_eq!(events(&app), [GoalEvent::Set]);
    assert!(app.settle_goal().is_empty(), "settled once");
}

#[test]
fn a_goal_takes_its_budget_from_settings_when_set_or_resumed() {
    let mut app = App::new();
    app.settings_mut().goal_turns = 5;
    run(&mut app, "/goal ship it");
    assert_eq!(app.goal().map(|goal| goal.limit), Some(5));
    app.settle_goal();
    run(&mut app, "/goal pause");
    app.settle_goal();
    // A change reaches the next resume, not the goal as it runs.
    app.settings_mut().goal_turns = 0;
    assert_eq!(app.goal().map(|goal| goal.limit), Some(5));
    run(&mut app, "/goal resume");
    assert_eq!(app.goal().map(|goal| goal.limit), Some(0), "no limit");
}

#[test]
fn the_typed_goal_line_is_recalled_like_a_message() {
    let mut app = App::new();
    run(&mut app, "/goal make the tests pass");
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "/goal make the tests pass");
}

#[test]
fn choosing_goal_in_the_menu_writes_the_command_to_finish() {
    let mut app = App::new();
    assert_eq!(run(&mut app, "/goal"), Action::None);
    assert_eq!(app.input.text(), "/goal ");
    assert!(app.command_menu.is_none());
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(crate::goal::status_line(None))
    );
}

#[test]
fn a_goal_is_neither_set_nor_resumed_mid_turn() {
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_stream();
    assert_eq!(
        run(&mut app, "/goal ship it"),
        Action::Toast(GOAL_BUSY_NOTICE.to_string())
    );
    assert!(app.goal().is_none());
    assert!(app.queued.is_empty(), "not queued as a message");
    assert!(app.turn_active(), "the running turn is untouched");

    let mut app = working_on("ship it");
    run(&mut app, "/goal pause");
    assert_eq!(
        run(&mut app, "/goal resume"),
        Action::Toast(GOAL_BUSY_NOTICE.to_string())
    );
    assert_eq!(status(&app), GoalStatus::Paused);
}

#[test]
fn status_shows_where_the_goal_stands() {
    let mut app = working_on("ship it");
    let goal = app.goal().cloned();
    assert_eq!(
        run(&mut app, "/goal status"),
        Action::Toast(crate::goal::status_line(goal.as_ref()))
    );
    assert_eq!(
        run(&mut app, "/goal   "),
        Action::Toast(crate::goal::status_line(goal.as_ref()))
    );
}

#[test]
fn pausing_mid_turn_stops_the_loop_now_and_notes_it_at_the_turn_end() {
    let mut app = working_on("ship it");
    assert_eq!(
        run(&mut app, "/goal pause"),
        Action::Toast(GOAL_PAUSED_NOTICE.to_string())
    );
    assert_eq!(status(&app), GoalStatus::Paused);
    assert!(app.turn_active(), "the running turn finishes");
    assert_eq!(events(&app), [GoalEvent::Set], "nothing recorded mid-turn");
    end_turn(&mut app, true);
    assert_eq!(settled_events(&mut app), [GoalEvent::Paused]);
    assert_eq!(app.continue_goal(), None);
    assert_eq!(events(&app), [GoalEvent::Set, GoalEvent::Paused]);
}

#[test]
fn tab_mid_turn_runs_a_goal_line_rather_than_queueing_it() {
    // Tab queues a draft as the next turn's message. A `/goal` line is a
    // command, so Tab runs it as Enter does — queued, it would reach the
    // model as text and the pause would never happen.
    let mut app = working_on("ship it");
    type_str(&mut app, "/goal pause");
    assert_eq!(
        app.on_key(key(KeyCode::Tab)),
        Action::Toast(GOAL_PAUSED_NOTICE.to_string())
    );
    assert!(app.queued.is_empty(), "nothing was queued");
    assert_eq!(app.input.text(), "");
    assert_eq!(status(&app), GoalStatus::Paused);
}

#[test]
fn pausing_between_turns_is_noted_at_once() {
    let mut app = working_on("ship it");
    end_turn(&mut app, true);
    assert_eq!(run(&mut app, "/goal pause"), Action::CommitGoalNotes);
    assert_eq!(settled_events(&mut app), [GoalEvent::Paused]);
    assert!(matches!(
        run(&mut app, "/goal pause"),
        Action::Toast(text) if text.contains("already paused")
    ));
}

#[test]
fn resume_restarts_a_stopped_goal_with_a_fresh_budget() {
    let mut app = working_on("ship it");
    run(&mut app, "/goal pause");
    end_turn(&mut app, true);
    app.settle_goal();
    let action = run(&mut app, "/goal resume");
    let goal = app.goal().cloned().expect("a goal");
    assert_eq!(
        (goal.status, goal.turns, goal.limit),
        (GoalStatus::Active, 2, 1 + DEFAULT_TURN_LIMIT)
    );
    let Action::StartGoalTurn(prompt) = action else {
        panic!("{action:?}")
    };
    assert_eq!(prompt, note_text(GoalEvent::Resumed, Some(&goal)));
    assert_eq!(settled_events(&mut app), [GoalEvent::Resumed]);
}

#[test]
fn control_words_with_nothing_to_act_on_say_so() {
    let mut app = App::new();
    for line in ["/goal pause", "/goal resume", "/goal clear"] {
        let action = run(&mut app, line);
        assert!(
            matches!(&action, Action::Toast(text) if text.starts_with("No goal")),
            "{line}: {action:?}"
        );
    }
    let mut app = working_on("ship it");
    app.report_goal(GoalStatus::Complete);
    end_turn(&mut app, true);
    app.settle_goal();
    for line in ["/goal pause", "/goal resume"] {
        let action = run(&mut app, line);
        assert!(
            matches!(&action, Action::Toast(text) if text.contains("achieved")),
            "{line}: {action:?}"
        );
    }
}

#[test]
fn clear_drops_the_goal_and_tells_the_model() {
    let mut app = working_on("ship it");
    end_turn(&mut app, true);
    assert_eq!(run(&mut app, "/goal clear"), Action::CommitGoalNotes);
    assert!(app.goal().is_none());
    let notes = app.settle_goal();
    assert_eq!(notes[0].event, GoalEvent::Cleared);
    assert_eq!(notes[0].goal, None);
    assert!(crate::reminder::is_reminder(&notes[0].text));
    assert_eq!(app.continue_goal(), None);
}

#[test]
fn clearing_mid_turn_lets_the_turn_finish() {
    let mut app = working_on("ship it");
    assert_eq!(
        run(&mut app, "/goal clear"),
        Action::Toast(GOAL_CLEARED_NOTICE.to_string())
    );
    assert!(app.goal().is_none());
    end_turn(&mut app, true);
    assert_eq!(settled_events(&mut app), [GoalEvent::Cleared]);
    assert_eq!(app.continue_goal(), None);
}

#[test]
fn a_turn_end_continues_an_active_goal() {
    let mut app = working_on("ship it");
    end_turn(&mut app, true);
    let prompt = app.continue_goal().expect("the next turn starts");
    let goal = app.goal().cloned().expect("a goal");
    assert_eq!((goal.status, goal.turns), (GoalStatus::Active, 2));
    assert_eq!(prompt, note_text(GoalEvent::Continued, Some(&goal)));
    let notes = app.settle_goal();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].event, GoalEvent::Continued);
    assert_eq!(notes[0].text, prompt);
    assert_eq!(notes[0].goal.as_ref(), Some(&goal));
}

#[test]
fn a_spent_budget_pauses_the_goal() {
    let mut app = working_on("ship it");
    for _ in 1..DEFAULT_TURN_LIMIT {
        end_turn(&mut app, true);
        next_turn(&mut app);
    }
    assert_eq!(app.goal().map(Goal::turn_label), Some("20/20".to_string()));
    end_turn(&mut app, true);
    assert_eq!(app.continue_goal(), None);
    assert_eq!(status(&app), GoalStatus::Paused);
    assert_eq!(settled_events(&mut app), [GoalEvent::BudgetSpent]);
}

#[test]
fn goal_turns_that_run_no_tool_block_the_goal() {
    let mut app = working_on("ship it");
    for _ in 1..STALL_TURNS {
        end_turn(&mut app, false);
        next_turn(&mut app);
    }
    end_turn(&mut app, false);
    assert_eq!(app.continue_goal(), None);
    assert_eq!(status(&app), GoalStatus::Blocked);
    assert_eq!(settled_events(&mut app), [GoalEvent::Stalled]);
}

#[test]
fn a_tool_call_breaks_the_stall_count() {
    let mut app = working_on("ship it");
    end_turn(&mut app, false);
    next_turn(&mut app);
    end_turn(&mut app, true);
    for _ in 0..STALL_TURNS - 1 {
        next_turn(&mut app);
        end_turn(&mut app, false);
    }
    // Two idle turns after the one that worked: still going.
    next_turn(&mut app);
    end_turn(&mut app, false);
    assert_eq!(app.continue_goal(), None, "the third idle one blocks");
    assert_eq!(status(&app), GoalStatus::Blocked);
}

#[test]
fn a_typed_message_breaks_the_stall_count() {
    let mut app = working_on("ship it");
    for _ in 1..STALL_TURNS {
        end_turn(&mut app, false);
        next_turn(&mut app);
    }
    end_turn(&mut app, false);
    // The user's queued message runs before the goal continues.
    app.record_user_message("also update the docs");
    app.begin_stream();
    end_turn(&mut app, false);
    assert!(app.continue_goal().is_some());
}

#[test]
fn a_resumed_goal_counts_its_stall_afresh() {
    let mut app = working_on("ship it");
    for _ in 1..STALL_TURNS {
        end_turn(&mut app, false);
        next_turn(&mut app);
    }
    end_turn(&mut app, false);
    app.continue_goal();
    app.settle_goal();
    assert_eq!(status(&app), GoalStatus::Blocked);
    assert!(matches!(
        run(&mut app, "/goal resume"),
        Action::StartGoalTurn(_)
    ));
    app.settle_goal();
    app.begin_stream();
    end_turn(&mut app, false);
    assert!(
        app.continue_goal().is_some(),
        "one idle turn since the resume"
    );
}

#[test]
fn esc_on_a_goal_turn_pauses_the_goal() {
    let mut app = working_on("ship it");
    app.push_chunk("Working");
    assert!(app.interrupt_turn(3).is_some());
    assert_eq!(status(&app), GoalStatus::Paused);
    let notes = app.settle_goal();
    assert_eq!(notes[0].event, GoalEvent::Interrupted);
    assert!(crate::reminder::is_reminder(&notes[0].text));
    assert_eq!(app.continue_goal(), None);
}

#[test]
fn esc_before_a_goal_turn_shows_anything_undoes_no_earlier_message() {
    // The early-Esc undo pulls a turn's own submission back into the
    // composer. A goal turn has none — its prompt is the goal note, already
    // in history — so the user's earlier message stays put and the
    // interrupt is kept like any turn that had begun.
    let mut app = App::new();
    exchange(&mut app, "first", "Done.");
    let action = run(&mut app, "/goal ship it");
    assert!(matches!(action, Action::StartGoalTurn(_)), "{action:?}");
    app.settle_goal();
    app.begin_stream();
    assert!(matches!(
        app.interrupt_turn(0),
        Some(InterruptedTurn::Kept { .. })
    ));
    assert_eq!(app.input.text(), "", "nothing was pulled back");
    assert_eq!(message_at(&app, 0).text, "first");
    assert_eq!(status(&app), GoalStatus::Paused);
}

#[test]
fn a_failed_goal_turn_pauses_the_goal() {
    let mut app = working_on("ship it");
    app.push_chunk("Working");
    app.fail_stream("connection reset");
    assert_eq!(status(&app), GoalStatus::Paused);
    assert_eq!(settled_events(&mut app), [GoalEvent::Failed]);
    assert_eq!(app.continue_goal(), None);
}

#[test]
fn the_models_report_ends_the_loop_and_is_noted_at_the_turn_end() {
    for reported in [
        GoalStatus::Complete,
        GoalStatus::Blocked,
        GoalStatus::Paused,
    ] {
        let mut app = working_on("ship it");
        app.report_goal(reported);
        assert_eq!(status(&app), reported);
        assert_eq!(events(&app), [GoalEvent::Set], "nothing recorded mid-turn");
        end_turn(&mut app, true);
        let notes = app.settle_goal();
        assert_eq!(notes[0].event, GoalEvent::Reported);
        assert_eq!(
            notes[0].text, "",
            "the tool's result already told the model"
        );
        assert_eq!(app.continue_goal(), None);
    }
}

#[test]
fn a_report_with_no_goal_set_is_ignored() {
    let mut app = App::new();
    app.record_user_message("hi");
    app.begin_stream();
    app.report_goal(GoalStatus::Complete);
    assert!(app.goal().is_none());
    end_turn(&mut app, true);
    assert!(app.settle_goal().is_empty());
}

#[test]
fn a_resumed_session_brings_an_active_goal_back_paused() {
    let mut app = working_on("ship it");
    end_turn(&mut app, true);
    next_turn(&mut app);
    end_turn(&mut app, true);
    let mut resumed = App::new();
    resumed.load_session(app.history.clone());
    let goal = resumed.goal().cloned().expect("the goal comes back");
    assert_eq!((goal.status, goal.turns), (GoalStatus::Paused, 2));
    assert!(
        resumed.settle_goal().is_empty(),
        "no note is written for it"
    );
    assert!(resumed.continue_goal().is_none());

    run(&mut app, "/goal clear");
    app.settle_goal();
    let mut resumed = App::new();
    resumed.load_session(app.history.clone());
    assert!(resumed.goal().is_none(), "a cleared goal stays cleared");
}

#[test]
fn clear_command_drops_the_goal_and_its_waiting_notes() {
    let mut app = working_on("ship it");
    run(&mut app, "/goal pause");
    end_turn(&mut app, true);
    run(&mut app, "/clear");
    assert!(app.goal().is_none());
    assert!(app.settle_goal().is_empty());
}
