//! A ChatGPT model's `ultra`: a level that is its conversation's own, and the
//! notes that have the model hand work to subagents (`docs/llm/ultra.md`).

use super::persistent::{compact_in_background, notes, turn};
use super::*;
use crate::context::{context_messages, conversation_messages};
use crate::llm::reasoning::LevelDescriptions;
use crate::mode_notes::Mode;

const ON: &str = Mode::Delegation.label(true);
const OFF: &str = Mode::Delegation.label(false);

const HIGH: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::High);
const MAX: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Max);
const ULTRA: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Ultra);

/// A ladder as a ChatGPT record lists it, persistent mode and `ultra` in it.
fn support() -> ReasoningSupport {
    ReasoningSupport {
        efforts: vec![
            ReasoningEffort::Medium,
            ReasoningEffort::High,
            ReasoningEffort::Max,
            ReasoningEffort::Ultra,
        ],
        descriptions: Some(LevelDescriptions::new([(
            ULTRA,
            "Maximum reasoning with automatic task delegation".to_string(),
        )])),
        can_persist: Some(true),
        ultra_effort: Some(ReasoningEffort::XHigh),
        ..trio_support()
    }
}

/// A session on that model, at `mode`.
fn app_at(mode: ThinkingMode) -> App {
    let mut app = App::new();
    app.set_session_info("gpt-6.3-astra", "~/repo");
    app.set_thinking(Some((support(), mode)));
    app
}

/// Choose the level at the top of the `/effort` page.
fn choose_the_top(app: &mut App) -> Action {
    assert!(app.open_effort_picker());
    app.on_key(key(KeyCode::End));
    app.on_key(key(KeyCode::Enter))
}

/// A session that ran at `high` until `ultra` was chosen.
fn ultra_app() -> App {
    let mut app = app_at(HIGH);
    assert_eq!(choose_the_top(&mut app), Action::SetThinking(ULTRA));
    app
}

fn mode(app: &App) -> ThinkingMode {
    app.thinking.as_ref().expect("a model that thinks").mode
}

// ===== choosing it =====

#[test]
fn the_effort_page_chooses_ultra_and_the_toast_names_its_cost() {
    let app = ultra_app();
    assert_eq!(mode(&app), ULTRA);
    assert_eq!(
        app.thinking_notice(ULTRA),
        "Thinking: ultra — Maximum reasoning with automatic task delegation · highest usage"
    );
}

#[test]
fn ctrl_t_never_lands_on_ultra() {
    let mut app = app_at(MAX);
    let next = app.on_key(ctrl('t'));
    assert_eq!(next, Action::SetThinking(ThinkingMode::Off));
}

#[test]
fn without_tools_there_is_nobody_to_hand_work_to() {
    // `agent` is one of the tools that the setting withholds, so a model told
    // to delegate would call what it is not offered. The level stays.
    let mut app = ultra_app();
    turn(&mut app, "audit the modules");
    app.settings_mut().tools = false;
    assert!(!app.delegates());
    assert_eq!(mode(&app), ULTRA);
    turn(&mut app, "sum up what you found");
    assert_eq!(notes(&app), [ON, OFF]);
    app.settings_mut().tools = true;
    turn(&mut app, "and the tests");
    assert_eq!(notes(&app), [ON, OFF, ON]);
}

// ===== how long it lasts =====

#[test]
fn a_new_conversation_starts_at_the_level_under_ultra() {
    // As codex has it: chosen for one job, and nothing that comes after it is
    // put to spending a plan that fast.
    let mut app = ultra_app();
    turn(&mut app, "audit the modules");
    app.clear_conversation();
    assert_eq!(mode(&app), HIGH);
    turn(&mut app, "hi");
    assert!(notes(&app).is_empty(), "{:?}", notes(&app));
    // Any other level is the session's, and stays.
    let mut app = app_at(MAX);
    app.clear_conversation();
    assert_eq!(mode(&app), MAX);
}

#[test]
fn a_conversation_taken_up_at_ultra_leaves_the_sessions_level_under_it() {
    // What the boundary injects on a resume, and what it saves as the default.
    let mut app = app_at(HIGH);
    app.set_thinking(Some((support(), ULTRA)));
    assert_eq!(mode(&app), ULTRA);
    assert_eq!(app.thinking.as_ref().unwrap().lasting, HIGH);
    app.clear_conversation();
    assert_eq!(mode(&app), HIGH);
}

#[test]
fn a_level_the_boundary_restores_is_taken_only_where_the_model_has_it() {
    // The conversation the session is on already, say, taken up again.
    let mut app = ultra_app();
    app.clear_conversation();
    app.set_level(ULTRA);
    assert_eq!(mode(&app), ULTRA);
    app.set_level(ThinkingMode::Effort(ReasoningEffort::Minimal));
    assert_eq!(mode(&app), ULTRA, "not a level of this model's");
    let mut none = App::new();
    none.set_level(ULTRA);
    assert!(none.thinking.is_none());
}

// ===== what the model is told =====

#[test]
fn a_turn_at_ultra_opens_on_the_instruction_to_delegate_once() {
    let mut app = ultra_app();
    turn(&mut app, "audit the modules");
    turn(&mut app, "and the tests");
    assert_eq!(notes(&app), [ON]);
    let context = context_messages(&app.history);
    let opening = &context[0].text;
    assert!(opening.contains("`agent` tool"), "{opening}");
    assert!(opening.ends_with("audit the modules"), "{opening}");
}

#[test]
fn leaving_ultra_takes_the_instruction_back_once() {
    let mut app = ultra_app();
    turn(&mut app, "audit the modules");
    app.on_key(ctrl('t'));
    turn(&mut app, "thanks");
    turn(&mut app, "bye");
    assert_eq!(notes(&app), [ON, OFF]);
    // Chosen and left between two turns, it is never mentioned.
    let mut app = ultra_app();
    app.on_key(ctrl('t'));
    turn(&mut app, "hi");
    assert!(notes(&app).is_empty());
}

#[test]
fn another_providers_ultra_is_a_level_like_the_rest() {
    let mut app = app_at(HIGH);
    let gateway = ReasoningSupport {
        ultra_effort: None,
        ..support()
    };
    app.set_thinking(Some((gateway, ULTRA)));
    turn(&mut app, "audit the modules");
    assert!(notes(&app).is_empty());
    app.clear_conversation();
    assert_eq!(mode(&app), ULTRA, "the session's, as any level is");
}

#[test]
fn persistent_mode_stands_in_for_ultra() {
    // The request carries one or the other, never both, as in codex.
    let mut app = ultra_app();
    turn(&mut app, "audit the modules");
    app.set_persistent(true);
    turn(&mut app, "watch the deploy");
    let on = Mode::Persistent.label(true);
    assert_eq!(notes(&app), [ON, OFF, on]);
    app.set_persistent(false);
    turn(&mut app, "audit the tests");
    assert_eq!(notes(&app)[3..], [Mode::Persistent.label(false), ON]);
}

#[test]
fn an_undone_message_takes_every_note_it_came_with() {
    let mut app = ultra_app();
    turn(&mut app, "audit the modules");
    app.set_persistent(true);
    app.sync_mode_notes();
    app.record_user_message("watch the deploy");
    app.begin_stream();
    assert_eq!(notes(&app).len(), 3);
    assert_eq!(app.interrupt_turn(1), Some(InterruptedTurn::Undone));
    assert_eq!(notes(&app), [ON], "the turn before keeps its own");
}

#[test]
fn an_instruction_a_background_summary_dropped_is_restated_behind_it() {
    let mut app = ultra_app();
    app.sync_mode_notes();
    app.record_user_message("audit the modules");
    app.begin_stream();
    compact_in_background(&mut app);
    assert_eq!(notes(&app), [ON, ON]);
    app.push_chunk("done");
    app.finish_stream();
    app.end_turn(1);
    turn(&mut app, "and the tests");
    assert_eq!(notes(&app), [ON, ON], "and the next turn adds none");
}

#[test]
fn the_summarizer_never_reads_it() {
    let mut app = ultra_app();
    turn(&mut app, "audit the modules");
    let read = conversation_messages(&app.history);
    assert!(
        read.iter()
            .all(|message| !message.text.contains("delegation")),
        "{read:#?}"
    );
}
