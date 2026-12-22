//! `/recap`, the recap being written, and when one is written while the
//! user is away (`docs/slash-commands/recap.md`).

use super::*;
use crate::recap::{Recap, RecapCause};

/// A conversation of `turns` finished turns.
fn worked(turns: usize) -> App {
    let mut app = App::new();
    for turn in 1..=turns {
        exchange(&mut app, &format!("ask {turn}"), "done");
    }
    app
}

/// Type `/recap` and press Enter.
fn slash_recap(app: &mut App) -> Action {
    type_str(app, "/recap");
    app.on_key(key(KeyCode::Enter))
}

/// The recap a request came back with, kept as the boundary keeps it.
fn keep_recap(app: &mut App) {
    let recap = Recap {
        summary: "The parser is fixed.".into(),
        next: None,
    };
    app.record_local_message(&recap.notice());
}

// ===== asking for one =====

#[test]
fn the_palette_lists_recap_beside_the_other_ways_back_into_a_conversation() {
    let index = |name: &str| {
        COMMANDS
            .iter()
            .position(|c| c.name == name)
            .unwrap_or_else(|| panic!("/{name} is registered"))
    };
    let recap = &COMMANDS[index("recap")];
    assert_eq!(recap.description, "Recap where the conversation stands");
    assert_eq!(recap.effect, CommandEffect::Recap);
    // Below `/resume`, so `/re` and Enter still opens the sessions.
    assert_eq!(index("recap"), index("resume") + 1);
}

#[test]
fn slash_recap_asks_for_one_between_turns() {
    let mut app = worked(1);
    assert_eq!(slash_recap(&mut app), Action::Recap);
    assert!(app.input.is_empty());
}

#[test]
fn recap_says_why_it_cannot_write_one() {
    let refused = |app: &mut App, notice: &str| {
        assert_eq!(slash_recap(app), Action::Toast(notice.to_string()));
    };
    refused(&mut App::new(), "Nothing to recap");

    let mut busy = worked(1);
    busy.begin_stream();
    refused(&mut busy, "/recap is disabled while a task is in progress");
    assert!(busy.turn_active(), "the running turn is untouched");

    let mut writing = worked(1);
    writing.begin_recap(RecapCause::Asked);
    refused(&mut writing, "A recap is already being written");
    assert!(writing.recap_stands(), "the one being written goes on");

    // An agent's own session: the recap is the main conversation's, and it
    // says so before anything about that conversation's turn.
    let mut viewing = worked(1);
    viewing.begin_stream();
    viewing.start_agent_group(false, &agent_specs(false));
    viewing.open_agent_view("a1");
    refused(&mut viewing, "/recap works in the main conversation");
}

#[test]
fn asking_takes_over_from_a_recap_nobody_asked_for() {
    // The user is back and wants it now; the boundary replaces the request.
    let mut app = worked(3);
    app.begin_recap(RecapCause::Away);
    assert_eq!(slash_recap(&mut app), Action::Recap);
}

#[test]
fn words_after_the_command_make_it_a_message() {
    let mut app = worked(1);
    type_str(&mut app, "/recap the parser work");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Submit("/recap the parser work".to_string())
    );
}

// ===== what is asked =====

#[test]
fn a_request_names_the_conversation_and_its_goal() {
    let mut app = worked(1);
    app.restore_thread_title(Some("Parser fix".into()));
    app.restore_goal(
        Some(crate::goal::Goal::new("ship the parser".into())),
        false,
    );
    let request = app.recap_request(RecapCause::Asked).expect("a request");
    assert_eq!(request.cause(), RecapCause::Asked);
    for named in ["Parser fix", "ship the parser", "ask 1", "done"] {
        assert!(request.prompt().contains(named), "{}", request.prompt());
    }
    assert!(App::new().recap_request(RecapCause::Asked).is_none());
}

#[test]
fn a_recap_reads_the_recorded_title_with_the_title_row_off() {
    // The row hides the title from the screen; the conversation keeps it.
    let mut app = worked(1);
    app.restore_thread_title(Some("Parser fix".into()));
    app.settings.thread_title = false;
    let request = app.recap_request(RecapCause::Asked).expect("a request");
    assert!(request.prompt().contains("Parser fix"));
}

// ===== the one being written =====

#[test]
fn a_recap_stands_until_the_conversation_moves_on() {
    let mut app = worked(1);
    assert!(!app.recap_stands(), "none is being written");
    app.begin_recap(RecapCause::Asked);
    assert!(app.recap_stands());
    // A notice is no reason to throw one away…
    app.record_system_message("Background command finished");
    assert!(app.recap_stands());
    // …but a turn is, whoever started it.
    app.begin_stream();
    assert!(!app.recap_stands());

    let mut cleared = worked(1);
    cleared.begin_recap(RecapCause::Asked);
    cleared.clear_conversation();
    assert!(!cleared.recap_stands(), "that conversation is gone");

    let mut ended = worked(1);
    ended.begin_recap(RecapCause::Asked);
    ended.end_recap();
    assert!(!ended.recap_stands());
}

#[test]
fn only_a_recap_the_user_asked_for_shows_in_their_conversation() {
    let mut app = worked(3);
    app.begin_recap(RecapCause::Away);
    assert!(!app.recap_on_screen(), "nobody is there to read it");
    app.begin_recap(RecapCause::Asked);
    assert!(app.recap_on_screen());
    app.start_agent_group(true, &agent_specs(true));
    app.open_agent_view("a1");
    assert!(!app.recap_on_screen(), "an agent's session is on screen");
    app.close_agent_view();
    assert!(app.recap_on_screen());
    app.begin_stream();
    assert!(!app.recap_on_screen(), "a turn ended it");
}

#[test]
fn esc_cancels_the_recap_before_it_does_anything_else() {
    let mut app = worked(1);
    app.begin_recap(RecapCause::Asked);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CancelRecap);
    assert!(!app.backtrack.primed, "that press was the recap's");
    // What is typed is kept: the press cancels the recap, not the draft.
    type_str(&mut app, "now commit it");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CancelRecap);
    assert_eq!(app.input.text(), "now commit it");
    // Once it is gone, Esc is itself again.
    app.end_recap();
    app.input = TextArea::default();
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.backtrack.primed);
}

#[test]
fn esc_closes_what_is_open_over_the_box_first() {
    let mut app = worked(1);
    app.begin_recap(RecapCause::Asked);
    type_str(&mut app, "/re");
    assert!(app.command_menu.is_some());
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.command_menu.is_none());
    assert!(app.recap_stands());
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CancelRecap);
}

#[test]
fn esc_keeps_its_meaning_over_a_recap_nobody_asked_for() {
    let mut app = worked(3);
    app.begin_recap(RecapCause::Away);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.backtrack.primed);
}

// ===== while the user is away =====

#[test]
fn an_away_recap_wants_a_conversation_with_something_to_come_back_to() {
    let away = |app: &App| app.away_recap_request().map(|request| request.cause());
    assert_eq!(away(&worked(2)), None, "two turns are easily remembered");
    let mut app = worked(3);
    assert_eq!(away(&app), Some(RecapCause::Away));
    // One is enough until there is something new to say.
    keep_recap(&mut app);
    assert_eq!(away(&app), None);
    exchange(&mut app, "ask 4", "done");
    assert_eq!(away(&app), None);
    exchange(&mut app, "ask 5", "done");
    assert_eq!(away(&app), Some(RecapCause::Away));
}

#[test]
fn nothing_is_recapped_while_work_goes_on() {
    let away = |app: &App| app.away_recap_request().is_some();

    let mut turn = worked(3);
    turn.begin_stream();
    assert!(!away(&turn), "a turn is running");

    let mut agents = worked(3);
    agents.start_agent_group(true, &agent_specs(true));
    assert!(!away(&agents), "agents are still at work");

    // Their reports are about to start a turn of their own.
    let mut reports = worked(3);
    reports.defer_agent_notice(
        AgentNotice {
            id: "a1".into(),
            description: "Fetch Warsaw weather".into(),
            status: crate::agents::AgentStatus::Done,
            secs: 4,
            result: "Sunny".into(),
            timestamp: STAMP.into(),
            user_messages: Vec::new(),
            resumed: false,
        },
        None,
    );
    assert!(!away(&reports));

    let mut writing = worked(3);
    writing.begin_recap(RecapCause::Asked);
    assert!(!away(&writing), "one is being written already");

    // A conversation another window holds is that window's to recap.
    let mut elsewhere = worked(3);
    elsewhere.show_open_elsewhere();
    assert!(!away(&elsewhere));
}

// ===== what comes back =====

#[test]
fn a_failure_is_one_line_in_the_providers_words() {
    assert_eq!(
        recap_failed_notice("429 Too Many Requests\n\n  try again\tlater "),
        "Recap failed: 429 Too Many Requests try again later"
    );
}

#[test]
fn a_recaps_tokens_are_billed_since_launch_and_nowhere_else() {
    // The request was not the conversation's, so neither the gauge nor the
    // last request's numbers move (docs/context/context-usage.md).
    let mut app = worked(1);
    let used = app.context_used();
    app.record_side_usage(&usage_of(900, 60));
    let ledger = app.usage_since_launch();
    assert_eq!((ledger.requests, ledger.output), (1, 60));
    assert_eq!(app.last_usage(), None);
    assert_eq!(app.context_used(), used);
}

// ===== what becomes of one =====

#[test]
fn a_recap_is_the_users_to_read_and_never_the_models() {
    let mut app = worked(2);
    let sent = crate::context::context_messages(&app.history);
    keep_recap(&mut app);
    assert_eq!(crate::context::context_messages(&app.history), sent);
    // `/export` has it, and `/copy` still takes the reply above it.
    assert!(crate::ui::export_text(&app, 80).contains("The parser is fixed."));
    type_str(&mut app, "/copy");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Copy("done".to_string())
    );
}

#[test]
fn a_recap_read_back_from_its_session_still_counts_as_one() {
    // The two-turn rule reads the history, so it has to hold for one that
    // came off the disk.
    let mut app = worked(3);
    keep_recap(&mut app);
    let meta = crate::session::SessionMeta {
        id: "abc123".into(),
        timestamp: "2026-07-06T10:00:00.000Z".into(),
        cwd: "/home/user/repo".into(),
        model: "dummy_model_name".into(),
        originator: "alter-zero".into(),
        version: "0.1.0".into(),
        forked_from: None,
        git: None,
    };
    let mut file = crate::session::meta_line(&meta, "t");
    for item in &app.history {
        file.push('\n');
        file.push_str(&crate::session::item_line(item, "t"));
    }
    let (_, saved) = crate::session::parse_session(&file).expect("parses");
    assert_eq!(saved, app.history);
    assert!(crate::recap::is_recap(saved.last().expect("the recap")));
    app.history = saved;
    assert!(app.away_recap_request().is_none(), "recapped already");
    exchange(&mut app, "ask 4", "done");
    exchange(&mut app, "ask 5", "done");
    assert!(app.away_recap_request().is_some(), "two turns later");
}
