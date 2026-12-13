//! The agent command center (`docs/agents/agent-command-center.md`): what
//! opens it, its rows and tabs, and every key it owns.

use super::*;

use crate::agents::AgentStatus;

/// An idle conversation whose turn launched two background agents, `a1` and
/// `a2`, both still working.
fn center_app() -> App {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app.finish_agent_group(true, &[launched("a1"), launched("a2")]);
    app.end_turn(1);
    app
}

fn launched(id: &str) -> AgentCallDone {
    AgentCallDone {
        id: id.to_string(),
        output: "launched".to_string(),
        ok: true,
    }
}

/// `id` answered and settled, as a finished agent does.
fn finish(app: &mut App, id: &str) {
    app.apply_agent_event(id, &StreamEvent::Chunk("It is sunny.".into()));
    app.apply_agent_event(id, &StreamEvent::StreamDone);
}

fn agent(id: &str) -> AgentsRowId {
    AgentsRowId::Agent(id.to_string())
}

/// The ids of the rows the open page lists, in order.
fn listed(app: &App) -> Vec<AgentsRowId> {
    app.agents_page_rows().iter().map(AgentsRow::id).collect()
}

/// The id of the highlighted row.
fn highlighted(app: &App) -> Option<AgentsRowId> {
    let rows = app.agents_page_rows();
    app.agents_page_highlight().map(|index| rows[index].id())
}

#[test]
fn left_on_an_empty_composer_opens_the_page_on_main() {
    let mut app = center_app();
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    let page = app.agents_page.as_ref().expect("← opened the page");
    assert_eq!(page.filter, AgentsFilter::All);
    assert_eq!(highlighted(&app), Some(AgentsRowId::Main));
    assert_eq!(
        listed(&app),
        vec![AgentsRowId::Main, agent("a1"), agent("a2")]
    );
}

#[test]
fn left_with_no_agent_to_list_stays_the_cursor_key() {
    let mut app = App::new();
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert!(app.agents_page.is_none());
    assert!(!app.agents_page_available());
}

#[test]
fn left_with_a_draft_moves_the_cursor_and_opens_nothing() {
    let mut app = center_app();
    type_chars(&mut app, "ab");
    app.on_key(key(KeyCode::Left));
    assert!(app.agents_page.is_none());
    assert_eq!(app.input.cursor(), 1, "the caret stepped back one");
}

#[test]
fn left_from_an_agent_view_opens_on_the_viewed_agent() {
    // Codex opens its center on the task on screen; here that is the
    // conversation in view.
    let mut app = center_app();
    app.open_agent_view("a2");
    app.on_key(key(KeyCode::Left));
    assert!(app.agents_page.is_some());
    assert_eq!(highlighted(&app), Some(agent("a2")));
}

#[test]
fn left_through_the_roster_selection_opens_the_page() {
    // The ↓ roster claims its own keys and lets the rest through after
    // clearing itself: ← reaches the composer, which opens the page.
    let mut app = center_app();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(0));
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.agent_selection(), None);
    assert!(app.agents_page.is_some());
}

#[test]
fn left_through_a_lit_shell_indicator_opens_the_page() {
    // The footer's lit shell indicator lets ← through the same way: it
    // clears its highlight, and the composer's ← opens the page.
    let mut app = center_app();
    app.bg_started("b1", "ping google.com", None, true, None);
    app.on_key(key(KeyCode::Down));
    assert!(app.background_focused(), "↓ lights the shell indicator");
    app.on_key(key(KeyCode::Left));
    assert!(!app.background_focused());
    assert!(app.agents_page.is_some());
}

#[test]
fn opening_closes_the_bands_and_a_primed_backtrack() {
    let mut app = center_app();
    app.shortcuts_open = true;
    app.backtrack.primed = true;
    app.open_agents_page();
    assert!(!app.shortcuts_open);
    assert!(!app.backtrack.primed);
    assert!(app.command_menu.is_none());
    assert!(app.file_search.is_none());
    assert!(app.skill_picker.is_none());
}

#[test]
fn the_hint_shows_exactly_while_left_would_open_the_page() {
    let mut app = center_app();
    assert!(app.agents_hint_shown());
    // A draft takes it away…
    type_chars(&mut app, "x");
    assert!(!app.agents_hint_shown(), "a draft");
    app.on_key(key(KeyCode::Backspace));
    assert!(app.agents_hint_shown());
    // …and so does the palette, which ← would not reach past.
    type_chars(&mut app, "/");
    assert!(!app.agents_hint_shown(), "the palette is open");
    app.on_key(key(KeyCode::Backspace));
    // …and shell mode.
    app.shell_mode = true;
    assert!(!app.agents_hint_shown(), "a ! line");
    app.shell_mode = false;
    // …and a conversation with no agent at all.
    assert!(!App::new().agents_hint_shown());
}

#[test]
fn slash_agents_opens_the_page() {
    let mut app = center_app();
    type_chars(&mut app, "/agents");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.agents_page.is_some());
    assert_eq!(app.input.text(), "", "the command was consumed");
}

#[test]
fn slash_agents_with_no_agent_opens_nothing_and_says_so() {
    let mut app = App::new();
    type_chars(&mut app, "/agents");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(AGENTS_EMPTY_NOTICE.to_string())
    );
    assert!(app.agents_page.is_none());
}

#[test]
fn each_row_lists_under_its_group() {
    let mut app = App::new();
    app.begin_stream();
    let mut specs = agent_specs(true);
    specs.push(AgentSpec {
        id: "a3".to_string(),
        description: "Read the logs".to_string(),
        ..specs[0].clone()
    });
    specs.push(AgentSpec {
        id: "a4".to_string(),
        description: "Fetch Lima weather".to_string(),
        ..specs[0].clone()
    });
    app.start_agent_group(true, &specs);
    let group = |app: &App, id: &str| {
        app.agents_rows()
            .into_iter()
            .find(|row| row.id() == agent(id))
            .map(|row| row.group())
    };
    // A turn runs: main works, and a launched agent works from the start.
    assert_eq!(app.agents_rows()[0].group(), AgentsGroup::Working);
    assert_eq!(group(&app, "a1"), Some(AgentsGroup::Working), "pending");
    app.apply_agent_event("a1", &StreamEvent::Chunk("on it".into()));
    assert_eq!(group(&app, "a1"), Some(AgentsGroup::Working), "running");
    finish(&mut app, "a2");
    assert_eq!(group(&app, "a2"), Some(AgentsGroup::Ready), "finished");
    app.apply_agent_event("a3", &StreamEvent::Error("boom".into()));
    assert_eq!(group(&app, "a3"), Some(AgentsGroup::Inactive), "failed");
    app.stop_agent("a4");
    assert_eq!(group(&app, "a4"), Some(AgentsGroup::Inactive), "stopped");
    // The turn over, main is ready for the next message.
    app.end_turn(1);
    assert_eq!(app.agents_rows()[0].group(), AgentsGroup::Ready);
}

#[test]
fn the_rows_are_main_then_the_roster_then_the_retired_newest_first() {
    let mut app = center_app();
    finish(&mut app, "a1");
    finish(&mut app, "a2");
    // The sweep retires a1, then a2: the newest retired lists first.
    app.remove_agent("a1");
    app.remove_agent("a2");
    app.begin_stream();
    let mut later = agent_specs(true);
    later.truncate(1);
    later[0].id = "a3".to_string();
    app.start_agent_group(true, &later);
    app.open_agents_page();
    assert_eq!(
        listed(&app),
        vec![AgentsRowId::Main, agent("a3"), agent("a2"), agent("a1")]
    );
    let retired: Vec<bool> = app
        .agents_rows()
        .iter()
        .map(|row| matches!(row, AgentsRow::Agent { retired: true, .. }))
        .collect();
    assert_eq!(retired, vec![false, false, true, true]);
}

#[test]
fn a_cleared_agent_leaves_the_page_until_a_resume_brings_it_back() {
    let mut app = center_app();
    finish(&mut app, "a1");
    assert_eq!(app.stop_agent("a1"), Some(AgentStop::Cleared));
    app.open_agents_page();
    assert_eq!(listed(&app), vec![AgentsRowId::Main, agent("a2")]);
    // The sweep retires the cleared row; it stays off the page…
    app.remove_agent("a1");
    assert_eq!(listed(&app), vec![AgentsRowId::Main, agent("a2")]);
    // …until the lead resumes it.
    app.resume_agent("a1", "Fetch Warsaw weather", "general-purpose", "?");
    assert_eq!(
        listed(&app),
        vec![AgentsRowId::Main, agent("a2"), agent("a1")]
    );
}

#[test]
fn the_counts_cover_every_row() {
    let mut app = center_app();
    finish(&mut app, "a1");
    app.open_agents_page();
    assert_eq!(app.agents_filter_count(AgentsFilter::All), 3);
    assert_eq!(app.agents_filter_count(AgentsFilter::Working), 1, "a2");
    assert_eq!(app.agents_filter_count(AgentsFilter::Ready), 2, "main, a1");
    assert_eq!(app.agents_filter_count(AgentsFilter::Inactive), 0);
}

#[test]
fn tab_walks_the_tabs_and_shift_tab_walks_back() {
    let mut app = center_app();
    app.open_agents_page();
    let filter = |app: &App| app.agents_page.as_ref().map(|page| page.filter);
    for expected in [
        AgentsFilter::Working,
        AgentsFilter::Ready,
        AgentsFilter::Inactive,
        AgentsFilter::All,
    ] {
        app.on_key(key(KeyCode::Tab));
        assert_eq!(filter(&app), Some(expected));
    }
    app.on_key(backtab());
    assert_eq!(filter(&app), Some(AgentsFilter::Inactive));
}

#[test]
fn a_tab_lists_only_its_rows() {
    let mut app = center_app();
    finish(&mut app, "a1");
    app.open_agents_page();
    app.on_key(key(KeyCode::Tab));
    assert_eq!(listed(&app), vec![agent("a2")], "Working");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(listed(&app), vec![AgentsRowId::Main, agent("a1")], "Ready");
    app.on_key(key(KeyCode::Tab));
    assert!(listed(&app).is_empty(), "nothing is inactive");
    assert_eq!(app.agents_page_highlight(), None);
}

#[test]
fn up_and_down_wrap_and_home_and_end_jump() {
    let mut app = center_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), Some(agent("a1")));
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), Some(AgentsRowId::Main), "↓ wraps");
    app.on_key(key(KeyCode::Up));
    assert_eq!(highlighted(&app), Some(agent("a2")), "↑ wraps");
    app.on_key(key(KeyCode::Home));
    assert_eq!(highlighted(&app), Some(AgentsRowId::Main));
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), Some(agent("a2")));
}

#[test]
fn the_highlight_stays_on_its_agent_as_rows_change() {
    // The page remembers the highlighted row's id, not its index: an agent
    // above it leaving the tab doesn't move the highlight to another agent.
    let mut app = center_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::Tab));
    assert_eq!(listed(&app), vec![agent("a1"), agent("a2")]);
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), Some(agent("a2")));
    finish(&mut app, "a1");
    assert_eq!(listed(&app), vec![agent("a2")]);
    assert_eq!(highlighted(&app), Some(agent("a2")));
}

#[test]
fn a_highlight_whose_row_left_the_tab_falls_to_the_first_row() {
    let mut app = center_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::Tab));
    assert_eq!(highlighted(&app), Some(agent("a1")), "main isn't working");
    finish(&mut app, "a1");
    assert_eq!(highlighted(&app), Some(agent("a2")));
    // The next move starts from the row on screen.
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        highlighted(&app),
        Some(agent("a2")),
        "one row: ↓ wraps onto it"
    );
}

#[test]
fn enter_on_an_agent_opens_its_view_and_closes_the_page() {
    let mut app = center_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a1".to_string())
    );
    assert!(app.agents_page.is_none());
    assert_eq!(app.agent_view.as_deref(), Some("a1"));
}

#[test]
fn right_opens_the_highlighted_row_too() {
    let mut app = center_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::End));
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::ViewAgent("a2".to_string())
    );
}

#[test]
fn enter_on_another_agent_switches_the_view() {
    let mut app = center_app();
    app.open_agent_view("a1");
    app.open_agents_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), Some(agent("a2")));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a2".to_string())
    );
    assert_eq!(app.agent_view.as_deref(), Some("a2"));
}

#[test]
fn enter_on_the_agent_on_screen_only_closes_the_page() {
    let mut app = center_app();
    app.open_agent_view("a1");
    app.open_agents_page();
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.agents_page.is_none());
    assert_eq!(app.agent_view.as_deref(), Some("a1"));
}

#[test]
fn enter_on_main_from_an_agent_view_returns_to_the_conversation() {
    let mut app = center_app();
    app.open_agent_view("a1");
    app.open_agents_page();
    app.on_key(key(KeyCode::Home));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::LeaveAgentView);
    assert!(app.agent_view.is_none());
    assert!(app.agents_page.is_none());
}

#[test]
fn enter_on_main_in_the_conversation_only_closes_the_page() {
    let mut app = center_app();
    app.open_agents_page();
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.agents_page.is_none());
    assert!(app.agent_view.is_none());
}

#[test]
fn enter_with_nothing_listed_does_nothing() {
    let mut app = center_app();
    app.open_agents_page();
    app.on_key(backtab());
    assert!(listed(&app).is_empty(), "nothing is inactive");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.agents_page.is_some(), "the page stays open");
}

#[test]
fn enter_on_a_retired_agent_brings_it_back_and_opens_its_view() {
    let mut app = center_app();
    finish(&mut app, "a1");
    app.remove_agent("a1");
    assert!(app.agent("a1").is_none(), "swept off the roster");
    app.open_agents_page();
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), Some(agent("a1")));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a1".to_string())
    );
    let run = app.agent("a1").expect("back on the roster");
    assert_eq!(run.status, AgentStatus::Done, "as it settled");
    assert_eq!(app.agent_view.as_deref(), Some("a1"));
    let retired = app
        .agents_rows()
        .iter()
        .any(|row| matches!(row, AgentsRow::Agent { retired: true, .. }));
    assert!(!retired, "and no longer among the retired");
}

#[test]
fn x_on_an_agent_stops_or_clears_it_and_the_page_stays() {
    // The roster's `x`: the boundary's stop decides between the two, as it
    // does for the roster (`App::stop_agent`).
    let mut app = center_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".to_string())
    );
    assert!(app.agents_page.is_some());
}

#[test]
fn x_on_a_retired_agent_clears_it_from_the_page() {
    let mut app = center_app();
    finish(&mut app, "a1");
    app.remove_agent("a1");
    app.open_agents_page();
    app.on_key(key(KeyCode::End));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert_eq!(listed(&app), vec![AgentsRowId::Main, agent("a2")]);
    assert_eq!(
        highlighted(&app),
        Some(agent("a2")),
        "the last row went: the highlight moves up one"
    );
}

#[test]
fn a_row_that_x_takes_away_hands_the_highlight_to_the_next() {
    // A settled agent's `x` is the clear: its row leaves, and the row that
    // takes its place is highlighted, so `x` after `x` works down the list.
    let mut app = center_app();
    finish(&mut app, "a1");
    app.open_agents_page();
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".to_string())
    );
    assert_eq!(
        app.stop_agent("a1"),
        Some(AgentStop::Cleared),
        "the boundary's"
    );
    assert_eq!(listed(&app), vec![AgentsRowId::Main, agent("a2")]);
    assert_eq!(highlighted(&app), Some(agent("a2")));
}

#[test]
fn a_stop_on_the_working_tab_moves_the_highlight_to_the_next_agent() {
    // A stopped agent is inactive, so it leaves the Working tab; on the All
    // tab it stays, red, and the highlight with it.
    let mut app = App::new();
    app.begin_stream();
    let mut specs = agent_specs(true);
    specs.push(AgentSpec {
        id: "a3".to_string(),
        description: "Fetch Lima weather".to_string(),
        ..specs[0].clone()
    });
    app.start_agent_group(true, &specs);
    app.finish_agent_group(true, &[launched("a1"), launched("a2"), launched("a3")]);
    app.end_turn(1);
    app.open_agents_page();
    app.on_key(key(KeyCode::Tab));
    assert_eq!(listed(&app), vec![agent("a1"), agent("a2"), agent("a3")]);
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a2".to_string())
    );
    app.stop_agent("a2");
    assert_eq!(listed(&app), vec![agent("a1"), agent("a3")]);
    assert_eq!(
        highlighted(&app),
        Some(agent("a3")),
        "the row below, not the first"
    );

    let mut app = center_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char('x')));
    app.stop_agent("a1");
    assert_eq!(
        highlighted(&app),
        Some(agent("a1")),
        "still listed under All"
    );
}

#[test]
fn x_on_main_does_nothing() {
    let mut app = center_app();
    app.open_agents_page();
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert!(app.agents_page.is_some());
    assert_eq!(app.input.text(), "", "nothing reached the composer");
}

#[test]
fn esc_left_and_ctrl_c_close_the_page() {
    for close in [key(KeyCode::Esc), key(KeyCode::Left), ctrl('c')] {
        let mut app = center_app();
        app.open_agents_page();
        assert_eq!(app.on_key(close), Action::None);
        assert!(app.agents_page.is_none(), "{close:?} closed it");
    }
}

#[test]
fn the_page_owns_every_other_key() {
    let mut app = center_app();
    app.open_agents_page();
    type_chars(&mut app, "hello?/@");
    assert!(app.agents_page.is_some());
    assert_eq!(app.input.text(), "");
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none());
}

#[test]
fn ctrl_o_and_ctrl_d_reach_their_overlays_over_the_page() {
    let mut app = center_app();
    app.open_agents_page();
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert!(
        app.agents_page.is_some(),
        "the page waits under the overlay"
    );
}

#[test]
fn clearing_the_conversation_closes_the_page() {
    let mut app = center_app();
    app.open_agents_page();
    app.clear_conversation();
    assert!(app.agents_page.is_none());
}

#[test]
fn the_page_blanks_the_ctrl_b_hint_it_would_swallow() {
    // Opened mid-turn, the page owns every key, so the running cell above it
    // must not advertise a Ctrl+B it would swallow (docs/tools/background.md).
    let mut app = center_app();
    app.begin_stream();
    app.start_tool("Bash", "sleep 100", None);
    app.set_command_elapsed(Some(std::time::Duration::from_secs(5)));
    assert!(app.background_hint_elapsed().is_some());
    app.open_agents_page();
    assert_eq!(app.background_hint_elapsed(), None);
    app.close_agents_page();
    assert!(app.background_hint_elapsed().is_some());
}
