//! The offline goal demo (`docs/slash-commands/goal.md` *The offline demo*):
//! one goal turn whose `update_goal` call resolves on the session's shared
//! goal registry through the real executor.

use std::time::Duration;

use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::goal::{CREATE_GOAL_TOOL, GoalRegistry, GoalStatus, continuation_note};
use crate::stream::dummy::script::HANDOFF;

/// A registry holding a fresh active goal for `objective`, and the note a
/// goal turn for it opens on.
fn goal_set(objective: &str) -> (GoalRegistry, String) {
    let goals = GoalRegistry::new();
    goals
        .run_tool(
            CREATE_GOAL_TOOL,
            &serde_json::json!({ "objective": objective }).to_string(),
        )
        .expect("a goal is set");
    let note = continuation_note(goals.snapshot().goal.as_ref().expect("the goal"));
    (goals, note)
}

/// Every event the demo sends for `note` with `goals` attached, through its
/// `StreamDone`.
fn play(goals: &GoalRegistry, note: String, cancel: CancelToken) -> Vec<StreamEvent> {
    let dummy = DummyAi::with_startup_delay(Duration::ZERO)
        .unpaced()
        .with_goals(goals.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(note, vec![], vec![], tx, cancel);
    let mut events = Vec::new();
    while let Some(event) = rx.blocking_recv() {
        let done = matches!(event, StreamEvent::StreamDone);
        events.push(event);
        if done {
            break;
        }
    }
    handle.join().expect("the demo's thread");
    events
}

/// The calls the turn started, by display name and header.
fn started(events: &[StreamEvent]) -> Vec<(String, String)> {
    events
        .iter()
        .filter_map(|event| match event {
            StreamEvent::ToolStart { name, args, .. } => Some((name.clone(), args.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_goal_demo_checks_the_work_then_completes_the_goal_through_the_real_executor() {
    // A goal turn offline: the work is checked first — the completion audit
    // the note asks for — then `update_goal` runs against the very registry
    // the loop adopts from when the cell resolves, so `/goal <anything>`
    // ends on `Goal achieved` with no provider (smoke phase 193).
    let (goals, note) = goal_set("make about.py print its author");
    let events = play(&goals, note, CancelToken::new());
    assert_eq!(
        started(&events),
        vec![
            ("Read".to_string(), "about.py".to_string()),
            ("UpdateGoal".to_string(), "complete".to_string()),
        ],
        "the state is read before the goal is called done"
    );
    // Resolved the way the live loop resolves a goal call: the cell shows
    // how the goal stands, the model reads the goal as JSON.
    let (display, result) = events
        .iter()
        .find_map(|event| match event {
            StreamEvent::ToolAnswered {
                display, result, ..
            } => Some((display.clone(), result.clone())),
            _ => None,
        })
        .expect("the goal call resolved with its two texts");
    assert_eq!(display, "Goal complete");
    let answer: serde_json::Value = serde_json::from_str(&result).expect("JSON");
    assert_eq!(answer["goal"]["status"], "complete");
    assert_eq!(
        goals.snapshot().goal.expect("the goal").status,
        GoalStatus::Complete,
        "the shared goal is complete: what the loop adopts"
    );
    let text = chunk_text(&events);
    assert!(
        text.trim_end().ends_with(HANDOFF),
        "the demo closes on the hand-off: {text}"
    );
}

#[test]
fn a_goal_cleared_while_the_demo_worked_leaves_it_nothing_to_complete() {
    // `/goal clear` mid-turn empties the registry before the demo's call
    // runs: the call is refused as the real executor refuses it, red, and
    // the reply says what happened before it hands off.
    let (_, note) = goal_set("make about.py print its author");
    let events = play(&GoalRegistry::new(), note, CancelToken::new());
    let refusal = events
        .iter()
        .find_map(|event| match event {
            StreamEvent::ToolEnd {
                output, ok: false, ..
            } => Some(output.clone()),
            _ => None,
        })
        .expect("the goal call resolved red");
    assert_eq!(
        refusal,
        "cannot update goal because this session has no goal"
    );
    let text = chunk_text(&events);
    assert!(text.contains("cleared"), "the reply says why: {text}");
    assert!(
        text.trim_end().ends_with(HANDOFF),
        "the demo closes on the hand-off: {text}"
    );
}

#[test]
fn an_interrupted_goal_demo_never_completes_the_goal() {
    // Esc on a goal turn pauses the goal (docs/slash-commands/goal.md
    // *Goal turns*); the demo, cancelled before its call, must not have
    // completed it behind the user's back.
    let (goals, note) = goal_set("make about.py print its author");
    let cancel = CancelToken::new();
    cancel.cancel();
    let dummy = DummyAi::with_startup_delay(Duration::ZERO)
        .unpaced()
        .with_goals(goals.clone());
    let (tx, mut rx) = unbounded_channel();
    dummy
        .spawn(note, vec![], vec![], tx, cancel)
        .join()
        .expect("the demo's thread");
    assert!(rx.try_recv().is_err(), "a cancelled turn sends nothing");
    assert_eq!(
        goals.snapshot().goal.expect("the goal").status,
        GoalStatus::Active
    );
}
