//! OpenAI-compatible streaming client.
//!
//! Talks to anything accepting the `/chat/completions` shape (OpenAI, OpenRouter,
//! Groq, Together, Sambanova, Ollama, …). The endpoint/payload builders and the
//! SSE frame parse are pure and unit-tested; [`OpenAiClient::stream_chat`] is the
//! boundary that opens the blocking request and drains it. See `docs/llm/llm.md`,
//! `docs/tools/tool-search.md` *When a wire refuses* for the request a wire
//! refused for its tool search, sent again one step down, and
//! `docs/llm/fast-mode.md` *When a fast request is refused* for the one
//! refused for its speed.

use std::borrow::Cow;
use std::io::Read;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::json;

use super::body::{BodyReader, BodySource, streamed_request};
use super::config::ModelConfig;
use super::fast_mode::{self, Lane, Limits};
use super::thinking::ThinkingSplitter;
use super::tool_search::{self, NativeLevel, NativeLevels, NativeRender, NativeWire};
use super::tools::ToolCallRequest;
use super::{ChatMessage, LlmError, Result};
use crate::stream::{CancelToken, TokenUsage, ToolCallFragment};

/// The HTTP client's per-operation deadline (see [`super::http_client`]): it
/// bounds the whole send/header exchange — connect, uploading the request
/// body, awaiting the response headers — and each individual body read. This
/// is a **stall detector**, not the cancel wake (the drain polls the
/// [`CancelToken`] on its own [`CANCEL_POLL_INTERVAL`] cadence), so it is set
/// generously: a vision request uploads megabytes of base64 `data:` URLs, and
/// a busy provider can sit far past any snappy deadline before its first
/// header or between tokens. Its predecessor — a 3 s `STREAM_OP_TIMEOUT`
/// doubling as the cancel wake — failed exactly those requests: a pasted
/// image whose upload couldn't fit 3 s spent its whole retry budget re-hitting
/// the same wall, and a slow header exchange flashed spurious
/// `retrying n/3` counters a few seconds into a normal turn.
///
/// The `/models` fetch ([`super::models::fetch_models`]) deliberately shares
/// this exact deadline: [`super::http_client`] caches one client **per
/// timeout**, so a models-only deadline built a second full client stack — its
/// own blocking-runtime thread, connection pool and TLS config — beside the
/// chat client, held for the life of the process. One timeout means one
/// client: `/model` and the chat turns ride the same pool, and the picker's
/// fetch warms the very connection the next turn reuses.
pub(crate) const NET_OP_TIMEOUT: Duration = Duration::from_secs(120);

/// How often [`drain_stream`] wakes to poll the [`CancelToken`] while the
/// transport channel is quiet — the Esc-interrupt/quit acknowledgement
/// latency, matching `retry::sleep_cancellable`'s slice.
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The base a config with none talks to: OpenAI itself.
pub(crate) const DEFAULT_API_BASE: &str = "https://api.openai.com/v1";

/// A split delta surfaced to the caller each SSE frame: the visible response
/// text and the (hidden) reasoning text, already peeled apart by the
/// [`ThinkingSplitter`], plus the tool-call pieces streamed this frame — each
/// under the slot of the call it belongs to, so the caller can count the
/// tokens the model spends *generating* a call the way reasoning is counted
/// (`docs/screen/status-indicator.md`) and preview a `write` while its content is
/// still arriving (`docs/tools/write-streaming.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Delta {
    pub response: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCallFragment>,
}

/// What one completed stream produced: the accumulated text/reasoning, the
/// tool calls the model requested (empty on a plain answer), the
/// `finish_reason` the provider reported, and the provider's real token
/// usage when its final frame carried one (`stream_options.include_usage` —
/// the backend forwards it as [`crate::stream::StreamEvent::Usage`]). The
/// backend inspects `tool_calls` to decide whether to run tools and loop
/// again (see `docs/tools/tools.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamOutcome {
    pub text: super::thinking::ChatStreamResult,
    pub tool_calls: Vec<ToolCallRequest>,
    pub finish_reason: Option<String>,
    pub usage: Option<TokenUsage>,
    /// A tool call the model was still writing when the stream stopped and
    /// the wire never delivered — its tool's wire name, empty when no frame
    /// named it. Only a wire that hands a call over whole can drop one: the
    /// Responses API (`output_item.done`) and Anthropic's
    /// (`content_block_stop`). Chat Completions keeps a cut call, truncated
    /// arguments and all (`docs/llm/unfinished-replies.md`).
    pub unfinished_call: Option<String>,
}

/// Why a stream ended, in the crate's own terms — every wire's spelling of
/// each reason folded into one, so the agent loop asks one question whatever
/// the provider called it (`docs/llm/unfinished-replies.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The model ended its reply — or the provider named no reason at all.
    Finished,
    /// The provider stopped the reply at its output-token cap before the
    /// model finished it: Chat Completions' and Ollama's `length`,
    /// Anthropic's `max_tokens`, the Responses API's `max_output_tokens`.
    OutputCap,
    /// The reply filled the model's whole context window (Anthropic's
    /// `model_context_window_exceeded`).
    ContextWindow,
    /// A content filter stopped the reply (`content_filter`, and GLM's
    /// `sensitive`).
    ContentFilter,
    /// The model declined, whatever it had said by then: Anthropic's
    /// `refusal`, and the one OpenAI sends beside a reply
    /// (`StreamOutcome::or_declined`).
    Refused,
}

/// The most of a refusal's words that is read, on either of OpenAI's wires. An
/// error shows a few hundred characters of them, and nothing sees or counts
/// the rest: a model caught in a loop would write on unseen, all of it paid
/// for and held in memory.
const REFUSAL_MAX_BYTES: usize = 4 * 1024;

/// What to tell the user when the model declined.
pub(super) const REFUSAL_NOTICE: &str = "the model declined this request";

impl StreamOutcome {
    /// This stream's end, `refusal` being what its model said as it declined,
    /// if it did: both of OpenAI's wires send that apart from the reply
    /// (`docs/llm/unfinished-replies.md` *A model that declines*). A gateway
    /// may send no words, and only end the stream for it.
    ///
    /// Those words are no reply text, which a summary, a title and a verdict
    /// are read out of. With nothing else said the request failed, and they
    /// say why. What was said before them stands, and the stream ended for
    /// it — as on Anthropic's wire, both times. A content filter that stopped
    /// it all the same stays the reason: that one fails a turn, saying so.
    ///
    /// # Errors
    /// The model declined at once.
    fn or_declined(mut self, refusal: Option<String>) -> Result<Self> {
        if refusal.is_none() && self.stop_reason() != StopReason::Refused {
            return Ok(self);
        }
        if self.text.response.trim().is_empty() && self.tool_calls.is_empty() {
            let body = match refusal.unwrap_or_default().trim() {
                "" => REFUSAL_NOTICE.to_string(),
                words => format!("{REFUSAL_NOTICE}: {words}"),
            };
            return Err(LlmError::Api { status: 0, body });
        }
        if self.stop_reason() != StopReason::ContentFilter {
            self.finish_reason = Some("refusal".to_string());
        }
        Ok(self)
    }

    /// Why this stream ended ([`StopReason`]), read off its `finish_reason`
    /// case-insensitively — a shim may pass a provider's own `MAX_TOKENS`
    /// through. An unknown or absent reason is a finish.
    #[must_use]
    pub fn stop_reason(&self) -> StopReason {
        let Some(reason) = self.finish_reason.as_deref() else {
            return StopReason::Finished;
        };
        let is = |spelling: &str| reason.eq_ignore_ascii_case(spelling);
        if ["length", "max_tokens", "max_output_tokens"]
            .into_iter()
            .any(is)
        {
            StopReason::OutputCap
        } else if is("model_context_window_exceeded") {
            StopReason::ContextWindow
        } else if is("content_filter") || is("sensitive") {
            StopReason::ContentFilter
        } else if is("refusal") {
            StopReason::Refused
        } else {
            StopReason::Finished
        }
    }
}

/// A streaming chat client bound to one [`ModelConfig`], optionally carrying the
/// tool definitions (`tools` array) offered to the model.
#[derive(Debug, Clone)]
pub struct OpenAiClient {
    cfg: ModelConfig,
    /// The Chat Completions `tools` array (empty → no tools, `tool_choice`
    /// omitted). Set via [`OpenAiClient::with_tools`].
    tools: Vec<serde_json::Value>,
    /// Every request is one the app makes on its own, beside the user's
    /// message rather than for it ([`OpenAiClient::as_side_request`]).
    side_request: bool,
    /// The tools the session defers ([`OpenAiClient::with_deferred`]): sent
    /// for the provider to load where the wire does that itself; where it
    /// doesn't, the companions among them ride whole
    /// ([`offered_tools`](Self::offered_tools)) and the rest are sent nowhere
    /// (`docs/tools/tool-search.md`).
    deferred: Arc<tool_search::Catalog>,
    /// Whether the wire, the host and the model load deferred tools
    /// themselves ([`tool_search::native_wire`]), fixed by the config.
    native_wire: Option<NativeWire>,
    /// How far down this provider's refusals have stepped native loading — a
    /// [`NativeLevel`], shared by every clone (a turn's, a fork's), so a
    /// refusal is paid once a session, not once a request.
    native_level: Arc<AtomicU8>,
    /// Where that level comes from: the session's levels, by provider and
    /// model ([`OpenAiClient::with_native_levels`]), or this client's own.
    native_levels: NativeLevels,
    /// Whether a request may go at the speed the config's tier asks for,
    /// shared by every clone ([`OpenAiClient::with_speed_lane`]).
    speed_lane: Lane,
}

impl OpenAiClient {
    #[must_use]
    pub fn new(cfg: ModelConfig) -> Self {
        let native_wire = tool_search::native_wire(&cfg);
        let native_levels = NativeLevels::default();
        Self {
            native_level: native_levels.level_for(&cfg),
            cfg,
            tools: Vec::new(),
            side_request: false,
            deferred: Arc::default(),
            native_wire,
            native_levels,
            speed_lane: Lane::default(),
        }
    }

    /// The config every request goes out with — what a side request of the
    /// session's own model is built from (`llm::recap`).
    pub(super) const fn config(&self) -> &ModelConfig {
        &self.cfg
    }

    /// Mark every request of this client as the app's own: on GitHub Copilot
    /// it carries `X-Initiator: agent` whatever message closes it, where a
    /// round the user's text closes is otherwise billed to the user. For a
    /// request asked *beside* a user message that already paid its premium
    /// request — the thread title (`docs/screen/thread-title.md`), a recap
    /// nobody asked for (`docs/slash-commands/recap.md`) and auto mode's
    /// verdicts (`docs/tools/permissions.md`).
    #[must_use]
    pub const fn as_side_request(mut self) -> Self {
        self.side_request = true;
        self
    }

    /// Whether this client's requests are the app's own
    /// ([`as_side_request`](Self::as_side_request)).
    #[cfg(test)]
    pub(crate) const fn is_side_request(&self) -> bool {
        self.side_request
    }

    /// Offer these tool definitions to the model (added to the payload as the
    /// `tools` array with `tool_choice:"auto"`). Empty leaves the request
    /// tool-free.
    #[must_use]
    pub fn with_tools(mut self, tools: Vec<serde_json::Value>) -> Self {
        self.tools = tools;
        self
    }

    /// The tools the session defers. Where the wire loads deferred tools
    /// itself, a request that offers `toolsearch` sends them for the
    /// provider to load, and the model calls them by name; on every other
    /// wire they stay behind the catalog and `toolcall`
    /// (`docs/tools/tool-search.md` *Per wire*).
    #[must_use]
    pub fn with_deferred(mut self, deferred: Arc<tool_search::Catalog>) -> Self {
        self.deferred = deferred;
        self
    }

    /// Share the session's native levels: a client built for a provider and
    /// model a refusal already stepped down starts at that step.
    #[must_use]
    pub fn with_native_levels(mut self, levels: &NativeLevels) -> Self {
        self.native_levels = levels.clone();
        self.native_level = levels.level_for(&self.cfg);
        self
    }

    /// Share the session's speed lane (`docs/llm/fast-mode.md` *When a fast
    /// request is refused*): what one client is refused, or the user turns
    /// off, holds for the next request of them all.
    #[must_use]
    pub fn with_speed_lane(mut self, lane: &Lane) -> Self {
        self.speed_lane = lane.clone();
        self
    }

    /// This client at the speed its lane allows right now: itself, or one
    /// with no tier while the lane is paused or closed.
    fn at_lane_speed(&self) -> Cow<'_, Self> {
        if self.cfg.service_tier.is_none() || self.speed_lane.is_open(Instant::now()) {
            return Cow::Borrowed(self);
        }
        let mut standard = self.clone();
        standard.cfg.service_tier = None;
        Cow::Owned(standard)
    }

    /// Load deferred tools natively (or not) whatever the host — for a
    /// stand-in provider on `localhost`.
    #[cfg(test)]
    pub(crate) fn with_native_wire(mut self, wire: Option<NativeWire>) -> Self {
        self.native_wire = wire;
        self
    }

    /// Whether a request on `model`, this client's own when `None`, loads a
    /// deferred tool itself, and on which wire: what decides whether the
    /// companions defer (`docs/tools/tool-search.md` *Built-in tools*). A
    /// model switch makes the same guess [`with_model`](Self::with_model)
    /// does.
    #[must_use]
    pub fn native_wire_for(&self, model: Option<&str>) -> Option<NativeWire> {
        let Some(model) = model else {
            return self.native_wire;
        };
        let mut cfg = self.cfg.clone();
        cfg.model = model.to_string();
        tool_search::native_wire(&cfg)
    }

    /// How far down this provider's native loading is: where its wire
    /// starts ([`NativeWire::first_level`]), or where refusals have since
    /// stepped it.
    pub(crate) fn native_level(&self) -> NativeLevel {
        NativeLevel::from(self.native_level.load(Ordering::Relaxed))
    }

    /// Whether a request on `model`, this client's own when `None`, loads the
    /// built-in companions natively: a wire that loads a tool itself, at a
    /// level no refusal has stepped below `Full`. Where it doesn't, they
    /// ride every request whole (`docs/tools/tool-search.md` *When a wire
    /// refuses*).
    pub(crate) fn loads_companions_natively(&self, model: Option<&str>) -> bool {
        if self.native_wire_for(model).is_none() {
            return false;
        }
        let level = match model {
            None => self.native_level(),
            Some(model) => {
                let mut cfg = self.cfg.clone();
                cfg.model = model.to_string();
                NativeLevel::from(self.native_levels.level_for(&cfg).load(Ordering::Relaxed))
            }
        };
        level == NativeLevel::Full
    }

    /// A request's native rendering at `level`: `None` keeps the generic way —
    /// a wire, host or model that loads nothing itself, a request offering
    /// no search (a summary's), nothing deferred, or a provider refusals
    /// stepped down to it.
    fn native_render(&self, messages: &[ChatMessage], level: NativeLevel) -> Option<NativeRender> {
        self.native_wire?;
        if !self.searches() {
            return None;
        }
        NativeRender::derive(messages, &self.deferred, level)
    }

    /// Whether this client's requests offer `toolsearch`, the only way into
    /// its catalog: a summary's request offers no tools at all.
    fn searches(&self) -> bool {
        self.offers(tool_search::TOOL_SEARCH_TOOL_NAME)
    }

    /// Whether this client's own tools include `name`.
    fn offers(&self, name: &str) -> bool {
        self.tools
            .iter()
            .any(|spec| tool_search::spec_name(spec) == Some(name))
    }

    /// The tools a request offers: the client's own, then, unless `native`
    /// loads them, the deferred companions whole — a request one step down,
    /// or a client switched to a model that loads nothing itself, still
    /// needs them callable (`docs/tools/tool-search.md` *When a wire
    /// refuses*). Only the two wires that load natively ever have one
    /// deferred.
    fn offered_tools(&self, native: Option<&NativeRender>) -> Vec<serde_json::Value> {
        let mut tools = self.tools.clone();
        if native.is_some_and(|native| native.companions_defer) || !self.searches() {
            return tools;
        }
        tools.extend(
            self.deferred
                .tools()
                .iter()
                .filter(|tool| tool_search::is_companion(&tool.name))
                .map(|tool| tool.spec.value()),
        );
        tools
    }

    /// Point this client at a different **model** on the same provider — an
    /// agent definition's `model:` (`docs/agents/subagents.md`).
    ///
    /// The thinking mode, the vision verdict, the speed tier and persistent
    /// mode are dropped with the swap: all were detected for the model being
    /// replaced, and sending a `reasoning` parameter to a model that doesn't
    /// reason — or a `service_tier` to one that lists none
    /// (`docs/llm/fast-mode.md`) — is how a provider comes to reject the whole
    /// request. Everything else — base, key, headers, provider kwargs,
    /// temperature, cache key — is the provider's and stays.
    #[must_use]
    pub fn with_model(mut self, model: &str) -> Self {
        self.cfg.model = model.to_string();
        self.cfg.thinking = None;
        self.cfg.vision = None;
        self.cfg.service_tier = None;
        self.cfg.persistent = false;
        // Native loading is the model's too, and so is a refusal of it.
        self.native_wire = tool_search::native_wire(&self.cfg);
        self.native_level = self.native_levels.level_for(&self.cfg);
        self
    }

    /// This client out of persistent mode, at the level behind it: a
    /// subagent's, since the mode is the main conversation's alone
    /// (`docs/llm/persistent-mode.md`).
    #[must_use]
    pub(super) fn without_persistent_mode(mut self) -> Self {
        self.cfg.persistent = false;
        self
    }

    /// The chat-completions endpoint (`{api_base}/chat/completions`), falling
    /// back to OpenAI when the base is empty.
    #[must_use]
    pub fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url(None))
    }

    /// The base every request is built on: the auth seam's override when it
    /// named one (a Copilot Business seat's own host), else the configured
    /// base, else OpenAI itself. Trailing slash trimmed.
    fn base_url(&self, override_base: Option<&str>) -> String {
        let base = override_base
            .filter(|b| !b.is_empty())
            .unwrap_or(&self.cfg.api_base);
        if base.is_empty() {
            DEFAULT_API_BASE.to_string()
        } else {
            base.trim_end_matches('/').to_string()
        }
    }

    /// Where this request goes — the path is the wire format's, not the
    /// provider's: Responses and Chat Completions are different endpoints on
    /// the same base (`docs/providers/chatgpt.md`).
    fn request_url(&self, override_base: Option<&str>) -> String {
        let base = self.base_url(override_base);
        match self.cfg.wire_api {
            super::WireApi::Responses => format!("{base}/responses"),
            super::WireApi::Anthropic => format!("{base}/messages"),
            super::WireApi::Ollama => format!("{base}/api/chat"),
            super::WireApi::CloudCode => format!("{base}/v1internal:streamGenerateContent?alt=sse"),
            super::WireApi::Chat => format!("{base}/chat/completions"),
        }
    }

    /// The streamed request body as a JSON tree — `chat_request` serialized
    /// whole. The **tests'** view of the request; the wire takes
    /// [`request_stream`](Self::request_stream), which never builds this tree.
    #[must_use]
    pub fn build_payload(&self, messages: &[ChatMessage]) -> serde_json::Value {
        serde_json::to_value(self.chat_request(Cow::Borrowed(messages)))
            .unwrap_or(serde_json::Value::Null)
    }

    /// The Chat Completions request: model, messages, `stream: true` (with
    /// the standard `stream_options.include_usage` asking for the final
    /// usage frame the app's token tally snaps to), the optional
    /// temperature, the prompt-caching fields (`docs/llm/prompt-caching.md` —
    /// explicit `cache_control` breakpoints for the models that need them,
    /// and the session's cache-affinity key as `prompt_cache_key` /
    /// OpenRouter's `session_id`), any provider `extra_body` (e.g.
    /// `venice_parameters`) merged in, and — for a reasoning-capable model —
    /// the active thinking mode (`docs/llm/reasoning.md`).
    ///
    /// Every field but the messages lives in one small tree; the messages
    /// ride **by reference** and are serialized in place. A `Value` of the
    /// conversation copied a pasted picture's megabytes of base64 once more
    /// per round, which is what `docs/performance/memory.md` traces the growing process
    /// to. Only an explicit-caching model takes a copy — a shallow one, its
    /// pictures shared — to carry the breakpoints.
    fn chat_request<'a>(&'a self, messages: Cow<'a, [ChatMessage]>) -> ChatRequest<'a> {
        let mut fields = serde_json::Map::new();
        fields.insert("stream".to_string(), json!(true));
        // Both shipped providers honour the standard OpenAI switch and
        // answer with a final usage frame (cache detail included). A
        // provider whose shim chokes takes it out with `drop_params`
        // (`drop_refused`, last below) — a kwarg can change it but, TOML
        // having no null, never remove it.
        fields.insert("stream_options".to_string(), json!({"include_usage": true}));
        // An explicit-caching model (anthropic/qwen via an OpenRouter-style
        // aggregator) only caches marked blocks: mark a copy of the messages
        // with the ephemeral breakpoints. Implicit-caching providers (OpenAI,
        // Venice, …) keep the untouched plain-string form — and so does a
        // keyless one: a server the user runs (LM Studio's `qwen/qwen3-8b`)
        // spells its ids the aggregator's way but bills no prompt cache for
        // a breakpoint to buy.
        let messages = if !self.cfg.auth.key_optional()
            && super::cache::needs_cache_breakpoints(&self.cfg.model)
        {
            let mut marked = messages.into_owned();
            super::cache::apply_cache_breakpoints(&mut marked);
            Cow::Owned(marked)
        } else {
            messages
        };
        if let Some(key) = self
            .cfg
            .cache_key
            .as_deref()
            .filter(|k| !k.is_empty())
            // GitHub Copilot's proxy answers a request shape it doesn't
            // recognise with `model_not_supported` — an error that blames the
            // *model* — and its own caching is server-side, so the affinity
            // key buys nothing there worth that risk. The request carries the
            // same value as `X-Request-Id` instead (`docs/providers/copilot.md`).
            .filter(|_| self.cfg.auth != super::AuthScheme::GithubCopilot)
        {
            // The per-session affinity key: the standard OpenAI
            // `prompt_cache_key` (accepted by OpenRouter and Venice alike),
            // plus OpenRouter's own `session_id` so its routing pins the
            // session to one upstream provider — a cache written on one
            // provider is unreadable from another. Venice rejects unknown
            // keys ("Unrecognized key(s)"), so `session_id` stays
            // OpenRouter-gated.
            fields.insert("prompt_cache_key".to_string(), json!(key));
            if self
                .cfg
                .api_base
                .to_ascii_lowercase()
                .contains("openrouter")
            {
                fields.insert("session_id".to_string(), json!(key));
            }
        }
        if let Some(t) = self.cfg.temperature {
            fields.insert("temperature".to_string(), json!(t));
        }
        // The selected speed tier (`docs/llm/fast-mode.md`) — OpenAI's own
        // `service_tier` parameter, which chat completions take exactly as
        // the Responses wire does. Only ever a tier the model's record
        // listed, so no provider here sees a field its shim would refuse.
        if let Some(tier) = self.cfg.service_tier.as_deref() {
            fields.insert("service_tier".to_string(), json!(tier));
        }
        if !self.tools.is_empty() {
            let mut tools = json!(self.tools);
            // xAI's grammar compiler refuses a few schema keywords outright,
            // on this wire as on `/responses`, and an MCP server's tools often
            // carry one (`docs/providers/xai.md` *The wire*). What is stripped is this
            // request's copy, never the client's own schemas.
            if super::xai::serves(&self.cfg)
                && let Some(specs) = tools.as_array_mut()
            {
                for spec in specs {
                    if let Some(parameters) = spec.pointer_mut("/function/parameters") {
                        super::xai::sanitize_schema(parameters);
                    }
                }
            }
            fields.insert("tools".to_string(), tools);
            fields.insert("tool_choice".to_string(), json!("auto"));
        }
        for (k, v) in &self.cfg.extra_body {
            fields.insert(k.clone(), v.clone());
        }
        // The thinking mode is applied *after* the extra_body merge so the
        // user's Ctrl+T choice wins over a file-configured static (the
        // footer must never claim an effort a stale `disable_thinking: true`
        // silently vetoes).
        if let Some(mode) = self.cfg.thinking {
            // GitHub Copilot's chat-completions endpoint spells the mode as a
            // top-level `reasoning_effort` string, and the `reasoning` object
            // is an unknown field there — one its proxy answers with a
            // `model_not_supported` 400 that blames the model rather than the
            // payload. So it is the shape *instead of*, never alongside
            // (`docs/providers/copilot.md`).
            if self.cfg.auth == super::AuthScheme::GithubCopilot {
                if let Some(effort) = super::reasoning::effort_label(mode) {
                    fields.insert("reasoning_effort".to_string(), json!(effort));
                }
            } else {
                // The field the provider's server reads it from: OpenRouter's
                // `reasoning` object by default, or OpenAI's own top-level
                // `reasoning_effort` where the block says so — never both,
                // one being an unknown field to a server reading the other
                // (`docs/providers/user-providers.md`).
                match self.cfg.reasoning_param {
                    super::ReasoningParam::Reasoning => {
                        if let Some(body) = super::reasoning::reasoning_body(mode) {
                            fields.insert("reasoning".to_string(), body);
                        }
                    }
                    super::ReasoningParam::ReasoningEffort => {
                        if let Some(effort) = super::reasoning::reasoning_effort_value(mode) {
                            fields.insert("reasoning_effort".to_string(), json!(effort));
                        }
                    }
                }
                // Venice ignores `reasoning.enabled` — `venice_parameters.
                // disable_thinking` is the toggle it honours. A provider
                // carrying a venice_parameters table (the Venice-family
                // marker) gets it synced to the mode, other table keys
                // preserved; providers without the table (OpenRouter) keep a
                // clean payload.
                if let Some(venice) = fields
                    .get_mut("venice_parameters")
                    .and_then(serde_json::Value::as_object_mut)
                {
                    venice.insert(
                        "disable_thinking".to_string(),
                        json!(mode == super::reasoning::ThinkingMode::Off),
                    );
                }
            }
        }
        // Last, so a field the server refuses leaves whatever put it there
        // (`docs/providers/user-providers.md`).
        self.cfg.drop_refused(&mut fields);
        ChatRequest {
            model: Cow::Borrowed(&self.cfg.model),
            messages,
            fields,
        }
    }

    /// This request's body **as a stream**, in whichever wire format the
    /// provider speaks, with the byte count the `Content-Length` header
    /// carries: a serializer thread writes the JSON into a bounded pipe of
    /// small chunks and the transport reads it out as it uploads
    /// ([`streamed_request`]). Every wire writes its request from the
    /// messages **by reference** — a picture's base64 is the session's one
    /// shared encoding, borrowed — so a body carrying a picture is never held
    /// whole and never copied: not built, not buffered, not freed behind the
    /// send, which is what keeps a turn from allocating anything
    /// picture-sized at all (`docs/performance/memory.md`). `messages` is taken by
    /// value: the round's copy of the conversation, its pictures shared,
    /// moves to that thread.
    ///
    /// # Errors
    /// A message that can't be serialized — which no [`ChatMessage`] is.
    pub fn request_stream(&self, messages: Vec<ChatMessage>) -> Result<(BodyReader, u64)> {
        let native = self.native_render(&messages, self.native_level());
        self.request_body(messages, None, native)
    }

    /// [`request_stream`](Self::request_stream) with what the credential
    /// adds to the body — the Cloud Code project a Google Antigravity sign-in
    /// bills to (`docs/providers/antigravity.md`), the one wire whose request
    /// names the account it is made on — and the tool search rendering it is
    /// sent at (`docs/tools/tool-search.md` *Per wire*), which only the
    /// Responses and Messages wires take.
    fn request_body(
        &self,
        mut messages: Vec<ChatMessage>,
        project: Option<&str>,
        native: Option<NativeRender>,
    ) -> Result<(BodyReader, u64)> {
        // Calls made through `toolcall` go as the calls they wrap once the
        // request offers it no more; a native request offers it while the
        // conversation holds one (`docs/tools/tool-search.md` *Permissions,
        // hooks and the record*).
        if native.is_none() && !self.offers(tool_search::TOOL_CALL_TOOL_NAME) {
            tool_search::unwrap_held_calls(&mut messages);
        }
        match self.cfg.wire_api {
            super::WireApi::Chat => {
                streamed_request(self.chat_request(Cow::Owned(messages)).into_owned())
            }
            super::WireApi::Responses => streamed_request(
                super::responses::RequestSource::new(
                    self.cfg.clone(),
                    self.offered_tools(native.as_ref()),
                    messages,
                )
                .with_native(native),
            ),
            super::WireApi::Anthropic => streamed_request(
                super::anthropic::RequestSource::new(
                    self.cfg.clone(),
                    self.offered_tools(native.as_ref()),
                    messages,
                )
                .with_native(native),
            ),
            super::WireApi::Ollama => streamed_request(super::ollama::RequestSource::new(
                self.cfg.clone(),
                self.tools.clone(),
                messages,
            )),
            // The thought signatures and Claude thinking the round's calls
            // must hand back are looked up here, at the boundary, so the
            // request itself stays a pure function of what it is given.
            super::WireApi::CloudCode => {
                let memos = super::cloud_code::memos_for(&messages);
                streamed_request(super::cloud_code::RequestSource::new(
                    self.cfg.clone(),
                    self.tools.clone(),
                    messages,
                    project.map(str::to_string),
                    memos,
                ))
            }
        }
    }

    /// Can a turn open on a tool call the app wrote, without the model losing
    /// its thinking over it (`docs/input/slash-skills.md` *When the name is
    /// sent alone*)?
    #[must_use]
    pub fn takes_app_calls(&self) -> bool {
        self.cfg.wire_api != super::WireApi::CloudCode
            || !super::cloud_code::opens_loops_on_thinking(&self.cfg)
    }

    /// The per-request headers GitHub Copilot needs on top of the static
    /// identity `providers.toml` carries — a no-op for every other provider.
    ///
    /// - `X-Initiator` is **billing-relevant**: GitHub charges a premium
    ///   request for a user-initiated round and nothing for the agent's own
    ///   tool round trips, so a turn that marked every round `user` would bill
    ///   the user several times over for one question. A side request
    ///   ([`as_side_request`](Self::as_side_request)) is always the agent's.
    /// - `Copilot-Vision-Request` is mandatory whenever a round carries an
    ///   image; without it the API answers `400 missing required
    ///   Copilot-Vision-Request header for vision requests`.
    /// - `X-Request-Id` is what GitHub support asks for when a request
    ///   misbehaves; the cache key doubles as one, being per-session.
    fn copilot_request_headers(
        &self,
        req: reqwest::blocking::RequestBuilder,
        messages: &[ChatMessage],
    ) -> reqwest::blocking::RequestBuilder {
        if self.cfg.auth != super::AuthScheme::GithubCopilot {
            return req;
        }
        let initiator = if self.side_request {
            "agent"
        } else {
            super::copilot::initiator(messages)
        };
        let mut req = req.header("x-initiator", initiator);
        if super::copilot::has_image(messages) {
            req = req.header("copilot-vision-request", "true");
        }
        if let Some(key) = &self.cfg.cache_key {
            req = req.header("x-request-id", key);
        }
        req
    }

    /// The per-request headers the ChatGPT backend needs beside the
    /// credential's own — a no-op for every other provider.
    ///
    /// The backend keys its prompt cache on Codex's `session_id` /
    /// `conversation_id` headers, not on the body's `prompt_cache_key`
    /// (verified live: 0 cached tokens on an identical 6.7k-token prefix
    /// without them, 6.4k with them — `docs/providers/chatgpt.md`). The per-session
    /// cache key rides both, so an agentic session's rounds land on the
    /// warm cache exactly as they do on every other provider.
    fn chatgpt_request_headers(
        &self,
        mut req: reqwest::blocking::RequestBuilder,
    ) -> reqwest::blocking::RequestBuilder {
        if self.cfg.auth != super::AuthScheme::ChatGptCodex {
            return req;
        }
        for (name, value) in super::chatgpt::session_headers(self.cfg.cache_key.as_deref()) {
            req = req.header(name, value);
        }
        // Codex's routing hint: the model on every request, and the speed
        // tier beside it when one is selected (`docs/llm/fast-mode.md`) — the
        // edge's own note of where a priority request should go.
        req = req.header(
            super::chatgpt::ROUTING_HINT_HEADER,
            super::chatgpt::routing_hint(&self.cfg.model, self.cfg.service_tier.as_deref()),
        );
        req
    }

    /// Stream a completion, invoking `on_delta` for every non-empty split delta.
    /// Polls `cancel` between SSE frames and stops promptly when it trips.
    ///
    /// A **fast** request refused for its speed is answered here, before the
    /// retry driver hears of it: it goes again at standard speed, or, over a
    /// wait of a few seconds, at the same one
    /// (`docs/llm/fast-mode.md` *When a fast request is refused*). The
    /// refusal is the whole of its answer, so nothing streamed is said twice.
    ///
    /// Returns the final accumulated split. Boundary code — real HTTP.
    ///
    /// # Errors
    /// Transport failures, non-2xx responses, and a tripped `cancel` become an
    /// [`LlmError`].
    pub fn stream_chat(
        &self,
        messages: Vec<ChatMessage>,
        cancel: &CancelToken,
        mut on_delta: impl FnMut(Delta),
    ) -> Result<StreamOutcome> {
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        let http = super::http_client(NET_OP_TIMEOUT)?;
        // What the request authenticates with, and where it goes. For every
        // ordinary provider that is the stored key and the configured base,
        // resolved with no I/O; GitHub Copilot's stored value is an OAuth
        // token, exchanged (cached) here for the bearer its API takes and the
        // account's own host — a Business seat is served from a different one
        // than the file names. See `docs/providers/copilot.md`.
        let auth = super::auth::request_auth(&self.cfg)?;
        let limits = Arc::new(Mutex::new(Limits::default()));
        let mut messages = messages;
        let mut waits = 0;
        loop {
            // Read afresh each time round, so `/fast` turned off reaches a
            // turn already running, at its next request.
            let client = self.at_lane_speed();
            // Kept to be sent again, a shallow copy, while the speed is there
            // to be refused.
            let kept = fast_mode::speed(&client.cfg).map(|_| messages.clone());
            let error = match client.stream_at_speed(
                &http,
                &auth,
                messages,
                cancel,
                &mut on_delta,
                &limits,
            ) {
                Ok(outcome) => return Ok(outcome),
                Err(error) => error,
            };
            let refusal = match &error {
                LlmError::Api { status, body } => {
                    let limits = *limits.lock().unwrap_or_else(PoisonError::into_inner);
                    fast_mode::refusal(*status, body, limits)
                }
                _ => None,
            };
            let (Some(refusal), Some(kept)) = (refusal, kept) else {
                return Err(self.explain(error));
            };
            match refusal.wait().filter(|_| waits < fast_mode::MAX_WAITS) {
                Some(wait) => {
                    waits += 1;
                    super::retry::sleep_cancellable(wait, cancel);
                }
                None => self.speed_lane.refused(refusal, Instant::now()),
            }
            if cancel.is_cancelled() {
                return Err(LlmError::Cancelled);
            }
            messages = kept;
        }
    }

    /// Stream the completion at this client's own speed. A failure comes back
    /// in the provider's words, `limits` holding what its headers said.
    fn stream_at_speed(
        &self,
        http: &reqwest::blocking::Client,
        auth: &super::auth::RequestAuth,
        messages: Vec<ChatMessage>,
        cancel: &CancelToken,
        mut on_delta: impl FnMut(Delta),
        limits: &Arc<Mutex<Limits>>,
    ) -> Result<StreamOutcome> {
        let url = self.request_url(auth.base.as_deref());
        // A request a wire refuses for its tool search goes again at once, one
        // step down, and every later request of the provider starts there
        // (`docs/tools/tool-search.md` *When a wire refuses*). The messages
        // are kept for it — a shallow copy, the text and pictures shared —
        // only while a step is left to take.
        let mut level = self.native_level();
        let mut native = self.native_render(&messages, level);
        let mut messages = messages;
        loop {
            let kept = native.as_ref().map(|_| messages.clone());
            let loaded_companions = native.as_ref().is_some_and(NativeRender::loads_companions);
            let req = self.request_builder(http, &url, auth, &messages);
            // The body streams out of a serializer thread as the transport
            // uploads it — never held whole (`docs/performance/memory.md`).
            let (body, len) = self.request_body(messages, auth.project.as_deref(), native)?;
            let req = req.body(reqwest::blocking::Body::sized(body, len));
            // Where a failed send is checked against the host
            // (`docs/llm/offline.md`): this same client, so the probe goes
            // the way the request went.
            let reach = Reachability::new(http.clone(), &url);

            // All blocking network I/O — the send/header exchange and every
            // body read — runs on a detached transport thread feeding this
            // channel, so the drain below can poll `cancel` every
            // CANCEL_POLL_INTERVAL no matter how long the network blocks (a
            // megabyte image upload, a provider sitting on the headers, a
            // mid-stream stall). On cancel the receiver drops; the transport
            // exits at its next channel send — or when its current network
            // operation hits NET_OP_TIMEOUT on a silent socket — detached and
            // bounded, never joined (the loop's detach-don't-join discipline,
            // docs/input/interrupt.md).
            let (tx, rx) = std::sync::mpsc::channel();
            let limits = Arc::clone(limits);
            std::thread::spawn(move || run_transport(req, &tx, &reach, &limits));
            let outcome = match self.cfg.wire_api {
                super::WireApi::Responses => drain_responses(&rx, cancel, &mut on_delta),
                super::WireApi::Anthropic => drain_anthropic(&rx, cancel, &mut on_delta),
                super::WireApi::Ollama => drain_ollama(&rx, cancel, &mut on_delta),
                super::WireApi::CloudCode => {
                    drain_cloud_code(&rx, cancel, &mut on_delta, &self.cfg.model)
                }
                super::WireApi::Chat => drain_stream(&rx, cancel, &mut on_delta),
            };
            match (outcome, kept) {
                (Err(LlmError::Api { status, body }), Some(kept))
                    if self.native_wire.is_some_and(|wire| {
                        tool_search::is_native_refusal(wire, status, &body)
                    }) =>
                {
                    let down = level.after_refusal(loaded_companions);
                    self.native_level.fetch_max(down.into(), Ordering::Relaxed);
                    level = self.native_level();
                    native = self.native_render(&kept, level);
                    messages = kept;
                }
                (outcome, _) => return outcome,
            }
        }
    }

    /// One request's headers, every attempt's alike: the stream it accepts,
    /// the credential, the provider's static and per-request headers.
    fn request_builder(
        &self,
        client: &reqwest::blocking::Client,
        url: &str,
        auth: &super::auth::RequestAuth,
        messages: &[ChatMessage],
    ) -> reqwest::blocking::RequestBuilder {
        // Ollama streams NDJSON rather than SSE; the header names which.
        let accept = match self.cfg.wire_api {
            super::WireApi::Ollama => "application/x-ndjson",
            _ => "text/event-stream",
        };
        let mut req = client
            .post(url)
            .header("accept", accept)
            .header("content-type", "application/json");
        if let Some(key) = &auth.bearer {
            req = req.bearer_auth(key);
        }
        for (k, v) in &self.cfg.extra_headers {
            req = req.header(k, v);
        }
        // The credential's own identity — the account a ChatGPT request is
        // made on behalf of, and the client identity that account expects.
        for (k, v) in &auth.headers {
            req = req.header(k, v);
        }
        req = self.copilot_request_headers(req, messages);
        req = self.chatgpt_request_headers(req);
        // A fast request to a model whose fast mode is still a preview names
        // the beta, on a line of its own: the API reads them all, so the
        // sign-in's and the user's stand (`docs/llm/fast-mode.md`).
        match fast_mode::beta(&self.cfg) {
            Some(beta) => req.header("anthropic-beta", beta),
            None => req,
        }
    }

    /// Rewrite a failure the provider explains badly. The subscriptions have
    /// such a mapping — Copilot's wire bodies name a `code` and nothing a user
    /// can act on (and the commonest of them, `model_not_supported`, is not
    /// even about the request being malformed), and a ChatGPT 401 means a
    /// sign-in to redo rather than a request to fix. A pasted Anthropic or
    /// Cline key shares its sign-in's advice, since the refusals are the
    /// same; every other pasted-key provider's error passes through exactly
    /// as it did — except on the Ollama wire, whose failures are mostly about
    /// the *machine* (the server not running, a model not pulled, a
    /// capability the model lacks) and say so in words a user can act on
    /// (`docs/providers/ollama.md`) — and a keyless server's, which is a server the
    /// user runs: a refused connection on this machine is one to start, a
    /// prompt longer than the context the server runs the model with is one
    /// to raise, a model still loading is one to wait for, and a token the
    /// server wants is one `/login` takes (`docs/providers/local-models.md`).
    fn explain(&self, error: LlmError) -> LlmError {
        if self.cfg.wire_api == super::WireApi::Ollama {
            return match error {
                LlmError::Http(message) => {
                    let base = self.base_url(None);
                    match super::ollama::connection_advice(&base, &message) {
                        Some(advice) => LlmError::Http(advice),
                        None => LlmError::Http(message),
                    }
                }
                // A server on this machine that is not running is not an
                // outage to wait out: the refusal becomes the `ollama serve`
                // advice on the bounded retry, surfaced in seconds. A remote
                // host (Ollama's cloud, an `OLLAMA_HOST` elsewhere) keeps the
                // wait (`docs/llm/offline.md`).
                LlmError::Unreachable { host, message } => {
                    let base = self.base_url(None);
                    match super::ollama::connection_advice(&base, &message)
                        .filter(|_| super::ollama::is_local_base(&base))
                    {
                        Some(advice) => LlmError::Http(advice),
                        None => LlmError::Unreachable { host, message },
                    }
                }
                LlmError::Api { status, body } => {
                    match super::ollama::advice(status, &body, &self.cfg.model) {
                        Some(advice) => LlmError::Api {
                            status,
                            body: advice,
                        },
                        None => LlmError::Api { status, body },
                    }
                }
                other => other,
            };
        }
        // A keyless server on this machine that refuses the connection is
        // not running (LM Studio closed, a llama.cpp server not started):
        // the `/login` test's sentence on the bounded retry, as the Ollama
        // wire's advice above, rather than a wait for the internet. A keyed
        // provider on `localhost` is a forwarding proxy, and keeps the wait
        // (`docs/llm/offline.md`).
        if self.cfg.auth.key_optional()
            && let LlmError::Unreachable { message, .. } = &error
            && let Some(advice) =
                super::local::refused_advice(&self.cfg.provider_name, &self.base_url(None), message)
        {
            return LlmError::Http(advice);
        }
        let LlmError::Api { status, body } = &error else {
            return error;
        };
        let advice = match self.cfg.auth {
            super::AuthScheme::GithubCopilot => {
                super::copilot::chat_advice(*status, body, &self.cfg.model)
            }
            // A ChatGPT request that 401s has an expired sign-in behind it,
            // and the wire body says only `invalid_token` — a sentence the
            // user cannot act on.
            super::AuthScheme::ChatGptCodex => super::chatgpt::auth_advice(*status, body),
            // The Anthropic refusals a user can do something about are
            // several and need different answers — an expired sign-in, a
            // scope, a spend cap (`docs/providers/claude.md`).
            super::AuthScheme::AnthropicConsole => super::claude::auth_advice(*status, body),
            // Cline's API documents its 401/402/403 meanings, and each wants
            // a different sentence (`docs/providers/cline.md`).
            super::AuthScheme::ClineAccount => super::cline::auth_advice(*status, body),
            // Google's refusals name a status and little a user can act on:
            // a spent quota, an account to verify, a model this account
            // cannot reach (`docs/providers/antigravity.md`).
            super::AuthScheme::GoogleAntigravity => super::antigravity::auth_advice(*status, body),
            super::AuthScheme::MetaMuse => {
                super::meta::advise(*status, body, self.cfg.api_key.as_deref())
            }
            // xAI's refusals are 403s in a `{code, error}` envelope, each
            // wanting its own answer — and one refusing the bearer itself
            // drops it, so the next request mints a new one instead of
            // sending the dead one for the rest of its cached life
            // (`docs/providers/xai.md`).
            super::AuthScheme::XaiGrok => {
                super::xai::advise(*status, body, self.cfg.api_key.as_deref())
            }
            // A pasted Anthropic key meets the same refusals, minus the ones
            // about a sign-in: the advice module tells them apart by status
            // and code, so it serves both.
            super::AuthScheme::ApiKey if self.cfg.wire_api == super::WireApi::Anthropic => {
                super::claude::auth_advice(*status, body)
            }
            // A pasted Cline key meets the sign-in's plan and credit refusals,
            // and a 401 worded for Cline's own client that here means the key
            // (`docs/providers/cline.md`).
            super::AuthScheme::ApiKey if super::cline::is_api_base(&self.cfg.api_base) => {
                super::cline::key_advice(*status, body)
            }
            // A pasted Meta key meets the sign-in's billing and rate
            // refusals, and a refused key whose fix is the key page rather
            // than another mint (`docs/providers/meta.md`).
            super::AuthScheme::ApiKey if super::meta::serves(&self.cfg) => {
                super::meta::key_advice(*status, body)
            }
            // A server the user runs: a prompt longer than the context LM
            // Studio loaded the model with, and a token the server was set to
            // require after `/login` saved its address (docs/providers/local-models.md).
            super::AuthScheme::OptionalKey => super::local::refusal_advice(
                &self.cfg.provider_name,
                &self.base_url(None),
                &self.cfg.model,
                *status,
                body,
            ),
            super::AuthScheme::ApiKey => None,
        };
        match advice {
            Some(advice) => LlmError::Api {
                status: *status,
                body: advice,
            },
            None => error,
        }
    }
}

/// The Chat Completions request as it is serialized: the model, the
/// conversation **by reference** (or the marked copy an explicit-caching
/// model takes — shallow, its pictures shared), and every other field in one
/// small tree flattened beside them. Built by
/// [`OpenAiClient::chat_request`], written by [`serialize_exact`].
#[derive(serde::Serialize)]
struct ChatRequest<'a> {
    model: Cow<'a, str>,
    messages: Cow<'a, [ChatMessage]>,
    #[serde(flatten)]
    fields: serde_json::Map<String, serde_json::Value>,
}

impl ChatRequest<'_> {
    /// The request with nothing borrowed — what the serializer thread takes.
    /// A shallow copy: the pictures stay shared.
    fn into_owned(self) -> ChatRequest<'static> {
        ChatRequest {
            model: Cow::Owned(self.model.into_owned()),
            messages: Cow::Owned(self.messages.into_owned()),
            fields: self.fields,
        }
    }
}

impl BodySource for ChatRequest<'static> {
    fn write_to(&self, out: &mut dyn std::io::Write) -> serde_json::Result<()> {
        serde_json::to_writer(out, self)
    }
}

/// How a failed send is told apart from a host that cannot be reached
/// (`docs/llm/offline.md`): the request's own URL, and the client it went out
/// through — the same proxy, trust roots and pool, so what the probe reaches
/// is what the request would have.
///
/// `reqwest` blames a plain connect failure on the connect (`is_connect`),
/// and that needs no second opinion. But the chat request streams its body
/// out of a pipe (`docs/performance/memory.md`), and when its connect fails the body
/// pump loses its receiver first: what comes back is a *body* error — `send
/// failed because receiver is gone` — with no connect error anywhere in its
/// chain. So a send failure the transport does not blame on the connect is
/// answered by **asking the host**: one bodyless `GET` of the request's
/// origin. A host that answers at all — any status — is there, and the
/// failure keeps the bounded retry; one the probe cannot connect to is
/// unreachable, and the probe's own cause (`Connection refused`, `failed to
/// lookup address information`) is what the user reads.
struct Reachability {
    client: reqwest::blocking::Client,
    url: Option<reqwest::Url>,
}

impl Reachability {
    fn new(client: reqwest::blocking::Client, url: &str) -> Self {
        Self {
            client,
            url: reqwest::Url::parse(url).ok(),
        }
    }

    /// Classify a failed send: [`LlmError::transport`]'s verdict, with a
    /// transport error the request did not blame on the connect checked
    /// against the host itself. Boundary code — the probe is real HTTP.
    fn classify(&self, error: &reqwest::Error) -> LlmError {
        let direct = LlmError::transport(error);
        if !matches!(direct, LlmError::Http(_)) {
            return direct;
        }
        let Some(url) = &self.url else {
            return direct;
        };
        let Ok(origin) = url.join("/") else {
            return direct;
        };
        match self.client.get(origin).send() {
            Err(probe) if probe.is_connect() => LlmError::Unreachable {
                host: super::host_label(url),
                message: super::transport_message(&probe),
            },
            _ => direct,
        }
    }
}

/// The transport thread body: perform the blocking send, then forward the
/// response body to [`drain_stream`] in chunks. Every event on the channel is
/// a `Result` — body bytes, or the failure that ended the stream (a transport
/// error, or a non-2xx status with its body); a clean EOF just drops the
/// sender, the disconnect being the signal. Each blocking operation here is
/// bounded by [`NET_OP_TIMEOUT`]; a failed channel send (the drain dropped its
/// receiver after a cancel) exits early. What a non-2xx answer's headers say
/// of the limit behind it is left in `limits`, before its body is sent on.
/// Boundary code — real HTTP.
fn run_transport(
    req: reqwest::blocking::RequestBuilder,
    tx: &Sender<Result<Vec<u8>>>,
    reach: &Reachability,
    limits: &Mutex<Limits>,
) {
    let mut resp = match req.send() {
        Ok(resp) => resp,
        Err(e) => {
            // Classified here, where the typed error still is: a connection
            // that could not be made waits for the network, anything else
            // takes the bounded retry (`docs/llm/offline.md`).
            let _ = tx.send(Err(reach.classify(&e)));
            return;
        }
    };
    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let headers = resp.headers();
        *limits.lock().unwrap_or_else(PoisonError::into_inner) =
            Limits::read(|name| headers.get(name)?.to_str().ok());
        let body = resp.text().unwrap_or_default();
        let _ = tx.send(Err(LlmError::Api { status, body }));
        return;
    }
    let mut buf = [0u8; 8192];
    loop {
        match resp.read(&mut buf) {
            Ok(0) => return, // EOF — dropping `tx` tells the drain
            Ok(n) => {
                if tx.send(Ok(buf[..n].to_vec())).is_err() {
                    return; // the drain is gone (cancelled) — stop reading
                }
            }
            Err(e) => {
                // The connection existed, so this never waits — but the
                // cause (a reset, a stream closed early) is what the user
                // reads, not the client's bare `body error`.
                let _ = tx.send(Err(LlmError::body_read(&e)));
                return;
            }
        }
    }
}

/// Drain one streamed response from the transport channel: reassemble SSE
/// lines across arbitrary chunk boundaries, dispatch each through
/// [`process_sse_line`], and poll `cancel` every [`CANCEL_POLL_INTERVAL`]
/// while the channel is quiet — so an Esc/quit is acknowledged promptly even
/// while the transport is parked in a long network operation. A disconnected
/// channel is the clean EOF (any buffered final line flushed first, so a
/// stream ending without a trailing newline still parses). Pure with respect
/// to the network — unit-tested by feeding the channel directly.
/// Drain a **Responses** stream (`docs/providers/chatgpt.md`). The same cancel cadence
/// and transport contract as [`drain_stream`]; only the frame vocabulary
/// differs, so the two produce the identical [`StreamOutcome`] currency and
/// nothing above this module can tell them apart.
///
/// The one structural difference: a tool call arrives **whole**, on a single
/// `response.output_item.done` frame, where Chat Completions dribbles it out
/// as `tool_calls` fragments. So there is no accumulator here — the pieces
/// that *do* stream, the name as the item opens and the argument deltas
/// after it, are surfaced under the item's `output_index` for the tally and
/// the live preview only, and the finished item adds whatever of the call
/// none of them carried (`responses::ToolStreams`, `docs/tools/write-streaming.md`).
fn drain_responses(
    rx: &Receiver<Result<Vec<u8>>>,
    cancel: &CancelToken,
    mut on_delta: impl FnMut(Delta),
) -> Result<StreamOutcome> {
    let mut text = String::new();
    let mut reasoning = String::new();
    let mut tool_calls: Vec<ToolCallRequest> = Vec::new();
    let mut finish_reason: Option<String> = None;
    let mut usage: Option<TokenUsage> = None;
    // Which call each frame belongs to, and what each has already sent:
    // what decides how much a finished item still owes the preview and the
    // tally.
    let mut streams = super::responses::ToolStreams::default();
    let mut refusal: Option<String> = None;
    // Another message opened behind what the reply has said, so its words
    // start a paragraph (docs/providers/chatgpt.md).
    let mut another = false;
    pump_lines(rx, cancel, &mut |line: &[u8]| {
        let Ok(frame) = std::str::from_utf8(line) else {
            return SseStep::Continue;
        };
        let Some(data) = sse_data(frame) else {
            return SseStep::Continue;
        };
        if data == "[DONE]" {
            return SseStep::Done;
        }
        match super::responses::parse_event(data) {
            super::responses::ResponseEvent::MessageOpened => {
                another = !text.trim_end().is_empty();
            }
            super::responses::ResponseEvent::Text(mut chunk) => {
                if !chunk.is_empty() {
                    if std::mem::take(&mut another) {
                        chunk.insert_str(0, paragraph_break(&text));
                    }
                    text.push_str(&chunk);
                    on_delta(Delta {
                        response: chunk,
                        ..Delta::default()
                    });
                }
            }
            super::responses::ResponseEvent::Reasoning(chunk) => {
                if !chunk.is_empty() {
                    reasoning.push_str(&chunk);
                    on_delta(Delta {
                        reasoning: chunk,
                        ..Delta::default()
                    });
                }
            }
            super::responses::ResponseEvent::Refusal(chunk) => {
                return take_refusal(&mut refusal, &chunk);
            }
            super::responses::ResponseEvent::Refused(words) => {
                if refusal.is_none() {
                    return take_refusal(&mut refusal, &words);
                }
            }
            super::responses::ResponseEvent::ToolOpened { slot, name } => {
                if let Some(piece) = streams.opened(slot, &name) {
                    on_delta(Delta {
                        tool_calls: vec![piece],
                        ..Delta::default()
                    });
                }
            }
            super::responses::ResponseEvent::ToolFragment { slot, delta } => {
                if !delta.is_empty() {
                    on_delta(Delta {
                        tool_calls: vec![streams.fragment(slot, delta)],
                        ..Delta::default()
                    });
                }
            }
            super::responses::ResponseEvent::ToolCall { slot, call } => {
                if let Some(piece) = streams.finished(slot, &call) {
                    on_delta(Delta {
                        tool_calls: vec![piece],
                        ..Delta::default()
                    });
                }
                tool_calls.push(call);
            }
            super::responses::ResponseEvent::Completed {
                usage: got,
                status,
                reason,
            } => {
                if got.is_some() {
                    usage = got;
                }
                // A round that requested tools finished *for* those tools,
                // which is what the agent loop reads to decide to loop again.
                // An incomplete one says why it stopped short — the reason,
                // not the bare `incomplete` status, is what tells a reply cut
                // off at the output cap apart (docs/llm/unfinished-replies.md).
                finish_reason = Some(if tool_calls.is_empty() {
                    reason.or(status).unwrap_or_else(|| "stop".to_string())
                } else {
                    "tool_calls".to_string()
                });
                return SseStep::Done;
            }
            super::responses::ResponseEvent::Failed(message) => {
                return SseStep::Fail(LlmError::Api {
                    status: 0,
                    body: message,
                });
            }
            super::responses::ResponseEvent::Ignored => {}
        }
        SseStep::Continue
    })?;
    StreamOutcome {
        text: super::thinking::ChatStreamResult {
            response: text,
            reasoning,
        },
        tool_calls,
        finish_reason,
        usage,
        // A call the output cap cut off never finished its item, so it is
        // in none of `tool_calls` (docs/llm/unfinished-replies.md).
        unfinished_call: streams.unfinished(),
    }
    .or_declined(refusal)
}

/// What `said` lacks of ending its paragraph.
fn paragraph_break(said: &str) -> &'static str {
    if said.ends_with("\n\n") {
        ""
    } else if said.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    }
}

/// [`drain_stream`]'s Anthropic sibling, over the same [`pump_lines`] byte
/// loop — so Esc is honoured identically on all three wire formats.
///
/// The fold itself lives in [`super::anthropic::MessageAccumulator`]: this
/// API's round is stateful (a tool call opens, accumulates and closes across
/// frames), so the classification is a fold rather than a pure per-frame
/// parse, and keeping it pure is what makes it unit-testable.
fn drain_anthropic(
    rx: &Receiver<Result<Vec<u8>>>,
    cancel: &CancelToken,
    mut on_delta: impl FnMut(Delta),
) -> Result<StreamOutcome> {
    use super::anthropic::Step;

    let mut acc = super::anthropic::MessageAccumulator::default();
    let mut text = String::new();
    let mut reasoning = String::new();
    pump_lines(rx, cancel, &mut |line: &[u8]| {
        let Ok(frame) = std::str::from_utf8(line) else {
            return SseStep::Continue;
        };
        // The `event:` line names the same thing the payload's own `type`
        // does, so only the data is read — one less place the two can
        // disagree.
        let Some(data) = sse_data(frame) else {
            return SseStep::Continue;
        };
        match acc.on_frame(data) {
            Step::Delta(delta) => {
                text.push_str(&delta.response);
                reasoning.push_str(&delta.reasoning);
                on_delta(delta);
                SseStep::Continue
            }
            Step::Continue => SseStep::Continue,
            Step::Done => SseStep::Done,
            Step::Failed(message) => SseStep::Fail(LlmError::Api {
                status: 0,
                body: message,
            }),
        }
    })?;
    // A block the stream never closed is no call to run — but one the model
    // was writing when it stopped (docs/llm/unfinished-replies.md).
    let unfinished_call = acc.unfinished_call();
    let (tool_calls, finish_reason, usage) = acc.finish();
    Ok(StreamOutcome {
        text: super::thinking::ChatStreamResult {
            response: text,
            reasoning,
        },
        tool_calls,
        finish_reason,
        usage,
        unfinished_call,
    })
}

/// [`drain_stream`]'s Ollama sibling, over the same [`pump_lines`] byte
/// loop — an NDJSON stream is one JSON object per line, which is exactly
/// what the line pump already hands out — so Esc is honoured identically on
/// all four wire formats. The fold is [`super::ollama::ChatAccumulator`]'s.
fn drain_ollama(
    rx: &Receiver<Result<Vec<u8>>>,
    cancel: &CancelToken,
    mut on_delta: impl FnMut(Delta),
) -> Result<StreamOutcome> {
    use super::ollama::Step;

    let mut acc = super::ollama::ChatAccumulator::default();
    pump_lines(rx, cancel, &mut |line: &[u8]| {
        let Ok(text) = std::str::from_utf8(line) else {
            return SseStep::Continue;
        };
        match acc.on_line(text) {
            Step::Delta(delta) => {
                on_delta(delta);
                // The final frame can carry text of its own; it is still the
                // final frame.
                if acc.is_finished() {
                    SseStep::Done
                } else {
                    SseStep::Continue
                }
            }
            Step::Continue => SseStep::Continue,
            Step::Done => SseStep::Done,
            Step::Failed(message) => SseStep::Fail(LlmError::Api {
                status: 0,
                body: message,
            }),
        }
    })?;
    if let Some(tail) = acc.flush() {
        on_delta(tail);
    }
    let text = acc.text();
    let (tool_calls, finish_reason, usage) = acc.finish();
    Ok(StreamOutcome {
        text,
        tool_calls,
        finish_reason,
        usage,
        // A call arrives whole in one frame here: none is ever half-made.
        unfinished_call: None,
    })
}

/// [`drain_stream`]'s Cloud Code sibling, over the same [`pump_lines`] byte
/// loop — so Esc is honoured identically on all five wire formats
/// (`docs/providers/antigravity.md`). The fold is
/// [`super::cloud_code::StreamAccumulator`]'s; what the round must hand back
/// on the next request — its calls' thought signatures, a Claude round's
/// thinking — is kept in the wire's memo as the round finishes.
fn drain_cloud_code(
    rx: &Receiver<Result<Vec<u8>>>,
    cancel: &CancelToken,
    mut on_delta: impl FnMut(Delta),
    model: &str,
) -> Result<StreamOutcome> {
    use super::cloud_code::Step;

    let mut acc = super::cloud_code::StreamAccumulator::default();
    let mut text = String::new();
    let mut reasoning = String::new();
    pump_lines(rx, cancel, &mut |line: &[u8]| {
        let Ok(line) = std::str::from_utf8(line) else {
            return SseStep::Continue;
        };
        match acc.on_line(line) {
            Step::Delta(delta) => {
                text.push_str(&delta.response);
                reasoning.push_str(&delta.reasoning);
                on_delta(delta);
                SseStep::Continue
            }
            Step::Continue => SseStep::Continue,
            Step::Failed(message) => SseStep::Fail(LlmError::Api {
                status: 0,
                body: message,
            }),
        }
    })?;
    // A stream that ended without a finish reason was cut short: a
    // transport failure, which the bounded retry answers by voiding the
    // attempt (`docs/llm/offline.md` *A connection lost mid-reply*).
    let end = acc.finish().map_err(LlmError::Http)?;
    super::cloud_code::remember_round(model, &end);
    Ok(StreamOutcome {
        text: super::thinking::ChatStreamResult {
            response: text,
            reasoning,
        },
        tool_calls: end.calls,
        finish_reason: end.finish_reason,
        usage: end.usage,
        // A `functionCall` part arrives whole: none is ever half-made.
        unfinished_call: None,
    })
}

/// Split the transport's bytes into SSE lines and hand each to `on_line`,
/// polling `cancel` between chunks so an Esc is honoured within
/// [`CANCEL_POLL_INTERVAL`] however long the network blocks. Returns at the
/// first [`SseStep::Done`], at clean EOF (the final partial line flushed
/// first), or with the failure that ended the stream.
///
/// Shared by both wire formats — the cancel discipline and the transport
/// contract are the same however the frames are spelled.
fn pump_lines(
    rx: &Receiver<Result<Vec<u8>>>,
    cancel: &CancelToken,
    on_line: &mut impl FnMut(&[u8]) -> SseStep,
) -> Result<()> {
    let mut line: Vec<u8> = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        match rx.recv_timeout(CANCEL_POLL_INTERVAL) {
            Ok(Ok(chunk)) => {
                for &byte in &chunk {
                    match byte {
                        b'\n' => {
                            let step = on_line(&line);
                            line.clear();
                            match step {
                                SseStep::Continue => {}
                                SseStep::Done => return Ok(()),
                                SseStep::Fail(err) => return Err(err),
                            }
                        }
                        b'\r' => {}
                        byte => line.push(byte),
                    }
                }
            }
            Ok(Err(err)) => return Err(err),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if !line.is_empty()
                    && let SseStep::Fail(err) = on_line(&line)
                {
                    return Err(err);
                }
                return Ok(());
            }
        }
    }
}

fn drain_stream(
    rx: &Receiver<Result<Vec<u8>>>,
    cancel: &CancelToken,
    mut on_delta: impl FnMut(Delta),
) -> Result<StreamOutcome> {
    let mut splitter = ThinkingSplitter::new();
    let mut tools = ToolCallAccumulator::default();
    let mut finish_reason: Option<String> = None;
    let mut usage: Option<TokenUsage> = None;
    let mut refusal: Option<String> = None;
    // A response that ignored `stream:true` has no SSE framing at all —
    // collect its raw lines (bounded) so EOF can fall back to parsing one
    // plain JSON completion instead of reporting a clean empty stream.
    let mut saw_sse_framing = false;
    let mut raw_body: Vec<u8> = Vec::new();
    pump_lines(rx, cancel, &mut |line: &[u8]| {
        if !saw_sse_framing {
            if is_sse_framing(line) {
                saw_sse_framing = true;
                raw_body.clear();
            } else if raw_body.len() + line.len() < RAW_BODY_MAX_BYTES {
                raw_body.extend_from_slice(line);
                raw_body.push(b'\n');
            } // past the cap the tail is dropped — the fallback parse then errors
        }
        process_sse_line(
            line,
            &mut splitter,
            &mut tools,
            &mut finish_reason,
            &mut usage,
            &mut refusal,
            &mut on_delta,
        )
    })?;
    // No SSE framing at all: the provider answered with one plain body — a
    // shim that ignored `stream:true` returning a whole JSON completion, or a
    // bare JSON error on a 200. Parse it as one payload; an unparseable
    // non-empty body is a decode failure, never a clean empty finish.
    if !saw_sse_framing {
        let body_text = String::from_utf8_lossy(&raw_body);
        let body = body_text.trim();
        if !body.is_empty() {
            let mut yielded = false;
            if let SseStep::Fail(err) = process_payload(
                body,
                &mut splitter,
                &mut tools,
                &mut finish_reason,
                &mut usage,
                &mut refusal,
                &mut |d| {
                    yielded = true;
                    on_delta(d);
                },
            ) {
                return Err(err);
            }
            if !yielded && tools.is_empty() && finish_reason.is_none() && refusal.is_none() {
                return Err(LlmError::Decode(
                    "the 200 response was not an SSE stream and did not parse as a chat completion"
                        .to_string(),
                ));
            }
        }
    }
    // Surface any tail buffered mid-tag so an EOF inside a partial
    // `<think>`/`</think>` fragment doesn't drop it.
    let (resp_tail, reason_tail) = splitter.flush();
    if !resp_tail.is_empty() || !reason_tail.is_empty() {
        on_delta(Delta {
            response: resp_tail,
            reasoning: reason_tail,
            tool_calls: Vec::new(),
        });
    }
    StreamOutcome {
        text: splitter.finish(),
        tool_calls: tools.finish(),
        finish_reason,
        usage,
        // A cut call stays in `tool_calls`, its arguments truncated.
        unfinished_call: None,
    }
    .or_declined(refusal)
}

/// Folds the streamed `tool_calls` deltas — each keyed by an `index`, its
/// `id`/`name` arriving on the first fragment and its `arguments` in string
/// pieces — into whole [`ToolCallRequest`]s. Pure and unit-tested (the
/// fragmentation is provider-specific and easy to get wrong). See
/// `docs/tools/tools.md`.
#[derive(Debug, Default)]
pub struct ToolCallAccumulator {
    calls: Vec<PartialToolCall>,
}

#[derive(Debug, Default)]
struct PartialToolCall {
    /// The wire `index`, when the provider sent one — `None` for index-less
    /// entries (the non-streaming `message.tool_calls` array has no index).
    index: Option<usize>,
    id: String,
    name: String,
    arguments: String,
}

impl ToolCallAccumulator {
    /// Fold one streamed tool-call delta fragment. `id`/`name` overwrite when
    /// non-empty (they arrive once); `arguments` fragments concatenate. A
    /// fragment carrying a *different* non-empty `id` than the entry it would
    /// continue is a NEW parallel call, never a merge — providers like
    /// Gemini's OpenAI layer reuse index 0 for every parallel call, and the
    /// non-streaming `message.tool_calls` shape omits `index` entirely, so
    /// keying by index alone corrupted distinct calls into one.
    ///
    /// Returns the **slot** the fragment folded into — its entry's position,
    /// stable for the round — which is the identity its streamed piece
    /// carries ([`ToolCallFragment::index`], `docs/tools/write-streaming.md`). The
    /// wire `index` alone could not be: it repeats across the calls above.
    fn push(
        &mut self,
        index: Option<usize>,
        id: Option<&str>,
        name: Option<&str>,
        arguments: Option<&str>,
    ) -> usize {
        // Which entry would this fragment continue? With an index, the latest
        // entry carrying it (so continuations follow a same-index split);
        // without one, the latest entry outright.
        let pos = match index {
            Some(i) => self.calls.iter().rposition(|c| c.index == Some(i)),
            None => self.calls.len().checked_sub(1),
        };
        let pos = pos.filter(|&p| match id {
            Some(id) if !id.is_empty() => self.calls[p].id.is_empty() || self.calls[p].id == id,
            _ => true,
        });
        let slot = pos.unwrap_or_else(|| {
            self.calls.push(PartialToolCall {
                index,
                ..Default::default()
            });
            self.calls.len() - 1
        });
        let entry = &mut self.calls[slot];
        if let Some(id) = id.filter(|s| !s.is_empty()) {
            entry.id = id.to_string();
        }
        if let Some(name) = name.filter(|s| !s.is_empty()) {
            entry.name = name.to_string();
        }
        if let Some(args) = arguments {
            entry.arguments.push_str(args);
        }
        slot
    }

    /// Were any tool-call deltas seen?
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }

    /// The finished tool calls, in stream order (a delta with no name is
    /// dropped — an incomplete fragment); a call with no id gets a synthetic
    /// `call_{index}` (its position when it had no wire index) so the result
    /// message can still pair to it.
    #[must_use]
    pub fn finish(self) -> Vec<ToolCallRequest> {
        self.calls
            .into_iter()
            .filter(|c| !c.name.is_empty())
            .enumerate()
            .map(|(pos, c)| ToolCallRequest {
                id: if c.id.is_empty() {
                    format!("call_{}", c.index.unwrap_or(pos))
                } else {
                    c.id
                },
                name: c.name,
                arguments: c.arguments,
            })
            .collect()
    }
}

/// What one processed SSE line means for the drain loop.
enum SseStep {
    /// Keep reading (a delta was emitted, or the line was skippable).
    Continue,
    /// The `data: [DONE]` sentinel — the stream is complete — or all that is
    /// read of a refusal ([`take_refusal`]).
    Done,
    /// The provider reported a failure as an in-band `{"error": …}` frame
    /// (aggregators send these on an HTTP 200 stream, then close without
    /// `[DONE]`) — the stream failed and the turn must surface it.
    Fail(LlmError),
}

/// Parse and dispatch one SSE line's bytes: skip non-`data:` lines and empty
/// deltas, feed text/reasoning through `splitter` (emitting via `on_delta`),
/// fold any `tool_calls` fragments into `tools`, and record a `finish_reason`
/// and what a `refusal` says. Invalid UTF-8 is skipped, never fatal.
fn process_sse_line(
    line: &[u8],
    splitter: &mut ThinkingSplitter,
    tools: &mut ToolCallAccumulator,
    finish_reason: &mut Option<String>,
    usage: &mut Option<TokenUsage>,
    refusal: &mut Option<String>,
    on_delta: &mut impl FnMut(Delta),
) -> SseStep {
    let Ok(text) = std::str::from_utf8(line) else {
        return SseStep::Continue;
    };
    let Some(data) = sse_data(text) else {
        return SseStep::Continue;
    };
    if data == "[DONE]" {
        return SseStep::Done;
    }
    process_payload(
        data,
        splitter,
        tools,
        finish_reason,
        usage,
        refusal,
        on_delta,
    )
}

/// Parse and dispatch one JSON payload (the body of a `data:` frame — or, at
/// EOF, a whole non-SSE response body) through the same machinery: surface an
/// in-band error, feed text/reasoning through `splitter`, fold `tool_calls`
/// fragments into `tools`, record a `finish_reason` and what a `refusal` says.
fn process_payload(
    data: &str,
    splitter: &mut ThinkingSplitter,
    tools: &mut ToolCallAccumulator,
    finish_reason: &mut Option<String>,
    usage: &mut Option<TokenUsage>,
    refusal: &mut Option<String>,
    on_delta: &mut impl FnMut(Delta),
) -> SseStep {
    if let Some(err) = parse_sse_error(data) {
        return SseStep::Fail(err);
    }
    // The round's usage rides one (usually final) frame — capture the last
    // non-empty report; delta frames carry `"usage": null` until then.
    if let Some(report) = parse_sse_usage(data) {
        *usage = Some(report);
    }
    // Tool-call fragments and the finish reason ride the same JSON frame as the
    // text delta — fold them in before the content early-return so a
    // tool-call-only frame (no content) is never skipped. Each name/argument
    // piece is also surfaced, under the slot it folded into, so the caller
    // can count the model *generating* the call (docs/screen/status-indicator.md)
    // and preview it (docs/tools/write-streaming.md).
    let (tool_deltas, reason, declined) = parse_sse_tool_calls(data);
    let mut pieces: Vec<ToolCallFragment> = Vec::new();
    for td in tool_deltas {
        let slot = tools.push(
            td.index,
            td.id.as_deref(),
            td.name.as_deref(),
            td.arguments.as_deref(),
        );
        let piece = ToolCallFragment {
            index: slot,
            name: td.name.unwrap_or_default(),
            arguments: td.arguments.unwrap_or_default(),
        };
        if !piece.name.is_empty() || !piece.arguments.is_empty() {
            pieces.push(piece);
        }
    }
    if let Some(reason) = reason {
        *finish_reason = Some(reason);
    }
    let step = declined.map_or(SseStep::Continue, |words| take_refusal(refusal, &words));
    let (content, reasoning) = parse_sse_data(data);
    // Nothing to surface this frame (a keep-alive, or a finish_reason-only frame).
    if content.is_empty() && reasoning.is_empty() && pieces.is_empty() {
        return step;
    }
    let (resp_delta, reason_delta) = splitter.feed(&content, &reasoning);
    if !resp_delta.is_empty() || !reason_delta.is_empty() || !pieces.is_empty() {
        on_delta(Delta {
            response: resp_delta,
            reasoning: reason_delta,
            tool_calls: pieces,
        });
    }
    step
}

/// Take down what a model says as it declines, `Done` once
/// [`REFUSAL_MAX_BYTES`] of it is read.
fn take_refusal(refusal: &mut Option<String>, words: &str) -> SseStep {
    let said = refusal.get_or_insert_default();
    let room = REFUSAL_MAX_BYTES.saturating_sub(said.len());
    said.push_str(&words[..words.floor_char_boundary(room)]);
    if words.len() > room {
        SseStep::Done
    } else {
        SseStep::Continue
    }
}

/// The wire shape of an in-band error frame: `{"error": {"message", "code"?}}`.
/// The code is a number for HTTP-like statuses (OpenRouter) but some providers
/// send a string tag — both map into [`LlmError::Api`] (a string code becomes
/// status 0, keeping the message). The error is kept a borrowed slice so a
/// frame naming none — every ordinary delta, `"error": null` included — costs
/// no more than the scan it always did, and a string-valued one
/// (`{"error": "Model unloaded."}`) is read as its message.
#[derive(Debug, Deserialize)]
struct ErrorPayload<'a> {
    #[serde(borrow)]
    error: &'a serde_json::value::RawValue,
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    code: Option<serde_json::Value>,
}

/// Detect an in-band failure in one SSE `data:` payload: an `{"error": …}`
/// frame, or a frame that is **only a JSON string** — how LM Studio reports a
/// prompt longer than the context it loaded the model with, before it ends
/// the stream (`docs/providers/local-models.md`); skipped, that ended the turn with no
/// reply and no error. `None` for ordinary delta frames (including
/// unparseable ones — those stay skipped, a keep-alive shouldn't kill the
/// stream).
fn parse_sse_error(data: &str) -> Option<LlmError> {
    let in_band = |message: String| {
        (!message.trim().is_empty()).then_some(LlmError::Api {
            status: 0,
            body: message,
        })
    };
    if data.trim_start().starts_with('"') {
        return in_band(serde_json::from_str(data).ok()?);
    }
    let payload: ErrorPayload = serde_json::from_str(data).ok()?;
    let raw = payload.error.get();
    if raw.trim_start().starts_with('"') {
        return in_band(serde_json::from_str(raw).ok()?);
    }
    let error: ErrorBody = serde_json::from_str(raw).ok()?;
    let status = error
        .code
        .as_ref()
        .and_then(serde_json::Value::as_u64)
        .and_then(|c| u16::try_from(c).ok())
        .unwrap_or(0);
    let body = error
        .message
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| data.to_string());
    Some(LlmError::Api { status, body })
}

/// The most raw non-SSE body bytes [`drain_stream`] retains for the EOF
/// JSON-completion fallback — a plain completion fits easily; past it the
/// fallback parse fails and surfaces a decode error instead of ballooning.
const RAW_BODY_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Is this line SSE framing (any field or comment line)? A plain JSON body
/// line never is: raw newlines cannot occur inside JSON strings, so a body
/// line starts with `{`, whitespace, or a quoted key — never `data:`/`:`.
fn is_sse_framing(line: &[u8]) -> bool {
    [b"data:" as &[u8], b"event:", b"id:", b"retry:", b":"]
        .iter()
        .any(|p| line.starts_with(p))
}

/// Extract the `data:` payload from one SSE line, or `None` for comments/blank
/// lines/other fields. The optional single space after the colon is stripped.
fn sse_data(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("data:")?;
    Some(
        rest.strip_prefix(' ')
            .unwrap_or(rest)
            .trim_end_matches(['\r', '\n']),
    )
}

/// The wire shape of one streamed chunk. `choices[].delta` carries the
/// incremental text; a non-streaming server may put it under `message` instead.
#[derive(Debug, Deserialize)]
struct StreamPayload {
    #[serde(default)]
    choices: Vec<StreamChoice>,
}

#[derive(Debug, Deserialize)]
struct StreamChoice {
    #[serde(default)]
    delta: Option<StreamDelta>,
    #[serde(default)]
    message: Option<StreamDelta>,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct StreamDelta {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    reasoning: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ToolCallDelta>>,
    /// What a model that declines says of it, apart from the reply. Any JSON
    /// will do: a shim's own idea of the field must not cost the frame its
    /// text.
    #[serde(default)]
    refusal: Option<serde_json::Value>,
}

/// One streamed `tool_calls[]` entry — the fragmented Chat Completions shape.
/// `index` stays `None` when absent (the non-streaming `message.tool_calls`
/// array has none) so the accumulator can tell "no index" from "index 0".
#[derive(Debug, Deserialize)]
struct ToolCallDelta {
    #[serde(default)]
    index: Option<usize>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<FunctionDelta>,
}

#[derive(Debug, Default, Deserialize)]
struct FunctionDelta {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

/// One parsed tool-call fragment, flattened for the accumulator.
struct ToolCallDeltaParsed {
    index: Option<usize>,
    id: Option<String>,
    name: Option<String>,
    arguments: Option<String>,
}

/// Extract the `tool_calls` fragments, the `finish_reason` and the `refusal`'s
/// words from one SSE `data:` frame (a second parse of the same JSON as
/// [`parse_sse_data`], which stays focused on content/reasoning). Unparseable
/// frames yield nothing.
fn parse_sse_tool_calls(data: &str) -> (Vec<ToolCallDeltaParsed>, Option<String>, Option<String>) {
    let Ok(payload) = serde_json::from_str::<StreamPayload>(data) else {
        return (Vec::new(), None, None);
    };
    let mut calls = Vec::new();
    let mut finish = None;
    let mut refusal: Option<String> = None;
    for choice in payload.choices {
        if let Some(reason) = choice.finish_reason.filter(|r| !r.is_empty()) {
            finish = Some(reason);
        }
        let delta = choice.delta.or(choice.message).unwrap_or_default();
        if let Some(serde_json::Value::String(words)) = delta.refusal
            && !words.is_empty()
        {
            refusal.get_or_insert_default().push_str(&words);
        }
        if let Some(tool_calls) = delta.tool_calls {
            for tc in tool_calls {
                let (name, arguments) = match tc.function {
                    Some(f) => (f.name, f.arguments),
                    None => (None, None),
                };
                calls.push(ToolCallDeltaParsed {
                    index: tc.index,
                    id: tc.id,
                    name,
                    arguments,
                });
            }
        }
    }
    (calls, finish, refusal)
}

/// The `usage` block of a streamed frame (or a whole non-SSE completion) —
/// the OpenAI accounting shape with the prompt-cache detail nested under
/// `prompt_tokens_details`, plus the top-level `cache_read_input_tokens` /
/// `cache_creation_input_tokens` aliases Venice and Anthropic-style shims
/// send. All fields default so partial reports still parse.
#[derive(Debug, Default, Deserialize)]
struct UsagePayload {
    #[serde(default)]
    prompt_tokens: Option<u64>,
    #[serde(default)]
    completion_tokens: Option<u64>,
    #[serde(default)]
    prompt_tokens_details: Option<PromptTokensDetails>,
    #[serde(default)]
    completion_tokens_details: Option<CompletionTokensDetails>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
}

/// The `completion_tokens_details` block: the breakdown of what the round
/// *generated*. Only the reasoning share interests us — it is what the
/// `Thought for …` cell reports (`docs/rendering/thinking-stream.md`).
#[derive(Debug, Default, Deserialize)]
struct CompletionTokensDetails {
    #[serde(default)]
    reasoning_tokens: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
struct PromptTokensDetails {
    #[serde(default)]
    cached_tokens: Option<u64>,
    /// OpenRouter's cache-write spelling.
    #[serde(default)]
    cache_write_tokens: Option<u64>,
    /// The Anthropic-style spelling some shims nest here instead.
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
}

/// Extract the frame's usage report as a [`TokenUsage`], or `None` when the
/// frame carries none (`"usage": null` on delta frames) or an all-zero block
/// (meaningless — never a real round). A third targeted parse of the same
/// JSON, like [`parse_sse_tool_calls`].
fn parse_sse_usage(data: &str) -> Option<TokenUsage> {
    #[derive(Deserialize)]
    struct UsageEnvelope {
        #[serde(default)]
        usage: Option<UsagePayload>,
    }
    let envelope: UsageEnvelope = serde_json::from_str(data).ok()?;
    let u = envelope.usage?;
    let input = u.prompt_tokens.unwrap_or(0);
    let output = u.completion_tokens.unwrap_or(0);
    if input == 0 && output == 0 {
        return None;
    }
    let details = u.prompt_tokens_details.as_ref();
    let cached = details
        .and_then(|d| d.cached_tokens)
        .or(u.cache_read_input_tokens)
        .unwrap_or(0);
    let cache_write = details
        .and_then(|d| d.cache_write_tokens)
        .or_else(|| details.and_then(|d| d.cache_creation_input_tokens))
        .or(u.cache_creation_input_tokens)
        .unwrap_or(0);
    let reasoning = u
        .completion_tokens_details
        .as_ref()
        .and_then(|d| d.reasoning_tokens)
        .unwrap_or(0);
    Some(TokenUsage {
        input,
        output,
        cached,
        cache_write,
        reasoning,
    })
}

/// Parse one SSE `data:` JSON payload into `(content, reasoning)`, concatenating
/// across choices (chat completions almost always have exactly one). Unparseable
/// payloads yield empty deltas (skipped by the caller), never an error — a
/// provider's keep-alive or non-delta frames shouldn't kill the stream.
fn parse_sse_data(data: &str) -> (String, String) {
    let Ok(payload) = serde_json::from_str::<StreamPayload>(data) else {
        return (String::new(), String::new());
    };
    let mut content = String::new();
    let mut reasoning = String::new();
    for choice in payload.choices {
        let delta = choice.delta.or(choice.message).unwrap_or_default();
        if let Some(c) = delta.content {
            content.push_str(&c);
        }
        if let Some(r) = delta.reasoning_content.or(delta.reasoning) {
            reasoning.push_str(&r);
        }
    }
    (content, reasoning)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_uses_default_when_empty() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = String::new();
        let client = OpenAiClient::new(cfg);
        assert_eq!(
            client.endpoint(),
            "https://api.openai.com/v1/chat/completions"
        );
    }

    #[test]
    fn endpoint_trims_trailing_slash() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://example.com/v1/".into();
        let client = OpenAiClient::new(cfg);
        assert_eq!(client.endpoint(), "https://example.com/v1/chat/completions");
    }

    #[test]
    fn payload_contains_model_and_stream_flag() {
        let cfg = ModelConfig::fallback();
        let client = OpenAiClient::new(cfg);
        let p = client.build_payload(&[ChatMessage::user("hi")]);
        assert!(p["stream"].as_bool().unwrap());
        assert!(!p["model"].as_str().unwrap().is_empty());
        assert_eq!(p["messages"][0]["role"], "user");
        assert_eq!(p["messages"][0]["content"], "hi");
    }

    #[test]
    fn payload_includes_temperature_when_set() {
        let mut cfg = ModelConfig::fallback();
        cfg.temperature = Some(0.5);
        let client = OpenAiClient::new(cfg);
        let p = client.build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["temperature"], json!(0.5));
    }

    #[test]
    fn payload_omits_temperature_when_unset() {
        let client = OpenAiClient::new(ModelConfig::fallback());
        let p = client.build_payload(&[ChatMessage::user("hi")]);
        assert!(p.get("temperature").is_none());
    }

    #[test]
    fn payload_merges_provider_extra_body() {
        let mut cfg = ModelConfig::fallback();
        cfg.extra_body.insert(
            "venice_parameters".to_string(),
            json!({"disable_thinking": true}),
        );
        let client = OpenAiClient::new(cfg);
        let p = client.build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["venice_parameters"]["disable_thinking"], json!(true));
    }

    #[test]
    fn only_claudes_thinking_through_antigravity_hangs_on_making_its_own_call() {
        // The app sends that model's thinking back there, and a tool loop has
        // to open on it (docs/providers/antigravity.md *Thought signatures*):
        // one that opened on the app's call would think through none of it.
        // Elsewhere there is no thought to lose. The Messages wire sends none
        // back, so a budgeted Claude (Haiku 4.5) stops thinking at a skill's
        // result whoever called for it (docs/input/slash-skills.md *When the
        // name is sent alone*).
        use crate::llm::WireApi;
        use crate::llm::reasoning::{ReasoningEffort, ThinkingMode};
        let takes = |wire, model: &str, thinking| {
            let mut cfg = ModelConfig::fallback();
            cfg.wire_api = wire;
            cfg.model = model.to_string();
            cfg.thinking = thinking;
            OpenAiClient::new(cfg).takes_app_calls()
        };
        let on = Some(ThinkingMode::On);
        let high = Some(ThinkingMode::Effort(ReasoningEffort::High));
        assert!(!takes(WireApi::CloudCode, "claude-opus-4-6-thinking", on));
        assert!(!takes(WireApi::CloudCode, "claude-opus-4-6-thinking", high));
        assert!(takes(
            WireApi::CloudCode,
            "claude-opus-4-6-thinking",
            Some(ThinkingMode::Off)
        ));
        assert!(takes(WireApi::CloudCode, "claude-opus-4-6-thinking", None));
        assert!(takes(WireApi::CloudCode, "claude-sonnet-4-6", on));
        assert!(takes(WireApi::CloudCode, "gemini-3.1-pro", high));
        assert!(takes(WireApi::Anthropic, "claude-haiku-4-5", on));
        assert!(takes(WireApi::Anthropic, "claude-opus-4-8", high));
        assert!(takes(WireApi::Chat, "anthropic/claude-haiku-4.5", on));
        assert!(takes(WireApi::Responses, "gpt-5.5", high));
    }

    #[test]
    fn payload_carries_the_reasoning_effort() {
        use crate::llm::reasoning::{ReasoningEffort, ThinkingMode};
        let mut cfg = ModelConfig::fallback();
        cfg.thinking = Some(ThinkingMode::Effort(ReasoningEffort::High));
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["reasoning"], json!({"effort": "high"}));
        assert!(
            p.get("venice_parameters").is_none(),
            "no venice table is invented for a provider without one"
        );
    }

    #[test]
    fn payload_disables_reasoning_when_off() {
        use crate::llm::reasoning::ThinkingMode;
        let mut cfg = ModelConfig::fallback();
        cfg.thinking = Some(ThinkingMode::Off);
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["reasoning"], json!({"enabled": false}));
    }

    #[test]
    fn payload_sends_nothing_for_thinking_on() {
        // On = the model's own default: no reasoning key at all.
        use crate::llm::reasoning::ThinkingMode;
        let mut cfg = ModelConfig::fallback();
        cfg.thinking = Some(ThinkingMode::On);
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert!(p.get("reasoning").is_none());
    }

    #[test]
    fn payload_omits_reasoning_when_no_mode_is_set() {
        let p =
            OpenAiClient::new(ModelConfig::fallback()).build_payload(&[ChatMessage::user("hi")]);
        assert!(p.get("reasoning").is_none());
    }

    #[test]
    fn a_venice_provider_gets_disable_thinking_toggled_with_the_mode() {
        // Venice ignores `reasoning.enabled` — `venice_parameters.
        // disable_thinking` is the toggle it honours. A provider carrying a
        // venice_parameters table (the Venice-family marker) gets it set to
        // match the mode, other table keys preserved; and a stale
        // file-configured `disable_thinking: true` must not silently veto an
        // effort the footer claims is active.
        use crate::llm::reasoning::{ReasoningEffort, ThinkingMode};
        let mut cfg = ModelConfig::fallback();
        cfg.extra_body.insert(
            "venice_parameters".to_string(),
            json!({"include_venice_system_prompt": false, "disable_thinking": true}),
        );
        cfg.thinking = Some(ThinkingMode::Effort(ReasoningEffort::Medium));
        let p = OpenAiClient::new(cfg.clone()).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["reasoning"], json!({"effort": "medium"}));
        assert_eq!(p["venice_parameters"]["disable_thinking"], json!(false));
        assert_eq!(
            p["venice_parameters"]["include_venice_system_prompt"],
            json!(false),
            "the table's other keys survive"
        );

        cfg.thinking = Some(ThinkingMode::Off);
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["reasoning"], json!({"enabled": false}));
        assert_eq!(p["venice_parameters"]["disable_thinking"], json!(true));
    }

    #[test]
    fn without_a_mode_the_file_configured_venice_table_passes_through() {
        // No thinking mode (an unknown/non-reasoning model): the provider's
        // kwargs are forwarded untouched, as before.
        let mut cfg = ModelConfig::fallback();
        cfg.extra_body.insert(
            "venice_parameters".to_string(),
            json!({"disable_thinking": true}),
        );
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["venice_parameters"]["disable_thinking"], json!(true));
        assert!(p.get("reasoning").is_none());
    }

    #[test]
    fn the_shipped_venice_provider_sends_the_proxys_request_to_venice_itself() {
        // The direct Venice provider is the Agent Zero proxy's twin
        // (`docs/providers/venice.md`). Resolved through the shipped file exactly as the
        // boundary resolves it, its request must carry everything the
        // proxy's does — the `venice_parameters` table with
        // `disable_thinking` synced to the mode, the session's
        // `prompt_cache_key` (Venice's own cache-affinity hint) — and nothing
        // Venice rejects: OpenRouter's `session_id` is an unrecognised key
        // there. Only the endpoint moves.
        use crate::llm::reasoning::ThinkingMode;
        use crate::llm::{ProvidersFile, Selection};
        let file = ProvidersFile::builtin();
        let resolve = |provider_id: &str| {
            file.model_config(&Selection {
                provider_id: provider_id.to_string(),
                model: "qwen3-235b".to_string(),
                api_key: Some("key".to_string()),
                thinking: Some(ThinkingMode::Off),
                cache_key: Some("alter-zero-7".to_string()),
                service_tier: None,
                ..Selection::default()
            })
            .expect("shipped")
        };
        let venice = OpenAiClient::new(resolve("venice"));
        assert_eq!(
            venice.endpoint(),
            "https://api.venice.ai/api/v1/chat/completions"
        );
        let direct = venice.build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(direct["venice_parameters"]["disable_thinking"], json!(true));
        assert_eq!(
            direct["venice_parameters"]["include_venice_system_prompt"],
            json!(false)
        );
        assert_eq!(direct["prompt_cache_key"], json!("alter-zero-7"));
        assert!(
            direct.get("session_id").is_none(),
            "Venice rejects unknown body keys"
        );
        // Byte-for-byte the proxy's request body: the two providers differ
        // only in where it goes.
        let proxy = OpenAiClient::new(resolve("a0_venice"));
        assert_eq!(direct, proxy.build_payload(&[ChatMessage::user("hi")]));
        assert_eq!(
            proxy.endpoint(),
            "https://llm.agent-zero.ai/v1/chat/completions"
        );
    }

    #[test]
    fn payload_asks_for_the_streamed_usage_frame() {
        // The standard OpenAI `stream_options.include_usage` — both shipped
        // providers honour it, delivering the final usage frame the app snaps
        // its token tally to (docs/llm/prompt-caching.md).
        let p =
            OpenAiClient::new(ModelConfig::fallback()).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["stream_options"], json!({"include_usage": true}));
    }

    #[test]
    fn a_provider_drops_the_request_fields_its_server_refuses() {
        // `drop_params` (docs/providers/user-providers.md): a strict server refuses a
        // field every request carries, and a kwarg can only replace it — so
        // the named fields come out last, after the kwargs and the thinking
        // mode have had their say. `stream` stays whatever the list says.
        use crate::llm::{ReasoningEffort, ThinkingMode};
        let mut cfg = ModelConfig::fallback();
        cfg.cache_key = Some("alter-zero-42".to_string());
        cfg.thinking = Some(ThinkingMode::Effort(ReasoningEffort::High));
        cfg.extra_body
            .insert("safe_prompt".to_string(), json!(false));
        cfg.drop_params = [
            "prompt_cache_key",
            "stream_options",
            "reasoning",
            "safe_prompt",
            "stream",
        ]
        .map(str::to_string)
        .to_vec();
        let p = OpenAiClient::new(cfg.clone()).build_payload(&[ChatMessage::user("hi")]);
        for dropped in [
            "prompt_cache_key",
            "stream_options",
            "reasoning",
            "safe_prompt",
        ] {
            assert!(p.get(dropped).is_none(), "{dropped} was sent: {p}");
        }
        assert_eq!(p["stream"], json!(true));
        assert_eq!(p["model"], json!("gpt-4o-mini"));
        assert_eq!(p["messages"][0]["content"], json!("hi"));
        // GitHub Copilot's spelling of the mode takes the same exit.
        cfg.auth = super::super::AuthScheme::GithubCopilot;
        cfg.drop_params = vec!["reasoning_effort".to_string()];
        let copilot = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert!(copilot.get("reasoning_effort").is_none(), "{copilot}");
    }

    #[test]
    fn a_provider_kwarg_can_override_stream_options() {
        // extra_body merges after the base payload, so a provider whose shim
        // chokes on stream_options can override it from providers.toml.
        let mut cfg = ModelConfig::fallback();
        cfg.extra_body
            .insert("stream_options".to_string(), serde_json::Value::Null);
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["stream_options"], serde_json::Value::Null);
    }

    #[test]
    fn payload_marks_cache_breakpoints_for_an_explicit_caching_model() {
        // An anthropic/ model via an OpenRouter-style aggregator only caches
        // marked blocks: the wire messages carry the ephemeral breakpoints
        // (system + frontier — the pure placement is cache.rs's, this test
        // pins the builder wiring). See docs/llm/prompt-caching.md.
        let mut cfg = ModelConfig::fallback();
        cfg.model = "anthropic/claude-haiku-4.5".to_string();
        let p = OpenAiClient::new(cfg)
            .build_payload(&[ChatMessage::system("persona"), ChatMessage::user("hi")]);
        assert_eq!(
            p["messages"][0]["content"][0]["cache_control"],
            json!({"type": "ephemeral"}),
            "the system prompt carries a breakpoint: {p}"
        );
        assert_eq!(
            p["messages"][1]["content"][0]["cache_control"],
            json!({"type": "ephemeral"}),
            "the frontier carries a breakpoint: {p}"
        );
    }

    #[test]
    fn a_keyless_servers_publisher_model_id_gets_no_cache_breakpoints() {
        // LM Studio names its models `publisher/model` — `qwen/qwen3-8b` is
        // the aggregator spelling the sniff reads as explicit caching. A
        // server the user runs bills no prompt cache for a breakpoint to buy,
        // so its messages keep the plain form (docs/providers/local-models.md).
        let mut cfg = ModelConfig::fallback();
        cfg.auth = crate::llm::AuthScheme::OptionalKey;
        cfg.api_base = "http://127.0.0.1:1234/v1".to_string();
        cfg.model = "qwen/qwen3-8b".to_string();
        let p = OpenAiClient::new(cfg)
            .build_payload(&[ChatMessage::system("persona"), ChatMessage::user("hi")]);
        assert_eq!(p["messages"][0]["content"], json!("persona"), "{p}");
        assert_eq!(p["messages"][1]["content"], json!("hi"), "{p}");
    }

    #[test]
    fn payload_leaves_messages_plain_for_implicit_caching_models() {
        // OpenAI/Venice-style models cache automatically — their messages
        // stay the classic bare-string form, byte-identical to before.
        let p = OpenAiClient::new(ModelConfig::fallback())
            .build_payload(&[ChatMessage::system("persona"), ChatMessage::user("hi")]);
        assert_eq!(p["messages"][0]["content"], json!("persona"));
        assert_eq!(p["messages"][1]["content"], json!("hi"));
    }

    #[test]
    fn payload_carries_the_cache_key_as_prompt_cache_key() {
        // The per-session affinity key rides the standard OpenAI
        // `prompt_cache_key` (verified accepted by OpenRouter and Venice) so
        // repeats hit the same warm cache. No OpenRouter-only `session_id`
        // for a non-OpenRouter base — Venice rejects unknown keys.
        let mut cfg = ModelConfig::fallback();
        cfg.cache_key = Some("alter-zero-42".to_string());
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["prompt_cache_key"], json!("alter-zero-42"));
        assert!(
            p.get("session_id").is_none(),
            "session_id is OpenRouter-only: {p}"
        );
    }

    #[test]
    fn an_openrouter_base_also_gets_the_session_id() {
        // OpenRouter routes a model across several upstream providers; its
        // `session_id` pins the session to one so cache writes are readable.
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://openrouter.ai/api/v1".to_string();
        cfg.cache_key = Some("alter-zero-42".to_string());
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["prompt_cache_key"], json!("alter-zero-42"));
        assert_eq!(p["session_id"], json!("alter-zero-42"));
    }

    #[test]
    fn payload_omits_affinity_fields_without_a_cache_key() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://openrouter.ai/api/v1".to_string();
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert!(p.get("prompt_cache_key").is_none());
        assert!(p.get("session_id").is_none());
    }

    // --- GitHub Copilot's payload shape (docs/providers/copilot.md) ---

    #[test]
    fn a_copilot_payload_carries_no_affinity_key() {
        // Copilot's proxy answers an unrecognised request shape with
        // `model_not_supported` — an error that blames the model — and its own
        // caching is server-side, so the affinity key buys nothing worth that.
        let mut cfg = ModelConfig::fallback();
        cfg.auth = crate::llm::AuthScheme::GithubCopilot;
        cfg.cache_key = Some("alter-zero-42".to_string());
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert!(p.get("prompt_cache_key").is_none(), "{p}");
        assert!(p.get("session_id").is_none(), "{p}");
    }

    /// The `x-initiator` header a request `client` builds over `messages`
    /// carries.
    fn initiator_of(client: &OpenAiClient, messages: &[ChatMessage]) -> Option<String> {
        let req = client
            .copilot_request_headers(
                reqwest::blocking::Client::new().post("https://example.test/"),
                messages,
            )
            .build()
            .expect("a request builds");
        req.headers()
            .get("x-initiator")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }

    #[test]
    fn a_side_request_is_billed_as_the_agents_own_on_copilot() {
        // The thread title is asked beside every user message, and its one
        // request closes on a user message of the app's making: marked the
        // user's, Copilot would bill a second premium request for a message
        // already paid for (docs/providers/copilot.md).
        let mut cfg = ModelConfig::fallback();
        cfg.auth = crate::llm::AuthScheme::GithubCopilot;
        let asked = [
            ChatMessage::system("name it"),
            ChatMessage::user("who won?"),
        ];
        assert_eq!(
            initiator_of(&OpenAiClient::new(cfg.clone()), &asked).as_deref(),
            Some("user"),
            "a round the user's text closes is theirs"
        );
        assert_eq!(
            initiator_of(&OpenAiClient::new(cfg).as_side_request(), &asked).as_deref(),
            Some("agent")
        );
    }

    // --- the ChatGPT backend's per-request headers (docs/providers/chatgpt.md) ---

    /// The headers a request built for `cfg` carries, by name.
    fn built_header(cfg: ModelConfig, name: &str) -> Option<String> {
        let client = OpenAiClient::new(cfg);
        let req = client
            .chatgpt_request_headers(reqwest::blocking::Client::new().post("https://example.test/"))
            .build()
            .expect("a request builds");
        req.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    }

    #[test]
    fn a_chatgpt_request_carries_the_session_headers_its_backend_caches_on() {
        // The body's `prompt_cache_key` is not what chatgpt.com keys its
        // prompt cache on (verified live: 0 cached tokens on an identical
        // 6.7k prefix without these, 6.4k with them). The session key rides
        // Codex's two header names.
        let mut cfg = ModelConfig::fallback();
        cfg.auth = crate::llm::AuthScheme::ChatGptCodex;
        cfg.cache_key = Some("alter-zero-42".to_string());
        assert_eq!(
            built_header(cfg.clone(), "session_id").as_deref(),
            Some("alter-zero-42")
        );
        assert_eq!(
            built_header(cfg, "conversation_id").as_deref(),
            Some("alter-zero-42")
        );
    }

    #[test]
    fn an_ordinary_provider_gets_no_session_headers() {
        // A pasted-key provider keys on the body's `prompt_cache_key`; a
        // header it never asked for is a header a strict shim can refuse.
        let mut cfg = ModelConfig::fallback();
        cfg.cache_key = Some("alter-zero-42".to_string());
        assert_eq!(built_header(cfg.clone(), "session_id"), None);
        assert_eq!(built_header(cfg, "conversation_id"), None);
    }

    #[test]
    fn a_copilot_payload_spells_reasoning_as_a_top_level_effort() {
        // Not the `reasoning` object every other provider here takes — and
        // *instead of* it, since the object is an unknown field there.
        let mut cfg = ModelConfig::fallback();
        cfg.auth = crate::llm::AuthScheme::GithubCopilot;
        cfg.thinking = Some(crate::llm::ThinkingMode::Effort(
            crate::llm::ReasoningEffort::High,
        ));
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["reasoning_effort"], json!("high"));
        assert!(p.get("reasoning").is_none(), "{p}");
    }

    #[test]
    fn a_copilot_payload_omits_reasoning_when_it_is_off_or_default() {
        // Reasoning is opt-in on Copilot: On means the model's own default and
        // Off is the absence of the parameter, so neither sends one.
        for mode in [crate::llm::ThinkingMode::On, crate::llm::ThinkingMode::Off] {
            let mut cfg = ModelConfig::fallback();
            cfg.auth = crate::llm::AuthScheme::GithubCopilot;
            cfg.thinking = Some(mode);
            let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
            assert!(p.get("reasoning_effort").is_none(), "{mode:?}: {p}");
            assert!(p.get("reasoning").is_none(), "{mode:?}: {p}");
        }
    }

    #[test]
    fn an_ordinary_providers_payload_is_unchanged_by_the_copilot_branch() {
        let mut cfg = ModelConfig::fallback();
        cfg.cache_key = Some("alter-zero-42".to_string());
        cfg.thinking = Some(crate::llm::ThinkingMode::Effort(
            crate::llm::ReasoningEffort::High,
        ));
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["prompt_cache_key"], json!("alter-zero-42"));
        assert_eq!(p["reasoning"], json!({"effort": "high"}));
        assert!(p.get("reasoning_effort").is_none(), "{p}");
    }

    #[test]
    fn a_reasoning_effort_provider_hears_the_level_as_a_top_level_string() {
        // OmniRoute's route to Claude models reads only `reasoning_effort`
        // and ignores the object, so a provider declaring it gets the level
        // there *instead of* the object, never beside it — and Off spelled
        // `none`, OpenAI's word for it (docs/providers/user-providers.md).
        use crate::llm::{ReasoningEffort, ReasoningParam, ThinkingMode};
        for (mode, sent) in [
            (ThinkingMode::Effort(ReasoningEffort::XHigh), Some("xhigh")),
            (ThinkingMode::Off, Some("none")),
            (ThinkingMode::On, None),
        ] {
            let mut cfg = ModelConfig::fallback();
            cfg.reasoning_param = ReasoningParam::ReasoningEffort;
            cfg.thinking = Some(mode);
            let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
            assert_eq!(
                p.get("reasoning_effort").and_then(|v| v.as_str()),
                sent,
                "{mode:?}: {p}"
            );
            assert!(p.get("reasoning").is_none(), "{mode:?}: {p}");
        }
    }

    // --- a lost connection, as the transport sees it (docs/llm/offline.md) ---

    /// A loopback port nothing listens on: the kernel refuses a connect to it
    /// at once.
    fn refused_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn no_proxy_client() -> reqwest::blocking::Client {
        reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
    }

    /// A send that fails before any socket is opened — an unsupported scheme —
    /// so the failure is a transport error `reqwest` does not blame on the
    /// connect, the shape a streamed body's refused connect takes.
    fn non_connect_failure(client: &reqwest::blocking::Client) -> reqwest::Error {
        client.get("ftp://127.0.0.1/x").send().unwrap_err()
    }

    #[test]
    fn a_streamed_request_to_a_refused_port_is_unreachable() {
        // The smoke suite's finding: with a streamed body, a refused connect
        // surfaces from `reqwest` as the body pipe's "send failed because
        // receiver is gone" — a body error, not a connect error — so the
        // transport has to ask the host itself.
        let port = refused_port();
        let client = no_proxy_client();
        let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
        let body = b"{\"model\":\"m\"}".to_vec();
        let len = body.len() as u64;
        let req = client.post(&url).body(reqwest::blocking::Body::sized(
            std::io::Cursor::new(body),
            len,
        ));
        let (tx, rx) = std::sync::mpsc::channel();
        run_transport(
            req,
            &tx,
            &Reachability::new(client, &url),
            &Mutex::default(),
        );
        match rx.recv() {
            Ok(Err(LlmError::Unreachable { host, .. })) => {
                assert_eq!(host, format!("127.0.0.1:{port}"));
            }
            other => panic!("expected Unreachable, got {other:?}"),
        }
    }

    #[test]
    fn a_send_failure_on_a_host_that_answers_keeps_the_plain_transport_error() {
        // A host that answers the probe — here a listener replying 404 to
        // anything — is not an outage, whatever the send failed with.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                );
            }
        });
        let client = no_proxy_client();
        let error = non_connect_failure(&client);
        let reach = Reachability::new(
            client,
            &format!("http://127.0.0.1:{port}/v1/chat/completions"),
        );
        let classified = reach.classify(&error);
        assert!(
            matches!(classified, LlmError::Http(_)),
            "a reachable host keeps the bounded retry: {classified:?}"
        );
    }

    #[test]
    fn a_send_failure_whose_host_cannot_be_reached_is_unreachable() {
        let port = refused_port();
        let client = no_proxy_client();
        let error = non_connect_failure(&client);
        let reach = Reachability::new(
            client,
            &format!("http://127.0.0.1:{port}/v1/chat/completions"),
        );
        match reach.classify(&error) {
            LlmError::Unreachable { host, message } => {
                assert_eq!(host, format!("127.0.0.1:{port}"));
                assert!(
                    message.to_ascii_lowercase().contains("refused"),
                    "the probe's own cause is what the user reads: {message}"
                );
            }
            other => panic!("expected Unreachable, got {other:?}"),
        }
    }

    #[test]
    fn a_connect_failure_needs_no_probe() {
        // `reqwest` blamed the connect itself: classified at once, with the
        // request's own cause chain, and nothing asked of the host.
        let port = refused_port();
        let client = no_proxy_client();
        let url = format!("http://127.0.0.1:{port}/v1/models");
        let error = client.get(&url).send().unwrap_err();
        assert!(error.is_connect(), "the fixture is a connect failure");
        let reach = Reachability::new(client, &url);
        match reach.classify(&error) {
            LlmError::Unreachable { host, message } => {
                assert_eq!(host, format!("127.0.0.1:{port}"));
                assert!(message.contains("/v1/models"), "{message}");
            }
            other => panic!("expected Unreachable, got {other:?}"),
        }
    }

    #[test]
    fn a_refused_local_ollama_is_advice_but_a_remote_one_is_waited_for() {
        // `docs/llm/offline.md`: a server on this machine that is not running is
        // `ollama serve` to start, surfaced on the bounded retry; a host
        // elsewhere that cannot be reached is the network, waited for.
        let unreachable = |host: &str| LlmError::Unreachable {
            host: host.to_string(),
            message: "client error (Connect): tcp connect error: Connection refused (os error 111)"
                .to_string(),
        };
        let mut local = ModelConfig::fallback();
        local.wire_api = super::super::WireApi::Ollama;
        local.api_base = "http://127.0.0.1:11434".to_string();
        let explained = OpenAiClient::new(local).explain(unreachable("127.0.0.1:11434"));
        assert!(
            matches!(&explained, LlmError::Http(advice) if advice.contains("ollama serve")),
            "{explained:?}"
        );
        let mut remote = ModelConfig::fallback();
        remote.wire_api = super::super::WireApi::Ollama;
        remote.api_base = "https://ollama.com".to_string();
        let kept = OpenAiClient::new(remote).explain(unreachable("ollama.com"));
        assert!(matches!(kept, LlmError::Unreachable { .. }), "{kept:?}");
    }

    #[test]
    fn a_refused_local_keyless_server_is_advice_but_a_proxy_or_a_remote_one_is_waited_for() {
        // docs/llm/offline.md: LM Studio closed is a server to start, said the
        // way the /login test says it, on the bounded retry. The same server
        // on another machine is the network, and a keyed provider on
        // localhost is a forwarding proxy that comes back by itself (smoke
        // Phase 129): both keep the wait.
        let unreachable = |host: &str| LlmError::Unreachable {
            host: host.to_string(),
            message: "client error (Connect): tcp connect error: Connection refused (os error 111)"
                .to_string(),
        };
        let keyless = |base: &str| {
            let mut cfg = ModelConfig::fallback();
            cfg.provider_name = "LM Studio".to_string();
            cfg.auth = crate::llm::AuthScheme::OptionalKey;
            cfg.api_base = base.to_string();
            cfg
        };
        let explained = OpenAiClient::new(keyless("http://127.0.0.1:1234/v1"))
            .explain(unreachable("127.0.0.1:1234"));
        assert!(
            matches!(&explained, LlmError::Http(advice)
                if advice == "Nothing is answering at 127.0.0.1:1234 — is LM Studio's server running?"),
            "{explained:?}"
        );
        let remote = OpenAiClient::new(keyless("http://gpu-box:1234/v1"))
            .explain(unreachable("gpu-box:1234"));
        assert!(matches!(remote, LlmError::Unreachable { .. }), "{remote:?}");
        let mut proxy = ModelConfig::fallback();
        proxy.api_base = "http://127.0.0.1:8080/v1".to_string();
        let kept = OpenAiClient::new(proxy).explain(unreachable("127.0.0.1:8080"));
        assert!(matches!(kept, LlmError::Unreachable { .. }), "{kept:?}");
    }

    #[test]
    fn a_keyless_servers_refusals_are_explained_but_a_keyed_ones_pass_through() {
        // docs/providers/local-models.md: LM Studio's prompt longer than the loaded
        // context, sent inside the stream, becomes advice to raise it; a
        // pasted-key provider's own words stand.
        let overflow = || LlmError::Api {
            status: 0,
            body: "The number of tokens to keep from the initial prompt is greater than the \
                   context length."
                .to_string(),
        };
        let mut local = ModelConfig::fallback();
        local.provider_name = "LM Studio".to_string();
        local.auth = crate::llm::AuthScheme::OptionalKey;
        local.api_base = "http://127.0.0.1:1234/v1".to_string();
        local.model = "qwen/qwen3-8b".to_string();
        let explained = OpenAiClient::new(local).explain(overflow()).to_string();
        assert!(
            explained.starts_with("qwen/qwen3-8b is loaded with a context window too small"),
            "{explained}"
        );
        assert!(explained.contains("lms load qwen/qwen3-8b"), "{explained}");

        let kept = OpenAiClient::new(ModelConfig::fallback()).explain(overflow());
        assert_eq!(kept.to_string(), overflow().to_string());
    }

    #[test]
    fn only_a_copilot_config_has_its_failures_rewritten() {
        let raw = r#"{"error":{"message":"The requested model is not supported.",
            "code":"model_not_supported"}}"#;
        let failure = || LlmError::Api {
            status: 400,
            body: raw.to_string(),
        };
        // Every other provider's error passes through byte-for-byte — its own
        // body is the best account of what went wrong.
        let mut plain = ModelConfig::fallback();
        plain.model = "gpt-4o-mini".to_string();
        let through = OpenAiClient::new(plain).explain(failure());
        assert_eq!(through.to_string(), failure().to_string());

        // Copilot's gets the sentence, naming the model it refused.
        let mut copilot = ModelConfig::fallback();
        copilot.auth = crate::llm::AuthScheme::GithubCopilot;
        copilot.model = "claude-sonnet-4.6".to_string();
        let explained = OpenAiClient::new(copilot).explain(failure()).to_string();
        assert!(explained.contains("claude-sonnet-4.6"), "{explained}");
        assert!(explained.contains("/model"), "{explained}");
    }

    #[test]
    fn a_pasted_cline_key_s_refusal_is_explained_as_the_key() {
        // The live API's 401 for a bad key is worded for Cline's own client
        // ("…the latest version of Cline…") — on a pasted key it means the
        // key (`docs/providers/cline.md`).
        let body = r#"{"error":"Unauthorized: Please make sure you're using the latest version of Cline and re-authenticate your Cline account."}"#;
        let failure = || LlmError::Api {
            status: 401,
            body: body.to_string(),
        };
        let cline = crate::llm::ProvidersFile::builtin()
            .model_config(&crate::llm::config::Selection {
                provider_id: "cline".to_string(),
                model: "deepseek/deepseek-v4.1-flash".to_string(),
                ..crate::llm::config::Selection::default()
            })
            .expect("shipped");
        assert_eq!(cline.auth, crate::llm::AuthScheme::ApiKey);
        let explained = OpenAiClient::new(cline).explain(failure()).to_string();
        assert!(explained.contains("API key"), "{explained}");
        assert!(
            !explained.contains("latest version of Cline"),
            "{explained}"
        );
        // Another provider's key meeting the same words keeps them.
        let plain = OpenAiClient::new(ModelConfig::fallback()).explain(failure());
        assert_eq!(plain.to_string(), failure().to_string());
    }

    #[test]
    fn a_pasted_meta_key_refused_in_chat_says_what_to_do() {
        let cfg = ModelConfig {
            provider_id: "meta".into(),
            api_base: "https://api.meta.ai/v1".into(),
            api_key: Some("LLM_1_mistyped".into()),
            wire_api: crate::llm::WireApi::Responses,
            ..ModelConfig::default()
        };
        let refused = OpenAiClient::new(cfg)
            .explain(LlmError::Api {
                status: 401,
                body: r#"{"error":{"code":"invalid_api_key","message":"Unauthorized","param":null,"type":"authentication_error"}}"#.into(),
            })
            .to_string();
        assert!(refused.contains("Meta refused this API key"), "{refused}");
        assert!(!refused.contains("authentication_error"), "{refused}");
    }

    #[test]
    fn meta_muse_rejected_inference_key_is_different_from_an_expired_sign_in() {
        let cfg = ModelConfig {
            auth: crate::llm::AuthScheme::MetaMuse,
            api_key: Some("test-identity".into()),
            ..ModelConfig::default()
        };
        let client = OpenAiClient::new(cfg);
        let refused = client
            .explain(LlmError::Api {
                status: 401,
                body: r#"{"error":{"code":"invalid_api_key","message":"Unauthorized"}}"#.into(),
            })
            .to_string();
        assert!(refused.contains("send your message again"), "{refused}");
        assert!(!refused.contains("test-identity"));
    }

    #[test]
    fn an_xai_sign_in_s_refusals_name_what_to_do() {
        // xAI's refusals that matter are 403s in a `{code, error}` envelope,
        // each wanting a different answer (`docs/providers/xai.md`).
        let mut cfg = ModelConfig::fallback();
        cfg.auth = crate::llm::AuthScheme::XaiGrok;
        let client = OpenAiClient::new(cfg);
        let refused = |error: &str| LlmError::Api {
            status: 403,
            body: serde_json::json!({
                "code": "The caller does not have permission to execute the specified operation",
                "error": error,
            })
            .to_string(),
        };
        let stale = client
            .explain(refused(
                "The OAuth2 access token could not be validated. [WKE=unauthenticated:bad-credentials]",
            ))
            .to_string();
        assert!(stale.contains("send your message again"), "{stale}");
        let unsubscribed = client
            .explain(refused(
                "You have either run out of available resources or do not have an active Grok \
                 subscription. Manage subscriptions at https://grok.com",
            ))
            .to_string();
        assert!(
            unsubscribed.contains("no active Grok subscription"),
            "{unsubscribed}"
        );
        assert!(!unsubscribed.contains("\"code\""), "{unsubscribed}");
        // The stream's own failure, status-less, is read the same way.
        let in_band = client
            .explain(LlmError::Api {
                status: 0,
                body: "You do not have an active Grok subscription".to_string(),
            })
            .to_string();
        assert!(in_band.contains("grok.com/?_s=usage"), "{in_band}");
        // And a pasted-key provider meeting the same words keeps them.
        let plain = OpenAiClient::new(ModelConfig::fallback())
            .explain(refused("You do not have an active Grok subscription"));
        assert!(plain.to_string().contains("\"code\""), "{plain}");
    }

    #[test]
    fn a_copilot_failure_we_cannot_explain_keeps_its_own_body() {
        let failure = LlmError::Api {
            status: 500,
            body: r#"{"error":{"message":"upstream exploded"}}"#.to_string(),
        };
        let mut cfg = ModelConfig::fallback();
        cfg.auth = crate::llm::AuthScheme::GithubCopilot;
        let out = OpenAiClient::new(cfg).explain(failure).to_string();
        assert!(out.contains("upstream exploded"), "{out}");
    }

    #[test]
    fn sse_data_strips_the_prefix_and_optional_space() {
        assert_eq!(sse_data("data: hello\n"), Some("hello"));
        assert_eq!(sse_data("data:hello\n"), Some("hello"));
        assert_eq!(sse_data("data: [DONE]\n"), Some("[DONE]"));
    }

    #[test]
    fn sse_data_ignores_non_data_lines() {
        assert_eq!(sse_data(": keep-alive\n"), None);
        assert_eq!(sse_data("event: message\n"), None);
        assert_eq!(sse_data("\n"), None);
    }

    #[test]
    fn parse_sse_data_reads_content_delta() {
        let (c, r) = parse_sse_data(r#"{"choices":[{"delta":{"content":"Hi"}}]}"#);
        assert_eq!(c, "Hi");
        assert!(r.is_empty());
    }

    #[test]
    fn parse_sse_data_reads_native_reasoning() {
        let (c, r) = parse_sse_data(r#"{"choices":[{"delta":{"reasoning_content":"hmm"}}]}"#);
        assert!(c.is_empty());
        assert_eq!(r, "hmm");
    }

    #[test]
    fn parse_sse_data_reads_the_reasoning_alias() {
        let (_c, r) = parse_sse_data(r#"{"choices":[{"delta":{"reasoning":"why"}}]}"#);
        assert_eq!(r, "why");
    }

    #[test]
    fn parse_sse_data_falls_back_to_message_for_non_streaming() {
        let (c, _r) = parse_sse_data(r#"{"choices":[{"message":{"content":"full"}}]}"#);
        assert_eq!(c, "full");
    }

    #[test]
    fn parse_sse_data_of_garbage_is_empty_not_a_panic() {
        assert_eq!(parse_sse_data("not json"), (String::new(), String::new()));
        assert_eq!(parse_sse_data("{}"), (String::new(), String::new()));
    }

    /// Run a line's bytes through `process_sse_line`, collecting emitted deltas.
    /// One streamed tool-call piece under slot `index`.
    fn fragment(index: usize, name: &str, arguments: &str) -> ToolCallFragment {
        ToolCallFragment {
            index,
            name: name.to_string(),
            arguments: arguments.to_string(),
        }
    }

    fn drive_line(line: &str) -> (SseStep, Vec<Delta>) {
        let mut splitter = ThinkingSplitter::new();
        let mut tools = ToolCallAccumulator::default();
        let mut finish = None;
        let mut usage = None;
        let mut out = Vec::new();
        let step = process_sse_line(
            line.as_bytes(),
            &mut splitter,
            &mut tools,
            &mut finish,
            &mut usage,
            &mut None,
            &mut |d| out.push(d),
        );
        (step, out)
    }

    #[test]
    fn process_sse_line_emits_a_content_delta() {
        let (step, deltas) = drive_line(r#"data: {"choices":[{"delta":{"content":"Hi"}}]}"#);
        assert!(matches!(step, SseStep::Continue));
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].response, "Hi");
    }

    #[test]
    fn process_sse_line_reports_the_done_sentinel() {
        let (step, deltas) = drive_line("data: [DONE]");
        assert!(matches!(step, SseStep::Done), "the caller stops on [DONE]");
        assert!(deltas.is_empty());
    }

    #[test]
    fn process_sse_line_surfaces_an_in_band_error_frame() {
        // OpenRouter (and other aggregators) report a mid-stream failure as a
        // normal-looking `data:` frame carrying an "error" object, then end
        // the stream without [DONE]. Swallowing it turned a failed/truncated
        // stream into a silently "successful" turn.
        let (step, deltas) =
            drive_line(r#"data: {"error":{"message":"Provider returned error","code":429}}"#);
        let SseStep::Fail(err) = step else {
            panic!("an in-band error frame must fail the stream, got a pass-through");
        };
        assert!(deltas.is_empty());
        let shown = err.to_string();
        assert!(shown.contains("429"), "carries the code: {shown}");
        assert!(
            shown.contains("Provider returned error"),
            "carries the message: {shown}"
        );
    }

    #[test]
    fn a_bare_string_frame_is_the_servers_error_not_a_skipped_line() {
        // LM Studio reports a prompt longer than the context it loaded the
        // model with as a frame that is only a JSON string, then ends the
        // stream. Skipped, it ended the turn with no reply and no error.
        let (step, deltas) = drive_line(
            r#"data: "The number of tokens to keep from the initial prompt is greater than the context length.""#,
        );
        let SseStep::Fail(LlmError::Api { status, body }) = step else {
            panic!("a bare string frame must fail the stream");
        };
        assert!(deltas.is_empty());
        assert_eq!(status, 0, "an in-band failure has no HTTP status");
        assert_eq!(
            body,
            "The number of tokens to keep from the initial prompt is greater than the context length."
        );
    }

    #[test]
    fn an_error_named_by_a_string_fails_the_stream_too() {
        let (step, _deltas) = drive_line(r#"data: {"error":"Model unloaded."}"#);
        let SseStep::Fail(LlmError::Api { status: 0, body }) = step else {
            panic!("a string-valued error must fail the stream");
        };
        assert_eq!(body, "Model unloaded.");
    }

    #[test]
    fn a_frame_whose_error_is_null_is_an_ordinary_delta() {
        let (step, deltas) = drive_line(
            r#"data: {"error":null,"choices":[{"delta":{"content":"hi"},"finish_reason":null}]}"#,
        );
        assert!(matches!(step, SseStep::Continue), "not a failure");
        assert_eq!(deltas.len(), 1);
    }

    #[test]
    fn process_sse_line_in_band_error_with_a_string_code_still_fails() {
        let (step, _deltas) =
            drive_line(r#"data: {"error":{"message":"quota exhausted","code":"rate_limited"}}"#);
        let SseStep::Fail(err) = step else {
            panic!("expected a failure step");
        };
        assert!(err.to_string().contains("quota exhausted"));
    }

    #[test]
    fn process_sse_line_skips_non_data_and_empty_lines() {
        assert_eq!(drive_line(": keep-alive").1.len(), 0);
        assert_eq!(drive_line("").1.len(), 0);
        assert_eq!(drive_line(r#"data: {"choices":[]}"#).1.len(), 0);
    }

    #[test]
    fn process_sse_line_ignores_invalid_utf8() {
        let mut splitter = ThinkingSplitter::new();
        let mut tools = ToolCallAccumulator::default();
        let mut finish = None;
        let mut usage = None;
        let mut emitted = false;
        // A lone 0xFF byte after the prefix isn't valid UTF-8.
        let step = process_sse_line(
            &[b'd', b'a', b't', b'a', b':', 0xFF],
            &mut splitter,
            &mut tools,
            &mut finish,
            &mut usage,
            &mut None,
            &mut |_| {
                emitted = true;
            },
        );
        assert!(matches!(step, SseStep::Continue));
        assert!(!emitted);
    }

    #[test]
    fn process_sse_line_routes_reasoning_through_the_splitter() {
        let (_done, deltas) =
            drive_line(r#"data: {"choices":[{"delta":{"reasoning_content":"why"}}]}"#);
        assert_eq!(deltas.len(), 1);
        assert!(deltas[0].response.is_empty());
        assert_eq!(deltas[0].reasoning, "why");
    }

    #[test]
    fn process_sse_line_surfaces_tool_call_fragments_for_counting() {
        // A tool-call-only frame (no content/reasoning) must still emit a Delta
        // carrying the streamed name/arguments fragment, so the live token tally
        // ticks while the model *generates* the call (see docs/screen/status-indicator.md).
        let (step, deltas) = drive_line(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c","function":{"name":"bash","arguments":"{\"command\":"}}]}}]}"#,
        );
        assert!(matches!(step, SseStep::Continue));
        assert_eq!(deltas.len(), 1, "the frame surfaces one delta");
        assert!(deltas[0].response.is_empty(), "no visible reply text");
        assert!(deltas[0].reasoning.is_empty(), "not reasoning");
        assert_eq!(
            deltas[0].tool_calls,
            [fragment(0, "bash", r#"{"command":"#)],
            "the name + arguments piece rides under its call's slot"
        );
        assert_eq!(deltas[0].tool_calls[0].tally_text(), r#"bash{"command":"#);
    }

    #[test]
    fn process_sse_line_counts_an_argument_only_tool_fragment() {
        // A later fragment carries only more `arguments` (no name/id) — still
        // surfaced so its tokens count too.
        let (_step, deltas) = drive_line(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"ls\"}"}}]}}]}"#,
        );
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].tool_calls, [fragment(0, "", r#""ls"}"#)]);
    }

    #[test]
    fn parallel_calls_stream_their_pieces_under_distinct_slots() {
        // The preview needs to know WHICH call a piece belongs to
        // (docs/tools/write-streaming.md): each piece names the slot the
        // accumulator folded it into.
        let (_, deltas) = drain_queued(vec![
            Ok(br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"write","arguments":"{\"pa"}}]}}]}
data: {"choices":[{"delta":{"tool_calls":[{"index":1,"id":"b","function":{"name":"bash","arguments":"{}"}}]}}]}
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"x\"}"}}]}}]}
data: [DONE]
"#
            .to_vec()),
        ]);
        let pieces: Vec<ToolCallFragment> = deltas.into_iter().flat_map(|d| d.tool_calls).collect();
        assert_eq!(
            pieces,
            [
                fragment(0, "write", r#"{"pa"#),
                fragment(1, "bash", "{}"),
                fragment(0, "", r#"th":"x"}"#),
            ]
        );
    }

    #[test]
    fn a_reused_index_with_a_new_id_streams_under_a_slot_of_its_own() {
        // Gemini's OpenAI layer numbers every parallel call 0; the
        // accumulator already keeps them apart by id, and so must the pieces.
        let (_, deltas) = drain_queued(vec![
            Ok(br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"read","arguments":"{}"}}]}}]}
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"b","function":{"name":"write","arguments":"{"}}]}}]}
data: [DONE]
"#
            .to_vec()),
        ]);
        let slots: Vec<usize> = deltas
            .iter()
            .flat_map(|d| &d.tool_calls)
            .map(|piece| piece.index)
            .collect();
        assert_eq!(slots, [0, 1]);
    }

    #[test]
    fn payload_includes_the_tools_array_and_auto_choice_when_set() {
        let client =
            OpenAiClient::new(ModelConfig::fallback()).with_tools(crate::llm::tools::tool_specs());
        let p = client.build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["tool_choice"], json!("auto"));
        assert_eq!(
            p["tools"][0]["function"]["name"],
            crate::llm::tools::SHELL_TOOL
        );
        assert_eq!(
            p["tools"].as_array().unwrap().len(),
            crate::llm::tools::TOOL_NAMES.len()
        );
    }

    #[test]
    fn a_chat_request_to_xai_s_api_drops_the_schema_keywords_it_refuses() {
        // `pattern` and `format` break the grammar xAI builds for a tool
        // call's arguments on Chat Completions as on `/responses`, so a
        // pasted-key block on this wire is stripped the same way — and an
        // `enum`, slashes and all, is a constraint xAI honours, so it stays
        // (`docs/providers/xai.md` *The wire*).
        let tools = vec![json!({"type": "function", "function": {
            "name": "fetch",
            "description": "Fetch a page.",
            "parameters": {"type": "object", "properties": {
                "url": {"type": "string", "format": "uri"},
                "model": {"type": "string", "enum": ["meta-llama/Llama-3", "gpt2"]},
                "pattern": {"type": "string", "pattern": "^a"},
            }},
        }})];
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://api.x.ai/v1".to_string();
        let client = OpenAiClient::new(cfg).with_tools(tools.clone());
        let p = client.build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(
            p["tools"][0]["function"]["parameters"],
            json!({"type": "object", "properties": {
                "url": {"type": "string"},
                "model": {"type": "string", "enum": ["meta-llama/Llama-3", "gpt2"]},
                "pattern": {"type": "string"},
            }})
        );
        assert_eq!(p["tools"][0]["function"]["name"], "fetch");
        // The request's copy is stripped, never the client's own schemas.
        assert_eq!(client.tools, tools);
        // Any other host's request carries the schema as written.
        let plain = OpenAiClient::new(ModelConfig::fallback()).with_tools(tools);
        let p = plain.build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(
            p["tools"][0]["function"]["parameters"]["properties"]["url"]["format"],
            "uri"
        );
        assert_eq!(
            p["tools"][0]["function"]["parameters"]["properties"]["model"]["enum"][0],
            "meta-llama/Llama-3"
        );
    }

    #[test]
    fn payload_omits_tools_when_none_are_offered() {
        let client = OpenAiClient::new(ModelConfig::fallback());
        let p = client.build_payload(&[ChatMessage::user("hi")]);
        assert!(p.get("tools").is_none());
        assert!(p.get("tool_choice").is_none());
    }

    /// Feed a sequence of SSE lines through one accumulator, as a real stream
    /// would, and return the finished tool calls.
    fn drive_tool_stream(lines: &[&str]) -> Vec<ToolCallRequest> {
        let mut splitter = ThinkingSplitter::new();
        let mut tools = ToolCallAccumulator::default();
        let mut finish = None;
        let mut usage = None;
        for line in lines {
            process_sse_line(
                line.as_bytes(),
                &mut splitter,
                &mut tools,
                &mut finish,
                &mut usage,
                &mut None,
                &mut |_| {},
            );
        }
        tools.finish()
    }

    #[test]
    fn tool_call_arguments_accumulate_across_fragments() {
        // The name + id arrive on the first fragment; the arguments string
        // streams in pieces that must concatenate into valid JSON.
        let calls = drive_tool_stream(&[
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_a","function":{"name":"bash","arguments":"{\"comm"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"and\":\"ls\"}"}}]}}]}"#,
        ]);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "call_a");
        assert_eq!(calls[0].name, "bash");
        assert_eq!(calls[0].arguments, r#"{"command":"ls"}"#);
    }

    #[test]
    fn two_parallel_tool_calls_accumulate_by_index() {
        let calls = drive_tool_stream(&[
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"read","arguments":"{}"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":1,"id":"b","function":{"name":"bash","arguments":"{}"}}]}}]}"#,
        ]);
        assert_eq!(calls.len(), 2);
        assert_eq!(
            (calls[0].name.as_str(), calls[1].name.as_str()),
            ("read", "bash")
        );
    }

    #[test]
    fn a_tool_call_without_an_id_gets_a_synthetic_one() {
        let calls = drive_tool_stream(&[
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":2,"function":{"name":"edit","arguments":"{}"}}]}}]}"#,
        ]);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "call_2");
    }

    #[test]
    fn index_less_parallel_tool_calls_stay_distinct() {
        // A non-streaming `message.tool_calls` array (and some streaming
        // providers) omits `index` entirely — two distinct calls must not
        // merge into one corrupted entry.
        let calls = drive_tool_stream(&[
            r#"data: {"choices":[{"message":{"tool_calls":[{"id":"a","function":{"name":"read","arguments":"{\"path\":\"x\"}"}},{"id":"b","function":{"name":"bash","arguments":"{\"command\":\"ls\"}"}}]}}]}"#,
        ]);
        assert_eq!(calls.len(), 2);
        assert_eq!(
            (calls[0].id.as_str(), calls[0].name.as_str()),
            ("a", "read")
        );
        assert_eq!(calls[0].arguments, r#"{"path":"x"}"#);
        assert_eq!(
            (calls[1].id.as_str(), calls[1].name.as_str()),
            ("b", "bash")
        );
        assert_eq!(calls[1].arguments, r#"{"command":"ls"}"#);
    }

    #[test]
    fn a_new_id_at_the_same_index_starts_a_new_call() {
        // Some OpenAI-compat layers (Gemini's, for one) stream every parallel
        // call with index 0: the id is what separates them, and continuation
        // fragments (no id) belong to the latest call.
        let calls = drive_tool_stream(&[
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"read","arguments":"{}"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"b","function":{"name":"bash","arguments":"{\"comm"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"and\":\"ls\"}"}}]}}]}"#,
        ]);
        assert_eq!(calls.len(), 2);
        assert_eq!(
            (calls[0].id.as_str(), calls[0].name.as_str()),
            ("a", "read")
        );
        assert_eq!(calls[1].id, "b");
        assert_eq!(calls[1].arguments, r#"{"command":"ls"}"#);
    }

    #[test]
    fn a_content_only_stream_yields_no_tool_calls() {
        let calls = drive_tool_stream(&[r#"data: {"choices":[{"delta":{"content":"hi"}}]}"#]);
        assert!(calls.is_empty());
    }

    /// Queue `events` on a transport channel, disconnect it (the clean-EOF
    /// signal), and drain — returning the outcome and every surfaced delta.
    fn drain_queued(events: Vec<Result<Vec<u8>>>) -> (Result<StreamOutcome>, Vec<Delta>) {
        let (tx, rx) = std::sync::mpsc::channel();
        for e in events {
            tx.send(e).unwrap();
        }
        drop(tx);
        let mut deltas = Vec::new();
        let out = drain_stream(&rx, &CancelToken::new(), |d| deltas.push(d));
        (out, deltas)
    }

    /// The Anthropic drain's twin of [`drain_queued`].
    fn drain_anthropic_queued(events: Vec<Result<Vec<u8>>>) -> (Result<StreamOutcome>, Vec<Delta>) {
        let (tx, rx) = std::sync::mpsc::channel();
        for e in events {
            tx.send(e).unwrap();
        }
        drop(tx);
        let mut deltas = Vec::new();
        let out = drain_anthropic(&rx, &CancelToken::new(), |d| deltas.push(d));
        (out, deltas)
    }

    /// The Cloud Code drain's twin of [`drain_queued`].
    fn drain_cloud_code_queued(
        events: Vec<Result<Vec<u8>>>,
        model: &str,
    ) -> (Result<StreamOutcome>, Vec<Delta>) {
        let (tx, rx) = std::sync::mpsc::channel();
        for e in events {
            tx.send(e).unwrap();
        }
        drop(tx);
        let mut deltas = Vec::new();
        let out = drain_cloud_code(&rx, &CancelToken::new(), |d| deltas.push(d), model);
        (out, deltas)
    }

    #[test]
    fn drain_cloud_code_reads_a_whole_round_and_keeps_its_signature() {
        let (out, deltas) = drain_cloud_code_queued(
            vec![
                Ok(b"data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Let me \",\"thought\":true}]}}]}}\n\n".to_vec()),
                Ok(b"data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Reading.\"},{\"functionCall\":{\"name\":\"read\",\"args\":{\"path\":\"a\"}},\"thoughtSignature\":\"c2lnLWRyYWlu\"}]},\"finish".to_vec()),
                Ok(b"Reason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":12,\"candidatesTokenCount\":5,\"thoughtsTokenCount\":2}}}\n\n".to_vec()),
            ],
            "gemini-3-flash",
        );
        let out = out.expect("a clean stream");
        assert_eq!(out.text.response, "Reading.");
        assert_eq!(out.text.reasoning, "Let me ");
        assert_eq!(out.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(out.tool_calls.len(), 1);
        assert_eq!(
            out.usage.map(|u| (u.input, u.output, u.reasoning)),
            Some((12, 7, 2))
        );
        assert!(
            deltas.iter().any(|d| d.tool_calls.len() == 1),
            "the call surfaced as it landed"
        );
        // The next request hands the signature back with the call.
        let call = &out.tool_calls[0];
        let memos = crate::llm::cloud_code::memos_for(&[ChatMessage::assistant_tool_calls(
            "",
            vec![crate::llm::ToolCallSpec::function(
                &call.id,
                &call.name,
                &call.arguments,
            )],
        )]);
        assert_eq!(
            memos.get(&call.id).and_then(|m| m.signature.as_deref()),
            Some("c2lnLWRyYWlu")
        );
    }

    #[test]
    fn a_cloud_code_stream_cut_short_fails_on_the_retry_rather_than_ending_the_turn() {
        let (out, _) = drain_cloud_code_queued(
            vec![Ok(b"data: {\"response\":{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"half a\"}]}}]}}\n".to_vec())],
            "gemini-3-flash",
        );
        let error = out.expect_err("no finish reason");
        assert!(
            crate::llm::retry::is_retryable(&error),
            "a reply cut short is retried, its attempt voided: {error}"
        );
        let (out, _) = drain_cloud_code_queued(
            vec![Ok(
                b"data: {\"error\":{\"code\":503,\"message\":\"No capacity available\"}}\n"
                    .to_vec(),
            )],
            "gemini-3-flash",
        );
        assert!(
            matches!(out, Err(LlmError::Api { status: 0, ref body }) if body == "No capacity available")
        );
    }

    #[test]
    fn drain_anthropic_reads_a_whole_round_off_the_wire() {
        // The frames are the ones the docs print, `event:` lines and all —
        // which this drain ignores, reading each payload's own `type`.
        let (out, deltas) = drain_anthropic_queued(vec![
            Ok(b"event: message_start
data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":25,\"cache_read_input_tokens\":100,\"output_tokens\":1}}}

".to_vec()),
            Ok(b"event: ping
data: {\"type\":\"ping\"}

".to_vec()),
            Ok(b"event: content_block_delta
data: {\"type\":\"content_bl".to_vec()),
            Ok(b"ock_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}
".to_vec()),
            Ok(b"event: message_delta
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":9}}
".to_vec()),
            Ok(b"event: message_stop
data: {\"type\":\"message_stop\"}
".to_vec()),
        ]);
        let out = out.expect("a clean stream");
        assert_eq!(out.text.response, "Hi");
        assert_eq!(deltas.len(), 1, "the ping and the frames carry no text");
        assert_eq!(out.finish_reason.as_deref(), Some("end_turn"));
        let usage = out.usage.expect("usage");
        assert_eq!(
            usage.input, 125,
            "the uncached remainder plus the cache read"
        );
        assert_eq!(usage.cached, 100);
        assert_eq!(usage.output, 9);
    }

    #[test]
    fn drain_anthropic_surfaces_an_in_band_error_frame() {
        // A 529 arrives *after* a 200, as an SSE event.
        let (out, _) = drain_anthropic_queued(vec![Ok(b"event: error
data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}
"
        .to_vec())]);
        let Err(LlmError::Api { body, .. }) = out else {
            panic!("an in-band error must fail the stream: {out:?}");
        };
        assert_eq!(body, "Overloaded");
    }

    #[test]
    fn drain_anthropic_stops_at_message_stop_and_ignores_later_bytes() {
        let (out, deltas) = drain_anthropic_queued(vec![
            Ok(b"data: {\"type\":\"message_stop\"}
".to_vec()),
            Ok(b"data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"late\"}}
".to_vec()),
        ]);
        assert!(deltas.is_empty(), "nothing after the stop is read");
        assert_eq!(out.expect("a clean stream").text.response, "");
    }

    #[test]
    fn drain_stream_reassembles_a_frame_split_across_chunks() {
        // The transport thread hands over whatever each socket read returned —
        // a `data:` frame can split anywhere (even mid-JSON-key), and CRLF
        // endings must survive the reassembly.
        let (out, deltas) = drain_queued(vec![
            Ok(b"data: {\"choices\":[{\"delta\":{\"cont".to_vec()),
            Ok(b"ent\":\"Hello\"}}]}\r\n".to_vec()),
            Ok(b"data: [DONE]\n".to_vec()),
        ]);
        assert_eq!(deltas.len(), 1, "one frame, one delta");
        assert_eq!(deltas[0].response, "Hello");
        assert_eq!(
            out.expect("a [DONE] stream succeeds").text.response,
            "Hello"
        );
    }

    #[test]
    fn drain_stream_flushes_a_trailing_line_at_disconnect() {
        // EOF without [DONE] or a final newline — the buffered line still
        // parses (mirrors the old reader's EOF flush).
        let (out, deltas) = drain_queued(vec![Ok(
            br#"data: {"choices":[{"delta":{"content":"tail"}}]}"#.to_vec(),
        )]);
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].response, "tail");
        assert!(out.is_ok());
    }

    #[test]
    fn drain_stream_stops_at_done_and_ignores_later_bytes() {
        let chunk = format!(
            "data: {first}\ndata: [DONE]\ndata: {never}\n",
            first = r#"{"choices":[{"delta":{"content":"first"}}]}"#,
            never = r#"{"choices":[{"delta":{"content":"never"}}]}"#,
        );
        let (out, deltas) = drain_queued(vec![Ok(chunk.into_bytes())]);
        assert_eq!(deltas.len(), 1, "nothing after [DONE] is processed");
        assert_eq!(deltas[0].response, "first");
        assert_eq!(out.unwrap().text.response, "first");
    }

    #[test]
    fn drain_stream_surfaces_a_transport_failure_after_content() {
        // A send/read failure travels the channel as an Err event; the deltas
        // streamed before it stand (the retry driver decides what happens next).
        let (out, deltas) = drain_queued(vec![
            Ok(b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n".to_vec()),
            Err(LlmError::Http("connection reset".into())),
        ]);
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].response, "Hi");
        assert!(
            matches!(out, Err(LlmError::Http(msg)) if msg.contains("connection reset")),
            "the transport error surfaces"
        );
    }

    #[test]
    fn drain_stream_surfaces_an_in_band_error_frame() {
        let (out, deltas) = drain_queued(vec![Ok(
            br#"data: {"error":{"message":"Provider returned error","code":429}}
"#
            .to_vec(),
        )]);
        assert!(deltas.is_empty());
        match out {
            Err(LlmError::Api { status, body }) => {
                assert_eq!(status, 429);
                assert!(body.contains("Provider returned error"));
            }
            other => panic!("expected the in-band Api error, got {other:?}"),
        }
    }

    #[test]
    fn drain_stream_returns_cancelled_without_waiting_for_the_transport() {
        // The channel is open but silent (a transport still parked in send());
        // a pre-tripped token must return immediately, not after any timeout.
        let (tx, rx) = std::sync::mpsc::channel::<Result<Vec<u8>>>();
        let cancel = CancelToken::new();
        cancel.cancel();
        let out = drain_stream(&rx, &cancel, |_| {});
        drop(tx);
        assert!(matches!(out, Err(LlmError::Cancelled)));
    }

    #[test]
    fn drain_stream_wakes_to_observe_a_cancel_during_a_stall() {
        // A silent transport (stalled send / quiet socket) with a cancel
        // tripped mid-stall: the drain's poll wake must observe it promptly —
        // this is the Esc-interrupt latency, no longer tied to any network
        // timeout.
        let (tx, rx) = std::sync::mpsc::channel::<Result<Vec<u8>>>();
        let cancel = CancelToken::new();
        let canceller = {
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(80));
                cancel.cancel();
            })
        };
        let started = std::time::Instant::now();
        let out = drain_stream(&rx, &cancel, |_| {});
        let waited = started.elapsed();
        canceller.join().unwrap();
        drop(tx);
        assert!(matches!(out, Err(LlmError::Cancelled)));
        assert!(
            waited < Duration::from_secs(2),
            "the cancel is observed within the poll cadence, waited {waited:?}"
        );
    }

    #[test]
    fn drain_stream_accumulates_tool_calls_and_finish_reason() {
        let (out, deltas) = drain_queued(vec![
            Ok(br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"bash","arguments":"{}"}}]}}]}
"#
            .to_vec()),
            Ok(b"data: {\"choices\":[{\"finish_reason\":\"tool_calls\"}]}\n".to_vec()),
            Ok(b"data: [DONE]\n".to_vec()),
        ]);
        let outcome = out.unwrap();
        assert_eq!(outcome.tool_calls.len(), 1);
        assert_eq!(outcome.tool_calls[0].name, "bash");
        assert_eq!(outcome.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(
            deltas.len(),
            1,
            "the generation fragment surfaced for counting"
        );
        assert_eq!(deltas[0].tool_calls, [fragment(0, "bash", "{}")]);
    }

    /// The Responses drain's twin of [`drain_queued`].
    fn drain_responses_queued(events: Vec<Result<Vec<u8>>>) -> (Result<StreamOutcome>, Vec<Delta>) {
        let (tx, rx) = std::sync::mpsc::channel();
        for e in events {
            tx.send(e).unwrap();
        }
        drop(tx);
        let mut deltas = Vec::new();
        let out = drain_responses(&rx, &CancelToken::new(), |d| deltas.push(d));
        (out, deltas)
    }

    #[test]
    fn a_responses_call_is_named_when_its_item_opens_and_streams_under_its_output_index() {
        let (out, deltas) = drain_responses_queued(vec![Ok(br#"data: {"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","id":"fc_1","call_id":"call_a","name":"write","arguments":""}}
data: {"type":"response.function_call_arguments.delta","item_id":"fc_1","output_index":1,"delta":"{\"path\":"}
data: {"type":"response.function_call_arguments.delta","item_id":"fc_1","output_index":1,"delta":"\"a.py\"}"}
data: {"type":"response.output_item.done","output_index":1,"item":{"type":"function_call","id":"fc_1","call_id":"call_a","name":"write","arguments":"{\"path\":\"a.py\"}"}}
data: {"type":"response.completed","response":{"status":"completed"}}
"#
        .to_vec())]);
        let pieces: Vec<ToolCallFragment> = deltas.into_iter().flat_map(|d| d.tool_calls).collect();
        // Named once, as the item opens — the finished item names nothing
        // again, so the tally counts the name exactly once.
        assert_eq!(
            pieces,
            [
                fragment(1, "write", ""),
                fragment(1, "", r#"{"path":"#),
                fragment(1, "", r#""a.py"}"#),
            ]
        );
        let outcome = out.expect("the stream completes");
        assert_eq!(outcome.tool_calls.len(), 1);
        assert_eq!(outcome.tool_calls[0].arguments, r#"{"path":"a.py"}"#);
    }

    /// A Responses round that says each of `messages` in an item of its own,
    /// in the pieces given: what it came to, and what was streamed of it.
    fn said_in_messages(messages: &[&[&str]]) -> (String, String) {
        use serde_json::json;
        let mut frames = Vec::new();
        for (slot, pieces) in messages.iter().enumerate() {
            let item = json!({"type": "message", "id": format!("msg_{slot}"), "role": "assistant"});
            frames.push(
                json!({"type": "response.output_item.added", "output_index": slot, "item": item}),
            );
            frames.extend(pieces.iter().map(|delta| {
                json!({"type": "response.output_text.delta", "output_index": slot, "delta": delta})
            }));
            frames.push(
                json!({"type": "response.output_item.done", "output_index": slot, "item": item}),
            );
        }
        frames.push(json!({"type": "response.completed", "response": {"status": "completed"}}));
        let lines = frames.iter().map(|frame| format!("data: {frame}\n"));
        let (out, deltas) =
            drain_responses_queued(vec![Ok(lines.collect::<String>().into_bytes())]);
        (
            out.expect("the stream completes").text.response,
            deltas.into_iter().map(|delta| delta.response).collect(),
        )
    }

    #[test]
    fn two_messages_of_one_responses_round_are_two_paragraphs() {
        // A model that answers and says how the work stands sends each as a
        // message, and ran them together: "doneThe rollout goes on."
        let said = "done\n\nThe rollout goes on.";
        assert_eq!(
            said_in_messages(&[&["done"], &["The rollout ", "goes on."]]),
            (said.to_string(), said.to_string())
        );
        // No more of a gap than is missing.
        for first in ["done\n", "done\n\n"] {
            let (read, _) = said_in_messages(&[&[first], &["The rollout goes on."]]);
            assert_eq!(read, said, "{first:?}");
        }
    }

    #[test]
    fn a_message_with_nothing_said_before_it_opens_no_paragraph() {
        for messages in [
            &[&["Hello."][..]][..],
            &[&[], &["Hello."]],
            &[&["", ""], &["Hello."]],
            &[&["Hello."], &[]],
        ] {
            let (read, shown) = said_in_messages(messages);
            assert_eq!(
                (read.as_str(), shown.as_str()),
                ("Hello.", "Hello."),
                "{messages:?}"
            );
        }
    }

    #[test]
    fn a_responses_call_never_seen_opening_is_named_when_it_finishes() {
        // A server that skips `output_item.added`: the argument pieces stream
        // nameless, and the finished item names the call (counting its
        // arguments only when none streamed, so nothing is counted twice).
        let (_, deltas) = drain_responses_queued(vec![Ok(br#"data: {"type":"response.function_call_arguments.delta","output_index":0,"delta":"{}"}
data: {"type":"response.output_item.done","output_index":0,"item":{"type":"function_call","call_id":"call_a","name":"read","arguments":"{}"}}
data: {"type":"response.output_item.done","output_index":2,"item":{"type":"function_call","call_id":"call_b","name":"bash","arguments":"{\"command\":\"ls\"}"}}
data: {"type":"response.completed","response":{"status":"completed"}}
"#
        .to_vec())]);
        let pieces: Vec<ToolCallFragment> = deltas.into_iter().flat_map(|d| d.tool_calls).collect();
        assert_eq!(
            pieces,
            [
                fragment(0, "", "{}"),
                fragment(0, "read", ""),
                fragment(2, "bash", r#"{"command":"ls"}"#),
            ]
        );
    }

    #[test]
    fn a_responses_call_named_as_it_opens_gets_arguments_that_arrive_only_when_it_finishes() {
        // A server that streams no argument deltas: the finished item is the
        // first frame carrying them, and the preview and the tally still get
        // them — once (docs/tools/write-streaming.md).
        let (out, deltas) = drain_responses_queued(vec![Ok(br#"data: {"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","call_id":"call_a","name":"write","arguments":""}}
data: {"type":"response.output_item.done","output_index":1,"item":{"type":"function_call","call_id":"call_a","name":"write","arguments":"{\"path\":\"a.py\",\"content\":\"x\\n\"}"}}
data: {"type":"response.completed","response":{"status":"completed"}}
"#
        .to_vec())]);
        let pieces: Vec<ToolCallFragment> = deltas.into_iter().flat_map(|d| d.tool_calls).collect();
        assert_eq!(
            pieces,
            [
                fragment(1, "write", ""),
                fragment(1, "", r#"{"path":"a.py","content":"x\n"}"#),
            ]
        );
        assert_eq!(out.expect("the stream completes").tool_calls.len(), 1);
    }

    #[test]
    fn a_responses_call_the_output_cap_cut_off_is_named_though_never_delivered() {
        // The cut call never finishes its item, so the round delivers no
        // call to run — and the continuation must still know one was being
        // written, or it tells the model to carry on from where it stopped,
        // which a model mid-file reads as "paste the rest"
        // (docs/llm/unfinished-replies.md).
        let (out, _) = drain_responses_queued(vec![Ok(br#"data: {"type":"response.output_item.added","output_index":0,"item":{"type":"function_call","call_id":"call_a","name":"write","arguments":""}}
data: {"type":"response.function_call_arguments.delta","output_index":0,"delta":"{\"content\":\"line 1\\nli"}
data: {"type":"response.incomplete","response":{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}}
"#
        .to_vec())]);
        let out = out.expect("an incomplete response still ends the stream");
        assert!(out.tool_calls.is_empty(), "no call was delivered whole");
        assert_eq!(out.finish_reason.as_deref(), Some("max_output_tokens"));
        assert_eq!(out.unfinished_call.as_deref(), Some("write"));
    }

    #[test]
    fn a_responses_round_its_reasoning_cut_off_says_it_hit_the_output_cap() {
        // A long thought spends the whole output budget and no message item
        // follows: the response ends `incomplete`, and its reason — not the
        // bare status — is what tells the loop the reply was cut off rather
        // than finished (docs/llm/unfinished-replies.md).
        let (out, _) = drain_responses_queued(vec![Ok(br#"data: {"type":"response.reasoning_summary_text.delta","delta":"Weighing the options"}
data: {"type":"response.incomplete","response":{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}}
"#
        .to_vec())]);
        let outcome = out.expect("the stream ends cleanly");
        assert_eq!(outcome.text.response, "");
        assert_eq!(outcome.finish_reason.as_deref(), Some("max_output_tokens"));
        assert_eq!(outcome.stop_reason(), StopReason::OutputCap);
    }

    /// Both of OpenAI's wires, ended for good, after `said` as reply text and
    /// a refusal in the pieces it streams in.
    fn declined_after(said: &str) -> [(Result<StreamOutcome>, Vec<Delta>); 2] {
        use serde_json::json;
        let stream = |frames: &[serde_json::Value]| {
            let lines = frames.iter().map(|frame| format!("data: {frame}\n"));
            vec![Ok(lines.collect::<String>().into_bytes())]
        };
        [
            drain_queued(stream(&[
                json!({"choices": [{"delta": {"content": said, "refusal": null}}]}),
                json!({"choices": [{"delta": {"refusal": "I'm sorry, "}}]}),
                json!({"choices": [{"delta": {"refusal": "I can't help."}}]}),
                json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
            ])),
            drain_responses_queued(stream(&[
                json!({"type": "response.output_text.delta", "delta": said}),
                json!({"type": "response.refusal.delta", "delta": "I'm sorry, "}),
                json!({"type": "response.refusal.delta", "delta": "I can't help."}),
                json!({"type": "response.refusal.done", "refusal": "I'm sorry, I can't help."}),
                json!({"type": "response.completed", "response": {"status": "completed"}}),
            ])),
        ]
    }

    #[test]
    fn a_model_that_declines_at_once_fails_the_stream_in_its_own_words() {
        // They come apart from the reply, which is empty. Read as one, it had
        // the turn ask twice more for an answer, then say that the model had
        // stopped without replying (docs/llm/unfinished-replies.md).
        let mut declined = Vec::from(declined_after(""));
        // A shim that answers a stream with one plain body…
        let body = br#"{"choices":[{"message":{"content":null,"refusal":"I'm sorry, I can't help."},"finish_reason":"stop"}]}"#;
        declined.push(drain_queued(vec![Ok(body.to_vec())]));
        // …and one that hands the words over only once they are whole.
        let done = br#"data: {"type":"response.refusal.done","refusal":"I'm sorry, I can't help."}
data: {"type":"response.completed","response":{"status":"completed"}}
"#;
        declined.push(drain_responses_queued(vec![Ok(done.to_vec())]));
        for (out, deltas) in declined {
            let Err(LlmError::Api { status: 0, body }) = out else {
                panic!("a request that was declined has no reply: {out:?}");
            };
            assert_eq!(
                body,
                "the model declined this request: I'm sorry, I can't help."
            );
            // A summary, a title and a verdict are read out of the reply.
            assert!(deltas.is_empty(), "no word of it is reply text: {deltas:?}");
        }
    }

    #[test]
    fn a_model_that_declines_midway_ends_for_it_and_keeps_what_it_said() {
        for (out, _) in declined_after("The first half.") {
            let outcome = out.expect("what it said stands");
            assert_eq!(outcome.text.response, "The first half.");
            assert_eq!(outcome.stop_reason(), StopReason::Refused);
        }
    }

    #[test]
    fn a_refusal_that_runs_on_is_hung_up_on() {
        // None of it reaches `on_delta`, so whoever counts an answer there, as
        // a recap does, never sees one that has no end.
        use serde_json::json;
        // Three bytes a character: the limit falls inside one.
        let page = "\u{2026}".repeat(1000);
        let too_late = json!({"error": {"message": "read to the end"}});
        let stream = |frame: serde_json::Value| {
            let line = |frame: &serde_json::Value| Ok(format!("data: {frame}\n").into_bytes());
            let mut lines: Vec<_> = (0..100).map(|_| line(&frame)).collect();
            lines.push(line(&too_late));
            lines
        };
        let chat = json!({"choices": [{"delta": {"refusal": page}}]});
        let responses = json!({"type": "response.refusal.delta", "delta": page});
        for (out, _) in [
            drain_queued(stream(chat)),
            drain_responses_queued(stream(responses)),
        ] {
            let Err(LlmError::Api { status: 0, body }) = out else {
                panic!("a request that was declined has no reply: {out:?}");
            };
            let words = body
                .strip_prefix("the model declined this request: ")
                .unwrap_or_else(|| panic!("{} bytes were read: {body:.60}", body.len()));
            assert_eq!(words, "\u{2026}".repeat(REFUSAL_MAX_BYTES / 3));
        }
    }

    #[test]
    fn a_stream_that_only_ends_for_a_refusal_was_declined() {
        // What a gateway makes of Anthropic's: no field, and no words.
        let body = br#"data: {"choices":[{"delta":{"content":""}}]}
data: {"choices":[{"delta":{},"finish_reason":"refusal"}]}
data: [DONE]
"#;
        let (out, _) = drain_queued(vec![Ok(body.to_vec())]);
        let Err(LlmError::Api { status: 0, body }) = out else {
            panic!("a request that was declined has no reply: {out:?}");
        };
        assert_eq!(body, "the model declined this request");
    }

    #[test]
    fn a_filter_that_stopped_a_reply_is_what_stopped_it() {
        // A gateway may name both. A filtered reply fails its turn, saying
        // so; one the model broke off is over, and says nothing.
        let body = r#"data: {"choices":[{"delta":{"content":"The first half.","refusal":"I can't."},"finish_reason":"content_filter"}]}"#;
        let (out, _) = drain_queued(vec![Ok(body.as_bytes().to_vec())]);
        let outcome = out.expect("a stream with text in it");
        assert_eq!(outcome.stop_reason(), StopReason::ContentFilter);
    }

    #[test]
    fn a_refusal_that_closes_without_its_words_keeps_the_ones_that_came() {
        let body = br#"data: {"type":"response.refusal.delta","delta":"I can't help."}
data: {"type":"response.refusal.done"}
data: {"type":"response.completed","response":{"status":"completed"}}
"#;
        let (out, _) = drain_responses_queued(vec![Ok(body.to_vec())]);
        let Err(LlmError::Api { body, .. }) = out else {
            panic!("a request that was declined has no reply: {out:?}");
        };
        assert_eq!(body, "the model declined this request: I can't help.");
    }

    #[test]
    fn a_frame_is_read_whatever_a_shim_puts_in_its_refusal_field() {
        // OpenAI has `null` there on every frame of a reply.
        for nothing in ["null", r#""""#, "false", "[]", "{}"] {
            let body = format!(
                r#"data: {{"choices":[{{"delta":{{"content":"Hi","refusal":{nothing}}},"finish_reason":"stop"}}]}}"#
            );
            let (out, _) = drain_queued(vec![Ok(body.into_bytes())]);
            let outcome = out.expect("a reply like any other");
            assert_eq!(outcome.text.response, "Hi", "{nothing}");
            assert_eq!(outcome.stop_reason(), StopReason::Finished, "{nothing}");
        }
    }

    #[test]
    fn every_wires_spelling_of_a_stop_reads_as_one_reason() {
        let ended = |reason: Option<&str>| {
            StreamOutcome {
                finish_reason: reason.map(str::to_string),
                ..StreamOutcome::default()
            }
            .stop_reason()
        };
        // Chat Completions and Ollama, Anthropic, the Responses API — and a
        // shim that passes a provider's own upper-case spelling through.
        for reason in ["length", "max_tokens", "max_output_tokens", "MAX_TOKENS"] {
            assert_eq!(ended(Some(reason)), StopReason::OutputCap, "{reason}");
        }
        assert_eq!(
            ended(Some("model_context_window_exceeded")),
            StopReason::ContextWindow
        );
        // `sensitive` is what GLM's own API calls its filter's stop.
        for reason in ["content_filter", "sensitive"] {
            assert_eq!(ended(Some(reason)), StopReason::ContentFilter, "{reason}");
        }
        assert_eq!(ended(Some("refusal")), StopReason::Refused);
        // The model's own end, a round that ran tools, and no reason at all
        // (a shim that never sends one) are all a finish.
        for reason in [Some("stop"), Some("end_turn"), Some("tool_calls"), None] {
            assert_eq!(ended(reason), StopReason::Finished, "{reason:?}");
        }
    }

    #[test]
    fn responses_frames_without_an_output_index_still_key_each_call_apart() {
        // The index is the server's to send. One that omits it streams its
        // items one at a time, so a delta belongs to the call opened last,
        // every opening is a new call, and a call landing whole after the
        // others finished is a new one too — never folded into the first
        // call's preview, or its name lost.
        let (out, deltas) = drain_responses_queued(vec![Ok(br#"data: {"type":"response.output_item.added","item":{"type":"function_call","call_id":"call_a","name":"write","arguments":""}}
data: {"type":"response.function_call_arguments.delta","delta":"{\"path\":\"a\"}"}
data: {"type":"response.output_item.done","item":{"type":"function_call","call_id":"call_a","name":"write","arguments":"{\"path\":\"a\"}"}}
data: {"type":"response.output_item.added","item":{"type":"function_call","call_id":"call_b","name":"bash","arguments":""}}
data: {"type":"response.function_call_arguments.delta","delta":"{}"}
data: {"type":"response.output_item.done","item":{"type":"function_call","call_id":"call_b","name":"bash","arguments":"{}"}}
data: {"type":"response.output_item.done","item":{"type":"function_call","call_id":"call_c","name":"read","arguments":"{}"}}
data: {"type":"response.completed","response":{"status":"completed"}}
"#
        .to_vec())]);
        let pieces: Vec<ToolCallFragment> = deltas.into_iter().flat_map(|d| d.tool_calls).collect();
        assert_eq!(
            pieces,
            [
                fragment(0, "write", ""),
                fragment(0, "", r#"{"path":"a"}"#),
                fragment(1, "bash", ""),
                fragment(1, "", "{}"),
                fragment(2, "read", "{}"),
            ]
        );
        assert_eq!(out.expect("the stream completes").tool_calls.len(), 3);
    }

    #[test]
    fn drain_stream_captures_the_final_usage_frame() {
        // With `stream_options.include_usage` the provider's last data frame
        // (choices empty or final) carries the round's real usage — captured
        // into the outcome, cache detail included (the OpenRouter shape).
        let (out, deltas) = drain_queued(vec![
            Ok(b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n".to_vec()),
            Ok(br#"data: {"choices":[],"usage":{"prompt_tokens":8080,"completion_tokens":5,"total_tokens":8085,"prompt_tokens_details":{"cached_tokens":8063,"cache_write_tokens":17,"audio_tokens":0}}}
"#
            .to_vec()),
            Ok(b"data: [DONE]\n".to_vec()),
        ]);
        let outcome = out.expect("the stream succeeds");
        assert_eq!(
            outcome.usage,
            Some(TokenUsage {
                input: 8080,
                output: 5,
                cached: 8063,
                cache_write: 17,
                ..TokenUsage::default()
            })
        );
        assert_eq!(deltas.len(), 1, "the usage frame emits no delta");
        assert_eq!(outcome.text.response, "Hi");
    }

    #[test]
    fn usage_reports_the_reasoning_token_detail() {
        // A reasoning model bills its chain-of-thought under
        // `completion_tokens_details.reasoning_tokens` (verified live against
        // OpenRouter). It is what the committed `Thought for …` cell snaps
        // its estimate to — see docs/rendering/thinking-stream.md.
        let (out, _deltas) = drain_queued(vec![
            Ok(br#"data: {"choices":[],"usage":{"prompt_tokens":33,"completion_tokens":74,"total_tokens":107,"prompt_tokens_details":{"cached_tokens":0},"completion_tokens_details":{"reasoning_tokens":23,"image_tokens":0}}}
"#
            .to_vec()),
            Ok(b"data: [DONE]\n".to_vec()),
        ]);
        let usage = out.unwrap().usage.expect("the frame reports usage");
        assert_eq!(usage.reasoning, 23);
        assert_eq!(usage.output, 74, "the reasoning share is part of output");
    }

    #[test]
    fn usage_without_the_reasoning_detail_reports_none_of_it() {
        // A non-reasoning model (or a provider that omits the detail) reports
        // 0, which keeps the cell's token estimate.
        let (out, _deltas) = drain_queued(vec![
            Ok(br#"data: {"choices":[],"usage":{"prompt_tokens":13,"completion_tokens":2,"total_tokens":15}}
"#
            .to_vec()),
            Ok(b"data: [DONE]\n".to_vec()),
        ]);
        assert_eq!(out.unwrap().usage.unwrap().reasoning, 0);
    }

    #[test]
    fn drain_stream_reads_the_venice_style_usage_aliases() {
        // Venice reports the cache read both as prompt_tokens_details.
        // cached_tokens and a top-level cache_read_input_tokens; an
        // Anthropic-style shim may only send the top-level aliases. Both
        // spellings must land in the same TokenUsage.
        let (out, _deltas) = drain_queued(vec![
            Ok(br#"data: {"choices":[],"usage":{"prompt_tokens":3215,"completion_tokens":2,"total_tokens":3217,"cache_read_input_tokens":3072,"cache_creation_input_tokens":11,"cost":{"usd":0,"diem":0.0003}}}
"#
            .to_vec()),
            Ok(b"data: [DONE]\n".to_vec()),
        ]);
        assert_eq!(
            out.unwrap().usage,
            Some(TokenUsage {
                input: 3215,
                output: 2,
                cached: 3072,
                cache_write: 11,
                ..TokenUsage::default()
            })
        );
    }

    #[test]
    fn null_or_empty_usage_frames_are_not_a_report() {
        // OpenAI-style streams carry `"usage": null` on every delta frame
        // until the final one; an all-zero block is equally meaningless. The
        // outcome must not report usage for either.
        let (out, _deltas) = drain_queued(vec![
            Ok(b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}],\"usage\":null}\n".to_vec()),
            Ok(br#"data: {"choices":[],"usage":{"prompt_tokens":0,"completion_tokens":0,"total_tokens":0}}
"#
            .to_vec()),
            Ok(b"data: [DONE]\n".to_vec()),
        ]);
        assert_eq!(out.unwrap().usage, None);
    }

    #[test]
    fn a_plain_json_completion_body_carries_its_usage_too() {
        // The non-SSE fallback (a shim that ignored stream:true): the whole
        // JSON completion's usage block is captured like a streamed one.
        let body = br#"{"choices":[{"message":{"content":"full"},"finish_reason":"stop"}],"usage":{"prompt_tokens":13,"completion_tokens":2,"total_tokens":15,"prompt_tokens_details":{"cached_tokens":0}}}"#
            .to_vec();
        let (out, _deltas) = drain_queued(vec![Ok(body)]);
        assert_eq!(
            out.unwrap().usage,
            Some(TokenUsage {
                input: 13,
                output: 2,
                cached: 0,
                cache_write: 0,
                ..TokenUsage::default()
            })
        );
    }

    #[test]
    fn a_plain_json_completion_body_is_parsed_not_dropped() {
        // An OpenAI-compatible shim that ignores `stream:true` answers with
        // one plain JSON completion — no SSE framing at all. The reply must
        // not vanish into a clean empty StreamDone.
        let body = br#"{"choices":[{"message":{"content":"full answer"},"finish_reason":"stop"}]}"#
            .to_vec();
        let (out, deltas) = drain_queued(vec![Ok(body)]);
        let outcome = out.expect("a parseable JSON completion succeeds");
        assert_eq!(outcome.text.response, "full answer");
        assert_eq!(outcome.finish_reason.as_deref(), Some("stop"));
        assert!(deltas.iter().any(|d| d.response.contains("full answer")));
    }

    #[test]
    fn a_plain_json_error_body_fails_the_stream() {
        // A 200 whose body is a bare JSON error object (no SSE framing).
        let body = br#"{"error":{"message":"quota exhausted","code":429}}"#.to_vec();
        let (out, deltas) = drain_queued(vec![Ok(body)]);
        assert!(deltas.is_empty());
        match out {
            Err(LlmError::Api { status, body }) => {
                assert_eq!(status, 429);
                assert!(body.contains("quota exhausted"));
            }
            other => panic!("expected the plain-body Api error, got {other:?}"),
        }
    }

    #[test]
    fn a_non_sse_garbage_body_is_an_error_not_a_clean_empty_finish() {
        let (out, deltas) = drain_queued(vec![Ok(b"<html>bad gateway</html>".to_vec())]);
        assert!(deltas.is_empty());
        assert!(
            out.is_err(),
            "an unparseable non-SSE body must surface, not finish clean: {out:?}"
        );
    }

    #[test]
    fn a_keep_alive_only_stream_still_finishes_clean() {
        // Real SSE framing (a comment line) with no data frames stays a clean
        // empty finish — only a body with NO framing takes the JSON fallback.
        let (out, deltas) = drain_queued(vec![Ok(b": keep-alive\n\n".to_vec())]);
        let outcome = out.expect("an empty keep-alive stream is not an error");
        assert!(outcome.text.response.is_empty());
        assert!(deltas.is_empty());
    }

    // --- the speed tier (docs/llm/fast-mode.md) ---

    #[test]
    fn a_chat_payload_carries_the_selected_service_tier() {
        // OpenAI's chat completions take the same `service_tier` the
        // Responses wire does; a standard selection sends no field.
        let mut cfg = ModelConfig::fallback();
        cfg.service_tier = Some("priority".to_string());
        let p = OpenAiClient::new(cfg.clone()).build_payload(&[ChatMessage::user("hi")]);
        assert_eq!(p["service_tier"], "priority");
        cfg.service_tier = None;
        let p = OpenAiClient::new(cfg).build_payload(&[ChatMessage::user("hi")]);
        assert!(p.get("service_tier").is_none(), "{p}");
    }

    #[test]
    fn a_chatgpt_request_carries_the_routing_hint_naming_the_model_and_tier() {
        // Codex's `x-codex-routing-hint`: `model={model}` on every request to
        // the ChatGPT backend, `;tier={tier}` appended when a speed tier is
        // selected — the edge's own hint for where a fast request goes.
        let mut cfg = ModelConfig::fallback();
        cfg.auth = crate::llm::AuthScheme::ChatGptCodex;
        cfg.model = "gpt-5.5".to_string();
        assert_eq!(
            built_header(cfg.clone(), "x-codex-routing-hint").as_deref(),
            Some("model=gpt-5.5")
        );
        cfg.service_tier = Some("priority".to_string());
        assert_eq!(
            built_header(cfg, "x-codex-routing-hint").as_deref(),
            Some("model=gpt-5.5;tier=priority")
        );
        // A pasted-key provider never sees codex's header.
        let mut plain = ModelConfig::fallback();
        plain.service_tier = Some("priority".to_string());
        assert_eq!(built_header(plain, "x-codex-routing-hint"), None);
    }

    /// Every `anthropic-beta` a request of `cfg` names, a header line each,
    /// for a Console sign-in: its bearer brings one of its own.
    fn betas_of(cfg: ModelConfig) -> Vec<String> {
        let auth = crate::llm::auth::RequestAuth {
            bearer: Some("not-a-real-token".to_string()),
            headers: vec![(
                "anthropic-beta".to_string(),
                crate::llm::claude::OAUTH_BETA.to_string(),
            )],
            ..Default::default()
        };
        OpenAiClient::new(cfg)
            .request_builder(
                &reqwest::blocking::Client::new(),
                "https://example.test/v1/messages",
                &auth,
                &[ChatMessage::user("hi")],
            )
            .build()
            .expect("a request builds")
            .headers()
            .get_all("anthropic-beta")
            .iter()
            .map(|value| value.to_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn a_fast_request_to_a_preview_model_adds_its_beta_to_the_ones_already_there() {
        // The API reads every line of the header, so the preview's goes
        // beside the sign-in's and the user's own, and replaces neither.
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = crate::llm::WireApi::Anthropic;
        cfg.model = "claude-opus-5".to_string();
        cfg.extra_headers = vec![("anthropic-beta".to_string(), "mine-2026-01-01".to_string())];
        assert_eq!(
            betas_of(cfg.clone()),
            ["mine-2026-01-01", "oauth-2025-04-20"],
            "at standard speed"
        );
        cfg.service_tier = Some("fast".to_string());
        assert_eq!(
            betas_of(cfg.clone()),
            [
                "mine-2026-01-01",
                "oauth-2025-04-20",
                "fast-mode-2026-02-01"
            ]
        );
        // Past the preview, `speed` is a field like any other.
        cfg.model = "claude-opus-5-5".to_string();
        assert_eq!(betas_of(cfg), ["mine-2026-01-01", "oauth-2025-04-20"]);
    }

    #[test]
    fn a_pinned_model_never_runs_in_the_sessions_persistent_mode() {
        // The mode was listed for the model being replaced, and it is the
        // main conversation's alone (docs/llm/persistent-mode.md).
        let mut cfg = ModelConfig::fallback();
        cfg.persistent = true;
        assert!(
            !OpenAiClient::new(cfg)
                .with_model("other")
                .config()
                .persistent
        );
    }

    #[test]
    fn a_pinned_model_drops_the_sessions_speed_tier_with_its_thinking_mode() {
        // A subagent definition's `model:` swaps the model in; the tier was
        // detected for the model being replaced, and a tier the new model
        // does not offer is a request the backend may refuse — so it goes
        // the way the thinking mode and the vision verdict go.
        let mut cfg = ModelConfig::fallback();
        cfg.service_tier = Some("priority".to_string());
        let p = OpenAiClient::new(cfg)
            .with_model("other")
            .build_payload(&[ChatMessage::user("hi")]);
        assert!(p.get("service_tier").is_none(), "{p}");
    }
}

#[cfg(test)]
mod body_tests {
    //! The request body on the wire (`docs/performance/memory.md`): serialized from the
    //! messages by reference, streamed through a pipe of small chunks, never
    //! held whole.

    use super::*;
    use crate::llm::{ContentPart, MessageContent};

    fn client(model: &str) -> OpenAiClient {
        let mut cfg = ModelConfig::fallback();
        cfg.model = model.to_string();
        cfg.temperature = Some(0.5);
        cfg.extra_body.insert(
            "venice_parameters".into(),
            json!({"include_venice_system_prompt": false}),
        );
        OpenAiClient::new(cfg).with_tools(vec![
            json!({"type": "function", "function": {"name": "bash"}}),
        ])
    }

    fn vision_messages() -> Vec<ChatMessage> {
        vec![
            ChatMessage::system("persona"),
            ChatMessage::with_parts(
                "user",
                vec![
                    ContentPart::text("[Image #1: /tmp/1.png] what is this?"),
                    ContentPart::image("data:image/png;base64,AAAA"),
                ],
            ),
            ChatMessage::assistant("a cat"),
            ChatMessage::user("and this?"),
        ]
    }

    use crate::llm::body::drain;

    #[test]
    fn the_streamed_body_is_the_payload_serialized_without_a_tree_of_the_messages() {
        let client = client("gpt-4o-mini");
        let messages = vision_messages();
        let (body, len) = client.request_stream(messages.clone()).expect("streams");
        let bytes = drain(body);
        assert_eq!(
            bytes,
            serde_json::to_vec(&client.build_payload(&messages)).unwrap(),
            "byte-for-byte what the tree form would have sent"
        );
        assert_eq!(len, bytes.len() as u64, "the declared length is the truth");
    }

    #[test]
    fn a_breakpoint_model_gets_its_markers_in_the_body_too() {
        let client = client("anthropic/claude-sonnet-4.6");
        let messages = vision_messages();
        let (body, _) = client.request_stream(messages.clone()).expect("streams");
        let tree: serde_json::Value = serde_json::from_slice(&drain(body)).unwrap();
        assert_eq!(tree, client.build_payload(&messages));
        assert_eq!(
            tree["messages"][0]["content"][0]["cache_control"],
            json!({"type": "ephemeral"}),
            "the system prefix is marked"
        );
        assert_eq!(
            tree["messages"][1]["content"][0]["cache_control"],
            json!({"type": "ephemeral"}),
            "the previous user message is marked on its text part"
        );
        assert!(
            tree["messages"][1]["content"][1]
                .get("cache_control")
                .is_none(),
            "never the image part"
        );
        assert_eq!(
            tree["messages"][3]["content"][0]["cache_control"],
            json!({"type": "ephemeral"})
        );
        assert!(
            messages[0].content == MessageContent::Text("persona".into()),
            "the caller's messages are untouched"
        );
    }

    #[test]
    fn a_cloud_code_client_streams_the_envelope_with_the_pictures_borrowed() {
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = super::super::WireApi::CloudCode;
        cfg.model = "gemini-3-flash".to_string();
        cfg.api_base = "https://daily-cloudcode-pa.googleapis.com".to_string();
        let client = OpenAiClient::new(cfg);
        assert_eq!(
            client.request_url(None),
            "https://daily-cloudcode-pa.googleapis.com/v1internal:streamGenerateContent?alt=sse"
        );
        let (body, len) = client.request_stream(vision_messages()).expect("streams");
        let bytes = drain(body);
        assert_eq!(len, bytes.len() as u64);
        let tree: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(tree["model"], "gemini-3-flash");
        assert_eq!(tree["requestType"], "agent");
        assert_eq!(
            tree["request"]["systemInstruction"]["parts"],
            json!([{"text": "persona"}])
        );
        assert_eq!(
            tree["request"]["contents"][0]["parts"][1]["inlineData"],
            json!({"mimeType": "image/png", "data": "AAAA"})
        );
    }
}

#[cfg(test)]
mod native_tests {
    //! Native tool search through the client (`docs/tools/tool-search.md`
    //! *Per wire*, *When a wire refuses*): which requests render natively,
    //! and the step down a refusal takes.

    use std::sync::Arc;

    use super::*;
    use crate::llm::ToolCallSpec;
    use crate::llm::tool_search::{self, NativeLevel, NativeLevels, NativeWire};
    use crate::llm::tools::function_spec;
    use serde_json::Value;

    fn native_cfg(base: &str) -> ModelConfig {
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = super::super::WireApi::Anthropic;
        cfg.api_base = base.to_string();
        cfg.model = "claude-opus-5".to_string();
        cfg.api_key = Some("not-a-real-key".into());
        cfg
    }

    fn tool(name: &str) -> Value {
        function_spec(name, "A tool.", json!({"type": "object", "properties": {}}))
    }

    fn offered() -> Vec<Value> {
        vec![
            tool("bash"),
            tool_search::tool_search_spec(),
            tool_search::tool_call_spec(),
        ]
    }

    fn deferred() -> Arc<tool_search::Catalog> {
        Arc::new(tool_search::Catalog::new(vec![
            tool("bashsend"),
            tool("bashlist"),
            tool("mcp__gh__get_issue"),
        ]))
    }

    /// The tools a Messages body sends for the API to load.
    fn deferred_names(body: &Value) -> Vec<String> {
        body["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|tool| tool["defer_loading"] == true)
            .filter_map(|tool| tool["name"].as_str().map(str::to_string))
            .collect()
    }

    /// A round whose result names a companion — what a full request
    /// references.
    fn running_round() -> Vec<ChatMessage> {
        vec![
            ChatMessage::user("start the server"),
            ChatMessage::assistant_tool_calls(
                "",
                vec![ToolCallSpec::function(
                    "toolu_1",
                    "bash",
                    r#"{"command":"npm run dev"}"#,
                )],
            ),
            ChatMessage::tool_result(
                "toolu_1",
                "[Still running as session 7: bashsend types into it.]",
            ),
        ]
    }

    fn body_of(client: &OpenAiClient, messages: Vec<ChatMessage>) -> Value {
        let (mut reader, _) = client.request_stream(messages).unwrap();
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn tool_names(body: &Value) -> Vec<String> {
        body["tools"]
            .as_array()
            .map(|tools| {
                tools
                    .iter()
                    .filter_map(|tool| tool["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One answer of the stand-in's: a status, any headers beyond the usual
    /// ones, and a body — an event stream when the status is 200.
    pub(super) struct Answer {
        pub(super) status: u16,
        pub(super) headers: Vec<(&'static str, &'static str)>,
        pub(super) body: String,
    }

    impl From<(u16, String)> for Answer {
        fn from((status, body): (u16, String)) -> Self {
            Self {
                status,
                headers: Vec::new(),
                body,
            }
        }
    }

    /// A provider stand-in answering its `n`th request with `answers[n]`, and
    /// handing each request's body back.
    pub(super) fn answering<A: Into<Answer>>(
        answers: Vec<A>,
    ) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        let (sent, received) = std::sync::mpsc::channel();
        let answers: Vec<Answer> = answers.into_iter().map(Into::into).collect();
        std::thread::spawn(move || {
            for Answer {
                status,
                headers,
                body,
            } in answers
            {
                let Ok((stream, _)) = listener.accept() else {
                    return;
                };
                let mut reader = BufReader::new(stream);
                let mut length = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut request = vec![0u8; length];
                let _ = reader.read_exact(&mut request);
                let _ = sent.send(String::from_utf8_lossy(&request).into_owned());
                let kind = if status == 200 {
                    "text/event-stream"
                } else {
                    "application/json"
                };
                let extra: String = headers
                    .iter()
                    .map(|(name, value)| format!("{name}: {value}\r\n"))
                    .collect();
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\n\
                     {extra}connection: close\r\n\r\n{body}",
                    body.len()
                );
                let mut stream = reader.into_inner();
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.flush();
            }
        });
        (base, received)
    }

    /// A whole Messages stream saying `text`.
    pub(super) fn messages_stream(text: &str) -> String {
        [
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 10, "output_tokens": 0}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}}),
            json!({"type": "message_stop"}),
        ]
        .iter()
        .map(|frame| format!("data: {frame}\n\n"))
        .collect()
    }

    /// A client of the stand-in at `base`, speaking the Messages wire as
    /// natively as the real host would be spoken to.
    fn stand_in_client(base: &str) -> OpenAiClient {
        OpenAiClient::new(native_cfg(base))
            .with_tools(offered())
            .with_deferred(deferred())
            .with_native_wire(Some(NativeWire::Messages))
    }

    /// A conversation holding a call made through `toolcall` sends it as
    /// the call it wraps once the request no longer offers `toolcall` —
    /// tool search turned off, or nothing left to defer — on every wire,
    /// and as the wrapper while it does (`docs/tools/tool-search.md`
    /// *Permissions, hooks and the record*).
    #[test]
    fn a_held_toolcall_is_sent_unwrapped_by_a_request_that_no_longer_offers_it() {
        use super::super::WireApi::{Anthropic, Chat, CloudCode, Ollama, Responses};
        let conversation = vec![
            ChatMessage::user("look at issue 7"),
            ChatMessage::assistant_tool_calls(
                "",
                vec![ToolCallSpec::function(
                    "t1",
                    tool_search::TOOL_CALL_TOOL_NAME,
                    tool_search::wrap_tool_call("mcp__gh__get_issue", r#"{"number":7}"#),
                )],
            ),
            ChatMessage::tool_result("t1", "issue 7"),
        ];
        let named = |body: &Value| body.to_string().matches("\"toolcall\"").count();
        for wire in [Chat, Responses, Anthropic, Ollama, CloudCode] {
            let mut cfg = ModelConfig::fallback();
            cfg.wire_api = wire;
            let off = OpenAiClient::new(cfg.clone()).with_tools(vec![tool("bash")]);
            let body = body_of(&off, conversation.clone());
            assert_eq!(named(&body), 0, "{wire:?}: {body}");
            assert!(
                body.to_string().contains("mcp__gh__get_issue"),
                "{wire:?}: {body}"
            );
            // Offered, the tool names it, and so does the call still
            // wrapped (and Ollama's result, which names its call's tool).
            let on = OpenAiClient::new(cfg)
                .with_tools(offered())
                .with_deferred(deferred());
            let body = body_of(&on, conversation.clone());
            assert!(named(&body) >= 2, "{wire:?}: {body}");
        }
    }

    #[test]
    fn a_client_renders_natively_where_its_wire_its_model_and_its_tools_allow() {
        let messages = running_round();
        let native = OpenAiClient::new(native_cfg("https://api.anthropic.com/v1"))
            .with_tools(offered())
            .with_deferred(deferred());
        let body = body_of(&native, messages.clone());
        assert_eq!(
            tool_names(&body),
            [
                "bash",
                "toolsearch",
                "bashlist",
                "bashsend",
                "mcp__gh__get_issue"
            ]
        );
        // The MCP tool defers; the companions ride whole, since the API
        // refuses a result that mixes their references with its text
        // (`NativeWire::first_level`), so the running shell's result is its
        // text alone.
        assert_eq!(deferred_names(&body), ["mcp__gh__get_issue"]);
        assert!(!body.to_string().contains("tool_reference"), "{body}");
        assert_eq!(
            body["messages"][2]["content"][0]["content"],
            "[Still running as session 7: bashsend types into it.]"
        );

        // Nothing deferred: the generic request.
        let plain =
            OpenAiClient::new(native_cfg("https://api.anthropic.com/v1")).with_tools(offered());
        assert_eq!(
            tool_names(&body_of(&plain, messages.clone())),
            ["bash", "toolsearch", "toolcall"]
        );

        // No search offered — a summary's request — loads nothing natively,
        // where every tool deferred would be refused.
        let summary = native.clone().with_tools(Vec::new());
        let body = body_of(&summary, messages.clone());
        assert!(body.get("tools").is_none(), "{body}");
        assert!(!body.to_string().contains("tool_reference"), "{body}");

        // A model the API serves no tool search on keeps the generic way, and so
        // does a client switched to one: the companions it deferred are
        // offered whole, since nothing would load them.
        let mut old = native_cfg("https://api.anthropic.com/v1");
        old.model = "claude-3-7-sonnet-20250219".to_string();
        let old = OpenAiClient::new(old)
            .with_tools(offered())
            .with_deferred(deferred());
        let generic = ["bash", "toolsearch", "toolcall", "bashlist", "bashsend"];
        assert_eq!(tool_names(&body_of(&old, messages.clone())), generic);
        let switched = native.with_model("claude-3-7-sonnet-20250219");
        let body = body_of(&switched, messages);
        assert_eq!(tool_names(&body), generic);
        assert!(deferred_names(&body).is_empty(), "{body}");
    }

    #[test]
    fn a_refused_native_request_is_sent_again_one_step_down_and_the_step_is_kept() {
        let refusal = r#"{"type":"error","error":{"type":"invalid_request_error",
            "message":"messages.1.content.0.content.1: tool_reference is not supported here"}}"#;
        let (base, bodies) = answering(vec![
            (400, refusal.to_string()),
            (200, messages_stream("ok")),
            (200, messages_stream("again")),
        ]);
        let client = stand_in_client(&base);
        let cancel = CancelToken::new();
        let outcome = client
            .stream_chat(running_round(), &cancel, |_| {})
            .expect("the request one step down is answered");
        assert_eq!(outcome.text.response, "ok");
        let refused = bodies.recv().unwrap();
        assert!(refused.contains("tool_reference"), "{refused}");
        let resent: Value = serde_json::from_str(&bodies.recv().unwrap()).unwrap();
        assert!(!resent.to_string().contains("tool_reference"), "{resent}");
        // The companions ride whole; searches still load natively.
        assert_eq!(
            tool_names(&resent),
            [
                "bash",
                "toolsearch",
                "bashlist",
                "bashsend",
                "mcp__gh__get_issue"
            ]
        );
        assert_eq!(deferred_names(&resent), ["mcp__gh__get_issue"]);
        assert_eq!(client.native_level(), NativeLevel::SearchOnly);

        // Kept, and shared by the client's clones: the next turn starts there.
        let next = client
            .clone()
            .stream_chat(running_round(), &cancel, |_| {})
            .unwrap();
        assert_eq!(next.text.response, "again");
        let third: Value = serde_json::from_str(&bodies.recv().unwrap()).unwrap();
        assert!(!third.to_string().contains("tool_reference"), "{third}");
        assert_eq!(deferred_names(&third), ["mcp__gh__get_issue"]);
    }

    #[test]
    fn a_result_mixing_text_and_references_is_refused_once_not_for_the_session() {
        // What the live Messages API answers a tool result holding its text
        // and a reference per companion. It names neither native field, so
        // it went unrecognized: every later request replayed the result and
        // was refused alike, and the session could not go on.
        let refusal = r#"{"type":"error","error":{"type":"invalid_request_error",
            "message":"Tool definitions/code execution functions cannot be mixed with other content"},
            "request_id":"req_011Ci75uMxJDWJUDWHSZk1hp"}"#;
        let (base, bodies) = answering(vec![
            (400, refusal.to_string()),
            (200, messages_stream("ok")),
        ]);
        let client = stand_in_client(&base);
        assert_eq!(client.native_level(), NativeLevel::Full);
        let outcome = client
            .stream_chat(running_round(), &CancelToken::new(), |_| {})
            .expect("the request one step down is answered");
        assert_eq!(outcome.text.response, "ok");
        let refused: Value = serde_json::from_str(&bodies.recv().unwrap()).unwrap();
        assert_eq!(
            refused["messages"][2]["content"][0]["content"][1]["type"], "tool_reference",
            "{refused}"
        );
        let resent: Value = serde_json::from_str(&bodies.recv().unwrap()).unwrap();
        assert!(!resent.to_string().contains("tool_reference"), "{resent}");
        assert_eq!(client.native_level(), NativeLevel::SearchOnly);
    }

    #[test]
    fn a_rebuilt_client_starts_at_the_step_its_session_already_paid_for() {
        let refusal = r#"{"type":"error","error":{"type":"invalid_request_error",
            "message":"messages.1.content.0.content.1: tool_reference is not supported here"}}"#;
        let (base, bodies) = answering(vec![
            (400, refusal.to_string()),
            (200, messages_stream("ok")),
            (200, messages_stream("again")),
        ]);
        let levels = NativeLevels::default();
        let cancel = CancelToken::new();
        stand_in_client(&base)
            .with_native_levels(&levels)
            .stream_chat(running_round(), &cancel, |_| {})
            .expect("the request one step down is answered");
        assert!(bodies.recv().unwrap().contains("tool_reference"));
        bodies.recv().unwrap();

        // The session rebuilds its backend — a server connected, a setting
        // changed — and the new client starts one step down: the refusal is
        // not paid again.
        let rebuilt = stand_in_client(&base).with_native_levels(&levels);
        assert_eq!(rebuilt.native_level(), NativeLevel::SearchOnly);
        let next = rebuilt
            .clone()
            .stream_chat(running_round(), &cancel, |_| {})
            .unwrap();
        assert_eq!(next.text.response, "again");
        let sent = bodies.recv().unwrap();
        assert!(!sent.contains("tool_reference"), "{sent}");

        // The step is the model's: another starts in full, and the first
        // keeps its step when the session switches back to it.
        let other = rebuilt.with_model("claude-sonnet-5");
        assert_eq!(other.native_level(), NativeLevel::Full);
        assert_eq!(
            other.with_model("claude-opus-5").native_level(),
            NativeLevel::SearchOnly
        );
        // A client no session binds starts in full, as a side request's does.
        assert_eq!(stand_in_client(&base).native_level(), NativeLevel::Full);
    }

    #[test]
    fn a_refusal_with_no_companions_to_shed_steps_down_to_the_generic_way() {
        let refusal = r#"{"type":"error","error":{"message":"tools.3.defer_loading: Extra inputs are not permitted"}}"#;
        let (base, bodies) = answering(vec![
            (400, refusal.to_string()),
            (200, messages_stream("ok")),
        ]);
        let client = stand_in_client(&base);
        let outcome = client
            .stream_chat(vec![ChatMessage::user("hi")], &CancelToken::new(), |_| {})
            .expect("the generic request is answered");
        assert_eq!(outcome.text.response, "ok");
        assert!(bodies.recv().unwrap().contains("defer_loading"));
        let resent: Value = serde_json::from_str(&bodies.recv().unwrap()).unwrap();
        assert_eq!(
            tool_names(&resent),
            ["bash", "toolsearch", "toolcall", "bashlist", "bashsend"]
        );
        assert!(!resent.to_string().contains("defer_loading"), "{resent}");
        assert_eq!(client.native_level(), NativeLevel::Generic);
    }

    #[test]
    fn a_failure_that_is_no_refusal_of_tool_search_is_not_sent_again() {
        let (base, bodies) = answering(vec![
            (
                400,
                r#"{"error":{"message":"prompt is too long"}}"#.to_string(),
            ),
            (200, messages_stream("never")),
        ]);
        let client = stand_in_client(&base);
        let error = client
            .stream_chat(vec![ChatMessage::user("hi")], &CancelToken::new(), |_| {})
            .unwrap_err();
        assert!(
            matches!(error, LlmError::Api { status: 400, .. }),
            "{error:?}"
        );
        assert!(bodies.recv().is_ok());
        // `stream_chat` returned: a request sent again would be here by now.
        assert!(bodies.try_recv().is_err(), "one request only");
        assert_eq!(client.native_level(), NativeLevel::Full);
    }
}

#[cfg(test)]
mod speed_tests {
    //! A fast request the Messages API refuses, through the client
    //! (`docs/llm/fast-mode.md` *When a fast request is refused*): which
    //! speed each request goes out at, and what the session is told.

    use std::time::{Duration, Instant};

    use super::native_tests::{Answer, answering, messages_stream};
    use super::*;
    use crate::llm::fast_mode::{Lane, News, Refusal};
    use crate::llm::tools::function_spec;

    /// A client of the stand-in at `base` with fast mode on.
    fn fast_client(base: &str, lane: &Lane) -> OpenAiClient {
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = super::super::WireApi::Anthropic;
        cfg.api_base = base.to_string();
        cfg.model = "claude-opus-5-5".to_string();
        cfg.api_key = Some("not-a-real-key".into());
        cfg.service_tier = Some("fast".to_string());
        OpenAiClient::new(cfg).with_speed_lane(lane)
    }

    fn answered(text: &str) -> Answer {
        (200, messages_stream(text)).into()
    }

    /// The API's `status`, its error's `message`, and the headers beside it.
    fn refused(status: u16, message: &str, headers: &[(&'static str, &'static str)]) -> Answer {
        Answer {
            status,
            headers: headers.to_vec(),
            body: json!({"type": "error", "error": {"type": "error", "message": message}})
                .to_string(),
        }
    }

    const LIMITED: &str = "This request would exceed your organization's rate limit of 4000000 \
                           fast mode input tokens per minute.";
    const MINUTE: Duration = Duration::from_secs(60);

    fn ask(client: &OpenAiClient) -> Result<StreamOutcome> {
        client.stream_chat(
            vec![ChatMessage::system("be brief"), ChatMessage::user("hi")],
            &CancelToken::new(),
            |_| {},
        )
    }

    fn said(outcome: Result<StreamOutcome>) -> String {
        outcome.expect("an answer").text.response
    }

    /// The requests the stand-in has had since this was last asked.
    fn requests(bodies: &Receiver<String>) -> Vec<serde_json::Value> {
        bodies
            .try_iter()
            .map(|body| serde_json::from_str(&body).expect("a request body"))
            .collect()
    }

    /// The `speed` of each of them.
    fn speeds(bodies: &Receiver<String>) -> Vec<Option<String>> {
        requests(bodies)
            .iter()
            .map(|body| body["speed"].as_str().map(str::to_string))
            .collect()
    }

    fn fast() -> Option<String> {
        Some("fast".to_string())
    }

    #[test]
    fn a_fast_request_past_its_limit_is_answered_at_standard_speed() {
        let (base, bodies) = answering(vec![
            refused(429, LIMITED, &[]),
            answered("ok"),
            answered("again"),
        ]);
        let lane = Lane::default();
        let client = fast_client(&base, &lane);
        assert_eq!(said(ask(&client)), "ok", "the turn never hears of it");
        let sent = requests(&bodies);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0]["speed"], "fast");
        assert!(sent[1].get("speed").is_none(), "{}", sent[1]);
        assert_eq!(sent[0]["messages"], sent[1]["messages"], "the same round");
        assert_eq!(sent[0]["system"], sent[1]["system"]);
        // While it lasts every client of the session asks at standard speed,
        // with nothing to be refused first.
        assert!(!lane.is_open(Instant::now()));
        assert_eq!(said(ask(&client.clone())), "again");
        assert_eq!(speeds(&bodies), [None]);
        assert_eq!(
            lane.take_news(),
            Some(News::Paused(Refusal::Limited(None), MINUTE))
        );
    }

    #[test]
    fn a_short_retry_after_is_sat_out_and_the_request_stays_fast() {
        let (base, bodies) = answering(vec![
            refused(429, LIMITED, &[("retry-after", "0")]),
            answered("ok"),
        ]);
        let lane = Lane::default();
        assert_eq!(said(ask(&fast_client(&base, &lane))), "ok");
        assert_eq!(speeds(&bodies), [fast(), fast()]);
        assert!(lane.is_open(Instant::now()));
        assert_eq!(lane.take_news(), None, "nothing worth saying");
    }

    #[test]
    fn a_request_sits_out_two_waits_and_no_more() {
        let limited = || refused(429, LIMITED, &[("retry-after", "0")]);
        let (base, bodies) = answering(vec![limited(), limited(), limited(), answered("ok")]);
        let lane = Lane::default();
        assert_eq!(said(ask(&fast_client(&base, &lane))), "ok");
        assert_eq!(speeds(&bodies), [fast(), fast(), fast(), None]);
        assert!(!lane.is_open(Instant::now()));
    }

    #[test]
    fn an_overloaded_fast_request_is_answered_at_standard_speed() {
        let (base, bodies) = answering(vec![
            refused(529, "Overloaded", &[("retry-after", "1")]),
            answered("ok"),
        ]);
        let lane = Lane::default();
        assert_eq!(said(ask(&fast_client(&base, &lane))), "ok");
        assert_eq!(speeds(&bodies), [fast(), None]);
        assert!(matches!(
            lane.take_news(),
            Some(News::Paused(Refusal::Overloaded(_), MINUTE))
        ));
    }

    #[test]
    fn a_speed_refused_for_good_turns_fast_mode_off_and_answers_the_turn() {
        for (answer, refusal) in [
            (
                refused(
                    429,
                    "This request would exceed your organization's rate limit of 0 fast mode \
                     input tokens per minute.",
                    &[("anthropic-fast-input-tokens-limit", "0")],
                ),
                Refusal::NoAccess,
            ),
            (
                refused(400, "speed: Extra inputs are not permitted", &[]),
                Refusal::Unserved,
            ),
        ] {
            let (base, bodies) = answering(vec![answer, answered("ok"), answered("again")]);
            let lane = Lane::default();
            let client = fast_client(&base, &lane);
            assert_eq!(said(ask(&client)), "ok");
            assert_eq!(said(ask(&client)), "again");
            assert_eq!(speeds(&bodies), [fast(), None, None]);
            assert_eq!(lane.take_news(), Some(News::Off(refusal)));
        }
    }

    #[test]
    fn a_failure_no_speed_gets_past_is_passed_on_as_it_is() {
        let spent = Answer {
            status: 429,
            headers: vec![("retry-after", "0")],
            body: r#"{"error":{"type":"rate_limit_error","message":"You have reached your limit.","details":{"error_code":"enforced_spend_limit_reached"}}}"#.to_string(),
        };
        let (base, bodies) = answering(vec![spent, answered("never")]);
        let lane = Lane::default();
        let error = ask(&fast_client(&base, &lane)).unwrap_err();
        // In the words every request of the API's gets for it.
        assert!(
            matches!(&error, LlmError::Api { status: 429, body } if body.contains("spend limit")),
            "{error:?}"
        );
        assert_eq!(speeds(&bodies), [fast()], "one request only");
        assert!(lane.is_open(Instant::now()));
        assert_eq!(lane.take_news(), None);
    }

    #[test]
    fn what_fails_at_standard_speed_too_takes_the_ordinary_path() {
        let (base, bodies) = answering(vec![
            refused(529, "Overloaded", &[]),
            refused(529, "Overloaded", &[]),
            answered("never"),
        ]);
        let error = ask(&fast_client(&base, &Lane::default())).unwrap_err();
        assert!(
            matches!(error, LlmError::Api { status: 529, .. }),
            "{error:?}"
        );
        assert_eq!(speeds(&bodies), [fast(), None], "once at each speed");
    }

    #[test]
    fn fast_mode_turned_off_mid_turn_reaches_the_turns_next_request() {
        // The running turn holds the client it started on, and each of its
        // requests is billed at the tier's rate.
        let (base, bodies) = answering(vec![answered("one"), answered("two")]);
        let lane = Lane::default();
        let turn = fast_client(&base, &lane);
        assert_eq!(said(ask(&turn)), "one");
        lane.close();
        assert_eq!(said(ask(&turn)), "two");
        assert_eq!(speeds(&bodies), [fast(), None]);
    }

    #[test]
    fn a_closed_lane_takes_the_tier_off_every_wire() {
        let (base, bodies) = answering(vec![
            Answer::from((200, "data: [DONE]\n\n".to_string())),
            Answer::from((200, "data: [DONE]\n\n".to_string())),
        ]);
        let lane = Lane::default();
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = base;
        cfg.api_key = Some("not-a-real-key".into());
        cfg.service_tier = Some("priority".to_string());
        let turn = OpenAiClient::new(cfg).with_speed_lane(&lane);
        ask(&turn).expect("an answer");
        lane.close();
        ask(&turn).expect("an answer");
        let sent = requests(&bodies);
        assert_eq!(sent[0]["service_tier"], "priority");
        assert!(sent[1].get("service_tier").is_none(), "{}", sent[1]);
    }

    #[test]
    fn esc_ends_the_wait_a_refusal_asked_for() {
        let (base, bodies) = answering(vec![
            refused(429, LIMITED, &[("retry-after", "10")]),
            answered("never"),
        ]);
        let lane = Lane::default();
        let client = fast_client(&base, &lane);
        let cancel = CancelToken::new();
        let esc = cancel.clone();
        let turn = std::thread::spawn(move || {
            client.stream_chat(vec![ChatMessage::user("hi")], &cancel, |_| {})
        });
        assert!(bodies.recv().is_ok(), "the request is out");
        esc.cancel();
        let outcome = turn.join().unwrap();
        assert!(matches!(outcome, Err(LlmError::Cancelled)), "{outcome:?}");
        assert!(bodies.try_recv().is_err(), "nothing sent again");
        assert_eq!(lane.take_news(), None);
    }

    #[test]
    fn a_refusal_of_the_speed_and_one_of_tool_search_are_each_answered() {
        // The two step a request down on their own accounts, whichever the
        // API reads first, and neither undoes the other.
        let deferred = || {
            Arc::new(tool_search::Catalog::new(vec![function_spec(
                "mcp__gh__get_issue",
                "A tool.",
                json!({"type": "object", "properties": {}}),
            )]))
        };
        let tool_refusal = || {
            refused(
                400,
                "tools.1.defer_loading: Extra inputs are not permitted",
                &[],
            )
        };
        let speed_refusal = || refused(429, LIMITED, &[]);
        for (first, second, sent) in [
            (
                tool_refusal(),
                speed_refusal(),
                [(fast(), true), (fast(), false), (None, false)],
            ),
            (
                speed_refusal(),
                tool_refusal(),
                [(fast(), true), (None, true), (None, false)],
            ),
        ] {
            let (base, bodies) = answering(vec![first, second, answered("ok")]);
            let client = fast_client(&base, &Lane::default())
                .with_tools(vec![
                    tool_search::tool_search_spec(),
                    tool_search::tool_call_spec(),
                ])
                .with_deferred(deferred())
                .with_native_wire(Some(NativeWire::Messages));
            assert_eq!(said(ask(&client)), "ok");
            let asked: Vec<(Option<String>, bool)> = requests(&bodies)
                .iter()
                .map(|body| {
                    let native = body["tools"].as_array().is_some_and(|tools| {
                        tools.iter().any(|tool| tool["defer_loading"] == true)
                    });
                    (body["speed"].as_str().map(str::to_string), native)
                })
                .collect();
            assert_eq!(asked, sent);
        }
    }
}
