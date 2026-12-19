//! The conversation recap's model call (`docs/sessions/recap.md`): one
//! silent, tools-free request for a catch-up on the conversation, shaped
//! like the thread title's (`llm::thread_title`) — the app's own side call,
//! never seen in the conversation it serves.
//!
//! The request and the reading of its answer are `crate::recap`'s; this is
//! the network half: the config a recap is asked with, the client bound to
//! it, and the retries ([`reach_recap`], pure but for the closures it is
//! handed, and unit-tested with scripts).

use std::cell::Cell;
use std::time::{Duration, Instant};

use super::ChatMessage;
use super::classifier::{RETRY_WINDOW, verdict_config, worth_retrying};
use super::config::ModelConfig;
use super::openai::OpenAiClient;
use super::{LlmError, retry};
use crate::recap::{
    RECAP_REPLY_MAX_BYTES, RECAP_SYSTEM_PROMPT, Recap, RecapFailure, RecapRequest, parse_recap,
};
use crate::stream::CancelToken;

/// The variable naming another model on the same provider to write recaps,
/// the way `ALTER_ZERO_THREAD_TITLE_MODEL` names one for titles.
pub const RECAP_MODEL_ENV: &str = "ALTER_ZERO_RECAP_MODEL";

/// What a failed recap says when the reply ran past
/// [`RECAP_REPLY_MAX_BYTES`].
pub const REPLY_TOO_LONG: &str = "the reply ran past 16 KiB";

/// What a failed recap says when the model answered with no recap in it.
pub const NO_RECAP_IN_REPLY: &str = "the reply held no recap";

/// What a failed recap says when the provider broke off a reply it had
/// begun, reporting an error inside the stream.
pub const PROVIDER_STOPPED: &str = "the provider stopped the reply";

/// A failed request as a recap's failure. A provider's answer is named by
/// its status alone: its body — an error page, or a message echoing what it
/// was sent, a key's prefix included — goes in no toast. A refusal that
/// asking again cannot fix is lasting.
fn failure(error: &LlmError) -> RecapFailure {
    match error {
        LlmError::Api { status: 0, .. } => RecapFailure::passing(PROVIDER_STOPPED),
        LlmError::Api { status, .. } if worth_retrying(error) => {
            RecapFailure::passing(format!("HTTP {status}"))
        }
        LlmError::Api { status, .. } => RecapFailure::lasting(format!("HTTP {status}")),
        other => RecapFailure::passing(other.to_string()),
    }
}

/// The provider-config body keys a recap drops: each would change what the
/// request asks (its messages, instructions or tools) or where its answer
/// goes (stored, or chained to an earlier response). Every other key —
/// a local server's thinking switch, a provider's own parameters — stays.
pub const RECAP_DROPPED_BODY_KEYS: &[&str] = &[
    "messages",
    "input",
    "instructions",
    "system",
    "prompt",
    "contents",
    "systemInstruction",
    "tools",
    "tool_choice",
    "toolConfig",
    "functions",
    "function_call",
    "parallel_tool_calls",
    "store",
    "previous_response_id",
    "conversation",
];

/// The config a recap is asked with, from the session's: the classifier's
/// ([`verdict_config`]) — no thinking mode, the standard speed tier, the
/// session's model or `model_override` — less the provider's body keys that
/// would reshape a tools-free recap ([`RECAP_DROPPED_BODY_KEYS`]). Pure —
/// unit-tested.
#[must_use]
pub fn recap_config(session: &ModelConfig, model_override: Option<&str>) -> ModelConfig {
    let mut cfg = verdict_config(session, model_override);
    cfg.extra_body
        .retain(|key, _| !RECAP_DROPPED_BODY_KEYS.contains(&key.as_str()));
    cfg
}

/// Reach one recap for the request whose user message is `prompt`
/// ([`RecapRequest::prompt`]): `send` makes one request and returns the
/// reply's text, `sleep` waits out a backoff, `elapsed` reads how long the
/// recap has taken. Pure but for what those do.
///
/// One `[system, user]` request under [`RECAP_SYSTEM_PROMPT`], retried as a
/// title is: up to `max_retries` times, inside [`RETRY_WINDOW`], and never
/// for a host that cannot be reached. The reply is read by [`parse_recap`].
///
/// # Errors
/// The request failed for good, was cancelled, or its reply held no recap
/// ([`NO_RECAP_IN_REPLY`]); named by its status alone,
/// never the provider's body.
pub fn reach_recap(
    prompt: String,
    max_retries: u32,
    cancel: &CancelToken,
    mut send: impl FnMut(Vec<ChatMessage>) -> super::Result<String>,
    sleep: impl Fn(Duration, &CancelToken),
    elapsed: impl Fn() -> Duration,
) -> Result<Recap, RecapFailure> {
    let ask = vec![
        ChatMessage::system(RECAP_SYSTEM_PROMPT.trim()),
        ChatMessage::user(prompt),
    ];
    let mut retried = 0;
    loop {
        let error = match send(ask.clone()) {
            Ok(reply) => {
                return parse_recap(&reply).ok_or_else(|| RecapFailure::passing(NO_RECAP_IN_REPLY));
            }
            Err(error) => error,
        };
        if retried >= max_retries || !worth_retrying(&error) || elapsed() >= RETRY_WINDOW {
            return Err(failure(&error));
        }
        retried += 1;
        sleep(retry::retry_backoff(retried), cancel);
        if cancel.is_cancelled() {
            return Err(failure(&LlmError::Cancelled));
        }
    }
}

/// The recap's writer bound to one provider: a tools-free side-request
/// client on the session's model (or the [`RECAP_MODEL_ENV`] override) and
/// the session's retry budget.
#[derive(Debug, Clone)]
pub struct Recapper {
    client: OpenAiClient,
    max_retries: u32,
}

impl Recapper {
    /// Build the writer for the backend's resolved config ([`recap_config`]),
    /// reading [`RECAP_MODEL_ENV`]. Boundary code (an env read).
    #[must_use]
    pub fn new(cfg: &ModelConfig) -> Self {
        let model = std::env::var(RECAP_MODEL_ENV).ok();
        Self {
            // The app's own request: never billed as the user's
            // (`docs/providers/copilot.md`).
            client: OpenAiClient::new(recap_config(cfg, model.as_deref())).as_side_request(),
            max_retries: retry::MAX_RETRIES,
        }
    }

    /// Set how many times a recap's failed request is asked again — the
    /// `/settings` **Error retry** knob, handed on by the backend.
    #[must_use]
    pub const fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// How many times a recap's failed request is asked again.
    #[must_use]
    pub const fn max_retries(&self) -> u32 {
        self.max_retries
    }

    /// Ask for the recap `request` names ([`reach_recap`]): a silent
    /// streaming completion. Blocking; polls `cancel` like every request.
    ///
    /// A reply that runs past [`RECAP_REPLY_MAX_BYTES`] is stopped where it
    /// is — through `cancel`, the job's own token, the only way to end a
    /// stream early — and fails with [`REPLY_TOO_LONG`], never asked again.
    /// `None` when the caller cancelled: nothing is answered then.
    pub fn recap(
        &self,
        request: &RecapRequest,
        cancel: &CancelToken,
    ) -> Option<Result<Recap, RecapFailure>> {
        let started = Instant::now();
        let too_long = Cell::new(false);
        let recap = reach_recap(
            request.prompt(),
            self.max_retries,
            cancel,
            |messages| {
                let mut bytes = 0;
                self.client
                    .stream_chat(messages, cancel, |delta| {
                        bytes += delta.response.len();
                        if bytes > RECAP_REPLY_MAX_BYTES {
                            too_long.set(true);
                            cancel.cancel();
                        }
                    })
                    .map(|outcome| outcome.text.response)
            },
            retry::sleep_cancellable,
            || started.elapsed(),
        );
        if too_long.get() {
            Some(Err(RecapFailure::lasting(REPLY_TOO_LONG)))
        } else if cancel.is_cancelled() {
            None
        } else {
            Some(recap)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::llm::MessageContent;
    use crate::llm::reasoning::{ReasoningEffort, ThinkingMode};
    use crate::llm::retry::retry_backoff;
    use serde_json::json;

    const PROMPT: &str = "<conversation>\n<user>fix CI</user>\n</conversation>";
    const REPLY: &str = r#"{"summary": "CI is fixed.", "next_action": null}"#;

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
            elapsed: Duration,
            replies: Vec<crate::llm::Result<String>>,
        ) -> Result<Recap, RecapFailure> {
            let mut replies = replies.into_iter();
            reach_recap(
                PROMPT.to_string(),
                max_retries,
                &CancelToken::new(),
                |messages| {
                    self.asked.borrow_mut().push(messages);
                    replies.next().expect("no more requests were expected")
                },
                |wait, _cancel| self.slept.borrow_mut().push(wait),
                || elapsed,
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

    fn ok(reply: &str) -> crate::llm::Result<String> {
        Ok(reply.to_string())
    }

    #[test]
    fn a_recap_is_one_request_under_the_recap_prompt() {
        let script = Script::default();
        let recap = script
            .run(3, Duration::ZERO, vec![ok(REPLY)])
            .expect("a recap");
        assert_eq!(recap.summary, "CI is fixed.");
        assert_eq!(recap.next_action, None);
        let asked = script.asked.borrow();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].len(), 2, "the prompt and the request");
        assert_eq!(asked[0][0].role, "system");
        assert_eq!(text(&asked[0][0]), RECAP_SYSTEM_PROMPT.trim());
        assert_eq!(asked[0][1].role, "user");
        assert_eq!(text(&asked[0][1]), PROMPT);
        assert!(script.slept.borrow().is_empty());
    }

    #[test]
    fn a_reply_with_no_recap_fails_without_asking_again() {
        let script = Script::default();
        let error = script
            .run(3, Duration::ZERO, vec![ok("I cannot help with that.")])
            .expect_err("no recap");
        assert_eq!(error, RecapFailure::passing(NO_RECAP_IN_REPLY));
        assert_eq!(script.requests(), 1);
    }

    #[test]
    fn a_busy_provider_is_asked_again_after_a_backoff() {
        let script = Script::default();
        let recap = script
            .run(
                3,
                Duration::ZERO,
                vec![
                    Err(busy()),
                    Err(LlmError::Http("the stream ended early".to_string())),
                    ok(REPLY),
                ],
            )
            .expect("a recap");
        assert_eq!(recap.summary, "CI is fixed.");
        assert_eq!(script.requests(), 3);
        assert_eq!(
            *script.slept.borrow(),
            vec![retry_backoff(1), retry_backoff(2)]
        );
    }

    #[test]
    fn the_retries_are_bounded_by_the_budget_and_the_window() {
        let script = Script::default();
        let error = script
            .run(
                2,
                Duration::ZERO,
                vec![Err(busy()), Err(busy()), Err(busy())],
            )
            .expect_err("the budget ran out");
        assert_eq!(error, RecapFailure::passing("HTTP 429"));
        assert_eq!(script.requests(), 3, "one request and two retries");
        let script = Script::default();
        assert!(script.run(3, RETRY_WINDOW, vec![Err(busy())]).is_err());
        assert_eq!(script.requests(), 1, "too slow to ask again");
    }

    #[test]
    fn a_failure_asking_again_cannot_fix_is_not_retried() {
        for error in [
            LlmError::Api {
                status: 401,
                body: "bad key".to_string(),
            },
            LlmError::Unreachable {
                host: "example.invalid".to_string(),
                message: "dns error".to_string(),
            },
            LlmError::Cancelled,
        ] {
            let script = Script::default();
            assert!(script.run(3, Duration::ZERO, vec![Err(error)]).is_err());
            assert_eq!(script.requests(), 1);
            assert!(script.slept.borrow().is_empty());
        }
    }

    #[test]
    fn a_failure_names_its_cause_and_never_the_providers_body() {
        // A provider's error page or message can echo what it was sent; a
        // toast is no place for it. A refusal no retry can fix is lasting,
        // so the automatic recap does not ask again.
        let cases = [
            (
                LlmError::Api {
                    status: 401,
                    body: "<!DOCTYPE HTML><html>Incorrect API key sk-live-1234</html>".to_string(),
                },
                RecapFailure::lasting("HTTP 401"),
            ),
            (
                LlmError::Api {
                    status: 400,
                    body: r#"{"error": {"message": "prompt: sk-live-1234"}}"#.to_string(),
                },
                RecapFailure::lasting("HTTP 400"),
            ),
            (
                LlmError::Api {
                    status: 503,
                    body: "overloaded, request id 9f2c".to_string(),
                },
                RecapFailure::passing("HTTP 503"),
            ),
            (
                LlmError::Api {
                    status: 0,
                    body: "internal error: sk-live-1234".to_string(),
                },
                RecapFailure::passing(PROVIDER_STOPPED),
            ),
            (
                LlmError::Unreachable {
                    host: "example.invalid".to_string(),
                    message: "dns error".to_string(),
                },
                RecapFailure::passing("could not reach example.invalid: dns error"),
            ),
        ];
        for (error, expected) in cases {
            let script = Script::default();
            assert_eq!(
                script.run(0, Duration::ZERO, vec![Err(error)]),
                Err(expected)
            );
        }
    }

    #[test]
    fn a_cancel_during_the_backoff_ends_the_recap() {
        let cancel = CancelToken::new();
        let mut asked = 0;
        let outcome = reach_recap(
            PROMPT.to_string(),
            3,
            &cancel,
            |_messages| {
                asked += 1;
                Err(busy())
            },
            |_wait, cancel| cancel.cancel(),
            || Duration::ZERO,
        );
        assert!(outcome.is_err());
        assert_eq!(asked, 1, "nothing is asked after the cancel");
    }

    #[test]
    fn a_recap_is_the_apps_own_request_at_the_models_default() {
        let recapper = Recapper::new(&ModelConfig::fallback());
        assert!(recapper.client.is_side_request());
        assert_eq!(recapper.max_retries(), retry::MAX_RETRIES);
        assert_eq!(recapper.with_max_retries(0).max_retries(), 0);

        let mut session = ModelConfig::fallback();
        session.model = "kimi-k3".to_string();
        session.thinking = Some(ThinkingMode::Effort(ReasoningEffort::High));
        session.service_tier = Some("priority".to_string());
        let cfg = recap_config(&session, None);
        assert_eq!(cfg.model, "kimi-k3");
        assert_eq!(cfg.thinking, None);
        assert_eq!(cfg.service_tier, None);
        assert_eq!(
            recap_config(&session, Some(" kimi-mini ")).model,
            "kimi-mini"
        );
        assert_eq!(RECAP_MODEL_ENV, "ALTER_ZERO_RECAP_MODEL");
    }

    #[test]
    fn a_recap_keeps_the_providers_settings_but_not_what_would_change_its_question() {
        let mut session = ModelConfig::fallback();
        for (key, value) in [
            ("chat_template_kwargs", json!({"enable_thinking": false})),
            (
                "venice_parameters",
                json!({"include_venice_system_prompt": false}),
            ),
            ("tools", json!([{"type": "web_search"}])),
            ("tool_choice", json!("required")),
            ("instructions", json!("Talk like a pirate")),
            ("store", json!(true)),
            ("previous_response_id", json!("resp_1")),
            ("messages", json!([])),
            ("input", json!([])),
            ("system", json!("Talk like a pirate")),
        ] {
            session.extra_body.insert(key.to_string(), value);
        }
        let cfg = recap_config(&session, None);
        let kept: Vec<&str> = cfg.extra_body.keys().map(String::as_str).collect();
        assert_eq!(kept, ["chat_template_kwargs", "venice_parameters"]);
    }
}
