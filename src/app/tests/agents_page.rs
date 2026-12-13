//! The agent command center (`docs/agents/agent-command-center.md`): what
//! opens it, its rows and tabs, and every key it owns.

use super::*;

use std::path::PathBuf;
use std::time::Duration;

use crate::agents::AgentStatus;
use crate::session::SessionSummary;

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

/// The rollout file of conversation `n`.
fn rollout(n: u64) -> PathBuf {
    PathBuf::from(format!("/sessions/rollout-{n}.jsonl"))
}

/// A conversation the process runs in the background, as the boundary
/// reports it: one that works or needs you has a turn running.
fn background(id: u64, title: &str, state: ConversationState) -> BackgroundConversation {
    let busy = state != ConversationState::Ready;
    BackgroundConversation {
        id,
        title: title.to_string(),
        state,
        runtime: Duration::from_secs(48),
        waiting: None,
        agents: 0,
        shells: 0,
        running: busy,
        turn_running: busy,
        failed: false,
        path: Some(rollout(id)),
    }
}

/// A saved conversation of this directory, last written `age` seconds ago.
fn saved(n: u64, title: &str, age: u64) -> SessionSummary {
    SessionSummary {
        path: rollout(n),
        updated_secs: age,
        preview: title.to_string(),
        ..SessionSummary::default()
    }
}

fn conversation(id: u64) -> AgentsRowId {
    AgentsRowId::Conversation(id)
}

fn saved_row(n: u64) -> AgentsRowId {
    AgentsRowId::Saved(rollout(n))
}

/// [`center_app`] with three conversations in the background: 7 needs you,
/// 8 works, 9 is ready.
fn conversations_app() -> App {
    let mut app = center_app();
    app.set_background_conversations(vec![
        background(7, "Port the theme picker", ConversationState::NeedsYou),
        background(8, "Fix the wrap bug", ConversationState::Working),
        background(9, "Rename the config dir", ConversationState::Ready),
    ]);
    app
}

/// Open the page and answer the listing it asks for with `list`, as the
/// boundary's worker does.
fn open_with_saved(app: &mut App, list: Vec<SessionSummary>) {
    let Action::ListConversations(round) = app.open_agents_page() else {
        panic!("opening asks for the saved conversations");
    };
    app.set_saved_conversations(round, list);
}

/// The open page's tab.
fn tab(app: &App) -> Option<AgentsFilter> {
    app.agents_page.as_ref().map(|page| page.filter)
}

#[test]
fn left_on_an_empty_composer_opens_the_page_on_main() {
    let mut app = center_app();
    assert!(matches!(
        app.on_key(key(KeyCode::Left)),
        Action::ListConversations(_)
    ));
    let page = app.agents_page.as_ref().expect("← opened the page");
    assert_eq!(page.filter, AgentsFilter::All);
    assert_eq!(highlighted(&app), Some(AgentsRowId::Main));
    assert_eq!(
        listed(&app),
        vec![AgentsRowId::Main, agent("a1"), agent("a2")]
    );
}

#[test]
fn left_with_no_agent_opens_the_page_on_main_alone() {
    // `main` is always a row and `n` starts another conversation, so the
    // page always has something to do, as codex's does.
    let mut app = App::new();
    assert!(matches!(
        app.on_key(key(KeyCode::Left)),
        Action::ListConversations(_)
    ));
    assert!(app.agents_page.is_some());
    assert_eq!(listed(&app), vec![AgentsRowId::Main]);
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
    // A conversation with no agent opens the page too.
    assert!(App::new().agents_hint_shown());
}

#[test]
fn slash_agents_opens_the_page() {
    let mut app = center_app();
    type_chars(&mut app, "/agents");
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::ListConversations(_)
    ));
    assert!(app.agents_page.is_some());
    assert_eq!(app.input.text(), "", "the command was consumed");
}

#[test]
fn slash_agents_with_no_agent_opens_the_page_too() {
    let mut app = App::new();
    type_chars(&mut app, "/agents");
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::ListConversations(_)
    ));
    assert_eq!(listed(&app), vec![AgentsRowId::Main]);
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
    assert_eq!(app.agents_filter_count(AgentsFilter::NeedsYou), 0);
    assert_eq!(app.agents_filter_count(AgentsFilter::Working), 1, "a2");
    assert_eq!(app.agents_filter_count(AgentsFilter::Ready), 2, "main, a1");
    assert_eq!(app.agents_filter_count(AgentsFilter::Inactive), 0);
}

#[test]
fn tab_walks_the_tabs_and_shift_tab_walks_back() {
    let mut app = center_app();
    app.open_agents_page();
    for expected in [
        AgentsFilter::NeedsYou,
        AgentsFilter::Working,
        AgentsFilter::Ready,
        AgentsFilter::Inactive,
        AgentsFilter::All,
    ] {
        app.on_key(key(KeyCode::Tab));
        assert_eq!(tab(&app), Some(expected));
    }
    app.on_key(backtab());
    assert_eq!(tab(&app), Some(AgentsFilter::Inactive));
}

#[test]
fn a_tab_lists_only_its_rows() {
    let mut app = center_app();
    finish(&mut app, "a1");
    app.open_agents_page();
    app.on_key(key(KeyCode::Tab));
    assert!(listed(&app).is_empty(), "nothing needs you");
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

#[test]
fn background_conversations_list_after_main_and_its_agents() {
    let mut app = conversations_app();
    app.open_agents_page();
    assert_eq!(
        listed(&app),
        vec![
            AgentsRowId::Main,
            agent("a1"),
            agent("a2"),
            conversation(7),
            conversation(8),
            conversation(9),
        ]
    );
}

#[test]
fn a_background_conversation_lists_under_its_state() {
    let mut app = conversations_app();
    app.open_agents_page();
    assert_eq!(app.agents_filter_count(AgentsFilter::NeedsYou), 1, "7");
    assert_eq!(
        app.agents_filter_count(AgentsFilter::Working),
        3,
        "a1, a2 and 8"
    );
    assert_eq!(app.agents_filter_count(AgentsFilter::Ready), 2, "main, 9");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(tab(&app), Some(AgentsFilter::NeedsYou));
    assert_eq!(listed(&app), vec![conversation(7)]);
    assert_eq!(highlighted(&app), Some(conversation(7)));
}

#[test]
fn saved_conversations_join_the_list_once_listed() {
    let mut app = conversations_app();
    open_with_saved(
        &mut app,
        vec![
            saved(1, "Add /usage", 172_800),
            saved(2, "Rename it", 400_000),
        ],
    );
    let rows = listed(&app);
    assert_eq!(rows[rows.len() - 2..], [saved_row(1), saved_row(2)]);
    assert_eq!(
        app.agents_filter_count(AgentsFilter::Inactive),
        2,
        "a saved conversation is inactive"
    );
}

#[test]
fn a_listing_for_an_earlier_page_is_dropped() {
    let mut app = center_app();
    let Action::ListConversations(first) = app.open_agents_page() else {
        panic!("opening asks for the saved conversations");
    };
    app.close_agents_page();
    let Action::ListConversations(second) = app.open_agents_page() else {
        panic!("opening asks for the saved conversations");
    };
    assert_ne!(first, second, "each page asks under its own round");
    app.set_saved_conversations(first, vec![saved(1, "Stale", 60)]);
    assert!(!listed(&app).contains(&saved_row(1)), "an earlier page's");
    app.set_saved_conversations(second, vec![saved(2, "Fresh", 60)]);
    assert!(listed(&app).contains(&saved_row(2)));
    app.close_agents_page();
    app.set_saved_conversations(second, vec![saved(3, "Late", 60)]);
    assert!(app.agents_page.is_none(), "a late listing opens nothing");
}

#[test]
fn a_conversation_live_in_the_background_is_not_listed_as_saved() {
    let mut app = conversations_app();
    open_with_saved(
        &mut app,
        vec![saved(8, "Fix the wrap bug", 30), saved(1, "Add /usage", 60)],
    );
    let rows = listed(&app);
    assert!(rows.contains(&conversation(8)));
    assert!(!rows.contains(&saved_row(8)), "live, so not saved");
    assert!(rows.contains(&saved_row(1)));
}

#[test]
fn the_saved_rows_stop_at_their_cap() {
    let mut app = App::new();
    let max = u64::try_from(CONVERSATIONS_SAVED_MAX).expect("small");
    let list = (0..max + 3).map(|n| saved(n, "Saved", n * 60)).collect();
    open_with_saved(&mut app, list);
    let rows = listed(&app);
    assert_eq!(rows.len(), 1 + CONVERSATIONS_SAVED_MAX, "main and the cap");
    assert_eq!(rows[1], saved_row(0), "the newest first");
}

#[test]
fn n_starts_a_new_conversation_and_closes_the_page() {
    let mut app = center_app();
    app.open_agents_page();
    assert_eq!(app.on_key(key(KeyCode::Char('n'))), Action::NewConversation);
    assert!(app.agents_page.is_none());
}

#[test]
fn enter_on_a_background_conversation_switches_to_it() {
    let mut app = conversations_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), Some(conversation(9)));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::ShowConversation(9));
    assert!(app.agents_page.is_none());
}

#[test]
fn enter_on_a_saved_conversation_opens_it() {
    let mut app = App::new();
    open_with_saved(&mut app, vec![saved(1, "Add /usage", 60)]);
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), Some(saved_row(1)));
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::OpenConversation(rollout(1))
    );
    assert!(app.agents_page.is_none());
}

#[test]
fn x_on_a_conversation_stops_its_turn_and_the_page_stays() {
    // 7 needs you mid-turn: `x` stops the turn its prompt waits in.
    let mut app = conversations_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::Tab));
    assert_eq!(highlighted(&app), Some(conversation(7)));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopConversation(7)
    );
    assert!(app.agents_page.is_some());
}

#[test]
fn x_on_a_conversation_with_no_turn_running_does_nothing() {
    let mut app = conversations_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), Some(conversation(9)));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert_eq!(highlighted(&app), Some(conversation(9)));
}

#[test]
fn x_on_a_saved_conversation_does_nothing() {
    let mut app = App::new();
    open_with_saved(&mut app, vec![saved(1, "Add /usage", 60)]);
    app.on_key(key(KeyCode::End));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert_eq!(listed(&app), vec![AgentsRowId::Main, saved_row(1)]);
}

#[test]
fn a_stop_on_the_working_tab_hands_the_highlight_to_the_next_row() {
    // A stopped conversation is ready, so it leaves the Working tab: the
    // row below takes the highlight, as after an agent's stop.
    let mut app = App::new();
    app.set_background_conversations(vec![
        background(7, "Port the theme picker", ConversationState::Working),
        background(8, "Fix the wrap bug", ConversationState::Working),
    ]);
    app.open_agents_page();
    app.on_key(key(KeyCode::Tab));
    app.on_key(key(KeyCode::Tab));
    assert_eq!(listed(&app), vec![conversation(7), conversation(8)]);
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopConversation(7)
    );
    // The boundary stops its turn and reports it ready.
    app.set_background_conversations(vec![
        background(7, "Port the theme picker", ConversationState::Ready),
        background(8, "Fix the wrap bug", ConversationState::Working),
    ]);
    assert_eq!(highlighted(&app), Some(conversation(8)));
}

#[test]
fn the_highlight_follows_its_conversation_as_the_list_changes() {
    let mut app = conversations_app();
    app.open_agents_page();
    app.on_key(key(KeyCode::End));
    app.on_key(key(KeyCode::Up));
    assert_eq!(highlighted(&app), Some(conversation(8)));
    // 7 closed in the background, and 8 finished its turn.
    app.set_background_conversations(vec![
        background(9, "Rename the config dir", ConversationState::Ready),
        background(8, "Fix the wrap bug", ConversationState::Ready),
    ]);
    assert_eq!(highlighted(&app), Some(conversation(8)));
}
