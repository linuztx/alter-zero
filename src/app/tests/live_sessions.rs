//! Live sessions (`docs/sessions/live-sessions.md`): the roster the deck
//! injects, the Agents page's keys, the switch keys, what a session reports
//! about itself, and the rules the deck asks the pure core about.

use super::*;
use crate::permission::{PermissionKind, PermissionRequest};
use LiveSessionState::{Done, NeedsInput, Ready, Working};

fn row(title: &str, state: LiveSessionState, current: bool) -> LiveSession {
    LiveSession {
        title: Some(title.to_string()),
        state,
        current,
    }
}

/// An app whose deck holds `count` ready sessions, the `current`-th of them
/// on screen.
fn deck_app(count: usize, current: usize) -> App {
    let mut app = App::new();
    app.set_live_sessions(
        (0..count)
            .map(|i| row(&format!("task {}", i + 1), Ready, i == current))
            .collect(),
    );
    app
}

/// An app on session 1 of two, the second in `other`'s state.
fn beside(other: LiveSessionState) -> App {
    let mut app = App::new();
    app.set_live_sessions(vec![row("here", Ready, true), row("there", other, false)]);
    app
}

fn page(app: &App) -> &SessionsPage {
    app.sessions_page.as_ref().expect("the page is open")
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

// ===== the door: ← on an empty composer =====

#[test]
fn left_on_an_empty_composer_opens_the_page_on_the_session_on_screen() {
    let mut app = deck_app(3, 1);
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::OpenSessionsPage);
    assert_eq!(page(&app).selected, 1);
    assert_eq!(page(&app).confirm_end, None);
}

#[test]
fn left_with_a_draft_moves_the_cursor_and_opens_nothing() {
    let mut app = deck_app(2, 0);
    type_str(&mut app, "ab");
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert!(app.sessions_page.is_none());
    assert_eq!(app.input.cursor(), 1, "the caret stepped back one");
}

#[test]
fn left_opens_nothing_where_no_deck_reported_a_roster() {
    // A headless run (or a bare `App`) has no deck: ← keeps its old no-op.
    let mut app = App::new();
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert!(app.sessions_page.is_none());
}

#[test]
fn left_in_shell_mode_opens_nothing() {
    let mut app = deck_app(2, 0);
    type_str(&mut app, "!");
    assert!(app.shell_mode, "the bang entered shell mode");
    assert!(app.input.is_empty());
    app.on_key(key(KeyCode::Left));
    assert!(app.sessions_page.is_none());
}

#[test]
fn left_with_the_slash_palette_open_opens_nothing() {
    let mut app = deck_app(2, 0);
    type_str(&mut app, "/");
    assert!(app.command_menu.is_some());
    app.on_key(key(KeyCode::Left));
    assert!(app.sessions_page.is_none());
}

#[test]
fn opening_the_page_takes_the_composer_from_the_band_and_the_palette() {
    let mut app = deck_app(2, 0);
    app.shortcuts_open = true;
    app.open_sessions_page();
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none());
    assert!(app.sessions_page.is_some());
}

// ===== the page's keys =====

#[test]
fn up_and_down_move_the_highlight_wrapping_at_the_ends() {
    let mut app = deck_app(3, 0);
    app.open_sessions_page();
    app.on_key(key(KeyCode::Up));
    assert_eq!(
        page(&app).selected,
        2,
        "up from the top wraps to the bottom"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        page(&app).selected,
        0,
        "down from the bottom wraps to the top"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(page(&app).selected, 1);
}

#[test]
fn home_and_end_jump_to_the_first_and_last_rows() {
    let mut app = deck_app(3, 1);
    app.open_sessions_page();
    app.on_key(key(KeyCode::End));
    assert_eq!(page(&app).selected, 2);
    app.on_key(key(KeyCode::Home));
    assert_eq!(page(&app).selected, 0);
}

#[test]
fn page_up_and_down_jump_a_page_and_stop_at_the_ends() {
    // The shared picker keys (docs/guides/commands-and-keys.md): every list
    // page jumps the same ten rows, and the ends hold instead of wrapping.
    let mut app = deck_app(20, 0);
    app.open_sessions_page();
    app.on_key(key(KeyCode::PageDown));
    assert_eq!(page(&app).selected, 10);
    app.on_key(key(KeyCode::PageDown));
    app.on_key(key(KeyCode::PageDown));
    assert_eq!(page(&app).selected, 19, "the last row holds");
    app.on_key(key(KeyCode::PageUp));
    assert_eq!(page(&app).selected, 9);
    app.on_key(key(KeyCode::PageUp));
    app.on_key(key(KeyCode::PageUp));
    assert_eq!(page(&app).selected, 0, "the first row holds");
}

#[test]
fn enter_switches_to_the_highlighted_session_and_closes_the_page() {
    let mut app = deck_app(3, 0);
    app.open_sessions_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::SwitchSession(1));
    assert!(
        app.sessions_page.is_none(),
        "coming back to this session finds its composer, not the page"
    );
}

#[test]
fn right_switches_like_enter() {
    let mut app = deck_app(2, 0);
    app.open_sessions_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Right)), Action::SwitchSession(1));
    assert!(app.sessions_page.is_none());
}

#[test]
fn enter_on_the_session_on_screen_only_closes_the_page() {
    let mut app = deck_app(2, 1);
    app.open_sessions_page();
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::CloseSessionsPage);
    assert!(app.sessions_page.is_none());
}

#[test]
fn a_digit_switches_to_its_row_and_one_past_the_rows_is_ignored() {
    let mut app = deck_app(2, 0);
    app.open_sessions_page();
    assert_eq!(app.on_key(key(KeyCode::Char('3'))), Action::None);
    assert!(
        app.sessions_page.is_some(),
        "a digit naming no row does nothing"
    );
    assert_eq!(
        app.on_key(key(KeyCode::Char('2'))),
        Action::SwitchSession(1)
    );
    assert!(app.sessions_page.is_none());
}

#[test]
fn a_digit_naming_the_session_on_screen_only_closes_the_page() {
    let mut app = deck_app(2, 0);
    app.open_sessions_page();
    assert_eq!(
        app.on_key(key(KeyCode::Char('1'))),
        Action::CloseSessionsPage
    );
}

#[test]
fn n_starts_a_new_session_and_closes_the_page() {
    let mut app = deck_app(1, 0);
    app.open_sessions_page();
    assert_eq!(app.on_key(key(KeyCode::Char('n'))), Action::NewSession);
    assert!(app.sessions_page.is_none());
}

#[test]
fn x_ends_an_idle_session_at_once_and_the_page_stays() {
    let mut app = deck_app(2, 0);
    app.open_sessions_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::EndSession(1));
    assert!(
        app.sessions_page.is_some(),
        "the page stays, to show what is left"
    );
}

#[test]
fn x_on_a_working_session_asks_once_more_before_ending_it() {
    let mut app = beside(Working);
    app.open_sessions_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert_eq!(page(&app).confirm_end, Some(1), "the first x only arms");
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::EndSession(1));
    assert_eq!(page(&app).confirm_end, None);
}

#[test]
fn x_on_a_session_waiting_for_you_asks_once_more_too() {
    let mut app = beside(NeedsInput);
    app.open_sessions_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::EndSession(1));
}

#[test]
fn any_other_key_disarms_the_end_confirmation() {
    let mut app = beside(Working);
    app.open_sessions_page();
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char('x')));
    app.on_key(key(KeyCode::Up));
    assert_eq!(page(&app).confirm_end, None);
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::None,
        "armed afresh, not ended"
    );
}

#[test]
fn x_on_the_only_session_refuses_with_a_toast() {
    let mut app = deck_app(1, 0);
    app.open_sessions_page();
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::Toast(SESSIONS_LAST_NOTICE.to_string())
    );
    assert!(app.sessions_page.is_some());
}

#[test]
fn esc_left_and_ctrl_c_close_the_page() {
    for pressed in [key(KeyCode::Esc), key(KeyCode::Left), ctrl('c')] {
        let mut app = deck_app(2, 0);
        app.open_sessions_page();
        assert_eq!(
            app.on_key(pressed),
            Action::CloseSessionsPage,
            "{pressed:?}"
        );
        assert!(app.sessions_page.is_none(), "{pressed:?}");
    }
}

#[test]
fn the_page_owns_every_other_key() {
    let mut app = deck_app(2, 0);
    app.open_sessions_page();
    assert_eq!(app.on_key(key(KeyCode::Char('q'))), Action::None);
    assert!(app.input.is_empty(), "nothing reached the composer");
    assert!(app.sessions_page.is_some());
}

// ===== the quick switch: Alt+←/→ =====

#[test]
fn alt_arrows_on_an_empty_composer_step_to_the_neighbours_wrapping() {
    let mut app = deck_app(3, 0);
    assert_eq!(app.on_key(alt(KeyCode::Left)), Action::SwitchSession(2));
    assert_eq!(app.on_key(alt(KeyCode::Right)), Action::SwitchSession(1));
    assert!(app.sessions_page.is_none(), "no page opens on the way");
}

#[test]
fn alt_b_and_alt_f_step_like_the_arrows_on_an_empty_composer() {
    let mut app = deck_app(3, 1);
    assert_eq!(
        app.on_key(alt(KeyCode::Char('b'))),
        Action::SwitchSession(0)
    );
    assert_eq!(
        app.on_key(alt(KeyCode::Char('f'))),
        Action::SwitchSession(2)
    );
}

#[test]
fn alt_arrows_with_a_draft_keep_their_word_motion() {
    let mut app = deck_app(2, 0);
    type_str(&mut app, "one two");
    assert_eq!(app.on_key(alt(KeyCode::Left)), Action::None);
    assert_eq!(app.input.cursor(), 4, "the caret went back one word");
    assert_eq!(app.on_key(alt(KeyCode::Char('b'))), Action::None);
    assert_eq!(app.input.cursor(), 0);
}

#[test]
fn alt_arrows_with_one_session_say_how_to_start_another() {
    let mut app = deck_app(1, 0);
    assert_eq!(
        app.on_key(alt(KeyCode::Right)),
        Action::Toast(SESSIONS_ALONE_NOTICE.to_string())
    );
}

#[test]
fn alt_arrows_without_a_roster_keep_their_old_no_op() {
    let mut app = App::new();
    assert_eq!(app.on_key(alt(KeyCode::Right)), Action::None);
    assert_eq!(app.on_key(alt(KeyCode::Char('b'))), Action::None);
}

// ===== the roster =====

#[test]
fn the_session_on_screen_is_found_by_its_mark() {
    assert_eq!(deck_app(3, 2).current_live_session(), 2);
    assert_eq!(App::new().current_live_session(), 0);
}

#[test]
fn a_new_roster_clamps_the_highlight_and_drops_a_stale_confirmation() {
    let mut app = deck_app(3, 0);
    app.open_sessions_page();
    app.on_key(key(KeyCode::End));
    app.sessions_page.as_mut().expect("open").confirm_end = Some(2);
    app.set_live_sessions(vec![row("a", Ready, true), row("b", Ready, false)]);
    assert_eq!(page(&app).selected, 1, "clamped to the last row left");
    assert_eq!(
        page(&app).confirm_end,
        None,
        "the armed row may be another session now"
    );
}

#[test]
fn a_roster_of_the_same_length_keeps_the_confirmation() {
    let mut app = beside(Working);
    app.open_sessions_page();
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char('x')));
    app.set_live_sessions(vec![row("here", Ready, true), row("there", Working, false)]);
    assert_eq!(page(&app).confirm_end, Some(1));
}

// ===== what a session reports about itself =====

#[test]
fn a_fresh_session_is_ready_and_untitled() {
    let app = App::new();
    assert_eq!(app.live_state(), Ready);
    assert_eq!(app.live_title(), None);
}

#[test]
fn a_running_turn_is_working() {
    let mut app = App::new();
    app.record_user_message("fix the bug");
    app.begin_stream();
    assert_eq!(app.live_state(), Working);
}

#[test]
fn an_open_prompt_needs_input_even_mid_turn() {
    let mut app = App::new();
    app.record_user_message("run the tests");
    app.begin_stream();
    app.open_permission(permission_request());
    assert_eq!(app.live_state(), NeedsInput);
}

#[test]
fn the_title_is_the_first_user_message_on_one_line() {
    let mut app = App::new();
    app.record_user_message("  fix the\n flaky   test ");
    app.record_user_message("and then the docs");
    assert_eq!(app.live_title().as_deref(), Some("fix the flaky test"));
}

// ===== the slash commands =====

#[test]
fn slash_agents_opens_the_page_on_the_session_on_screen() {
    let mut app = deck_app(2, 1);
    type_chars(&mut app, "/agents");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenSessionsPage);
    assert_eq!(page(&app).selected, 1);
    assert!(app.input.is_empty(), "the token was consumed");
}

#[test]
fn slash_new_starts_a_session_while_a_turn_runs() {
    let mut app = deck_app(1, 0);
    app.record_user_message("long job");
    app.begin_stream();
    type_chars(&mut app, "/new");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::NewSession);
    assert!(app.input.is_empty());
}

// ===== the deck's rules =====

#[test]
fn quitting_warns_only_while_another_session_is_busy() {
    assert_eq!(quit_warning(&[row("a", Working, true)]), None);
    assert_eq!(
        quit_warning(&[row("a", Working, true), row("b", Done, false)]),
        None,
        "the one on screen and a finished one stop nothing unseen"
    );
    assert_eq!(
        quit_warning(&[row("a", Ready, true), row("b", Working, false)]).as_deref(),
        Some("1 other agent is still running — quit again to stop it")
    );
    assert_eq!(
        quit_warning(&[
            row("a", Ready, true),
            row("b", Working, false),
            row("c", NeedsInput, false),
        ])
        .as_deref(),
        Some("2 other agents are still running — quit again to stop them")
    );
}

#[test]
fn a_key_right_after_a_switch_never_answers_a_prompt_the_switch_revealed() {
    assert!(switch_key_dropped(Duration::from_millis(50), true));
    assert!(!switch_key_dropped(SWITCH_SETTLE, true), "settled");
    assert!(
        !switch_key_dropped(Duration::from_millis(50), false),
        "nothing to answer, so nothing is dropped"
    );
}

#[test]
fn a_parked_session_that_starts_waiting_or_finishes_is_announced() {
    assert_eq!(
        live_notice(1, Working, NeedsInput).as_deref(),
        Some("Agent 2 needs your input — /agents to switch")
    );
    assert_eq!(
        live_notice(2, Working, Ready).as_deref(),
        Some("Agent 3 finished — /agents to switch")
    );
    assert_eq!(
        live_notice(0, NeedsInput, Ready).as_deref(),
        Some("Agent 1 finished — /agents to switch")
    );
    assert_eq!(live_notice(1, Ready, Working), None, "starting is no news");
    assert_eq!(live_notice(1, NeedsInput, Working), None, "answered");
    assert_eq!(live_notice(1, NeedsInput, NeedsInput), None, "no change");
}

#[test]
fn a_finished_turn_is_done_until_seen() {
    assert!(turn_finished(Working, Ready));
    assert!(turn_finished(NeedsInput, Ready));
    assert!(!turn_finished(Ready, Ready));
    assert!(!turn_finished(Working, NeedsInput));
    assert_eq!(shown_state(Ready, true), Done);
    assert_eq!(shown_state(Ready, false), Ready);
    assert_eq!(
        shown_state(Working, true),
        Working,
        "a new turn outranks the mark"
    );
}

#[test]
fn a_pasted_wall_of_text_is_cut_to_a_title() {
    // The deck reads every title on every loop iteration, so a huge first
    // message is never flattened whole — the page ellipsizes far sooner.
    let mut app = App::new();
    app.record_user_message(&"word ".repeat(10_000));
    let title = app.live_title().expect("titled");
    assert!(title.ends_with('…'), "{title}");
    assert!(!title.ends_with(" …"), "no dangling space: {title}");
    assert!(
        title.chars().count() <= 121,
        "{} chars",
        title.chars().count()
    );
}

// ===== the footer's hint =====

#[test]
fn the_hint_teaches_the_key_alone_and_counts_the_agents_beside_others() {
    assert_eq!(
        deck_app(1, 0).sessions_hint().as_deref(),
        Some("for agents")
    );
    assert_eq!(deck_app(3, 0).sessions_hint().as_deref(), Some("3 agents"));
}

#[test]
fn the_hint_shows_only_where_left_means_agents() {
    assert_eq!(App::new().sessions_hint(), None, "no deck, no door");
    let mut app = deck_app(2, 0);
    type_str(&mut app, "draft");
    assert_eq!(app.sessions_hint(), None, "← moves the caret in a draft");
}
