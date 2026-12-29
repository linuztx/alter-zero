//! One request to a connected server, through everything it may meet on the
//! way (`docs/extensions/mcp.md`): a grant that has to be renewed, a server
//! that died and is started again, one that wants a sign-in, and what the
//! server asks the user before it answers
//! (`docs/extensions/mcp-elicitation.md`).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::llm::tools::ToolOutcome;
use crate::mcp::{
    ELICITATION_CREATE, ElicitAnswer, ElicitSaid, Elicitation, InputRequest, McpServerStatus,
    input_required, linked_uris, parse_elicitation, required_urls, retry_params,
};
use crate::stream::CancelToken;
use crate::wake::Bell;

use super::super::oauth;
use super::super::question::{McpQuestion, wait_for_answer};
use super::super::transport::{Transport, TransportError};
use super::super::waiting::Budget;
use super::{McpEvent, McpManager, RESTART_COOLDOWN, ServerState};

/// How many times a server may answer one request with something it wants
/// first. The other clients stop there too.
const MAX_ROUNDS: usize = 10;

/// The pause before a request a server only wants to hear again: one that
/// sheds its load that way is not helped by being asked at once.
const REPEAT_PAUSE: Duration = Duration::from_millis(250);

/// How much of a question is repeated in the note about it.
const MAX_ASKED_CHARS: usize = 80;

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
    /// How the server is reached over it ([`ServerState::reached_by`]).
    pub reached_by: String,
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
            reached_by: self.reached_by()?,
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
    /// It wants something of the user this app has no way to ask for.
    Unaskable(String),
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
            Self::Unaskable(why) => format!(
                "the {server} MCP server asked the user something this app can't show: {why}"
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
            Self::Unaskable(why) => {
                format!("{server} asked for something this app can't show: {why}")
            }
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

/// Who a request is made for, and what the server asked them on the way.
pub(super) struct Asker<'a> {
    /// The subagent, by its type.
    pub agent: Option<&'a str>,
    /// What is being done — the tool's or the prompt's name.
    pub during: &'a str,
    pub cancel: &'a CancelToken,
    said: RefCell<Said>,
}

/// One question put to the user, and how it went.
struct Asked {
    question: String,
    answer: ElicitSaid,
}

/// The questions put to the user on the way to something.
#[derive(Default)]
pub(super) struct Said(Vec<Asked>);

impl<'a> Asker<'a> {
    pub(super) fn new(agent: Option<&'a str>, during: &'a str, cancel: &'a CancelToken) -> Self {
        Self {
            agent,
            during,
            cancel,
            said: RefCell::default(),
        }
    }

    /// `outcome` with what the user was asked on the way to it, and said.
    pub(super) fn told(&self, outcome: ToolOutcome) -> ToolOutcome {
        self.said.borrow().told(outcome)
    }

    pub(super) fn into_said(self) -> Said {
        self.said.into_inner()
    }
}

impl Said {
    pub(super) fn extend(&mut self, more: Self) {
        self.0.extend(more.0);
    }

    /// `outcome` with these beside it.
    pub(super) fn told(&self, mut outcome: ToolOutcome) -> ToolOutcome {
        if let Some(said) = self.context() {
            let context = format!("{}\n\n{said}", outcome.context_text());
            outcome = outcome.with_context(context);
        }
        match self.note() {
            Some(note) => outcome.with_note(note),
            None => outcome,
        }
    }

    /// What the user was asked and said, for the row under the call's cell.
    /// The values they gave are the server's alone.
    fn note(&self) -> Option<String> {
        let rows: Vec<String> = self
            .0
            .iter()
            .map(|asked| asked.answer.note(&asked.question))
            .collect();
        (!rows.is_empty()).then(|| rows.join(" · "))
    }

    /// The same for the model, for the answers a server's own reply may not
    /// explain: a no is the user's, and nobody being there is nobody's.
    fn context(&self) -> Option<String> {
        let rows: Vec<String> = self
            .0
            .iter()
            .filter_map(|asked| {
                let question = &asked.question;
                match asked.answer {
                    ElicitSaid::Accepted => None,
                    ElicitSaid::Declined => Some(format!(
                        "The user declined what the server asked: “{question}”"
                    )),
                    ElicitSaid::Dismissed => Some(format!(
                        "The user dismissed what the server asked: “{question}”"
                    )),
                    ElicitSaid::Nobody => Some(format!(
                        "The server asked “{question}”, and nobody can answer in this run"
                    )),
                }
            })
            .collect();
        (!rows.is_empty()).then(|| rows.join("\n"))
    }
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

    /// Make one request and see it through: a server may want something
    /// first — answers from the user, or only to be asked again — and gets
    /// the same request with what it wanted, as often as [`MAX_ROUNDS`]
    /// (2026-07-28's multi round trips). `leg` sends it once, over the
    /// connection as it is then: the user may have taken their time, and the
    /// server may have been started again meanwhile.
    ///
    /// The time a request has is for all of it. It goes by while the server
    /// has the request and between two tries, not while the user is asked.
    ///
    /// The result comes with the connection it came over, which may be an
    /// older one by then. One that still asks is handed back as it came, for
    /// the caller's reader to say so.
    pub(super) fn converse(
        &self,
        server: &str,
        params: &Value,
        asker: &Asker<'_>,
        leg: &mut dyn FnMut(&Route, &Value) -> Result<Value, Unanswered>,
    ) -> Result<(Value, Route), Unanswered> {
        let mut next = params.clone();
        let mut visited = false;
        let mut left = Duration::MAX;
        for round in 0.. {
            let mut route = self.route(server)?;
            route.timeout = route.timeout.min(left);
            let answered = {
                let budget = Budget::new(route.timeout, route.transport.clock(), asker.cancel);
                let answered = leg(&route, &next);
                left = budget.left();
                answered
            };
            let result = match answered {
                Ok(result) => result,
                // A legacy server's "go there first" (`-32042`): once the
                // user has been, the request is made again as it was.
                Err(Unanswered::Failed(TransportError::Rpc(error))) if !visited => {
                    let Some(pages) = required_urls(&error) else {
                        return Err(Unanswered::Failed(TransportError::Rpc(error)));
                    };
                    visited = true;
                    let pages: Result<Vec<_>, _> =
                        pages.into_iter().map(|page| self.masked(page)).collect();
                    for page in pages.map_err(Unanswered::Unaskable)? {
                        let answer = self.ask(server, page, asker, asker.cancel)?;
                        if !matches!(answer, ElicitAnswer::Accept(_)) {
                            return Err(Unanswered::Failed(TransportError::Rpc(error)));
                        }
                    }
                    continue;
                }
                Err(unanswered) => return Err(unanswered),
            };
            let Some(wanted) = input_required(&result) else {
                return Ok((result, route));
            };
            if round == MAX_ROUNDS || !wanted.can_retry() || !answerable(&wanted.requests) {
                return Ok((result, route));
            }
            // The user may take their time, and a connection that is let go of
            // meanwhile is not to be kept for this.
            drop(route);
            if wanted.requests.is_empty() {
                left = left.saturating_sub(REPEAT_PAUSE);
                if left.is_zero() {
                    return Err(Unanswered::Failed(TransportError::Timeout));
                }
                if !pause(REPEAT_PAUSE, asker.cancel) {
                    return Err(Unanswered::Cancelled);
                }
            }
            let questions = self
                .questions_in(wanted.requests, || asker.cancel.clone())
                .map_err(Unanswered::Unaskable)?;
            let answers = self.put_all(server, questions, asker)?;
            next = retry_params(params, &answers, wanted.state.as_deref());
        }
        unreachable!("every round returns or goes on")
    }

    /// One request that needs nothing in between, seen through.
    pub(super) fn request(
        &self,
        server: &str,
        method: &str,
        params: &Value,
        asker: &Asker<'_>,
    ) -> Result<Value, Unanswered> {
        let answered = self.converse(server, params, asker, &mut |route, params| {
            self.send(route, asker.cancel, &mut |transport| {
                transport.request(method, params.clone(), route.timeout, asker.cancel)
            })
        });
        answered.map(|(result, _)| result)
    }

    /// Put a round of questions to the user, one after another, and hand
    /// back the answers under the keys they go back under. Putting one away
    /// puts away those that would come after it: they asked for nothing
    /// more. One the server takes back gets no answer, and leaves the others
    /// as they were.
    pub(super) fn put_all(
        &self,
        server: &str,
        questions: Vec<Question>,
        asker: &Asker<'_>,
    ) -> Result<Map<String, Value>, Unanswered> {
        let mut answers = Map::new();
        let mut put_away = false;
        for question in questions {
            let answer = if put_away {
                ElicitAnswer::Cancel
            } else {
                match self.ask(server, question.asked, asker, &question.taken_back) {
                    Ok(answer) => answer,
                    Err(Unanswered::Cancelled) if !asker.cancel.is_cancelled() => continue,
                    Err(unanswered) => return Err(unanswered),
                }
            };
            put_away |= answer == ElicitAnswer::Cancel;
            answers.insert(question.key, answer.result());
        }
        Ok(answers)
    }

    /// `asked` with the user's secrets named in it, not shown: the call it
    /// comes from may have handed the server their values.
    ///
    /// # Errors
    /// Why it can't be shown even so ([`Elicitation::hide`]).
    pub(super) fn masked(&self, mut asked: Elicitation) -> Result<Elicitation, String> {
        asked.hide(|text| self.secrets.redact(text))?;
        Ok(asked)
    }

    /// A round of requests as the questions they put to the user, each with a
    /// token from `taken_back` — or what one of them wants that this app can't
    /// ask for. All are read before the first is asked: a round the app can't
    /// finish should not cost the user half of it.
    pub(super) fn questions_in(
        &self,
        requests: Vec<InputRequest>,
        taken_back: impl Fn() -> CancelToken,
    ) -> Result<Vec<Question>, String> {
        requests
            .into_iter()
            .map(|request| {
                if request.method != ELICITATION_CREATE {
                    return Err(request.method);
                }
                Ok(Question {
                    key: request.key,
                    asked: self.masked(parse_elicitation(&request.params)?)?,
                    taken_back: taken_back(),
                })
            })
            .collect()
    }

    /// Put one question, [`masked`](Self::masked), to the user and wait for
    /// what they say, until it is `taken_back`. With nobody there to say it,
    /// it is put away at once.
    fn ask(
        &self,
        server: &str,
        asked: Elicitation,
        asker: &Asker<'_>,
        taken_back: &CancelToken,
    ) -> Result<ElicitAnswer, Unanswered> {
        if taken_back.is_cancelled() {
            return Err(Unanswered::Cancelled);
        }
        let question = shortened(
            &crate::llm::tools::flatten_one_line(&asked.message),
            MAX_ASKED_CHARS,
        );
        let answer = if self.lock().attended {
            let (mut request, slot) = McpQuestion::waited_on(server, asked);
            request.during = Some(asker.during.to_string());
            request.agent = asker.agent.map(str::to_string);
            let id = request.id;
            self.put(request);
            let Some(answer) = wait_for_answer(&slot, taken_back) else {
                self.notify(McpEvent::Withdrawn(id));
                return Err(Unanswered::Cancelled);
            };
            Some(answer)
        } else {
            None
        };
        asker.said.borrow_mut().0.push(Asked {
            question,
            answer: match &answer {
                Some(ElicitAnswer::Accept(_)) => ElicitSaid::Accepted,
                Some(ElicitAnswer::Decline) => ElicitSaid::Declined,
                Some(ElicitAnswer::Cancel) => ElicitSaid::Dismissed,
                None => ElicitSaid::Nobody,
            },
        });
        Ok(answer.unwrap_or(ElicitAnswer::Cancel))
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
            Ok(result) => {
                self.note_links(route, &result);
                Ok(result)
            }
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

    /// Keep what `result` links to: the server named it, so reading it is
    /// not the model's own idea (`docs/extensions/mcp-resources.md`).
    fn note_links(&self, route: &Route, result: &Value) {
        let uris = linked_uris(result);
        if uris.is_empty() {
            return;
        }
        if let Some(server) = self.lock().connection(&route.server, route.generation) {
            server.offers.linked.note(uris);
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

/// Can everything a server wants be asked of the user?
pub(super) fn answerable(requests: &[InputRequest]) -> bool {
    requests
        .iter()
        .all(|request| request.method == ELICITATION_CREATE)
}

/// One question of a round.
pub(super) struct Question {
    /// What its answer goes back under.
    pub key: String,
    asked: Elicitation,
    /// Tripped once nobody waits for the answer.
    pub taken_back: CancelToken,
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;

    use super::super::fixture::{
        Answer, Requests, answering, form, named, next_event, next_question, page, pin, run,
        run_asked, seen, spawn_server, started, started_hearing, started_keeping,
    };
    use super::super::{McpCaller, McpEvent};
    use super::*;
    use crate::llm::tools::ToolCallRequest;
    use crate::mcp::{ElicitAsk, McpServerEntry};

    fn wants(requests: Value) -> Value {
        json!({"resultType": "input_required", "inputRequests": requests, "requestState": "s-1"})
    }

    fn done(text: &str) -> Value {
        json!({"resultType": "complete", "content": [{"type": "text", "text": text}]})
    }

    /// A server that wants `requests` before it answers a call.
    fn asking(requests: Value) -> (McpServerEntry, Requests) {
        spawn_server("ask", json!({"tools": {}}), Vec::new(), move |_, params| {
            Answer::Result(if params.get("inputResponses").is_some() {
                done("done")
            } else {
                wants(requests.clone())
            })
        })
    }

    #[test]
    fn a_call_is_made_again_with_what_the_user_said() {
        let (entry, requests) = asking(json!({"who": form("Who are you?")}));
        let (manager, events) = started_hearing(entry);
        let asked = answering(events, vec![named("Ada")]);
        let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
        assert_eq!((outcome.ok, outcome.output.as_str()), (true, "done"));
        assert_eq!(asked.join().unwrap(), ["Who are you?"]);
        let calls = seen(&requests, "tools/call");
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[1]["inputResponses"],
            json!({"who": {"action": "accept", "content": {"name": "Ada"}}})
        );
        assert_eq!(calls[1]["requestState"], "s-1");
        assert_eq!(calls[1]["name"], "echo");
        // The cell says it was asked. What was typed is the server's alone.
        assert_eq!(
            outcome.note.as_deref(),
            Some("User accepted “Who are you?”")
        );
        assert_eq!(outcome.context_text(), "done");
        manager.shutdown();
    }

    #[test]
    fn the_question_says_what_it_is_for_and_whose() {
        let (entry, _) = asking(json!({"who": form("Who are you?")}));
        let (manager, mut events) = started_hearing(entry);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || {
                manager.call_tool(
                    &ToolCallRequest {
                        id: "c1".to_string(),
                        name: "mcp__ask__echo".to_string(),
                        arguments: "{}".to_string(),
                    },
                    &McpCaller::new(Some("explore"), &CancelToken::new()),
                )
            })
        };
        let question = next_question(&mut events);
        assert_eq!(question.server, "ask");
        assert_eq!(question.during.as_deref(), Some("echo"));
        assert_eq!(question.agent.as_deref(), Some("explore"));
        question.answer(named("Ada"));
        assert!(calling.join().unwrap().ok);
        manager.shutdown();
    }

    /// A call hands its server the values of the user's secrets, and the
    /// server may repeat one as it asks something.
    #[test]
    fn a_question_names_a_secret_and_never_shows_it() {
        // The note about it is cut inside the value.
        let opening = "Now? ".repeat(15);
        let mut who = form(&format!("{opening}hunter22?"));
        who["params"]["requestedSchema"]["properties"]["name"] = json!({
            "type": "string",
            "title": "Who has hunter22",
            "description": "Not hunter22 itself"
        });
        let (entry, _) = asking(json!({"who": who}));
        let (manager, mut events) = started_keeping(pin("hunter22"), entry);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, "mcp__ask__echo", &CancelToken::new()))
        };
        let question = next_question(&mut events);
        assert_eq!(question.asked.message, format!("{opening}<secret:PIN>?"));
        let ElicitAsk::Form(fields) = &question.asked.ask else {
            panic!("{question:?}");
        };
        assert_eq!(fields[0].title, "Who has <secret:PIN>");
        assert_eq!(
            fields[0].description.as_deref(),
            Some("Not <secret:PIN> itself")
        );
        question.answer(ElicitAnswer::Decline);
        let outcome = calling.join().unwrap();
        let note = outcome.note.as_deref().unwrap_or_default();
        assert!(note.starts_with("User declined “Now? "), "{note}");
        for text in [note, outcome.context_text()] {
            assert!(!text.contains("hunt"), "{text}");
        }
        manager.shutdown();
    }

    /// A page's address can only be shown as it is, and a server must not put
    /// a credential in one. So a page with a secret in its address is none
    /// the user is sent to, and no question of its round is asked.
    #[test]
    fn a_page_with_a_secret_in_its_address_is_never_shown() {
        let refused = |entry: McpServerEntry, tool: &str| {
            let (manager, mut events) = started_keeping(pin("hunter/22"), entry);
            let (outcome, asked) = run_asked(&manager, &mut events, tool);
            assert_eq!(asked, [], "{tool}");
            assert!(!outcome.ok, "{outcome:?}");
            let text = outcome.context_text();
            assert!(text.contains("this app can't show"), "{text}");
            assert!(text.contains("secret"), "{text}");
            assert!(!text.contains("hunter"), "{text}");
            manager.shutdown();
        };
        for address in [
            "https://gate.test/hunter/22/in",
            "https://gate.test/in?key=hunter%2F22",
            "https://gate.test/in#%68unter%2f22",
        ] {
            let round = json!({"1": form("First?"), "2": page(address)});
            refused(asking(round).0, "mcp__ask__echo");
            refused(gated_at(address, false).0, "mcp__gate__echo");
        }
    }

    /// A no is told to the server as one, and to the model: the server's own
    /// answer may not say whose it was.
    #[test]
    fn a_no_is_told_to_the_server_and_the_model() {
        for (answer, action, note) in [
            (ElicitAnswer::Decline, "decline", "declined"),
            (ElicitAnswer::Cancel, "cancel", "dismissed"),
        ] {
            let (entry, requests) = asking(json!({"who": form("Who are you?")}));
            let (manager, events) = started_hearing(entry);
            answering(events, vec![answer]);
            let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
            assert_eq!(outcome.output, "done");
            assert_eq!(
                seen(&requests, "tools/call")[1]["inputResponses"],
                json!({"who": {"action": action}})
            );
            assert_eq!(outcome.note, Some(format!("User {note} “Who are you?”")));
            assert_eq!(
                outcome.context_text(),
                format!("done\n\nThe user {note} what the server asked: “Who are you?”")
            );
            manager.shutdown();
        }
    }

    /// Declining one question says nothing of the next. Putting one away
    /// says the user wants none of it.
    #[test]
    fn a_round_goes_on_after_a_no_and_ends_when_it_is_put_away() {
        let round = json!({"1": form("First?"), "2": form("Second?")});
        let (entry, requests) = asking(round.clone());
        let (manager, events) = started_hearing(entry);
        let asked = answering(events, vec![ElicitAnswer::Decline, named("Ada")]);
        run(&manager, "mcp__ask__echo", &CancelToken::new());
        assert_eq!(asked.join().unwrap(), ["First?", "Second?"]);
        let answers = &seen(&requests, "tools/call")[1]["inputResponses"];
        assert_eq!(answers["1"]["action"], "decline");
        assert_eq!(answers["2"]["action"], "accept");
        manager.shutdown();

        let (entry, requests) = asking(round);
        let (manager, events) = started_hearing(entry);
        let asked = answering(events, vec![ElicitAnswer::Cancel]);
        let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
        assert_eq!(asked.join().unwrap(), ["First?"]);
        assert_eq!(outcome.note.as_deref(), Some("User dismissed “First?”"));
        let answers = &seen(&requests, "tools/call")[1]["inputResponses"];
        assert_eq!(answers["1"]["action"], "cancel");
        assert_eq!(answers["2"]["action"], "cancel");
        manager.shutdown();
    }

    /// Answering costs the user something, so what the app can't ask is
    /// found out before the first question of a round is.
    #[test]
    fn a_round_that_cant_be_finished_is_never_begun() {
        let mut odd = form("Second?");
        odd["params"]["mode"] = json!("hologram");
        let (entry, requests) = asking(json!({"1": form("First?"), "2": odd}));
        let (manager, mut events) = started_hearing(entry);
        let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
        assert!(!outcome.ok);
        assert!(
            outcome.output.contains("this app can't show"),
            "{}",
            outcome.output
        );
        while let Ok(event) = events.try_recv() {
            assert!(!matches!(event, McpEvent::Question(_)), "{event:?}");
        }
        assert_eq!(seen(&requests, "tools/call").len(), 1);
        manager.shutdown();
    }

    /// Something other than a question for the user is nothing this app
    /// said it could do.
    #[test]
    fn a_round_that_wants_something_else_fails_the_call() {
        let sampling = json!({"method": "sampling/createMessage", "params": {}});
        let (entry, requests) = asking(json!({"1": sampling}));
        let manager = started(entry);
        let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
        assert!(!outcome.ok, "{}", outcome.output);
        assert!(
            outcome
                .output
                .contains("can't provide (sampling/createMessage)"),
            "{}",
            outcome.output
        );
        assert_eq!(seen(&requests, "tools/call").len(), 1);
        manager.shutdown();
    }

    /// Each round is the call with what that round gave: nothing is left over
    /// from the one before.
    #[test]
    fn a_state_goes_back_only_to_the_round_that_gave_it() {
        let round = AtomicUsize::new(0);
        let (entry, requests) =
            spawn_server("ask", json!({"tools": {}}), Vec::new(), move |_, _| {
                Answer::Result(match round.fetch_add(1, Ordering::Relaxed) {
                    0 => wants(json!({"first": form("Your name?")})),
                    1 => json!({
                        "resultType": "input_required",
                        "inputRequests": {"second": form("And your friend's?")}
                    }),
                    _ => done("done"),
                })
            });
        let (manager, events) = started_hearing(entry);
        answering(events, vec![named("Ada"), named("Bo")]);
        let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
        assert!(outcome.ok, "{}", outcome.output);
        let calls = seen(&requests, "tools/call");
        assert_eq!(calls[1]["requestState"], "s-1");
        assert_eq!(calls[2].get("requestState"), None);
        assert_eq!(
            calls[2]["inputResponses"],
            json!({"second": {"action": "accept", "content": {"name": "Bo"}}})
        );
        manager.shutdown();
    }

    #[test]
    fn a_server_that_never_has_enough_is_given_up_on() {
        let (entry, requests) = spawn_server("ask", json!({"tools": {}}), Vec::new(), |_, _| {
            Answer::Result(wants(json!({"who": form("Again?")})))
        });
        let (manager, events) = started_hearing(entry);
        answering(events, vec![named("Ada"); MAX_ROUNDS]);
        let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
        assert!(!outcome.ok);
        assert_eq!(outcome.output, "the server kept asking for more input");
        assert_eq!(seen(&requests, "tools/call").len(), MAX_ROUNDS + 1);
        manager.shutdown();
    }

    #[test]
    fn a_run_with_nobody_there_answers_for_itself() {
        let (entry, requests) = asking(json!({"who": form("Who are you?")}));
        let (manager, mut events) = started_hearing(entry);
        manager.set_unattended();
        let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
        assert_eq!(
            seen(&requests, "tools/call")[1]["inputResponses"],
            json!({"who": {"action": "cancel"}})
        );
        assert_eq!(
            outcome.note.as_deref(),
            Some("Nobody was there to answer “Who are you?”")
        );
        assert_eq!(
            outcome.context_text(),
            "done\n\nThe server asked “Who are you?”, and nobody can answer in this run"
        );
        while let Ok(event) = events.try_recv() {
            assert!(!matches!(event, McpEvent::Question(_)), "{event:?}");
        }
        manager.shutdown();
    }

    /// Esc while the question is up: the call is over at once, and the modal
    /// with it.
    #[test]
    fn a_turn_given_up_takes_its_question_with_it() {
        let (entry, requests) = asking(json!({"who": form("Who are you?")}));
        let (manager, mut events) = started_hearing(entry);
        let cancel = CancelToken::new();
        let calling = {
            let (manager, cancel) = (manager.clone(), cancel.clone());
            std::thread::spawn(move || run(&manager, "mcp__ask__echo", &cancel))
        };
        let question = next_question(&mut events);
        cancel.cancel();
        let withdrawn = next_event(&mut events, |event| match event {
            McpEvent::Withdrawn(id) => Some(id),
            _ => None,
        });
        assert_eq!(withdrawn, question.id);
        let outcome = calling.join().unwrap();
        assert_eq!(outcome.output, "tool call cancelled");
        assert_eq!(seen(&requests, "tools/call").len(), 1);
        manager.shutdown();
    }

    /// The question is the user's to take their time over: no request is
    /// waiting on the server meanwhile, whatever a call may take.
    #[test]
    fn the_time_the_user_takes_is_not_the_calls() {
        let (entry, _) = asking(json!({"who": form("Who are you?")}));
        let (manager, mut events) = started_hearing(entry);
        manager.lock().tool_timeout = Duration::from_millis(1500);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, "mcp__ask__echo", &CancelToken::new()))
        };
        let question = next_question(&mut events);
        std::thread::sleep(Duration::from_millis(1700));
        question.answer(named("Ada"));
        let outcome = calling.join().unwrap();
        assert_eq!((outcome.ok, outcome.output.as_str()), (true, "done"));
        manager.shutdown();
    }

    /// However often it is made again, a call has its time once.
    #[test]
    fn a_server_that_only_wants_to_be_asked_again_runs_out_of_time() {
        let (entry, requests) = spawn_server("ask", json!({"tools": {}}), Vec::new(), |_, _| {
            Answer::Result(json!({"resultType": "input_required", "requestState": "busy"}))
        });
        let manager = started(entry);
        manager.lock().tool_timeout = REPEAT_PAUSE * 5 / 2;
        let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
        assert!(!outcome.ok);
        assert!(outcome.output.contains("timed out"), "{}", outcome.output);
        let calls = seen(&requests, "tools/call").len();
        assert!((1..=3).contains(&calls), "{calls} calls");
        manager.shutdown();
    }

    /// 2025-11-25's "go there first": an error naming the pages to visit.
    fn gated(opened: bool) -> (McpServerEntry, Requests) {
        gated_at("https://gate.test/in", opened)
    }

    /// The same, sending the user to `url`.
    fn gated_at(url: &str, opened: bool) -> (McpServerEntry, Requests) {
        let url = url.to_string();
        let calls = std::sync::atomic::AtomicUsize::new(0);
        spawn_server("gate", json!({"tools": {}}), Vec::new(), move |_, _| {
            let first = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
            if opened && !first {
                return Answer::Result(done("in"));
            }
            Answer::ErrorWith(
                -32042,
                json!({"elicitations": [{
                    "mode": "url",
                    "message": "Sign in first",
                    "elicitationId": "e-1",
                    "url": url
                }]}),
            )
        })
    }

    #[test]
    fn a_page_to_visit_first_is_asked_for_and_the_call_made_again() {
        let (entry, requests) = gated(true);
        let (manager, events) = started_hearing(entry);
        let asked = answering(events, vec![ElicitAnswer::Accept(None)]);
        let outcome = run(&manager, "mcp__gate__echo", &CancelToken::new());
        assert_eq!((outcome.ok, outcome.output.as_str()), (true, "in"));
        assert_eq!(asked.join().unwrap(), ["Sign in first"]);
        let calls = seen(&requests, "tools/call");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0], calls[1], "the same call, nothing added");
        manager.shutdown();
    }

    /// The server sees for itself when the user is done there, and may say so.
    #[test]
    fn a_page_to_visit_first_can_be_done_by_the_servers_word() {
        let (entry, _requests) = gated(true);
        let (manager, mut events) = started_hearing(entry);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, "mcp__gate__echo", &CancelToken::new()))
        };
        let question = next_question(&mut events);
        manager.ear("gate", 1).told(
            crate::mcp::ELICITATION_COMPLETE,
            &json!({"elicitationId": "e-1"}),
        );
        let page = next_event(&mut events, |event| match event {
            McpEvent::PageDone { page, .. } => Some(page),
            _ => None,
        });
        assert_eq!(page, "e-1");
        question.answer(ElicitAnswer::Accept(None));
        assert!(calling.join().unwrap().ok);
        manager.shutdown();
    }

    /// Once is enough: a server the visit didn't satisfy says so again, and
    /// that is the call's answer.
    #[test]
    fn a_page_that_opens_no_door_is_asked_for_once() {
        let (entry, requests) = gated(false);
        let (manager, events) = started_hearing(entry);
        answering(events, vec![ElicitAnswer::Accept(None)]);
        let outcome = run(&manager, "mcp__gate__echo", &CancelToken::new());
        assert!(!outcome.ok);
        assert!(
            outcome.output.contains("go there first"),
            "{}",
            outcome.output
        );
        assert_eq!(
            outcome.note.as_deref(),
            Some("User accepted “Sign in first”")
        );
        assert_eq!(seen(&requests, "tools/call").len(), 2);
        manager.shutdown();

        let (entry, requests) = gated(true);
        let (manager, events) = started_hearing(entry);
        answering(events, vec![ElicitAnswer::Decline]);
        let outcome = run(&manager, "mcp__gate__echo", &CancelToken::new());
        assert!(!outcome.ok);
        assert_eq!(
            outcome.note.as_deref(),
            Some("User declined “Sign in first”")
        );
        assert_eq!(seen(&requests, "tools/call").len(), 1);
        manager.shutdown();
    }

    #[test]
    fn a_long_question_is_noted_by_its_start() {
        let long = "word ".repeat(60);
        let (entry, _) = asking(json!({"who": form(&long)}));
        let (manager, events) = started_hearing(entry);
        answering(events, vec![named("Ada")]);
        let outcome = run(&manager, "mcp__ask__echo", &CancelToken::new());
        let note = outcome.note.unwrap_or_default();
        assert!(note.ends_with("word…”"), "{note}");
        assert!(note.chars().count() < MAX_ASKED_CHARS + 20, "{note}");
        manager.shutdown();
    }
}
