//! `/fork`: continue in a copy of the conversation, the original kept to
//! resume (`docs/sessions/fork.md`).

use super::*;

#[test]
fn slash_fork_mid_turn_is_rejected_with_a_toast() {
    // Codex refuses /fork while a task runs: the copy would be taken of a
    // conversation the stream is still writing.
    let mut app = App::new();
    app.record_user_message("explain the parser");
    app.begin_stream();
    type_chars(&mut app, "/fork");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(FORK_BUSY_NOTICE.to_string()),
    );
    assert!(app.turn_active(), "the running turn is untouched");
}

#[test]
fn slash_fork_with_nothing_said_is_rejected_with_a_toast() {
    // Codex wants a turn before it forks; and a conversation with no input
    // of the user's never lists in /resume, so neither it nor its copy could
    // be found again.
    let mut app = App::new();
    type_chars(&mut app, "/fork");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(FORK_EMPTY_NOTICE.to_string()),
    );
}

#[test]
fn slash_fork_when_idle_hands_the_loop_the_fork_and_changes_nothing_shown() {
    let mut app = App::new();
    exchange(&mut app, "explain the parser", "It is a Pratt parser.");
    let history = app.history.len();
    let generation = app.history_generation();
    type_chars(&mut app, "/fork");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::ForkConversation);
    // The fork is the conversation on screen, carried on: nothing in it
    // changes, and nothing the caches and the repaint key on moves.
    assert_eq!(app.history.len(), history);
    assert_eq!(app.history_generation(), generation);
    assert!(app.input.text().is_empty(), "the command was consumed");
    assert!(app.command_menu.is_none());
}
