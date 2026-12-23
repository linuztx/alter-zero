//! The offline demo's recap (`docs/slash-commands/recap.md` *The offline
//! demo*): that no model is there to tell the work, whether the last message
//! has its reply, and the way to a real model — written into the real
//! answer's form and read back through its parse, so the demo shows what a
//! model's would.

use std::time::Duration;

use crate::APP_NAME;
use crate::recap::{Ending, Recap, RecapRequest, parse_recap};
use crate::thread_title::{cut_chars, plain_line};

/// How long the demo takes to write one: long enough to see that it is being
/// written, and to stop it.
pub const DEMO_RECAP_DELAY: Duration = Duration::from_millis(1200);

/// The most characters of the last message a demo recap quotes.
const QUOTE_MAX_CHARS: usize = 60;

/// The demo's recap for `request`, as the app would read a model's answer.
#[must_use]
pub fn demo_recap(request: &RecapRequest) -> Option<Recap> {
    let last = request.exchanges().last()?;
    let quote = cut_chars(&plain_line(&last.asked), QUOTE_MAX_CHARS);
    let stands = match &last.ended {
        Some(Ending::Stopped) => "was stopped before its reply was done",
        Some(Ending::Failed(_)) => "failed before its reply was done",
        None if last.answered.is_empty() => "is still waiting for its reply",
        Some(Ending::Finished) | None => "has its reply",
    };
    let answer = serde_json::json!({
        "summary": format!(
            "{APP_NAME} is offline, with no model to say where the work stands. \
             Your last message, “{quote}”, {stands}."
        ),
        "next_action": "Run /login, then /model, to work with a real model.",
    });
    parse_recap(&answer.to_string())
}
