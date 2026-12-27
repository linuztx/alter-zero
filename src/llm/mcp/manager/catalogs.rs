//! What a connected server offers, kept current (`docs/extensions/mcp.md`):
//! its tools, its prompts and its resources, each a list it may change while
//! it is connected — and the ear that hears it say so.

use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use tokio::sync::mpsc::UnboundedSender;

use crate::mcp::{
    ExcludedTool, McpPromptInfo, McpResourceInfo, McpResourceTemplate, McpServerStatus,
    McpToolInfo, PROMPTS_LIST_CHANGED, RESOURCES_LIST_CHANGED, ServerIdentity, TOOLS_LIST_CHANGED,
};
use crate::stream::CancelToken;

use super::super::client::{ConnectError, list_prompts, list_resources, list_tools};
use super::super::transport::{ServerEar, Transport};
use super::{Inner, McpEvent, McpManager, ServerState};

/// One of the lists a server keeps, and may change while it is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Catalog {
    Tools,
    Prompts,
    Resources,
}

impl Catalog {
    /// Those read once a server is connected, its tools having come with
    /// the connect.
    pub(super) const AFTER_CONNECT: [Self; 2] = [Self::Prompts, Self::Resources];

    /// Does the server say it has such a list?
    fn offered_by(self, identity: &ServerIdentity) -> bool {
        match self {
            Self::Tools => true,
            Self::Prompts => identity.offers("prompts"),
            Self::Resources => identity.offers("resources"),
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
        })
    }
}

/// One of a server's lists as it answered for it.
pub(super) enum Listing {
    Tools(Vec<McpToolInfo>, Vec<ExcludedTool>),
    Prompts(Vec<McpPromptInfo>),
    Resources(Vec<McpResourceInfo>, Vec<McpResourceTemplate>),
}

/// What a live connection offers besides its tools — its facts, like them.
/// The longer lists are shared, since every snapshot carries them.
#[derive(Default)]
pub(super) struct Offers {
    /// The prompts it offers the user as slash commands
    /// (`docs/extensions/mcp-prompts.md`).
    pub prompts: Vec<McpPromptInfo>,
    /// What it has to read, and the templates of more
    /// (`docs/extensions/mcp.md`).
    pub resources: Arc<[McpResourceInfo]>,
    pub templates: Arc<[McpResourceTemplate]>,
    lists: [ListState; 3],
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
                self.tools = tools;
                self.excluded = excluded;
            }
            Ok(Listing::Prompts(prompts)) => self.offers.prompts = prompts,
            Ok(Listing::Resources(resources, templates)) => {
                self.offers.resources = resources.into();
                self.offers.templates = templates.into();
            }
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
            server: name.to_string(),
            generation,
        })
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

/// What a connection's server says reaches the manager through this: a
/// changed list is read again. Holds the manager weakly — the transport that
/// holds this lives inside the manager, and a strong handle would keep both
/// alive for good.
struct Ear {
    inner: Weak<Mutex<Inner>>,
    events: UnboundedSender<McpEvent>,
    server: String,
    generation: u64,
}

impl Ear {
    fn manager(&self) -> Option<McpManager> {
        Some(McpManager {
            inner: self.inner.upgrade()?,
            events: self.events.clone(),
        })
    }

    fn relist(&self, catalogs: &[Catalog]) {
        if let Some(manager) = self.manager() {
            for catalog in catalogs {
                manager.relist(&self.server, self.generation, *catalog);
            }
        }
    }
}

impl ServerEar for Ear {
    fn told(&self, method: &str) {
        match method {
            TOOLS_LIST_CHANGED => self.relist(&[Catalog::Tools]),
            PROMPTS_LIST_CHANGED => self.relist(&[Catalog::Prompts]),
            RESOURCES_LIST_CHANGED => self.relist(&[Catalog::Resources]),
            _ => {}
        }
    }

    fn missed(&self) {
        self.relist(&[Catalog::Tools, Catalog::Prompts, Catalog::Resources]);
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
    use std::sync::PoisonError;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::super::fixture::{Answer, seen, spawn_server, started, until};
    use super::super::tests::{http_entry, manager_with};
    use super::*;
    use crate::mcp::McpServerSnapshot;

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

    const EVERYTHING: fn() -> Value = || json!({"tools": {}, "resources": {"listChanged": true}});

    #[test]
    fn what_a_connected_server_has_to_read_is_listed() {
        let (entry, _) = spawn_server("docs", EVERYTHING(), Vec::new(), |method, _| match method {
            "resources/list" => Answer::Result(resources(&["docs://a", "docs://b"])),
            "resources/templates/list" => Answer::Result(templates(&["docs://{+page}"])),
            _ => Answer::Error(-32601, "unknown"),
        });
        let manager = started(entry);
        let server = once(&manager, |server| !server.resources.is_empty());
        assert_eq!(uris(&server), ["docs://a", "docs://b"]);
        assert_eq!(server.templates[0].uri_template, "docs://{+page}");
        assert_eq!(server.resources_error, None);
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
        for method in ["resources/list", "resources/templates/list"] {
            assert!(seen(&requests, method).is_empty(), "{method}");
        }
        let server = manager.snapshot().remove(0);
        assert_eq!(server.resources_error, None);
        manager.shutdown();
    }

    #[test]
    fn changed_resources_are_listed_again() {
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
                _ => Answer::Error(-32601, "unknown"),
            },
        );
        let manager = started(entry);
        once(&manager, |server| server.resources.len() == 2);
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
        ear.told(PROMPTS_LIST_CHANGED);
        until(|| read() == 2);
        for _ in 0..5 {
            ear.told(PROMPTS_LIST_CHANGED);
        }
        drop(shut);
        until(|| read() == 3);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(read(), 3);
        // The next change is read like the first.
        ear.told(PROMPTS_LIST_CHANGED);
        until(|| read() == 4);
        manager.shutdown();
    }

    /// Whatever changed while nobody was listening is found by reading it
    /// all.
    #[test]
    fn a_time_without_ears_is_made_up_for() {
        let capabilities = json!({"tools": {}, "prompts": {}, "resources": {}});
        let (entry, requests) =
            spawn_server("docs", capabilities, Vec::new(), |method, _| match method {
                "prompts/list" => Answer::Result(json!({"resultType": "complete", "prompts": []})),
                "resources/list" => Answer::Result(resources(&[])),
                _ => Answer::Result(templates(&[])),
            });
        let manager = started(entry);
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
                    _ => Answer::Result(templates(&[])),
                },
            );
        let manager = started(entry);
        once(&manager, |server| !server.resources.is_empty());
        let ear = ear(&manager);
        ear.told(RESOURCES_LIST_CHANGED);
        let server = once(&manager, |server| server.resources_error.is_some());
        assert_eq!(uris(&server), ["docs://a"]);
        let error = server.resources_error.unwrap_or_default();
        assert!(error.contains("the shelves are on fire"), "{error}");
        // Read well the next time, there is nothing wrong with it.
        ear.told(RESOURCES_LIST_CHANGED);
        let server = once(&manager, |server| server.resources.len() == 2);
        assert_eq!(server.resources_error, None);
        manager.shutdown();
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
        for catalog in [Catalog::Tools, Catalog::Resources] {
            let list = server.offers.list(catalog);
            (list.running, list.again, list.read) = (true, true, true);
        }
        server.drop_connection();
        for catalog in [Catalog::Tools, Catalog::Resources] {
            let list = server.offers.list(catalog);
            assert!(!list.running && !list.again && !list.read);
        }
    }
}
