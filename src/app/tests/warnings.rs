//! The footer's warning count as a step of the ↓ walk, and the `/warnings`
//! page's keys (`docs/screen/warnings.md`).

use super::*;
use crate::mcp::McpServerStatus;
use crate::warnings::{Area, Fix, Severity, Warning};

fn warning(title: &str, fix: Fix) -> Warning {
    Warning {
        severity: Severity::Attention,
        title: title.to_string(),
        tail: String::new(),
        detail: format!("{title}."),
        fix,
    }
}

/// An app with one warning a fix, in this order on the page.
fn app_with(fixes: Vec<Fix>) -> App {
    let mut app = App::new();
    app.set_session_info("gpt-5.5", "~/app");
    let warnings = fixes
        .into_iter()
        .enumerate()
        .map(|(i, fix)| warning(&format!("w{i}"), fix))
        .collect();
    app.set_warnings(Area::Mcp, warnings);
    app
}

fn selected(app: &App) -> usize {
    app.warnings_page.as_ref().expect("open").selected
}

fn highlighted(app: &App) -> &str {
    &app.highlighted_warning().expect("a row").title
}

// ===== the count, lit =====

#[test]
fn down_lights_the_count_and_enter_opens_the_page_it_points_at() {
    let mut app = app_with(vec![Fix::Read, Fix::Read]);
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert!(app.warnings_focused(), "↓ steps onto the count");
    assert!(app.warnings_page.is_none(), "and opens nothing yet");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenWarningsPage);
    assert!(!app.warnings_focused(), "the page replaces the highlight");
    assert_eq!(selected(&app), 0);
}

#[test]
fn down_passes_by_where_nothing_is_wrong() {
    let mut app = App::new();
    app.set_session_info("gpt-5.5", "~/app");
    app.on_key(key(KeyCode::Down));
    assert!(!app.warnings_focused());
}

#[test]
fn a_draft_or_shell_mode_keeps_down_to_itself() {
    let mut app = app_with(vec![Fix::Read]);
    type_query(&mut app, "hello");
    app.on_key(key(KeyCode::Down));
    assert!(!app.warnings_focused(), "↓ moves in the draft");
    let mut app = app_with(vec![Fix::Read]);
    type_query(&mut app, "!");
    app.on_key(key(KeyCode::Down));
    assert!(!app.warnings_focused(), "the footer's row is the mode's");
}

#[test]
fn esc_up_and_ctrl_c_put_the_count_out_and_nothing_else() {
    for dismiss in [key(KeyCode::Esc), key(KeyCode::Up), ctrl('c')] {
        let mut app = app_with(vec![Fix::Read]);
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.on_key(dismiss), Action::None, "{dismiss:?}: no quit");
        assert!(!app.warnings_focused(), "{dismiss:?}");
        assert!(app.warnings_page.is_none());
    }
}

#[test]
fn any_other_key_puts_the_count_out_and_does_its_own_job() {
    let mut app = app_with(vec![Fix::Read]);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char('h')));
    assert!(!app.warnings_focused());
    assert_eq!(app.input.text(), "h");
    let mut app = app_with(vec![Fix::Read]);
    app.on_key(key(KeyCode::Down));
    app.on_paste("pasted");
    assert!(!app.warnings_focused(), "a paste types too");
    // Shift+Enter is the newline key, never the count's Enter.
    let mut app = app_with(vec![Fix::Read]);
    app.on_key(key(KeyCode::Down));
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
    assert!(app.warnings_page.is_none());
    assert_eq!(app.input.text(), "\n");
}

#[test]
fn the_last_warning_going_takes_the_highlight_with_it() {
    let mut app = app_with(vec![Fix::Read]);
    app.on_key(key(KeyCode::Down));
    assert!(app.set_warnings(Area::Mcp, Vec::new()));
    assert!(!app.warnings_focused(), "nothing left to light");
}

#[test]
fn the_walk_goes_shells_warnings_roster_and_back() {
    let mut app = app_with(vec![Fix::Read]);
    app.bg_started("b1", "sleep 99", None, true, None);
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.on_key(key(KeyCode::Down));
    assert!(app.background_focused() && !app.warnings_focused());
    app.on_key(key(KeyCode::Down));
    assert!(!app.background_focused() && app.warnings_focused());
    app.on_key(key(KeyCode::Down));
    assert!(!app.warnings_focused());
    assert_eq!(app.agent_selection(), Some(0));
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.agent_selection(), None);
    assert!(app.warnings_focused(), "↑ retraces the walk");
    app.on_key(key(KeyCode::Up));
    assert!(app.background_focused() && !app.warnings_focused());
    app.on_key(key(KeyCode::Up));
    assert!(!app.background_focused() && !app.warnings_focused());
}

#[test]
fn a_second_down_with_nowhere_to_go_keeps_the_count_lit() {
    let mut app = app_with(vec![Fix::Read]);
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert!(app.warnings_focused());
}

// ===== the page =====

#[test]
fn the_command_opens_the_page_or_says_all_is_well() {
    let mut app = app_with(vec![Fix::Read]);
    type_query(&mut app, "/warnings");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenWarningsPage);
    assert!(app.warnings_page.is_some());
    assert!(app.command_menu.is_none(), "the palette gave way");
    let mut app = App::new();
    type_query(&mut app, "/warnings");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(NO_WARNINGS_NOTICE.to_string())
    );
    assert!(app.warnings_page.is_none());
}

#[test]
fn the_page_moves_wraps_and_jumps() {
    let mut app = app_with(vec![Fix::Read, Fix::Read, Fix::Read]);
    app.open_warnings_page();
    for (press, lands) in [
        (KeyCode::Down, 1),
        (KeyCode::Down, 2),
        (KeyCode::Down, 0),
        (KeyCode::Up, 2),
        (KeyCode::Home, 0),
        (KeyCode::End, 2),
    ] {
        assert_eq!(app.on_key(key(press)), Action::None);
        assert_eq!(selected(&app), lands, "{press:?}");
    }
}

#[test]
fn esc_and_ctrl_c_close_it_and_no_key_reaches_the_draft() {
    for close in [key(KeyCode::Esc), ctrl('c')] {
        let mut app = app_with(vec![Fix::Read]);
        app.open_warnings_page();
        app.on_key(key(KeyCode::Char('x')));
        app.on_paste("pasted");
        assert!(app.input.is_empty(), "the page owns every key");
        assert_eq!(app.on_key(close), Action::CloseWarningsPage);
        assert!(app.warnings_page.is_none());
    }
}

#[test]
fn enter_goes_where_the_warning_is_fixed() {
    for (fix, action) in [
        (
            Fix::Mcp("linear".into()),
            Action::OpenMcpServer("linear".into()),
        ),
        (Fix::Plugins, Action::OpenPluginsMenu),
        (Fix::Login, Action::OpenKeyOnboarding),
        (Fix::Model, Action::OpenModelPicker),
    ] {
        let mut app = app_with(vec![Fix::Read, fix]);
        app.open_warnings_page();
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.on_key(key(KeyCode::Enter)), action);
        assert!(app.warnings_page.is_none(), "{action:?} takes its place");
    }
}

#[test]
fn copying_a_path_and_having_nothing_to_open_keep_the_page() {
    let mut app = app_with(vec![Fix::Copy("/a/hooks.json".into()), Fix::Read]);
    app.open_warnings_page();
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::CopyWarningPath("/a/hooks.json".into())
    );
    assert!(app.warnings_page.is_some());
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.warnings_page.is_some());
}

#[test]
fn the_highlight_stays_on_its_warning_as_others_come_and_go() {
    let mut app = app_with(vec![Fix::Read, Fix::Read, Fix::Read]);
    app.open_warnings_page();
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), "w2");
    // One ahead of it arrives from another part of the session…
    app.set_warnings(Area::Hooks, vec![warning("hooks", Fix::Read)]);
    assert_eq!(highlighted(&app), "w2");
    assert_eq!(selected(&app), 3);
    // …and its own going leaves the highlight on a real row.
    app.set_warnings(Area::Mcp, vec![warning("w0", Fix::Read)]);
    assert_eq!(highlighted(&app), "w0");
    app.set_warnings(Area::Mcp, Vec::new());
    app.set_warnings(Area::Hooks, Vec::new());
    assert_eq!(app.highlighted_warning(), None);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert!(app.warnings_page.is_some(), "it says nothing is wrong now");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseWarningsPage);
}

#[test]
fn the_highlight_moves_past_two_warnings_of_one_title() {
    let mut app = App::new();
    let twins = || {
        vec![
            warning("release", Fix::Copy("/a".into())),
            warning("release", Fix::Copy("/b".into())),
            warning("review", Fix::Copy("/c".into())),
        ]
    };
    app.set_warnings(Area::Skills, twins());
    app.open_warnings_page();
    for expected in [1, 2, 0, 1] {
        app.on_key(key(KeyCode::Down));
        // The loop reports what it knows as often as it turns, and a turn's
        // rescan finds the same again.
        app.set_warnings(Area::Model, Vec::new());
        app.set_warnings(Area::Skills, twins());
        assert_eq!(selected(&app), expected);
    }
    // One ahead of them arrives: still the second of the two.
    app.set_warnings(Area::Hooks, vec![warning("hooks", Fix::Read)]);
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::CopyWarningPath("/b".into())
    );
}

#[test]
fn opening_the_page_puts_away_what_shared_the_composer() {
    let mut app = app_with(vec![Fix::Read]);
    app.shortcuts_open = true;
    app.backtrack.primed = true;
    app.open_warnings_page();
    assert!(!app.shortcuts_open);
    assert!(!app.backtrack.primed);
}

#[test]
fn clearing_the_conversation_keeps_what_is_wrong_with_the_session() {
    let mut app = app_with(vec![Fix::Read]);
    app.on_key(key(KeyCode::Down));
    app.clear_conversation();
    assert_eq!(app.warnings().count(), 1);
    assert!(!app.warnings_focused());
}

#[test]
fn the_mcp_manager_turns_to_the_server_a_warning_names() {
    let server = |name: &str| super::mcp_menu::snapshot(name, McpServerStatus::NeedsAuth, 0);
    let mut app = App::new();
    app.open_mcp_menu(vec![server("docs"), server("linear")]);
    app.show_mcp_server("linear");
    let menu = app.mcp_menu.as_ref().expect("open");
    assert_eq!(menu.page, McpPage::Server);
    assert_eq!(menu.servers[menu.server].name, "linear");
    // Esc goes back to the list, on that server.
    app.on_key(key(KeyCode::Esc));
    let menu = app.mcp_menu.as_ref().expect("still open");
    assert_eq!((menu.page.clone(), menu.selected), (McpPage::List, 1));
    app.show_mcp_server("gone");
    assert_eq!(
        app.mcp_menu.as_ref().expect("open").page,
        McpPage::List,
        "a server that left leaves the list"
    );
}

// ===== when the cell may land =====

#[test]
fn a_cell_waits_for_the_conversation_and_for_the_end_of_a_sentence() {
    let mut app = app_with(vec![Fix::Read]);
    assert!(app.warnings_can_be_said());
    // Between the cells of a turn is fine; inside the reply's text is not.
    app.begin_stream();
    assert!(app.warnings_can_be_said());
    app.push_chunk("Half a sent");
    assert!(!app.warnings_can_be_said());
    app.flush_streaming_segment();
    assert!(app.warnings_can_be_said());
    app.finish_stream();

    app.on_key(ctrl('o'));
    assert!(!app.warnings_can_be_said(), "the transcript is over it");
    app.on_key(ctrl('o'));
    assert!(app.warnings_can_be_said());
}

#[test]
fn a_cell_never_parts_a_shell_command_from_its_output() {
    let mut app = app_with(vec![Fix::Read]);
    app.begin_shell("sleep 3; echo one");
    assert!(!app.warnings_can_be_said());
    app.finish_stream();
    app.end_turn(3);
    assert!(app.warnings_can_be_said());
}

#[test]
fn a_cell_waits_while_a_page_says_the_same() {
    let mut app = app_with(vec![Fix::Read]);
    app.open_warnings_page();
    assert!(!app.warnings_can_be_said());
    app.close_warnings_page();
    app.open_mcp_menu(Vec::new());
    assert!(!app.warnings_can_be_said());
    app.close_mcp_menu();
    assert!(app.warnings_can_be_said());
}
