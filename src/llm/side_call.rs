//! What the app's own side calls share: one question put to the session's
//! model beside the conversation, silently, and asked again after a failure
//! that asking again can fix. The thread title
//! (`docs/screen/thread-title.md`) and the recap
//! (`docs/slash-commands/recap.md`) ask this way; auto mode's classifier
//! keeps a loop of its own, whose one retry budget spans two questions
//! (`classifier::reach_verdict`).

use std::time::Duration;

use super::classifier::{RETRY_WINDOW, worth_retrying};
use super::{ChatMessage, LlmError, retry};
use crate::stream::CancelToken;

/// Put `question` to the model: `send` makes one request and returns what
/// came of it, `sleep` waits out a backoff, `elapsed` reads how long the
/// call has taken. Pure but for what those do — unit-tested with scripts.
///
/// A failure asking again can fix is retried on the turn's own backoff, up
/// to `max_retries` times and only inside the classifier's [`RETRY_WINDOW`],
/// and never a host that cannot be reached: neither a name nor a recap is
/// worth waiting for the network the way a turn waits for it.
///
/// # Errors
/// The request failed for good, or was cancelled — in words a user can read.
pub(super) fn ask<T>(
    question: &[ChatMessage],
    max_retries: u32,
    cancel: &CancelToken,
    mut send: impl FnMut(Vec<ChatMessage>) -> super::Result<T>,
    sleep: impl Fn(Duration, &CancelToken),
    elapsed: impl Fn() -> Duration,
) -> Result<T, String> {
    let mut retried = 0;
    loop {
        let error = match send(question.to_vec()) {
            Ok(answer) => return Ok(answer),
            Err(error) => error,
        };
        if retried >= max_retries || !worth_retrying(&error) || elapsed() >= RETRY_WINDOW {
            return Err(error.to_string());
        }
        retried += 1;
        sleep(retry::retry_backoff(retried), cancel);
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled.to_string());
        }
    }
}
