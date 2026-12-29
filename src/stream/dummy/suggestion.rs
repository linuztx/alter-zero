//! The offline demo's prompt suggestion (`docs/input/prompt-suggestion.md`
//! *The offline demo*): a prompt that plays another of the demos, so Tab and
//! Enter walk through them, written into the real answer's form and read back
//! through its parse.

use std::time::Duration;

use crate::prompt_suggestion::{SuggestionRequest, parse_suggestion};
use crate::thread_title::same_title;

/// How long the demo takes to write one: long enough after its reply to be
/// seen arriving.
pub const SUGGESTION_DELAY: Duration = Duration::from_millis(400);

/// What the demo suggests, in order: one prompt for each of a few demos.
pub const DEMO_PROMPTS: &[&str] = &[
    "show me a table",
    "show me a diff",
    "run some shell commands",
    "launch some agents",
    "ask me some questions",
    "stream some markdown to me",
];

/// The demo's suggestion for `request`, as the app would read a model's
/// answer: the first of [`DEMO_PROMPTS`] the conversation has not asked for,
/// or `None` once it has them all.
#[must_use]
pub fn demo_suggestion(request: &SuggestionRequest) -> Option<String> {
    let asked = |prompt: &str| {
        request
            .exchanges()
            .iter()
            .any(|exchange| same_title(&exchange.asked, prompt))
    };
    let next = DEMO_PROMPTS.iter().find(|prompt| !asked(prompt));
    parse_suggestion(&serde_json::json!({ "suggestion": next }).to_string())
}
