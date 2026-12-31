//! The conversation recap's model call (`docs/slash-commands/recap.md`): one
//! silent, tools-free request beside the conversation it tells, shaped like
//! the thread title's (`llm::thread_title`).
//!
//! The request and the reading of its answer are `crate::recap`'s; this is
//! the network half: the config a recap is asked with, the client bound to
//! it, and the retries ([`reach_recap`], pure but for the closures it is
//! handed, and unit-tested with scripts).

use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use super::backend::CONTENT_FILTER_NOTICE;
use super::classifier::{request_with_retries, verdict_config};
use super::config::ModelConfig;
use super::openai::{OpenAiClient, REFUSAL_NOTICE, StopReason, StreamOutcome};
use super::reasoning::ThinkingMode;
use super::retry;
use super::usage::provider_said;
use super::{ChatMessage, LlmError};
use crate::recap::{
    NoRecap, RECAP_SYSTEM_PROMPT, Recap, RecapAnswer, RecapRequest, RecapTrigger, parse_recap,
};
use crate::stream::CancelToken;

/// Why there is no recap when a model answered without one.
pub const NO_RECAP: &str = "the model gave no recap";

/// …when its answer was cut at the provider's limit or at
/// [`RECAP_ANSWER_MAX_BYTES`].
const ANSWER_TOO_LONG: &str = "the answer ran too long";

/// …and when there was no room for one behind the conversation.
const ANSWER_FILLED_THE_WINDOW: &str = "the answer filled the model's context window";

/// The most one answer may stream, what the model thinks included, before it
/// is stopped and read as no recap: far past what sixty words take, and far
/// short of what a model caught in a loop writes — for a request that may be
/// nobody's, all of it paid for and held in memory.
pub const RECAP_ANSWER_MAX_BYTES: usize = 128 * 1024;

/// How long the answer to a recap nobody asked for may take. A slow machine
/// that runs its own model writes one well inside it; a model caught in a
/// loop there would take hours to reach the bytes above.
const RECAP_UNASKED_LIMIT: Duration = Duration::from_secs(10 * 60);

/// The config a recap is asked with, from the session's
/// (`conversation_config`). No variable names another model, as one does for
/// a title: a recap weighs the work itself, and the model that did it is the
/// one to say where it stands. Pure — unit-tested.
#[must_use]
pub fn recap_config(session: &ModelConfig) -> ModelConfig {
    conversation_config(session, None)
}

/// The config for a request beside the conversation that sends some of it: a
/// recap's, and a suggestion's (`llm::prompt_suggestion`). It is the
/// classifier's ([`verdict_config`]), for the classifier's reasons — no
/// thinking level, so the model reasons at its own default, and the standard
/// speed tier — but for two things. Thinking switched **off** stays off: left
/// unsaid, a model that thinks by default would think anyway, and the
/// session's own is known to take being told; whether one that
/// `model_override` names does is not. And what a provider's settings hold for
/// the turns alone is left out ([`leave_to_the_turns`]).
pub(super) fn conversation_config(
    session: &ModelConfig,
    model_override: Option<&str>,
) -> ModelConfig {
    let mut cfg = verdict_config(session, model_override);
    let another = model_override
        .map(str::trim)
        .is_some_and(|model| !model.is_empty() && model != session.model);
    cfg.thinking = session
        .thinking
        .filter(|mode| !another && *mode == ThinkingMode::Off);
    leave_to_the_turns(&mut cfg.extra_body);
    cfg
}

/// Take out of a provider's settings (`docs/providers/user-providers.md`),
/// which go over every request, what is for the session's turns alone:
///
/// - other words in the place of what is asked, or put before it by the
///   provider, which may keep a prompt or a whole conversation at its end;
/// - what would have the provider look something up: its own tools and its web
///   search. A recap has the whole of what it tells, and a search for it would
///   carry the conversation's words to a search engine;
/// - what would have it keep the request on its servers.
///
/// Everything else stays, for the provider may ask for it — and so does a
/// search or a store switched **off**, since an account may have one on by
/// default.
fn leave_to_the_turns(settings: &mut Map<String, Value>) {
    // What a kept request is filed under is no use without it, and OpenAI
    // turns down a request that has only the one.
    if settings.get("store").is_some_and(|store| !is_off(store)) {
        settings.remove("metadata");
    }
    settings.retain(|name, value| match name.as_str() {
        // Where each wire puts what is asked…
        "messages" | "system" | "instructions" | "input" | "contents" | "systemInstruction"
        | "system_instruction"
        // …and what has the provider say more. OpenAI also adds a request to
        // the conversation it names.
        | "prompt" | "conversation" | "conversation_id" | "previous_response_id"
        | "cachedContent" | "cached_content" => false,
        "store" | "background" => is_off(value),
        _ => !looks_things_up(name, value),
    });
    // Venice and Open WebUI keep theirs in a table, OpenRouter in a list by
    // id.
    for table in ["venice_parameters", "features"] {
        if let Some(Value::Object(table)) = settings.get_mut(table) {
            table.retain(|name, value| !looks_things_up(name, value));
        }
    }
    if let Some(Value::Array(plugins)) = settings.get_mut("plugins") {
        plugins.retain(|plugin| plugin["id"] != "web" || is_off(plugin));
    }
}

/// Whether a setting brings tools along or switches a search on, by its name:
/// each provider has its own, and they all say one of these. A setting about
/// tools counts whatever it says, for a request without any may be turned
/// down for it.
fn looks_things_up(name: &str, value: &Value) -> bool {
    let name = name.to_ascii_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let searches = says(&["search", "web_", "scraping", "linkup", "data_source"]);
    !name.starts_with("disable")
        && (says(&["tool", "function", "mcp"]) || searches && !is_off(value))
}

/// Whether a setting says no: `false`, `"off"`, or a table that does.
fn is_off(value: &Value) -> bool {
    match value {
        Value::Bool(on) => !on,
        Value::String(mode) => mode == "off",
        Value::Object(table) => ["enabled", "enable", "mode"]
            .iter()
            .any(|key| table.get(*key).is_some_and(is_off)),
        _ => false,
    }
}

/// Reach one recap for the request whose user message is `prompt`
/// ([`RecapRequest::prompt`]): `send` makes one request and returns the
/// reply's text, `sleep` waits out a backoff, `elapsed` reads how long the
/// recap has taken. Pure but for what those do. `signed_in` says that the
/// provider is an account signed in to, not a pasted key
/// ([`AuthScheme::is_subscription`](super::AuthScheme::is_subscription)).
///
/// One `[system, user]` request under [`RECAP_SYSTEM_PROMPT`], asked again
/// after a failure by the classifier's own rule
/// (`classifier::request_with_retries`). The reply is read by
/// [`parse_recap`]; one with no recap in it is a failure like any other, with
/// no repair turn — whoever wants a recap asks for another.
///
/// # Errors
/// The request failed for good, was cancelled, or was answered with no recap;
/// the message says which, in words a user can read.
pub fn reach_recap(
    prompt: String,
    signed_in: bool,
    max_retries: u32,
    cancel: &CancelToken,
    send: impl FnMut(Vec<ChatMessage>) -> super::Result<StreamOutcome>,
    sleep: impl Fn(Duration, &CancelToken),
    elapsed: impl Fn() -> Duration,
) -> Result<Recap, NoRecap> {
    let ask = [
        ChatMessage::system(RECAP_SYSTEM_PROMPT.trim()),
        ChatMessage::user(prompt),
    ];
    let answer = request_with_retries(&ask, &mut 0, max_retries, cancel, send, sleep, elapsed)
        .map_err(|error| NoRecap {
            reason: in_words(&error),
            try_again: !refused(&error, signed_in),
        })?;
    // An answer that was cut after its last brace is as good as any. One that
    // was filtered or declined is none, however much of it came: its provider
    // took it back.
    let (cut, stands) = match answer.stop_reason() {
        StopReason::Finished => (None, true),
        StopReason::OutputCap => (Some(ANSWER_TOO_LONG), true),
        StopReason::ContextWindow => (Some(ANSWER_FILLED_THE_WINDOW), true),
        StopReason::ContentFilter => (Some(CONTENT_FILTER_NOTICE), false),
        StopReason::Refused => (Some(REFUSAL_NOTICE), false),
    };
    let said = stands.then_some(answer.text.response.as_str());
    said.and_then(parse_recap).ok_or_else(|| NoRecap {
        reason: cut.unwrap_or(NO_RECAP).to_string(),
        // The same request would be cut the same way. A model that only lost
        // its way may find it the next time.
        try_again: cut.is_none(),
    })
}

/// A failed request in the one line a toast has: what the provider said, and
/// not the JSON around it, where the JSON is of a shape that is known.
/// Everything else is told as a turn would tell it, but for a web page, which
/// has nothing a line can hold.
fn in_words(error: &LlmError) -> String {
    match error {
        // A failure reported inside a reply has no status, and is all words.
        LlmError::Api { status, body } if *status != 0 => {
            let body = body.trim_start();
            if body.is_empty() || body.starts_with('<') {
                return format!("HTTP {status}");
            }
            match provider_said(body).filter(|_| body.starts_with(['{', '['])) {
                Some(said) => format!("HTTP {status}: {said}"),
                None => error.to_string(),
            }
        }
        error => error.to_string(),
    }
}

/// Whether the request was turned down for what it is — by the provider, over
/// the model, the length or a pasted key, or by the model itself — and so
/// would be again. The bearer of a sign-in is the app's own to renew: one that
/// was refused is dropped, and the next request takes another
/// (`llm::xai::advise`, `llm::meta::advise`).
fn refused(error: &LlmError, signed_in: bool) -> bool {
    match error {
        LlmError::Api {
            status: 401 | 403, ..
        } => !signed_in,
        LlmError::Api {
            status: 400..=499, ..
        } => !retry::is_retryable(error),
        // A model that declines at once does so inside a reply, which has no
        // status.
        LlmError::Api { status: 0, body } => body.starts_with(REFUSAL_NOTICE),
        _ => false,
    }
}

/// The recap's writer bound to one provider: a tools-free client on the
/// session's own model, and the session's retry budget. Made for one request
/// and gone with it, unlike the title's: a conversation has a recap now and
/// then, and nothing of it is kept in between.
#[derive(Debug, Clone)]
pub struct RecapWriter {
    client: OpenAiClient,
    /// How long one answer may take.
    pub(super) limit: Duration,
    max_retries: u32,
}

impl RecapWriter {
    /// The writer for the backend's resolved config ([`recap_config`]),
    /// retrying a failed request up to `max_retries` times — the `/settings`
    /// **Error retry** row. `trigger` says whose request it is, for a
    /// provider that bills by it (`docs/providers/copilot.md`): a `/recap`
    /// is the user's, as a `/compact` is, and one nobody asked for the app's
    /// own, beside messages that already paid. Only that one has a time limit:
    /// whoever asked sees the strip's row and has Esc.
    #[must_use]
    pub fn new(cfg: &ModelConfig, trigger: RecapTrigger, max_retries: u32) -> Self {
        let client = OpenAiClient::new(recap_config(cfg));
        let (client, limit) = match trigger {
            RecapTrigger::Command => (client, Duration::MAX),
            RecapTrigger::Away => (client.as_side_request(), RECAP_UNASKED_LIMIT),
        };
        Self {
            client,
            limit,
            max_retries,
        }
    }

    /// Answer `request` ([`reach_recap`]): a silent streaming completion,
    /// nothing of it reaching the screen until the answer. Blocking; polls
    /// `cancel` like every request — and trips it on an answer that runs on,
    /// so the token is this request's alone.
    #[must_use]
    pub fn answer(&self, request: &RecapRequest, cancel: &CancelToken) -> RecapAnswer {
        let started = Instant::now();
        let mut usage = None;
        let recap = reach_recap(
            request.prompt(),
            self.client.config().auth.is_subscription(),
            self.max_retries,
            cancel,
            |messages| {
                // A request that failed reported nothing, so the one that
                // ends the retries is the only one with something to count.
                let outcome = self.send(messages, cancel)?;
                usage = outcome.usage;
                Ok(outcome)
            },
            retry::sleep_cancellable,
            || started.elapsed(),
        );
        RecapAnswer {
            round: request.round(),
            recap,
            usage,
        }
    }

    /// Whether an answer has had its share: of bytes, or of time.
    fn runs_on(&self, streamed: usize, elapsed: Duration) -> bool {
        streamed > RECAP_ANSWER_MAX_BYTES || elapsed > self.limit
    }

    /// One request ([`stream_within`]).
    fn send(
        &self,
        messages: Vec<ChatMessage>,
        cancel: &CancelToken,
    ) -> super::Result<StreamOutcome> {
        stream_within(&self.client, messages, cancel, &|streamed, elapsed| {
            self.runs_on(streamed, elapsed)
        })
    }
}

/// One request beside the conversation, streamed in silence. An answer that
/// `runs_on` — by the bytes it has streamed and the time it has taken — is
/// hung up on through `cancel`, and is one cut at a limit: what was whole by
/// then is as good as any. The time is looked at as an answer arrives. A
/// server that sends nothing is the client's to give up on, and one that only
/// keeps the line open costs nothing to wait for. `runs_on` is a reference so
/// that whoever asks shares one compiled copy of the client's streaming.
pub(super) fn stream_within(
    client: &OpenAiClient,
    messages: Vec<ChatMessage>,
    cancel: &CancelToken,
    runs_on: &dyn Fn(usize, Duration) -> bool,
) -> super::Result<StreamOutcome> {
    let started = Instant::now();
    let (mut said, mut streamed, mut cut) = (String::new(), 0, false);
    let outcome = client.stream_chat(messages, cancel, |delta| {
        said.push_str(&delta.response);
        streamed += delta.response.len() + delta.reasoning.len();
        // Such a request offers no tools, and a model may write a call anyway.
        for call in &delta.tool_calls {
            streamed += call.name.len() + call.arguments.len();
        }
        if runs_on(streamed, started.elapsed()) {
            cut = true;
            cancel.cancel();
        }
    });
    if cut {
        let mut outcome = StreamOutcome {
            finish_reason: Some("length".to_string()),
            ..StreamOutcome::default()
        };
        outcome.text.response = said;
        return Ok(outcome);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;
    use crate::llm::MessageContent;
    use crate::llm::WireApi;
    use crate::llm::reasoning::ReasoningEffort;
    use crate::llm::retry::retry_backoff;

    const PROMPT: &str = "<conversation>\n<user>\nfix CI\n</user>\n</conversation>";

    /// A message's text, for a message the request built from text alone.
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
        signed_in: bool,
        asked: RefCell<Vec<Vec<ChatMessage>>>,
        slept: RefCell<Vec<Duration>>,
    }

    impl Script {
        fn run(&self, replies: Vec<crate::llm::Result<StreamOutcome>>) -> Result<Recap, NoRecap> {
            let mut replies = replies.into_iter();
            reach_recap(
                PROMPT.to_string(),
                self.signed_in,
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

        fn requests(&self) -> usize {
            self.asked.borrow().len()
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

    fn refused(status: u16, body: &str) -> crate::llm::Result<StreamOutcome> {
        Err(LlmError::Api {
            status,
            body: body.to_string(),
        })
    }

    /// Why there is no recap when the one reply is `reply`.
    fn without_one(reply: crate::llm::Result<StreamOutcome>) -> NoRecap {
        let script = Script::default();
        let none = script.run(vec![reply]).expect_err("no recap");
        assert_eq!(script.requests(), 1, "asked again: {none:?}");
        none
    }

    #[test]
    fn a_recap_is_one_request_under_the_recap_prompt() {
        let script = Script::default();
        let recap = script
            .run(vec![ok(
                r#"{"summary": "CI is green again.", "next_action": "Merge it."}"#,
            )])
            .expect("a recap");
        assert_eq!(recap.summary, "CI is green again.");
        assert_eq!(recap.next_action.as_deref(), Some("Merge it."));
        let asked = script.asked.borrow();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].len(), 2, "the prompt and the request");
        assert_eq!(asked[0][0].role, "system");
        assert_eq!(text(&asked[0][0]), RECAP_SYSTEM_PROMPT.trim());
        assert_eq!(asked[0][1].role, "user");
        assert_eq!(text(&asked[0][1]), PROMPT);
    }

    #[test]
    fn an_answer_with_no_recap_in_it_is_said_in_words_and_not_asked_again() {
        for reply in ["I cannot help with that.", ""] {
            let none = without_one(ok(reply));
            assert_eq!(none.reason, "the model gave no recap");
            assert_eq!(none.reason, NO_RECAP);
        }
    }

    #[test]
    fn an_answer_that_was_cut_short_says_what_cut_it() {
        let half = r#"{"summary": "CI is gre"#;
        for (reason, said) in [
            ("length", "the answer ran too long"),
            (
                "model_context_window_exceeded",
                "the answer filled the model's context window",
            ),
        ] {
            assert_eq!(without_one(ended(reason, half)).reason, said);
            // One that was whole by then is a recap like any other.
            let recap = Script::default()
                .run(vec![ended(reason, r#"{"summary": "CI is green."}"#)])
                .expect("a recap");
            assert_eq!(recap.summary, "CI is green.");
        }
    }

    #[test]
    fn an_answer_its_provider_took_back_is_no_recap() {
        // However much of it came: a turn does not end on a filtered reply
        // either (docs/llm/unfinished-replies.md).
        for answer in [
            "",
            r#"{"summary": "CI is gre"#,
            r#"{"summary": "CI is green."}"#,
        ] {
            for (reason, said) in [
                (
                    "content_filter",
                    "the provider's content filter stopped the reply",
                ),
                ("refusal", "the model declined this request"),
            ] {
                let none = without_one(ended(reason, answer));
                assert_eq!(none.reason, said, "{answer}");
                assert!(!none.try_again, "it would be taken back again: {none:?}");
            }
        }
    }

    #[test]
    fn a_refused_request_is_said_in_the_providers_own_words() {
        // It is told in a toast, which has one line: the sentence in the
        // body, never the JSON around it, nor a proxy's page.
        let said = |status, body| without_one(refused(status, body)).reason;
        assert_eq!(
            said(
                401,
                r#"{"error": {"message": "Incorrect API key provided", "param": null}}"#
            ),
            "HTTP 401: Incorrect API key provided"
        );
        assert_eq!(said(413, "<html><body>Too large</body></html>"), "HTTP 413");
        assert_eq!(said(402, ""), "HTTP 402");
        // An error reported inside the reply has no status to name.
        assert_eq!(said(0, "The provider is down"), "The provider is down");
        // What is no refusal has its own words already.
        let garbled = without_one(Err(LlmError::Decode("expected value".to_string())));
        assert_eq!(
            garbled.reason,
            "could not decode the response: expected value"
        );
    }

    #[test]
    fn a_refusal_in_a_shape_of_its_own_is_told_as_it_came() {
        let said = |status, body: &str| without_one(refused(status, body)).reason;
        // Nothing in it is known to be the sentence, and a bare status would
        // leave its reader with nothing to go on.
        let odd = r#"{"detail": [{"loc": ["body"], "msg": "field required"}]}"#;
        assert_eq!(said(422, odd), format!("HTTP 422: {odd}"));
        // One of them wraps its error in a list.
        assert_eq!(
            said(
                400,
                "[{\n  \"error\": {\"code\": 400, \"message\": \"Bad model\"}\n}]"
            ),
            "HTTP 400: Bad model"
        );
        // The app's own advice is a sentence already, and its end is what to
        // do about it.
        let advice = format!(
            "The model was loaded with less context than this takes. {} Reload it with a larger \
             one: `lms load a-model --context-length 65536`",
            "The server says so itself, at some length.".repeat(3)
        );
        assert!(advice.len() > 200);
        assert_eq!(said(400, &advice), format!("HTTP 400: {advice}"));
    }

    #[test]
    fn a_failed_request_is_asked_again_only_where_that_can_help() {
        // The title's and a verdict's own rule (`request_with_retries`).
        let script = Script::default();
        script
            .run(vec![
                refused(429, "Rate limited. Resets in 0s."),
                ok(r#"{"summary": "CI is green."}"#),
            ])
            .expect("a recap");
        assert_eq!(*script.slept.borrow(), vec![retry_backoff(1)]);
        assert_eq!(
            without_one(refused(401, "bad key")).reason,
            "HTTP 401: bad key"
        );
    }

    #[test]
    fn what_another_try_cannot_change_is_not_worth_one() {
        // Nobody is there to read why, so the timer asks once more later —
        // where the answer may come out otherwise by then.
        let no_route = LlmError::Unreachable {
            host: "api.example.com".to_string(),
            message: "no route to host".to_string(),
        };
        for reply in [
            Err(no_route),
            refused(0, "Overloaded"),
            ok("I cannot help with that."),
        ] {
            let none = without_one(reply);
            assert!(none.try_again, "{none:?}");
        }
        for reply in [
            refused(400, "unknown field"),
            refused(401, "bad key"),
            refused(402, "out of credit"),
            refused(403, "no access"),
            refused(404, "no such model"),
            ended("length", "{"),
            ended("model_context_window_exceeded", "{"),
            ended("content_filter", "{"),
            // What a model that declines at once comes back as.
            refused(0, "the model declined this request (cyber)"),
        ] {
            let none = without_one(reply);
            assert!(!none.try_again, "{none:?}");
        }
        // Still busy after every quick retry.
        for status in [429, 503] {
            let busy = (0..4).map(|_| refused(status, "busy")).collect();
            let none = Script::default().run(busy).expect_err("no recap");
            assert!(none.try_again, "{none:?}");
        }
    }

    #[test]
    fn a_refused_sign_in_is_worth_another_try() {
        // The app drops the bearer it was given and takes a new one for the
        // next request. A pasted key is the same one the next time.
        let try_again = |status| {
            let script = Script {
                signed_in: true,
                ..Script::default()
            };
            let none = script.run(vec![refused(status, "no")]);
            none.expect_err("no recap").try_again
        };
        assert!(try_again(401));
        assert!(try_again(403));
        assert!(!try_again(402));
    }

    #[test]
    fn a_recap_is_asked_of_the_sessions_model_at_its_default_and_standard_speed() {
        // Its own model, for it knows the work's language; its own default
        // level, never an explicit off, which not every model accepts; and
        // no speed tier, which bills plan usage nobody is waiting on.
        let mut session = ModelConfig::fallback();
        session.model = "kimi-k3".to_string();
        session.thinking = Some(ThinkingMode::Effort(ReasoningEffort::High));
        session.service_tier = Some("priority".to_string());
        session.persistent = Some(crate::llm::persistent::PersistentRun::default());
        let cfg = recap_config(&session);
        assert_eq!(cfg.persistent, None);
        assert_eq!(cfg.model, "kimi-k3");
        assert_eq!(cfg.thinking, None);
        assert_eq!(cfg.service_tier, None);
    }

    #[test]
    fn thinking_switched_off_for_the_session_stays_off_in_its_recap() {
        // Some models think unless they are told not to, a local one for
        // minutes (docs/providers/ollama.md), and this one takes being told:
        // the session's own turns say it.
        let mut session = ModelConfig::fallback();
        session.thinking = Some(ThinkingMode::Off);
        let cfg = recap_config(&session);
        assert_eq!(cfg.thinking, Some(ThinkingMode::Off));
        let payload = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("recap")]);
        assert_eq!(payload["reasoning"], json!({"enabled": false}));
    }

    /// What of a provider's `settings` goes along with a recap.
    fn kept(settings: serde_json::Value) -> serde_json::Value {
        let serde_json::Value::Object(settings) = settings else {
            panic!("a table")
        };
        let mut session = ModelConfig::fallback();
        session.extra_body = settings;
        serde_json::Value::Object(recap_config(&session).extra_body)
    }

    #[test]
    fn a_recap_looks_nothing_up_whatever_the_providers_settings_say() {
        // They go with every request of the session, and a search of the
        // provider's own can be switched on there
        // (docs/providers/user-providers.md): a recap would take the
        // conversation's words along to it.
        assert_eq!(
            kept(json!({
                "tools": [{"type": "web_search"}],
                "functions": [],
                "mcp_servers": [{"type": "url", "url": "https://mcp.example.com"}],
                "web_search_options": {"search_context_size": "medium"},
                "search_parameters": {"mode": "auto"},
                "enable_search": true,
                "webSearch": {"enabled": true},
                "linkup": {"depth": "standard"},
                "scraping": {"enabled": true},
                "data_sources": [{"type": "azure_search"}],
                "plugins": [{"id": "web"}, {"id": "auto-router", "allowed_models": ["a/*"]}],
                "venice_parameters": {
                    "include_venice_system_prompt": false,
                    "enable_web_search": "auto",
                    "enable_web_scraping": true,
                    "enable_x_search": true,
                },
                "features": {"web_search": true, "image_generation": false},
                // The rest is what the provider takes, or what the user wants
                // of it.
                "disable_search": true,
                "temperature": 0.2,
                "max_tokens": 2048,
                "provider": {"data_collection": "deny"},
                "metadata": {"tool": "alter-zero"},
            })),
            json!({
                "plugins": [{"id": "auto-router", "allowed_models": ["a/*"]}],
                "venice_parameters": {"include_venice_system_prompt": false},
                "features": {"image_generation": false},
                "disable_search": true,
                "temperature": 0.2,
                "max_tokens": 2048,
                "provider": {"data_collection": "deny"},
                "metadata": {"tool": "alter-zero"},
            })
        );
    }

    #[test]
    fn a_search_switched_off_stays_off_in_a_recap() {
        // An account may have one on by default, and this is what says no to
        // it.
        let off = json!({
            "plugins": [{"id": "web", "enabled": false}],
            "enable_search": false,
            "search_parameters": {"mode": "off"},
            "web_search": {"enable": false},
            "webSearch": {"enabled": false},
            "venice_parameters": {"enable_web_search": "off", "enable_web_scraping": false},
            "features": {"web_search": false},
        });
        assert_eq!(kept(off.clone()), off);
        // A setting about tools goes either way: a recap offers none, and a
        // provider may turn a request down that has the one without the other.
        assert_eq!(
            kept(json!({"tool_choice": "none", "parallel_tool_calls": false})),
            json!({})
        );
    }

    /// The body a recap's request goes out with, for a session on `wire`
    /// whose provider's settings are `settings`.
    fn body_on(wire: WireApi, settings: &serde_json::Value) -> serde_json::Value {
        use std::io::Read as _;
        let mut session = ModelConfig::fallback();
        session.wire_api = wire;
        session.extra_body = settings.as_object().expect("a table").clone();
        let ask = vec![ChatMessage::system("Recap it."), ChatMessage::user("Work.")];
        let (mut reader, _) = OpenAiClient::new(recap_config(&session))
            .request_stream(ask)
            .expect("a body");
        let mut body = String::new();
        reader.read_to_string(&mut body).expect("the whole body");
        serde_json::from_str(&body).expect("json")
    }

    #[test]
    fn no_setting_puts_other_words_in_a_recaps_place() {
        // Each wire has its own names for what is asked, and a provider's
        // settings go over them in a turn's request.
        let settings = json!({
            "messages": "another task",
            "system": "another task",
            "instructions": "another task",
            "input": "another task",
            "contents": "another task",
            "systemInstruction": "another task",
            "system_instruction": "another task",
            // What a provider keeps at its end and puts before what is asked:
            // a prompt, a conversation, the response this one follows.
            "prompt": {"id": "another task"},
            "conversation": "another task",
            "conversation_id": "another task",
            "previous_response_id": "another task",
            "cachedContent": "another task",
            "cached_content": "another task",
        });
        for wire in [
            WireApi::Chat,
            WireApi::Responses,
            WireApi::Anthropic,
            WireApi::Ollama,
            WireApi::CloudCode,
        ] {
            let body = body_on(wire, &settings).to_string();
            assert!(!body.contains("another task"), "{wire:?}: {body}");
            for said in ["Recap it.", "Work."] {
                assert!(body.contains(said), "{wire:?} lost {said:?}: {body}");
            }
        }
    }

    #[test]
    fn a_recap_is_not_left_on_the_providers_servers() {
        // Kept there for the turns of the session, it may well be wanted. A
        // recap nobody asked for has no use there.
        let on = json!({"store": true, "background": true});
        let body = body_on(WireApi::Responses, &on);
        assert_eq!(body["store"], json!(false));
        // One that runs in the background is kept to be asked after, and
        // Azure turns it down without a store.
        assert!(body.get("background").is_none(), "{body}");
        assert!(body_on(WireApi::Chat, &on).get("store").is_none());
        // An account can keep them by default, and this says no to it.
        let off = json!({"store": false});
        assert_eq!(body_on(WireApi::Chat, &off)["store"], json!(false));
        // What the kept ones are filed under goes with them: OpenAI turns
        // down a request that has it and is not to be kept.
        let filed = json!({"store": true, "metadata": {"app": "alter-zero"}});
        assert!(body_on(WireApi::Chat, &filed).get("metadata").is_none());
        // A gateway may want it for its own ends.
        let billed = json!({"metadata": {"team": "tools"}});
        assert_eq!(
            body_on(WireApi::Chat, &billed)["metadata"],
            billed["metadata"]
        );
    }

    #[test]
    fn a_recap_is_the_users_request_only_when_they_asked_for_it() {
        // `/recap` was typed, as `/compact` is. The other is the app's own
        // idea, beside messages that already paid
        // (docs/providers/copilot.md).
        let is_the_apps = |trigger| {
            RecapWriter::new(&ModelConfig::fallback(), trigger, 3)
                .client
                .is_side_request()
        };
        assert!(!is_the_apps(RecapTrigger::Command));
        assert!(is_the_apps(RecapTrigger::Away));
    }

    #[test]
    fn a_recap_nobody_asked_for_has_ten_minutes() {
        // Its user is not there to press Esc on a model that is caught in a
        // loop, and one of their own would keep the machine busy for hours.
        let minutes = |minutes: u64| Duration::from_secs(60 * minutes);
        let runs_on = |trigger, streamed, elapsed| {
            RecapWriter::new(&ModelConfig::fallback(), trigger, 3).runs_on(streamed, elapsed)
        };
        assert!(!runs_on(RecapTrigger::Away, 900, minutes(9)));
        assert!(runs_on(RecapTrigger::Away, 900, minutes(11)));
        assert!(!runs_on(RecapTrigger::Command, 900, minutes(90)));
        // Neither may write without end.
        for trigger in [RecapTrigger::Away, RecapTrigger::Command] {
            assert!(!runs_on(trigger, RECAP_ANSWER_MAX_BYTES, minutes(1)));
            assert!(runs_on(trigger, RECAP_ANSWER_MAX_BYTES + 1, minutes(1)));
        }
    }
}
