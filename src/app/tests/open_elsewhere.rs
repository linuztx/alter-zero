//! The notice a conversation open in another app shows in place of the
//! composer (`docs/sessions/session-lock.md`).

use super::*;

/// An app showing the notice over a snapshot of one exchange, with a draft
/// held in the hidden composer — the read-only view as the boundary leaves it.
fn locked_app() -> App {
    let mut app = App::new();
    exchange(&mut app, "fix the build", "Fixed.");
    app.input = TextArea::from_text("half-typed");
    app.show_open_elsewhere();
    app
}

// ===== the words =====

#[test]
fn the_notice_says_where_the_conversation_is_and_what_to_do() {
    // codex's wording, the retry key named in both lines it is offered in.
    assert_eq!(
        OPEN_ELSEWHERE_TITLE,
        "This conversation is open in another app"
    );
    assert_eq!(
        OPEN_ELSEWHERE_BODY,
        "Close it there and press R to continue here."
    );
    assert_eq!(STILL_OPEN_ELSEWHERE_NOTICE, "Still open in another app");
    // A fork changes nothing on screen but the composer's return, so the
    // toast says what happened to the conversation.
    assert_eq!(
        FORKED_OPEN_ELSEWHERE_NOTICE,
        "Continuing here as a new conversation"
    );
}

// ===== showing it =====

#[test]
fn showing_the_notice_keeps_the_draft_and_closes_the_bands_that_share_the_composer() {
    let mut app = App::new();
    app.input = TextArea::from_text("/res");
    app.shortcuts_open = true;
    app.show_open_elsewhere();
    assert!(app.open_elsewhere.is_some());
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none());
    assert!(app.file_search.is_none());
    assert!(app.skill_picker.is_none());
    // The draft waits in the hidden composer for when it returns (codex).
    assert_eq!(app.input.text(), "/res");
}

#[test]
fn a_new_app_shows_no_notice() {
    assert!(App::new().open_elsewhere.is_none());
}

// ===== the keys =====

#[test]
fn r_retries_and_the_notice_stays_until_the_boundary_has_an_answer() {
    for retry in ['r', 'R'] {
        let mut app = locked_app();
        assert_eq!(
            app.on_key(key(KeyCode::Char(retry))),
            Action::RetryOpenElsewhere
        );
        // Whether the lock is free is the boundary's to find out; until it
        // says so the conversation is still someone else's.
        assert!(app.open_elsewhere.is_some(), "{retry}");
        assert_eq!(app.input.text(), "half-typed");
    }
}

#[test]
fn f_forks_the_snapshot_and_hands_the_composer_back_with_the_draft() {
    for fork in ['f', 'F'] {
        let mut app = locked_app();
        let snapshot = app.history.len();
        assert_eq!(
            app.on_key(key(KeyCode::Char(fork))),
            Action::ForkOpenElsewhere
        );
        assert!(app.open_elsewhere.is_none(), "{fork}");
        // The copy continues here: the transcript stays as it was read.
        assert_eq!(app.history.len(), snapshot);
        assert_eq!(app.input.text(), "half-typed");
    }
}

#[test]
fn esc_leaves_for_a_new_chat_keeping_the_draft() {
    let mut app = locked_app();
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Clear);
    assert!(app.open_elsewhere.is_none());
    assert!(app.history.is_empty(), "the snapshot went with the chat");
    // `/clear` keeps the composer's draft, and so does this.
    assert_eq!(app.input.text(), "half-typed");
}

#[test]
fn q_and_ctrl_c_quit_even_with_a_draft_waiting() {
    for quit in [key(KeyCode::Char('q')), key(KeyCode::Char('Q')), ctrl('c')] {
        let mut app = locked_app();
        // Ctrl+C would clear a visible draft first; this one is hidden, so
        // the press quits, as codex's read-only view does.
        assert_eq!(app.on_key(quit), Action::Quit, "{quit:?}");
        assert_eq!(app.input.text(), "half-typed");
    }
}

#[test]
fn ctrl_o_and_ctrl_d_open_the_overlays_over_the_snapshot_and_come_back_to_the_notice() {
    let mut app = locked_app();
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::ToolOutput);
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::Conversation);
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::ContextDebug);
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::Conversation);
    assert!(
        app.open_elsewhere.is_some(),
        "the notice waited behind them"
    );
}

#[test]
fn every_other_key_is_swallowed_and_nothing_reaches_the_hidden_composer() {
    let mut app = locked_app();
    let history = app.history.len();
    for press in [
        key(KeyCode::Char('x')),
        key(KeyCode::Char('/')),
        key(KeyCode::Char('!')),
        key(KeyCode::Char('?')),
        key(KeyCode::Char('@')),
        key(KeyCode::Char('1')),
        key(KeyCode::Enter),
        key(KeyCode::Backspace),
        key(KeyCode::Up),
        key(KeyCode::Down),
        key(KeyCode::Tab),
        key(KeyCode::BackTab),
        // The model cycle: the read-only view never switches the model.
        ctrl('t'),
        ctrl('r'),
        ctrl('v'),
        ctrl('b'),
        alt(KeyCode::Enter),
    ] {
        assert_eq!(app.on_key(press), Action::None, "{press:?}");
    }
    assert_eq!(app.input.text(), "half-typed");
    assert_eq!(app.history.len(), history);
    assert!(app.open_elsewhere.is_some());
    assert!(app.command_menu.is_none());
    assert!(app.history_search.is_none());
    assert!(!app.shortcuts_open);
    assert!(!app.shell_mode);
    assert!(app.queued.is_empty(), "nothing was queued to send");
}

#[test]
fn a_paste_is_swallowed_with_no_field_to_take_it() {
    let mut app = locked_app();
    app.on_paste("pasted text");
    assert_eq!(app.input.text(), "half-typed");
}

#[test]
fn clearing_the_conversation_ends_the_notice_with_it() {
    // The notice is about the conversation on screen: whatever replaces that
    // conversation replaces the notice too, unless the boundary shows it
    // again over what it loaded.
    let mut app = locked_app();
    app.load_session(Vec::new());
    assert!(app.open_elsewhere.is_none());
}

#[test]
fn the_startup_review_keeps_its_keys_ahead_of_the_notice() {
    // A launch onto a conversation open elsewhere can raise the review of
    // new hooks and project MCP servers too: it decides what may run, so it
    // is answered first, the notice waiting behind it.
    let mut app = locked_app();
    app.open_config_review(vec![ReviewPage::new(
        ReviewKind::McpServers,
        vec![ReviewSection {
            scope: None,
            path: "~/repo/.mcp.json".to_string(),
            items: vec![ReviewItem {
                key: ReviewKey::Server {
                    source: "/repo/.mcp.json".to_string(),
                    name: "gh".to_string(),
                },
                title: "gh · stdio".to_string(),
                detail: vec!["npx -y gh".to_string()],
                change: None,
                checked: true,
            }],
        }],
    )]);
    assert_ne!(
        app.on_key(key(KeyCode::Char('r'))),
        Action::RetryOpenElsewhere
    );
    assert_ne!(app.on_key(key(KeyCode::Char('q'))), Action::Quit);
    assert!(app.config_review.is_some());
    assert!(app.open_elsewhere.is_some());
}
