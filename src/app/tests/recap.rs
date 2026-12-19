//! The conversation recap on `App` — the request `/recap` and the automatic
//! recap ask, the refusals, the answer that applies, and when the automatic
//! one is due (`docs/sessions/recap.md`).

use std::time::{Duration, Instant};

use super::*;
use crate::recap::{
    AUTO_RECAP_DELAY, AUTO_RECAP_RETRY_DELAY, Recap, RecapAnswer, RecapFailure, RecapProgress,
    recap_notice,
};

fn recap(summary: &str) -> Recap {
    Recap {
        summary: summary.to_string(),
        next_action: None,
    }
}

fn answered(round: u64, summary: &str) -> RecapAnswer {
    RecapAnswer {
        round,
        recap: Ok(recap(summary)),
    }
}

/// An idle conversation of `turns` finished exchanges.
fn worked(turns: usize) -> App {
    let mut app = App::new();
    for n in 0..turns {
        exchange(&mut app, &format!("request {n}"), &format!("result {n}"));
    }
    app
}

/// Type `command` and press Enter.
fn run_command(app: &mut App, command: &str) -> Action {
    type_str(app, command);
    app.on_key(key(KeyCode::Enter))
}

/// Commit a recap's cell the way the boundary does.
fn show(app: &mut App, outcome: RecapOutcome) {
    match outcome {
        RecapOutcome::Show(text) => app.record_local_message(&text),
        other => panic!("expected a recap to show, got {other:?}"),
    }
}

// ===== asking =====

#[test]
fn a_recap_reads_the_users_words_and_the_replies_only() {
    let mut app = worked(1);
    app.record_message(Role::Shell, "cargo test");
    app.record_message(Role::System, "a notice");
    app.record_local_message("Goal paused");
    app.record_user_message("and the next one");
    let request = app.recap_request(RecapTrigger::Manual).expect("a request");
    assert_eq!(
        request.conversation(),
        "<user>request 0</user>\n<assistant>result 0</assistant>\n\
         <pending_request>and the next one</pending_request>"
    );
    assert!(app.recap_in_flight());
    assert!(app.recap_pending(), "a manual recap shows its row");
}

#[test]
fn an_empty_conversation_has_nothing_to_recap() {
    let mut app = App::new();
    assert_eq!(
        app.recap_request(RecapTrigger::Manual),
        Err(RECAP_EMPTY_NOTICE)
    );
    assert!(!app.recap_in_flight());
}

#[test]
fn a_second_recap_waits_for_the_first() {
    let mut app = worked(1);
    app.recap_request(RecapTrigger::Manual).expect("a request");
    assert_eq!(
        app.recap_request(RecapTrigger::Manual),
        Err(RECAP_RUNNING_NOTICE)
    );
}

#[test]
fn a_running_turn_refuses_a_recap() {
    let mut app = worked(1);
    app.record_user_message("more");
    app.begin_stream();
    assert_eq!(
        app.recap_request(RecapTrigger::Manual),
        Err(RECAP_BUSY_NOTICE)
    );
}

#[test]
fn the_command_refuses_mid_turn_with_a_toast_and_otherwise_asks() {
    let mut app = worked(1);
    assert_eq!(run_command(&mut app, "/recap"), Action::Recap);
    app.record_user_message("more");
    app.begin_stream();
    assert_eq!(
        run_command(&mut app, "/recap"),
        Action::Toast(RECAP_BUSY_NOTICE.to_string())
    );
}

#[test]
fn the_automatic_recap_needs_its_setting_and_the_manual_one_does_not() {
    let mut app = worked(1);
    app.settings.auto_recap = false;
    assert_eq!(
        app.recap_request(RecapTrigger::Automatic),
        Err(RECAP_OFF_NOTICE)
    );
    assert!(app.recap_request(RecapTrigger::Manual).is_ok());
}

// ===== the answer =====

#[test]
fn the_answer_to_the_request_in_flight_becomes_the_cell() {
    let mut app = worked(2);
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    let outcome = app.apply_recap(answered(round, "Two requests done."), Instant::now());
    assert_eq!(
        outcome,
        RecapOutcome::Show(recap_notice(&recap("Two requests done.")))
    );
    assert!(!app.recap_in_flight());
    assert!(!app.recap_pending());
}

#[test]
fn an_answer_from_another_round_is_dropped_and_the_request_stays() {
    let mut app = worked(1);
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    assert_eq!(
        app.apply_recap(answered(round + 7, "stale"), Instant::now()),
        RecapOutcome::Dropped
    );
    assert!(app.recap_in_flight());
}

#[test]
fn a_conversation_that_moved_on_drops_the_answer() {
    // A turn ran, or the conversation was cleared, while the recap was
    // written: it describes a conversation that is no longer there.
    let mut app = worked(1);
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    exchange(&mut app, "another", "done");
    assert_eq!(
        app.apply_recap(answered(round, "old"), Instant::now()),
        RecapOutcome::Dropped
    );
    assert!(!app.recap_in_flight());

    let mut app = worked(1);
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    assert_eq!(run_command(&mut app, "/clear"), Action::Clear);
    assert_eq!(
        app.apply_recap(answered(round, "old"), Instant::now()),
        RecapOutcome::Dropped
    );
}

#[test]
fn a_change_the_recap_does_not_read_keeps_the_answer() {
    // A notice appended, the transcript's rendering redone: the exchanges
    // the recap describes are still exactly what the conversation holds.
    let mut app = worked(1);
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    app.record_system_message("a background shell finished");
    app.invalidate_rendered_history();
    assert_eq!(
        app.apply_recap(answered(round, "still true"), Instant::now()),
        RecapOutcome::Show("Recap\nstill true".to_string())
    );
}

#[test]
fn a_rewritten_conversation_drops_the_answer() {
    // The exchanges were replaced under it, even at the same length.
    let mut app = worked(2);
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    assert_eq!(run_command(&mut app, "/clear"), Action::Clear);
    exchange(&mut app, "other 0", "other result 0");
    exchange(&mut app, "other 1", "other result 1");
    assert_eq!(
        app.apply_recap(answered(round, "old"), Instant::now()),
        RecapOutcome::Dropped
    );
}

#[test]
fn a_forgotten_request_drops_its_answer() {
    let mut app = worked(1);
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    app.forget_recap();
    assert!(!app.recap_in_flight());
    assert_eq!(
        app.apply_recap(answered(round, "late"), Instant::now()),
        RecapOutcome::Dropped
    );
}

#[test]
fn a_failure_is_reported_with_its_trigger() {
    let mut app = worked(1);
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    let outcome = app.apply_recap(
        RecapAnswer {
            round,
            recap: Err(RecapFailure::passing("HTTP 500")),
        },
        Instant::now(),
    );
    assert_eq!(
        outcome,
        RecapOutcome::Failed {
            trigger: RecapTrigger::Manual,
            reason: "HTTP 500".to_string(),
        }
    );
    assert!(!app.recap_in_flight());
}

#[test]
fn the_recap_cell_never_reaches_the_model() {
    let mut app = worked(1);
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    let outcome = app.apply_recap(answered(round, "Secret recap text"), Instant::now());
    show(&mut app, outcome);
    let context = format!("{:?}", crate::context::context_messages(&app.history));
    assert!(!context.contains("Secret recap text"), "{context}");
}

// ===== progress, derived from history =====

#[test]
fn progress_counts_finished_turns_and_those_since_the_newest_recap() {
    let mut app = worked(3);
    assert_eq!(
        app.recap_progress(),
        RecapProgress {
            completed_turns: 3,
            since_recap: None,
        }
    );
    let round = app.recap_request(RecapTrigger::Manual).unwrap().round();
    let outcome = app.apply_recap(answered(round, "Three done."), Instant::now());
    show(&mut app, outcome);
    exchange(&mut app, "one more", "ok");
    assert_eq!(
        app.recap_progress(),
        RecapProgress {
            completed_turns: 4,
            since_recap: Some(1),
        }
    );
    // A recap is not a request of the user's: the next one reads around it.
    let request = app.recap_request(RecapTrigger::Manual).unwrap();
    assert!(!request.conversation().contains("Three done."));
}

#[test]
fn an_interrupted_turn_is_not_a_finished_one() {
    let mut app = worked(2);
    app.record_user_message("start something long");
    app.begin_stream();
    app.push_chunk("halfway");
    // The boundary records the receipt an interrupt hands back.
    let Some(InterruptedTurn::Kept {
        summary: Some(summary),
        ..
    }) = app.interrupt_turn(3)
    else {
        panic!("the interrupt keeps the turn and its receipt");
    };
    app.record_turn_summary(summary);
    assert_eq!(app.recap_progress().completed_turns, 2);
    exchange(&mut app, "go on", "done");
    assert_eq!(app.recap_progress().completed_turns, 3);
}

// ===== the automatic recap =====

#[test]
fn an_automatic_recap_is_due_after_the_delay_unfocused() {
    let start = Instant::now();
    let mut app = worked(3);
    app.recap_activity(start);
    assert_eq!(app.next_recap_check(), None, "focused");
    app.recap_focus_lost(start);
    assert_eq!(app.next_recap_check(), Some(start + AUTO_RECAP_DELAY));
    assert!(!app.auto_recap_due(start + Duration::from_secs(60)));
    assert!(app.auto_recap_due(start + AUTO_RECAP_DELAY));

    app.settings.auto_recap = false;
    assert_eq!(app.next_recap_check(), None, "the setting is off");
    assert!(!app.auto_recap_due(start + AUTO_RECAP_DELAY));
}

#[test]
fn nothing_is_due_while_a_recap_is_in_flight_or_a_turn_runs() {
    let start = Instant::now();
    let mut app = worked(3);
    app.recap_activity(start);
    app.recap_focus_lost(start);
    let due = start + AUTO_RECAP_DELAY;
    app.recap_request(RecapTrigger::Automatic)
        .expect("a request");
    assert!(!app.recap_pending(), "an automatic recap shows no row");
    assert!(!app.auto_recap_due(due));
    assert_eq!(app.next_recap_check(), None);
    app.forget_recap();
    app.record_user_message("more");
    app.begin_stream();
    assert!(!app.auto_recap_due(due));
}

#[test]
fn coming_back_drops_an_automatic_recap_in_flight_but_not_a_manual_one() {
    let start = Instant::now();
    let mut app = worked(3);
    app.recap_request(RecapTrigger::Automatic).unwrap();
    assert!(app.recap_focus_gained(), "the automatic request is dropped");
    assert!(!app.recap_in_flight());

    app.recap_request(RecapTrigger::Manual).unwrap();
    app.recap_focus_lost(start);
    assert!(!app.recap_focus_gained(), "a manual one keeps going");
    assert!(app.recap_in_flight());
}

#[test]
fn a_failed_automatic_recap_retries_once() {
    let start = Instant::now();
    let mut app = worked(3);
    app.recap_activity(start);
    app.recap_focus_lost(start);
    let failed = |app: &mut App, now| {
        let round = app.recap_request(RecapTrigger::Automatic).unwrap().round();
        app.apply_recap(
            RecapAnswer {
                round,
                recap: Err(RecapFailure::passing("HTTP 500")),
            },
            now,
        )
    };
    let now = start + AUTO_RECAP_DELAY;
    assert!(matches!(
        failed(&mut app, now),
        RecapOutcome::Failed {
            trigger: RecapTrigger::Automatic,
            ..
        }
    ));
    // The deadline has passed, so the retry is what keeps it from asking
    // again at once.
    let retry = now + AUTO_RECAP_RETRY_DELAY;
    assert_eq!(app.next_recap_check(), Some(retry), "the retry is booked");
    assert!(!app.auto_recap_due(now + Duration::from_secs(1)));
    assert!(app.auto_recap_due(retry));
    // The retry fails too: no third attempt for the same conversation.
    failed(&mut app, retry);
    assert!(!app.auto_recap_due(retry + AUTO_RECAP_RETRY_DELAY));
    assert_eq!(app.next_recap_check(), None);
    // A turn later, the conversation is worth a new attempt.
    exchange(&mut app, "more", "done");
    app.recap_activity(retry);
    assert_eq!(app.next_recap_check(), Some(retry + AUTO_RECAP_DELAY));
}

#[test]
fn an_automatic_recap_refused_for_good_is_not_asked_again() {
    // A 401 is answered the same way thirty seconds later: no retry, and no
    // further request until the conversation moves.
    let start = Instant::now();
    let mut app = worked(3);
    app.recap_activity(start);
    app.recap_focus_lost(start);
    let now = start + AUTO_RECAP_DELAY;
    let round = app.recap_request(RecapTrigger::Automatic).unwrap().round();
    app.apply_recap(
        RecapAnswer {
            round,
            recap: Err(RecapFailure::lasting("HTTP 401")),
        },
        now,
    );
    assert_eq!(app.next_recap_check(), None, "no retry is booked");
    assert!(!app.auto_recap_due(now + AUTO_RECAP_RETRY_DELAY));
    exchange(&mut app, "more", "done");
    app.recap_activity(now);
    assert_eq!(app.next_recap_check(), Some(now + AUTO_RECAP_DELAY));
}

#[test]
fn a_conversation_shown_read_only_is_never_recapped_on_its_own() {
    // Another process owns it: its recap is that process's to write.
    let start = Instant::now();
    let mut app = worked(3);
    app.recap_activity(start);
    app.recap_focus_lost(start);
    app.show_open_elsewhere();
    assert_eq!(app.next_recap_check(), None);
    assert!(!app.auto_recap_due(start + AUTO_RECAP_DELAY));
}

#[test]
fn an_automatic_recap_the_backend_refuses_is_not_due_again() {
    // Due, asked, refused at once (no model to ask): the deadline is spent,
    // or every frame would ask again.
    let start = Instant::now();
    let mut app = worked(3);
    app.recap_activity(start);
    app.recap_focus_lost(start);
    let due = start + AUTO_RECAP_DELAY;
    assert!(app.auto_recap_due(due));
    app.recap_request(RecapTrigger::Automatic)
        .expect("a request");
    app.refuse_recap();
    assert!(!app.recap_in_flight());
    assert!(!app.auto_recap_due(due));
    assert_eq!(app.next_recap_check(), None);
    // The conversation moves: a new wait begins.
    exchange(&mut app, "more", "done");
    exchange(&mut app, "and more", "done");
    app.recap_activity(due);
    assert_eq!(app.next_recap_check(), Some(due + AUTO_RECAP_DELAY));
}

#[test]
fn turning_the_setting_off_drops_an_automatic_recap_in_flight() {
    let start = Instant::now();
    let mut app = worked(3);
    app.recap_activity(start);
    app.recap_focus_lost(start);
    let round = app.recap_request(RecapTrigger::Automatic).unwrap().round();
    app.settings.auto_recap = false;
    assert!(app.drop_automatic_recap());
    assert!(!app.recap_in_flight());
    assert_eq!(
        app.apply_recap(answered(round, "late"), start),
        RecapOutcome::Dropped
    );
    // A manual one is the user's own request, and stays.
    app.recap_request(RecapTrigger::Manual).unwrap();
    assert!(!app.drop_automatic_recap());
    assert!(app.recap_pending());
}

// ===== an agent's view =====

#[test]
fn an_agent_chat_keeps_recap_as_a_message_to_the_agent() {
    // The recap is the main conversation's: in an agent's chat the palette
    // does not offer it, and `/recap` typed there is a message to that
    // agent — `/goal`'s rule.
    let mut app = worked(1);
    app.agent_view = Some("child".into());
    assert!(matching_commands(&app.commands(), "recap").is_empty());
    assert_eq!(
        run_command(&mut app, "/recap"),
        Action::AgentChat {
            id: "child".into(),
            text: "/recap".into()
        }
    );
    assert!(!app.recap_in_flight());
}

#[test]
fn an_agent_view_parks_the_automatic_recap_without_spending_it() {
    let start = Instant::now();
    let mut app = worked(3);
    app.recap_activity(start);
    app.recap_focus_lost(start);
    let due = start + AUTO_RECAP_DELAY;
    app.agent_view = Some("child".into());
    assert!(!app.auto_recap_due(due));
    assert_eq!(app.next_recap_check(), None);
    // Back in the main conversation, the recap it waited for is due.
    app.agent_view = None;
    assert!(app.auto_recap_due(due));
}
