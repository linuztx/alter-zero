//! The offline demo's recap: what it says of the conversation it is asked
//! about, and [`DummyAi`]'s answer on the recap channel
//! (`docs/slash-commands/recap.md` *The offline demo*).

use std::time::Duration;

use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::app::{HistoryItem, INTERRUPT_NOTICE, Message, Role};
use crate::recap::{RecapRequest, RecapTrigger};
use crate::stream::dummy::recap::demo_recap;

fn message(role: Role, text: &str) -> HistoryItem {
    HistoryItem::Message(Message {
        role,
        text: text.to_string(),
        timestamp: String::new(),
        images: Vec::new(),
        queued: false,
        answering: Vec::new(),
    })
}

/// The request for a conversation of one message, not answered yet.
pub(super) fn request(round: u64, asked: &str) -> RecapRequest {
    RecapRequest::new(
        round,
        RecapTrigger::Command,
        &[message(Role::User, asked)],
        None,
    )
    .expect("a message to tell")
}

#[test]
fn the_demo_recaps_the_conversation_it_was_asked_about() {
    // It says that there is no model, what was asked last and whether that
    // has its reply, and what would make it real: a model's answer, read back
    // through the real parse. Of the replies it says nothing: signed out of
    // its provider, a conversation a model did work in is the demo's to tell
    // as well.
    let history = [
        message(Role::User, "show me a table"),
        message(Role::Assistant, "Here is one."),
        message(Role::User, "now fix \"CI\"\non main"),
        message(Role::Assistant, "Done."),
    ];
    let answered = RecapRequest::new(1, RecapTrigger::Command, &history, None).expect("a request");
    let recap = demo_recap(&answered).expect("a recap");
    assert_eq!(
        recap.summary,
        "Alter Zero is offline, with no model to say where the work stands. \
         Your last message, “now fix \"CI\" on main”, has its reply."
    );
    let next = recap.next_action.expect("the way to a real model");
    assert!(next.contains("/login") && next.contains("/model"), "{next}");

    let waiting = demo_recap(&request(1, "fix CI")).expect("a recap");
    assert!(
        waiting.summary.contains("“fix CI”, is still waiting"),
        "{}",
        waiting.summary
    );
}

#[test]
fn the_demo_says_that_a_turn_was_stopped_or_failed() {
    // Half a reply is not one, however it reads.
    for (end, stands) in [
        (
            INTERRUPT_NOTICE,
            "“fix CI”, was stopped before its reply was done",
        ),
        (
            "no route to host",
            "“fix CI”, failed before its reply was done",
        ),
    ] {
        let history = [
            message(Role::User, "fix CI"),
            message(Role::Assistant, "Looking at"),
            message(Role::Error, end),
        ];
        let request =
            RecapRequest::new(1, RecapTrigger::Command, &history, None).expect("a request");
        let recap = demo_recap(&request).expect("a recap");
        assert!(recap.summary.contains(stands), "{}", recap.summary);
    }
}

#[test]
fn a_long_message_is_quoted_by_how_it_opens() {
    let recap = demo_recap(&request(1, &"word ".repeat(400))).expect("a recap");
    assert!(recap.summary.contains("word…”"), "{}", recap.summary);
    assert!(recap.summary.chars().count() < 300, "{}", recap.summary);
}

#[test]
fn the_dummy_answers_on_the_recap_channel() {
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).unpaced();
    let (tx, mut answers) = unbounded_channel();
    dummy
        .spawn_recap(request(4, "fix CI"), tx, CancelToken::new())
        .expect("the demo recaps its conversations")
        .join()
        .expect("the recap thread");
    let answer = answers.try_recv().expect("an answer");
    assert_eq!(answer.round, 4);
    assert_eq!(answer.recap.ok(), demo_recap(&request(4, "fix CI")));
    assert!(answers.try_recv().is_err(), "one answer per request");
}
