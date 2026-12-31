//! The real LLM backend: an OpenAI-compatible streaming client and the pieces
//! that plug it into the app's [`ReplySource`](crate::stream::ReplySource) seam.
//!
//! This is the **I/O boundary** for a real model (like `main.rs`/`term.rs`): the
//! only place that speaks HTTP. The pure cores — [`config`] (the `providers.toml`
//! parse), [`thinking`] (the reasoning splitter), [`models::parse_models`], and
//! the payload/endpoint builders in [`openai`] — are unit-tested; the network
//! calls are verified by hand. See `docs/llm/llm.md`.
//!
//! Streaming runs on a plain OS thread (the
//! [`ReplySource::spawn`](crate::stream::ReplySource::spawn) contract), so
//! the HTTP client is **blocking** `reqwest`: a response is a `std::io::Read` we
//! drain line-by-line for SSE frames while polling the
//! [`CancelToken`](crate::stream::CancelToken) — the same cooperative-cancel
//! shape as `DummyAi`, with no nested tokio runtime.

pub mod agent;
pub mod agent_tools;
pub mod anthropic;
pub mod antigravity;
pub mod approval;
pub mod ask;
pub mod auth;
pub mod backend;
pub mod body;
pub mod cache;
pub mod chatgpt;
pub mod classifier;
pub mod claude;
pub mod cline;
pub mod cloud_code;
pub mod compaction;
pub mod config;
pub mod copilot;
mod device;
pub mod exec;
mod goal;
pub mod hooks;
pub mod imagegen;
pub mod keystore;
pub(crate) mod left_behind;
pub mod local;
mod loopback;
pub mod mcp;
mod message_text;
pub mod meta;
pub mod model_cache;
pub mod models;
pub mod ollama;
pub mod openai;
pub mod persistent;
mod persistent_tools;
pub mod prompt_suggestion;
pub mod reasoning;
pub mod recap;
pub mod responses;
pub mod retry;
pub mod secret_exec;
pub mod service_tier;
pub mod settings;
pub mod skill;
pub mod subagent;
pub mod task;
pub mod thinking;
pub mod thread_title;
mod tool_arguments;
pub mod tool_search;
pub mod tools;
pub mod ultra;
pub mod usage;
mod wire_history;
pub mod xai;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

pub use crate::images::AttachmentUrl;
pub use backend::LlmBackend;
pub use config::{AuthScheme, ModelConfig, ProvidersFile, ReasoningParam, Selection, WireApi};
pub use goal::{GoalOp, GoalRequest};
pub use keystore::EnvFile;
pub use message_text::MessageText;
pub use models::ModelEntry;
pub use persistent::{PersistentState, PersistentSupport};
pub use reasoning::{ReasoningEffort, ReasoningSupport, ThinkingMode};
pub use service_tier::{STANDARD_LABEL, ServiceTier, SpeedState};
pub use settings::{
    ModelSelection, PersistentSettings, Settings, SpeedSettings, ThinkingSettings, env_outranks,
};
pub use thread_title::PromptClearance;
pub use tool_arguments::ToolArguments;

/// One message in a chat-completion request.
///
/// The base shape is `{role, content}`; two optional fields carry the
/// tool-calling turn (see `docs/tools/tools.md`), both `skip_serializing_if`-guarded
/// so an ordinary system/user/assistant message serializes byte-for-byte as
/// before:
/// - `tool_calls` — on an **assistant** message, the function calls the model
///   requested (echoed back verbatim so the provider can pair the results);
/// - `tool_call_id` — on a **`role:"tool"`** message, which call this output
///   answers.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: MessageContent,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCallSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

/// One entry of an assistant message's `tool_calls` array — the Chat
/// Completions `{"id","type":"function","function":{"name","arguments"}}`
/// shape. `arguments` is the raw JSON string the model emitted.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolCallSpec {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionCall,
}

/// The `function` object of a [`ToolCallSpec`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: ToolArguments,
}

impl ToolCallSpec {
    /// A function tool call echoed back to the provider.
    #[must_use]
    pub fn function(
        id: impl Into<String>,
        name: impl Into<String>,
        arguments: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            kind: "function".to_string(),
            function: FunctionCall {
                name: name.into(),
                arguments: ToolArguments::from(arguments.into()),
            },
        }
    }
}

/// A chat message's content: the classic plain string, or the multimodal
/// parts array a vision request uses (text + `data:`-URL images). `untagged`
/// so `Text` serializes as a bare JSON string — the shape every
/// OpenAI-compatible endpoint accepts — and only image-carrying messages pay
/// the array form. See `docs/context/context.md`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum MessageContent {
    Text(MessageText),
    Parts(Vec<ContentPart>),
}

/// A message's text, with any image parts dropped — what a tool result and
/// an assistant echo carry on a wire that takes no picture there. Borrowed
/// when the content is one string, joined (and so owned) when it is parts.
pub(crate) fn flatten_text(content: &MessageContent) -> Cow<'_, str> {
    match content {
        MessageContent::Text(text) => Cow::Borrowed(text.as_str()),
        MessageContent::Parts(parts) => Cow::Owned(
            parts
                .iter()
                .filter_map(|part| match part {
                    ContentPart::Text { text, .. } => Some(text.as_str()),
                    ContentPart::ImageUrl { .. } => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    }
}

/// One element of a multimodal content array — OpenAI's
/// `{"type": "text", …}` / `{"type": "image_url", …}` shape.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text {
        text: MessageText,
        /// A prompt-caching breakpoint (`docs/llm/prompt-caching.md`), set on the
        /// round's copy of the messages by [`cache::apply_cache_breakpoints`]
        /// for the models that need one; absent — and unserialized — on
        /// every other part.
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<CacheControl>,
    },
    ImageUrl {
        image_url: ImageUrl,
    },
}

/// The `cache_control: {"type": "ephemeral"}` marker an explicit-caching
/// provider reads a breakpoint from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct CacheControl {
    #[serde(rename = "type")]
    pub kind: &'static str,
}

impl CacheControl {
    /// The one marker the providers define.
    pub const EPHEMERAL: Self = Self { kind: "ephemeral" };
}

/// The `image_url` object of an image part. `url` is a base64 `data:` URL —
/// the attachment is embedded, never fetched — held by reference: it is the
/// session's one encoding of the picture ([`AttachmentUrl`]), which every
/// copy of the messages shares rather than duplicating megabytes of base64
/// per round (`docs/performance/memory.md`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ImageUrl {
    pub url: AttachmentUrl,
}

impl ContentPart {
    #[must_use]
    pub fn text(t: impl Into<MessageText>) -> Self {
        Self::Text {
            text: t.into(),
            cache_control: None,
        }
    }

    #[must_use]
    pub fn image(url: impl Into<AttachmentUrl>) -> Self {
        Self::ImageUrl {
            image_url: ImageUrl { url: url.into() },
        }
    }
}

impl ChatMessage {
    #[must_use]
    pub fn new(role: &str, c: impl Into<MessageText>) -> Self {
        Self {
            role: role.into(),
            content: MessageContent::Text(c.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    /// A multimodal message — a text part plus image parts (vision).
    #[must_use]
    pub fn with_parts(role: &str, parts: Vec<ContentPart>) -> Self {
        Self {
            role: role.into(),
            content: MessageContent::Parts(parts),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    /// An assistant message that requested tool calls (its `content` may be
    /// empty when the model only called tools). Echoed back so the provider
    /// can pair each `role:"tool"` result to its call (see `docs/tools/tools.md`).
    #[must_use]
    pub fn assistant_tool_calls(
        text: impl Into<MessageText>,
        tool_calls: Vec<ToolCallSpec>,
    ) -> Self {
        Self {
            role: "assistant".to_string(),
            content: MessageContent::Text(text.into()),
            tool_calls,
            tool_call_id: None,
        }
    }

    /// A `role:"tool"` result message answering the call `tool_call_id`.
    #[must_use]
    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<MessageText>) -> Self {
        Self {
            role: "tool".to_string(),
            content: MessageContent::Text(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
        }
    }

    #[must_use]
    pub fn system(c: impl Into<MessageText>) -> Self {
        Self::new("system", c)
    }

    #[must_use]
    pub fn user(c: impl Into<MessageText>) -> Self {
        Self::new("user", c)
    }

    #[must_use]
    pub fn assistant(c: impl Into<MessageText>) -> Self {
        Self::new("assistant", c)
    }
}

/// A failure talking to a provider. [`std::fmt::Display`] gives the user-facing
/// message surfaced as a red `StreamEvent::Error`.
#[derive(Debug)]
pub enum LlmError {
    /// A transport failure on a connection that **was** made — a stall past the
    /// per-operation timeout, a reset mid-exchange, a body read that failed.
    Http(String),
    /// No connection could be made to `host` at all: the name would not
    /// resolve, the TCP connect was refused or timed out, the TLS handshake
    /// failed, or the proxy in front of it could not be reached. The machine
    /// is offline, or the host is — and the retry policy *waits* for it
    /// rather than spending its bounded budget (`docs/llm/offline.md`). `host` is
    /// the host (and non-default port) the request was for; `message` the
    /// transport's own account, cause chain included.
    Unreachable { host: String, message: String },
    /// A non-2xx HTTP response, with the provider's error body.
    Api { status: u16, body: String },
    /// The response body didn't match the expected shape.
    Decode(String),
    /// The request was cancelled (the user interrupted or closed the picker).
    Cancelled,
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(e) => write!(f, "request failed: {e}"),
            Self::Unreachable { host, message } => write!(f, "could not reach {host}: {message}"),
            Self::Api { status, body } => {
                let body = body.trim();
                if body.is_empty() {
                    write!(f, "provider returned HTTP {status}")
                } else {
                    // Keep the surfaced error to one tidy line.
                    let flat: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
                    let flat = truncate_chars(&flat, 300);
                    // Status 0 is a failure reported inside a 200 stream,
                    // which has no status of its own to name.
                    if *status == 0 {
                        write!(f, "{flat}")
                    } else {
                        write!(f, "HTTP {status}: {flat}")
                    }
                }
            }
            Self::Decode(e) => write!(f, "could not decode the response: {e}"),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for LlmError {}

impl LlmError {
    /// Classify a failed `reqwest` send at the one seam that still has the
    /// typed error: a connection-level failure (`is_connect` — DNS, TCP, TLS,
    /// the connect timeout, an unreachable proxy) is [`Unreachable`], naming
    /// the host the request was for; anything else is a plain [`Http`]. Both
    /// carry the error's **whole cause chain**: `reqwest`'s own `Display` stops
    /// at `error sending request for url (…)`, and the part a user can act on
    /// (`Connection refused`, `failed to lookup address information`) is two
    /// sources down. See `docs/llm/offline.md`.
    ///
    /// [`Unreachable`]: LlmError::Unreachable
    /// [`Http`]: LlmError::Http
    pub(crate) fn transport(error: &reqwest::Error) -> Self {
        let message = transport_message(error);
        if error.is_connect() {
            let host = error
                .url()
                .map_or_else(|| "the provider".to_string(), host_label);
            return Self::Unreachable { host, message };
        }
        Self::Http(message)
    }

    /// A failed read of a response body: the `io::Error` the blocking client
    /// wraps its own error in, the cause — a reset, a stream closed early —
    /// further down. Always [`Http`](LlmError::Http): the connection existed,
    /// so there is nothing to wait for; the message walks the chain the way
    /// [`transport`](Self::transport) does for a send.
    pub(crate) fn body_read(error: &std::io::Error) -> Self {
        Self::Http(error_chain_message(error))
    }
}

/// `host[:port]` for a request URL — the port only when the URL names one
/// explicitly (`127.0.0.1:11434`), since `api.venice.ai:443` would say
/// nothing the scheme does not. What the status line's `No connection to …`
/// row names (`docs/llm/offline.md`).
pub(crate) fn host_label(url: &reqwest::Url) -> String {
    let host = url.host_str().unwrap_or("the provider");
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    }
}

/// A failed send's message: the error and every cause under it
/// ([`error_chain_message`]).
pub(crate) fn transport_message(error: &reqwest::Error) -> String {
    error_chain_message(error)
}

/// An error and every cause under it, joined `: ` — a layer whose own text
/// already spells its source (hyper's do) is not repeated.
fn error_chain_message(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let part = cause.to_string();
        if !part.is_empty() && !text.contains(&part) {
            text.push_str(": ");
            text.push_str(&part);
        }
        source = cause.source();
    }
    text
}

/// How often a blocked turn thread looks at its [`CancelToken`] — the
/// transport's 20 ms cadence (`docs/extensions/mcp.md`, `docs/input/interrupt.md`).
///
/// [`CancelToken`]: crate::stream::CancelToken
const CANCEL_POLL: Duration = Duration::from_millis(20);

/// Run blocking work on a worker thread while polling `cancel` on the 20 ms
/// cadence — the transport's own contract (`docs/extensions/mcp.md`), which anything
/// that blocks a turn's thread must obey. `None` means the turn was
/// cancelled (or the worker died); the thread is abandoned rather than
/// joined, exactly as a cancelled transport wait abandons its POST.
///
/// A token refresh is a blocking HTTP call, so running it inline on the tool
/// thread made Esc dead for the token endpoint's whole timeout; an image
/// generation takes minutes, and runs here for the same reason
/// (`docs/tools/imagegen.md`).
pub(crate) fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    cancel: &crate::stream::CancelToken,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    loop {
        if cancel.is_cancelled() {
            return None;
        }
        match rx.recv_timeout(CANCEL_POLL) {
            Ok(value) => return Some(value),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// The module's result alias.
pub type Result<T> = std::result::Result<T, LlmError>;

/// Truncate to at most `max` chars, adding an ellipsis when cut.
fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max).collect();
    format!("{head}…")
}

/// Build a blocking HTTP client: env proxies (`HTTPS_PROXY`) are picked up
/// automatically; the agent proxy's custom CA is added from `SSL_CERT_FILE` /
/// `ALTER_ZERO_CA_FILE` so `rustls` trusts it. A short connect timeout bounds a
/// hung connect (DNS + TCP + TLS — a blackholed host fails in seconds, not
/// after the full per-operation deadline).
///
/// `op_timeout` is applied via [`reqwest::blocking::ClientBuilder::timeout`],
/// which in the blocking client is a **per-operation** deadline — it bounds the
/// send/header exchange *and* each individual body `read()` (a fresh deadline
/// per read), **not** the total request. It is purely a **stall detector**: an
/// operation that sits longer than this is treated as failed and handed to the
/// retry policy. Cancellation does *not* ride on it — the streaming path runs
/// its blocking operations on a detached transport thread and polls the
/// `CancelToken` while receiving from it (`openai::drain_stream`), so
/// `op_timeout` can be generous (a vision request uploads megabytes of base64)
/// without costing interrupt latency.
///
/// # Errors
/// Returns [`LlmError::Http`] if the client can't be built.
///
/// Clients are cached per `op_timeout` for the life of the process (a
/// `reqwest` client is an `Arc` handle): building one per attempt re-read and
/// re-parsed the CA bundle every turn and — because each fresh client starts
/// an empty connection pool — paid a full TLS handshake per request, defeating
/// the `pool_idle_timeout` set here. The env config a client bakes in (proxy,
/// CA paths) never changes mid-process (this crate forbids `set_var`).
pub(crate) fn http_client(op_timeout: Duration) -> Result<reqwest::blocking::Client> {
    cached_client(op_timeout, ClientKind::Provider)
}

/// The client **MCP servers** are spoken to with (`docs/extensions/mcp.md`).
/// It is reqwest's own rather than the blocking one: a server is waited on
/// for minutes at a time, by several requests at once and by a stream that
/// stays open all session, and a request here is a task its caller can drop
/// at once instead of a thread that sits in a read. It has no deadline of
/// its own, every request running on its caller's budget. Two more
/// differences from [`http_client`]:
///
/// **Every request names this client** — a `User-Agent` of
/// [`crate::mcp::user_agent`], set on the client so no request can go out
/// without one; a header of that name on a request (an entry's own) replaces
/// it. reqwest sends none by itself, and a request naming no client is what
/// a gateway's stock rules turn away: a `403` web page from the firewall,
/// the server never asked.
///
/// **A redirect is followed only while every hop stays on the origin the
/// request went to** (ten hops at most). What an MCP request carries — the
/// config's own headers, an API key among them, and the bearer — rides every
/// hop, and reqwest strips only `Authorization` and cookies when a redirect
/// changes host, so a server that bounced the request elsewhere would hand
/// the rest away. A stopped redirect comes back as its own `3xx` response,
/// which the transport reports.
///
/// # Errors
/// Returns [`LlmError::Http`] if the client can't be built.
pub(crate) fn mcp_http_client() -> Result<reqwest::Client> {
    static CLIENT: Shared<(), reqwest::Client> = Shared::new();
    CLIENT.get((), || {
        client_builder(ClientKind::McpServer)
            .build()
            .map_err(|e| LlmError::Http(e.to_string()))
    })
}

/// [`http_client`] for an **MCP sign-in** — the metadata documents, the
/// registration, the token requests: named like every request to the server
/// itself ([`mcp_http_client`]), since an authorization server sits behind
/// the same kind of gateway and usually the very same one. Any redirect is
/// followed, as for a provider: these requests carry none of an entry's
/// headers, and a metadata document may be served from elsewhere.
///
/// # Errors
/// Returns [`LlmError::Http`] if the client can't be built.
pub(crate) fn mcp_auth_http_client(op_timeout: Duration) -> Result<reqwest::blocking::Client> {
    cached_client(op_timeout, ClientKind::McpAuth)
}

/// What a cached client is for, which decides the redirects it follows and
/// whether its requests name this app by themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ClientKind {
    /// A model provider's: reqwest's default redirects (any, ten hops at
    /// most) and no `User-Agent` of its own — the requests that need one
    /// name the client their provider expects.
    Provider,
    /// An MCP server's: named, and only redirects staying on the first
    /// request's origin.
    McpServer,
    /// An MCP sign-in's: named, and any redirect.
    McpAuth,
    /// Muse device login and key exchange require a named client and
    /// direct replies from the API (`docs/providers/meta.md`).
    MetaAuth,
}

fn cached_client(op_timeout: Duration, kind: ClientKind) -> Result<reqwest::blocking::Client> {
    static CLIENTS: Shared<(Duration, ClientKind), reqwest::blocking::Client> = Shared::new();
    CLIENTS.get((op_timeout, kind), || {
        reqwest::blocking::ClientBuilder::from(client_builder(kind))
            .timeout(op_timeout)
            .build()
            .map_err(|e| LlmError::Http(e.to_string()))
    })
}

/// One value for each key, made as it is first asked for. Whoever asks for
/// it meanwhile waits for that one rather than make another: MCP servers
/// connect all at once, and a blocking client too many was a thread with a
/// runtime of its own, put up only to be taken down. Asking for one waits
/// for no other key's.
struct Shared<K, V>(Mutex<BTreeMap<K, Arc<Mutex<Option<V>>>>>);

impl<K: Ord, V: Clone> Shared<K, V> {
    const fn new() -> Self {
        Self(Mutex::new(BTreeMap::new()))
    }

    /// The value of `key`, by `make` if there is none yet. An error is not
    /// kept: the next to ask tries again.
    fn get<E>(
        &self,
        key: K,
        make: impl FnOnce() -> std::result::Result<V, E>,
    ) -> std::result::Result<V, E> {
        let place = {
            let mut places = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(places.entry(key).or_default())
        };
        let mut place = place.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(made) = &*place {
            return Ok(made.clone());
        }
        let made = make()?;
        *place = Some(made.clone());
        Ok(made)
    }
}

/// What every client of a `kind` is built from, blocking or not.
fn client_builder(kind: ClientKind) -> reqwest::ClientBuilder {
    let mut builder = reqwest::Client::builder()
        .pool_idle_timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(10));
    if kind != ClientKind::Provider {
        builder = builder.user_agent(crate::mcp::user_agent());
    }
    if kind == ClientKind::MetaAuth {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    } else if kind == ClientKind::McpServer {
        builder = builder.redirect(reqwest::redirect::Policy::custom(|attempt| {
            let same_origin = attempt
                .previous()
                .first()
                .is_some_and(|first| first.origin() == attempt.url().origin());
            if attempt.previous().len() >= 10 {
                attempt.error("too many redirects")
            } else if same_origin {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }));
    }
    for cert in extra_root_certificates() {
        builder = builder.add_root_certificate(cert);
    }
    builder
}

/// Extra trust roots loaded from `ALTER_ZERO_CA_FILE` or `SSL_CERT_FILE` — the
/// agent proxy's CA bundle, so real calls work behind it. Best-effort: an
/// unreadable or malformed file yields no extra roots (the built-in Mozilla
/// roots still apply). Boundary code — reads the environment and the filesystem.
fn extra_root_certificates() -> Vec<reqwest::Certificate> {
    let Some(path) = crate::env_paths::var("ALTER_ZERO_CA_FILE")
        .or_else(|| crate::env_paths::var("SSL_CERT_FILE"))
    else {
        return Vec::new();
    };
    let Ok(pem) = std::fs::read(&path) else {
        return Vec::new();
    };
    reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Threads that ask for one at the same time share the first's: a
    /// client no one keeps is a thread and its memory for nothing.
    #[test]
    fn those_who_ask_at_once_share_one() {
        let shared: Shared<u8, usize> = Shared::new();
        let made = AtomicUsize::new(0);
        let together = Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    together.wait();
                    let got = shared.get(1, || {
                        std::thread::sleep(Duration::from_millis(20));
                        Ok::<_, ()>(made.fetch_add(1, Ordering::Relaxed))
                    });
                    assert_eq!(got, Ok(0));
                });
            }
        });
        assert_eq!(made.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn one_that_could_not_be_made_is_tried_again() {
        let shared: Shared<u8, usize> = Shared::new();
        assert_eq!(shared.get(1, || Err("no")), Err("no"));
        assert_eq!(shared.get(1, || Ok::<_, &str>(7)), Ok(7));
        assert_eq!(shared.get(1, || Err("not asked")), Ok(7));
    }

    #[test]
    fn nobody_waits_for_one_of_another_kind() {
        let shared: Shared<u8, usize> = Shared::new();
        let got = shared.get(1, || {
            assert_eq!(shared.get(2, || Ok::<_, ()>(2)), Ok(2));
            Ok::<_, ()>(1)
        });
        assert_eq!(got, Ok(1));
    }

    #[test]
    fn off_thread_hands_back_what_the_work_returned() {
        let cancel = crate::stream::CancelToken::new();
        assert_eq!(off_thread(|| 6 * 7, &cancel), Some(42));
    }

    #[test]
    fn off_thread_returns_at_once_when_the_turn_is_cancelled() {
        // The work would block for a minute; Esc must not wait for it.
        let cancel = crate::stream::CancelToken::new();
        let (_hold, release) = std::sync::mpsc::channel::<()>();
        let started = std::time::Instant::now();
        let canceller = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            canceller.cancel();
        });
        let result = off_thread(
            move || {
                let _ = release.recv_timeout(Duration::from_secs(60));
                1
            },
            &cancel,
        );
        assert_eq!(result, None);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn message_constructors_set_role() {
        assert_eq!(ChatMessage::system("a").role, "system");
        assert_eq!(ChatMessage::user("a").role, "user");
        assert_eq!(ChatMessage::assistant("a").role, "assistant");
    }

    #[test]
    fn text_content_serializes_as_a_bare_string() {
        // The classic chat-completions shape: `"content": "hi"` — every
        // OpenAI-compatible endpoint accepts it, so imageless messages (the
        // overwhelmingly common case) never pay the parts-array form.
        let json = serde_json::to_value(ChatMessage::user("hi")).unwrap();
        assert_eq!(json, serde_json::json!({"role": "user", "content": "hi"}));
    }

    #[test]
    fn parts_content_serializes_as_the_openai_multimodal_array() {
        let msg = ChatMessage::with_parts(
            "user",
            vec![
                ContentPart::text("what is this?"),
                ContentPart::image("data:image/png;base64,AAAA"),
            ],
        );
        let json = serde_json::to_value(msg).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "role": "user",
                "content": [
                    {"type": "text", "text": "what is this?"},
                    {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAAA"}},
                ],
            })
        );
    }

    #[test]
    fn cloning_a_message_shares_its_image_bytes() {
        // A turn's request is built from a copy of the conversation and every
        // agentic round copies it again: an attachment's megabytes of base64
        // must ride those copies by reference (`docs/performance/memory.md`).
        let msg = ChatMessage::with_parts(
            "user",
            vec![
                ContentPart::text("look"),
                ContentPart::image("data:image/png;base64,AAAA"),
            ],
        );
        let copy = msg.clone();
        let (MessageContent::Parts(a), MessageContent::Parts(b)) = (&msg.content, &copy.content)
        else {
            panic!("parts");
        };
        let (ContentPart::ImageUrl { image_url: a }, ContentPart::ImageUrl { image_url: b }) =
            (&a[1], &b[1])
        else {
            panic!("an image part");
        };
        assert!(
            AttachmentUrl::ptr_eq(&a.url, &b.url),
            "one allocation, shared"
        );
    }

    #[test]
    fn assistant_tool_call_message_serializes_the_tool_calls_array() {
        let msg = ChatMessage::assistant_tool_calls(
            "",
            vec![ToolCallSpec::function(
                "call_1",
                "bash",
                r#"{"command":"ls"}"#,
            )],
        );
        let json = serde_json::to_value(msg).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "bash", "arguments": "{\"command\":\"ls\"}"}
                }]
            })
        );
    }

    #[test]
    fn cloning_a_message_shares_its_verbatim_tool_arguments() {
        let arguments = r#" { "path": "猫.tsx", "content": "a\n\"b\"\\c" } "#;
        let message = ChatMessage::assistant_tool_calls(
            "",
            vec![ToolCallSpec::function("call_write", "write", arguments)],
        );
        let copy = message.clone();
        let original = &message.tool_calls[0].function.arguments;
        let cloned = &copy.tool_calls[0].function.arguments;
        assert_eq!(original.as_str(), arguments);
        assert_eq!(cloned.as_str(), arguments);
        assert_eq!(
            original.as_ptr(),
            cloned.as_ptr(),
            "request snapshots must share the generated source allocation"
        );
    }

    #[test]
    fn tool_arguments_serialize_with_the_original_json_bytes() {
        let arguments = r#" { "path": "猫.tsx", "content": "a\n\"b\"\\c" } "#;
        let message = ChatMessage::assistant_tool_calls(
            "",
            vec![ToolCallSpec::function("call_write", "write", arguments)],
        );
        assert_eq!(
            serde_json::to_string(&message).expect("message serializes"),
            r#"{"role":"assistant","content":"","tool_calls":[{"id":"call_write","type":"function","function":{"name":"write","arguments":" { \"path\": \"猫.tsx\", \"content\": \"a\\n\\\"b\\\"\\\\c\" } "}}]}"#,
        );
    }

    #[test]
    fn the_retained_wire_prefix_reuses_its_tool_arguments_allocation() {
        let arguments = r#" { "path": "猫.tsx", "content": "a\n\"b\"\\c" } "#;
        let request = vec![
            ChatMessage::assistant_tool_calls(
                "",
                vec![ToolCallSpec::function("provider_call", "write", arguments)],
            ),
            ChatMessage::tool_result("provider_call", "written"),
        ];
        let original = request[0].tool_calls[0].function.arguments.as_ptr();
        let mut history = wire_history::WireHistory::default();
        history.remember(&request);
        let mut reconstructed = vec![
            ChatMessage::assistant_tool_calls(
                "",
                vec![ToolCallSpec::function("replayed_call", "write", arguments)],
            ),
            ChatMessage::tool_result("replayed_call", "written"),
            ChatMessage::user("continue"),
        ];
        history.restore(&mut reconstructed);
        assert_eq!(reconstructed[0].tool_calls[0].id, "provider_call");
        assert_eq!(
            reconstructed[0].tool_calls[0].function.arguments.as_ptr(),
            original,
            "remembering the wire prefix must share its source bytes"
        );
    }

    #[test]
    fn tool_result_message_carries_the_call_id() {
        let msg = ChatMessage::tool_result("call_1", "hello\n");
        let json = serde_json::to_value(msg).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "role": "tool",
                "content": "hello\n",
                "tool_call_id": "call_1"
            })
        );
    }

    #[test]
    fn a_plain_message_omits_the_tool_fields() {
        // The skip_serializing_if guards mean ordinary messages are unchanged.
        let json = serde_json::to_value(ChatMessage::user("hi")).unwrap();
        assert_eq!(json, serde_json::json!({"role": "user", "content": "hi"}));
        assert!(json.get("tool_calls").is_none());
        assert!(json.get("tool_call_id").is_none());
    }

    #[test]
    fn api_error_flattens_and_trims_the_body() {
        let e = LlmError::Api {
            status: 401,
            body: "  {\n  \"error\": \"bad key\"\n}  ".to_string(),
        };
        let shown = e.to_string();
        assert!(shown.starts_with("HTTP 401: "));
        assert!(!shown.contains('\n'), "flattened to one line");
        assert!(shown.contains("bad key"));
    }

    #[test]
    fn api_error_with_empty_body_reports_the_status() {
        let e = LlmError::Api {
            status: 500,
            body: String::new(),
        };
        assert_eq!(e.to_string(), "provider returned HTTP 500");
    }

    #[test]
    fn an_in_band_failure_names_no_http_status() {
        // Status 0 is a failure the server reported inside a 200 stream
        // (`openai::parse_sse_error`): there is no status to name, and
        // `HTTP 0` would read as one.
        let e = LlmError::Api {
            status: 0,
            body: "Model unloaded.".to_string(),
        };
        assert_eq!(e.to_string(), "Model unloaded.");
    }

    #[test]
    fn truncate_chars_adds_an_ellipsis_when_cut() {
        assert_eq!(truncate_chars("hello", 10), "hello");
        assert_eq!(truncate_chars("hello", 3), "hel…");
    }

    // --- a lost connection (`docs/llm/offline.md`) -----------------------------

    #[test]
    fn an_unreachable_host_displays_as_could_not_reach_it() {
        let err = LlmError::Unreachable {
            host: "api.venice.ai".into(),
            message: "tcp connect error: Network is unreachable".into(),
        };
        assert_eq!(
            err.to_string(),
            "could not reach api.venice.ai: tcp connect error: Network is unreachable"
        );
    }

    #[test]
    fn host_label_names_the_host_and_only_a_non_default_port() {
        let label = |s: &str| host_label(&reqwest::Url::parse(s).unwrap());
        assert_eq!(label("https://api.venice.ai/api/v1/chat"), "api.venice.ai");
        assert_eq!(label("http://127.0.0.1:11434/api/chat"), "127.0.0.1:11434");
        assert_eq!(label("https://proxy.example:443/v1"), "proxy.example");
    }

    #[test]
    fn a_refused_connect_classifies_as_unreachable_naming_the_host() {
        // Offline-safe: the kernel refuses a connect to a loopback port nothing
        // listens on at once — the shape a provider gives when the machine has
        // no route to it.
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .unwrap();
        let err = client
            .get(format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .send()
            .unwrap_err();
        match LlmError::transport(&err) {
            LlmError::Unreachable { host, message } => {
                assert_eq!(host, format!("127.0.0.1:{port}"));
                assert!(
                    message.to_ascii_lowercase().contains("connect"),
                    "the transport's own words are kept: {message}"
                );
            }
            other => panic!("a refused connect should be Unreachable, got {other:?}"),
        }
    }

    #[test]
    fn a_body_read_failure_names_its_cause_chain() {
        // A streamed body's read error reaches the transport as an
        // `io::Error` wrapping the HTTP client's own error, whose cause — the
        // connection reset, the stream closed early — is further down. The
        // message walks the whole chain, as `transport` does for a send.
        #[derive(Debug)]
        struct Reset;
        impl std::fmt::Display for Reset {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("connection reset by peer")
            }
        }
        impl std::error::Error for Reset {}
        #[derive(Debug)]
        struct BodyError(Reset);
        impl std::fmt::Display for BodyError {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("request or response body error")
            }
        }
        impl std::error::Error for BodyError {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        let io = std::io::Error::other(BodyError(Reset));
        assert_eq!(
            LlmError::body_read(&io).to_string(),
            "request failed: request or response body error: connection reset by peer"
        );
        // A bare I/O error keeps its one line.
        let plain = std::io::Error::new(std::io::ErrorKind::TimedOut, "operation timed out");
        assert_eq!(
            LlmError::body_read(&plain).to_string(),
            "request failed: operation timed out"
        );
    }

    /// Serve one request on a loopback port and hand back its head — the
    /// request line and headers, lowercased.
    fn one_request_head() -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/",
            listener.local_addr().unwrap().port()
        );
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                    break;
                }
                head.push_str(&line.to_ascii_lowercase());
            }
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = tx.send(head);
        });
        (url, rx)
    }

    #[test]
    fn every_mcp_client_names_this_app() {
        // A request naming no client is what a gateway's stock rules refuse
        // — a 403 web page before the server is asked anything — so both
        // clients MCP traffic rides send a `User-Agent` by construction: the
        // one a server's requests go out on, and the one its sign-in uses.
        let expected = format!("user-agent: {}\r\n", crate::mcp::user_agent());
        let (url, served) = one_request_head();
        get(&url, |request| request);
        let (auth_url, auth) = one_request_head();
        let client = mcp_auth_http_client(Duration::from_secs(5)).unwrap();
        client.get(&auth_url).send().unwrap();
        for head in [served, auth] {
            let head = head.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(head.contains(&expected), "no client named in: {head}");
        }
    }

    /// One GET through the client MCP servers are spoken to with.
    fn get(url: &str, with: impl FnOnce(reqwest::RequestBuilder) -> reqwest::RequestBuilder) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let request = with(mcp_http_client().unwrap().get(url));
        runtime.block_on(request.send()).unwrap();
    }

    #[test]
    fn a_request_s_own_user_agent_replaces_the_default() {
        // An entry's `headers` may name a client of their own (a server that
        // gates on one): it is sent alone, never beside ours.
        let (url, head) = one_request_head();
        get(&url, |request| {
            request.header("User-Agent", "their-client/2")
        });
        let head = head.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(head.contains("user-agent: their-client/2\r\n"), "{head}");
        assert_eq!(head.matches("user-agent:").count(), 1, "{head}");
    }

    #[test]
    fn a_failure_to_build_the_request_stays_a_plain_transport_error() {
        // A reqwest error that is not about connecting — here an unsupported
        // scheme, which fails before any socket is opened — keeps the old
        // `Http` shape, so only a connection that cannot be made waits for
        // one (`docs/llm/offline.md`).
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .unwrap();
        let err = client.get("ftp://127.0.0.1/x").send().unwrap_err();
        assert!(
            matches!(LlmError::transport(&err), LlmError::Http(_)),
            "not a connect failure: {err}"
        );
    }
}
