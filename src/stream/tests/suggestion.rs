//! The offline demo's prompt suggestion: which demo it names next, and
//! [`DummyAi`]'s answer on the suggestion channel
//! (`docs/input/prompt-suggestion.md` *The offline demo*).

use std::time::Duration;

use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::app::{HistoryItem, Message, Role};
use crate::prompt_suggestion::SuggestionRequest;
use crate::stream::dummy::scenario::{Cue, SCENARIOS, select};
use crate::stream::dummy::suggestion::{DEMO_PROMPTS, demo_suggestion};

/// The request for a conversation of `(asked, answered)` pairs.
pub(super) fn request(round: u64, exchanges: &[(&str, &str)]) -> SuggestionRequest {
    let message = |role, text: &str| {
        HistoryItem::Message(Message {
            role,
            text: text.to_string(),
            timestamp: String::new(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        })
    };
    let history: Vec<HistoryItem> = exchanges
        .iter()
        .flat_map(|(asked, answered)| {
            [
                message(Role::User, asked),
                message(Role::Assistant, answered),
            ]
        })
        .collect();
    SuggestionRequest::new(round, &history, None).expect("a message to follow")
}

#[test]
fn every_prompt_the_demo_suggests_plays_a_demo_of_its_own() {
    // One that fell through to the default turn would show nothing new.
    let default = SCENARIOS.last().expect("the catch-all").name;
    let mut played: Vec<&str> = DEMO_PROMPTS
        .iter()
        .map(|prompt| select(&Cue::new(prompt, 0), true, true, true).name)
        .collect();
    assert!(!played.contains(&default), "{played:?}");
    // The two a newcomer would not think to ask for are among them.
    assert!(played.contains(&"agents"), "{played:?}");
    assert!(played.contains(&"ask-questions"), "{played:?}");
    played.sort_unstable();
    played.dedup();
    assert_eq!(played.len(), DEMO_PROMPTS.len(), "{played:?}");
}

#[test]
fn the_demo_suggests_the_first_demo_not_shown_yet() {
    let first = demo_suggestion(&request(1, &[("hello there", "Hi.")]));
    assert_eq!(first.as_deref(), Some(DEMO_PROMPTS[0]));
    // However the one before it was asked for.
    let asked = DEMO_PROMPTS[0].to_uppercase();
    let next = demo_suggestion(&request(1, &[(&asked, "Here."), ("thanks", "Sure.")]));
    assert_eq!(next.as_deref(), Some(DEMO_PROMPTS[1]));
    // With all of them seen there is nothing obvious left to try.
    let all: Vec<(&str, &str)> = DEMO_PROMPTS.iter().map(|p| (*p, "Here.")).collect();
    assert_eq!(demo_suggestion(&request(1, &all)), None);
}

#[test]
fn the_dummy_answers_on_the_suggestion_channel() {
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).unpaced();
    let (tx, mut answers) = unbounded_channel();
    dummy
        .spawn_prompt_suggestion(request(4, &[("hi", "Hello!")]), tx, CancelToken::new())
        .expect("the demo suggests what to try next")
        .join()
        .expect("the suggestion thread");
    let answer = answers.try_recv().expect("an answer");
    assert_eq!(answer.round, 4);
    assert_eq!(answer.suggestion.as_deref(), Some(DEMO_PROMPTS[0]));
    assert_eq!(answer.usage, None);
    assert!(answers.try_recv().is_err(), "one answer per request");
}
