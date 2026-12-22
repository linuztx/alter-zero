//! The recap's model call (`docs/slash-commands/recap.md`): one silent,
//! tools-free request asking where the conversation stands, the thread
//! title's sibling (`llm::thread_title`).
//!
//! The request and the reading of its answer are `crate::recap`'s; this is
//! the network half: the config a recap is asked with, the client built for
//! it, and the asking ([`reach_recap`], pure but for the closures it is
//! handed, and unit-tested with scripts). Nothing here outlives the request:
//! a session that is never recapped holds no client for it.

use std::time::{Duration, Instant};

use super::classifier::verdict_config;
use super::config::ModelConfig;
use super::openai::OpenAiClient;
use super::{ChatMessage, retry, side_call};
use crate::recap::{RECAP_SYSTEM_PROMPT, RecapAnswer, RecapCause, RecapRequest};
use crate::stream::{CancelToken, TokenUsage};

/// The config a recap is asked with, from the session's: its own model — the
/// one that did the work and can say what matters in it — at the
/// classifier's settings ([`verdict_config`]). No thinking mode, so the
/// model reasons at its own default: the session's could be a `max` that
/// spends minutes on sixty words, and an explicit off is one some models
/// refuse. No speed tier: nobody waits on a priority tier's seconds here.
/// Pure — unit-tested.
#[must_use]
pub fn recap_config(session: &ModelConfig) -> ModelConfig {
    verdict_config(session, None)
}

/// The client for one recap. One the user asked for is their request, as
/// `/compact` is; one written while they were away is the app's own, and
/// never billed as theirs (`docs/providers/copilot.md`).
fn recap_client(session: &ModelConfig, cause: RecapCause) -> OpenAiClient {
    let client = OpenAiClient::new(recap_config(session));
    match cause {
        RecapCause::Asked => client,
        RecapCause::Away => client.as_side_request(),
    }
}

/// Reach one recap for the request whose user message is `prompt`
/// ([`RecapRequest::prompt`]): `send` makes one request and returns the
/// reply's text with what it was billed, `sleep` waits out a backoff,
/// `elapsed` reads how long the recap has taken. Pure but for what those do.
///
/// One `[system, user]` request under [`RECAP_SYSTEM_PROMPT`], retried as
/// every side call is (`side_call::ask`). A reply with no recap in it is a
/// failure, with no repair turn: the user can ask again, and nobody is
/// waiting for the other kind.
pub fn reach_recap(
    prompt: &str,
    max_retries: u32,
    cancel: &CancelToken,
    send: impl FnMut(Vec<ChatMessage>) -> super::Result<(String, Option<TokenUsage>)>,
    sleep: impl Fn(Duration, &CancelToken),
    elapsed: impl Fn() -> Duration,
) -> RecapAnswer {
    let question = [
        ChatMessage::system(RECAP_SYSTEM_PROMPT.trim()),
        ChatMessage::user(prompt),
    ];
    match side_call::ask(&question, max_retries, cancel, send, sleep, elapsed) {
        Ok((reply, usage)) => RecapAnswer::read(&reply, usage),
        Err(error) => RecapAnswer::failed(error),
    }
}

/// Write the recap `request` asks for on the `session`'s model
/// ([`reach_recap`]): a silent streaming completion, nothing of it reaching
/// the screen until the answer. Blocking; polls `cancel` like every request.
#[must_use]
pub fn write_recap(
    session: &ModelConfig,
    request: &RecapRequest,
    max_retries: u32,
    cancel: &CancelToken,
) -> RecapAnswer {
    let client = recap_client(session, request.cause());
    let started = Instant::now();
    reach_recap(
        request.prompt(),
        max_retries,
        cancel,
        |messages| {
            client
                .stream_chat(messages, cancel, |_delta| {})
                .map(|outcome| (outcome.text.response, outcome.usage))
        },
        retry::sleep_cancellable,
        || started.elapsed(),
    )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::llm::reasoning::{ReasoningEffort, ThinkingMode};
    use crate::llm::retry::retry_backoff;
    use crate::llm::{LlmError, MessageContent, WireApi};
    use crate::recap::Recap;

    const REPLY: &str = r#"{"summary": "The parser is fixed.", "next_step": "Merge it"}"#;

    const USAGE: TokenUsage = TokenUsage {
        input: 900,
        output: 60,
        cached: 0,
        cache_write: 0,
        reasoning: 20,
    };

    fn text(message: &ChatMessage) -> &str {
        match &message.content {
            MessageContent::Text(text) => text.as_str(),
            MessageContent::Parts(_) => panic!("a text message"),
        }
    }

    /// A scripted run of [`reach_recap`]: the replies its requests get, in
    /// order, and what it asked and slept.
    #[derive(Default)]
    struct Script {
        asked: RefCell<Vec<Vec<ChatMessage>>>,
        slept: RefCell<Vec<Duration>>,
    }

    impl Script {
        fn run(
            &self,
            max_retries: u32,
            replies: Vec<crate::llm::Result<(String, Option<TokenUsage>)>>,
        ) -> RecapAnswer {
            let mut replies = replies.into_iter();
            reach_recap(
                "<conversation>\n<user>fix CI</user>\n</conversation>",
                max_retries,
                &CancelToken::new(),
                |messages| {
                    self.asked.borrow_mut().push(messages);
                    replies.next().expect("no more requests were expected")
                },
                |wait, _cancel| self.slept.borrow_mut().push(wait),
                || Duration::ZERO,
            )
        }

        fn requests(&self) -> usize {
            self.asked.borrow().len()
        }
    }

    fn busy() -> LlmError {
        LlmError::Api {
            status: 429,
            body: "Rate limited. Resets in 0s.".to_string(),
        }
    }

    #[test]
    fn a_recap_is_one_request_under_its_own_prompt() {
        let script = Script::default();
        let answer = script.run(3, vec![Ok((REPLY.to_string(), Some(USAGE)))]);
        assert_eq!(
            answer,
            RecapAnswer {
                recap: Ok(Recap {
                    summary: "The parser is fixed.".to_string(),
                    next: Some("Merge it".to_string()),
                }),
                usage: Some(USAGE),
            }
        );
        assert_eq!(script.requests(), 1);
        let asked = script.asked.borrow();
        assert_eq!(asked[0].len(), 2, "the prompt and the request");
        assert_eq!(asked[0][0].role, "system");
        assert_eq!(text(&asked[0][0]), RECAP_SYSTEM_PROMPT.trim());
        assert_eq!(asked[0][1].role, "user");
        assert_eq!(
            text(&asked[0][1]),
            "<conversation>\n<user>fix CI</user>\n</conversation>"
        );
        assert!(script.slept.borrow().is_empty());
    }

    #[test]
    fn a_reply_with_no_recap_in_it_is_a_failure_that_was_still_billed() {
        // As likely a refusal as an answer, and a model that did not write
        // one is not asked twice.
        let script = Script::default();
        let answer = script.run(
            3,
            vec![Ok(("I cannot help with that.".into(), Some(USAGE)))],
        );
        assert!(answer.recap.is_err(), "{answer:?}");
        assert_eq!(answer.usage, Some(USAGE));
        assert_eq!(script.requests(), 1);
    }

    #[test]
    fn a_busy_provider_is_asked_again_as_every_side_call_is() {
        let script = Script::default();
        let answer = script.run(3, vec![Err(busy()), Ok((REPLY.to_string(), None))]);
        assert!(answer.recap.is_ok(), "{answer:?}");
        assert_eq!(script.requests(), 2);
        assert_eq!(*script.slept.borrow(), vec![retry_backoff(1)]);
        let script = Script::default();
        let answer = script.run(0, vec![Err(busy())]);
        assert_eq!(script.requests(), 1, "a budget of none asks once");
        let error = answer.recap.expect_err("the budget ran out");
        assert!(error.contains("429"), "in the provider's words: {error}");
        assert_eq!(answer.usage, None);
    }

    #[test]
    fn a_recap_is_asked_of_the_sessions_model_at_its_default_level() {
        // The session's own mode would be wrong both ways: `max` spends
        // minutes on sixty words, and an explicit off is refused by some
        // models and answered worse by others
        // (`classifier::verdict_config`).
        for mode in [
            ThinkingMode::Off,
            ThinkingMode::Effort(ReasoningEffort::High),
        ] {
            let mut session = ModelConfig::fallback();
            session.model = "kimi-k3".to_string();
            session.thinking = Some(mode);
            session.service_tier = Some("priority".to_string());
            let cfg = recap_config(&session);
            assert_eq!(cfg.model, "kimi-k3");
            assert_eq!(cfg.thinking, None);
            assert_eq!(cfg.service_tier, None, "standard speed");
        }
        // Cloud Code spells the level in the model's id, so the id is the
        // one the session's own requests name.
        let mut session = ModelConfig::fallback();
        session.wire_api = WireApi::CloudCode;
        session.model = "gemini-3.8-flash".to_string();
        session.thinking = Some(ThinkingMode::Effort(ReasoningEffort::High));
        assert_eq!(recap_config(&session).model, "gemini-3.8-flash-high");
    }

    #[test]
    fn only_a_recap_nobody_asked_for_is_the_apps_own_request() {
        // On GitHub Copilot a round the user's text closes bills a premium
        // request (docs/providers/copilot.md): `/recap` is the user's, as
        // `/compact` is, and one written while they were away is not.
        let session = ModelConfig::fallback();
        assert!(!recap_client(&session, RecapCause::Asked).is_side_request());
        assert!(recap_client(&session, RecapCause::Away).is_side_request());
    }
}
