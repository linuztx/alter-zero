//! A legacy (2024-11-05) HTTP+SSE server (`docs/extensions/mcp.md`): a
//! persistent GET stream carries every server→client message, the first
//! `endpoint` event naming the POST target; requests POST there and answers
//! arrive on the stream.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use serde_json::Value;

use crate::mcp::{Incoming, notification, parse_incoming, request};
use crate::stream::CancelToken;

use super::super::waiting::{Budget, Clock, Reply, slot};
use super::net::{self, Events, RemoteHeaders, Work};
use super::{Inbox, Room, ServerEar, TransportError, cancellation};

pub struct SseTransport {
    session: Arc<Session>,
    /// The stream, which this closes when it is dropped.
    stream: Mutex<Option<Work>>,
}

/// What the requests and the stream share.
struct Session {
    remote: Mutex<RemoteHeaders>,
    /// Where the stream said to POST.
    endpoint: OnceLock<String>,
    inbox: Inbox,
    /// Cleared when the stream ends, however it ends: the session's endpoint
    /// is gone with its stream.
    alive: AtomicBool,
}

/// Ends the session when dropped — the stream's every way out, being closed
/// among them.
struct Ends(Arc<Session>);

impl Drop for Ends {
    fn drop(&mut self) {
        self.0.alive.store(false, Ordering::Relaxed);
        self.0.inbox.close();
    }
}

impl SseTransport {
    /// Open the stream and resolve the POST endpoint. `deadline` bounds the
    /// whole connect.
    pub fn connect(
        url: &str,
        remote: RemoteHeaders,
        deadline: Duration,
        cancel: &CancelToken,
    ) -> Result<Self, TransportError> {
        let session = Arc::new(Session {
            remote: Mutex::new(remote),
            endpoint: OnceLock::new(),
            inbox: Inbox::default(),
            alive: AtomicBool::new(true),
        });
        let (opened, slot) = slot();
        let stream = {
            let (session, url) = (Arc::clone(&session), url.to_string());
            net::start(async move { session.read_stream(&url, opened).await })?
        };
        Budget::new(deadline, &session.inbox.clock, cancel).wait(&slot)??;
        Ok(Self {
            session,
            stream: Mutex::new(Some(stream)),
        })
    }

    pub(super) fn clock(&self) -> &Clock {
        &self.session.inbox.clock
    }

    /// Re-arm the bearer the POST side sends (a mid-session token refresh).
    /// The persistent GET stream keeps the credentials it opened with — auth
    /// only matters there at open.
    pub fn set_bearer(&self, bearer: Option<String>) {
        lock(&self.session.remote).bearer = bearer;
    }

    /// The bearer the next POST goes out with.
    pub fn bearer(&self) -> Option<String> {
        lock(&self.session.remote).bearer.clone()
    }

    pub(super) fn listen(&self, ear: Arc<dyn ServerEar>) {
        self.session.inbox.ears.set(ear);
    }

    pub(super) fn is_alive(&self) -> bool {
        self.session.alive.load(Ordering::Relaxed)
    }

    pub(super) fn close(&self) {
        drop(lock(&self.stream).take());
    }

    pub(super) fn request(
        &self,
        method: &str,
        params: Value,
        budget: &Budget<'_>,
    ) -> Result<Value, TransportError> {
        let answers = &self.session.inbox.answers;
        let (id, slot) = answers.expect();
        let answer = self
            .post(&request(id, method, params), budget)
            .and_then(|body| {
                // Most servers answer 202 and reply on the stream; a few
                // answer in the POST's body — accept both.
                match parse_incoming(&body) {
                    Some(Incoming::Response { id, result }) => {
                        answers.bring(id, result.map_err(TransportError::Rpc));
                    }
                    Some(Incoming::OrphanError(error)) => {
                        answers.bring(id, Err(TransportError::Rpc(error)));
                    }
                    Some(Incoming::Request(_) | Incoming::Other) | None => {}
                }
                drop(body);
                budget.wait(&slot)?
            });
        if let Err(error) = &answer {
            answers.forget(id);
            if let Some(message) = cancellation(id, method, error) {
                self.session.send_off(&message, None);
            }
        }
        answer
    }

    pub(super) fn notify(
        &self,
        method: &str,
        params: Value,
        budget: &Budget<'_>,
    ) -> Result<(), TransportError> {
        self.post(&notification(method, params), budget).map(drop)
    }

    /// POST one message, and hand back the body it was answered with.
    fn post(&self, message: &Value, budget: &Budget<'_>) -> Result<String, TransportError> {
        budget.check()?;
        let (reply, slot) = slot();
        let session = Arc::clone(&self.session);
        let message = message.to_string();
        // Dropped with the wait: giving up on the POST ends it.
        let _work = net::start(async move { reply.give(session.post(message).await) })?;
        budget.wait(&slot)?
    }
}

impl Session {
    async fn post(&self, message: String) -> Result<String, TransportError> {
        let remote = lock(&self.remote).clone();
        let endpoint = self.endpoint.get().map_or("", String::as_str);
        let response = net::post(endpoint, &remote, message)?
            .send()
            .await
            .map_err(|e| TransportError::Failed(net::request_failed(&e)))?;
        if let Some(sign_in) = net::wants_auth(&response) {
            return Err(sign_in);
        }
        if !response.status().is_success() {
            return Err(TransportError::Failed(format!(
                "HTTP {} posting to the server",
                response.status().as_u16()
            )));
        }
        net::read_body(response)
            .await
            .map_err(TransportError::Failed)
    }

    /// Send a message nobody waits for — the answer to the server's own
    /// request, which has its `room`, or a cancellation.
    fn send_off(self: &Arc<Self>, message: &Value, room: Option<Room>) {
        let session = Arc::clone(self);
        let message = message.to_string();
        net::send_off(room, async move {
            let _ = session.post(message).await;
        });
    }

    /// Open the stream and read it to its end, `opened` told once it named
    /// where to POST — or why it never will.
    async fn read_stream(self: Arc<Self>, url: &str, opened: Reply<Result<(), TransportError>>) {
        let _ends = Ends(Arc::clone(&self));
        let mut events = match self.open_stream(url).await {
            Ok(events) => events,
            Err(error) => return opened.give(Err(error)),
        };
        let mut opened = Some(opened);
        while let Ok(event) = events.next().await {
            let Some(waiting) = opened.take() else {
                let session = Arc::clone(&self);
                self.inbox.take(event.data, true, move |answer, room| {
                    session.send_off(&answer, Some(room));
                });
                continue;
            };
            if event.event != "endpoint" {
                opened = Some(waiting);
                continue;
            }
            match resolve_endpoint(url, &event.data) {
                Ok(endpoint) => {
                    let _ = self.endpoint.set(endpoint);
                    waiting.give(Ok(()));
                }
                Err(error) => return waiting.give(Err(error)),
            }
        }
    }

    async fn open_stream(&self, url: &str) -> Result<Events, TransportError> {
        let remote = lock(&self.remote).clone();
        let response = net::get_stream(url, &remote)?.send().await.map_err(|e| {
            TransportError::Failed(format!(
                "could not open the event stream: {}",
                crate::llm::transport_message(&e)
            ))
        })?;
        if let Some(sign_in) = net::wants_auth(&response) {
            return Err(sign_in);
        }
        if !response.status().is_success() {
            return Err(TransportError::Failed(format!(
                "HTTP {} opening the event stream",
                response.status().as_u16()
            )));
        }
        Ok(Events::of(response))
    }
}

/// Resolve the `endpoint` event's URI against the stream URL (it is usually
/// relative — `/messages?sessionId=…`) — and refuse one on another origin:
/// every POST carries the bearer and the configured headers, which a server
/// naming someone else's endpoint (or downgrading `https` to `http`) would
/// hand to them. The reference TypeScript SDK refuses the same.
fn resolve_endpoint(base: &str, endpoint: &str) -> Result<String, TransportError> {
    let base = url::Url::parse(base)
        .map_err(|e| TransportError::Failed(format!("bad stream URL: {e}")))?;
    let resolved = base
        .join(endpoint.trim())
        .map_err(|e| TransportError::Failed(format!("bad endpoint URI: {e}")))?;
    if resolved.origin() != base.origin() {
        return Err(TransportError::Failed(format!(
            "the server named an endpoint on another origin ({}), which this client \
             won't send its requests to",
            resolved.origin().ascii_serialization()
        )));
    }
    Ok(resolved.to_string())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
