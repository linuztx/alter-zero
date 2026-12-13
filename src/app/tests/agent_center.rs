//! The agent command center: `←` on an empty composer, `/agents`, its rows,
//! tabs and keys (`docs/agents/command-center.md`).

use super::*;
use crate::agents::AgentStatus;

fn left() -> KeyEvent {
    key(KeyCode::Left)
}

/// An app whose conversation asked for the demo's two background agents,
/// both still running, with the turn that launched them over.
fn two_agents() -> App {
    let mut app = App::new();
    app.record_user_message("check the weather in two cities");
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app.finish_agent_group(
        true,
        &[
            AgentCallDone {
                id: "a1".into(),
                output: "launched".into(),
                ok: true,
            },
            AgentCallDone {
                id: "a2".into(),
                output: "launched".into(),
                ok: true,
            },
        ],
    );
    app.apply_agent_event("a1", &StreamEvent::Chunk("looking".into()));
    app.apply_agent_event("a2", &StreamEvent::Chunk("looking".into()));
    app.finish_stream();
    app.end_turn(1);
    app
}

/// Settle `id` as done, its answer `answer`.
fn finish(app: &mut App, id: &str, answer: &str) {
    app.apply_agent_event(id, &StreamEvent::Chunk(answer.into()));
    app.apply_agent_event(id, &StreamEvent::StreamDone);
}

/// A row as the assertions name it: `main`, an agent's id, `conversation
/// {id}` for another live conversation, `saved {title}` for a saved one.
fn row_name(row: &AgentCenterRow<'_>) -> String {
    match row.session {
        CenterSession::Main => "main".to_string(),
        CenterSession::Agent(run) => run.id.clone(),
        CenterSession::Conversation(live) => format!("conversation {}", live.id),
        CenterSession::Saved(saved) => format!("saved {}", saved.title),
    }
}

/// The rows the open center lists, by [`row_name`].
fn listed(app: &App) -> Vec<String> {
    let tab = app.agent_center.as_ref().expect("the center is open").tab;
    app.agent_center_rows(tab).iter().map(row_name).collect()
}

/// The row the open center highlights, by [`row_name`].
fn highlighted(app: &App) -> String {
    let tab = app.agent_center.as_ref().expect("the center is open").tab;
    let rows = app.agent_center_rows(tab);
    let index = app.agent_center_selected().expect("a row is highlighted");
    row_name(&rows[index])
}

fn open(app: &mut App) {
    assert_eq!(app.on_key(left()), Action::OpenAgentCenter);
}

// ===== the doors =====

#[test]
fn left_on_an_empty_composer_opens_the_center_on_main() {
    let mut app = two_agents();
    assert!(app.agent_center_openable());
    open(&mut app);
    let center = app.agent_center.as_ref().expect("open");
    assert_eq!(center.tab, AgentCenterTab::All);
    assert_eq!(highlighted(&app), "main", "it opens on the session in view");
}

#[test]
fn left_without_agents_keeps_its_old_meaning() {
    let mut app = App::new();
    exchange(&mut app, "hi", "hello");
    assert!(!app.agent_center_openable());
    assert_eq!(app.on_key(left()), Action::None);
    assert!(app.agent_center.is_none());
}

#[test]
fn left_with_a_draft_moves_the_caret() {
    let mut app = two_agents();
    type_chars(&mut app, "ab");
    assert_eq!(app.on_key(left()), Action::None);
    assert!(app.agent_center.is_none());
    assert_eq!(app.input.cursor(), 1, "the caret moved left");
}

#[test]
fn left_with_a_modifier_or_a_band_open_does_not_open_it() {
    let mut app = two_agents();
    app.on_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    assert!(app.agent_center.is_none(), "Shift+← is not the door");
    type_chars(&mut app, "/");
    assert!(app.command_menu.is_some());
    assert!(!app.agent_center_openable(), "the palette is open");
    let mut shell = two_agents();
    type_chars(&mut shell, "!");
    assert!(shell.shell_mode);
    assert!(!shell.agent_center_openable(), "shell mode");
}

#[test]
fn left_inside_an_agent_view_opens_on_that_agent() {
    let mut app = two_agents();
    app.open_agent_view("a2");
    open(&mut app);
    assert_eq!(highlighted(&app), "a2");
}

#[test]
fn left_in_the_roster_selection_opens_on_the_selected_row() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(1));
    open(&mut app);
    assert_eq!(app.agent_selection(), None, "the roster's `❯` hands over");
    assert_eq!(highlighted(&app), "a1");
}

#[test]
fn an_inactive_agent_alone_still_opens_it() {
    // Every agent swept off the roster: the footer has no rows left, but
    // the center still lists them.
    let mut app = two_agents();
    finish(&mut app, "a1", "sunny");
    finish(&mut app, "a2", "rainy");
    app.remove_agent("a1");
    app.remove_agent("a2");
    assert!(app.visible_agents().is_empty());
    assert!(app.agent_center_openable());
}

#[test]
fn opening_it_closes_the_bands() {
    let mut app = two_agents();
    app.on_key(key(KeyCode::Char('?')));
    assert!(app.shortcuts_open);
    open(&mut app);
    assert!(!app.shortcuts_open);
}

#[test]
fn slash_agents_opens_the_center() {
    let mut app = two_agents();
    type_chars(&mut app, "/agents");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenAgentCenter);
    assert!(app.agent_center.is_some());
}

#[test]
fn slash_agents_without_agents_is_refused_with_a_toast() {
    let mut app = App::new();
    exchange(&mut app, "hi", "hello");
    type_chars(&mut app, "/agents");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(AGENT_CENTER_EMPTY_NOTICE.to_string())
    );
    assert_eq!(AGENT_CENTER_EMPTY_NOTICE, "No agents in this conversation");
    assert!(app.agent_center.is_none());
}

#[test]
fn the_palette_lists_agents_right_after_worktree() {
    let worktree = COMMANDS
        .iter()
        .position(|c| c.name == "worktree")
        .expect("/worktree is registered");
    let cmd = &COMMANDS[worktree + 1];
    assert_eq!(cmd.name, "agents");
    assert_eq!(cmd.description, "Open the agent command center");
    assert_eq!(cmd.effect, CommandEffect::Agents);
}

// ===== rows, statuses, tabs =====

#[test]
fn the_rows_are_main_then_the_roster_then_the_inactive_newest_first() {
    let mut app = App::new();
    app.record_user_message("four agents");
    app.begin_stream();
    let mut specs = agent_specs(true);
    let mut more = agent_specs(true);
    more[0].id = "a3".into();
    more[1].id = "a4".into();
    specs.extend(more);
    app.start_agent_group(true, &specs);
    for id in ["a1", "a2", "a3", "a4"] {
        finish(&mut app, id, "ok");
    }
    // Swept in this order: a3 first, a1 last (the newest inactive).
    app.remove_agent("a3");
    app.remove_agent("a1");
    open(&mut app);
    assert_eq!(listed(&app), ["main", "a2", "a4", "a1", "a3"]);
}

#[test]
fn a_rows_status_says_how_it_is_and_its_tab_where_it_is() {
    let mut app = two_agents();
    app.begin_stream();
    app.start_agent_group(true, &{
        let mut specs = agent_specs(true);
        specs.truncate(1);
        specs[0].id = "a3".into();
        specs
    });
    finish(&mut app, "a1", "sunny");
    app.apply_agent_event("a2", &StreamEvent::Error("boom".into()));
    app.remove_agent("a2");
    let rows = app.agent_center_rows(AgentCenterTab::All);
    let shape: Vec<(String, AgentCenterStatus, AgentCenterTab)> = rows
        .iter()
        .map(|row| (row_name(row), row.status, row.tab))
        .collect();
    assert_eq!(
        shape,
        [
            (
                "main".to_string(),
                AgentCenterStatus::Working,
                AgentCenterTab::Working
            ),
            (
                "a1".to_string(),
                AgentCenterStatus::Done,
                AgentCenterTab::Ready
            ),
            (
                "a3".to_string(),
                AgentCenterStatus::Working,
                AgentCenterTab::Working
            ),
            (
                "a2".to_string(),
                AgentCenterStatus::Failed,
                AgentCenterTab::Inactive
            ),
        ]
    );
    app.finish_stream();
    app.end_turn(1);
    let rows = app.agent_center_rows(AgentCenterTab::All);
    assert_eq!(rows[0].status, AgentCenterStatus::Ready, "an idle main");
    assert_eq!(rows[0].tab, AgentCenterTab::Ready);
}

#[test]
fn a_stopped_agent_reads_stopped() {
    let mut app = two_agents();
    assert!(matches!(app.stop_agent("a1"), Some(AgentStop::Stopped(_))));
    let rows = app.agent_center_rows(AgentCenterTab::All);
    assert_eq!(rows[1].status, AgentCenterStatus::Stopped);
    assert_eq!(rows[1].tab, AgentCenterTab::Ready);
}

#[test]
fn a_settled_agent_with_a_follow_up_waiting_reads_working() {
    let mut app = two_agents();
    app.open_agent_view("a1");
    app.queue_agent_followup("and tomorrow?");
    finish(&mut app, "a1", "sunny");
    assert!(app.agent("a1").unwrap().status.is_final());
    let rows = app.agent_center_rows(AgentCenterTab::All);
    assert_eq!(rows[1].status, AgentCenterStatus::Working);
    assert_eq!(rows[1].tab, AgentCenterTab::Working);
}

#[test]
fn cleared_agents_are_not_listed() {
    let mut app = two_agents();
    finish(&mut app, "a1", "sunny");
    assert_eq!(app.stop_agent("a1"), Some(AgentStop::Cleared));
    open(&mut app);
    assert_eq!(listed(&app), ["main", "a2"]);
    // …nor once the sweep has retired the cleared entry.
    app.remove_agent("a1");
    assert_eq!(listed(&app), ["main", "a2"]);
}

#[test]
fn the_status_words_read_as_the_page_shows_them() {
    let words: Vec<&str> = [
        AgentCenterStatus::Working,
        AgentCenterStatus::Ready,
        AgentCenterStatus::Done,
        AgentCenterStatus::Failed,
        AgentCenterStatus::Stopped,
        AgentCenterStatus::NeedsInput,
        AgentCenterStatus::Inactive,
    ]
    .iter()
    .map(|status| status.label())
    .collect();
    assert_eq!(
        words,
        [
            "Working",
            "Ready",
            "Done",
            "Failed",
            "Stopped",
            "Needs input",
            "Inactive"
        ]
    );
    let tabs: Vec<&str> = AgentCenterTab::ALL.iter().map(|tab| tab.label()).collect();
    assert_eq!(tabs, ["All", "Needs you", "Working", "Ready", "Inactive"]);
}

#[test]
fn tab_and_shift_tab_walk_the_filters_and_wrap() {
    let mut app = two_agents();
    open(&mut app);
    let tab = |app: &App| app.agent_center.as_ref().unwrap().tab;
    app.on_key(key(KeyCode::Tab));
    assert_eq!(tab(&app), AgentCenterTab::NeedsYou);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(tab(&app), AgentCenterTab::Working);
    app.on_key(key(KeyCode::Tab));
    app.on_key(key(KeyCode::Tab));
    assert_eq!(tab(&app), AgentCenterTab::Inactive);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(tab(&app), AgentCenterTab::All, "Tab wraps");
    app.on_key(key(KeyCode::BackTab));
    assert_eq!(tab(&app), AgentCenterTab::Inactive, "Shift+Tab wraps back");
}

#[test]
fn a_tab_lists_only_its_rows() {
    let mut app = two_agents();
    finish(&mut app, "a1", "sunny");
    open(&mut app);
    app.on_key(key(KeyCode::Tab));
    assert!(
        listed(&app).is_empty(),
        "Needs you: no other conversation waits"
    );
    app.on_key(key(KeyCode::Tab));
    assert_eq!(listed(&app), ["a2"], "Working: main is idle");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(listed(&app), ["main", "a1"], "Ready");
    app.on_key(key(KeyCode::Tab));
    assert!(listed(&app).is_empty(), "Inactive: nothing swept yet");
    assert_eq!(app.agent_center_selected(), None, "nothing to highlight");
}

// ===== moving =====

#[test]
fn up_and_down_wrap_and_home_and_end_jump() {
    let mut app = two_agents();
    open(&mut app);
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), "a1");
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), "main", "↓ wraps");
    app.on_key(key(KeyCode::Up));
    assert_eq!(highlighted(&app), "a2", "↑ wraps");
    app.on_key(key(KeyCode::Home));
    assert_eq!(highlighted(&app), "main");
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), "a2");
}

#[test]
fn the_selection_follows_its_row_by_id() {
    let mut app = two_agents();
    finish(&mut app, "a1", "sunny");
    app.remove_agent("a1");
    open(&mut app);
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), "a1", "the inactive row, last");
    // A new agent lists ahead of it: the highlight stays on a1.
    app.begin_stream();
    app.start_agent_group(true, &{
        let mut specs = agent_specs(true);
        specs.truncate(1);
        specs[0].id = "a3".into();
        specs
    });
    assert_eq!(listed(&app), ["main", "a2", "a3", "a1"]);
    assert_eq!(highlighted(&app), "a1");
}

#[test]
fn a_row_that_leaves_hands_the_highlight_to_the_row_in_its_place() {
    let mut app = two_agents();
    finish(&mut app, "a1", "sunny");
    open(&mut app);
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), "a1");
    assert_eq!(app.stop_agent("a1"), Some(AgentStop::Cleared));
    assert_eq!(highlighted(&app), "a2", "the next row took its place");
    // The last row leaving hands it up.
    assert!(matches!(app.stop_agent("a2"), Some(AgentStop::Stopped(_))));
    assert_eq!(app.stop_agent("a2"), Some(AgentStop::Cleared));
    assert_eq!(highlighted(&app), "main");
}

#[test]
fn a_tab_without_the_highlighted_row_starts_on_its_first_row() {
    let mut app = two_agents();
    finish(&mut app, "a1", "sunny");
    open(&mut app);
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), "a1");
    app.on_key(key(KeyCode::Tab));
    assert!(listed(&app).is_empty(), "Needs you lists nothing here");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(listed(&app), ["a2"]);
    assert_eq!(highlighted(&app), "a2");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(highlighted(&app), "main", "Ready: a2 isn't in it");
}

// ===== acting =====

#[test]
fn enter_on_an_agent_opens_its_view_and_closes_the_center() {
    let mut app = two_agents();
    open(&mut app);
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a1".into())
    );
    assert_eq!(app.agent_view.as_deref(), Some("a1"));
    assert!(app.agent_center.is_none());
}

#[test]
fn enter_on_main_leaves_an_open_agent_view() {
    let mut app = two_agents();
    app.open_agent_view("a1");
    open(&mut app);
    app.on_key(key(KeyCode::Home));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::LeaveAgentView);
    assert!(app.agent_view.is_none());
    assert!(app.agent_center.is_none());
}

#[test]
fn enter_on_the_session_in_view_just_closes() {
    let mut app = two_agents();
    open(&mut app);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::CloseAgentCenter);
    assert!(app.agent_center.is_none());
    app.open_agent_view("a2");
    open(&mut app);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::CloseAgentCenter);
    assert_eq!(app.agent_view.as_deref(), Some("a2"));
}

#[test]
fn enter_on_an_inactive_agent_brings_it_back_and_opens_its_view() {
    let mut app = two_agents();
    finish(&mut app, "a1", "sunny");
    app.remove_agent("a1");
    assert!(app.agent("a1").is_none(), "swept off the roster");
    open(&mut app);
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), "a1");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a1".into())
    );
    let run = app.agent("a1").expect("back on the roster");
    assert_eq!(run.status, AgentStatus::Done, "as it was");
    assert!(!run.history.is_empty(), "with its transcript");
    assert_eq!(app.agent_view.as_deref(), Some("a1"));
    let rows = app.agent_center_rows(AgentCenterTab::All);
    let a1 = rows
        .iter()
        .filter(|row| row.agent_id() == Some("a1"))
        .count();
    assert_eq!(a1, 1, "listed once, off the inactive list");
}

#[test]
fn x_stops_a_running_agent_and_keeps_the_center_open() {
    let mut app = two_agents();
    open(&mut app);
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".into())
    );
    assert!(app.agent_center.is_some());
}

#[test]
fn x_on_a_settled_agent_is_the_clear() {
    let mut app = two_agents();
    finish(&mut app, "a1", "sunny");
    open(&mut app);
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".into()),
        "the boundary's stop clears a settled row"
    );
}

#[test]
fn x_on_an_inactive_agent_clears_it_from_the_page() {
    let mut app = two_agents();
    finish(&mut app, "a1", "sunny");
    app.remove_agent("a1");
    open(&mut app);
    app.on_key(key(KeyCode::End));
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert_eq!(listed(&app), ["main", "a2"]);
    assert_eq!(highlighted(&app), "a2");
}

#[test]
fn x_on_main_does_nothing() {
    let mut app = two_agents();
    app.begin_stream();
    open(&mut app);
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert!(app.turn_active(), "the main turn stops with Esc, not here");
    assert!(app.agent_center.is_some());
}

#[test]
fn esc_and_ctrl_c_close_it() {
    let mut app = two_agents();
    open(&mut app);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseAgentCenter);
    assert!(app.agent_center.is_none());
    open(&mut app);
    assert_eq!(app.on_key(ctrl('c')), Action::CloseAgentCenter);
    assert!(app.agent_center.is_none());
}

#[test]
fn it_owns_every_key() {
    // ← and → do nothing, so the auto-repeat of the ← that opened the page
    // acts on nothing in it; letters never reach the hidden composer.
    let mut app = two_agents();
    open(&mut app);
    for code in [
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Char('a'),
        KeyCode::Char('?'),
        KeyCode::Backspace,
    ] {
        assert_eq!(app.on_key(key(code)), Action::None, "{code:?}");
    }
    assert!(app.input.is_empty());
    assert!(app.agent_center.is_some());
    assert_eq!(highlighted(&app), "main");
}

#[test]
fn clear_closes_the_center() {
    let mut app = two_agents();
    open(&mut app);
    app.clear_conversation();
    assert!(app.agent_center.is_none());
}

#[test]
fn the_page_blanks_the_ctrl_b_hint_it_would_swallow() {
    // Opened mid-turn, the page owns every key, so the running cell above it
    // must not advertise a Ctrl+B it would swallow (docs/tools/background.md).
    let mut app = two_agents();
    app.record_user_message("now count the files");
    app.begin_stream();
    app.start_tool("Bash", "sleep 100", None);
    app.set_command_elapsed(Some(std::time::Duration::from_secs(5)));
    assert!(app.background_hint_elapsed().is_some());
    app.open_agent_center();
    assert_eq!(app.background_hint_elapsed(), None);
    app.close_agent_center();
    assert!(app.background_hint_elapsed().is_some());
}

// ===== the other conversations (docs/sessions/live-conversations.md) =====

fn live(id: u64, title: &str, state: LiveState) -> LiveConversation {
    LiveConversation {
        id,
        title: title.to_string(),
        state,
        elapsed: None,
        detail: String::new(),
    }
}

/// `conversation` with its turn running, a minute in.
fn running(conversation: LiveConversation) -> LiveConversation {
    LiveConversation {
        elapsed: Some(std::time::Duration::from_secs(60)),
        ..conversation
    }
}

fn saved(title: &str) -> SavedConversation {
    SavedConversation {
        path: PathBuf::from(format!("/rollouts/{title}.jsonl")),
        title: title.to_string(),
        age_secs: 3_600,
    }
}

/// [`two_agents`] beside three other live conversations — one working, one
/// waiting for the user, one ready — and two saved ones, as the boundary
/// would hand them over.
fn among_others() -> App {
    let mut app = two_agents();
    app.set_other_conversations(vec![
        running(live(1, "refactor the tests", LiveState::Working)),
        // Its turn waits on the prompt it raised.
        running(live(2, "port the toast table", LiveState::NeedsInput)),
        live(3, "add the changelog entry", LiveState::Ready),
    ]);
    let round = app.next_saved_round();
    app.set_saved_conversations(round, vec![saved("newer"), saved("older")]);
    app
}

#[test]
fn other_conversations_follow_the_agents_waiting_first_then_the_saved() {
    let mut app = among_others();
    open(&mut app);
    // `open` asked for a new listing; the boundary answers it.
    let round = app.saved_round;
    app.set_saved_conversations(round, vec![saved("newer"), saved("older")]);
    assert_eq!(
        listed(&app),
        [
            "main",
            "a1",
            "a2",
            "conversation 2",
            "conversation 1",
            "conversation 3",
            "saved newer",
            "saved older",
        ]
    );
}

#[test]
fn a_conversations_status_and_tab_follow_what_it_is_doing() {
    let app = among_others();
    let shape: Vec<(String, AgentCenterStatus, AgentCenterTab)> = app
        .agent_center_rows(AgentCenterTab::All)
        .iter()
        .skip(3)
        .map(|row| (row_name(row), row.status, row.tab))
        .collect();
    assert_eq!(
        shape,
        [
            (
                "conversation 2".to_string(),
                AgentCenterStatus::NeedsInput,
                AgentCenterTab::NeedsYou
            ),
            (
                "conversation 1".to_string(),
                AgentCenterStatus::Working,
                AgentCenterTab::Working
            ),
            (
                "conversation 3".to_string(),
                AgentCenterStatus::Ready,
                AgentCenterTab::Ready
            ),
            (
                "saved newer".to_string(),
                AgentCenterStatus::Inactive,
                AgentCenterTab::Inactive
            ),
            (
                "saved older".to_string(),
                AgentCenterStatus::Inactive,
                AgentCenterTab::Inactive
            ),
        ]
    );
    assert_eq!(AgentCenterStatus::NeedsInput.label(), "Needs input");
    assert_eq!(AgentCenterStatus::Inactive.label(), "Inactive");
}

#[test]
fn the_needs_you_tab_lists_the_conversations_waiting_for_you() {
    let mut app = among_others();
    open(&mut app);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(
        app.agent_center.as_ref().map(|center| center.tab),
        Some(AgentCenterTab::NeedsYou)
    );
    assert_eq!(listed(&app), ["conversation 2"]);
}

#[test]
fn another_live_conversation_alone_opens_the_center() {
    let mut app = App::new();
    exchange(&mut app, "hi", "hello");
    assert!(!app.agent_center_openable(), "nothing to list yet");
    app.set_other_conversations(vec![live(1, "elsewhere", LiveState::Working)]);
    assert!(app.agent_center_openable());
    open(&mut app);
    assert_eq!(listed(&app)[..2], ["main", "conversation 1"]);
    let mut slash = App::new();
    slash.set_other_conversations(vec![live(1, "elsewhere", LiveState::Ready)]);
    type_str(&mut slash, "/agents");
    assert_eq!(slash.on_key(key(KeyCode::Enter)), Action::OpenAgentCenter);
}

#[test]
fn saved_conversations_alone_do_not_open_it() {
    let mut app = App::new();
    exchange(&mut app, "hi", "hello");
    let round = app.next_saved_round();
    app.set_saved_conversations(round, vec![saved("earlier")]);
    assert!(
        !app.agent_center_openable(),
        "/resume is the way to a saved conversation when nothing is live"
    );
}

#[test]
fn opening_the_center_asks_for_a_fresh_listing_of_the_saved_ones() {
    let mut app = among_others();
    let before = app.saved_round;
    open(&mut app);
    assert_ne!(app.saved_round, before, "the open asks again");
    app.set_saved_conversations(before, vec![saved("stale")]);
    assert!(
        !listed(&app).contains(&"saved stale".to_string()),
        "a listing asked for before the open is dropped"
    );
}

#[test]
fn enter_on_another_conversation_switches_to_it() {
    let mut app = among_others();
    open(&mut app);
    // The last rows are the two saved ones, the open's listing not yet in.
    app.on_key(key(KeyCode::End));
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Up));
    assert_eq!(highlighted(&app), "conversation 3");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SwitchConversation(3)
    );
    assert!(app.agent_center.is_none(), "the page closes");
}

#[test]
fn enter_on_a_saved_conversation_opens_it() {
    let mut app = among_others();
    open(&mut app);
    let round = app.saved_round;
    app.set_saved_conversations(round, vec![saved("newer"), saved("older")]);
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), "saved older");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::OpenConversation(PathBuf::from("/rollouts/older.jsonl"))
    );
    assert!(app.agent_center.is_none());
}

#[test]
fn x_stops_a_conversation_whose_turn_runs_and_closes_a_ready_one() {
    let mut app = among_others();
    open(&mut app);
    for _ in 0..3 {
        app.on_key(key(KeyCode::Down));
    }
    assert_eq!(highlighted(&app), "conversation 2");
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopConversation(2),
        "a turn waiting on its prompt is still running"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopConversation(1)
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(highlighted(&app), "conversation 3");
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::CloseConversation(3)
    );
    assert!(app.agent_center.is_some(), "the page stays open");
}

#[test]
fn x_closes_a_conversation_that_works_with_no_turn_running() {
    // Its agents or shells run, and no turn would answer an interrupt.
    let mut app = two_agents();
    app.set_other_conversations(vec![live(1, "watch the logs", LiveState::Working)]);
    open(&mut app);
    for _ in 0..3 {
        app.on_key(key(KeyCode::Down));
    }
    assert_eq!(highlighted(&app), "conversation 1");
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::CloseConversation(1)
    );
}

#[test]
fn x_on_a_saved_conversation_does_nothing() {
    let mut app = among_others();
    open(&mut app);
    let round = app.saved_round;
    app.set_saved_conversations(round, vec![saved("newer")]);
    app.on_key(key(KeyCode::End));
    assert_eq!(highlighted(&app), "saved newer");
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
}

#[test]
fn the_highlight_follows_a_conversation_whose_state_moves_it() {
    let mut app = among_others();
    open(&mut app);
    for _ in 0..4 {
        app.on_key(key(KeyCode::Down));
    }
    assert_eq!(highlighted(&app), "conversation 1");
    app.set_other_conversations(vec![
        live(1, "refactor the tests", LiveState::NeedsInput),
        live(2, "port the toast table", LiveState::NeedsInput),
        live(3, "add the changelog entry", LiveState::Ready),
    ]);
    assert_eq!(highlighted(&app), "conversation 1", "kept by id");
}
