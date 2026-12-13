//! Other live conversations as the App on screen knows them: the summaries
//! the boundary hands it, the toasts their changes raise, this directory's
//! saved conversations, the quit guard, and the process state a switch
//! moves across (`docs/sessions/live-conversations.md`).

use super::*;

fn conversation(id: u64, title: &str, state: LiveState) -> LiveConversation {
    LiveConversation {
        id,
        title: title.to_string(),
        state,
        elapsed: (state != LiveState::Ready).then(|| Duration::from_secs(65)),
        detail: String::new(),
    }
}

fn saved(path: &str, title: &str, age_secs: u64) -> SavedConversation {
    SavedConversation {
        path: PathBuf::from(path),
        title: title.to_string(),
        age_secs,
    }
}

// ===== the summaries and their toasts =====

#[test]
fn the_app_keeps_the_summaries_it_is_given() {
    let mut app = App::new();
    assert!(app.other_conversations().is_empty());
    let list = vec![
        conversation(1, "port the toast table", LiveState::Working),
        conversation(2, "refactor the tests", LiveState::Ready),
    ];
    app.set_other_conversations(list.clone());
    assert_eq!(app.other_conversations(), list.as_slice());
}

#[test]
fn a_conversation_that_starts_needing_you_says_so() {
    let mut app = App::new();
    app.set_other_conversations(vec![conversation(
        1,
        "port the toast table",
        LiveState::Working,
    )]);
    let notice = app.set_other_conversations(vec![conversation(
        1,
        "port the toast table",
        LiveState::NeedsInput,
    )]);
    assert_eq!(
        notice.as_deref(),
        Some("Conversation \"port the toast table\" needs you")
    );
    let again = app.set_other_conversations(vec![conversation(
        1,
        "port the toast table",
        LiveState::NeedsInput,
    )]);
    assert_eq!(again, None, "said once, not at every update");
}

#[test]
fn a_conversation_that_settles_says_it_finished_with_its_time() {
    let mut app = App::new();
    app.set_other_conversations(vec![conversation(
        1,
        "port the toast table",
        LiveState::Working,
    )]);
    let notice = app.set_other_conversations(vec![conversation(
        1,
        "port the toast table",
        LiveState::Ready,
    )]);
    assert_eq!(
        notice.as_deref(),
        Some("Conversation \"port the toast table\" finished · 1m 5s")
    );
}

#[test]
fn a_finish_without_a_turn_clock_names_no_time() {
    let mut app = App::new();
    let mut working = conversation(1, "port the toast table", LiveState::Working);
    working.elapsed = None;
    app.set_other_conversations(vec![working]);
    let notice = app.set_other_conversations(vec![conversation(
        1,
        "port the toast table",
        LiveState::Ready,
    )]);
    assert_eq!(
        notice.as_deref(),
        Some("Conversation \"port the toast table\" finished")
    );
}

#[test]
fn a_new_or_vanished_conversation_raises_nothing() {
    let mut app = App::new();
    assert_eq!(
        app.set_other_conversations(vec![conversation(1, "a", LiveState::Ready)]),
        None,
        "parking an idle-looking conversation is no news"
    );
    assert_eq!(
        app.set_other_conversations(vec![conversation(2, "b", LiveState::NeedsInput)]),
        None,
        "one arriving already waiting was parked by the user, who knows"
    );
    assert_eq!(app.set_other_conversations(Vec::new()), None);
}

#[test]
fn needing_you_outranks_a_finish_in_one_update() {
    let mut app = App::new();
    app.set_other_conversations(vec![
        conversation(1, "first", LiveState::Working),
        conversation(2, "second", LiveState::Working),
    ]);
    let notice = app.set_other_conversations(vec![
        conversation(1, "first", LiveState::Ready),
        conversation(2, "second", LiveState::NeedsInput),
    ]);
    assert_eq!(notice.as_deref(), Some("Conversation \"second\" needs you"));
}

#[test]
fn only_waiting_and_working_conversations_count_as_working() {
    let mut app = App::new();
    app.set_other_conversations(vec![
        conversation(1, "a", LiveState::NeedsInput),
        conversation(2, "b", LiveState::Working),
        conversation(3, "c", LiveState::Ready),
    ]);
    assert_eq!(app.working_conversations(), 2);
}

// ===== the saved conversations =====

#[test]
fn saved_conversations_arrive_for_the_round_that_asked() {
    let mut app = App::new();
    let round = app.next_saved_round();
    app.set_saved_conversations(round, vec![saved("/r/a.jsonl", "earlier work", 7_200)]);
    assert_eq!(app.saved_conversations().len(), 1);
    assert_eq!(app.saved_conversations()[0].title, "earlier work");
}

#[test]
fn an_older_rounds_listing_is_dropped() {
    let mut app = App::new();
    let old = app.next_saved_round();
    let new = app.next_saved_round();
    assert_ne!(old, new);
    app.set_saved_conversations(new, vec![saved("/r/new.jsonl", "new", 60)]);
    app.set_saved_conversations(old, vec![saved("/r/old.jsonl", "old", 60)]);
    assert_eq!(app.saved_conversations()[0].title, "new");
}

#[test]
fn the_listing_the_center_asks_for_carries_the_round_it_opened_under() {
    let mut app = App::new();
    app.other_conversations = vec![conversation(1, "a", LiveState::Working)];
    app.open_agent_center();
    let round = app.saved_round();
    app.set_saved_conversations(round, vec![saved("/r/a.jsonl", "earlier work", 60)]);
    assert_eq!(app.saved_conversations().len(), 1);
    // A second open asks again, and the first answer is no longer wanted.
    app.close_agent_center();
    app.open_agent_center();
    assert_ne!(app.saved_round(), round);
}

// ===== the quit guard =====

#[test]
fn quitting_with_another_conversation_working_asks_for_a_second_press() {
    let mut app = App::new();
    app.set_other_conversations(vec![
        conversation(1, "a", LiveState::Working),
        conversation(2, "b", LiveState::NeedsInput),
    ]);
    assert_eq!(
        app.on_key(ctrl('c')),
        Action::Toast("2 other conversations still working — ctrl+c again to quit".into())
    );
    assert_eq!(
        app.on_key(ctrl('c')),
        Action::Quit,
        "the second press quits"
    );
}

#[test]
fn one_other_conversation_reads_in_the_singular() {
    let mut app = App::new();
    app.set_other_conversations(vec![conversation(1, "a", LiveState::Working)]);
    assert_eq!(
        app.on_key(key(KeyCode::Esc)),
        Action::Toast("1 other conversation still working — ctrl+c again to quit".into())
    );
    assert_eq!(
        app.on_key(key(KeyCode::Esc)),
        Action::Quit,
        "Esc quits second too"
    );
}

#[test]
fn any_other_key_lets_the_guard_down() {
    let mut app = App::new();
    app.set_other_conversations(vec![conversation(1, "a", LiveState::Working)]);
    assert!(matches!(app.on_key(ctrl('c')), Action::Toast(_)));
    type_str(&mut app, "x");
    app.on_key(ctrl('c')); // clears the draft
    assert!(
        matches!(app.on_key(ctrl('c')), Action::Toast(_)),
        "asked again: the press between broke the pair"
    );
}

#[test]
fn quitting_with_only_ready_conversations_is_one_press() {
    let mut app = App::new();
    app.set_other_conversations(vec![conversation(1, "a", LiveState::Ready)]);
    assert_eq!(app.on_key(ctrl('c')), Action::Quit);
}

// ===== the process state a switch moves =====

#[test]
fn a_conversation_switched_to_takes_the_screens_process_state() {
    let mut shown = App::new();
    shown.set_program_name("az");
    shown.set_permission_mode(Some(crate::permission::PermissionMode::Edit));
    shown.input_history.record("earlier prompt");
    shown.usage_since_launch.record(&usage_of(1_000, 10));
    let mut parked = App::new();
    parked.record_user_message("its own conversation");
    parked.usage_since_launch.record(&usage_of(500, 5));
    parked.adopt_process_state_from(&mut shown);
    assert_eq!(parked.program_name(), "az");
    assert_eq!(
        parked.permission_mode(),
        Some(crate::permission::PermissionMode::Edit)
    );
    assert!(
        parked
            .input_history
            .entries
            .contains(&"earlier prompt".to_string()),
        "↑ recalls what was typed anywhere"
    );
    assert_eq!(
        parked.usage_since_launch().requests,
        2,
        "the usage both counted since launch adds up"
    );
    assert_eq!(parked.usage_since_launch().input, 1_500);
    assert_eq!(
        shown.usage_since_launch(),
        crate::context_usage::UsageLedger::default(),
        "the one left counts afresh, so nothing is counted twice"
    );
    assert_eq!(
        parked.history.len(),
        1,
        "the conversation itself stays where it was"
    );
}

#[test]
fn a_conversation_switched_to_carries_on_from_what_the_screen_showed() {
    // The other conversations' summaries and this directory's listing are
    // the screen's: the App switched to goes on from what the screen last
    // heard, so a toast is never said twice, and the listing the page asked
    // for still lands (`docs/sessions/live-conversations.md`).
    let mut shown = App::new();
    shown.set_other_conversations(vec![conversation(1, "a", LiveState::Working)]);
    let round = shown.next_saved_round();
    let mut parked = App::new();
    parked.adopt_process_state_from(&mut shown);
    assert_eq!(
        parked.set_other_conversations(vec![conversation(1, "a", LiveState::Ready)]),
        Some("Conversation \"a\" finished · 1m 5s".to_string()),
        "what the screen heard before the switch is what changed from"
    );
    parked.set_saved_conversations(round, vec![saved("/r/a.jsonl", "earlier work", 60)]);
    assert_eq!(
        parked.saved_conversations().len(),
        1,
        "the round the page asked in still answers"
    );
}

#[test]
fn the_draft_stays_with_its_conversation() {
    let mut shown = App::new();
    type_str(&mut shown, "half a thought");
    let mut parked = App::new();
    type_str(&mut parked, "another draft");
    parked.adopt_process_state_from(&mut shown);
    assert_eq!(parked.input.text(), "another draft");
    assert_eq!(shown.input.text(), "half a thought");
}

// ===== a parked conversation, summed up =====

fn permission(kind: crate::permission::PermissionKind, target: &str) -> PermissionRequest {
    PermissionRequest {
        id: "p1".to_string(),
        kind,
        target: target.to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    }
}

/// A conversation whose turn launched the demo's two background agents,
/// both still running, the turn over.
fn agents_running() -> App {
    let mut app = App::new();
    app.record_user_message("check the weather in two cities");
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app.finish_agent_group(
        true,
        &["a1", "a2"].map(|id| AgentCallDone {
            id: id.into(),
            output: "launched".into(),
            ok: true,
        }),
    );
    app.finish_stream();
    app.end_turn(1);
    app
}

/// A conversation that asked about the toast table and was answered.
fn answered() -> App {
    let mut app = App::new();
    app.record_user_message("port the toast table");
    app.begin_stream();
    app.push_chunk("**Ported.** The table now lists every toast.\n\nSee `toast.md`.");
    app.finish_stream();
    app.end_turn(1);
    app
}

#[test]
fn a_summary_names_the_conversation_by_its_title_else_its_first_message() {
    let mut app = answered();
    assert_eq!(app.live_summary(7, None).title, "port the toast table");
    app.restore_thread_title(Some("Toast table port".to_string()));
    let summary = app.live_summary(7, None);
    assert_eq!(summary.id, 7);
    assert_eq!(summary.title, "Toast table port");
}

#[test]
fn an_idle_conversation_is_ready_and_offers_how_its_last_reply_opens() {
    let summary = answered().live_summary(7, None);
    assert_eq!(summary.state, LiveState::Ready);
    assert_eq!(summary.elapsed, None);
    assert_eq!(
        summary.detail, "**Ported.** The table now lists every toast.",
        "the reply's first line, as markdown for the page to render"
    );
}

#[test]
fn a_conversation_mid_turn_is_working_and_says_what_it_runs() {
    let mut app = answered();
    app.record_user_message("run the tests");
    app.begin_stream();
    let summary = app.live_summary(7, Some(Duration::from_secs(9)));
    assert_eq!(summary.state, LiveState::Working);
    assert_eq!(summary.elapsed, Some(Duration::from_secs(9)));
    assert_eq!(summary.detail, LIVE_WORKING_DETAIL);
    app.start_tool("bash", "cargo test --lib", None);
    assert_eq!(app.live_summary(7, None).detail, "bash: cargo test --lib");
}

#[test]
fn a_conversation_with_a_prompt_open_needs_you_and_says_what_it_asks() {
    let mut app = answered();
    app.record_user_message("run the script");
    app.begin_stream();
    app.open_permission(permission(
        crate::permission::PermissionKind::Bash,
        "python3 script.py",
    ));
    let summary = app.live_summary(7, Some(Duration::from_secs(9)));
    assert_eq!(summary.state, LiveState::NeedsInput);
    assert_eq!(summary.detail, "Bash command: python3 script.py");
}

#[test]
fn a_conversation_whose_shells_or_agents_run_is_working_without_a_turn() {
    let mut app = answered();
    app.bg_started("b1", "npm run dev", None, false, None);
    let summary = app.live_summary(7, None);
    assert_eq!(summary.state, LiveState::Working);
    assert_eq!(summary.detail, "1 shell running");
    app.bg_started("b2", "npm run watch", None, false, None);
    assert_eq!(app.live_summary(7, None).detail, "2 shells running");

    let mut app = agents_running();
    let summary = app.live_summary(7, None);
    assert_eq!(summary.state, LiveState::Working);
    assert_eq!(summary.detail, "2 agents working");
    app.bg_started("b1", "npm run dev", None, false, None);
    assert_eq!(
        app.live_summary(7, None).detail,
        "2 agents working · 1 shell running"
    );
}

#[test]
fn an_empty_conversation_reads_as_a_new_one() {
    let summary = App::new().live_summary(7, None);
    assert_eq!(summary.title, LIVE_UNTITLED);
    assert_eq!(summary.state, LiveState::Ready);
    assert_eq!(summary.detail, "");
}
