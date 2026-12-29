//! The three MCP transports (`docs/extensions/mcp.md`) behind one blocking
//! `request`/`notify` surface — boundary code, verified against in-process
//! fixtures (a scripted `sh` stdio server, `std::net::TcpListener` HTTP
//! servers) so the suite needs no network.
//!
//! A connection takes requests from several threads at once. Each waits for
//! its own answer, within its own budget and no longer than its turn
//! ([`super::waiting`]), so a task is asked after while a tool call runs and
//! a question to the user holds nothing else up. What a server says without
//! being asked goes to the connection's [`ServerEar`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, SemaphorePermit};

use crate::json_text::JsonText;
use crate::mcp::{
    CANCELLED, ELICITATION_COMPLETE, ElicitAnswer, Incoming, PROMPTS_LIST_CHANGED, ParamHeader,
    RESOURCES_LIST_CHANGED, RpcError, ServerRequest, TOOLS_LIST_CHANGED, notification,
    parse_incoming, server_request_answer, server_response,
};
use crate::stream::CancelToken;

use super::waiting::{Answer, Answers, Budget, Clock, Hold};

#[cfg(test)]
pub(super) mod fixture;
mod http;
mod net;
mod sse;
mod stdio;

pub use self::http::{HttpTransport, RemoteHeaders};
pub use self::sse::SseTransport;
pub use self::stdio::StdioTransport;

/// The most one MCP message — a JSON body, one SSE line — may hold: 16 MiB,
/// Claude Code's bound. Every network read is bounded (`docs/performance/memory.md`), and
/// a server streaming without end must not grow this process without end.
pub(super) const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

/// Why a transport operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// The server answered 401 — OAuth is needed. Carries the
    /// `WWW-Authenticate` header when one was sent (the OAuth discovery
    /// seed).
    NeedsAuth(Option<String>),
    /// A streamable-HTTP `initialize` was refused in a way the spec says to
    /// retry as legacy SSE (4xx other than 401 on a `sse_fallback` config).
    HttpRefused(String),
    /// The JSON-RPC layer answered with an error object.
    Rpc(RpcError),
    /// The deadline passed with no answer.
    Timeout,
    /// The turn was cancelled (Esc) while waiting.
    Cancelled,
    /// Everything else — transport/protocol failures, with the story.
    Failed(String),
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NeedsAuth(_) => write!(f, "authentication required"),
            Self::HttpRefused(detail) => write!(f, "server refused the request: {detail}"),
            Self::Rpc(e) => write!(f, "server error: {e}"),
            Self::Timeout => write!(f, "timed out waiting for the server"),
            Self::Cancelled => write!(f, "cancelled"),
            Self::Failed(detail) => write!(f, "{detail}"),
        }
    }
}

/// One connected transport. Constructed by [`super::client::connect`], set
/// up by its handshake, and shared by every request after that.
pub enum Transport {
    Stdio(StdioTransport),
    Http(HttpTransport),
    Sse(SseTransport),
}

impl Transport {
    /// Send a request and wait for its response, honouring `deadline` and
    /// `cancel`.
    pub fn request(
        &self,
        method: &str,
        params: Value,
        deadline: Duration,
        cancel: &CancelToken,
    ) -> Result<Value, TransportError> {
        self.ask(method, params, deadline, cancel).and_then(whole)
    }

    fn ask(&self, method: &str, params: Value, deadline: Duration, cancel: &CancelToken) -> Answer {
        let budget = Budget::new(deadline, self.clock(), cancel);
        match self {
            Self::Stdio(t) => t.request(method, params, &budget),
            Self::Http(t) => t.request(method, params, &budget),
            Self::Sse(t) => t.request(method, params, &budget),
        }
    }

    /// Send a notification (no response expected), within `deadline` and
    /// heeding `cancel` like a request — a server slow to accept it must not
    /// hold a handshake past its budget, nor Esc.
    pub fn notify(
        &self,
        method: &str,
        params: Value,
        deadline: Duration,
        cancel: &CancelToken,
    ) -> Result<(), TransportError> {
        let budget = Budget::new(deadline, self.clock(), cancel);
        match self {
            Self::Stdio(t) => t.notify(method, params),
            Self::Http(t) => t.notify(method, params, &budget),
            Self::Sse(t) => t.notify(method, params, &budget),
        }
    }

    /// [`request`](Self::request) for a request that is safe to send twice
    /// — the handshake's, a listing's, a task's, never a tool call's, which
    /// may have run before its answer was lost. Over streamable HTTP, one
    /// that got no answer (the connection refused or dropped, a proxy's
    /// tunnel that failed) or an answer that says try again (`408`, `429`,
    /// `500`, `502`, `503`, `504` — what a gateway says for a server still
    /// starting) goes again after a growing pause, twice at most and inside
    /// `deadline`. The other transports have no such answer to wait out: a
    /// stdio server that fails has exited.
    pub fn request_retrying(
        &self,
        method: &str,
        params: Value,
        deadline: Duration,
        cancel: &CancelToken,
    ) -> Result<Value, TransportError> {
        self.request_page(method, params, deadline, cancel)
            .and_then(whole)
    }

    /// [`request_retrying`](Self::request_retrying) for a page of a list,
    /// handed back as the text it came as: it is read an entry at a time
    /// ([`crate::mcp::parse_tools_page`]), never built whole.
    pub fn request_page(
        &self,
        method: &str,
        params: Value,
        deadline: Duration,
        cancel: &CancelToken,
    ) -> Answer {
        match self {
            Self::Http(t) => {
                t.request_retrying(method, params, &Budget::new(deadline, t.clock(), cancel))
            }
            Self::Stdio(_) | Self::Sse(_) => self.ask(method, params, deadline, cancel),
        }
    }

    /// [`notify`](Self::notify), sent again as
    /// [`request_retrying`](Self::request_retrying) sends a request again —
    /// for a notification a handshake depends on.
    pub fn notify_retrying(
        &self,
        method: &str,
        params: Value,
        deadline: Duration,
        cancel: &CancelToken,
    ) -> Result<(), TransportError> {
        match self {
            Self::Http(t) => {
                t.notify_retrying(method, params, &Budget::new(deadline, t.clock(), cancel))
            }
            Self::Stdio(_) | Self::Sse(_) => self.notify(method, params, deadline, cancel),
        }
    }

    /// The clock this connection's budgets run on, which stands still while
    /// the user answers something its server asked.
    pub fn clock(&self) -> &Clock {
        match self {
            Self::Stdio(t) => t.clock(),
            Self::Http(t) => t.clock(),
            Self::Sse(t) => t.clock(),
        }
    }

    /// Re-arm the bearer a remote transport sends — the mid-session token
    /// refresh seam (`docs/extensions/mcp.md`): a rotated access token reaches the next
    /// request without a reconnect. A stdio transport has no auth story.
    pub fn set_bearer(&self, bearer: Option<String>) {
        match self {
            Self::Stdio(_) => {}
            Self::Http(t) => t.set_bearer(bearer),
            Self::Sse(t) => t.set_bearer(bearer),
        }
    }

    /// The bearer the next request goes out with, when it has one.
    #[must_use]
    pub fn bearer(&self) -> Option<String> {
        match self {
            Self::Stdio(_) => None,
            Self::Http(t) => t.bearer(),
            Self::Sse(t) => t.bearer(),
        }
    }

    /// Enter the modern (2026-07-28) wire mode: every request carries the
    /// `_meta` version/capabilities block, and streamable HTTP adds the
    /// `Mcp-Method`/`Mcp-Name` request-metadata headers beside the
    /// `MCP-Protocol-Version` echo. The legacy SSE transport predates the
    /// modern era wholesale — a no-op there.
    pub fn set_modern(&mut self, version: &str) {
        match self {
            Self::Stdio(t) => t.set_modern(version),
            Self::Http(t) => t.set_modern(version),
            Self::Sse(_) => {}
        }
    }

    /// Back to the legacy handshake mode (the modern probe met a legacy
    /// server): no `_meta`, no request-metadata headers, and the
    /// streamable-HTTP version header returns only once `initialize`
    /// settles a revision.
    pub fn set_legacy(&mut self) {
        match self {
            Self::Stdio(t) => t.set_legacy(),
            Self::Http(t) => t.set_legacy(),
            Self::Sse(_) => {}
        }
    }

    /// Is the connection in the modern (2026-07-28) wire mode?
    #[must_use]
    pub(super) fn is_modern(&self) -> bool {
        match self {
            Self::Stdio(t) => t.is_modern(),
            Self::Http(t) => t.is_modern(),
            Self::Sse(_) => false,
        }
    }

    /// Does this transport mirror `x-mcp-header` parameters into
    /// `Mcp-Param-{Name}` headers — modern streamable HTTP, the one place
    /// the spec makes it a MUST (other transports MAY ignore the
    /// annotation, and a legacy revision never defined it)?
    #[must_use]
    pub fn mirrors_param_headers(&self) -> bool {
        match self {
            Self::Http(t) => t.is_modern(),
            Self::Stdio(_) | Self::Sse(_) => false,
        }
    }

    /// Can this connection still carry a request? A stdio server that has
    /// exited (or whose pipe broke) can't, nor can a legacy SSE session
    /// whose stream ended — its endpoint died with it. Streamable HTTP holds
    /// nothing open between requests, so it always can.
    pub fn is_alive(&self) -> bool {
        match self {
            Self::Stdio(t) => t.is_alive(),
            Self::Http(_) => true,
            Self::Sse(t) => t.is_alive(),
        }
    }

    /// Stop the connection now: a stdio server the spec's way
    /// ([`StdioTransport::shutdown`]), a legacy SSE stream closed. A
    /// streamable-HTTP connection holds nothing open between requests but
    /// the stream it listens on.
    pub fn shutdown(&self, grace: Duration) {
        match self {
            Self::Stdio(t) => t.shutdown(grace),
            Self::Http(t) => t.stop_listening(),
            Self::Sse(t) => t.close(),
        }
    }

    /// Hand what the server says unasked to `ear` from now on, read
    /// wherever this transport reads the server — and open what a server
    /// says it on: a modern one's `subscriptions/listen` when it promised
    /// changes (`listen`, the [`crate::mcp::listen_params`] asking for
    /// them), an earlier streamable-HTTP one's long-lived stream always,
    /// since it may put its questions there (`docs/extensions/mcp.md`).
    pub fn listen(&self, ear: Arc<dyn ServerEar>, listen: Option<Value>) {
        match self {
            Self::Stdio(t) => t.listen(ear, listen),
            Self::Http(t) => t.listen(ear, listen),
            Self::Sse(t) => t.listen(ear),
        }
    }

    /// Record each tool's `x-mcp-header` declarations (by raw tool name) for
    /// the `tools/call` requests to mirror — a no-op off modern HTTP.
    pub fn set_param_headers(&self, declarations: HashMap<String, Vec<ParamHeader>>) {
        if let Self::Http(t) = self {
            t.set_param_headers(declarations);
        }
    }
}

/// The value an answer spells, its text let go of. One that can't be read
/// is an answer all the same: the request fails with it rather than wait for
/// another.
fn whole(answer: JsonText) -> Result<Value, TransportError> {
    answer
        .read()
        .map_err(|e| TransportError::Failed(format!("the server's answer can't be read: {e}")))
}

// ---------------------------------------------------------------------------
// what a server says unasked

/// Who hears what a server says without being asked — the manager, which
/// reads a changed list again and puts a question to the user
/// (`docs/extensions/mcp.md`). Called on whichever thread read it: it must
/// return at once. A connection that ends lets go of its ear, and what its
/// server asked is over with that.
pub trait ServerEar: Send + Sync {
    /// One of the notifications this client acts on (`HEARD`), with its
    /// params.
    fn told(&self, method: &str, params: &Value);

    /// A legacy server's own request, one only the user can answer. `reply`
    /// carries the answer whenever there is one, and `during` is the request
    /// of ours it was asked for, where it came on that one's stream.
    fn asked(&self, asked: ServerRequest, during: Option<u64>, reply: ServerReply);

    /// Our request `id` is over with no answer, given up on or lost. So is
    /// what was asked for it, though the server may not know.
    fn request_over(&self, id: u64);

    /// The server has forgotten the session, and all it asked in it.
    fn session_over(&self);

    /// The stream the server talks on was shut for a while: whatever it said
    /// in between was missed.
    fn missed(&self);
}

/// The notifications this client does something about.
const HEARD: [&str; 5] = [
    TOOLS_LIST_CHANGED,
    PROMPTS_LIST_CHANGED,
    RESOURCES_LIST_CHANGED,
    CANCELLED,
    ELICITATION_COMPLETE,
];

/// The way back for the answer to a legacy server's request. While it is
/// out, the connection's budgets stand still: the call that made the server
/// ask is waiting for the user, not for the server. Dropped unused, it tells
/// the server the question was put away, so none is left waiting.
pub struct ServerReply {
    id: Value,
    send: Option<Box<dyn FnOnce(Value) + Send>>,
    _hold: Hold,
}

impl ServerReply {
    pub fn give(mut self, answer: Result<Value, RpcError>) {
        if let Some(send) = self.send.take() {
            send(server_response(&self.id, answer));
        }
    }

    /// The server took its request back, and is owed nothing for it.
    pub fn withdraw(mut self) {
        self.send = None;
    }

    /// One to no server, and what would have gone to it.
    #[cfg(test)]
    pub fn overheard() -> (Self, std::sync::mpsc::Receiver<Value>) {
        let (sent, hears) = std::sync::mpsc::channel();
        let reply = Self {
            id: json!("q1"),
            send: Some(Box::new(move |answer| {
                let _ = sent.send(answer);
            })),
            _hold: Clock::default().hold(),
        };
        (reply, hears)
    }
}

impl Drop for ServerReply {
    fn drop(&mut self) {
        if let Some(send) = self.send.take() {
            send(server_response(&self.id, Ok(ElicitAnswer::Cancel.result())));
        }
    }
}

/// How many answers are kept for a legacy server that hasn't taken them yet.
/// One that asks without end and takes none gets no more past that: what is
/// kept for it would grow for as long as it went on. A burst is well under it.
const MAX_ANSWERS: usize = 1024;

/// How many of them go out at once where each takes a connection of its own.
const ANSWERS_AT_ONCE: usize = 16;

/// The room an answer takes until its server has it.
struct Room {
    _kept: OwnedSemaphorePermit,
    turns: Arc<Semaphore>,
}

impl Room {
    /// Wait for one of the [`ANSWERS_AT_ONCE`].
    async fn turn(&self) -> Option<SemaphorePermit<'_>> {
        self.turns.acquire().await.ok()
    }
}

/// A connection's ear, for whatever reads its server.
struct Ears {
    ear: Mutex<Option<Arc<dyn ServerEar>>>,
    room: Arc<Semaphore>,
    turns: Arc<Semaphore>,
}

impl Default for Ears {
    fn default() -> Self {
        Self {
            ear: Mutex::default(),
            room: Arc::new(Semaphore::new(MAX_ANSWERS)),
            turns: Arc::new(Semaphore::new(ANSWERS_AT_ONCE)),
        }
    }
}

impl Ears {
    fn ear(&self) -> MutexGuard<'_, Option<Arc<dyn ServerEar>>> {
        self.ear.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, ear: Arc<dyn ServerEar>) {
        *self.ear() = Some(ear);
    }

    fn get(&self) -> Option<Arc<dyn ServerEar>> {
        self.ear().clone()
    }

    /// The connection is over: let go of its ear, and so of what its server
    /// asked. That has to be said here. An open question holds the way back
    /// to its server, and with it these, for as long as it is on screen.
    fn close(&self) {
        let ear = self.ear().take();
        drop(ear);
    }

    /// Hand `message` over when it is a notification — and say so, since
    /// nothing else reads one: kept for a request that isn't there, it would
    /// stay queued for good (`docs/performance/memory.md`, *Notifications
    /// nobody read*). Every message is asked, so it is read by its top level
    /// first ([`crate::mcp::notification_method`]): a server's answers, a
    /// whole tools listing among them, are ruled out without being built,
    /// and so is a progress or a log line nobody here acts on.
    fn tell(&self, message: &str) -> bool {
        let Some(method) = crate::mcp::notification_method(message) else {
            return false;
        };
        if HEARD.contains(&method.as_str())
            && let Some(ear) = self.get()
        {
            let params = serde_json::from_str::<Value>(message)
                .ok()
                .and_then(|mut message| message.get_mut("params").map(Value::take))
                .unwrap_or(Value::Null);
            ear.told(&method, &params);
        }
        true
    }

    fn missed(&self) {
        if let Some(ear) = self.get() {
            ear.missed();
        }
    }

    fn request_over(&self, id: u64) {
        if let Some(ear) = self.get() {
            ear.request_over(id);
        }
    }

    fn session_over(&self) {
        if let Some(ear) = self.get() {
            ear.session_over();
        }
    }

    /// See that a legacy server's request is answered through `send`: at
    /// once where no one has to think about it (a `ping`), by the ear
    /// otherwise. `during` is as [`ServerEar::asked`] has it. An answer comes
    /// with its room, to be held until the server has it, and is not sent
    /// when there is none left ([`MAX_ANSWERS`]).
    fn ask(
        &self,
        asked: ServerRequest,
        during: Option<u64>,
        clock: &Clock,
        send: impl FnOnce(Value, Room) + Send + 'static,
    ) {
        let (room, turns) = (Arc::clone(&self.room), Arc::clone(&self.turns));
        let send = move |answer| {
            if let Ok(kept) = room.try_acquire_owned() {
                send(answer, Room { _kept: kept, turns });
            }
        };
        if let Some(answer) = server_request_answer(&asked) {
            send(answer);
            return;
        }
        let reply = ServerReply {
            id: asked.id.clone(),
            send: Some(Box::new(send)),
            _hold: clock.hold(),
        };
        // With no ear yet the reply is dropped here, which answers it.
        if let Some(ear) = self.get() {
            ear.asked(asked, during, reply);
        }
    }
}

/// What a connection that brings everything down one stream keeps: the
/// requests waiting on it, who hears the rest, and the clock they run on.
#[derive(Default)]
struct Inbox {
    answers: Answers,
    ears: Ears,
    clock: Clock,
}

impl Inbox {
    /// The stream is over, and all that waited on it.
    fn close(&self) {
        self.answers.close();
        self.ears.close();
    }

    /// Hand one message to whoever it is for; anything that is none — a log
    /// line on the wrong stream — is ignored. `answer` takes the reply to a
    /// `legacy` server's own request: a modern client MUST NOT send any.
    fn take(
        &self,
        message: String,
        legacy: bool,
        answer: impl FnOnce(Value, Room) + Send + 'static,
    ) {
        if self.ears.tell(&message) {
            return;
        }
        let incoming = parse_incoming(&message);
        // A result can be megabytes of text: this copy goes before whoever
        // waits for it starts on it (`docs/performance/memory.md`).
        drop(message);
        match incoming {
            Some(Incoming::Response { id, result }) => {
                self.answers.bring(id, result.map_err(TransportError::Rpc));
            }
            Some(Incoming::OrphanError(error)) => self.answers.blame(TransportError::Rpc(error)),
            Some(Incoming::Request(asked)) if legacy => {
                self.ears.ask(asked, None, &self.clock, answer);
            }
            Some(Incoming::Request(_) | Incoming::Other) | None => {}
        }
    }
}

/// What tells a legacy server a request was given up on. Never sent for
/// `initialize`, which a client may not cancel.
fn cancellation(id: u64, method: &str, why: &TransportError) -> Option<Value> {
    let reason = match why {
        TransportError::Timeout => "the request timed out",
        TransportError::Cancelled => "the user cancelled the request",
        _ => return None,
    };
    (method != "initialize")
        .then(|| notification(CANCELLED, json!({"requestId": id, "reason": reason})))
}

/// `bytes` as text: kept as they are when they are UTF-8, as a server's
/// message nearly always is, and decoded lossily only when they are not —
/// so the bytes read are the text, never copied into it.
fn lossy_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|invalid| String::from_utf8_lossy(invalid.as_bytes()).into_owned())
}

/// What a message past `cap` is refused with — a line past it, or an SSE
/// event whose lines gather past it.
fn too_large(cap: usize) -> String {
    format!("a message from the server is over {}", cap_size(cap))
}

/// `16 MB`, for the over-the-cap messages.
fn cap_size(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{} MB", bytes / (1024 * 1024))
    } else {
        format!("{} KB", bytes / 1024)
    }
}

#[cfg(test)]
mod tests;
