//! The offline demo's recap: what it says, and [`DummyAi`]'s answer on the
//! recap's channel (`docs/slash-commands/recap.md` *The offline demo*).

use tokio::sync::oneshot;

use super::*;
use crate::app::{HistoryItem, Message, Role};
use crate::recap::{RecapCause, RecapRequest};
use crate::stream::dummy::recap::demo_recap;

/// The request for a conversation whose newest message is `text`.
fn request(text: &str) -> RecapRequest {
    let said = HistoryItem::Message(Message {
        role: Role::User,
        text: text.to_string(),
        timestamp: String::new(),
        images: Vec::new(),
    });
    RecapRequest::new(RecapCause::Asked, &[said], None, None).expect("something to recap")
}

#[test]
fn the_demo_recaps_the_newest_message_and_hands_off() {
    let recap = demo_recap(&request("fix the \"wrap\"\nbug"))
        .recap
        .expect("the demo always has one");
    assert!(
        recap.summary.contains("“fix the \"wrap\" bug”"),
        "what was asked, on one line: {}",
        recap.summary
    );
    // The way out of the demo, as its replies end on it
    // (docs/testing/dummy-backend.md).
    let next = recap.next.expect("a next step");
    assert!(next.contains("/login") && next.contains("/model"), "{next}");
}

#[test]
fn the_demo_vouches_for_nothing_it_never_read() {
    // It also answers in a conversation a real model worked in, once that
    // model's provider is signed out of.
    let recap = demo_recap(&request("drop the old table"))
        .recap
        .expect("the demo always has one");
    assert_eq!(
        recap.summary,
        "You last asked for “drop the old table”. The offline demo has no model to say what \
         came of it."
    );
}

#[test]
fn the_dummy_answers_on_the_recaps_channel() {
    let dummy = DummyAi::new().unpaced();
    let (tx, mut answer) = oneshot::channel();
    let request = request("fix the wrap bug");
    dummy
        .spawn_recap(request.clone(), tx, CancelToken::new())
        .expect("the demo writes recaps")
        .join()
        .expect("the recap's thread");
    assert_eq!(answer.try_recv().expect("an answer"), demo_recap(&request));
}

#[test]
fn a_cancelled_demo_recap_answers_nothing() {
    let dummy = DummyAi::new().unpaced();
    let (tx, mut answer) = oneshot::channel();
    let cancel = CancelToken::new();
    cancel.cancel();
    dummy
        .spawn_recap(request("fix the wrap bug"), tx, cancel)
        .expect("a thread")
        .join()
        .expect("the recap's thread");
    assert!(answer.try_recv().is_err());
}
