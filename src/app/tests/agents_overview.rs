//! The agents overview and the session switch (`docs/agents/agents-overview.md`).

use super::*;

/// Two subagents on the roster — `a1` (Warsaw) and `a2` (Manila), launch
/// order — with the main session in view.
fn app_with_agents() -> App {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app
}

fn agent(id: &str) -> SessionTarget {
    SessionTarget::Agent(id.to_string())
}

/// The session the open overview's `❯` sits on.
fn selected(app: &App) -> SessionTarget {
    app.agents_overview
        .as_ref()
        .expect("the overview is open")
        .selected
        .clone()
}

#[test]
fn the_sessions_are_main_then_the_visible_roster_in_launch_order() {
    let mut app = app_with_agents();
    assert_eq!(
        app.session_targets(),
        vec![SessionTarget::Main, agent("a1"), agent("a2")]
    );
    assert_eq!(app.session_in_view(), SessionTarget::Main);
    app.open_agent_view("a2");
    assert_eq!(app.session_in_view(), agent("a2"));
    // A row the user cleared (stop, then the second `x`) is no target.
    app.close_agent_view();
    app.stop_agent("a1");
    app.stop_agent("a1");
    assert_eq!(
        app.session_targets(),
        vec![SessionTarget::Main, agent("a2")]
    );
}

#[test]
fn the_way_in_needs_agents_and_an_idle_empty_composer() {
    // One gate for ←, Alt+←/→, ↓ into the roster and the footer hint.
    assert!(
        !App::new().agents_navigable(),
        "no agents, nothing to switch to"
    );
    let mut app = app_with_agents();
    assert!(app.agents_navigable());
    app.input = TextArea::from_text("draft");
    assert!(!app.agents_navigable(), "a draft keeps ← for the cursor");
    app.input = TextArea::default();
    app.shell_mode = true;
    assert!(
        !app.agents_navigable(),
        "an empty `!` line is still shell mode"
    );
}

#[test]
fn left_on_an_empty_composer_opens_the_overview() {
    let mut app = app_with_agents();
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert_eq!(selected(&app), SessionTarget::Main);
}

#[test]
fn left_keeps_its_cursor_meaning_without_agents_or_with_a_draft() {
    let mut app = App::new();
    app.on_key(key(KeyCode::Left));
    assert!(app.agents_overview.is_none(), "no agents, no page");

    let mut app = app_with_agents();
    app.input = TextArea::from_text("hello");
    app.on_key(key(KeyCode::Left));
    assert!(app.agents_overview.is_none());
    assert_eq!(app.input.cursor(), 4, "← moved the cursor instead");

    let mut app = app_with_agents();
    app.shell_mode = true;
    app.on_key(key(KeyCode::Left));
    assert!(app.agents_overview.is_none(), "not from shell mode");
}

#[test]
fn the_overview_opens_on_the_session_in_view() {
    // Codex's command center opens on the conversation on screen, so the
    // `❯` starts where the filled `●` is: on main after visiting an agent —
    // not on the agent the roster remembers — and on an agent inside its
    // view.
    let mut app = app_with_agents();
    app.open_agent_view("a2");
    app.close_agent_view();
    app.on_key(key(KeyCode::Left));
    assert_eq!(selected(&app), SessionTarget::Main);
    app.close_agents_overview();
    app.open_agent_view("a1");
    app.on_key(key(KeyCode::Left));
    assert_eq!(selected(&app), agent("a1"));
}

#[test]
fn opening_the_overview_abandons_the_bands_and_the_roster_selection() {
    let mut app = app_with_agents();
    app.shortcuts_open = true;
    app.on_key(key(KeyCode::Left));
    assert!(!app.shortcuts_open, "the `?` band closes");
    assert!(app.agents_overview.is_some(), "…and ← still opens the page");

    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(0), "↓ selected `● main`");
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.agent_selection(), None, "the roster's `❯` leaves");
    assert!(app.agents_overview.is_some());
}

#[test]
fn the_overview_owns_every_key_and_its_selection_wraps() {
    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    assert_eq!(selected(&app), agent("a1"));
    app.on_key(key(KeyCode::Down));
    assert_eq!(selected(&app), agent("a2"));
    app.on_key(key(KeyCode::Down));
    assert_eq!(selected(&app), SessionTarget::Main, "↓ wraps to the top");
    app.on_key(key(KeyCode::Up));
    assert_eq!(selected(&app), agent("a2"), "↑ wraps to the bottom");
    app.on_key(key(KeyCode::Home));
    assert_eq!(selected(&app), SessionTarget::Main);
    app.on_key(key(KeyCode::End));
    assert_eq!(selected(&app), agent("a2"));
    // Typing goes nowhere: the page has no field.
    assert_eq!(app.on_key(key(KeyCode::Char('q'))), Action::None);
    assert_eq!(app.input.text(), "");
    assert!(app.agents_overview.is_some());
    // ← does nothing: a held ← is a run of presses, and the first one opened
    // the page the rest must not close again.
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert_eq!(selected(&app), agent("a2"));
}

#[test]
fn enter_switches_to_the_highlighted_session_and_closes_the_page() {
    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a1".to_string())
    );
    assert!(app.agents_overview.is_none());
    assert_eq!(app.session_in_view(), agent("a1"));
    // Straight from one agent's view to another's — → opens like Enter.
    app.on_key(key(KeyCode::Left));
    assert_eq!(selected(&app), agent("a1"));
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::ViewAgent("a2".to_string())
    );
    assert_eq!(app.session_in_view(), agent("a2"));
    // …and back to main.
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Home));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::LeaveAgentView);
    assert_eq!(app.session_in_view(), SessionTarget::Main);
    assert!(app.agents_overview.is_none());
}

#[test]
fn enter_on_the_session_in_view_just_closes_the_page() {
    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.agents_overview.is_none());
    assert_eq!(app.session_in_view(), SessionTarget::Main);
}

#[test]
fn esc_and_ctrl_c_close_the_page_without_switching() {
    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.agents_overview.is_none());
    assert_eq!(app.session_in_view(), SessionTarget::Main);

    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(ctrl('c')), Action::None, "closes, never quits");
    assert!(app.agents_overview.is_none());
    assert_eq!(app.session_in_view(), SessionTarget::Main);
}

#[test]
fn x_stops_the_highlighted_agent_and_main_has_nothing_to_stop() {
    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".to_string())
    );
    assert!(app.agents_overview.is_some(), "the page stays to show it");
}

#[test]
fn the_selection_follows_its_session_as_the_roster_changes() {
    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::End));
    assert_eq!(selected(&app), agent("a2"));
    // An earlier row leaving doesn't move the `❯` off its agent.
    app.remove_agent("a1");
    assert_eq!(selected(&app), agent("a2"));
}

#[test]
fn a_leaving_highlighted_agent_hands_the_selection_to_its_neighbour() {
    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    assert_eq!(selected(&app), agent("a1"));
    // A clear (a settled row's `x`) takes the row; the one after it slides
    // into its place and takes the `❯`.
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    assert_eq!(app.stop_agent("a1"), Some(AgentStop::Cleared));
    assert_eq!(selected(&app), agent("a2"));
    // At the end of the list the one before it takes it.
    app.start_agent_group(
        false,
        &[AgentSpec {
            id: "a3".to_string(),
            ..agent_specs(false)[0].clone()
        }],
    );
    app.on_key(key(KeyCode::End));
    assert_eq!(selected(&app), agent("a3"));
    app.remove_agent("a3");
    assert_eq!(selected(&app), agent("a2"));
}

#[test]
fn the_page_closes_with_the_last_agent_and_on_clear() {
    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Left));
    app.remove_agent("a1");
    assert!(
        app.agents_overview.is_some(),
        "a2 is still there to switch to"
    );
    app.remove_agent("a2");
    assert!(app.agents_overview.is_none(), "nothing left to switch to");

    let mut app = app_with_agents();
    app.on_key(key(KeyCode::Left));
    app.clear_conversation();
    assert!(app.agents_overview.is_none());
}

#[test]
fn alt_right_steps_through_every_session_and_wraps() {
    let mut app = app_with_agents();
    let alt_right = alt(KeyCode::Right);
    assert_eq!(app.on_key(alt_right), Action::ViewAgent("a1".to_string()));
    assert_eq!(app.on_key(alt_right), Action::ViewAgent("a2".to_string()));
    assert_eq!(
        app.on_key(alt_right),
        Action::LeaveAgentView,
        "wraps to main"
    );
    assert_eq!(app.session_in_view(), SessionTarget::Main);
    let alt_left = alt(KeyCode::Left);
    assert_eq!(app.on_key(alt_left), Action::ViewAgent("a2".to_string()));
    assert_eq!(app.on_key(alt_left), Action::ViewAgent("a1".to_string()));
    assert_eq!(app.on_key(alt_left), Action::LeaveAgentView);
    assert!(
        app.agents_overview.is_none(),
        "cycling never opens the page"
    );
}

#[test]
fn alt_b_and_alt_f_switch_the_way_macos_terminal_sends_option_arrows() {
    let mut app = app_with_agents();
    assert_eq!(
        app.on_key(alt(KeyCode::Char('f'))),
        Action::ViewAgent("a1".to_string())
    );
    assert_eq!(app.on_key(alt(KeyCode::Char('b'))), Action::LeaveAgentView);
}

#[test]
fn with_a_draft_alt_arrows_move_by_word_and_ctrl_arrows_never_switch() {
    let mut app = app_with_agents();
    let ctrl_right = KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL);
    assert_eq!(app.on_key(ctrl_right), Action::None);
    assert_eq!(
        app.session_in_view(),
        SessionTarget::Main,
        "word motion only"
    );
    app.input = TextArea::from_text("two words");
    app.on_key(alt(KeyCode::Left));
    assert_eq!(app.session_in_view(), SessionTarget::Main);
    assert_eq!(app.input.cursor(), 4, "Alt+← moved a word left");
    app.on_key(alt(KeyCode::Char('b')));
    assert_eq!(app.input.cursor(), 0, "…and so did Alt+B");
}

#[test]
fn switching_to_a_session_that_is_not_listed_does_nothing() {
    let mut app = app_with_agents();
    assert_eq!(app.switch_session(&agent("gone")), Action::None);
    assert_eq!(app.switch_session(&SessionTarget::Main), Action::None);
    assert_eq!(app.session_in_view(), SessionTarget::Main);
}

#[test]
fn the_open_page_suppresses_the_ctrl_b_hint() {
    let mut app = app_with_agents();
    app.start_tool("Bash", "sleep 100", None);
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    assert!(app.background_hint_elapsed().is_some());
    app.on_key(key(KeyCode::Left));
    assert_eq!(
        app.background_hint_elapsed(),
        None,
        "the page swallows Ctrl+B"
    );
}
