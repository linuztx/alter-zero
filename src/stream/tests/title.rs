//! The offline demo's thread title: the words it picks, the stability it
//! keeps, and [`DummyAi`]'s answer on the title channel
//! (`docs/screen/thread-title.md` *The offline demo*).

use std::time::Duration;

use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::stream::dummy::title::{TITLE_DELAY, demo_title};
use crate::thread_title::{TitleAnswer, TitleRequest};

/// The request after a conversation's first message.
fn first(text: &str) -> TitleRequest {
    TitleRequest::new(1, None, [text]).expect("a message to name")
}

/// The request after `text`, in a conversation titled `current`.
fn after(current: &str, text: &str) -> TitleRequest {
    TitleRequest::new(2, Some(current), ["an earlier message", text]).expect("a message to name")
}

#[test]
fn a_question_is_titled_by_what_it_asks_about() {
    assert_eq!(
        demo_title(&first("who is the current world chess champ")).as_deref(),
        Some("Current world chess champ")
    );
}

#[test]
fn a_request_is_titled_by_its_first_words_that_say_something() {
    // The asking, the articles and the pronouns go; five words are left.
    assert_eq!(
        demo_title(&first(
            "can you please write me a haiku about rust and its borrow checker"
        ))
        .as_deref(),
        Some("Write haiku about rust")
    );
}

#[test]
fn a_title_never_ends_on_a_joining_word() {
    // Five words would end on `in`: the cut steps back to a whole phrase.
    assert_eq!(
        demo_title(&first("please fix the login redirect loop in auth.rs")).as_deref(),
        Some("Fix login redirect loop")
    );
}

#[test]
fn a_greeting_alone_is_no_title() {
    // Nothing to name is nothing shown — the demo's honest stand-in for a
    // model that answered without a title.
    assert_eq!(demo_title(&first("hi")), None);
    assert_eq!(demo_title(&first("thanks!")), None);
}

#[test]
fn a_follow_up_keeps_the_title() {
    // Too few words of its own, or a word the title already has: the same
    // conversation, so the same title — what the prompt asks a model for.
    let current = "Current world chess champ";
    for follow_up in [
        "and who was before him?",
        "thanks",
        "is magnus still the world champion",
    ] {
        assert_eq!(
            demo_title(&after(current, follow_up)).as_deref(),
            Some(current),
            "{follow_up:?}"
        );
    }
}

#[test]
fn a_new_subject_renames_the_conversation() {
    assert_eq!(
        demo_title(&after(
            "Current world chess champ",
            "now write me a haiku about rust"
        ))
        .as_deref(),
        Some("Write haiku about rust")
    );
}

#[test]
fn the_demo_title_arrives_inside_its_replys_startup_pause() {
    // So the demo shows the title before the reply's first word, the way a
    // fast title model does beside a real turn.
    assert!(TITLE_DELAY < STARTUP_DELAY);
}

#[test]
fn the_dummy_answers_on_the_title_channel() {
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).unpaced();
    let (tx, mut answers) = unbounded_channel();
    let request = TitleRequest::new(4, None, ["who is the current world chess champ"]).unwrap();
    dummy
        .spawn_thread_title(request, tx, CancelToken::new())
        .expect("the demo names its conversations")
        .join()
        .expect("the title thread");
    assert_eq!(
        answers.try_recv().expect("an answer"),
        TitleAnswer {
            round: 4,
            title: Some("Current world chess champ".into()),
        }
    );
}

#[test]
fn a_cancelled_demo_title_answers_nothing() {
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).unpaced();
    let (tx, mut answers) = unbounded_channel();
    let cancel = CancelToken::new();
    cancel.cancel();
    dummy
        .spawn_thread_title(first("who is the current world chess champ"), tx, cancel)
        .expect("a thread")
        .join()
        .expect("the title thread");
    assert!(answers.try_recv().is_err());
}

#[test]
fn a_prompt_the_demo_refuses_is_never_titled() {
    // The demo's `UserPromptSubmit` refusal (docs/extensions/hooks.md): a
    // real backend never sends a refused prompt for a title, so the demo
    // never titles one either.
    let prompt = "hook demo: block my prompt";
    assert_eq!(
        crate::stream::dummy::scenario::select(
            &crate::stream::dummy::scenario::Cue::new(prompt, 0),
            crate::stream::dummy::scenario::Attached::NONE,
        )
        .name,
        "prompt-block",
        "the prompt the demo refuses"
    );
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).unpaced();
    let (tx, mut answers) = unbounded_channel();
    dummy
        .spawn_thread_title(first(prompt), tx, CancelToken::new())
        .expect("a thread")
        .join()
        .expect("the title thread");
    assert!(answers.try_recv().is_err(), "no title for a refused prompt");
}
