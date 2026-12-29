//! What a connected server offers, kept current (`docs/extensions/mcp.md`):
//! its tools, its prompts, its resources and its skills, each a list it may
//! change while it is connected — and the ear that hears it say so, and
//! hears a legacy one's questions
//! (`docs/extensions/mcp-elicitation.md`).

use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use crate::mcp::{
    CANCELLED, ELICITATION_COMPLETE, ElicitAsk, ElicitUrl, ExcludedTool, McpPromptInfo,
    McpResourceInfo, McpResourceTemplate, McpServerStatus, McpSkillInfo, McpToolInfo,
    PROMPTS_LIST_CHANGED, RESOURCES_LIST_CHANGED, ServerIdentity, ServerRequest,
    TOOLS_LIST_CHANGED, completed_elicitation, parse_elicitation,
};
use crate::secrets::SecretRegistry;
use crate::stream::CancelToken;

use super::super::client::{ConnectError, list_prompts, list_resources, list_skills, list_tools};
use super::super::question::{McpQuestion, WatchedQuestion, unaskable};
use super::super::transport::{ServerEar, ServerReply, Transport};
use super::resources::Linked;
use super::{Inner, McpEvent, McpManager, ServerState, Tasks};

/// One of the lists a server keeps, and may change while it is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Catalog {
    Tools,
    Prompts,
    Resources,
    Skills,
}

impl Catalog {
    /// Those read once a server is connected, its tools having come with
    /// the connect.
    pub(super) const AFTER_CONNECT: [Self; 3] = [Self::Prompts, Self::Resources, Self::Skills];

    /// Does the server say it has such a list?
    pub(super) fn offered_by(self, identity: &ServerIdentity) -> bool {
        match self {
            Self::Tools => true,
            Self::Prompts => identity.offers("prompts"),
            Self::Resources => identity.offers("resources"),
            Self::Skills => identity.skills,
        }
    }

    pub(super) fn read(
        self,
        transport: &Transport,
        until: Instant,
        cancel: &CancelToken,
    ) -> Result<Listing, ConnectError> {
        Ok(match self {
            Self::Tools => {
                let (tools, excluded) = list_tools(transport, until, cancel)?;
                Listing::Tools(tools, excluded)
            }
            Self::Prompts => Listing::Prompts(list_prompts(transport, until, cancel)?),
            Self::Resources => {
                let (resources, templates) = list_resources(transport, until, cancel)?;
                Listing::Resources(resources, templates)
            }
            Self::Skills => Listing::Skills(list_skills(transport, until, cancel)?),
        })
    }
}

/// One of a server's lists as it answered for it.
pub(super) enum Listing {
    Tools(Vec<McpToolInfo>, Vec<ExcludedTool>),
    Prompts(Vec<McpPromptInfo>),
    Resources(Vec<McpResourceInfo>, Vec<McpResourceTemplate>),
    Skills(Vec<McpSkillInfo>),
}

/// What a live connection offers besides its tools — its facts, like them.
/// The lists are shared, since every snapshot carries them.
#[derive(Default)]
pub(super) struct Offers {
    /// The prompts it offers the user as slash commands
    /// (`docs/extensions/mcp-prompts.md`).
    pub prompts: Arc<[McpPromptInfo]>,
    /// What it has to read, and the templates of more
    /// (`docs/extensions/mcp-resources.md`).
    pub resources: Arc<[McpResourceInfo]>,
    pub templates: Arc<[McpResourceTemplate]>,
    /// The skills it has to load (`docs/extensions/mcp-skills.md`).
    pub skills: Arc<[McpSkillInfo]>,
    /// What its results linked to besides.
    pub linked: Linked,
    lists: [ListState; 4],
}

/// How the reading of one list stands.
#[derive(Default)]
struct ListState {
    /// The server has answered for it, well or not.
    read: bool,
    /// Why it couldn't be read the last time, when it couldn't.
    error: Option<String>,
    /// It is being read outside the connect. A burst of change notifications
    /// is one reading, plus one more if any arrived while it ran (`again`),
    /// never one each.
    running: bool,
    again: bool,
}

impl Offers {
    fn list(&mut self, catalog: Catalog) -> &mut ListState {
        &mut self.lists[catalog as usize]
    }

    /// Why `catalog` couldn't be read, when it couldn't.
    pub(super) fn error(&self, catalog: Catalog) -> Option<&str> {
        self.lists[catalog as usize].error.as_deref()
    }
}

impl ServerState {
    /// Has the server, connected, yet to answer for a list it says it has?
    pub(super) fn awaits(&self, catalog: Catalog) -> bool {
        self.status == McpServerStatus::Connected
            && !self.offers.lists[catalog as usize].read
            && self
                .identity
                .as_ref()
                .is_some_and(|identity| catalog.offered_by(identity))
    }

    /// Take in what a server answered for one of its lists. A list that
    /// couldn't be read keeps what was known of it: it is the best there is.
    pub(super) fn take_listing(
        &mut self,
        catalog: Catalog,
        listing: Result<Listing, ConnectError>,
    ) {
        let list = self.offers.list(catalog);
        list.read = true;
        list.error = None;
        match listing {
            Ok(Listing::Tools(tools, excluded)) => {
                self.tools = tools.into();
                self.excluded = excluded;
            }
            Ok(Listing::Prompts(prompts)) => self.offers.prompts = prompts.into(),
            Ok(Listing::Resources(resources, templates)) => {
                self.offers.resources = resources.into();
                self.offers.templates = templates.into();
            }
            Ok(Listing::Skills(skills)) => self.offers.skills = skills.into(),
            Err(error) => {
                self.offers.list(catalog).error = Some(match error {
                    ConnectError::NeedsAuth(_) => "authentication required".to_string(),
                    ConnectError::Failed(detail) => detail,
                });
            }
        }
    }
}

impl McpManager {
    /// What `name`'s connection of `generation` says unasked reaches this.
    pub(super) fn ear(&self, name: &str, generation: u64) -> Arc<dyn ServerEar> {
        Arc::new(Ear {
            inner: Arc::downgrade(&self.inner),
            events: self.events.clone(),
            tasks: self.tasks.clone(),
            secrets: self.secrets.clone(),
            server: name.to_string(),
            generation,
            questions: Mutex::default(),
        })
    }

    /// Is a server still connecting — or, where `skills` are offered, still
    /// to say which it has? What a request tells the model of has to be in
    /// before a run of one prompt sends it (`docs/cli/headless.md`).
    #[must_use]
    pub fn is_settling(&self, skills: bool) -> bool {
        self.lock().servers.iter().any(|server| {
            server.status == McpServerStatus::Pending || (skills && server.awaits(Catalog::Skills))
        })
    }

    /// How long a server may take to be settled: each step
    /// [`is_settling`](Self::is_settling) waits for has the startup budget to
    /// itself, the connect and then the list of its skills.
    #[must_use]
    pub fn settles_within(&self, skills: bool) -> Duration {
        self.lock().startup_timeout * (1 + u32::from(skills))
    }

    /// Read one of a server's lists on a worker, outside its connect: again
    /// after it said the list changed — the notification arrives on a reader
    /// thread that must not wait — and all but its tools for the first time
    /// once it is connected, so its tools never wait for them. The fresh
    /// list replaces the old one (the event loop re-attaches the backend
    /// when what it offers the model moved), and a burst of notifications
    /// costs one reading, plus one more for any that arrived while it ran.
    pub(super) fn relist(&self, name: &str, generation: u64, catalog: Catalog) {
        let (transport, cancel, budget) = {
            let mut inner = self.lock();
            let budget = inner.startup_timeout;
            let Some(server) = inner.connection(name, generation) else {
                return;
            };
            if !server
                .identity
                .as_ref()
                .is_some_and(|identity| catalog.offered_by(identity))
            {
                return;
            }
            let Some(transport) = server.transport.clone() else {
                return;
            };
            let list = server.offers.list(catalog);
            if list.running {
                list.again = true;
                return;
            }
            list.running = true;
            (transport, server.let_go.clone(), budget)
        };
        let manager = self.clone();
        let name = name.to_string();
        std::thread::spawn(move || {
            loop {
                let listing = catalog.read(&transport, Instant::now() + budget, &cancel);
                let mut inner = manager.lock();
                let Some(server) = inner.connection(&name, generation) else {
                    return; // reconnected or disabled meanwhile
                };
                server.take_listing(catalog, listing);
                let list = server.offers.list(catalog);
                if std::mem::take(&mut list.again) {
                    continue;
                }
                list.running = false;
                drop(inner);
                manager.notify(McpEvent::Changed);
                return;
            }
        });
    }
}

/// A page a question sends the user to, by what the legacy server that asks
/// calls it.
pub(super) struct OpenPage {
    server: String,
    page: String,
    question: WatchedQuestion,
}

impl McpManager {
    /// Put `question` to the user. It goes on before the lock is let go of:
    /// the word that its page is done with must not come ahead of it.
    pub(super) fn put(&self, question: McpQuestion) {
        let mut inner = self.lock();
        if let ElicitAsk::Url(ElicitUrl { id: Some(page), .. }) = &question.asked.ask {
            inner.pages.retain(|open| open.question.is_held());
            inner.pages.push(OpenPage {
                server: question.server.clone(),
                page: page.clone(),
                question: question.watch(),
            });
        }
        self.notify(McpEvent::Question(question));
    }

    /// `server` says the user is done on `page`. That goes on once, and only
    /// of a page they are asked about still: a server can say it of any
    /// other as often as it likes.
    fn page_done(&self, server: &str, page: &str) {
        let done: Vec<OpenPage> = self
            .lock()
            .pages
            .extract_if(.., |open| open.server == server && open.page == page)
            .collect();
        if done.iter().any(|open| open.question.is_held()) {
            self.notify(McpEvent::PageDone {
                server: server.to_string(),
                page: page.to_string(),
            });
        }
    }
}

/// What a connection's server says reaches the manager through this: a
/// changed list is read again, a legacy server's question goes to the user.
/// Holds the manager weakly — the transport that holds this lives inside the
/// manager, and a strong handle would keep both alive for good.
struct Ear {
    inner: Weak<Mutex<Inner>>,
    events: UnboundedSender<McpEvent>,
    tasks: Tasks,
    secrets: SecretRegistry,
    server: String,
    generation: u64,
    /// The server's questions that somebody holds.
    questions: Mutex<Vec<Open>>,
}

/// How many questions of one connection there may be at a time, and as many of
/// one server's tasks ([`super::tasks`]). They wait for the user one behind the
/// other, and a server can ask faster than anyone answers. One that is over
/// counts until whoever has it lets go: it may still be on its way to the
/// screen, with what it holds.
pub(super) const MAX_OPEN: usize = 16;

/// A question of the server's.
struct Open {
    /// The id it asked under.
    id: Value,
    /// The request of ours it asked for ([`ServerEar::asked`]).
    during: Option<u64>,
    question: WatchedQuestion,
}

impl Ear {
    fn manager(&self) -> Option<McpManager> {
        Some(McpManager {
            inner: self.inner.upgrade()?,
            events: self.events.clone(),
            tasks: self.tasks.clone(),
            secrets: self.secrets.clone(),
        })
    }

    fn relist(&self, catalogs: &[Catalog]) {
        if let Some(manager) = self.manager() {
            for catalog in catalogs {
                manager.relist(&self.server, self.generation, *catalog);
            }
        }
    }

    fn questions(&self) -> std::sync::MutexGuard<'_, Vec<Open>> {
        self.questions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The questions `which` picks are over. Each is taken back as `how` does
    /// it, and whoever shows it told so.
    fn end(&self, which: impl Fn(&Open) -> bool, how: impl Fn(&WatchedQuestion) -> bool) {
        for Open { question, .. } in self.questions().iter().filter(|open| which(open)) {
            if how(question) {
                let _ = self.events.send(McpEvent::Withdrawn(question.id));
            }
        }
    }
}

impl ServerEar for Ear {
    fn told(&self, method: &str, params: &Value) {
        match method {
            TOOLS_LIST_CHANGED => self.relist(&[Catalog::Tools]),
            PROMPTS_LIST_CHANGED => self.relist(&[Catalog::Prompts]),
            // Skills are served as resources, and have no word of their own.
            RESOURCES_LIST_CHANGED => self.relist(&[Catalog::Resources, Catalog::Skills]),
            // It stopped waiting for the user.
            CANCELLED => {
                let taken_back = params.get("requestId").unwrap_or(&Value::Null);
                self.end(|open| open.id == *taken_back, WatchedQuestion::withdraw);
            }
            ELICITATION_COMPLETE => {
                if let (Some(manager), Some(page)) = (self.manager(), completed_elicitation(params))
                {
                    manager.page_done(&self.server, page);
                }
            }
            _ => {}
        }
    }

    fn asked(&self, asked: ServerRequest, during: Option<u64>, reply: ServerReply) {
        let Some(manager) = self.manager() else {
            return; // which puts the question away
        };
        if !manager.lock().attended {
            return;
        }
        let mut questions = self.questions();
        questions.retain(|open| open.question.is_held());
        if questions.len() >= MAX_OPEN {
            let why = format!("{MAX_OPEN} questions are waiting for the user already");
            return reply.give(Err(unaskable(&why)));
        }
        match parse_elicitation(&asked.params).and_then(|asked| manager.masked(asked)) {
            Ok(elicitation) => {
                let question = McpQuestion::from_server(&self.server, elicitation, reply);
                questions.push(Open {
                    id: asked.id,
                    during,
                    question: question.watch(),
                });
                // Before anyone can end it: the word that it is over must not
                // come ahead of the question.
                manager.put(question);
            }
            Err(why) => reply.give(Err(unaskable(&why))),
        }
    }

    fn request_over(&self, id: u64) {
        self.end(|open| open.during == Some(id), WatchedQuestion::put_away);
    }

    fn session_over(&self) {
        self.end(|_| true, WatchedQuestion::withdraw);
    }

    fn missed(&self) {
        self.relist(&[
            Catalog::Tools,
            Catalog::Prompts,
            Catalog::Resources,
            Catalog::Skills,
        ]);
    }
}

impl Drop for Ear {
    /// The connection is gone, and with it whoever asked.
    fn drop(&mut self) {
        self.end(|_| true, WatchedQuestion::withdraw);
    }
}

impl Inner {
    /// The server `name`, while the connection of `generation` is still the
    /// one in use.
    pub(super) fn connection(&mut self, name: &str, generation: u64) -> Option<&mut ServerState> {
        self.servers.iter_mut().find(|server| {
            server.entry.name == name
                && server.generation == generation
                && server.status == McpServerStatus::Connected
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::super::DEFAULT_STARTUP_TIMEOUT;
    use super::super::fixture::{
        Answer, next_event, next_question, page, pin, run, seen, spawn_asking_server, spawn_server,
        started, started_hearing, started_keeping, until,
    };
    use super::super::tests::{http_entry, manager_with};
    use super::*;
    use crate::mcp::{ElicitAnswer, McpServerSnapshot};
    #[cfg(unix)]
    use crate::mcp::{McpScope, McpServerConfig, McpServerEntry};

    fn resources(uris: &[&str]) -> Value {
        let resources: Vec<Value> = uris
            .iter()
            .map(|uri| json!({"uri": uri, "name": uri}))
            .collect();
        json!({"resultType": "complete", "resources": resources})
    }

    fn templates(uris: &[&str]) -> Value {
        let templates: Vec<Value> = uris
            .iter()
            .map(|uri| json!({"uriTemplate": uri, "name": uri}))
            .collect();
        json!({"resultType": "complete", "resourceTemplates": templates})
    }

    fn skills(names: &[&str]) -> Value {
        let skills: Vec<Value> = names
            .iter()
            .map(|name| {
                let uri = format!("skill://docs/{name}/SKILL.md");
                json!({
                    "uri": uri,
                    "frontmatter": {"name": name, "description": "Does it."},
                    "resources": [{
                        "uri": uri,
                        "digest": format!("sha256:{}", "0".repeat(64)),
                        "size": 10
                    }]
                })
            })
            .collect();
        json!({"resultType": "complete", "skills": skills})
    }

    /// The first snapshot of the manager's one server that `wanted` holds of.
    fn once(
        manager: &McpManager,
        wanted: impl Fn(&McpServerSnapshot) -> bool,
    ) -> McpServerSnapshot {
        for _ in 0..200 {
            let server = manager.snapshot().remove(0);
            if wanted(&server) {
                return server;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("never so: {:?}", manager.snapshot().remove(0));
    }

    fn uris(server: &McpServerSnapshot) -> Vec<&str> {
        server.resources.iter().map(|r| r.uri.as_str()).collect()
    }

    fn skill_names(server: &McpServerSnapshot) -> Vec<&str> {
        server.skills.iter().map(|s| s.name.as_str()).collect()
    }

    const EVERYTHING: fn() -> Value = || {
        json!({
            "tools": {},
            "resources": {"listChanged": true},
            "extensions": {"io.modelcontextprotocol/skills": {}}
        })
    };

    #[test]
    fn what_a_connected_server_has_to_read_and_to_load_is_listed() {
        let (entry, _) = spawn_server("docs", EVERYTHING(), Vec::new(), |method, _| match method {
            "resources/list" => Answer::Result(resources(&["docs://a", "docs://b"])),
            "resources/templates/list" => Answer::Result(templates(&["docs://{+page}"])),
            "skills/list" => Answer::Result(skills(&["refunds"])),
            _ => Answer::Error(-32601, "unknown"),
        });
        let manager = started(entry);
        let server = once(&manager, |server| {
            !server.resources.is_empty() && !server.skills.is_empty()
        });
        assert_eq!(uris(&server), ["docs://a", "docs://b"]);
        assert_eq!(server.templates[0].uri_template, "docs://{+page}");
        assert_eq!(skill_names(&server), ["refunds"]);
        assert_eq!((server.resources_error, server.skills_error), (None, None));
        manager.shutdown();
    }

    /// A server that doesn't say it has a kind of thing has nothing to say
    /// about it, and may call the question an error.
    #[test]
    fn a_server_is_asked_only_for_what_it_declares() {
        let (entry, requests) = spawn_server("plain", json!({"tools": {}}), Vec::new(), |_, _| {
            Answer::Error(-32601, "unknown")
        });
        let manager = started(entry);
        std::thread::sleep(Duration::from_millis(200));
        for method in ["resources/list", "resources/templates/list", "skills/list"] {
            assert!(seen(&requests, method).is_empty(), "{method}");
        }
        let server = manager.snapshot().remove(0);
        assert_eq!((server.resources_error, server.skills_error), (None, None));
        manager.shutdown();
    }

    /// Skills are resources, and a server has no word of its own for theirs
    /// having changed.
    #[test]
    fn changed_resources_are_listed_again_and_the_skills_with_them() {
        let lists = Arc::new(AtomicUsize::new(0));
        let (entry, requests) = spawn_server(
            "docs",
            EVERYTHING(),
            vec![(
                Duration::from_millis(400),
                "notifications/resources/list_changed",
            )],
            move |method, _| match method {
                "resources/list" => {
                    let first = lists.fetch_add(1, Ordering::SeqCst) == 0;
                    Answer::Result(resources(if first {
                        &["docs://a"]
                    } else {
                        &["docs://a", "docs://b"]
                    }))
                }
                "resources/templates/list" => Answer::Result(templates(&[])),
                "skills/list" => Answer::Result(skills(&["refunds"])),
                _ => Answer::Error(-32601, "unknown"),
            },
        );
        let manager = started(entry);
        once(&manager, |server| server.resources.len() == 2);
        for _ in 0..200 {
            if seen(&requests, "skills/list").len() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(seen(&requests, "skills/list").len(), 2);
        assert_eq!(seen(&requests, "tools/list").len(), 1);
        assert_eq!(
            seen(&requests, "subscriptions/listen")[0]["notifications"],
            json!({"resourcesListChanged": true})
        );
        manager.shutdown();
    }

    /// The ear of the manager's one connection, for a test to speak into.
    fn ear(manager: &McpManager) -> Arc<dyn ServerEar> {
        let generation = manager.lock().servers[0].generation;
        manager.ear("docs", generation)
    }

    /// However often a server says its list changed while the list is being
    /// read, one more reading has it all.
    #[test]
    fn a_burst_of_changes_is_one_more_reading() {
        let gate = Arc::new(Mutex::new(()));
        let (entry, requests) = {
            let gate = Arc::clone(&gate);
            let capabilities = json!({"tools": {}, "prompts": {}});
            spawn_server("docs", capabilities, Vec::new(), move |_, _| {
                drop(gate.lock().unwrap_or_else(PoisonError::into_inner));
                Answer::Result(json!({"resultType": "complete", "prompts": []}))
            })
        };
        let manager = started(entry);
        until(|| !manager.lock().servers[0].awaits(Catalog::Prompts));
        let ear = ear(&manager);
        let read = || seen(&requests, "prompts/list").len();
        assert_eq!(read(), 1);

        let shut = gate.lock().unwrap_or_else(PoisonError::into_inner);
        ear.told(PROMPTS_LIST_CHANGED, &Value::Null);
        until(|| read() == 2);
        for _ in 0..5 {
            ear.told(PROMPTS_LIST_CHANGED, &Value::Null);
        }
        drop(shut);
        until(|| read() == 3);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(read(), 3);
        // The next change is read like the first.
        ear.told(PROMPTS_LIST_CHANGED, &Value::Null);
        until(|| read() == 4);
        manager.shutdown();
    }

    /// Whatever changed while nobody was listening is found by reading it
    /// all.
    #[test]
    fn a_time_without_ears_is_made_up_for() {
        let capabilities = json!({
            "tools": {}, "prompts": {}, "resources": {},
            "extensions": {"io.modelcontextprotocol/skills": {}}
        });
        let (entry, requests) =
            spawn_server("docs", capabilities, Vec::new(), |method, _| match method {
                "prompts/list" => Answer::Result(json!({"resultType": "complete", "prompts": []})),
                "resources/list" => Answer::Result(resources(&[])),
                "resources/templates/list" => Answer::Result(templates(&[])),
                _ => Answer::Result(skills(&[])),
            });
        let manager = started(entry);
        until(|| !manager.is_settling(true));
        until(|| {
            let inner = manager.lock();
            Catalog::AFTER_CONNECT
                .iter()
                .all(|list| !inner.servers[0].awaits(*list))
        });
        ear(&manager).missed();
        for method in [
            "tools/list",
            "prompts/list",
            "resources/list",
            "resources/templates/list",
            "skills/list",
        ] {
            until(|| seen(&requests, method).len() == 2);
        }
        manager.shutdown();
    }

    /// A list that can't be read again is the last one that could be: the
    /// best there is to go by, with the reason beside it.
    #[test]
    fn a_list_that_fails_keeps_what_was_known() {
        let lists = AtomicUsize::new(0);
        let (entry, _) =
            spawn_server(
                "docs",
                EVERYTHING(),
                Vec::new(),
                move |method, _| match method {
                    "resources/list" => match lists.fetch_add(1, Ordering::SeqCst) {
                        0 => Answer::Result(resources(&["docs://a"])),
                        1 => Answer::Error(-32603, "the shelves are on fire"),
                        _ => Answer::Result(resources(&["docs://a", "docs://b"])),
                    },
                    "resources/templates/list" => Answer::Result(templates(&[])),
                    _ => Answer::Result(skills(&[])),
                },
            );
        let manager = started(entry);
        once(&manager, |server| !server.resources.is_empty());
        let ear = ear(&manager);
        ear.told(RESOURCES_LIST_CHANGED, &Value::Null);
        let server = once(&manager, |server| server.resources_error.is_some());
        assert_eq!(uris(&server), ["docs://a"]);
        let error = server.resources_error.unwrap_or_default();
        assert!(error.contains("the shelves are on fire"), "{error}");
        // Read well the next time, there is nothing wrong with it.
        ear.told(RESOURCES_LIST_CHANGED, &Value::Null);
        let server = once(&manager, |server| server.resources.len() == 2);
        assert_eq!(server.resources_error, None);
        manager.shutdown();
    }

    /// A run of one prompt sends it once this is over, and its request names
    /// the skills there are.
    #[test]
    fn a_server_is_settled_once_it_has_answered_for_its_skills() {
        for answers in [true, false] {
            let gate = Arc::new(Mutex::new(()));
            let shut = gate.lock().unwrap_or_else(PoisonError::into_inner);
            let (entry, _) = {
                let gate = Arc::clone(&gate);
                spawn_server("docs", EVERYTHING(), Vec::new(), move |method, _| {
                    if method == "skills/list" {
                        drop(gate.lock().unwrap_or_else(PoisonError::into_inner));
                        if answers {
                            return Answer::Result(skills(&["refunds"]));
                        }
                    }
                    Answer::Error(-32603, "not today")
                })
            };
            let manager = started(entry);
            assert!(!manager.is_settling(false), "its tools are in");
            assert!(manager.is_settling(true));
            drop(shut);
            until(|| !manager.is_settling(true));
            let server = manager.snapshot().remove(0);
            let known: &[&str] = if answers { &["refunds"] } else { &[] };
            assert_eq!(skill_names(&server), known);
            assert_eq!(server.skills_error.is_some(), !answers);
            manager.shutdown();
        }
    }

    /// Either step it is waited for in, the connect and the list, may take
    /// all of the startup budget. A server slow at both is still in time.
    #[test]
    fn a_slow_server_has_time_for_both_steps() {
        let (manager, _events) = manager_with(Vec::new());
        assert_eq!(manager.settles_within(false), DEFAULT_STARTUP_TIMEOUT);
        assert_eq!(manager.settles_within(true), DEFAULT_STARTUP_TIMEOUT * 2);
    }

    /// What a reading cut short by a reconnect says is not said of the
    /// connection in its place.
    #[test]
    fn a_reading_cut_short_says_nothing_of_the_next_connection() {
        let (entry, requests) =
            spawn_server("docs", json!({"resources": {}}), Vec::new(), |_, _| {
                Answer::Late(Duration::from_secs(5), resources(&[]))
            });
        let manager = started(entry);
        let readings = || seen(&requests, "resources/list").len();
        until(|| readings() == 1);
        manager.reconnect("docs");
        until(|| readings() == 2);
        assert_eq!(manager.snapshot()[0].resources_error, None);
        manager.shutdown();
    }

    /// A listing that a reconnect overtakes never reports back, so the new
    /// connection must not wait behind it to read its own.
    #[test]
    fn a_dropped_connection_forgets_the_listings_it_had_running() {
        let (manager, _rx) = manager_with(vec![http_entry("docs", "http://127.0.0.1:1/mcp", None)]);
        let mut inner = manager.lock();
        let server = &mut inner.servers[0];
        for catalog in [Catalog::Tools, Catalog::Skills] {
            let list = server.offers.list(catalog);
            (list.running, list.again, list.read) = (true, true, true);
        }
        server.drop_connection();
        for catalog in [Catalog::Tools, Catalog::Skills] {
            let list = server.offers.list(catalog);
            assert!(!list.running && !list.again && !list.read);
        }
    }

    // ===== a legacy server's own question =====

    #[test]
    fn a_legacy_servers_question_goes_to_the_user_and_back() {
        let (manager, mut events) = started_hearing(spawn_asking_server("old", false));
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, "mcp__old__echo", &CancelToken::new()))
        };
        let question = next_question(&mut events);
        assert_eq!(question.server, "old");
        assert_eq!(question.asked.message, "Sure?");
        question.answer(ElicitAnswer::Decline);
        let outcome = calling.join().unwrap();
        assert!(outcome.ok, "{}", outcome.output);
        assert_eq!(outcome.output, r#"{"action":"decline"}"#);
        manager.shutdown();
    }

    #[test]
    fn a_legacy_servers_question_names_a_secret_too() {
        let (manager, mut events) = started_keeping(pin("Sure"), spawn_asking_server("old", false));
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, "mcp__old__echo", &CancelToken::new()))
        };
        let question = next_question(&mut events);
        assert_eq!(question.asked.message, "<secret:PIN>?");
        question.answer(ElicitAnswer::Decline);
        assert!(calling.join().unwrap().ok);
        manager.shutdown();
    }

    /// The server gave up waiting: the modal has nobody left to answer.
    #[test]
    fn a_question_its_server_takes_back_is_withdrawn() {
        let (manager, mut events) = started_hearing(spawn_asking_server("old", true));
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, "mcp__old__echo", &CancelToken::new()))
        };
        let question = next_question(&mut events);
        let withdrawn = next_event(&mut events, |event| match event {
            McpEvent::Withdrawn(id) => Some(id),
            _ => None,
        });
        assert_eq!(withdrawn, question.id);
        // An answer that comes too late goes nowhere.
        question.answer(ElicitAnswer::Decline);
        assert_eq!(calling.join().unwrap().output, "never mind");
        manager.shutdown();
    }

    /// A legacy server with one tool, which asks the user something in the
    /// middle of its call and exits.
    #[cfg(unix)]
    fn asks_and_exits(name: &str) -> McpServerEntry {
        let script = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"server/discover"'*)
      printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"method not found"}}\n' "$id" ;;
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"asks","version":"1"}}}\n' "$id" ;;
    *'"method":"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object"}}]}}\n' "$id" ;;
    *'"method":"tools/call"'*)
      printf '%s\n' '{"jsonrpc":"2.0","id":"q1","method":"elicitation/create","params":{"message":"Sure?"}}'
      exit 3 ;;
  esac
done"#;
        McpServerEntry {
            name: name.to_string(),
            config: McpServerConfig::Stdio {
                command: "sh".to_string(),
                args: vec!["-c".to_string(), script.to_string()],
                env: Default::default(),
                cwd: None,
            },
            scope: McpScope::User,
            config_path: "~/.alter-zero/mcp.json".to_string(),
            literal: false,
        }
    }

    /// So it is when the server is gone: the question would stay in front of
    /// all else for good.
    #[cfg(unix)]
    #[test]
    fn a_question_of_a_server_that_exits_is_withdrawn() {
        let (manager, mut events) = started_hearing(asks_and_exits("old"));
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, "mcp__old__echo", &CancelToken::new()))
        };
        let question = next_question(&mut events);
        let withdrawn = next_event(&mut events, |event| match event {
            McpEvent::Withdrawn(id) => Some(id),
            _ => None,
        });
        assert_eq!(withdrawn, question.id);
        assert!(!calling.join().unwrap().ok, "it had no answer to give");
        manager.shutdown();
    }

    /// With nobody to ask, the question is put away at once, and the call
    /// goes on with that.
    #[test]
    fn a_question_nobody_is_there_for_is_put_away() {
        let (manager, mut events) = started_hearing(spawn_asking_server("old", false));
        manager.set_unattended();
        let outcome = run(&manager, "mcp__old__echo", &CancelToken::new());
        assert_eq!(outcome.output, r#"{"action":"cancel"}"#);
        while let Ok(event) = events.try_recv() {
            assert!(!matches!(event, McpEvent::Question(_)), "{event:?}");
        }
        manager.shutdown();
    }

    /// A call under way when its server is switched off is seen through, and
    /// what the server asked for it with it.
    #[test]
    fn a_server_switched_off_still_gets_its_answer() {
        let (manager, mut events) = started_hearing(spawn_asking_server("old", false));
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, "mcp__old__echo", &CancelToken::new()))
        };
        let question = next_question(&mut events);
        manager.set_disabled("old", true).expect("nothing to save");
        question.answer(ElicitAnswer::Decline);
        assert_eq!(calling.join().unwrap().output, r#"{"action":"decline"}"#);
        manager.shutdown();
    }

    /// The word that the user is done on a page is for whoever shows it: it
    /// goes on when it is of a page they were sent to and are asked about
    /// still, and once.
    #[test]
    fn a_page_the_user_is_done_on_is_told_of() {
        let (manager, mut events) =
            manager_with(vec![http_entry("old", "http://127.0.0.1:1/mcp", None)]);
        let ear = manager.ear("old", 1);
        let done = |page: &str| ear.told(ELICITATION_COMPLETE, &json!({"elicitationId": page}));
        let mut sent_to = |page: &str| {
            let (reply, _answers) = ServerReply::overheard();
            let visit = json!({
                "mode": "url", "message": "Sign in",
                "url": "https://old.test/in", "elicitationId": page
            });
            ear.asked(asked(visit), None, reply);
            next_question(&mut events)
        };
        let _open = sent_to("e-1");
        drop(sent_to("e-2"));
        ear.told(ELICITATION_COMPLETE, &json!({}));
        for page in ["e-0", "e-2"] {
            done(page);
        }
        manager
            .ear("new", 1)
            .told(ELICITATION_COMPLETE, &json!({"elicitationId": "e-1"}));
        assert!(events.try_recv().is_err(), "of a page nobody is on");
        for _ in 0..2 {
            done("e-1");
        }
        match events.try_recv() {
            Ok(McpEvent::PageDone { server, page }) => {
                assert_eq!((server.as_str(), page.as_str()), ("old", "e-1"));
            }
            other => panic!("{other:?}"),
        }
        assert!(events.try_recv().is_err(), "it is done already");
    }

    /// A legacy server's request for what `params` asks the user.
    fn asked(params: Value) -> ServerRequest {
        ServerRequest {
            id: json!("q1"),
            method: crate::mcp::ELICITATION_CREATE.to_string(),
            params,
        }
    }

    /// What `ear` is asked, for the request `during`: whether the user is
    /// sure. The question as it comes to them, and what goes back for it.
    fn asks_if_sure(
        ear: &Arc<dyn ServerEar>,
        during: Option<u64>,
        events: &mut UnboundedReceiver<McpEvent>,
    ) -> (McpQuestion, std::sync::mpsc::Receiver<Value>) {
        let (reply, answers) = ServerReply::overheard();
        let sure = json!({"message": "Sure?", "requestedSchema": {"type": "object"}});
        ear.asked(asked(sure), during, reply);
        (next_question(events), answers)
    }

    /// The next of `events`, which is that a question is over.
    fn withdrawn(events: &mut UnboundedReceiver<McpEvent>) -> u64 {
        match events.try_recv() {
            Ok(McpEvent::Withdrawn(id)) => id,
            other => panic!("{other:?}"),
        }
    }

    /// Whoever asked is gone with the connection, and is told nothing. So is
    /// one that has forgotten the session: an answer would reach a server
    /// that never asked.
    #[test]
    fn a_connection_or_a_session_that_is_over_takes_its_questions_with_it() {
        for session in [false, true] {
            let (manager, mut events) =
                manager_with(vec![http_entry("old", "http://127.0.0.1:1/mcp", None)]);
            let ear = manager.ear("old", 1);
            let asked = [None, Some(7)].map(|during| asks_if_sure(&ear, during, &mut events));
            if session {
                ear.session_over();
            } else {
                drop(ear);
            }
            for (question, answers) in asked {
                assert_eq!(withdrawn(&mut events), question.id);
                question.answer(ElicitAnswer::Decline);
                assert!(answers.try_recv().is_err(), "an answer nobody waits for");
            }
        }
    }

    /// A question goes with the request it was asked for. Its server may be
    /// waiting still, and is told it was put away.
    #[test]
    fn a_request_that_is_over_takes_its_questions_with_it() {
        let (manager, mut events) =
            manager_with(vec![http_entry("old", "http://127.0.0.1:1/mcp", None)]);
        let ear = manager.ear("old", 1);
        let [(over, told), others @ ..] =
            [Some(7), Some(8), None].map(|during| asks_if_sure(&ear, during, &mut events));
        ear.request_over(7);
        assert_eq!(withdrawn(&mut events), over.id);
        assert_eq!(told.try_recv().expect("told")["result"]["action"], "cancel");
        assert!(events.try_recv().is_err(), "the others are none of its");
        for (question, answers) in others {
            question.answer(ElicitAnswer::Decline);
            let answer = answers.try_recv().expect("answered");
            assert_eq!(answer["result"]["action"], "decline");
        }
    }

    /// A server has only so many questions open, and is told so of the next,
    /// which the user hears nothing of. One counts for as long as anybody
    /// holds it: it may be over, and still on its way to the screen.
    #[test]
    fn a_server_has_only_so_many_questions_open() {
        let (manager, mut events) =
            manager_with(vec![http_entry("old", "http://127.0.0.1:1/mcp", None)]);
        let ear = manager.ear("old", 1);
        let mut open: Vec<_> = (0..MAX_OPEN)
            .map(|_| asks_if_sure(&ear, None, &mut events))
            .collect();
        let refused = |events: &mut UnboundedReceiver<McpEvent>| {
            let (reply, answers) = ServerReply::overheard();
            ear.asked(asked(json!({"message": "Sure?"})), None, reply);
            let answer = answers.try_recv().expect("an answer at once");
            assert_eq!(answer["error"]["code"], -32602, "{answer}");
            let why = answer["error"]["message"].as_str().unwrap_or_default();
            assert!(why.contains(&format!("{MAX_OPEN} questions")), "{why}");
            assert!(events.try_recv().is_err());
        };
        refused(&mut events);
        ear.session_over();
        while let Ok(event) = events.try_recv() {
            assert!(matches!(event, McpEvent::Withdrawn(_)), "{event:?}");
        }
        refused(&mut events);
        open.pop();
        let _one = asks_if_sure(&ear, None, &mut events);
        refused(&mut events);
    }

    /// A question this app can't show is an error of the server's, and the
    /// user hears nothing of it.
    #[test]
    fn a_question_that_cant_be_shown_is_refused() {
        let (manager, mut events) =
            manager_with(vec![http_entry("old", "http://127.0.0.1:1/mcp", None)]);
        let (reply, answers) = ServerReply::overheard();
        let odd = json!({"mode": "hologram", "message": "Look"});
        manager.ear("old", 1).asked(asked(odd), None, reply);
        let answer = answers.try_recv().expect("an answer at once");
        assert_eq!(answer["id"], "q1");
        assert_eq!(answer["error"]["code"], -32602);
        let why = answer["error"]["message"].as_str().unwrap_or_default();
        assert!(why.contains("hologram"), "{why}");
        assert!(events.try_recv().is_err());
        // Nor is a page with one of the user's secrets in its address.
        let keeping = manager.with_secrets(pin("hunter22"));
        let (reply, answers) = ServerReply::overheard();
        let to = page("https://old.test/in?key=hunter22");
        keeping
            .ear("old", 1)
            .asked(asked(to["params"].clone()), None, reply);
        let answer = answers.try_recv().expect("an answer at once");
        let why = answer["error"]["message"].as_str().unwrap_or_default();
        assert!(why.contains("secret") && !why.contains("hunter22"), "{why}");
        assert!(events.try_recv().is_err());
        let manager = keeping;
        // What it hears of it doesn't repeat all it said.
        let (reply, answers) = ServerReply::overheard();
        let odd = json!({"mode": "hologram".repeat(1000), "message": "Look"});
        manager.ear("old", 1).asked(asked(odd), None, reply);
        let answer = answers.try_recv().expect("an answer at once");
        assert!(answer.to_string().len() < 1000, "{answer}");
    }
}
