//! Quitting while another conversation runs asks first
//! (`docs/sessions/background-conversations.md` *Quitting*): the
//! confirmation page, `/archive`'s shape, and every way to quit that it
//! stands in front of.

use super::*;

use std::time::Duration;

/// A conversation in the background: `running` while it has work.
fn background(id: u64, running: bool) -> BackgroundConversation {
    BackgroundConversation {
        id,
        title: format!("Conversation {id}"),
        state: if running {
            ConversationState::Working
        } else {
            ConversationState::Ready
        },
        runtime: Duration::ZERO,
        waiting: None,
        agents: 0,
        shells: 0,
        running,
        turn_running: running,
        failed: false,
        path: None,
    }
}

/// An app with two conversations running in the background and one idle.
fn busy_app() -> App {
    let mut app = App::new();
    app.set_background_conversations(vec![
        background(1, true),
        background(2, true),
        background(3, false),
    ]);
    app
}

/// The highlighted answer's index.
fn selected(app: &App) -> usize {
    app.quit_confirm
        .as_ref()
        .expect("the page is open")
        .selected
}

#[test]
fn only_running_conversations_count() {
    assert_eq!(busy_app().running_conversations(), 2);
    assert_eq!(App::new().running_conversations(), 0);
}

#[test]
fn ctrl_c_quits_at_once_with_nothing_running_elsewhere() {
    let mut app = App::new();
    app.set_background_conversations(vec![background(3, false)]);
    assert_eq!(app.on_key(ctrl('c')), Action::Quit);
    assert!(app.quit_confirm.is_none());
}

#[test]
fn ctrl_c_asks_first_while_another_conversation_runs() {
    let mut app = busy_app();
    assert_eq!(app.on_key(ctrl('c')), Action::None);
    assert_eq!(selected(&app), 0, "the highlight starts on Stay");
}

#[test]
fn esc_and_slash_quit_ask_first_too() {
    let mut app = busy_app();
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.quit_confirm.is_some(), "Esc on an empty composer");

    let mut app = busy_app();
    type_chars(&mut app, "/quit");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.quit_confirm.is_some(), "/quit");
}

#[test]
fn the_open_elsewhere_notice_asks_first_too() {
    let mut app = busy_app();
    app.show_open_elsewhere();
    assert_eq!(app.on_key(key(KeyCode::Char('q'))), Action::None);
    assert!(app.quit_confirm.is_some());
}

#[test]
fn enter_straight_away_stays() {
    let mut app = busy_app();
    app.open_quit_confirm();
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.quit_confirm.is_none(), "answered, the page closes");
}

#[test]
fn the_second_answer_quits() {
    let mut app = busy_app();
    app.open_quit_confirm();
    app.on_key(key(KeyCode::Down));
    assert_eq!(selected(&app), 1);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Quit);

    let mut app = busy_app();
    app.open_quit_confirm();
    assert_eq!(
        app.on_key(key(KeyCode::Char('2'))),
        Action::Quit,
        "a digit picks its row"
    );
    let mut app = busy_app();
    app.open_quit_confirm();
    assert_eq!(app.on_key(key(KeyCode::Char('1'))), Action::None);
    assert!(app.quit_confirm.is_none());
}

#[test]
fn up_and_down_wrap_and_home_and_end_jump() {
    let mut app = busy_app();
    app.open_quit_confirm();
    app.on_key(key(KeyCode::Up));
    assert_eq!(selected(&app), 1, "↑ wraps");
    app.on_key(key(KeyCode::Down));
    assert_eq!(selected(&app), 0, "↓ wraps");
    app.on_key(key(KeyCode::End));
    assert_eq!(selected(&app), 1);
    app.on_key(key(KeyCode::Home));
    assert_eq!(selected(&app), 0);
}

#[test]
fn esc_and_ctrl_c_close_the_page_and_stay() {
    for close in [key(KeyCode::Esc), ctrl('c')] {
        let mut app = busy_app();
        app.open_quit_confirm();
        assert_eq!(app.on_key(close), Action::None);
        assert!(app.quit_confirm.is_none(), "{close:?} closed it");
    }
}

#[test]
fn the_page_owns_every_other_key() {
    let mut app = busy_app();
    app.open_quit_confirm();
    type_chars(&mut app, "hello?/@");
    assert!(app.quit_confirm.is_some());
    assert_eq!(app.input.text(), "");
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none());
}

#[test]
fn opening_closes_the_bands_and_a_primed_backtrack() {
    let mut app = busy_app();
    app.shortcuts_open = true;
    app.backtrack.primed = true;
    app.open_quit_confirm();
    assert!(!app.shortcuts_open);
    assert!(!app.backtrack.primed);
}
