//! The task switcher from the empty composer (`docs/agents/agent-center.md`).

use super::*;

fn open(app: &mut App) {
    let action = app.on_key(key(KeyCode::Left));
    assert!(
        app.view.is_overlay(),
        "Left should open the agent command center"
    );
    assert_ne!(action, Action::None);
}

#[test]
fn left_and_slash_agents_reach_the_same_overlay_even_without_an_agent() {
    let mut app = App::new();
    open(&mut app);
    let center = app.view;
    assert_ne!(app.on_key(key(KeyCode::Esc)), Action::Quit);
    assert_eq!(app.view, View::Conversation);
    app.begin_stream();
    for command in ["/agents", "/ag"] {
        type_chars(&mut app, command);
        app.on_key(key(KeyCode::Enter));
        assert_eq!(app.view, center, "{command} should open mid-turn too");
        assert!(app.input.is_empty());
        app.on_key(ctrl('o'));
        app.on_key(ctrl('d'));
        assert_eq!(app.view, center);
        assert_ne!(app.on_key(ctrl('c')), Action::Quit);
        assert_eq!(app.view, View::Conversation);
        assert!(app.is_streaming());
    }
}

#[test]
fn only_plain_left_on_completely_empty_input_can_leave_the_editor() {
    let mut app = App::new();
    for modifiers in [
        KeyModifiers::CONTROL,
        KeyModifiers::ALT,
        KeyModifiers::SHIFT,
    ] {
        assert_eq!(
            app.on_key(KeyEvent::new(KeyCode::Left, modifiers)),
            Action::None
        );
    }
    for draft in [" ", "a\nb", "☃", "/", "@", "$"] {
        app.input.set_text(draft);
        for _ in 0..5 {
            assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
        }
        assert_eq!(app.input.text(), draft);
        assert_eq!(app.input.cursor(), 0);
    }
    app.input.clear();
    app.shell_mode = true;
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    app.shell_mode = false;
    app.on_key(key(KeyCode::Char('?')));
    open(&mut app);
    assert!(!app.shortcuts_open);
}

#[test]
fn browsing_leaves_the_live_transcript_alone_until_enter() {
    let mut app = App::new();
    app.start_agent_group(true, &agent_specs(true));
    open(&mut app);
    app.on_key(key(KeyCode::Up)); // wrap from main
    assert!(app.agent_view.is_none());
    app.remove_agent("a1"); // a row before the selection disappears
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a2".into())
    );
    assert_eq!(app.agent_view.as_deref(), Some("a2"));
    assert_eq!(app.view, View::Conversation);
    open(&mut app);
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a2".into())
    );
    app.stop_agent("a2");
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::None,
        "never clear a settled agent"
    );
    app.on_key(key(KeyCode::Home));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::LeaveAgentView);
    assert!(app.agent_view.is_none());
}

#[test]
fn a_departing_agent_cannot_hand_a_stop_or_open_to_its_neighbor() {
    let mut app = App::new();
    app.start_agent_group(true, &agent_specs(true));
    open(&mut app);
    app.on_key(key(KeyCode::Down));
    app.remove_agent("a1");
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.agent_view.is_none());
    app.on_key(key(KeyCode::End));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a2".into())
    );
}

#[test]
fn matching_and_help_own_printable_keys_escape_and_actions() {
    let mut app = App::new();
    app.start_agent_group(true, &agent_specs(true));
    open(&mut app);
    type_chars(&mut app, "?");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    type_chars(&mut app, "/MANILA");
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None, "no matches");
    app.on_key(key(KeyCode::Backspace));
    assert!(app.input.is_empty());
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a2".into())
    );
    open(&mut app);
    type_chars(&mut app, "/a1");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseAgentCenter);
    assert_eq!(app.agent_view.as_deref(), Some("a2"));
}

#[test]
fn active_and_queued_approvals_outrank_agent_activity_without_answering_either() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    open(&mut app);
    for id in ["a1", "a2"] {
        app.open_permission(PermissionRequest {
            id: id.into(),
            kind: PermissionKind::Write,
            target: "file".into(),
            body: String::new(),
            detail: None,
            agent: None,
            agent_id: Some(id.into()),
            check_failure: None,
        });
    }
    app.on_key(key(KeyCode::Tab)); // Needs you
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a2".into())
    );
    assert_eq!(app.permission().unwrap().request.id, "a1");
    assert_eq!(app.pending_permissions().len(), 1);
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.view, View::Conversation, "the approval now owns Left");
}

#[test]
fn the_working_filter_does_not_turn_a_settle_into_a_stop_on_the_next_agent() {
    let mut app = App::new();
    app.start_agent_group(true, &agent_specs(true));
    open(&mut app);
    app.on_key(key(KeyCode::Tab));
    app.on_key(key(KeyCode::Tab));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".into())
    );
    app.stop_agent("a1");
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    app.on_key(ctrl('n'));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a2".into())
    );
}

#[test]
fn navigation_aliases_and_paging_move_by_tasks_even_when_a_group_changes() {
    let mut app = App::new();
    app.start_agent_group(true, &agent_specs(true));
    open(&mut app);
    for code in [KeyCode::Char('j'), KeyCode::PageDown, KeyCode::Char('k')] {
        app.on_key(key(code));
    }
    app.on_key(ctrl('g'));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".into())
    );
    app.on_key(key(KeyCode::Char('G')));
    app.on_key(ctrl('p'));
    app.on_key(key(KeyCode::PageUp));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".into()),
        "Working comes before Ready"
    );
    app.on_key(key(KeyCode::Char('g')));
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::ViewAgent("a1".into())
    );
}

#[test]
fn a_query_for_the_initial_prompt_keeps_the_main_chat_even_when_it_has_a_title() {
    let mut app = App::new();
    exchange(&mut app, "Scale down the replica set", "Done");
    app.restore_thread_title(Some("Deployment".into()));
    open(&mut app);
    type_chars(&mut app, "/REPLICA");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::CloseAgentCenter);
}

fn saved(app: &mut App) {
    let mut one = summary("one", "first task");
    one.cwd = "/work/first".into();
    let mut two = summary("two", "inspect the 世界 files");
    two.title = Some("Fix links".into());
    two.branch = Some("topic/guide".into());
    two.cwd = "/work/second".into();
    two.id = "abcd9876".into();
    app.set_center_sessions(vec![one, two]);
}

#[test]
fn a_search_started_before_the_scan_can_pick_by_title_prompt_branch_directory_or_id() {
    for query in ["LINKS", "世界\nfiles", "topic/Guide", "SECOND", "abcd"] {
        let mut app = App::new();
        open(&mut app);
        app.paste_into_center_search("ignored");
        app.on_key(key(KeyCode::Char('/')));
        app.paste_into_center_search(query);
        saved(&mut app);
        assert!(app.input.is_empty());
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            Action::SwitchChat(ChatTarget::Saved("two".into())),
            "{query}"
        );
        assert!(app.agent_center.is_some());
    }
}

#[test]
fn a_pending_open_cannot_accidentally_dispatch_a_second_action() {
    let mut app = App::new();
    open(&mut app);
    saved(&mut app);
    app.on_key(key(KeyCode::End));
    let action = app.on_key(key(KeyCode::Enter));
    assert_eq!(action, Action::SwitchChat(ChatTarget::Saved("two".into())));
    assert_eq!(app.view, View::AgentCenter);
    for code in [KeyCode::Enter, KeyCode::Char('n'), KeyCode::Char('a')] {
        assert_eq!(app.on_key(key(code)), Action::None);
    }
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseAgentCenter);
    assert_eq!(app.view, View::Conversation);
    assert!(app.input.is_empty());
}

fn following() -> App {
    let mut app = App::new();
    app.record_user_message("local work");
    app.begin_stream();
    open(&mut app);
    saved(&mut app);
    app.on_key(backtab());
    app.on_key(ctrl('g'));
    type_chars(&mut app, "/links");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SwitchChat(ChatTarget::Saved("two".into()))
    );
    assert_eq!(app.center_session().unwrap().id, "abcd9876");
    app.follow_center_chat();
    assert_eq!(
        app.center_preview().unwrap().state,
        ResumePreviewState::Loading
    );
    app
}

#[test]
fn followed_chats_go_back_to_the_same_result_without_consuming_local_work() {
    for back in [KeyCode::Left, KeyCode::Esc, KeyCode::Char('q')] {
        let mut app = following();
        app.paste_into_center_search("new search");
        for ignored in [
            KeyCode::Char('a'),
            KeyCode::Char('z'),
            KeyCode::Enter,
            KeyCode::Tab,
        ] {
            assert_eq!(app.on_key(key(ignored)), Action::None);
        }
        assert_eq!(app.on_key(key(back)), Action::None);
        assert!(app.center_preview().is_none());
        assert_eq!(app.view, View::AgentCenter);
        assert!(app.resume_picker.is_none() && app.open_elsewhere.is_none());
        let center = app.agent_center.as_ref().unwrap();
        assert!(center.by_status && !center.confirming);
        assert_eq!(center.filter, crate::app::agent_center::Filter::Inactive);
        assert_eq!(center.search.as_ref().unwrap().text(), "links");
        assert_eq!(app.center_session().unwrap().id, "abcd9876");
        assert_eq!(app.on_key(ctrl('c')), Action::CloseAgentCenter);
        assert!(app.turn_active() && app.input.is_empty());
        assert_eq!(message_at(&app, 0).text, "local work");
    }
}

#[test]
fn followed_chats_track_new_rows_except_while_reading_back() {
    let mut app = following();
    app.set_center_preview(true, true);
    app.settle_center_scroll(30);
    assert_eq!(app.center_preview().unwrap().scroll, 30);
    app.on_key(key(KeyCode::Up));
    app.set_center_preview(true, true);
    app.settle_center_scroll(42);
    assert_eq!(app.center_preview().unwrap().scroll, 29);
    app.on_key(key(KeyCode::End));
    app.settle_center_scroll(45);
    assert_eq!(app.center_preview().unwrap().scroll, 45);
    app.on_key(key(KeyCode::Home));
    assert_eq!(
        app.on_key(key(KeyCode::Char('r'))),
        Action::SwitchChat(ChatTarget::Saved("two".into()))
    );
    assert_eq!(app.on_key(key(KeyCode::Char('f'))), Action::None);
    app.follow_center_chat();
    app.settle_center_scroll(50);
    assert_eq!(app.center_preview().unwrap().scroll, 0);
    assert_eq!(
        app.on_key(key(KeyCode::Char('f'))),
        Action::SwitchChat(ChatTarget::Fork("two".into()))
    );
    assert!(app.finish_center_open());
    assert_eq!(app.view, View::Conversation);
}

#[test]
fn cancelling_a_retry_or_receiving_a_draft_never_hands_off_the_chat() {
    let mut app = following();
    app.on_key(key(KeyCode::Char('r')));
    app.on_key(key(KeyCode::Left));
    assert!(!app.finish_center_open());
    app.follow_center_chat();
    assert!(app.center_preview().is_none());
    let mut app = following();
    app.attach_image("late.png".into());
    for c in ['f', 'r', 'n'] {
        assert_eq!(app.on_key(key(KeyCode::Char(c))), Action::None);
    }
    assert_eq!(app.input.text(), "[Image #1]");
    assert!(app.center_preview().is_some());
    assert_eq!(app.on_key(ctrl('c')), Action::CloseAgentCenter);
    assert!(app.center_preview().is_none());
}

#[test]
fn switching_is_allowed_and_preserves_main_agent_shell_and_queued_work() {
    let mut main = App::new();
    main.begin_stream();
    let mut agents = App::new();
    agents.start_agent_group(true, &agent_specs(true));
    let mut queued = App::new();
    queued.queued.push_back(batch(&["run later"]));
    for mut app in [main, agents, queued, app_with_shells(&["make"])] {
        open(&mut app);
        saved(&mut app);
        app.on_key(backtab());
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            Action::SwitchChat(ChatTarget::Saved("one".into()))
        );
        assert_eq!(app.view, View::AgentCenter);
        assert!(
            app.turn_active()
                || !app.agents.is_empty()
                || !app.background.is_empty()
                || !app.queued.is_empty()
        );
    }
}

#[test]
fn new_chat_is_a_list_action_not_search_text_or_an_interruption() {
    let mut app = App::new();
    app.begin_stream();
    open(&mut app);
    type_chars(&mut app, "/n");
    assert_eq!(app.view, View::AgentCenter);
    app.on_key(key(KeyCode::Esc));
    let action = app.on_key(key(KeyCode::Char('n')));
    assert_eq!(action, Action::SwitchChat(ChatTarget::New));
    assert_eq!(app.view, View::AgentCenter);
    assert!(app.finish_center_open());
    assert_eq!(app.view, View::Conversation);
    assert!(app.turn_active());
}

#[test]
fn new_chat_can_be_cancelled_while_startup_waits_for_committed_plugins() {
    let mut app = App::new();
    open(&mut app);
    assert_eq!(
        app.on_key(key(KeyCode::Char('n'))),
        Action::SwitchChat(ChatTarget::New)
    );
    assert_eq!(app.on_key(key(KeyCode::Char('n'))), Action::None);
    assert!(app.input.is_empty(), "repeat reached the old composer");
    assert!(app.center_opening());
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseAgentCenter);
    assert!(!app.center_opening());
    assert!(!app.finish_center_open());

    let mut app = following();
    assert_eq!(
        app.on_key(key(KeyCode::Char('n'))),
        Action::SwitchChat(ChatTarget::New)
    );
    app.on_key(key(KeyCode::Left));
    assert!(app.center_preview().is_none());
    assert!(!app.finish_center_open());
    assert_eq!(app.view, View::AgentCenter);
}

#[test]
fn archive_needs_confirmation_and_a_successful_move_to_remove_the_saved_row() {
    let mut app = App::new();
    open(&mut app);
    saved(&mut app);
    app.on_key(backtab());
    app.on_key(key(KeyCode::Char('a')));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::None,
        "cancel by default"
    );
    assert_eq!(app.on_key(key(KeyCode::Char('y'))), Action::None);
    for result in [Err("Session is open elsewhere".to_owned()), Ok(())] {
        assert_eq!(app.on_key(key(KeyCode::Char('a'))), Action::None);
        assert_eq!(
            app.on_key(key(KeyCode::Char('y'))),
            Action::ArchiveSession("one".into())
        );
        app.center_archive_result(std::path::Path::new("one"), result);
    }
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SwitchChat(ChatTarget::Saved("two".into()))
    );
}

#[test]
fn loading_and_reordering_saved_chats_cannot_steal_the_selected_agent() {
    let mut app = App::new();
    app.start_agent_group(true, &agent_specs(true));
    open(&mut app);
    app.on_key(key(KeyCode::Down));
    saved(&mut app);
    app.on_key(ctrl('g'));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a1".into())
    );
    saved(&mut app); // closed: a late reply is nothing
    assert!(app.agent_center.is_none());
}

#[test]
fn filters_count_search_hits_before_hiding_them_and_arrivals_end_loading() {
    let mut app = App::new();
    app.start_agent_group(true, &agent_specs(true));
    open(&mut app);
    let center = app.agent_center.as_ref().unwrap();
    assert!(center.loading());
    assert_eq!(center.tasks(&app).counts, [3, 0, 2, 1, 0]);
    saved(&mut app);
    app.on_key(backtab());
    let center = app.agent_center.as_ref().unwrap();
    assert!(!center.loading());
    assert_eq!(center.tasks(&app).counts, [5, 0, 2, 1, 2]);
    type_chars(&mut app, "/weather");
    let hits = app.agent_center.as_ref().unwrap().tasks(&app);
    assert_eq!(hits.counts, [2, 0, 2, 0, 0]);
    assert!(hits.rows.is_empty());
}

#[test]
fn a_clipboard_read_landing_under_the_center_stays_with_its_original_chat() {
    let mut app = App::new();
    open(&mut app);
    saved(&mut app);
    app.on_key(key(KeyCode::End));
    app.attach_image("late.png".into());
    assert_eq!(app.on_key(key(KeyCode::Char('n'))), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseAgentCenter);
    assert_eq!(app.input.text(), "[Image #1]");
    assert_eq!(app.images.len(), 1);
}

#[test]
fn a_search_paste_cannot_emit_terminal_controls_or_task_shortcuts() {
    let mut app = App::new();
    open(&mut app);
    app.on_key(key(KeyCode::Char('/')));
    app.paste_into_center_search("\x1bx\t\x07a\n?");
    let center = app.agent_center.as_ref().unwrap();
    assert_eq!(center.search.as_ref().unwrap().text(), "x a ?");
    assert!(center.help.is_none() && !center.confirming);
}

#[test]
fn a_read_only_chat_can_return_to_a_live_writer_but_never_owns_it() {
    let mut other = App::new();
    other.record_user_message("watch weather");
    other.begin_stream();
    let mut app = App::new();
    app.show_open_elsewhere();
    other_chat(&mut app, &other);
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::OpenAgentCenter);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseAgentCenter);
    assert!(app.open_elsewhere.is_some());
    open(&mut app);
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SwitchChat(ChatTarget::Live("live-1".into()))
    );
    assert!(app.open_elsewhere.is_some());
}

#[test]
fn resume_does_not_offer_writers_this_terminal_owns_even_after_lazy_creation() {
    let mut other = App::new();
    other.record_user_message("a busy chat");
    other.begin_stream();
    let mut app = App::new();
    let mut by_id = summary("alias", "writer");
    by_id.id = "live-1".into();
    let by_path = summary("task", "writer");
    app.sync_live_chat(&other, &by_id.id, None);
    app.sync_live_chat(&other, &by_id.id, Some(&by_path.path));
    let saved = summary("third", "inactive");
    app.open_resume_picker(vec![by_id, by_path, saved.clone()], String::new());
    assert_eq!(app.resume_picker.unwrap().sessions, [saved]);
}

// Simulate a worker returning a chat that is already running here.
fn other_chat(app: &mut App, other: &App) {
    let mut chat = summary("task", other.center_prompt().unwrap());
    chat.id = "live-1".into();
    app.sync_live_chat(other, &chat.id, Some(&chat.path));
    app.set_center_sessions(vec![chat]);
}

#[test]
fn a_parked_blank_chat_takes_its_first_prompt_when_the_new_file_appears() {
    let mut peer = App::new();
    let mut app = App::new();
    open(&mut app);
    assert!(app.sync_live_chat(&peer, "fresh", None));
    assert!(!app.sync_live_chat(&peer, "fresh", None));
    peer.record_user_message("after the reset");
    let path = std::path::Path::new("new.jsonl");
    assert!(app.sync_live_chat(&peer, "fresh", Some(path)));
    assert!(!app.sync_live_chat(&peer, "fresh", Some(path)));
    type_chars(&mut app, "/after the reset");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SwitchChat(ChatTarget::Live("fresh".into()))
    );
}

#[test]
fn a_busy_chat_owns_one_live_row_and_protects_the_checkout_until_it_finishes() {
    let mut other = App::new();
    other.record_user_message("watch weather");
    other.begin_stream();
    let mut app = App::new();
    open(&mut app);
    other_chat(&mut app, &other);
    assert!(app.worktree_refusal().is_some());
    let tasks = app.agent_center.as_ref().unwrap().tasks(&app);
    assert_eq!(tasks.counts, [2, 0, 1, 1, 0]);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char('a')));
    assert!(!app.agent_center.as_ref().unwrap().confirming);
    other.end_turn(1);
    other_chat(&mut app, &other);
    assert!(app.worktree_refusal().is_none());
    assert_eq!(
        app.agent_center.as_ref().unwrap().tasks(&app).counts,
        [2, 0, 0, 2, 0]
    );
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::SwitchChat(ChatTarget::Live("live-1".into()))
    );
}

#[test]
fn a_live_chat_summarizes_its_agents_and_routes_an_unanswered_prompt_by_chat_id() {
    let mut other = App::new();
    other.record_user_message("watch weather");
    other.start_agent_group(true, &agent_specs(true));
    let mut app = App::new();
    open(&mut app);
    other_chat(&mut app, &other);
    type_chars(&mut app, "/weather");
    assert_eq!(
        app.agent_center.as_ref().unwrap().tasks(&app).counts,
        [1, 0, 1, 0, 0]
    );
    other.open_permission(PermissionRequest {
        id: "blocked".into(),
        kind: PermissionKind::Write,
        target: "file".into(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: Some("a1".into()),
        check_failure: None,
    });
    other_chat(&mut app, &other);
    assert_eq!(
        app.agent_center.as_ref().unwrap().tasks(&app).counts,
        [1, 1, 0, 0, 0]
    );
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SwitchChat(ChatTarget::Live("live-1".into()))
    );
    assert_eq!(other.permission().unwrap().request.id, "blocked");
}

#[test]
fn a_failed_reply_needs_attention_until_the_next_turn_even_when_parked() {
    let mut owner = App::new();
    owner.record_user_message("check migration");
    owner.begin_stream();
    open(&mut owner);
    let mut viewer = App::new();
    open(&mut viewer);
    other_chat(&mut viewer, &owner);
    owner.fail_stream("request failed").unwrap();
    other_chat(&mut viewer, &owner);
    let counts = |app: &App| app.agent_center.as_ref().unwrap().tasks(app).counts;
    assert_eq!(counts(&owner), [1, 1, 0, 0, 0]);
    assert_eq!(counts(&viewer), [2, 1, 0, 1, 0]);
    assert!(
        !viewer.other_chat_busy(),
        "an error doesn't own the checkout"
    );
    owner.begin_stream();
    other_chat(&mut viewer, &owner);
    assert_eq!(counts(&viewer), [2, 0, 1, 1, 0]);
    owner.push_chunk("recovered");
    owner.finish_stream();
    owner.end_turn(1);
    other_chat(&mut viewer, &owner);
    assert_eq!(counts(&viewer), [2, 0, 0, 2, 0]);
}

#[test]
fn a_failed_shell_is_an_error_but_a_user_interrupt_is_not() {
    let mut app = App::new();
    open(&mut app);
    let counts = |app: &App| app.agent_center.as_ref().unwrap().tasks(app).counts;
    app.begin_stream();
    app.push_chunk("partial");
    app.interrupt_turn(0);
    assert_eq!(counts(&app), [1, 0, 0, 1, 0]);
    app.begin_shell("sleep 30");
    app.interrupt_turn(0);
    assert_eq!(counts(&app), [1, 0, 0, 1, 0]);
    app.begin_shell("false");
    app.end_tool("exit code 1", false);
    app.finish_stream();
    app.end_turn(0);
    assert_eq!(counts(&app), [1, 1, 0, 0, 0]);
}

#[test]
fn a_gate_replacing_an_error_repaints_the_peer_without_changing_the_filter() {
    let mut app = App::new();
    open(&mut app);
    let mut peer = App::new();
    peer.start_agent_group(true, &agent_specs(true));
    peer.apply_agent_event("a1", &StreamEvent::Error("agent failed".into()));
    assert!(app.sync_live_chat(&peer, "other", None));
    app.on_key(key(KeyCode::Tab));
    let counts = |app: &App| app.agent_center.as_ref().unwrap().tasks(app).counts;
    assert_eq!(counts(&app), [2, 1, 0, 1, 0]);
    peer.open_permission(PermissionRequest {
        id: "decision".into(),
        kind: PermissionKind::Write,
        target: "project".into(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: Some("a2".into()),
        check_failure: None,
    });
    assert!(
        app.sync_live_chat(&peer, "other", None),
        "Error → Needs input"
    );
    assert!(!app.sync_live_chat(&peer, "other", None));
    assert_eq!(counts(&app), [2, 1, 0, 1, 0]);
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SwitchChat(ChatTarget::Live("other".into()))
    );
}

#[test]
fn a_reachable_writer_counts_as_live_without_becoming_a_local_peer() {
    let mut app = App::new();
    open(&mut app);
    saved(&mut app);
    type_chars(&mut app, "/links");
    let path = PathBuf::from("two");
    app.set_external_status(&path, ChatStatus::NeedsInput);
    let tasks = app.agent_center.as_ref().unwrap().tasks(&app);
    assert_eq!(tasks.counts, [1, 1, 0, 0, 0]);
    assert!(!app.has_live_chat("abcd9876"));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SwitchChat(ChatTarget::Saved(path.clone()))
    );
    app.follow_center_chat();
    app.set_external_status(&path, ChatStatus::Ready);
    app.on_key(key(KeyCode::Left));
    assert_eq!(
        app.agent_center.as_ref().unwrap().tasks(&app).counts,
        [1, 0, 0, 1, 0]
    );
    app.set_external_status(&path, ChatStatus::Inactive);
    assert_eq!(
        app.agent_center.as_ref().unwrap().tasks(&app).counts,
        [1, 0, 0, 0, 1]
    );
}

#[test]
fn returning_to_a_fresh_inventory_drops_reports_from_the_old_subscriptions() {
    let mut app = App::new();
    open(&mut app);
    saved(&mut app);
    type_chars(&mut app, "/links");
    let path = PathBuf::from("two");
    app.set_external_status(&path, ChatStatus::Ready);
    app.on_key(key(KeyCode::Enter));
    app.follow_center_chat();
    app.return_to_center();
    saved(&mut app);
    assert_eq!(app.center_session().unwrap().path, path);
    assert_eq!(
        app.agent_center.as_ref().unwrap().tasks(&app).counts,
        [1, 0, 0, 0, 1]
    );
}

#[test]
fn a_retry_does_not_replace_the_chat_title_with_an_ownership_notice() {
    let mut app = following();
    app.on_key(key(KeyCode::Char('r')));
    app.follow_center_chat();
    assert!(app.agent_center.as_ref().unwrap().notice.is_none());
    assert_eq!(app.center_session().unwrap().id, "abcd9876");
}

#[test]
fn shared_edits_follow_the_visible_filter_not_the_highlight_or_hidden_composer() {
    let cases: [fn(&mut App); 8] = [
        |app| app.open_model_picker(""),
        App::open_settings,
        App::open_theme_picker,
        App::open_spinner_picker,
        App::open_mascot_picker,
        |app| app.open_skills_menu(Vec::new(), Default::default(), true, Vec::new()),
        |app| app.open_plugins_menu(true, Default::default()),
        App::begin_history_search,
    ];
    for open in cases {
        let mut app = App::new();
        open(&mut app);
        let empty = app.shared_edit_marker();
        app.on_shared_key(key(KeyCode::Down));
        app.on_shared_key(key(KeyCode::Backspace));
        assert_eq!(empty, app.shared_edit_marker());
        app.on_shared_key(key(KeyCode::Char('t')));
        let filtered = app.shared_edit_marker();
        assert_ne!(empty, filtered);
        app.input.set_text("a different preview or draft");
        assert_eq!(filtered, app.shared_edit_marker());
        app.on_shared_key(key(KeyCode::Backspace));
        assert_ne!(filtered, app.shared_edit_marker());
    }
}

#[test]
fn shared_recall_is_an_edit_but_a_cursor_move_or_history_preview_is_not() {
    let mut app = App::new();
    app.input_history.record("aardvark");
    app.input_history.record("alpha");
    app.input_history.record("bravo");
    app.on_shared_key(key(KeyCode::Up));
    let first = app.shared_edit_marker();
    app.on_shared_key(key(KeyCode::Home));
    assert_eq!(first, app.shared_edit_marker());
    app.on_shared_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "alpha");
    assert_ne!(first, app.shared_edit_marker());
    app.on_shared_key(ctrl('r'));
    app.on_shared_key(key(KeyCode::Char('a')));
    let query = app.shared_edit_marker();
    app.on_shared_key(key(KeyCode::Up));
    app.on_shared_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "aardvark");
    assert_eq!(app.shared_edit_marker(), query);
}

#[test]
fn a_live_keyboard_edits_the_same_draft_without_moving_a_local_search() {
    let mut app = following();
    app.input.set_text("shared");
    app.on_shared_key(key(KeyCode::Char('!')));
    assert_eq!(app.input.text(), "shared!");
    assert_eq!(app.view, View::AgentCenter);
    assert_eq!(app.center_session().unwrap().id, "abcd9876");
    assert_eq!(
        app.on_shared_key(key(KeyCode::Enter)),
        Action::Steer("shared!".into())
    );
    assert_eq!(app.steered.front().unwrap(), "shared!");
}
