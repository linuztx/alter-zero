//! The prompt suggestion's model call (`docs/input/prompt-suggestion.md`):
//! one silent, tools-free request after a turn, shaped like the recap's
//! (`llm::recap`), whose config and hang-up rule it shares.
//!
//! The request and the reading of its answer are
//! `crate::prompt_suggestion`'s; this is the network half: the config a
//! suggestion is asked with, the client bound to it, and the retries
//! ([`reach_suggestion`], pure but for the closures it is handed, and
//! unit-tested with scripts).

use std::time::{Duration, Instant};

use super::classifier::request_with_retries;
use super::config::ModelConfig;
use super::openai::{OpenAiClient, StopReason, StreamOutcome};
use super::recap::{conversation_config, stream_within};
use super::{ChatMessage, retry};
use crate::prompt_suggestion::{
    PROMPT_SUGGESTION_SYSTEM_PROMPT, SuggestionAnswer, SuggestionRequest, parse_suggestion,
};
use crate::stream::CancelToken;

/// The variable naming another model on the same provider to write
/// suggestions — a cheap, fast one does well at a dozen words, and one
/// follows every turn — the way `ALTER_ZERO_THREAD_TITLE_MODEL` names one for
/// titles.
pub const PROMPT_SUGGESTION_MODEL_ENV: &str = "ALTER_ZERO_PROMPT_SUGGESTION_MODEL";

/// The most one answer may stream, what the model thinks included, before it
/// is stopped and read as it stands: far past a dozen words, and far short of
/// what a model caught in a loop writes for a request nobody made.
pub const SUGGESTION_ANSWER_MAX_BYTES: usize = 32 * 1024;

/// How long one answer may take. Whoever is still at an empty box by then has
/// thought of something themselves.
const SUGGESTION_LIMIT: Duration = Duration::from_secs(2 * 60);

/// The config a suggestion is asked with, from the session's: the one every
/// request that sends some of the conversation has (`conversation_config`),
/// with `model_override` in the session model's place when it names one.
/// Pure — unit-tested.
#[must_use]
pub fn suggestion_config(session: &ModelConfig, model_override: Option<&str>) -> ModelConfig {
    conversation_config(session, model_override)
}

/// Reach one suggestion for `request`: `send` makes one request and returns
/// the reply, `sleep` waits out a backoff, `elapsed` reads how long the
/// suggestion has taken. Pure but for what those do.
///
/// One `[system, user]` request under [`PROMPT_SUGGESTION_SYSTEM_PROMPT`],
/// asked again after a failure by the classifier's own rule
/// (`classifier::request_with_retries`). The reply is read by
/// [`parse_suggestion`]. Nobody asked for a suggestion, so nobody is
/// told why there is none: a request that failed, one that was cancelled and
/// an answer with nothing to suggest are all `None`.
pub fn reach_suggestion(
    request: &SuggestionRequest,
    max_retries: u32,
    cancel: &CancelToken,
    send: impl FnMut(Vec<ChatMessage>) -> super::Result<StreamOutcome>,
    sleep: impl Fn(Duration, &CancelToken),
    elapsed: impl Fn() -> Duration,
) -> Option<String> {
    let ask = [
        ChatMessage::system(PROMPT_SUGGESTION_SYSTEM_PROMPT.trim()),
        ChatMessage::user(request.prompt()),
    ];
    let answer =
        request_with_retries(&ask, &mut 0, max_retries, cancel, send, sleep, elapsed).ok()?;
    // An answer that was cut after its last brace is as good as any; one its
    // provider filtered or declined is none, however much of it came.
    let taken_back = matches!(
        answer.stop_reason(),
        StopReason::ContentFilter | StopReason::Refused
    );
    (!taken_back)
        .then_some(answer.text.response.as_str())
        .and_then(parse_suggestion)
}

/// The suggestion's writer bound to one provider: a tools-free client on the
/// session's own model (or the [`PROMPT_SUGGESTION_MODEL_ENV`] override), and
/// the session's retry budget. Made for one request and gone with it, as a
/// recap's is.
#[derive(Debug, Clone)]
pub struct SuggestionWriter {
    client: OpenAiClient,
    max_retries: u32,
}

impl SuggestionWriter {
    /// The writer for the backend's resolved config ([`suggestion_config`]),
    /// retrying a failed request up to `max_retries` times — the `/settings`
    /// **Error retry** row — and reading [`PROMPT_SUGGESTION_MODEL_ENV`].
    #[must_use]
    pub fn new(cfg: &ModelConfig, max_retries: u32) -> Self {
        let model = std::env::var(PROMPT_SUGGESTION_MODEL_ENV).ok();
        Self {
            // The app's own request, beside a message the user already paid
            // for: never billed as theirs (`docs/providers/copilot.md`).
            client: OpenAiClient::new(suggestion_config(cfg, model.as_deref())).as_side_request(),
            max_retries,
        }
    }

    /// Answer `request` ([`reach_suggestion`]): a silent streaming completion,
    /// nothing of it reaching the screen until the answer. Blocking; polls
    /// `cancel` like every request — and trips it on an answer that runs on,
    /// so the token is this request's alone.
    #[must_use]
    pub fn answer(&self, request: &SuggestionRequest, cancel: &CancelToken) -> SuggestionAnswer {
        let started = Instant::now();
        let mut usage = None;
        let suggestion = reach_suggestion(
            request,
            self.max_retries,
            cancel,
            |messages| {
                // A request that failed reported nothing, so the one that
                // ends the retries is the only one with something to count.
                let outcome = stream_within(&self.client, messages, cancel, &runs_on)?;
                usage = outcome.usage;
                Ok(outcome)
            },
            retry::sleep_cancellable,
            || started.elapsed(),
        );
        SuggestionAnswer {
            round: request.round(),
            suggestion,
            usage,
        }
    }
}

/// Whether an answer has had its share: of bytes, or of time.
fn runs_on(streamed: usize, elapsed: Duration) -> bool {
    streamed > SUGGESTION_ANSWER_MAX_BYTES || elapsed > SUGGESTION_LIMIT
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;
    use crate::app::{HistoryItem, Message, Role};
    use crate::llm::reasoning::{ReasoningEffort, ThinkingMode};
    use crate::llm::retry::retry_backoff;
    use crate::llm::{LlmError, MessageContent};

    /// A conversation of one answered message, asked about in round 7.
    fn request() -> SuggestionRequest {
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
        let history = [
            message(Role::User, "fix CI"),
            message(Role::Assistant, "Fixed. Shall I push it?"),
        ];
        SuggestionRequest::new(7, &history, None).expect("a request")
    }

    /// A message's text, for a message the request built from text alone.
    fn text(message: &ChatMessage) -> &str {
        match &message.content {
            MessageContent::Text(text) => text.as_str(),
            MessageContent::Parts(_) => panic!("a text message"),
        }
    }

    /// A scripted run of [`reach_suggestion`]: the replies its requests get,
    /// in order, and what it asked and slept.
    #[derive(Default)]
    struct Script {
        asked: RefCell<Vec<Vec<ChatMessage>>>,
        slept: RefCell<Vec<Duration>>,
    }

    impl Script {
        fn run(&self, replies: Vec<crate::llm::Result<StreamOutcome>>) -> Option<String> {
            let mut replies = replies.into_iter();
            reach_suggestion(
                &request(),
                3,
                &CancelToken::new(),
                |messages| {
                    self.asked.borrow_mut().push(messages);
                    replies.next().expect("no more requests were expected")
                },
                |wait, _cancel| self.slept.borrow_mut().push(wait),
                || Duration::ZERO,
            )
        }
    }

    /// A reply that ended for `reason`, as a wire names it.
    fn ended(reason: &str, reply: &str) -> crate::llm::Result<StreamOutcome> {
        let mut outcome = StreamOutcome {
            finish_reason: Some(reason.to_string()),
            ..StreamOutcome::default()
        };
        outcome.text.response = reply.to_string();
        Ok(outcome)
    }

    fn ok(reply: &str) -> crate::llm::Result<StreamOutcome> {
        ended("stop", reply)
    }

    #[test]
    fn a_suggestion_is_one_request_under_its_own_prompt() {
        let script = Script::default();
        let suggestion = script.run(vec![ok(r#"{"suggestion": "yes, push it"}"#)]);
        assert_eq!(suggestion.as_deref(), Some("yes, push it"));
        let asked = script.asked.borrow();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].len(), 2, "the prompt and the request");
        assert_eq!(asked[0][0].role, "system");
        assert_eq!(text(&asked[0][0]), PROMPT_SUGGESTION_SYSTEM_PROMPT.trim());
        assert_eq!(asked[0][1].role, "user");
        assert_eq!(text(&asked[0][1]), request().prompt());
    }

    #[test]
    fn an_answer_with_no_suggestion_is_none_and_is_not_asked_again() {
        for reply in [
            ok(r#"{"suggestion": null}"#),
            ok("I cannot help with that."),
            // One its provider took back is none, however much of it came.
            ended("content_filter", r#"{"suggestion": "push it"}"#),
            ended("refusal", r#"{"suggestion": "push it"}"#),
            ended("length", r#"{"suggestion": "pus"#),
        ] {
            let script = Script::default();
            assert_eq!(script.run(vec![reply]), None);
            assert_eq!(script.asked.borrow().len(), 1);
        }
        // One that was whole when it was cut is as good as any.
        let whole = Script::default().run(vec![ended("length", r#"{"suggestion": "push it"}"#)]);
        assert_eq!(whole.as_deref(), Some("push it"));
    }

    #[test]
    fn the_users_last_message_may_be_their_next_one_too() {
        // Whoever says "yes" to one offer after another is about to say it
        // again.
        let again = Script::default().run(vec![ok(r#"{"suggestion": "fix CI"}"#)]);
        assert_eq!(again.as_deref(), Some("fix CI"));
    }

    #[test]
    fn a_failed_request_is_asked_again_only_where_that_can_help() {
        // The title's and a recap's own rule (`request_with_retries`).
        let failed = |status| {
            Err(LlmError::Api {
                status,
                body: "no".to_string(),
            })
        };
        let script = Script::default();
        let suggestion = script.run(vec![failed(503), ok(r#"{"suggestion": "push it"}"#)]);
        assert_eq!(suggestion.as_deref(), Some("push it"));
        assert_eq!(*script.slept.borrow(), vec![retry_backoff(1)]);
        let script = Script::default();
        assert_eq!(script.run(vec![failed(401)]), None);
        assert_eq!(script.asked.borrow().len(), 1);
    }

    fn session() -> ModelConfig {
        let mut session = ModelConfig::fallback();
        session.model = "kimi-k3".to_string();
        session.thinking = Some(ThinkingMode::Effort(ReasoningEffort::High));
        session.service_tier = Some("priority".to_string());
        session
    }

    #[test]
    fn a_suggestion_is_asked_of_the_sessions_model_unless_another_is_named() {
        // At its own default level and the standard speed, as a recap is: it
        // is nobody's request to wait on.
        for named in [None, Some("  "), Some("kimi-k3")] {
            let cfg = suggestion_config(&session(), named);
            assert_eq!(cfg.model, "kimi-k3");
            assert_eq!(cfg.thinking, None);
            assert_eq!(cfg.service_tier, None);
        }
        let cfg = suggestion_config(&session(), Some(" kimi-k3-mini "));
        assert_eq!(cfg.model, "kimi-k3-mini");
        assert_eq!(cfg.thinking, None);
    }

    #[test]
    fn thinking_switched_off_stays_off_for_the_model_that_took_being_told() {
        // A model that thinks by default would think before every
        // suggestion. Whether another one takes an off is not known.
        let mut session = session();
        session.thinking = Some(ThinkingMode::Off);
        let thinking = |named| suggestion_config(&session, named).thinking;
        assert_eq!(thinking(None), Some(ThinkingMode::Off));
        assert_eq!(thinking(Some("kimi-k3")), Some(ThinkingMode::Off));
        assert_eq!(thinking(Some("kimi-k3-mini")), None);
    }

    #[test]
    fn a_suggestion_looks_nothing_up_and_is_kept_nowhere() {
        // A provider's settings go over every request of the session
        // (docs/providers/user-providers.md), a search among them.
        let mut session = session();
        let settings = json!({"enable_search": true, "store": true, "temperature": 0.2});
        session.extra_body = settings.as_object().expect("a table").clone();
        for named in [None, Some("kimi-k3-mini")] {
            let cfg = suggestion_config(&session, named);
            assert_eq!(json!(cfg.extra_body), json!({"temperature": 0.2}));
        }
    }

    #[test]
    fn a_suggestion_is_the_apps_own_request() {
        // Beside a message the user already paid for
        // (docs/providers/copilot.md).
        assert!(
            SuggestionWriter::new(&session(), 3)
                .client
                .is_side_request()
        );
    }

    #[test]
    fn an_answer_may_not_run_on() {
        let secs = Duration::from_secs;
        assert!(!runs_on(SUGGESTION_ANSWER_MAX_BYTES, secs(119)));
        assert!(runs_on(SUGGESTION_ANSWER_MAX_BYTES + 1, secs(1)));
        assert!(runs_on(10, secs(121)));
    }
}
