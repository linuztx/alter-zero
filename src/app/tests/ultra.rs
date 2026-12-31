//! Codex's `ultra` in the session's state (`docs/llm/ultra.md`).

use super::*;
use crate::llm::persistent::{MODE_NOTE_LABEL, PersistentState, PersistentSupport};
use crate::llm::ultra::DELEGATION_NOTE_LABEL;

const MAX: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Max);
const ULTRA: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Ultra);

fn support() -> ReasoningSupport {
    ReasoningSupport {
        efforts: vec![
            ReasoningEffort::XHigh,
            ReasoningEffort::Max,
            ReasoningEffort::Ultra,
        ],
        ultra_effort: Some(ReasoningEffort::XHigh),
        ..trio_support()
    }
}

fn app_at(mode: ThinkingMode) -> App {
    let mut app = App::new();
    app.set_session_info("gpt-6-astra", "~/repo");
    app.set_thinking(Some((support(), mode)));
    app
}

fn told(app: &App) -> Vec<&str> {
    app.history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::HookNote(note) if note.label == DELEGATION_NOTE_LABEL => {
                Some(note.text.as_str())
            }
            _ => None,
        })
        .collect()
}

fn turn(app: &mut App, text: &str) {
    app.note_turn_modes();
    app.record_user_message(text);
}

#[test]
fn a_turn_at_ultra_is_told_to_delegate_once() {
    let mut app = app_at(MAX);
    turn(&mut app, "at max");
    assert!(app.history.len() == 1, "no other level says a word");
    app.set_thinking(Some((support(), ULTRA)));
    assert!(app.delegates());
    turn(&mut app, "go");
    turn(&mut app, "and again");
    assert_eq!(told(&app).len(), 1);
    let read: Vec<String> = crate::context::context_messages(&app.history)
        .into_iter()
        .map(|message| message.text)
        .collect();
    let read = read.join("\n");
    assert!(read.contains("Proactive multi-agent delegation is active."));
    assert!(read.ends_with("and again"), "{read}");
}

#[test]
fn leaving_ultra_is_told_at_the_next_turn() {
    let mut app = app_at(ULTRA);
    turn(&mut app, "go");
    app.set_thinking(Some((support(), MAX)));
    turn(&mut app, "alone now");
    turn(&mut app, "still alone");
    assert_eq!(told(&app).len(), 2);
    assert!(told(&app)[1].contains("no longer applies"));
}

#[test]
fn a_gateways_level_of_that_name_delegates_nothing() {
    let mut app = App::new();
    let gateway = ReasoningSupport {
        ultra_effort: None,
        ..support()
    };
    app.set_thinking(Some((gateway, ULTRA)));
    assert!(!app.delegates());
    turn(&mut app, "go");
    assert_eq!(app.history.len(), 1);
}

#[test]
fn persistent_mode_stands_in_for_ultra_too() {
    let mut app = app_at(ULTRA);
    turn(&mut app, "go");
    app.set_persistent(Some(PersistentState::new(
        PersistentSupport::default(),
        true,
    )));
    assert!(!app.delegates());
    turn(&mut app, "keep going");
    assert!(told(&app)[1].contains("no longer applies"));
    assert!(app.history.iter().any(|item| matches!(
        item, HistoryItem::HookNote(note) if note.label == MODE_NOTE_LABEL
    )));
}

#[test]
fn ctrl_t_never_lands_on_ultra_and_the_effort_page_does() {
    let mut app = app_at(MAX);
    assert_eq!(
        app.on_key(ctrl('t')),
        Action::SetThinking(ThinkingMode::Off)
    );
    assert!(app.open_effort_picker());
    app.on_key(key(KeyCode::End));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::SetThinking(ULTRA));
    assert!(app.delegates());
}

#[test]
fn the_toast_says_what_the_level_costs() {
    let app = app_at(ULTRA);
    assert_eq!(
        app.thinking_notice(ULTRA),
        "Thinking: ultra · highest usage"
    );
    assert_eq!(app.thinking_notice(MAX), "Thinking: max");
}

#[test]
fn the_instruction_outlives_a_compaction_and_no_summary_reads_it() {
    let mut app = app_at(ULTRA);
    turn(&mut app, "go");
    let summarized: String = crate::context::conversation_messages(&app.history)
        .iter()
        .map(|message| message.text.clone())
        .collect();
    assert_eq!(summarized, "go");
    app.begin_compact(false);
    app.push_chunk("It went well.");
    app.finish_compact(1).expect("a summary");
    assert_eq!(told(&app).len(), 2, "put back after the marker");
    turn(&mut app, "more");
    assert_eq!(told(&app).len(), 2, "so the next turn owes nothing");
}
