//! Fast mode on the **Messages API** (`docs/llm/fast-mode.md`): the same model
//! at up to 2.5 times the output tokens a second, for twice the price, asked
//! for with `speed: "fast"` on the request.
//!
//! ChatGPT's listing names the speed tiers a model has; Anthropic's says
//! nothing of speed, so what it leaves out is here — which models have fast
//! mode, and which of them ask for a beta — turned into the
//! [`ServiceTier`] every other part of `/fast` already speaks
//! ([`super::service_tier`]). Pure and unit-tested; the HTTP is in
//! [`super::openai`].

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::config::{ModelConfig, WireApi};
use super::service_tier::ServiceTier;
use super::tool_search;

/// The tier's id and the `speed` it puts on the request, which are one word.
const FAST: &str = "fast";

/// The `anthropic-beta` a fast request to a model still in the research
/// preview must carry. The models past it take `speed` with no beta at all.
const PREVIEW_BETA: &str = "fast-mode-2026-02-01";

/// What the tier costs, said on its palette row and in its toast.
const TERMS: &str = "Up to 2.5x speed, 2x the token price";
/// The same for a model in the preview, which refuses every account that was
/// not let in.
const PREVIEW_TERMS: &str = "Up to 2.5x speed, 2x the token price, needs access";

/// How far along fast mode is on a model that has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Available,
    Preview,
}

/// The models Anthropic's own API serves fast mode on, from the *Availability*
/// table of its fast mode page. No other lists it: Opus 5.6 has it on Google
/// Cloud alone, and Opus 4.6, 4.7 and 4.8 had it and lost it.
fn stage(model: &str) -> Option<Stage> {
    match model {
        "claude-fable-5-2" | "claude-mythos-5-2" | "claude-opus-5-5" => Some(Stage::Available),
        "claude-opus-5" => Some(Stage::Preview),
        _ => None,
    }
}

/// The speed tiers a model of the Messages API has: the one, or none.
#[must_use]
pub fn tiers(model: &str) -> Vec<ServiceTier> {
    let terms = match stage(model) {
        Some(Stage::Available) => TERMS,
        Some(Stage::Preview) => PREVIEW_TERMS,
        None => return Vec::new(),
    };
    vec![ServiceTier::new(FAST, ServiceTier::FAST_NAME, terms)]
}

/// The speed tiers `model` offers over `wire`: on the Messages one what is
/// known of it here, whatever was `listed`, cached or saved for it
/// (`docs/llm/fast-mode.md` *Detection*); on any other, what was listed.
#[must_use]
pub fn offered(wire: WireApi, model: &str, listed: Vec<ServiceTier>) -> Vec<ServiceTier> {
    match wire {
        WireApi::Anthropic => tiers(model),
        WireApi::Chat | WireApi::Responses | WireApi::Ollama | WireApi::CloudCode => listed,
    }
}

/// The stage of the fast mode a request for `cfg` asks for: `None` unless the
/// wire, the model and the selected tier all say so, so that a tier which
/// reached a config any other way costs no request.
fn requested(cfg: &ModelConfig) -> Option<Stage> {
    let selected = cfg.wire_api == WireApi::Anthropic && cfg.service_tier.as_deref() == Some(FAST);
    selected.then(|| stage(&cfg.model)).flatten()
}

/// The `speed` a request for `cfg` carries, or `None` for standard speed,
/// which is said by leaving the field out.
#[must_use]
pub fn speed(cfg: &ModelConfig) -> Option<&'static str> {
    requested(cfg).map(|_| FAST)
}

/// The `anthropic-beta` a fast request for `cfg` must name, or `None` for one
/// that needs none.
#[must_use]
pub fn beta(cfg: &ModelConfig) -> Option<&'static str> {
    (requested(cfg) == Some(Stage::Preview)).then_some(PREVIEW_BETA)
}

/// The longest `retry-after` worth sitting out to go again at fast speed: the
/// other speed's prompt cache is cold, so a request that changes over writes
/// the whole conversation into it.
const SHORT_WAIT: Duration = Duration::from_secs(10);
/// How many such waits one request sits out, as the official SDKs do.
pub const MAX_WAITS: u32 = 2;
/// The least a pause lasts. A limit is counted by the minute, so after one it
/// has refilled as far as it goes, and the fast copy of the conversation is
/// still in the five-minute cache to come back to.
const MIN_PAUSE: Duration = Duration::from_secs(60);
/// The most: whatever a `retry-after` says, fast mode is tried again in a day.
const MAX_PAUSE: Duration = Duration::from_secs(24 * 60 * 60);

/// What a failed answer's headers say of the limit behind it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Limits {
    /// How long the API asks to be left alone for (`retry-after`).
    pub retry_after: Option<Duration>,
    /// The account's fast limit on the model is **0**: it was never let in.
    pub none: bool,
}

impl Limits {
    /// Read them through `header`, which answers a header's value by its
    /// lower-case name.
    #[must_use]
    pub fn read<'a>(header: impl Fn(&str) -> Option<&'a str>) -> Self {
        let is_zero = |name| header(name).is_some_and(|value| value.trim() == "0");
        Self {
            retry_after: header("retry-after")
                .and_then(|value| value.trim().parse().ok())
                .map(Duration::from_secs),
            none: is_zero("anthropic-fast-input-tokens-limit")
                || is_zero("anthropic-fast-output-tokens-limit"),
        }
    }
}

/// Why the API refused a request its **speed** — with the `retry-after` it
/// gave, where the refusal is one that passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Past the account's fast rate or ramp limit.
    Limited(Option<Duration>),
    /// No fast capacity left.
    Overloaded(Option<Duration>),
    /// The account has no fast mode on this model.
    NoAccess,
    /// Whoever answers doesn't serve fast mode on this model.
    Unserved,
}

impl Refusal {
    /// How long to wait before going again at **fast** speed, where a wait is
    /// worth it: a rate limit that is back in a few seconds.
    #[must_use]
    pub fn wait(self) -> Option<Duration> {
        match self {
            Self::Limited(retry_after) => retry_after.filter(|wait| *wait <= SHORT_WAIT),
            Self::Overloaded(_) | Self::NoAccess | Self::Unserved => None,
        }
    }

    /// How long fast requests stop for, or `None` for good.
    fn pause(self) -> Option<Duration> {
        match self {
            Self::Limited(retry_after) | Self::Overloaded(retry_after) => {
                Some(retry_after.unwrap_or_default().clamp(MIN_PAUSE, MAX_PAUSE))
            }
            Self::NoAccess | Self::Unserved => None,
        }
    }
}

/// Read a failed **fast** request as a refusal of its speed, or `None` for a
/// failure no other speed would get past
/// (`docs/llm/fast-mode.md` *When a fast request is refused*).
#[must_use]
pub fn refusal(status: u16, body: &str, limits: Limits) -> Option<Refusal> {
    let words = tool_search::error_words(body);
    let any = |says: fn(&str) -> bool| words.iter().any(|words| says(words));
    match status {
        // A budget the account's owner set, spent: money, not speed.
        429 if body.contains("enforced_spend_limit_reached") => None,
        429 if limits.none || any(says_no_limit) => Some(Refusal::NoAccess),
        429 => Some(Refusal::Limited(limits.retry_after)),
        529 => Some(Refusal::Overloaded(limits.retry_after)),
        400 | 422 if any(blames_speed) => Some(Refusal::Unserved),
        400 | 403 | 422 => any(names_fast_mode).then_some(Refusal::NoAccess),
        _ => None,
    }
}

/// Whether an error's words say that the account's fast limit is zero, as
/// [`Limits::none`] does where nothing dropped the headers on the way.
fn says_no_limit(words: &str) -> bool {
    words.contains("limit of 0 fast mode")
}

/// Whether an error's words blame the request's own `speed`: named in
/// backticks, or as the path a bad value sits at (`speed: Input should be…`).
/// A longer path that ends in the word is a tool's own parameter.
fn blames_speed(words: &str) -> bool {
    words == "speed"
        || words.contains("`speed`")
        || words.match_indices("speed:").any(|(at, _)| {
            !words[..at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
}

/// Whether an error's words are about fast mode itself.
fn names_fast_mode(words: &str) -> bool {
    words.to_ascii_lowercase().contains("fast mode")
}

/// What the user has yet to be told of a [`Lane`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    /// Standard speed for this long, then fast again by itself.
    Paused(Refusal, Duration),
    /// Standard speed until fast mode is turned on again.
    Off(Refusal),
}

/// Whether the session's requests may go at the speed they ask for: open,
/// paused for a while, or closed.
///
/// One is shared by every client the session builds for its model — the
/// turn's, its subagents', a `/compact`'s, the next rebuild's — so one refusal
/// answers for all of them, and `/fast` turned off reaches the turn already
/// running. A `/model` switch starts a new one, a limit being its model's.
#[derive(Debug, Clone, Default)]
pub struct Lane(Arc<Mutex<LaneState>>);

#[derive(Debug, Default)]
struct LaneState {
    flow: Flow,
    news: Option<News>,
}

#[derive(Debug, Default)]
enum Flow {
    #[default]
    Open,
    PausedUntil(Instant),
    Closed,
}

impl Lane {
    fn state(&self) -> MutexGuard<'_, LaneState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a request going out at `now` may carry its tier.
    #[must_use]
    pub fn is_open(&self, now: Instant) -> bool {
        match self.state().flow {
            Flow::Open => true,
            Flow::PausedUntil(end) => now >= end,
            Flow::Closed => false,
        }
    }

    /// A fast request was refused at `now`: pause the lane, or close it. One
    /// refused during a pause can only lengthen it, and one that was still
    /// out when the lane closed changes nothing.
    pub fn refused(&self, refusal: Refusal, now: Instant) {
        let mut lane = self.state();
        if matches!(lane.flow, Flow::Closed) {
            return;
        }
        let Some(lasts) = refusal.pause() else {
            lane.flow = Flow::Closed;
            lane.news = Some(News::Off(refusal));
            return;
        };
        let until = now + lasts;
        match lane.flow {
            Flow::PausedUntil(end) if now < end => lane.flow = Flow::PausedUntil(end.max(until)),
            _ => {
                lane.flow = Flow::PausedUntil(until);
                lane.news = Some(News::Paused(refusal, lasts));
            }
        }
    }

    /// Fast mode was turned on: try it again, whatever was refused before.
    pub fn open(&self) {
        *self.state() = LaneState::default();
    }

    /// Fast mode was turned off: nothing goes fast from here on, and nothing
    /// is left to say of a pause.
    pub fn close(&self) {
        *self.state() = LaneState {
            flow: Flow::Closed,
            news: None,
        };
    }

    /// What is left at `now` of a pause, or `None` when there is none.
    #[must_use]
    pub fn paused_for(&self, now: Instant) -> Option<Duration> {
        match self.state().flow {
            Flow::PausedUntil(end) => end
                .checked_duration_since(now)
                .filter(|left| !left.is_zero()),
            Flow::Open | Flow::Closed => None,
        }
    }

    /// What the user has yet to be told, once.
    #[must_use]
    pub fn take_news(&self) -> Option<News> {
        self.state().news.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a Messages model offers a session that was told nothing of it.
    fn tiers_of(model: &str) -> Vec<ServiceTier> {
        offered(WireApi::Anthropic, model, Vec::new())
    }

    fn priority() -> ServiceTier {
        ServiceTier::new("priority", "Fast", "1.5x speed, increased usage")
    }

    /// A Messages config for `model` with `tier` selected.
    fn cfg(model: &str, tier: Option<&str>) -> ModelConfig {
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = WireApi::Anthropic;
        cfg.model = model.to_string();
        cfg.service_tier = tier.map(str::to_string);
        cfg
    }

    #[test]
    fn a_model_with_fast_mode_offers_the_one_tier() {
        for model in ["claude-fable-5-2", "claude-mythos-5-2", "claude-opus-5-5"] {
            let tiers = tiers_of(model);
            assert_eq!(tiers.len(), 1, "{model}");
            assert_eq!(tiers[0].id, "fast", "{model}");
            assert_eq!(tiers[0].command_name(), "fast", "{model}");
            assert_eq!(tiers[0].label(), "fast", "{model}");
            assert!(tiers[0].is_fast(), "{model}");
            // The palette row and the toast say what it costs.
            assert_eq!(
                tiers[0].description, "Up to 2.5x speed, 2x the token price",
                "{model}"
            );
        }
    }

    #[test]
    fn a_model_in_the_preview_says_so_where_its_tier_is_chosen() {
        let tiers = tiers_of("claude-opus-5");
        assert_eq!(tiers.len(), 1);
        assert_eq!(tiers[0].id, "fast");
        assert_eq!(
            tiers[0].description,
            "Up to 2.5x speed, 2x the token price, needs access"
        );
        // Whole on an 80-column terminal, as every row of the palette's own is.
        assert!(tiers[0].description.len() <= 53);
    }

    #[test]
    fn a_model_without_fast_mode_offers_no_tier() {
        // The newest Opus has it on Google Cloud alone, the 4.x ones had it
        // and lost it, and an id is matched whole: one that only starts like
        // a fast model's is another model.
        for model in [
            "claude-opus-5-6",
            "claude-opus-4-8",
            "claude-opus-4-6",
            "claude-fable-5-1",
            "claude-sonnet-5-6",
            "claude-haiku-5-5",
            "claude-opus-5-5-preview",
            "claude-opus",
            "",
        ] {
            assert_eq!(tiers_of(model), Vec::new(), "{model}");
        }
    }

    #[test]
    fn on_the_messages_wire_the_model_answers_whatever_was_listed_for_it() {
        // An entry saved before the app knew of the tier listed none, and
        // one saved for a model that has since lost it still lists it.
        assert_eq!(
            offered(WireApi::Anthropic, "claude-opus-5-6", vec![priority()]),
            Vec::new()
        );
        assert_eq!(
            offered(WireApi::Anthropic, "claude-opus-5-5", vec![priority()]),
            tiers_of("claude-opus-5-5")
        );
        assert_eq!(tiers_of("claude-opus-5-5").len(), 1);
    }

    #[test]
    fn on_every_other_wire_what_was_listed_is_what_is_offered() {
        for wire in [
            WireApi::Chat,
            WireApi::Responses,
            WireApi::Ollama,
            WireApi::CloudCode,
        ] {
            assert_eq!(
                offered(wire, "gpt-5.5", vec![priority()]),
                vec![priority()],
                "{wire:?}"
            );
            // A gateway that serves the model over another wire takes no
            // `speed` there.
            assert_eq!(
                offered(wire, "claude-opus-5-5", Vec::new()),
                Vec::new(),
                "{wire:?}"
            );
        }
    }

    #[test]
    fn a_request_is_fast_only_where_the_wire_the_model_and_the_tier_all_say_so() {
        assert_eq!(speed(&cfg("claude-opus-5-5", Some("fast"))), Some("fast"));
        assert_eq!(speed(&cfg("claude-opus-5", Some("fast"))), Some("fast"));
        // Standard speed is said by saying nothing.
        assert_eq!(speed(&cfg("claude-opus-5-5", None)), None);
        // A tier of another backend's, or a model without fast mode: a field
        // the API would refuse the whole request over.
        assert_eq!(speed(&cfg("claude-opus-5-5", Some("priority"))), None);
        assert_eq!(speed(&cfg("claude-opus-5-6", Some("fast"))), None);
        let mut chat = cfg("claude-opus-5-5", Some("fast"));
        chat.wire_api = WireApi::Chat;
        assert_eq!(speed(&chat), None);
    }

    #[test]
    fn only_a_fast_request_to_a_model_in_the_preview_names_the_beta() {
        assert_eq!(
            beta(&cfg("claude-opus-5", Some("fast"))),
            Some("fast-mode-2026-02-01")
        );
        assert_eq!(beta(&cfg("claude-opus-5", None)), None);
        assert_eq!(beta(&cfg("claude-opus-5-5", Some("fast"))), None);
        assert_eq!(beta(&cfg("claude-fable-5-2", Some("fast"))), None);
    }

    // --- when a fast request is refused ----------------------------------

    /// The headers of an answer, as the transport hands them over.
    fn limits(headers: &[(&str, &'static str)]) -> Limits {
        let headers = headers.to_vec();
        Limits::read(|name| {
            headers
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| *value)
        })
    }

    /// An error body of the API's.
    fn error(kind: &str, message: &str) -> String {
        serde_json::json!({
            "type": "error",
            "error": {"type": kind, "message": message},
        })
        .to_string()
    }

    const SECOND: Duration = Duration::from_secs(1);
    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn the_limit_headers_say_how_long_and_whether_there_is_any() {
        assert_eq!(limits(&[]), Limits::default());
        assert_eq!(
            limits(&[("retry-after", "7")]).retry_after,
            Some(7 * SECOND)
        );
        // A date, or anything else a proxy may put there, is no number of
        // seconds to go by.
        for value in ["Wed, 21 Oct 2026 07:28:00 GMT", "", "-1", "soon"] {
            assert_eq!(
                limits(&[("retry-after", value)]).retry_after,
                None,
                "{value:?}"
            );
        }
        for header in [
            "anthropic-fast-input-tokens-limit",
            "anthropic-fast-output-tokens-limit",
        ] {
            assert!(limits(&[(header, "0")]).none, "{header}");
            assert!(!limits(&[(header, "4000000")]).none, "{header}");
        }
        // What is left of a limit is 0 every time it is hit.
        assert!(!limits(&[("anthropic-fast-input-tokens-remaining", "0")]).none);
    }

    #[test]
    fn a_limit_and_an_overload_refuse_the_speed_for_now() {
        let limited = error(
            "rate_limit_error",
            "This request would exceed your organization's rate limit of 4000000 fast mode \
             input tokens per minute.",
        );
        assert_eq!(
            refusal(429, &limited, limits(&[("retry-after", "3")])),
            Some(Refusal::Limited(Some(3 * SECOND)))
        );
        // A ramp limit is a rate limit as far as this goes, and one that
        // names no time is one all the same.
        let ramp = r#"{"error":{"type":"rate_limit_error","message":"ramping too fast","details":{"error_code":"ramp_limit_exceeded"}}}"#;
        assert_eq!(
            refusal(429, ramp, Limits::default()),
            Some(Refusal::Limited(None))
        );
        assert_eq!(
            refusal(
                529,
                &error("overloaded_error", "Overloaded"),
                Limits::default()
            ),
            Some(Refusal::Overloaded(None))
        );
    }

    #[test]
    fn a_limit_of_zero_is_an_account_with_no_fast_mode() {
        // The live answer to an account the preview never let in: a 429 with
        // no `retry-after`, since waiting would change nothing.
        let body = error(
            "rate_limit_error",
            "This request would exceed your organization's rate limit of 0 fast mode input \
             tokens per minute (model: claude-opus-5).",
        );
        let zero = limits(&[("anthropic-fast-input-tokens-limit", "0")]);
        assert_eq!(refusal(429, &body, zero), Some(Refusal::NoAccess));
    }

    #[test]
    fn a_limit_of_zero_is_read_from_the_words_where_a_proxy_drops_the_headers() {
        // Taken for a limit that refills, it would pause fast mode and ask
        // again every minute, for an account that has none.
        let limited_to = |limit: &str| {
            let words = format!(
                "This request would exceed your organization's rate limit of {limit} fast mode \
                 output tokens per minute (model: claude-opus-5)."
            );
            refusal(429, &error("rate_limit_error", &words), Limits::default())
        };
        assert_eq!(limited_to("0"), Some(Refusal::NoAccess));
        for limit in ["10", "800,000"] {
            assert_eq!(limited_to(limit), Some(Refusal::Limited(None)), "{limit}");
        }
    }

    #[test]
    fn a_400_that_blames_the_speed_is_a_model_not_served_fast() {
        for message in [
            // The live API's three.
            "'claude-opus-4-8' does not support the `speed` parameter. This feature is only \
             available on supported models.",
            "To use the `speed` parameter with 'claude-opus-5', send the \
             `anthropic-beta: fast-mode-2026-02-01` header.",
            "speed: Input should be 'fast' or 'standard', got 'turbo'",
            // …and one repeated by a gateway in front of it.
            "BadRequestError: {\"message\":\"speed: Extra inputs are not permitted\"}",
        ] {
            assert_eq!(
                refusal(
                    400,
                    &error("invalid_request_error", message),
                    Limits::default()
                ),
                Some(Refusal::Unserved),
                "{message}"
            );
        }
        assert_eq!(
            refusal(
                422,
                r#"{"error":{"message":"Unknown parameter.","param":"speed"}}"#,
                Limits::default()
            ),
            Some(Refusal::Unserved)
        );
    }

    #[test]
    fn an_answer_about_fast_mode_itself_is_about_the_accounts_access() {
        // How the API words a refusal to an account that may not use it is
        // not written down, so any that names fast mode is read as one.
        for status in [400, 403] {
            assert_eq!(
                refusal(
                    status,
                    &error(
                        "permission_error",
                        "Fast mode is not enabled for your organization."
                    ),
                    Limits::default()
                ),
                Some(Refusal::NoAccess),
                "{status}"
            );
        }
    }

    #[test]
    fn a_failure_that_is_not_about_the_speed_is_passed_on() {
        for (status, body) in [
            // A spent budget: no speed gets past it.
            (
                429,
                r#"{"error":{"type":"rate_limit_error","message":"You have reached your limit.","details":{"error_code":"enforced_spend_limit_reached"}}}"#.to_string(),
            ),
            // The user's own request at fault, or their key.
            (400, error("invalid_request_error", "prompt is too long: 1200000 tokens")),
            (401, error("authentication_error", "invalid x-api-key")),
            (403, error("permission_error", "This key has no access to the model.")),
            // A tool that happens to take a speed.
            (
                400,
                error(
                    "invalid_request_error",
                    "tools.3.custom.input_schema.properties.speed: JSON schema is invalid",
                ),
            ),
            // The server failing at either speed, which the retries answer.
            (500, error("api_error", "Internal server error")),
            (503, "upstream connect error".to_string()),
            // An error frame in a stream already open has no status.
            (0, "Overloaded".to_string()),
        ] {
            assert_eq!(refusal(status, &body, Limits::default()), None, "{status} {body}");
        }
    }

    #[test]
    fn only_a_short_retry_after_is_worth_waiting_out() {
        // Going again at the other speed writes the whole conversation into
        // a cold cache, so a few seconds are cheaper — a minute is not, and
        // an overload names no time that means anything.
        assert_eq!(Refusal::Limited(Some(3 * SECOND)).wait(), Some(3 * SECOND));
        assert_eq!(
            Refusal::Limited(Some(10 * SECOND)).wait(),
            Some(10 * SECOND)
        );
        for refusal in [
            Refusal::Limited(Some(11 * SECOND)),
            Refusal::Limited(None),
            Refusal::Overloaded(Some(SECOND)),
            Refusal::Overloaded(None),
            Refusal::NoAccess,
            Refusal::Unserved,
        ] {
            assert_eq!(refusal.wait(), None, "{refusal:?}");
        }
    }

    // --- the lane ---------------------------------------------------------

    #[test]
    fn a_limit_pauses_the_lane_for_a_minute_and_it_opens_by_itself() {
        let (lane, now) = (Lane::default(), Instant::now());
        assert!(lane.is_open(now));
        assert_eq!(lane.paused_for(now), None);
        let refusal = Refusal::Limited(None);
        lane.refused(refusal, now);
        assert!(!lane.is_open(now));
        assert_eq!(lane.paused_for(now), Some(MINUTE));
        assert_eq!(lane.paused_for(now + 20 * SECOND), Some(40 * SECOND));
        assert!(!lane.is_open(now + 59 * SECOND));
        assert!(lane.is_open(now + MINUTE), "nothing to press");
        assert_eq!(lane.paused_for(now + MINUTE), None);
        assert_eq!(lane.take_news(), Some(News::Paused(refusal, MINUTE)));
        assert_eq!(lane.take_news(), None, "told once");
    }

    #[test]
    fn a_longer_retry_after_is_kept_to_and_a_shorter_one_is_not() {
        let now = Instant::now();
        for (asked, lasts) in [(5 * MINUTE, 5 * MINUTE), (12 * SECOND, MINUTE)] {
            let lane = Lane::default();
            lane.refused(Refusal::Overloaded(Some(asked)), now);
            assert_eq!(lane.paused_for(now), Some(lasts), "asked for {asked:?}");
        }
        // An absurd one is a pause like any other, never a panic over a time
        // the clock can't hold.
        let lane = Lane::default();
        lane.refused(Refusal::Limited(Some(Duration::MAX)), now);
        assert!(!lane.is_open(now));
    }

    #[test]
    fn every_client_of_the_session_shares_the_one_pause() {
        // A turn and its subagents hit the limit together: the first says
        // so, the rest are the same news, and the pause runs to the latest.
        let (lane, now) = (Lane::default(), Instant::now());
        let subagents = lane.clone();
        lane.refused(Refusal::Limited(Some(3 * MINUTE)), now);
        assert!(!subagents.is_open(now));
        subagents.refused(Refusal::Overloaded(None), now + SECOND);
        assert_eq!(lane.paused_for(now), Some(3 * MINUTE), "never cut short");
        subagents.refused(Refusal::Limited(Some(3 * MINUTE)), now + SECOND);
        assert_eq!(lane.paused_for(now), Some(3 * MINUTE + SECOND));
        assert_eq!(
            lane.take_news(),
            Some(News::Paused(Refusal::Limited(Some(3 * MINUTE)), 3 * MINUTE))
        );
        assert_eq!(subagents.take_news(), None);
        // A limit still there once it is over is news again.
        let later = now + 5 * MINUTE;
        lane.refused(Refusal::Limited(None), later);
        assert_eq!(
            lane.take_news(),
            Some(News::Paused(Refusal::Limited(None), MINUTE))
        );
    }

    #[test]
    fn a_refusal_for_good_closes_the_lane_until_it_is_opened() {
        for refusal in [Refusal::NoAccess, Refusal::Unserved] {
            let (lane, now) = (Lane::default(), Instant::now());
            // Even where a pause is under way.
            lane.refused(Refusal::Limited(None), now);
            lane.refused(refusal, now);
            assert!(!lane.is_open(now + 60 * MINUTE), "{refusal:?}");
            assert_eq!(lane.paused_for(now), None, "off, not paused");
            assert_eq!(lane.take_news(), Some(News::Off(refusal)));
            // A request that was already on its way changes nothing.
            lane.refused(Refusal::Limited(None), now);
            assert_eq!(lane.paused_for(now), None);
            assert_eq!(lane.take_news(), None);
            lane.open();
            assert!(lane.is_open(now), "/fast tries once more");
        }
    }

    #[test]
    fn turning_fast_mode_off_ends_a_pause_and_leaves_nothing_to_say() {
        // `/fast` during a pause: a toast about it a moment later, or a
        // `fast paused` that comes back, would be about nothing.
        let (lane, now) = (Lane::default(), Instant::now());
        lane.refused(Refusal::Limited(None), now);
        lane.close();
        assert!(!lane.is_open(now + MINUTE), "off is off");
        assert_eq!(lane.paused_for(now), None);
        assert_eq!(lane.take_news(), None);
        lane.refused(Refusal::NoAccess, now);
        assert_eq!(lane.take_news(), None, "refused after it was off already");
        // …and turning it on again starts afresh.
        lane.open();
        assert!(lane.is_open(now));
        lane.refused(Refusal::Limited(None), now);
        lane.open();
        assert!(lane.is_open(now));
        assert_eq!(lane.take_news(), None);
    }
}
