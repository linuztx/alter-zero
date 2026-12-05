//! The ← agents overview and the one session switch every way of changing
//! the conversation on screen goes through (`docs/agents/agents-overview.md`).

use super::*;

/// Two background agents launched while the lead's turn streams — the
/// roster the overview lists: `main`, then `a1` and `a2` in launch order.
fn two_agents() -> App {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app
}

fn agent(id: &str) -> SessionRef {
    SessionRef::Agent(id.to_string())
}

fn highlighted(app: &App) -> SessionRef {
    app.agents_overview()
        .expect("the overview is open")
        .selected()
        .clone()
}

#[test]
fn the_sessions_are_main_then_each_listed_agent_in_launch_order() {
    let mut app = two_agents();
    assert_eq!(
        app.sessions(),
        vec![SessionRef::Main, agent("a1"), agent("a2")]
    );
    // A row the user cleared is off the roster, so it is no session to
    // switch to either.
    app.stop_agent("a1");
    app.stop_agent("a1");
    assert_eq!(app.sessions(), vec![SessionRef::Main, agent("a2")]);
}

#[test]
fn the_session_in_view_is_main_until_an_agent_view_opens() {
    let mut app = two_agents();
    assert_eq!(app.viewed_session(), SessionRef::Main);
    app.open_agent_view("a2");
    assert_eq!(app.viewed_session(), agent("a2"));
}

#[test]
fn left_on_an_empty_composer_opens_the_overview_on_the_session_in_view() {
    let mut app = two_agents();
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert_eq!(highlighted(&app), SessionRef::Main);
    // From inside an agent's view it opens on that agent.
    app.close_agents_overview();
    app.open_agent_view("a2");
    app.on_key(key(KeyCode::Left));
    assert_eq!(highlighted(&app), agent("a2"));
}

#[test]
fn left_keeps_its_cursor_meaning_with_a_draft_or_nothing_to_switch_to() {
    // No agent: there is no other session, so ← stays the cursor key.
    let mut app = App::new();
    app.on_key(key(KeyCode::Left));
    assert!(app.agents_overview().is_none());
    // A draft: ← moves the cursor, as it always did.
    let mut app = two_agents();
    type_str(&mut app, "ab");
    app.on_key(key(KeyCode::Left));
    assert!(app.agents_overview().is_none());
    assert_eq!(app.input.cursor(), 1);
    // Shell mode: the composer is a command line, and ← edits it.
    let mut app = two_agents();
    type_str(&mut app, "!");
    assert!(app.shell_mode);
    app.on_key(key(KeyCode::Left));
    assert!(app.agents_overview().is_none());
}

#[test]
fn enter_switches_the_screen_to_the_highlighted_session() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), agent("a1"));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a1".to_string())
    );
    assert_eq!(app.agent_view.as_deref(), Some("a1"));
    assert!(
        app.agents_overview().is_none(),
        "the page closes with the switch"
    );
    // And back: ← inside the agent's view, ↑ onto main, Enter.
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Up));
    assert_eq!(highlighted(&app), SessionRef::Main);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::LeaveAgentView);
    assert!(app.agent_view.is_none());
}

#[test]
fn enter_or_right_on_another_agents_row_switches_straight_to_it() {
    let mut app = two_agents();
    app.open_agent_view("a1");
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), agent("a2"));
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::ViewAgent("a2".to_string())
    );
    assert_eq!(app.agent_view.as_deref(), Some("a2"));
}

#[test]
fn enter_on_the_session_in_view_only_closes_the_page() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.agents_overview().is_none());
    assert!(app.agent_view.is_none());
}

#[test]
fn up_and_down_walk_the_sessions_and_wrap_at_both_ends() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Up));
    assert_eq!(highlighted(&app), agent("a2"), "↑ from the top wraps");
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        highlighted(&app),
        SessionRef::Main,
        "↓ from the bottom wraps"
    );
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), agent("a2"));
}

#[test]
fn esc_left_and_ctrl_c_close_the_page_without_switching() {
    for close in [key(KeyCode::Esc), key(KeyCode::Left), ctrl('c')] {
        let mut app = two_agents();
        app.on_key(key(KeyCode::Left));
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.on_key(close), Action::None, "{close:?}");
        assert!(app.agents_overview().is_none(), "{close:?}");
        assert!(app.agent_view.is_none(), "{close:?}");
    }
}

#[test]
fn x_stops_the_highlighted_agent_and_does_nothing_on_main() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert!(app.agents_overview().is_some(), "x on main keeps the page");
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".to_string())
    );
    assert!(app.agents_overview().is_some(), "the page stays to show it");
}

#[test]
fn the_page_owns_every_key_while_open() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Char('h')));
    assert!(app.input.is_empty(), "typing never reaches the composer");
    assert_eq!(app.on_key(key(KeyCode::Char('?'))), Action::None);
    assert!(!app.shortcuts_open);
    assert!(app.agents_overview().is_some());
}

#[test]
fn the_highlight_stays_on_its_session_as_the_roster_changes() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), agent("a2"));
    // A row above it leaving keeps the highlight on its agent…
    app.remove_agent("a1");
    assert_eq!(highlighted(&app), agent("a2"));
    // …and a new launch below it doesn't move it either.
    let mut spec = agent_specs(true).remove(0);
    spec.id = "a3".to_string();
    app.start_agent_group(true, &[spec]);
    assert_eq!(highlighted(&app), agent("a2"));
    assert_eq!(
        app.sessions(),
        vec![SessionRef::Main, agent("a2"), agent("a3")]
    );
}

#[test]
fn a_highlighted_row_that_leaves_hands_the_highlight_to_its_neighbour() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), agent("a1"));
    app.remove_agent("a1");
    assert_eq!(
        highlighted(&app),
        agent("a2"),
        "the row that took its place"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        highlighted(&app),
        SessionRef::Main,
        "and the walk goes on from there"
    );
}

#[test]
fn the_page_closes_when_its_last_agent_leaves_the_roster() {
    // A switcher with only `main` left has nothing to switch to — the ↓
    // manager band's rule for its last shell (docs/tools/background.md).
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    app.remove_agent("a1");
    assert!(app.agents_overview().is_some());
    app.remove_agent("a2");
    assert!(app.agents_overview().is_none());
    // A cleared row leaves the same way.
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    for id in ["a1", "a2"] {
        app.stop_agent(id);
        app.stop_agent(id);
    }
    assert!(app.agents_overview().is_none());
}

#[test]
fn alt_right_and_alt_left_switch_to_the_next_and_previous_session() {
    let mut app = two_agents();
    assert_eq!(
        app.on_key(alt(KeyCode::Right)),
        Action::ViewAgent("a1".to_string())
    );
    assert_eq!(
        app.on_key(alt(KeyCode::Right)),
        Action::ViewAgent("a2".to_string())
    );
    assert_eq!(
        app.on_key(alt(KeyCode::Right)),
        Action::LeaveAgentView,
        "past the last agent it wraps to main"
    );
    assert!(app.agent_view.is_none());
    assert_eq!(
        app.on_key(alt(KeyCode::Left)),
        Action::ViewAgent("a2".to_string()),
        "and backwards from main to the last agent"
    );
}

#[test]
fn option_b_and_f_switch_too_where_a_terminal_sends_them_for_option_arrows() {
    // macOS terminals send Option+←/→ as the readline word keys unless
    // enhanced key reporting is on (codex's word-motion fallback). On an
    // empty composer those keys have no word to move over.
    let mut app = two_agents();
    assert_eq!(
        app.on_key(alt(KeyCode::Char('f'))),
        Action::ViewAgent("a1".to_string())
    );
    assert_eq!(app.on_key(alt(KeyCode::Char('b'))), Action::LeaveAgentView);
}

#[test]
fn alt_arrows_keep_word_motion_with_a_draft_or_nothing_to_switch_to() {
    let mut app = two_agents();
    type_str(&mut app, "one two");
    assert_eq!(app.on_key(alt(KeyCode::Left)), Action::None);
    assert_eq!(app.input.cursor(), 4, "moved one word left");
    assert!(app.agent_view.is_none());
    assert_eq!(app.on_key(alt(KeyCode::Char('b'))), Action::None);
    assert_eq!(app.input.cursor(), 0);
    let mut app = App::new();
    assert_eq!(app.on_key(alt(KeyCode::Right)), Action::None);
    assert!(app.agent_view.is_none());
}

#[test]
fn the_roster_selection_switches_through_the_same_door() {
    // ↓ into the footer roster and Enter on an agent: the switch the
    // overview makes, with the roster's memory of the pick kept.
    let mut app = two_agents();
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a1".to_string())
    );
    // A switch by Alt+→ is a pick too: ↓ then reopens on the agent in view.
    assert_eq!(
        app.on_key(alt(KeyCode::Right)),
        Action::ViewAgent("a2".to_string())
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(2));
}

#[test]
fn the_footer_offers_left_only_where_it_opens_the_page() {
    let app = App::new();
    assert!(!app.agents_hint_visible(), "no agents");
    let mut app = two_agents();
    assert!(app.agents_hint_visible());
    type_str(&mut app, "a");
    assert!(!app.agents_hint_visible(), "a draft owns ←");
    let mut app = two_agents();
    app.on_key(key(KeyCode::Left));
    assert!(!app.agents_hint_visible(), "the page is already open");
}

#[test]
fn the_page_opens_over_nothing_else_and_dismisses_the_shortcuts_band() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Char('?')));
    assert!(app.shortcuts_open);
    // The band closes on any other key and the key still acts.
    app.on_key(key(KeyCode::Left));
    assert!(!app.shortcuts_open);
    assert!(app.agents_overview().is_some());
}

#[test]
fn the_open_page_blanks_the_ctrl_b_hint_it_would_swallow() {
    // The page owns every key, so Ctrl+B does nothing while it is open: the
    // running cell it keeps visible above itself must not advertise it (the
    // ↓ band's rule, docs/tools/background.md).
    let mut app = two_agents();
    app.start_tool("Bash", "sleep 100", None);
    app.set_command_elapsed(Some(std::time::Duration::from_secs(5)));
    assert!(app.background_hint_elapsed().is_some());
    app.on_key(key(KeyCode::Left));
    assert!(app.agents_overview().is_some());
    assert_eq!(
        app.background_hint_elapsed(),
        None,
        "the page swallows Ctrl+B"
    );
    app.on_key(key(KeyCode::Esc));
    assert!(
        app.background_hint_elapsed().is_some(),
        "the hint clock returns when the page closes"
    );
}
