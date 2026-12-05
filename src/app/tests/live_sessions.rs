//! The Agents page — the live sessions side by side in one terminal — and the
//! `← for agents` hint that opens it (`docs/sessions/live-sessions.md`).

use super::*;
use crate::permission::{PermissionKind, PermissionRequest};

/// `n` live sessions, all idle and untitled, with `current` on screen.
fn sessions(n: usize, current: usize) -> LiveSessions {
    LiveSessions {
        rows: (0..n)
            .map(|_| LiveSessionRow {
                title: None,
                state: LiveSessionState::Idle,
            })
            .collect(),
        current,
    }
}

/// An app the boundary has told about `n` live sessions, `current` on screen.
fn live_app(n: usize, current: usize) -> App {
    let mut app = App::new();
    app.set_live_sessions(Some(sessions(n, current)));
    app
}

/// An app with the Agents page open over `n` sessions, `current` on screen.
fn page_app(n: usize, current: usize) -> App {
    let mut app = live_app(n, current);
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::OpenSessionsPicker);
    app
}

/// The highlighted row's index.
fn selected(app: &App) -> usize {
    app.sessions_picker
        .as_ref()
        .expect("the page is open")
        .selected
}

fn permission_request() -> PermissionRequest {
    PermissionRequest {
        id: "p1".to_string(),
        kind: PermissionKind::Bash,
        target: "cargo test".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    }
}

// ===== the hint and the way in =====

#[test]
fn left_on_an_empty_composer_opens_the_page_on_the_session_on_screen() {
    let mut app = live_app(3, 1);
    assert!(
        app.sessions_hint_visible(),
        "the footer offers ← for agents"
    );
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::OpenSessionsPicker);
    assert_eq!(
        selected(&app),
        1,
        "the highlight starts on the session on screen"
    );
    assert!(
        !app.sessions_hint_visible(),
        "the page replaces the composer, so the hint goes with it"
    );
}

#[test]
fn left_does_nothing_new_until_the_boundary_reports_live_sessions() {
    // A unit-test app, or a headless run: nobody told it about any session,
    // so there is no page to open and no hint to show.
    let mut app = App::new();
    assert!(!app.sessions_hint_visible());
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert!(app.sessions_picker.is_none());
}

#[test]
fn left_with_text_in_the_composer_still_moves_the_cursor() {
    let mut app = live_app(2, 0);
    type_str(&mut app, "abc");
    assert!(
        !app.sessions_hint_visible(),
        "the hint is an empty composer's"
    );
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert!(app.sessions_picker.is_none());
    type_str(&mut app, "X");
    assert_eq!(app.input.text(), "abXc", "← moved the cursor back one");
}

#[test]
fn the_hint_shows_only_on_a_plain_empty_composer() {
    let mut app = live_app(1, 0);
    assert!(app.sessions_hint_visible());

    app.shell_mode = true;
    assert!(!app.sessions_hint_visible(), "not in `!` shell mode");
    app.shell_mode = false;

    app.on_key(key(KeyCode::Char('/')));
    assert!(app.command_menu.is_some());
    assert!(!app.sessions_hint_visible(), "not under the palette");
    app.on_key(key(KeyCode::Esc));
    app.input = TextArea::default();
    app.command_menu = None;
    assert!(app.sessions_hint_visible());

    app.open_export_picker();
    assert!(
        !app.sessions_hint_visible(),
        "not while another page is open"
    );
    app.close_export_picker();

    app.open_permission(permission_request());
    assert!(
        !app.sessions_hint_visible(),
        "not under a permission prompt"
    );
}

#[test]
fn left_inside_a_subagent_session_view_leaves_the_page_closed() {
    // The page lists top-level sessions; inside a subagent's own view the
    // footer is about that agent, so neither the hint nor ← reaches it.
    let mut app = live_app(2, 0);
    app.agent_view = Some("agent-1".to_string());
    assert!(!app.sessions_hint_visible());
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert!(app.sessions_picker.is_none());
}

// ===== keys on the page =====

#[test]
fn up_and_down_move_the_highlight_and_wrap() {
    let mut app = page_app(3, 0);
    app.on_key(key(KeyCode::Down));
    assert_eq!(selected(&app), 1);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        selected(&app),
        0,
        "Down from the last row wraps to the first"
    );
    app.on_key(key(KeyCode::Up));
    assert_eq!(selected(&app), 2, "Up from the first row wraps to the last");
}

#[test]
fn enter_switches_to_the_highlighted_session_and_closes_the_page() {
    let mut app = page_app(3, 0);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::SwitchSession(2));
    assert!(app.sessions_picker.is_none(), "a switch closes the page");
}

#[test]
fn enter_on_the_session_on_screen_just_closes_the_page() {
    let mut app = page_app(3, 1);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::CloseSessionsPicker);
    assert!(app.sessions_picker.is_none());
}

#[test]
fn a_digit_jumps_to_its_row_and_switches() {
    let mut app = page_app(3, 0);
    assert_eq!(
        app.on_key(key(KeyCode::Char('3'))),
        Action::SwitchSession(2)
    );
    assert!(app.sessions_picker.is_none());

    let mut app = page_app(3, 0);
    assert_eq!(
        app.on_key(key(KeyCode::Char('7'))),
        Action::None,
        "a digit past the rows names nothing"
    );
    assert!(app.sessions_picker.is_some(), "and the page stays open");
}

#[test]
fn n_starts_a_new_session() {
    let mut app = page_app(2, 0);
    assert_eq!(app.on_key(key(KeyCode::Char('n'))), Action::NewSession);
    assert!(
        app.sessions_picker.is_none(),
        "the new session takes the screen"
    );
}

#[test]
fn n_at_the_cap_is_refused_with_a_toast() {
    let mut app = page_app(MAX_LIVE_SESSIONS, 0);
    let Action::Toast(text) = app.on_key(key(KeyCode::Char('n'))) else {
        panic!("a tenth session is refused");
    };
    assert!(text.contains(&MAX_LIVE_SESSIONS.to_string()), "{text}");
    assert!(app.sessions_picker.is_some(), "the page stays open");
}

#[test]
fn x_closes_the_highlighted_session_and_keeps_the_page() {
    let mut app = page_app(3, 0);
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::CloseSession(1));
    assert!(
        app.sessions_picker.is_some(),
        "the page stays to show what is left"
    );
}

#[test]
fn x_on_the_session_on_screen_is_refused_with_a_toast() {
    let mut app = page_app(3, 1);
    assert!(
        matches!(app.on_key(key(KeyCode::Char('x'))), Action::Toast(_)),
        "the session on screen is never closed from under the user"
    );
    assert!(app.sessions_picker.is_some());
}

#[test]
fn esc_left_and_ctrl_c_close_the_page() {
    for close in [key(KeyCode::Esc), key(KeyCode::Left), ctrl('c')] {
        let mut app = page_app(2, 0);
        assert_eq!(app.on_key(close), Action::CloseSessionsPicker, "{close:?}");
        assert!(app.sessions_picker.is_none(), "{close:?}");
    }
}

#[test]
fn the_page_owns_every_other_key() {
    let mut app = page_app(2, 0);
    assert_eq!(app.on_key(key(KeyCode::Char('q'))), Action::None);
    assert!(app.input.is_empty(), "nothing reached the composer");
    assert!(app.sessions_picker.is_some());
}

#[test]
fn fewer_rows_pull_the_highlight_back_onto_the_list() {
    let mut app = page_app(3, 0);
    app.on_key(key(KeyCode::Up));
    assert_eq!(selected(&app), 2);
    app.set_live_sessions(Some(sessions(2, 0)));
    assert_eq!(
        selected(&app),
        1,
        "the last row went, the highlight follows"
    );
}

// ===== the row a session gives =====

#[test]
fn a_session_is_titled_by_its_first_message() {
    let mut app = App::new();
    assert_eq!(
        app.live_session_row(None, false).title,
        None,
        "untitled before it has one"
    );
    app.record_user_message("  fix   the\nflaky login test ");
    app.record_user_message("and then the next thing");
    assert_eq!(
        app.live_session_row(None, false).title.as_deref(),
        Some("fix the flaky login test"),
        "the /resume preview's rule: whitespace flattened"
    );
}

#[test]
fn a_long_first_message_gives_a_short_title() {
    let mut app = App::new();
    app.record_user_message(&"word ".repeat(10_000));
    let title = app.live_session_row(None, false).title.expect("titled");
    assert!(
        title.chars().count() <= LIVE_SESSION_TITLE_MAX,
        "a pasted first message costs a short string, not its whole length"
    );
    assert!(title.starts_with("word word"));
}

#[test]
fn a_session_says_what_it_is_doing() {
    let mut app = App::new();
    assert_eq!(
        app.live_session_row(None, false).state,
        LiveSessionState::Idle
    );
    assert_eq!(
        app.live_session_row(None, true).state,
        LiveSessionState::Finished,
        "a turn that ended unseen reads finished"
    );

    app.record_user_message("go");
    app.begin_stream();
    let working = Duration::from_secs(42);
    assert_eq!(
        app.live_session_row(Some(working), true).state,
        LiveSessionState::Working(working),
        "a running turn outranks an unseen finish"
    );

    app.open_permission(permission_request());
    assert_eq!(
        app.live_session_row(Some(working), false).state,
        LiveSessionState::Waiting,
        "a prompt waiting on the user outranks the turn it blocks"
    );
}

#[test]
fn the_states_read_as_the_page_shows_them() {
    assert_eq!(
        LiveSessionState::Working(Duration::from_secs(72)).label(),
        "working 1m 12s"
    );
    assert_eq!(
        LiveSessionState::Working(Duration::from_secs(5)).label(),
        "working 5s"
    );
    assert_eq!(LiveSessionState::Waiting.label(), "waiting for you");
    assert_eq!(LiveSessionState::Finished.label(), "finished");
    assert_eq!(LiveSessionState::Idle.label(), "idle");
}

// ===== the user's state follows the focus =====

#[test]
fn exchange_shared_swaps_the_users_state_and_leaves_the_conversations() {
    let mut front = App::new();
    let mut back = App::new();
    front.input_history.record("typed in front");
    front.settings_mut().verbose = true;
    front.record_user_message("front conversation");
    back.record_user_message("back conversation");
    back.input = TextArea::from_text("back draft");

    front.exchange_shared(&mut back);
    assert!(back.settings().verbose, "the knobs moved");
    assert!(!front.settings().verbose);
    assert_eq!(
        back.input_history.entry(0),
        Some("typed in front"),
        "the recall list moved"
    );
    assert_eq!(front.input_history.entry(0), None);
    assert_eq!(
        message_at(&front, 0).text,
        "front conversation",
        "the conversation stayed"
    );
    assert_eq!(back.input.text(), "back draft", "the draft stayed");

    back.exchange_shared(&mut front);
    assert!(
        front.settings().verbose,
        "a second exchange puts it all back"
    );
    assert!(!back.settings().verbose);
}

// ===== news from a session off screen =====

#[test]
fn a_session_off_screen_that_starts_waiting_says_so() {
    let working = LiveSessionState::Working(Duration::from_secs(3));
    assert_eq!(
        live_session_news(1, working, LiveSessionState::Waiting).as_deref(),
        Some("Agent 2 is waiting for you · ← to switch"),
        "numbered as the page numbers it"
    );
    assert_eq!(
        live_session_news(1, LiveSessionState::Waiting, LiveSessionState::Waiting),
        None,
        "a prompt already waiting is not news again"
    );
}

#[test]
fn a_session_off_screen_whose_turn_ends_says_it_finished() {
    let working = LiveSessionState::Working(Duration::from_secs(3));
    assert_eq!(
        live_session_news(0, working, LiveSessionState::Finished).as_deref(),
        Some("Agent 1 finished · ← to switch")
    );
    let later = LiveSessionState::Working(Duration::from_secs(4));
    assert_eq!(
        live_session_news(0, working, later),
        None,
        "every streamed chunk is no news"
    );
    assert_eq!(
        live_session_news(0, LiveSessionState::Waiting, working),
        None,
        "an answered prompt is the user's own doing"
    );
    assert_eq!(
        live_session_news(0, LiveSessionState::Idle, LiveSessionState::Idle),
        None
    );
}
