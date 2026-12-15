//! The thread title's model call (`docs/screen/thread-title.md`): one
//! silent, tools-free request asking for the conversation's title, shaped
//! like auto mode's classifier (`llm::classifier`) — the app's other side
//! call that must never be seen in the conversation it serves.
//!
//! The request and the reading of its answer are `crate::thread_title`'s;
//! this is the network half: the config a title is asked with, the client
//! bound to it, and the retries ([`reach_title`], pure but for the closures
//! it is handed, and unit-tested with scripts).

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use super::ChatMessage;
use super::classifier::{RETRY_WINDOW, verdict_config, worth_retrying};
use super::config::ModelConfig;
use super::openai::OpenAiClient;
use super::{LlmError, retry};
use crate::stream::CancelToken;
use crate::thread_title::{THREAD_TITLE_SYSTEM_PROMPT, TitleRequest, parse_title};
use crate::wake::{Bell, Wakes};

/// The variable naming another model on the same provider to write titles
/// — a cheap, fast one is all a few words need — the way
/// `ALTER_ZERO_CLASSIFIER_MODEL` names one for verdicts.
pub const THREAD_TITLE_MODEL_ENV: &str = "ALTER_ZERO_THREAD_TITLE_MODEL";

/// The config a title is asked with, from the session's: the classifier's
/// ([`verdict_config`]), for the classifier's reasons — no thinking mode, so
/// the model reasons at its own default rather than an explicit off, which
/// not every model accepts; the standard speed tier, since priority
/// processing bills plan usage for a few tokens; on Cloud Code the id the
/// session's own requests name; and `model_override` in the session model's
/// place when it names one. Pure — unit-tested.
#[must_use]
pub fn title_config(session: &ModelConfig, model_override: Option<&str>) -> ModelConfig {
    verdict_config(session, model_override)
}

/// Reach one title for the request whose user message is `prompt`
/// ([`TitleRequest::prompt`]): `send` makes one request and returns the
/// reply's text, `sleep` waits out a backoff, `elapsed` reads how long the
/// title has taken. Pure but for what those do.
///
/// One `[system, user]` request under [`THREAD_TITLE_SYSTEM_PROMPT`]. A
/// failure asking again can fix is retried on the turn's own backoff, up to
/// `max_retries` times and only inside the classifier's [`RETRY_WINDOW`] —
/// never a host that cannot be reached: a title is not worth waiting for the
/// network. The reply is read by [`parse_title`]; one with no title in it is
/// `Ok(None)`, with no repair turn — the next message asks again anyway.
///
/// # Errors
/// The request failed for good, or was cancelled.
pub fn reach_title(
    prompt: String,
    max_retries: u32,
    cancel: &CancelToken,
    mut send: impl FnMut(Vec<ChatMessage>) -> super::Result<String>,
    sleep: impl Fn(Duration, &CancelToken),
    elapsed: impl Fn() -> Duration,
) -> Result<Option<String>, String> {
    let ask = vec![
        ChatMessage::system(THREAD_TITLE_SYSTEM_PROMPT.trim()),
        ChatMessage::user(prompt),
    ];
    let mut retried = 0;
    loop {
        let error = match send(ask.clone()) {
            Ok(reply) => return Ok(parse_title(&reply)),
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

/// Whether the newest turn's prompt cleared its opening hooks — the
/// `SessionStart` drain and `UserPromptSubmit` (`docs/extensions/hooks.md`),
/// which run on the turn's thread before its first request. A title request
/// [`wait`](Self::wait)s on it before sending that prompt anywhere, so a
/// prompt a hook refused never leaves the machine, for a title or
/// otherwise. The default has nothing to wait for: no turn has started.
#[derive(Debug, Clone, Default)]
pub struct PromptClearance(Arc<Clearance>);

#[derive(Debug)]
struct Clearance {
    /// Empty while the hooks rule, then the turn's one final decision.
    verdict: OnceLock<bool>,
    /// Rung when the verdict lands.
    wakes: Wakes,
}

/// The turn's side of a [`PromptClearance`]: [`clear`](Self::clear) it once
/// the opening hooks let the prompt through. Dropped without that — a hook
/// refused the prompt, the turn was stopped first, or its thread ended any
/// other way — it refuses, so no path forgets to answer.
#[derive(Debug)]
pub struct ClearanceVerdict(Arc<Clearance>);

impl PromptClearance {
    /// A clearance still waiting on its turn's hooks, and the verdict that
    /// resolves it.
    #[must_use]
    pub fn pending() -> (Self, ClearanceVerdict) {
        let clearance = Arc::new(Clearance {
            verdict: OnceLock::new(),
            wakes: Wakes::default(),
        });
        (Self(Arc::clone(&clearance)), ClearanceVerdict(clearance))
    }

    /// Has this prompt already passed the opening hooks? Never waits, even
    /// if the verdict is still pending. Interrupting a goal submission
    /// needs this answer independently of the turn's cancellation token
    /// (`docs/slash-commands/goal.md`).
    #[must_use]
    pub fn is_cleared(&self) -> bool {
        self.0.verdict.get() == Some(&true)
    }

    /// Block until the prompt is cleared or refused, or `cancel` trips:
    /// whether a title may be asked for it. Sleeps on a bell of its own —
    /// rung by the verdict or the cancel — never a polling loop
    /// (`docs/performance/idle-cpu.md`).
    #[must_use]
    pub fn wait(&self, cancel: &CancelToken) -> bool {
        let bell = Bell::new();
        let waker = bell.waker();
        // Armed before the first look, so a verdict or a cancel landing in
        // between still rings the bell the wait sleeps on.
        let _verdict = self.0.wakes.arm(&waker);
        let _cancel = cancel.wake_on_cancel(&waker);
        loop {
            if cancel.is_cancelled() {
                return false;
            }
            match self.0.verdict.get() {
                Some(cleared) => return *cleared,
                None => {
                    bell.wait(None);
                }
            }
        }
    }
}

/// Cleared: with no turn started there is no prompt to wait on.
impl Default for Clearance {
    fn default() -> Self {
        Self {
            verdict: OnceLock::from(true),
            wakes: Wakes::default(),
        }
    }
}

impl ClearanceVerdict {
    /// The opening hooks let the prompt through: a title may be asked.
    pub fn clear(self) {
        self.resolve(true);
    }

    fn resolve(&self, cleared: bool) {
        if self.0.verdict.set(cleared).is_ok() {
            self.0.wakes.ring();
        }
    }
}

impl Drop for ClearanceVerdict {
    fn drop(&mut self) {
        self.resolve(false);
    }
}

/// The thread title's writer bound to one provider: a tools-free client on
/// the session's model (or the [`THREAD_TITLE_MODEL_ENV`] override) and the
/// session's retry budget. Built beside the classifier wherever a backend is
/// configured; only the main session's is ever asked.
#[derive(Debug, Clone)]
pub struct ThreadTitler {
    client: OpenAiClient,
    /// How many times a title's failed request is asked again — the
    /// backend's own budget ([`with_max_retries`](Self::with_max_retries)).
    max_retries: u32,
}

impl ThreadTitler {
    /// Build the writer for the backend's resolved config ([`title_config`]),
    /// reading [`THREAD_TITLE_MODEL_ENV`]. Boundary code (an env read), like
    /// the rest of the backend constructors.
    #[must_use]
    pub fn new(cfg: &ModelConfig) -> Self {
        let model = std::env::var(THREAD_TITLE_MODEL_ENV).ok();
        Self {
            // The app's own request, beside a message the user already paid
            // for: never billed as theirs (`docs/providers/copilot.md`).
            client: OpenAiClient::new(title_config(cfg, model.as_deref())).as_side_request(),
            max_retries: retry::MAX_RETRIES,
        }
    }

    /// Set how many times a title's failed request is asked again — the
    /// `/settings` **Error retry** knob, handed on by the backend.
    #[must_use]
    pub const fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// How many times a title's failed request is asked again.
    #[must_use]
    pub const fn max_retries(&self) -> u32 {
        self.max_retries
    }

    /// Ask for the title `request` names ([`reach_title`]): a silent
    /// streaming completion, nothing of it reaching the screen until the
    /// answer. Blocking; polls `cancel` like every request, so a newer
    /// message's request reaps it promptly.
    ///
    /// # Errors
    /// The request failed for good, or was cancelled — the title stays as
    /// it was either way.
    pub fn title(
        &self,
        request: &TitleRequest,
        cancel: &CancelToken,
    ) -> Result<Option<String>, String> {
        let started = Instant::now();
        reach_title(
            request.prompt(),
            self.max_retries,
            cancel,
            |messages| {
                self.client
                    .stream_chat(messages, cancel, |_delta| {})
                    .map(|outcome| outcome.text.response)
            },
            retry::sleep_cancellable,
            || started.elapsed(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::llm::classifier::RETRY_WINDOW;
    use crate::llm::reasoning::{ReasoningEffort, ThinkingMode};
    use crate::llm::retry::retry_backoff;
    use crate::llm::{LlmError, MessageContent};
    use crate::thread_title::THREAD_TITLE_SYSTEM_PROMPT;

    /// A message's text, for a message the request built from text alone.
    fn text(message: &ChatMessage) -> &str {
        match &message.content {
            MessageContent::Text(text) => text.as_str(),
            MessageContent::Parts(_) => panic!("a text message"),
        }
    }

    /// A scripted run of [`reach_title`]: the replies its requests get, in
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
        ) -> Result<Option<String>, String> {
            let mut replies = replies.into_iter();
            reach_title(
                "<user_messages>\n<message>fix CI</message>\n</user_messages>".to_string(),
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
    fn a_title_is_one_request_under_the_title_prompt() {
        let script = Script::default();
        let title = script
            .run(3, Duration::ZERO, vec![ok(r#"{"title": "Fix CI"}"#)])
            .expect("no failure");
        assert_eq!(title.as_deref(), Some("Fix CI"));
        assert_eq!(script.requests(), 1);
        let asked = script.asked.borrow();
        assert_eq!(asked[0].len(), 2, "the prompt and the request");
        assert_eq!(asked[0][0].role, "system");
        assert_eq!(text(&asked[0][0]), THREAD_TITLE_SYSTEM_PROMPT.trim());
        assert_eq!(asked[0][1].role, "user");
        assert_eq!(
            text(&asked[0][1]),
            "<user_messages>\n<message>fix CI</message>\n</user_messages>"
        );
        assert!(script.slept.borrow().is_empty());
    }

    #[test]
    fn a_reply_with_no_title_is_no_title_and_is_not_asked_again() {
        // Unlike a verdict, a title has no repair turn: a model that did not
        // name the conversation leaves its name as it was, and the next
        // message asks again anyway.
        let script = Script::default();
        let title = script
            .run(3, Duration::ZERO, vec![ok("I cannot help with that.")])
            .expect("no failure");
        assert_eq!(title, None);
        assert_eq!(script.requests(), 1);
    }

    #[test]
    fn a_busy_provider_is_asked_again_after_a_backoff() {
        let script = Script::default();
        let title = script
            .run(
                3,
                Duration::ZERO,
                vec![
                    Err(busy()),
                    Err(LlmError::Http("the stream ended early".to_string())),
                    ok(r#"{"title": "Fix CI"}"#),
                ],
            )
            .expect("no failure");
        assert_eq!(title.as_deref(), Some("Fix CI"));
        assert_eq!(script.requests(), 3);
        assert_eq!(
            *script.slept.borrow(),
            vec![retry_backoff(1), retry_backoff(2)]
        );
    }

    #[test]
    fn the_retries_are_bounded_by_the_sessions_budget() {
        let script = Script::default();
        let error = script
            .run(
                2,
                Duration::ZERO,
                vec![Err(busy()), Err(busy()), Err(busy())],
            )
            .expect_err("the budget ran out");
        assert!(
            error.contains("429"),
            "the last failure is reported: {error}"
        );
        assert_eq!(script.requests(), 3, "one request and two retries");
        let script = Script::default();
        assert!(script.run(0, Duration::ZERO, vec![Err(busy())]).is_err());
        assert_eq!(script.requests(), 1, "a budget of none asks once");
    }

    #[test]
    fn a_failure_asking_again_cannot_fix_is_not_retried() {
        for error in [
            LlmError::Api {
                status: 401,
                body: "bad key".to_string(),
            },
            // No connection at all: a title is not worth waiting for the
            // network the way a turn waits for it.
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
    fn a_slow_failure_is_not_asked_again() {
        let script = Script::default();
        assert!(script.run(3, RETRY_WINDOW, vec![Err(busy())]).is_err());
        assert_eq!(script.requests(), 1);
    }

    #[test]
    fn a_cancel_during_the_backoff_ends_the_title() {
        let cancel = CancelToken::new();
        let mut asked = 0;
        let outcome = reach_title(
            "<user_messages>\n<message>fix CI</message>\n</user_messages>".to_string(),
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

    // --- the prompt's clearance (docs/screen/thread-title.md *When it is asked for*)

    /// Wait on `clearance` on a thread of its own, its answer on the channel.
    fn waiting(
        clearance: &PromptClearance,
        cancel: &CancelToken,
    ) -> (std::sync::mpsc::Receiver<bool>, std::thread::JoinHandle<()>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (clearance, cancel) = (clearance.clone(), cancel.clone());
        let handle = std::thread::spawn(move || {
            let _ = tx.send(clearance.wait(&cancel));
        });
        (rx, handle)
    }

    #[test]
    fn a_title_waits_until_its_prompt_clears_the_opening_hooks() {
        let (clearance, verdict) = PromptClearance::pending();
        let snapshot = clearance.clone();
        assert!(!snapshot.is_cleared());
        let (answer, handle) = waiting(&clearance, &CancelToken::new());
        assert!(answer.try_recv().is_err(), "still waiting");
        verdict.clear();
        assert!(snapshot.is_cleared());
        assert!(answer.recv().expect("an answer"), "cleared: ask");
        handle.join().unwrap();
        assert!(clearance.wait(&CancelToken::new()), "and stays cleared");
    }

    #[test]
    fn a_prompt_the_turn_never_cleared_is_never_titled() {
        // A hook refused it, or the turn ended before its hooks ruled: the
        // verdict is dropped unresolved, which is a refusal.
        let (clearance, verdict) = PromptClearance::pending();
        let (answer, handle) = waiting(&clearance, &CancelToken::new());
        drop(verdict);
        assert!(!clearance.is_cleared());
        assert!(!answer.recv().expect("an answer"), "refused: never ask");
        handle.join().unwrap();
    }

    #[test]
    fn a_cancelled_title_stops_waiting_for_the_clearance() {
        let (clearance, _verdict) = PromptClearance::pending();
        let cancel = CancelToken::new();
        let (answer, handle) = waiting(&clearance, &cancel);
        cancel.cancel();
        assert!(!answer.recv().expect("an answer"));
        handle.join().unwrap();
    }

    #[test]
    fn an_interrupt_preserves_a_prompt_whose_hooks_already_approved_it() {
        let (clearance, verdict) = PromptClearance::pending();
        verdict.clear();
        let cancel = CancelToken::new();
        cancel.cancel();
        assert!(!clearance.wait(&cancel), "a cancelled title must not run");
        assert!(
            clearance.is_cleared(),
            "the original prompt had already passed"
        );
    }

    #[test]
    fn with_no_turn_yet_there_is_nothing_to_wait_for() {
        assert!(PromptClearance::default().is_cleared());
        assert!(PromptClearance::default().wait(&CancelToken::new()));
    }

    #[test]
    fn a_title_is_the_apps_own_request_and_never_billed_to_the_user() {
        // On GitHub Copilot a round the user's text closes bills a premium
        // request, and the title's one request closes on a user message of
        // the app's making, beside a message that already paid
        // (docs/providers/copilot.md).
        let titler = ThreadTitler::new(&ModelConfig::fallback());
        assert!(titler.client.is_side_request());
    }

    #[test]
    fn the_titler_carries_the_sessions_retry_budget() {
        let titler = ThreadTitler::new(&ModelConfig::fallback());
        assert_eq!(titler.max_retries(), retry::MAX_RETRIES);
        assert_eq!(titler.with_max_retries(0).max_retries(), 0);
    }

    #[test]
    fn a_title_is_asked_at_the_models_default_and_standard_speed() {
        // The classifier's config, for the classifier's reasons
        // (`classifier::verdict_config`): no thinking mode — the model's own
        // default, never an explicit off — and no speed tier for a few
        // tokens. The override names another model on the same provider.
        let mut session = ModelConfig::fallback();
        session.model = "kimi-k3".to_string();
        session.thinking = Some(ThinkingMode::Effort(ReasoningEffort::High));
        session.service_tier = Some("priority".to_string());
        let cfg = title_config(&session, None);
        assert_eq!(cfg.model, "kimi-k3");
        assert_eq!(cfg.thinking, None);
        assert_eq!(cfg.service_tier, None);
        assert_eq!(
            title_config(&session, Some(" kimi-mini ")).model,
            "kimi-mini"
        );
        assert_eq!(title_config(&session, Some("  ")).model, "kimi-k3");
        assert_eq!(THREAD_TITLE_MODEL_ENV, "ALTER_ZERO_THREAD_TITLE_MODEL");
    }
}
