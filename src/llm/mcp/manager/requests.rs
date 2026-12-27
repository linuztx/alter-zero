//! One request to a connected server, through everything it may meet on the
//! way (`docs/extensions/mcp.md`): a grant that has to be renewed, a server
//! that died and is started again, one that wants a sign-in, and one that
//! only wants to be asked again.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::mcp::{InputRequired, McpServerStatus, input_required};
use crate::stream::CancelToken;
use crate::wake::Bell;

use super::super::oauth;
use super::super::transport::{Transport, TransportError};
use super::{McpEvent, McpManager, RESTART_COOLDOWN, ServerState};

/// How many times a request answered with a `requestState`-only
/// `input_required` is repeated before its result is reported.
const MAX_STATE_RETRIES: u32 = 3;

/// The pause before the second and later of those repeats, growing by this
/// much each time — the first is immediate, as the spec allows.
const STATE_RETRY_PAUSE: Duration = Duration::from_millis(250);

/// How much of a server's own error message is repeated: it is read in one
/// notice, and some hand back a whole validation report.
const MAX_ERROR_CHARS: usize = 400;

/// Where a request to a connected server goes — looked up once per request,
/// so none of the request itself runs under the manager's lock.
pub(super) struct Route {
    pub server: String,
    /// The connection it goes out on: an answer that comes back after a
    /// reconnect changes nothing about the newer one.
    pub generation: u64,
    pub transport: Arc<Transport>,
    url: Option<String>,
    auth_path: Option<PathBuf>,
    pub timeout: Duration,
}

impl ServerState {
    /// Where a request to this server goes — `None` with no connection.
    pub(super) fn route(&self, auth_path: Option<&PathBuf>, timeout: Duration) -> Option<Route> {
        Some(Route {
            server: self.entry.name.clone(),
            generation: self.generation,
            transport: self.transport.clone()?,
            url: self.url().map(str::to_string),
            auth_path: auth_path.cloned(),
            timeout,
        })
    }
}

/// Why a server gave a request no result, for the caller to word for whoever
/// reads it: the model ([`Self::for_model`]) or the user
/// ([`Self::for_user`]).
#[derive(Debug)]
pub(super) enum Unanswered {
    Cancelled,
    /// MCP is off for the session.
    Off,
    /// There is no connection to ask over.
    NotConnected,
    /// The stored token was refused, and renewing it failed in a way that
    /// passes: the grant and the connection are kept.
    RefreshFailed(String),
    /// It wants a sign-in, and is marked so.
    NeedsAuth,
    /// The connection died under the request.
    Stopped {
        detail: String,
        restarting: bool,
    },
    Failed(TransportError),
}

impl Unanswered {
    /// For the model, which has the user to turn to. `what` is what it
    /// tried, as the start of a sentence.
    pub(super) fn for_model(&self, server: &str, what: &str) -> String {
        match self {
            Self::Cancelled => "tool call cancelled".to_string(),
            Self::Off => {
                "MCP is off for this session — ask the user to turn it on in /settings".to_string()
            }
            Self::NotConnected => format!(
                "the {server} MCP server is not connected — ask the user to check it in /mcp"
            ),
            Self::RefreshFailed(detail) => format!(
                "the {server} MCP server rejected the stored token and the \
                 refresh failed transiently ({detail}) — retry shortly"
            ),
            Self::NeedsAuth => format!(
                "the {server} MCP server requires authentication — \
                 ask the user to run /mcp and authenticate"
            ),
            Self::Stopped {
                detail,
                restarting: true,
            } => format!(
                "the {server} MCP server stopped ({detail}); it is being restarted — \
                 try the call again in a moment"
            ),
            Self::Stopped {
                detail,
                restarting: false,
            } => format!(
                "the {server} MCP server stopped again ({detail}) — \
                 ask the user to check it in /mcp"
            ),
            Self::Failed(error) => format!("{what} failed ({server}): {error}"),
        }
    }

    /// For the user, who asked.
    pub(super) fn for_user(&self, server: &str) -> String {
        match self {
            Self::Cancelled => "cancelled".to_string(),
            Self::Off => "MCP is off — /settings".to_string(),
            Self::NotConnected => format!("{server} is not connected — /mcp"),
            Self::RefreshFailed(detail) => {
                format!("{server}'s sign-in couldn't be renewed ({detail}) — try again in a moment")
            }
            Self::NeedsAuth => format!("{server} needs authentication — /mcp"),
            Self::Stopped {
                detail,
                restarting: true,
            } => format!(
                "{server} stopped ({detail}) and is being restarted — try again in a moment"
            ),
            Self::Stopped {
                detail,
                restarting: false,
            } => format!("{server} stopped again ({detail}) — check it in /mcp"),
            // The server's own words: it knows which argument it didn't like.
            Self::Failed(TransportError::Rpc(error)) => {
                let message = crate::llm::tools::flatten_one_line(&error.message);
                if message.is_empty() {
                    format!("the server gave error {}", error.code)
                } else {
                    shortened(&message, MAX_ERROR_CHARS)
                }
            }
            Self::Failed(error) => error.to_string(),
        }
    }
}

fn shortened(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let head: String = text.chars().take(most - 1).collect();
    format!("{}…", head.trim_end())
}

impl McpManager {
    /// Where a request to `server` goes now.
    pub(super) fn route(&self, server: &str) -> Result<Route, Unanswered> {
        let inner = self.lock();
        // A turn that began with a server's offers in hand can still take
        // one up after MCP was switched off under it.
        if !inner.active {
            return Err(Unanswered::Off);
        }
        inner
            .servers
            .iter()
            .find(|state| state.entry.name == server)
            .filter(|state| state.status == McpServerStatus::Connected)
            .and_then(|state| state.route(inner.auth_path.as_ref(), inner.tool_timeout))
            .ok_or(Unanswered::NotConnected)
    }

    /// Make one request and see it through: a `requestState`-only
    /// `input_required` is the server asking for the same request again (load
    /// shedding, 2026-07-28's MRTR), and gets it with the state echoed — a few
    /// times, a little further apart each time. `params` builds the request
    /// around that state, and `leg` sends it once, over the connection as it
    /// is then.
    ///
    /// A result that asks for anything else is handed back as it came, for
    /// the caller's reader to say so.
    pub(super) fn converse(
        &self,
        server: &str,
        params: &dyn Fn(Option<&str>) -> Value,
        cancel: &CancelToken,
        leg: &mut dyn FnMut(&Route, &Value) -> Result<Value, Unanswered>,
    ) -> Result<Value, Unanswered> {
        let mut state: Option<String> = None;
        for retries in 0.. {
            let result = leg(&self.route(server)?, &params(state.as_deref()))?;
            match input_required(&result) {
                Some(InputRequired::Retry { request_state }) if retries < MAX_STATE_RETRIES => {
                    if !pause(STATE_RETRY_PAUSE * retries, cancel) {
                        return Err(Unanswered::Cancelled);
                    }
                    state = Some(request_state);
                }
                _ => return Ok(result),
            }
        }
        unreachable!("every repeat returns or goes on")
    }

    /// One request that needs nothing in between, seen through.
    pub(super) fn request(
        &self,
        server: &str,
        method: &str,
        params: &dyn Fn(Option<&str>) -> Value,
        cancel: &CancelToken,
    ) -> Result<Value, Unanswered> {
        self.converse(server, params, cancel, &mut |route, params| {
            self.send(route, cancel, &mut |transport| {
                transport.request(method, params.clone(), route.timeout, cancel)
            })
        })
    }

    /// Put one request to `route`'s server through everything a live
    /// connection may need on the way: a grant renewed before it lapses and
    /// once more when the server refuses it, a server that died restarted,
    /// and one that wants a sign-in marked so. `ask` makes the request
    /// itself, and runs again after a renewed grant.
    pub(super) fn send(
        &self,
        route: &Route,
        cancel: &CancelToken,
        ask: &mut dyn FnMut(&Transport) -> Result<Value, TransportError>,
    ) -> Result<Value, Unanswered> {
        // Set when the connection turned out dead under the request — a stdio
        // server that exited, a legacy stream that ended.
        let died = Cell::new(false);
        // The bearer the last request went out with.
        let refused = Cell::new(None);
        let mut request = |refreshed_bearer: Option<String>| {
            if cancel.is_cancelled() {
                return Err(TransportError::Cancelled);
            }
            if let Some(bearer) = refreshed_bearer {
                route.transport.set_bearer(Some(bearer));
            }
            refused.set(route.transport.bearer());
            let outcome = ask(&route.transport);
            if matches!(outcome, Err(TransportError::Failed(_))) && !route.transport.is_alive() {
                died.set(true);
            }
            outcome
        };
        // Proactive: a grant inside its expiry skew refreshes *before* the
        // call, so the token never goes over the wire dead — the 401 arm
        // below stays as the backstop for revocation, clock skew, and grants
        // with no known expiry (`docs/extensions/mcp.md`). Off-thread with the turn's
        // cancel polled, because a wedged token endpoint must not eat Esc.
        let stale_refresh = match &route.url {
            Some(url) => {
                let (path, url) = (route.auth_path.clone(), url.clone());
                crate::llm::off_thread(
                    move || oauth::refresh_if_stale(path.as_deref(), &url),
                    cancel,
                )
                .ok_or(Unanswered::Cancelled)?
            }
            None => None,
        };
        let mut result = request(stale_refresh);
        // Reactive: a 401 mid-session gets one forced refresh and one retry
        // before anyone is told to re-authenticate — the reference client's
        // rule, and the difference between a session that renews itself and
        // one that asks the user again every hour.
        if matches!(result, Err(TransportError::NeedsAuth(_)))
            && let Some(url) = route.url.clone()
        {
            let path = route.auth_path.clone();
            // The token the server refused; a rotation past it, by a request
            // beside this one or by another session, wins the single-flight
            // and we take its grant instead.
            let refused = refused.take();
            let refreshed = crate::llm::off_thread(
                move || {
                    let presented = refused.or_else(|| {
                        oauth::load_tokens(path.as_deref(), &url).map(|t| t.access_token)
                    });
                    oauth::refresh_grant(path.as_deref(), &url, presented.as_deref())
                },
                cancel,
            )
            .ok_or(Unanswered::Cancelled)?;
            match refreshed {
                Ok(tokens) => result = request(Some(tokens.access_token)),
                Err(oauth::RefreshFailure::Transient(detail)) => {
                    // A blip is not an auth state: keep the grant AND the
                    // connection, and let the model (or the next call) retry.
                    return Err(Unanswered::RefreshFailed(detail));
                }
                Err(_) => {} // no grant / a cleared dead one: fall through to needs-auth
            }
        }
        match result {
            Ok(result) => Ok(result),
            Err(TransportError::Failed(detail)) if died.get() => {
                Err(self.restart_dead(route, detail))
            }
            Err(TransportError::NeedsAuth(challenge)) => {
                self.mark_needs_auth(route, challenge);
                Err(Unanswered::NeedsAuth)
            }
            Err(TransportError::Cancelled) => Err(Unanswered::Cancelled),
            Err(other) => Err(Unanswered::Failed(other)),
        }
    }

    /// A server refused the grant a request went out with, and it couldn't be
    /// renewed: the connection goes, and the server waits for a sign-in.
    fn mark_needs_auth(&self, route: &Route, challenge: Option<String>) {
        {
            let mut inner = self.lock();
            let auth_path = inner.auth_path.clone();
            // Only the connection the call went out on: a reconnect
            // that landed meanwhile is a newer one, and a 401 from
            // the old must not tear it down.
            if let Some(server) = inner.connection(&route.server, route.generation) {
                if challenge.is_some() {
                    server.challenge = challenge;
                }
                server.drop_connection();
                server.status = McpServerStatus::NeedsAuth;
                // The refresh may have cleared the grant.
                server.has_tokens = server
                    .url()
                    .is_some_and(|url| oauth::load_tokens(auth_path.as_deref(), url).is_some());
            }
        }
        self.notify(McpEvent::Changed);
    }

    /// A request found its server's connection dead — a stdio server that
    /// exited, a legacy stream that ended. "The client SHOULD restart it":
    /// the server is marked failed with the reason and reconnected at once,
    /// so it doesn't sit `✔ connected` over a dead pipe failing every call
    /// until the user notices. At most once per [`RESTART_COOLDOWN`] — a
    /// server that dies again that soon stays failed for a manual Reconnect,
    /// never a crash loop.
    fn restart_dead(&self, route: &Route, detail: String) -> Unanswered {
        let restarting = {
            let mut inner = self.lock();
            let Some(server) = inner.connection(&route.server, route.generation) else {
                // Another request found it dead first.
                let restarting = inner.servers.iter().any(|server| {
                    server.entry.name == route.server
                        && matches!(
                            server.status,
                            McpServerStatus::Pending | McpServerStatus::Connected
                        )
                });
                return Unanswered::Stopped { detail, restarting };
            };
            let now = Instant::now();
            let restart = server
                .last_restart
                .is_none_or(|at| now.duration_since(at) >= RESTART_COOLDOWN);
            server.drop_connection();
            server.status = McpServerStatus::Failed(detail.clone());
            if restart {
                server.last_restart = Some(now);
            }
            restart
        };
        self.notify(McpEvent::Changed);
        if restarting {
            self.spawn_connect(&route.server);
        }
        Unanswered::Stopped { detail, restarting }
    }
}

/// Wait `pause` out — `false` when the turn was given up first.
fn pause(pause: Duration, cancel: &CancelToken) -> bool {
    let bell = Bell::new();
    let _cancelled = cancel.wake_on_cancel(&bell.waker());
    if !cancel.is_cancelled() {
        bell.wait(Some(pause));
    }
    !cancel.is_cancelled()
}
