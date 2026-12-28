//! A streamable-HTTP MCP server (`docs/extensions/mcp.md`): a POST per
//! message, answered in JSON or on an event stream that may carry more than
//! the answer, and one more stream for what the server says unasked.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::mcp::{
    Incoming, LEGACY_PROTOCOL_VERSION, ParamHeader, RpcError, body_line, header_value,
    initialize_params_for, notification, param_header_values, parse_incoming, request, with_meta,
};

use super::super::waiting::{Budget, Clock, slot};
use super::net::{self, Events, NoEvent, Work};
use super::{Ears, ServerEar, TransportError, cancellation};

pub use super::net::RemoteHeaders;

/// The pauses before a request that is safe to send twice goes again — a
/// growing wait, two more tries at most, every one inside the request's own
/// budget (`docs/extensions/mcp.md`). Short under test.
#[cfg(not(test))]
const RETRY_PAUSES: [Duration; 2] = [Duration::from_millis(250), Duration::from_secs(1)];
#[cfg(test)]
const RETRY_PAUSES: [Duration; 2] = [Duration::from_millis(10), Duration::from_millis(20)];

/// How long a message nobody waits for — an answer to the server, a
/// cancellation — may take to be delivered.
const SEND_OFF_TIME: Duration = Duration::from_secs(30);

/// The pause before the server's stream is opened again, doubled for each
/// time in a row it failed. Short under test.
#[cfg(not(test))]
const LISTEN_PAUSE: Duration = Duration::from_millis(500);
#[cfg(test)]
const LISTEN_PAUSE: Duration = Duration::from_millis(5);

/// How many times in a row the server's stream may fail before it is left
/// alone.
const LISTEN_MAX_FAILURES: u32 = 5;

/// A stream that ends sooner than this after opening counts as a failure —
/// a server closing it at once must not have it reopened in a tight loop,
/// nor its lists read for each. Short under test.
#[cfg(not(test))]
const LISTEN_MIN_LIFE: Duration = Duration::from_secs(2);
#[cfg(test)]
const LISTEN_MIN_LIFE: Duration = Duration::from_millis(200);

/// How long the lists are let be, once they were read for what a server said
/// unheard, before a stream that was only cut has them read again.
const RELIST_PAUSE: Duration = Duration::from_secs(5 * 60);

/// The least wait before the rest of an answer is asked for, whatever the
/// server named: `retry: 0` must not have it asked in a tight loop.
const RESUME_LEAST_PAUSE: Duration = Duration::from_millis(100);

/// How often a request waiting for another to renew their session looks.
const RENEWING_POLL: Duration = Duration::from_millis(20);

/// A streamable-HTTP server. Legacy mode captures the `Mcp-Session-Id` at
/// `initialize` and echoes it thereafter; modern (2026-07-28) mode is
/// stateless — `_meta` in every request, the `Mcp-Method`/`Mcp-Name`
/// request-metadata headers beside the version echo, and no sessions (a
/// session id a modern answer names anyway is never echoed back).
pub struct HttpTransport {
    wire: Arc<Wire>,
    /// Each tool's `x-mcp-header` declarations, by its raw name — what a
    /// modern `tools/call` mirrors into `Mcp-Param-{Name}` headers.
    param_headers: Mutex<HashMap<String, Vec<ParamHeader>>>,
    /// Held by the request that opens a new session in place of an expired
    /// one, which every request sent with it then finds out.
    renewing: Mutex<()>,
    /// The stream the server talks on unasked, kept open while this is set.
    listener: Mutex<Option<Work>>,
}

/// What the requests and their work on the network thread share.
struct Wire {
    url: String,
    terms: Mutex<Terms>,
    last_id: AtomicU64,
    ears: Ears,
    clock: Clock,
    /// Notified of each request the server takes: what a stream it stopped
    /// giving us waits for before asking again.
    answered: tokio::sync::Notify,
}

/// What every message carries besides itself.
#[derive(Clone)]
struct Terms {
    remote: RemoteHeaders,
    session: Option<String>,
    /// The protocol revision every request's `MCP-Protocol-Version` header
    /// echoes: the modern version while probing/settled modern, else the
    /// revision `initialize` settled (absent until it does — the pre-header
    /// servers' contract).
    protocol_version: Option<String>,
    /// Set while the transport speaks the modern era: the version whose
    /// `_meta` rides every request.
    modern: Option<String>,
}

impl Terms {
    /// The headers that say which session and revision a request is for.
    fn sign(&self, mut req: reqwest::RequestBuilder, opens: bool) -> reqwest::RequestBuilder {
        if let Some(session) = self.session.as_ref().filter(|_| !opens) {
            req = req.header("Mcp-Session-Id", session);
        }
        if let Some(version) = &self.protocol_version {
            req = req.header("MCP-Protocol-Version", version);
        }
        req
    }

    /// `params` as this revision sends them.
    fn dress(&self, params: Value) -> Value {
        match &self.modern {
            Some(version) => with_meta(params, version),
            None => params,
        }
    }
}

/// One message on its way out.
struct Outgoing {
    body: String,
    /// The request's id, for its answer to be known by. An answer of ours
    /// has none, nor does a notification.
    id: Option<u64>,
    /// An `initialize`, which opens a session and so names none.
    opens: bool,
    /// The modern request-metadata headers.
    metadata: Vec<(String, String)>,
}

/// Where a response stream that ended is taken up, and when.
#[derive(Default)]
struct Resumption {
    /// The last event that said where it was.
    place: Option<String>,
    /// The wait the server named, which stands until it names another.
    retry: Option<Duration>,
    /// How many times in a row the stream wasn't given, or ended at once
    /// with no word on when to come back.
    failures: u32,
}

impl Resumption {
    /// `stream` ended, `lived` after it was given.
    fn ended(&mut self, stream: &Events, lived: Duration) {
        let (place, retry) = stream.place();
        if let Some(place) = place {
            // One the server took back is none to come back to.
            self.place = Some(place.to_string()).filter(|place| !place.is_empty());
        }
        self.retry = retry.or(self.retry);
        if self.retry.is_some() || lived >= LISTEN_MIN_LIFE {
            self.failures = 0;
        } else {
            self.failures += 1;
        }
    }

    /// The place to ask for the rest from, once it is time to; `None` where
    /// there is none, or no sense in asking any more.
    async fn next(&self) -> Option<&str> {
        let place = self.place.as_deref()?;
        if self.failures >= LISTEN_MAX_FAILURES {
            return None;
        }
        let named = self.retry.unwrap_or_default().max(RESUME_LEAST_PAUSE);
        let grown = LISTEN_PAUSE * 2u32.pow(self.failures);
        tokio::time::sleep(match (self.retry, self.failures) {
            (Some(_), 0) => named,
            (Some(_), _) => named.max(grown),
            (None, _) => grown,
        })
        .await;
        Some(place)
    }
}

/// What a server may have said while no stream of its was open. Its lists
/// are read again for it: nothing else would ever tell of a change.
#[derive(Default)]
struct Unheard {
    /// From when on they are, once a stream stays open.
    due: Option<Instant>,
    /// Until when they are let be ([`RELIST_PAUSE`]).
    rest: Option<Instant>,
}

impl Unheard {
    /// A stream ended at `now`.
    fn cut(&mut self, now: Instant) {
        let rested = self.rest.map_or(now, |rest| rest.max(now));
        self.due.get_or_insert(rested);
    }

    /// The server gave no stream at `now`: it was away, and may have come
    /// back another.
    fn away(&mut self, now: Instant) {
        self.due = Some(now);
    }

    /// When the lists are to be read, if the stream `opened` then lasts.
    fn due(&self, opened: Instant) -> Option<Instant> {
        self.due.map(|due| due.max(opened + LISTEN_MIN_LIFE))
    }

    /// They are, at `now`.
    fn made_up_for(&mut self, now: Instant) {
        self.due = None;
        self.rest = Some(now + RELIST_PAUSE);
    }
}

/// A request whose answer is read off its response stream. What the server
/// asks there it asks for this request, which is over if none comes, however
/// it was given up.
struct Awaited<'w> {
    ears: &'w Ears,
    id: u64,
    answered: bool,
}

impl Drop for Awaited<'_> {
    fn drop(&mut self) {
        if !self.answered {
            self.ears.request_over(self.id);
        }
    }
}

/// What became of one message.
enum Outcome {
    /// The request's own answer.
    Answered(Result<Value, RpcError>),
    /// Taken without a word (any 2xx to a notification, a 202 or 204, an
    /// empty body).
    Accepted,
    /// The server answered 404 to a request naming this session: it is gone
    /// (a restart, an idle timeout) and the spec's answer is a fresh
    /// `initialize`. Only in legacy mode — the modern era has no sessions,
    /// so a 404 there is an unknown method.
    SessionExpired(String),
    /// The response stream ended before the request's answer arrived. Under
    /// 2026-07-28 the request is lost — no resumption — and "MUST" be
    /// re-issued under a new id. An earlier server's is only this once the
    /// rest can't be had either ([`Wire::read_answer`]).
    StreamBroken,
    /// The message got no answer at all, or one that says try again
    /// ([`says_try_again`]) — nothing about the message itself, so one that
    /// is safe to send twice may go again. Carries the story, which is the
    /// failure's when it doesn't.
    Unavailable(String),
    Failed(TransportError),
}

impl HttpTransport {
    #[must_use]
    pub fn new(url: String, remote: RemoteHeaders) -> Self {
        Self {
            wire: Arc::new(Wire {
                url,
                terms: Mutex::new(Terms {
                    remote,
                    session: None,
                    protocol_version: None,
                    modern: None,
                }),
                last_id: AtomicU64::new(0),
                ears: Ears::default(),
                clock: Clock::default(),
                answered: tokio::sync::Notify::new(),
            }),
            param_headers: Mutex::new(HashMap::new()),
            renewing: Mutex::new(()),
            listener: Mutex::new(None),
        }
    }

    pub(super) fn clock(&self) -> &Clock {
        &self.wire.clock
    }

    /// Record the protocol version the server settled on (echoed on every
    /// later request).
    pub fn set_protocol_version(&self, version: &str) {
        let version = version.trim();
        if !version.is_empty() {
            self.wire.terms().protocol_version = Some(version.to_string());
        }
    }

    /// Enter the modern wire mode at `version` — the era probe's first act,
    /// and the settled state when the probe succeeds. The version header
    /// rides every request from here (it MUST match the `_meta`).
    pub fn set_modern(&self, version: &str) {
        let mut terms = self.wire.terms();
        terms.modern = Some(version.to_string());
        terms.protocol_version = Some(version.to_string());
    }

    /// Back to legacy: no `_meta`, no request-metadata headers, and no
    /// version header until `initialize` settles a revision.
    pub fn set_legacy(&self) {
        let mut terms = self.wire.terms();
        terms.modern = None;
        terms.protocol_version = None;
    }

    pub(super) fn is_modern(&self) -> bool {
        self.wire.terms().modern.is_some()
    }

    /// Refresh the bearer the transport sends (a token refresh mid-session).
    pub fn set_bearer(&self, bearer: Option<String>) {
        self.wire.terms().remote.bearer = bearer;
    }

    /// The bearer the next request goes out with.
    pub fn bearer(&self) -> Option<String> {
        self.wire.terms().remote.bearer.clone()
    }

    pub(super) fn set_param_headers(&self, declarations: HashMap<String, Vec<ParamHeader>>) {
        *lock(&self.param_headers) = declarations;
    }

    /// [`Transport::listen`](super::Transport::listen) for streamable HTTP:
    /// what the server says on any response stream reaches `ear`, and it
    /// gets a stream to say the rest on — a modern server that promised
    /// changes its `subscriptions/listen`, an earlier one the GET stream
    /// every server may use ([`Wire::keep_listening`]).
    pub(super) fn listen(&self, ear: Arc<dyn ServerEar>, listen: Option<Value>) {
        self.wire.ears.set(ear);
        let modern = self.is_modern();
        if modern && listen.is_none() {
            return;
        }
        let mut listener = lock(&self.listener);
        if listener.is_none() {
            let wire = Arc::clone(&self.wire);
            let tells = listen.is_some();
            let listen = listen.filter(|_| modern);
            *listener = net::start(async move { wire.keep_listening(listen, tells).await }).ok();
        }
    }

    /// Close the server's stream, if one is open.
    pub(super) fn stop_listening(&self) {
        drop(lock(&self.listener).take());
    }

    pub(super) fn request(
        &self,
        method: &str,
        params: Value,
        budget: &Budget<'_>,
    ) -> Result<Value, TransportError> {
        self.request_with(method, params, budget, &[])
    }

    /// [`Transport::request_retrying`](super::Transport::request_retrying)
    /// for streamable HTTP.
    pub(super) fn request_retrying(
        &self,
        method: &str,
        params: Value,
        budget: &Budget<'_>,
    ) -> Result<Value, TransportError> {
        self.request_with(method, params, budget, &RETRY_PAUSES)
    }

    /// One request, sent again after each of `pauses` for as long as it
    /// comes back [`Outcome::Unavailable`] and its budget has room.
    fn request_with(
        &self,
        method: &str,
        params: Value,
        budget: &Budget<'_>,
        pauses: &[Duration],
    ) -> Result<Value, TransportError> {
        let params = self.wire.terms().dress(params);
        let mut pauses = pauses.iter();
        let (mut renewed, mut reissued) = (false, false);
        loop {
            let failed = match self.send_once(method, &params, budget)? {
                Outcome::Answered(result) => return result.map_err(TransportError::Rpc),
                Outcome::Failed(error) => return Err(error),
                Outcome::Unavailable(detail) => {
                    if let Some(pause) = pauses.next()
                        && budget.pause(*pause)?
                    {
                        continue;
                    }
                    detail
                }
                // The session died under us. Start a new one and replay, so
                // a server restart or an idle timeout costs a round trip
                // instead of the whole connection.
                Outcome::SessionExpired(dead) if !renewed => {
                    renewed = true;
                    self.renew_session(&dead, budget)?;
                    continue;
                }
                // 2026-07-28 has no resumption: the request was lost with
                // its stream, and goes again under a new id — once.
                Outcome::StreamBroken if !reissued && self.is_modern() => {
                    reissued = true;
                    continue;
                }
                Outcome::Accepted => {
                    "the server accepted the request but sent no response".to_string()
                }
                Outcome::SessionExpired(_) => "the server keeps expiring the session".to_string(),
                Outcome::StreamBroken => {
                    "the event stream ended before the response arrived".to_string()
                }
            };
            return Err(TransportError::Failed(failed));
        }
    }

    /// Send one request under an id of its own.
    fn send_once(
        &self,
        method: &str,
        params: &Value,
        budget: &Budget<'_>,
    ) -> Result<Outcome, TransportError> {
        let id = self.wire.next_id();
        let message = request(id, method, params.clone());
        let outcome = self.post(
            Outgoing {
                body: message.to_string(),
                id: Some(id),
                opens: method == "initialize",
                metadata: self.metadata(method, params),
            },
            budget,
        );
        // Giving up closed the request's connection, which is how a modern
        // server learns of it; one before that has to be told.
        if let Err(given_up) = &outcome
            && !self.is_modern()
            && let Some(message) = cancellation(id, method, given_up)
        {
            self.wire.send_off(&message);
        }
        outcome
    }

    fn post(&self, message: Outgoing, budget: &Budget<'_>) -> Result<Outcome, TransportError> {
        // A turn already cancelled sends nothing: a side-effecting call the
        // user pressed Esc on must not run anyway.
        budget.check()?;
        let (reply, slot) = slot();
        let wire = Arc::clone(&self.wire);
        // Dropped with the wait: giving up on the answer ends the exchange.
        let _work = net::start(async move { reply.give(wire.exchange(message).await) })?;
        budget.wait(&slot)
    }

    /// The modern request-metadata headers for one message: the method
    /// verbatim, what it is about for those that name something, and what a
    /// `tools/call` mirrors from its arguments.
    fn metadata(&self, method: &str, params: &Value) -> Vec<(String, String)> {
        if !self.is_modern() {
            return Vec::new();
        }
        let mut headers = vec![("Mcp-Method".to_string(), method.to_string())];
        let named = match method {
            "tools/call" | "prompts/get" => "name",
            "resources/read" => "uri",
            "tasks/get" | "tasks/update" | "tasks/cancel" => "taskId",
            _ => return headers,
        };
        if let Some(name) = params.get(named).and_then(Value::as_str) {
            headers.push(("Mcp-Name".to_string(), header_value(name)));
            if method == "tools/call"
                && let Some(declarations) = lock(&self.param_headers).get(name)
            {
                let arguments = params.get("arguments").unwrap_or(&Value::Null);
                headers.extend(param_header_values(declarations, arguments));
            }
        }
        headers
    }

    /// Open a session in place of the `dead` one: handshake again at the
    /// settled revision, and repeat `notifications/initialized` so the
    /// server considers us initialized. One request does it for every one
    /// that was sent with it. A failure is returned intact — masking it
    /// would hide a 401 underneath, which is exactly the signal the token
    /// refresh acts on — and leaves the dead session's id, so the next
    /// request finds out again and tries again.
    fn renew_session(&self, dead: &str, budget: &Budget<'_>) -> Result<(), TransportError> {
        let _alone = loop {
            match self.renewing.try_lock() {
                Ok(alone) => break alone,
                Err(TryLockError::Poisoned(alone)) => break alone.into_inner(),
                Err(TryLockError::WouldBlock) if budget.pause(RENEWING_POLL)? => {}
                Err(TryLockError::WouldBlock) => return Err(TransportError::Timeout),
            }
        };
        if self.wire.terms().session.as_deref() != Some(dead) {
            return Ok(());
        }
        let opened = self.initialize_again(budget);
        if opened.is_err() {
            self.wire.terms().session = Some(dead.to_string());
        }
        opened
    }

    fn initialize_again(&self, budget: &Budget<'_>) -> Result<(), TransportError> {
        let version = self
            .wire
            .terms()
            .protocol_version
            .clone()
            .unwrap_or_else(|| LEGACY_PROTOCOL_VERSION.to_string());
        match self.send_once("initialize", &initialize_params_for(&version), budget)? {
            Outcome::Answered(Ok(_)) | Outcome::Accepted => {}
            Outcome::Answered(Err(error)) => return Err(TransportError::Rpc(error)),
            Outcome::Failed(error) => return Err(error),
            Outcome::Unavailable(detail) => return Err(TransportError::Failed(detail)),
            Outcome::SessionExpired(_) | Outcome::StreamBroken => {
                return Err(TransportError::Failed(
                    "the server dropped the session it was opening".to_string(),
                ));
            }
        }
        self.notify("notifications/initialized", Value::Null, budget)
    }

    pub(super) fn notify(
        &self,
        method: &str,
        params: Value,
        budget: &Budget<'_>,
    ) -> Result<(), TransportError> {
        self.notify_with(method, params, budget, &[])
    }

    /// [`Transport::notify_retrying`](super::Transport::notify_retrying) for
    /// streamable HTTP.
    pub(super) fn notify_retrying(
        &self,
        method: &str,
        params: Value,
        budget: &Budget<'_>,
    ) -> Result<(), TransportError> {
        self.notify_with(method, params, budget, &RETRY_PAUSES)
    }

    /// One notification, sent again after each of `pauses` for as long as
    /// it comes back [`Outcome::Unavailable`] and its budget has room.
    fn notify_with(
        &self,
        method: &str,
        params: Value,
        budget: &Budget<'_>,
        pauses: &[Duration],
    ) -> Result<(), TransportError> {
        // An acceptance failure is not worth failing the connect over, but a
        // transport error is surfaced. (Only the legacy handshake sends
        // notifications — the modern era has none of ours — but the `_meta`
        // and header rules are honoured all the same.)
        let params = self.wire.terms().dress(params);
        let mut pauses = pauses.iter();
        loop {
            let message = Outgoing {
                body: notification(method, params.clone()).to_string(),
                id: None,
                opens: false,
                metadata: self.metadata(method, &params),
            };
            match self.post(message, budget)? {
                Outcome::Failed(error) => return Err(error),
                Outcome::Unavailable(detail) => match pauses.next() {
                    Some(pause) if budget.pause(*pause)? => {}
                    _ => return Err(TransportError::Failed(detail)),
                },
                _ => return Ok(()),
            }
        }
    }
}

impl Drop for HttpTransport {
    fn drop(&mut self) {
        self.wire.ears.close();
    }
}

impl Wire {
    fn terms(&self) -> MutexGuard<'_, Terms> {
        lock(&self.terms)
    }

    fn next_id(&self) -> u64 {
        self.last_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// The server has forgotten `session`, and what it asked in it. What it
    /// asks in the one another request may have opened since stands.
    fn forget(&self, session: &str) {
        if self.terms().session.as_deref() == Some(session) {
            self.ears.session_over();
        }
    }

    /// Send a message nobody waits for: the answer to a legacy server's
    /// request, a cancellation. Best-effort, and tried again where that may
    /// help — a server that drops it gets nothing worse than silence.
    fn send_off(self: &Arc<Self>, message: &Value) {
        let wire = Arc::clone(self);
        let body = message.to_string();
        net::send_off(async move {
            let deliver = async {
                for pause in std::iter::once(Duration::ZERO).chain(RETRY_PAUSES) {
                    tokio::time::sleep(pause).await;
                    let message = Outgoing {
                        body: body.clone(),
                        id: None,
                        opens: false,
                        metadata: Vec::new(),
                    };
                    if !matches!(wire.exchange(message).await, Outcome::Unavailable(_)) {
                        break;
                    }
                }
            };
            let _ = tokio::time::timeout(SEND_OFF_TIME, deliver).await;
        });
    }

    /// POST one message, and read its answer if it is due one.
    async fn exchange(self: &Arc<Self>, message: Outgoing) -> Outcome {
        let terms = self.terms().clone();
        let mut req = match net::post(&self.url, &terms.remote, message.body) {
            Ok(req) => terms.sign(req, message.opens),
            Err(error) => return Outcome::Failed(error),
        };
        for (header, value) in message.metadata {
            req = req.header(header, value);
        }
        let response = match req.send().await {
            Ok(response) => response,
            Err(e) => return Outcome::Unavailable(net::request_failed(&e)),
        };
        if let Some(sign_in) = net::wants_auth(&response) {
            return Outcome::Failed(sign_in);
        }
        let status = response.status();
        // Told apart from an unknown method by having named a session: a
        // modern (sessionless) server answers one of those with a 404 too,
        // and re-handshaking would be nonsense there.
        if status.as_u16() == 404
            && !message.opens
            && let Some(session) = terms.session
        {
            self.forget(&session);
            return Outcome::SessionExpired(session);
        }
        if !status.is_success() {
            return refusal(response).await;
        }
        // Sessions are the legacy revisions' alone: one a modern answer
        // names anyway is never echoed back, so a later 404 can't be
        // mistaken for an expired session.
        if message.opens && terms.modern.is_none() {
            self.terms().session = net::header(&response, "mcp-session-id");
        }
        self.answered.notify_waiters();
        // A notification's 2xx is its acceptance, whatever the body says —
        // and the body is never read: a server that holds it open must not
        // hold up the handshake.
        let Some(id) = message.id else {
            return Outcome::Accepted;
        };
        if matches!(status.as_u16(), 202 | 204) {
            return Outcome::Accepted;
        }
        if net::is_event_stream(&response) {
            return self.read_answer(response, id, terms.modern.is_none()).await;
        }
        let text = match net::read_body(response).await {
            Ok(text) if text.trim().is_empty() => return Outcome::Accepted,
            Ok(text) => text,
            Err(e) => return Outcome::Failed(TransportError::Failed(e)),
        };
        match parse_incoming(&text) {
            Some(Incoming::Response { id: got, result }) if got == id => Outcome::Answered(result),
            // This POST's error is this request's, whatever it is tied to.
            Some(Incoming::OrphanError(error)) => Outcome::Answered(Err(error)),
            Some(_) | None => Outcome::Failed(TransportError::Failed(format!(
                "unexpected response body: {}",
                body_line(&text, 200)
            ))),
        }
    }

    /// Read the answer to `id` off its response stream. A legacy server may
    /// close that one first, so that a long call holds no connection, and
    /// give the rest on a stream asked for from where it stopped. That is
    /// asked for as long as the call has time; the call itself is never made
    /// again, whatever becomes of its answer — it may have done its work.
    async fn read_answer(
        self: &Arc<Self>,
        mut response: reqwest::Response,
        id: u64,
        legacy: bool,
    ) -> Outcome {
        let mut awaited = Awaited {
            ears: &self.ears,
            id,
            answered: false,
        };
        let mut rest = Resumption::default();
        loop {
            let given = Instant::now();
            let mut events = Events::of(response);
            if let Some(outcome) = self.read_stream(&mut events, id, legacy).await {
                awaited.answered = matches!(outcome, Outcome::Answered(_));
                return outcome;
            }
            if !legacy {
                return Outcome::StreamBroken;
            }
            rest.ended(&events, given.elapsed());
            // The connection goes before the wait does.
            drop(events);
            response = loop {
                let Some(place) = rest.next().await else {
                    return Outcome::StreamBroken;
                };
                match self.open_stream(None, Some(place)).await {
                    Opening::Open(response) => break response,
                    Opening::Failed => rest.failures += 1,
                    Opening::Never | Opening::Refused | Opening::Forgotten(_) => {
                        return Outcome::StreamBroken;
                    }
                }
            };
        }
    }

    /// Read a response stream until the answer to `id`, handing on what
    /// else the server says on it. `None` when it ends before that.
    async fn read_stream(
        self: &Arc<Self>,
        events: &mut Events,
        id: u64,
        legacy: bool,
    ) -> Option<Outcome> {
        loop {
            let data = match events.next().await {
                Ok(event) => event.data,
                Err(NoEvent::Ended) => return None,
                Err(NoEvent::TooLarge(e)) => {
                    return Some(Outcome::Failed(TransportError::Failed(e)));
                }
            };
            match self.hear(data, legacy, Some(id)) {
                Some(Incoming::Response { id: got, result }) if got == id => {
                    return Some(Outcome::Answered(result));
                }
                Some(Incoming::OrphanError(error)) => return Some(Outcome::Answered(Err(error))),
                _ => {}
            }
        }
    }

    /// See to what a server says besides an answer, which is handed back. A
    /// legacy server's own request mid-stream — a `ping`, a question —
    /// waits for its answer before the result comes. `during` is the request
    /// of ours whose stream it is, if it is one's.
    fn hear(
        self: &Arc<Self>,
        message: String,
        legacy: bool,
        during: Option<u64>,
    ) -> Option<Incoming> {
        if self.ears.tell(&message) {
            return None;
        }
        let incoming = parse_incoming(&message);
        // As in `Inbox::take`: a result's text goes before it is worked on.
        drop(message);
        match incoming {
            Some(Incoming::Request(asked)) => {
                if legacy {
                    let wire = Arc::clone(self);
                    self.ears.ask(asked, during, &self.clock, move |answer| {
                        wire.send_off(&answer)
                    });
                }
                None
            }
            other => other,
        }
    }

    /// Keep a stream open for what the server says unasked, for as long as
    /// the transport lives: a modern server's `subscriptions/listen` (its
    /// `listen` params), an earlier one's GET stream. Opened again when it
    /// ends — a proxy's idle timeout, a server restart — with a growing
    /// pause. A server that never gives one is not asked again; one that
    /// stops (it is down, the token or the session expired) is asked after
    /// the next request it takes, which is when there is reason to.
    ///
    /// What it says in between is missed, which is made up for once a stream
    /// lasts again ([`Unheard`]). One that never said it `tells` of changes
    /// has told of none, unless it was away.
    async fn keep_listening(self: Arc<Self>, listen: Option<Value>, tells: bool) {
        let mut failures = 0;
        let mut heard = false;
        let mut unheard = Unheard::default();
        loop {
            // Before the stream is asked for: a request taken meanwhile
            // counts.
            let answered = self.answered.notified();
            match self.open_stream(listen.as_ref(), None).await {
                Opening::Open(response) => {
                    heard = true;
                    let opened = Instant::now();
                    self.hear_out(response, listen.is_none(), &mut unheard)
                        .await;
                    if tells {
                        unheard.cut(Instant::now());
                    }
                    failures = if opened.elapsed() < LISTEN_MIN_LIFE {
                        failures + 1
                    } else {
                        0
                    };
                }
                Opening::Never => {
                    if heard && unheard.due.is_some() {
                        self.ears.missed();
                    }
                    return;
                }
                Opening::Refused => {
                    failures = LISTEN_MAX_FAILURES;
                    unheard.away(Instant::now());
                }
                Opening::Forgotten(session) => {
                    // A server that never gave a stream may answer so for
                    // having none.
                    if heard {
                        self.forget(&session);
                    }
                    failures = LISTEN_MAX_FAILURES;
                    unheard.away(Instant::now());
                }
                Opening::Failed => {
                    failures += 1;
                    unheard.away(Instant::now());
                }
            }
            if failures < LISTEN_MAX_FAILURES {
                tokio::time::sleep(LISTEN_PAUSE * 2u32.saturating_pow(failures)).await;
            } else if heard {
                answered.await;
                failures = LISTEN_MAX_FAILURES - 1;
            } else {
                return;
            }
        }
    }

    /// Hear a stream of the server's own to its end, and make up for what was
    /// `unheard` before it once it has lasted.
    async fn hear_out(
        self: &Arc<Self>,
        response: reqwest::Response,
        legacy: bool,
        unheard: &mut Unheard,
    ) {
        let opened = Instant::now();
        let mut events = Events::of(response);
        loop {
            let event = match unheard.due(opened) {
                None => events.next().await,
                // Nothing of the stream is lost when the time comes first.
                Some(due) => match tokio::time::timeout_at(due.into(), events.next()).await {
                    Ok(event) => event,
                    Err(_) => {
                        unheard.made_up_for(Instant::now());
                        self.ears.missed();
                        continue;
                    }
                },
            };
            let Ok(event) = event else { return };
            self.hear(event.data, legacy, None);
        }
    }

    /// Ask for a stream: a modern server's for its changes (`listen`), or an
    /// earlier one's own — or, `after` an event, the rest of the one that
    /// event was on.
    async fn open_stream(&self, listen: Option<&Value>, after: Option<&str>) -> Opening {
        let terms = self.terms().clone();
        let req = match listen {
            Some(listen) => {
                let method = "subscriptions/listen";
                let message = request(self.next_id(), method, terms.dress(listen.clone()));
                net::post(&self.url, &terms.remote, message.to_string())
                    .map(|req| req.header("Mcp-Method", method))
            }
            None => net::get_stream(&self.url, &terms.remote).map(|req| match after {
                Some(place) => req.header("Last-Event-ID", place),
                None => req,
            }),
        };
        let Ok(req) = req else {
            return Opening::Never;
        };
        let Ok(response) = terms.sign(req, false).send().await else {
            return Opening::Failed;
        };
        match (response.status().as_u16(), terms.session) {
            (200..=299, _) if net::is_event_stream(&response) => Opening::Open(response),
            (401, _) => Opening::Refused,
            (404, Some(session)) => Opening::Forgotten(session),
            (status, _) if says_try_again(status) => Opening::Failed,
            _ => Opening::Never,
        }
    }
}

/// How asking for the server's stream went.
enum Opening {
    Open(reqwest::Response),
    /// The server offers none, or won't let us have one.
    Never,
    /// Not with this token.
    Refused,
    /// Not in this session, which the server no longer knows.
    Forgotten(String),
    /// Anything else — a network failure, a 5xx.
    Failed,
}

/// What a response that is no success says.
async fn refusal(response: reqwest::Response) -> Outcome {
    let status = response.status();
    let body = net::read_error_body(response).await;
    // A modern server answers a version/header problem as `400` with a
    // JSON-RPC error *body* (`-32022` naming its supported versions) —
    // surface that as the RPC error it is, so era detection can read the
    // code instead of a flattened refusal string. An `id: null` body counts
    // too: the SDKs send their transport-level errors that way, and this
    // POST's error is this request's.
    if status.is_client_error()
        && let Some(
            Incoming::Response {
                result: Err(error), ..
            }
            | Incoming::OrphanError(error),
        ) = parse_incoming(&body)
    {
        return Outcome::Answered(Err(error));
    }
    let detail = format!("HTTP {}: {}", status.as_u16(), body_line(&body, 200));
    match status.as_u16() {
        // Only 400, 404 and 405 without a modern error body are the spec's
        // cue to try the legacy HTTP+SSE transport; any other refusal — a
        // 403, a 429, a redirect not followed — is the server's answer.
        400 | 404 | 405 => Outcome::Failed(TransportError::HttpRefused(detail)),
        status if says_try_again(status) => Outcome::Unavailable(detail),
        _ => Outcome::Failed(TransportError::Failed(detail)),
    }
}

/// Does a status say "not now" rather than "no" — the request may be sent
/// again? A timeout, a rate limit, and what a server, or the gateway in
/// front of it, answers while it starts or restarts.
const fn says_try_again(status: u16) -> bool {
    matches!(status, 408 | 429 | 500 | 502 | 503 | 504)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
