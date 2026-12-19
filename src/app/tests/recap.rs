//! Manual and focus-triggered recaps (docs/slash-commands/recap.md).

use super::*;
use crate::recap::Recap;
use crate::stream::{RecapError, RecapResult};
use std::time::Instant;

const WAIT: Duration = Duration::from_secs(30 * 60);

fn conversation(turns: usize) -> App {
    let mut app = App::new();
    for _ in 0..turns {
        exchange(&mut app, "Check the parser", "The tests passed");
    }
    app
}

fn success() -> RecapResult {
    Ok(Recap {
        summary: "The parser passed its tests".into(),
        next_action: None,
    })
}

#[test]
fn manual_requests_survive_refocus_and_do_not_create_model_turns() {
    let now = Instant::now();
    let mut app = conversation(1);
    let history = app.history.clone();
    assert!(app.begin_recap().is_some());
    assert!(app.recap_pending());
    assert!(
        app.wants_animation_frames(),
        "the manual progress bullet blinks"
    );
    assert!(!app.turn_active());
    app.set_recap_focus(false, now);
    app.set_recap_focus(true, now);
    assert!(app.recap_pending());
    assert!(app.begin_recap().is_none());
    let notice = app.finish_recap(success(), now).unwrap().unwrap();
    assert_eq!(notice, "Recap\nThe parser passed its tests");
    assert!(!app.recap_in_flight());
    assert!(!app.wants_animation_frames());
    assert_eq!(app.history, history);
    app.record_local_message(&notice);
    assert_eq!(
        app.last_assistant_text().as_deref(),
        Some("The tests passed")
    );
    assert_eq!(
        crate::context::context_messages(&app.history),
        crate::context::context_messages(&history)
    );
}

#[test]
fn only_three_successful_turns_qualify_even_after_a_resume() {
    let now = Instant::now();
    let mut app = conversation(2);
    app.record_user_message("Bad connection");
    app.begin_stream();
    app.fail_stream("offline");
    app.record_user_message("Stop this");
    app.begin_stream();
    app.push_chunk("partial");
    let Some(InterruptedTurn::Kept {
        summary: Some(summary),
        ..
    }) = app.interrupt_turn(5)
    else {
        panic!("expected an interrupted receipt")
    };
    app.record_turn_summary(summary);
    let mut restored = App::new();
    restored.load_session(app.history);
    restored.set_recap_focus(false, now);
    assert_eq!(restored.recap_deadline(), None);
    exchange(&mut restored, "Resume", "OK");
    let mut app = App::new();
    app.load_session(restored.history);
    assert_eq!(app.recap_deadline(), None);
    app.set_recap_focus(false, now);
    assert_eq!(app.recap_deadline(), Some(now + WAIT));
}

#[test]
fn repeated_loss_preserves_the_deadline_but_every_finished_turn_restarts_it() {
    let now = Instant::now();
    let mut app = conversation(3);
    app.set_recap_focus(false, now);
    app.set_recap_focus(false, now + Duration::from_secs(7));
    assert_eq!(app.recap_deadline(), Some(now + WAIT));
    assert!(app.begin_auto_recap(now).is_none());
    app.begin_stream();
    app.sync_recaps(|| now);
    assert_eq!(app.recap_deadline(), None);
    app.fail_stream("offline");
    app.sync_recaps(|| now + WAIT);
    assert_eq!(app.recap_deadline(), Some(now + 2 * WAIT));
    assert!(app.begin_auto_recap(now + WAIT).is_none());
    assert!(app.begin_auto_recap(now + 2 * WAIT).is_some());
    assert!(app.recap_in_flight() && !app.recap_pending());
    app.set_recap_focus(true, now + 2 * WAIT);
    assert!(!app.recap_in_flight());
    assert_eq!(app.recap_deadline(), None);
    assert_eq!(app.finish_recap(success(), now + 2 * WAIT), None);
}

#[test]
fn a_success_of_either_kind_requires_two_new_completed_turns() {
    let now = Instant::now();
    for manual in [false, true] {
        let mut app = conversation(3);
        app.set_recap_focus(false, now);
        if manual {
            app.begin_recap().unwrap();
        } else {
            app.begin_auto_recap(now + WAIT).unwrap();
        }
        let text = app.finish_recap(success(), now + WAIT).unwrap().unwrap();
        app.record_local_message(&text);
        assert_eq!(app.recap_deadline(), None);
        for turn in 1..=2 {
            app.set_recap_focus(true, now + WAIT);
            exchange(&mut app, "More", "Done");
            app.set_recap_focus(false, now + WAIT);
            assert_eq!(app.recap_deadline().is_some(), turn == 2);
        }
    }
}

#[test]
fn automatic_failure_retries_silently_once_manual_failure_reports_and_stops() {
    let now = Instant::now();
    let mut app = conversation(3);
    app.begin_recap().unwrap();
    let error = RecapError::Http(401);
    assert_eq!(app.finish_recap(Err(error), now), Some(Err(error)));
    assert_eq!(app.recap_deadline(), None);
    app.set_recap_focus(false, now);
    let due = now + WAIT;
    app.begin_auto_recap(due).unwrap();
    assert_eq!(app.finish_recap(Err(RecapError::InvalidReply), due), None);
    let retry = due + Duration::from_secs(30);
    assert_eq!(app.recap_deadline(), Some(retry));
    assert!(app.begin_auto_recap(due).is_none());
    app.begin_auto_recap(retry).unwrap();
    assert_eq!(app.finish_recap(Err(RecapError::TimedOut), retry), None);
    app.sync_recaps(|| retry);
    assert_eq!(app.recap_deadline(), None);
    app.set_recap_focus(true, retry);
    app.set_recap_focus(false, retry);
    assert_eq!(app.recap_deadline(), Some(retry + WAIT));
    app.begin_auto_recap(retry + WAIT).unwrap();
    assert_eq!(app.finish_recap(Err(error), retry + WAIT), None);
    assert_eq!(app.recap_deadline(), None, "permanent errors stay asleep");
}

#[test]
fn a_definitive_recap_stop_leaves_no_automatic_retry_and_manual_recap_still_works() {
    for error in [
        RecapError::ContentFilter,
        RecapError::OutputLimit,
        RecapError::ContextLimit,
        RecapError::Refused,
        RecapError::ReasoningTooLarge,
    ] {
        let now = Instant::now();
        let mut app = conversation(3);
        app.set_recap_focus(false, now);
        let due = now + WAIT;
        app.begin_auto_recap(due).unwrap();
        assert_eq!(app.finish_recap(Err(error), due), None);
        app.sync_recaps(|| due + WAIT);
        assert_eq!(app.recap_deadline(), None, "{error:?}");
        assert!(app.begin_auto_recap(due + WAIT).is_none());
        app.set_recap_focus(true, due + WAIT);
        app.begin_recap().unwrap();
        assert_eq!(app.finish_recap(Err(error), due + WAIT), Some(Err(error)));
    }
}

#[test]
fn a_new_turn_or_replacement_drops_inflight_work() {
    let now = Instant::now();
    let mut app = conversation(3);
    app.begin_recap().unwrap();
    app.begin_stream();
    app.sync_recaps(|| now);
    assert!(!app.recap_pending());
    assert!(app.finish_recap(success(), now).is_none());
    app.load_session(conversation(4).history);
    app.sync_recaps(|| now);
    app.set_recap_focus(false, now);
    app.begin_auto_recap(now + WAIT).unwrap();
    app.load_session(conversation(3).history);
    app.sync_recaps(|| now + WAIT);
    assert_eq!(app.finish_recap(success(), now + WAIT), None);
    assert_eq!(app.recap_deadline(), Some(now + 2 * WAIT));
}

#[test]
fn opt_out_revokes_an_automatic_request_without_disabling_manual_recaps() {
    let now = Instant::now();
    let mut app = conversation(3);
    app.set_recap_focus(false, now);
    app.begin_auto_recap(now + WAIT).unwrap();
    app.settings = crate::settings::SessionSettings::parse(r#"{"auto_recap":false}"#);
    app.sync_recaps(|| now + WAIT);
    assert_eq!(app.finish_recap(success(), now + WAIT), None);
    assert_eq!(app.recap_deadline(), None);
    app.set_recap_focus(true, now + WAIT);
    app.set_recap_focus(false, now + WAIT);
    assert_eq!(app.recap_deadline(), None);
    assert!(app.begin_recap().is_some());
    assert!(app.recap_pending());
}

#[test]
fn read_only_conversations_do_not_request_recaps() {
    let mut app = conversation(3);
    app.show_open_elsewhere();
    app.set_recap_focus(false, Instant::now());
    assert_eq!(app.recap_deadline(), None);
    assert!(app.begin_recap().is_none());
}

#[test]
fn duplicate_feedback_clears_on_success_but_other_feedback_survives() {
    for text in ["A recap is already in progress", "Another toast"] {
        let mut app = conversation(1);
        app.begin_recap().unwrap();
        app.show_toast(text, ToastKind::Info);
        app.finish_recap(success(), Instant::now())
            .unwrap()
            .unwrap();
        assert_eq!(app.toast().is_some(), text == "Another toast");
    }
}

#[test]
fn an_agent_view_parks_the_deadline_without_spending_it() {
    let now = Instant::now();
    let mut app = conversation(3);
    app.open_agent_view("child");
    app.set_recap_focus(false, now);
    let due = now + WAIT;
    assert_eq!(
        app.recap_deadline(),
        None,
        "no wake while away in the child"
    );
    assert!(app.begin_recap().is_none());
    assert!(app.begin_auto_recap(due).is_none());
    app.close_agent_view();
    assert_eq!(app.recap_deadline(), Some(due));
    app.begin_auto_recap(due).unwrap();
    assert!(app.begin_recap().is_none(), "the worker slot is taken");
    assert_eq!(app.finish_recap(Err(RecapError::Network), due), None);
    let retry = due + Duration::from_secs(30);
    app.open_agent_view("child");
    assert_eq!(app.recap_deadline(), None);
    assert!(app.begin_auto_recap(retry).is_none());
    app.close_agent_view();
    assert!(app.begin_auto_recap(retry).is_some());
}

#[test]
fn a_key_or_paste_recovers_a_missed_focus_gain_before_command_dispatch() {
    let now = Instant::now();
    let mut app = conversation(3);
    app.set_recap_focus(false, now);
    assert!(!app.recap_user_input(), "no worker to stop yet");
    assert_eq!(app.recap_deadline(), None);

    app.set_recap_focus(false, now);
    app.begin_auto_recap(now + WAIT).unwrap();
    assert!(app.recap_user_input(), "cancel the automatic worker");
    assert!(app.begin_recap().is_some(), "the same key can run /recap");
    app.set_recap_focus(false, now + WAIT);
    assert!(!app.recap_user_input(), "preserve the manual worker");
    assert!(app.recap_pending());
    assert!(app.finish_recap(success(), now + WAIT).unwrap().is_ok());
}

#[test]
fn every_turn_revokes_a_recap_before_the_next_poll() {
    for (name, start) in [
        ("synthetic", App::begin_stream as fn(&mut App)),
        ("shell", |app| app.begin_shell("echo hi")),
        ("compact", |app| app.begin_compact(false)),
    ] {
        let mut app = conversation(1);
        app.begin_recap().unwrap();
        start(&mut app);
        assert!(!app.recap_in_flight(), "still pending after {name} started");
    }
}

#[test]
fn a_new_exchange_between_checks_supersedes_an_automatic_retry_and_answer() {
    let now = Instant::now();
    let mut app = conversation(3);
    app.set_recap_focus(false, now);
    let due = now + WAIT;
    app.begin_auto_recap(due).unwrap();
    assert_eq!(app.finish_recap(Err(RecapError::Network), due), None);
    let retry = due + Duration::from_secs(30);
    // An automatic continuation adds no new user message.
    app.begin_stream();
    app.push_chunk("Done");
    app.finish_stream();
    app.end_turn(1);
    assert!(app.begin_auto_recap(retry).is_none());
    assert_eq!(app.recap_deadline(), Some(retry + WAIT));
    app.begin_auto_recap(retry + WAIT).unwrap();
    exchange(&mut app, "Follow-up", "Done");
    assert_eq!(app.finish_recap(success(), retry + WAIT), None);
}

#[test]
fn notices_leave_a_recap_alone_but_a_fork_with_identical_history_revokes_it() {
    let now = Instant::now();
    let mut app = conversation(3);
    app.begin_recap().unwrap();
    app.record_local_message("Goal paused");
    app.record_system_message("A notice");
    assert!(app.finish_recap(success(), now).unwrap().is_ok());
    app.begin_recap().unwrap();
    let epoch = app.history_epoch();
    app.reset_recaps(); // The ordinary /fork keeps the main history.
    assert_eq!(app.history_epoch(), epoch);
    assert_eq!(app.finish_recap(success(), now), None);
    assert!(app.begin_recap().is_some());
}
