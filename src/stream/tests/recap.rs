//! The offline demo's recap: what it says about the conversation it is
//! handed, read back through the real parse, and [`DummyAi`]'s answer on the
//! recap channel (`docs/sessions/recap.md` *The offline demo*).

use std::time::Duration;

use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::recap::{Recap, RecapAnswer, RecapRequest, Speaker};
use crate::stream::dummy::recap::demo_recap;

fn request(entries: &[(Speaker, &str)]) -> RecapRequest {
    RecapRequest::new(3, entries.iter().copied()).expect("a request")
}

#[test]
fn the_demo_counts_the_requests_and_names_the_newest() {
    let recap = demo_recap(&request(&[
        (Speaker::User, "who is the current world chess champ"),
        (Speaker::Assistant, "Gukesh"),
        (Speaker::User, "and who was before him?"),
        (Speaker::Assistant, "Ding Liren"),
    ]));
    assert_eq!(
        recap,
        Some(Recap {
            summary: "This offline demo conversation covered 2 requests, most recently \
                      \"and who was before him?\". Its replies are scripted, so nothing \
                      was changed on disk."
                .to_string(),
            next_action: None,
        })
    );
}

#[test]
fn an_unanswered_request_is_the_next_action_and_markup_reads_back_plain() {
    let recap = demo_recap(&request(&[
        (Speaker::User, "fix <Foo> & bar"),
        (Speaker::Assistant, "Done"),
        (Speaker::User, "now the second one"),
    ]))
    .expect("a recap");
    assert!(
        recap.summary.contains("covered 2 requests"),
        "{}",
        recap.summary
    );
    assert_eq!(
        recap.next_action.as_deref(),
        Some("Send \"now the second one\" again: it was never answered.")
    );
    let one = demo_recap(&request(&[
        (Speaker::User, "fix <Foo> & bar"),
        (Speaker::Assistant, "ok"),
    ]))
    .expect("a recap");
    assert!(
        one.summary
            .contains("1 request, most recently \"fix <Foo> & bar\""),
        "{}",
        one.summary
    );
}

#[test]
fn the_dummy_answers_on_the_recap_channel() {
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).unpaced();
    let (tx, mut answers) = unbounded_channel();
    let request = request(&[(Speaker::User, "fix CI"), (Speaker::Assistant, "Fixed")]);
    let expected = demo_recap(&request).expect("a recap");
    dummy
        .spawn_recap(request, tx, CancelToken::new())
        .expect("the demo recaps")
        .join()
        .expect("the recap thread");
    assert_eq!(
        answers.try_recv().expect("an answer"),
        RecapAnswer {
            round: 3,
            recap: Ok(expected),
        }
    );
}

#[test]
fn a_cancelled_demo_recap_answers_nothing() {
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).unpaced();
    let (tx, mut answers) = unbounded_channel();
    let cancel = CancelToken::new();
    cancel.cancel();
    dummy
        .spawn_recap(request(&[(Speaker::User, "fix CI")]), tx, cancel)
        .expect("a thread")
        .join()
        .expect("the recap thread");
    assert!(answers.try_recv().is_err());
}
