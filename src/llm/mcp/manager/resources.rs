//! The tools the model reads the servers' resources with
//! (`docs/extensions/mcp-resources.md`): `listmcpresources` says what there
//! is, `readmcpresource` reads one of them, or says what a directory holds.
//! Offered while a connected server says it has any.

use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::llm::tools::{
    TOOL_OUTPUT_MAX_BYTES, ToolCallRequest, ToolOutcome, function_spec, parse_args, truncate_output,
};
use crate::mcp::{
    DIRECTORY_MIME_TYPE, DirectoryList, McpServerStatus, ResourceContent, ResourceMention,
    ResourceShelf, parse_read_result, parse_resources_page, pretty_args, read_params,
    resource_list, resource_read_name, result_type_problem, skill_lookup_name, writes_uri,
};
use crate::permission::{PermissionKind, PermissionRequest};
use crate::stream::CancelToken;

use super::super::client::{ConnectError, MAX_CURSOR_BYTES};
use super::super::transport::TransportError;
use super::skills::Reading;
use super::{Asker, Catalog, McpCaller, McpEvent, McpManager, ServerState, Unanswered};

/// The tool that lists what the servers have to read.
pub const LIST_RESOURCES_TOOL: &str = "listmcpresources";
/// Its name on the screen.
pub const LIST_RESOURCES_DISPLAY: &str = "ListMcpResources";
/// The tool that reads one.
pub const READ_RESOURCE_TOOL: &str = "readmcpresource";
/// Its name on the screen.
pub const READ_RESOURCE_DISPLAY: &str = "ReadMcpResource";

/// The most pages one directory is read in.
const MAX_DIRECTORY_PAGES: usize = 20;

/// Is `name` one of the two?
#[must_use]
pub fn is_resource_tool(name: &str) -> bool {
    matches!(name, LIST_RESOURCES_TOOL | READ_RESOURCE_TOOL)
}

/// The two tools as the model is offered them.
pub(crate) fn resource_specs() -> [Value; 2] {
    [
        function_spec(
            LIST_RESOURCES_TOOL,
            "List the resources of the connected MCP servers: files, records and other data to \
             read with readmcpresource.",
            json!({
                "type": "object",
                "properties": {
                    "server": {
                        "type": "string",
                        "description": "Only this server's."
                    },
                    "query": {
                        "type": "string",
                        "description": "Only those with this text in their URI, name or description."
                    }
                },
                "additionalProperties": false
            }),
        ),
        function_spec(
            READ_RESOURCE_TOOL,
            "Read a resource of an MCP server, or list what one that is a directory holds.",
            json!({
                "type": "object",
                "properties": {
                    "server": {
                        "type": "string",
                        "description": "The server's name."
                    },
                    "uri": {
                        "type": "string",
                        "description": "The resource's URI, listed or made from a template. `@server:uri` in a message names one."
                    }
                },
                "required": ["server", "uri"],
                "additionalProperties": false
            }),
        ),
    ]
}

#[derive(Deserialize)]
struct ListArgs {
    #[serde(default)]
    server: Option<String>,
    #[serde(default)]
    query: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ReadArgs {
    pub server: String,
    pub uri: String,
}

/// What a read came back with.
enum Read {
    Contents(Value),
    Directory(DirectoryList),
}

/// What was read, as the call's result.
pub(super) fn read_outcome(content: ResourceContent) -> ToolOutcome {
    let outcome = listing_outcome(content.text);
    match content.image {
        Some(image) => outcome.with_image(image),
        None => outcome,
    }
}

/// What the user is told of something its server hasn't listed.
const UNLISTED_RESOURCE: &str = "The server hasn't listed this resource.";
const UNLISTED_SKILL: &str = "The server hasn't listed this skill.";

/// What the user is asked before a call goes on to a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToApprove {
    pub request: PermissionRequest,
    /// The address it is about, when the reason is that no list has it.
    pub(super) unlisted: Option<Unlisted>,
}

/// An address the model wrote, or filled a template in for, that its server
/// never named: sending it tells the server what the model put in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Unlisted {
    server: String,
    uri: String,
    /// The list it would be in.
    list: Catalog,
}

/// What the user is asked before `uri`, which `server` never named, goes to
/// it. That is asked about as a call to a tool of the server's would be, so
/// that the mode and a "don't ask again" answer it the same way.
fn unlisted(server: &str, uri: &str, list: Catalog, caller: &McpCaller<'_>) -> ToApprove {
    let (name, said) = match list {
        Catalog::Skills => (skill_lookup_name(server), UNLISTED_SKILL),
        _ => (resource_read_name(server), UNLISTED_RESOURCE),
    };
    ToApprove {
        request: PermissionRequest {
            id: String::new(),
            kind: PermissionKind::Mcp,
            target: name,
            body: pretty_args(&json!({"uri": uri}).to_string()),
            detail: Some(said.to_string()),
            agent: caller.agent.map(str::to_string),
            agent_id: None,
            why_asked: None,
            skill: None,
        },
        unlisted: Some(Unlisted {
            server: server.to_string(),
            uri: uri.to_string(),
            list,
        }),
    }
}

/// The most links a connection keeps, and the longest of them.
const MAX_LINKED: usize = 512;
const MAX_LINKED_URI_BYTES: usize = 2048;

/// The resources a server linked to in its results, the newest last. Its own
/// word on what it has, like its list, and gone with the connection like it.
#[derive(Default)]
pub(super) struct Linked(VecDeque<String>);

impl Linked {
    pub(super) fn note(&mut self, uris: Vec<String>) {
        for uri in uris {
            if uri.len() > MAX_LINKED_URI_BYTES {
                continue;
            }
            self.0.retain(|known| *known != uri);
            if self.0.len() == MAX_LINKED {
                self.0.pop_front();
            }
            self.0.push_back(uri);
        }
    }

    fn has(&self, uri: &str) -> bool {
        self.0.iter().any(|known| known == uri)
    }
}

/// Text as a call's result, cut at the tools' cap.
fn listing_outcome(text: String) -> ToolOutcome {
    let (text, truncated) = truncate_output(text, TOOL_OUTPUT_MAX_BYTES);
    ToolOutcome::ok(text).with_truncated(truncated)
}

impl ServerState {
    /// Does it say it has something to read? By its own word, not by its
    /// list: a server may keep no list of what it serves, and a turn's tools
    /// are settled before a list is in. One with skills serves their files
    /// the same way.
    pub(super) fn has_resources(&self) -> bool {
        self.status == McpServerStatus::Connected
            && self
                .identity
                .as_ref()
                .is_some_and(|identity| identity.offers("resources") || identity.skills)
    }

    /// Is its list of resources, or the one of its skills, as old as the last
    /// reading of it? One whose server says when it changes is kept current.
    /// Of any other, what is there by now may be what a tool has just made.
    fn list_is_dated(&self, list: Catalog) -> bool {
        self.identity
            .as_ref()
            .is_some_and(|identity| list.offered_by(identity) && !identity.resources_list_changed)
    }

    /// Has the server named `uri`: in its list, as a skill in its list or a
    /// file or directory of one, in a result, or in its instructions?
    fn has_named(&self, uri: &str) -> bool {
        let offers = &self.offers;
        let instructions = self
            .identity
            .as_ref()
            .and_then(|identity| identity.instructions.as_deref());
        offers.resources.iter().any(|resource| resource.uri == uri)
            || offers.skills.iter().any(|skill| skill.names(uri))
            || offers.linked.has(uri)
            || instructions.is_some_and(|text| writes_uri(text, uri))
    }
}

impl McpManager {
    /// Has any connected server something to read?
    #[must_use]
    pub fn has_resources(&self) -> bool {
        self.lock().servers.iter().any(ServerState::has_resources)
    }

    /// The resources a message can name behind an `@`, in the servers' order
    /// and each server's own, without the user's secrets.
    #[must_use]
    pub fn resource_mentions(&self) -> Vec<ResourceMention> {
        self.lock()
            .servers
            .iter()
            .filter(|server| server.has_resources())
            .flat_map(|server| {
                let resources = server.offers.resources.iter();
                resources.map(|resource| {
                    let mention = ResourceMention::new(&server.entry.name, resource);
                    ResourceMention {
                        label: self.secrets.redact(&mention.label),
                        target: self.secrets.redact(&mention.target),
                    }
                })
            })
            .collect()
    }

    /// The two tools, where there is something to read with them.
    pub(super) fn resource_specs(&self) -> Vec<Value> {
        if self.has_resources() {
            resource_specs().into()
        } else {
            Vec::new()
        }
    }

    /// Run a call to one of this module's tools. Every failure is a
    /// recoverable red outcome.
    pub(super) fn run_resource_tool(
        &self,
        call: &ToolCallRequest,
        caller: &McpCaller<'_>,
    ) -> ToolOutcome {
        if call.name == LIST_RESOURCES_TOOL {
            match parse_args::<ListArgs>(&call.arguments) {
                Ok(args) => self.list_resources(&args, caller.cancel),
                Err(problem) => ToolOutcome::error(problem),
            }
        } else {
            match parse_args::<ReadArgs>(&call.arguments) {
                Ok(args) => self.read_resource(args.server.trim(), args.uri.trim(), caller),
                Err(problem) => ToolOutcome::error(problem),
            }
        }
    }

    /// The configured server the model means by `name`, by the name it is
    /// configured under, or why there is nothing to read from it.
    fn server_to_read(&self, name: &str) -> Result<String, String> {
        self.server_having("resources", name, ServerState::has_resources)
    }

    /// The configured server the model means by `name`, by the name it is
    /// configured under; or, when it isn't one or hasn't `what` the call is
    /// for, the word on it and the servers that have.
    pub(super) fn server_having(
        &self,
        what: &str,
        name: &str,
        has: fn(&ServerState) -> bool,
    ) -> Result<String, String> {
        let inner = self.lock();
        let named = |same: fn(&str, &str) -> bool| {
            inner
                .servers
                .iter()
                .find(|server| same(&server.entry.name, name))
        };
        let having = || {
            let names: Vec<&str> = inner
                .servers
                .iter()
                .filter(|server| has(server))
                .map(|server| server.entry.name.as_str())
                .collect();
            if names.is_empty() {
                "no connected server has any".to_string()
            } else {
                format!("those that have any: {}", names.join(", "))
            }
        };
        let Some(server) = named(str::eq).or_else(|| named(str::eq_ignore_ascii_case)) else {
            return Err(format!("no MCP server is named {name:?} — {}", having()));
        };
        if server.status == McpServerStatus::Connected && !has(server) {
            return Err(format!(
                "the {} MCP server has no {what} — {}",
                server.entry.name,
                having()
            ));
        }
        Ok(server.entry.name.clone())
    }

    fn list_resources(&self, args: &ListArgs, cancel: &CancelToken) -> ToolOutcome {
        let only = match args.server.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(name) => match self.server_to_read(name) {
                Ok(name) => Some(name),
                Err(problem) => return ToolOutcome::error(problem),
            },
        };
        let asked = |server: &ServerState| {
            server.has_resources() && only.as_ref().is_none_or(|name| *name == server.entry.name)
        };
        let stale: Vec<String> = self
            .lock()
            .servers
            .iter()
            .filter(|server| asked(server) && server.list_is_dated(Catalog::Resources))
            .map(|server| server.entry.name.clone())
            .collect();
        std::thread::scope(|scope| {
            for name in &stale {
                scope.spawn(move || self.reread(name, Catalog::Resources, cancel));
            }
        });
        if cancel.is_cancelled() {
            return ToolOutcome::error(Unanswered::Cancelled.for_model("", ""));
        }
        let inner = self.lock();
        let shelves: Vec<ResourceShelf<'_>> = inner
            .servers
            .iter()
            .filter(|server| asked(server))
            .map(|server| ResourceShelf {
                server: &server.entry.name,
                resources: &server.offers.resources,
                templates: &server.offers.templates,
                problem: server.offers.error(Catalog::Resources),
            })
            .collect();
        if let Some(name) = only.filter(|_| shelves.is_empty()) {
            return ToolOutcome::error(Unanswered::NotConnected.for_model(&name, ""));
        }
        ToolOutcome::ok(resource_list(
            &shelves,
            args.query.as_deref(),
            TOOL_OUTPUT_MAX_BYTES - 200,
        ))
    }

    /// Read `name`'s `list` again and wait for it, the way a call is made: a
    /// grant that lapsed since is renewed.
    fn reread(&self, name: &str, list: Catalog, cancel: &CancelToken) {
        let Ok(route) = self.route(name) else {
            return;
        };
        let budget = self.lock().startup_timeout;
        let mut read = None;
        let answered = self.send(&route, cancel, &mut |transport| match list.read(
            transport,
            Instant::now() + budget,
            cancel,
        ) {
            Ok(listing) => {
                read = Some(listing);
                Ok(Value::Null)
            }
            Err(ConnectError::NeedsAuth(challenge)) => Err(TransportError::NeedsAuth(challenge)),
            Err(ConnectError::Failed(detail)) => Err(TransportError::Failed(detail)),
        });
        let listing = match answered {
            Err(Unanswered::Cancelled) => return,
            Err(unanswered) => Err(ConnectError::Failed(unanswered.for_user(name))),
            Ok(_) => match read {
                Some(listing) => Ok(listing),
                None => return,
            },
        };
        if let Some(server) = self.lock().connection(name, route.generation) {
            server.take_listing(list, listing);
        }
        self.notify(McpEvent::Changed);
    }

    /// Has the server named what `asked` is about after all? Its list is read
    /// again first where it may lack what is there by now: the server doesn't
    /// say when it changes, or it isn't in, or couldn't be had.
    #[must_use]
    pub(crate) fn lists_by_now(&self, asked: &ToApprove, cancel: &CancelToken) -> bool {
        let Some(Unlisted { server, uri, list }) = &asked.unlisted else {
            return false;
        };
        let may_lack = |state: &ServerState| {
            state.list_is_dated(*list) || state.awaits(*list) || state.offers.error(*list).is_some()
        };
        if self.in_server(server, may_lack) != Some(true) {
            return false;
        }
        self.reread(server, *list, cancel);
        self.in_server(server, |state| state.has_named(uri)) == Some(true)
    }

    /// What the user is asked before `uri` goes to `server`: nothing when the
    /// server named it itself.
    ///
    /// # Errors
    /// For the model, why the server is gone. What it named is gone with it,
    /// and it may be back by the time the address would go out.
    pub(super) fn unless_named(
        &self,
        server: &str,
        uri: &str,
        list: Catalog,
        caller: &McpCaller<'_>,
    ) -> Result<Option<ToApprove>, String> {
        let Some(is_named) = self.in_server(server, |state| state.has_named(uri)) else {
            let gone = self.route(server).err().unwrap_or(Unanswered::NotConnected);
            return Err(gone.for_model(server, ""));
        };
        Ok((!is_named).then(|| unlisted(server, uri, list, caller)))
    }

    /// Does `what` hold of the connected server `name`? `None` for one that
    /// is gone.
    fn in_server(&self, name: &str, what: impl Fn(&ServerState) -> bool) -> Option<bool> {
        let inner = self.lock();
        let mut servers = inner.servers.iter();
        servers
            .find(|state| state.entry.name == name && state.has_resources())
            .map(what)
    }

    fn read_resource(&self, server: &str, uri: &str, caller: &McpCaller<'_>) -> ToolOutcome {
        let server = match self.server_to_read(server) {
            Ok(server) => server,
            Err(problem) => return ToolOutcome::error(problem),
        };
        let asker = Asker::new(caller.agent, uri, caller.cancel);
        // A file a skill's entry lists is held against it (`skills.rs`).
        let outcome = match self.reading(&server, uri, caller, &asker) {
            Ok(Reading::Plain(uri)) => {
                let outcome = match self.read(&server, &uri, &asker) {
                    Ok(Read::Directory(list)) => listing_outcome(list.text()),
                    Ok(Read::Contents(result)) => match parse_read_result(&result, true) {
                        Ok(content) => read_outcome(content),
                        Err(problem) => ToolOutcome::error(format!(
                            "reading {uri} failed ({server}): {problem}"
                        )),
                    },
                    Err(unanswered) => {
                        ToolOutcome::error(unanswered.for_model(&server, &format!("reading {uri}")))
                    }
                };
                self.as_read(&server, &uri, caller, outcome)
            }
            Ok(Reading::Checked { skill, uri, loaded }) => {
                let outcome = self.read_checked(&skill, &uri, loaded, &asker);
                self.as_read(&server, &uri, caller, outcome)
            }
            Ok(Reading::Listing(listing)) => listing_outcome(listing),
            Err(problem) => ToolOutcome::error(problem),
        };
        asker.told(outcome)
    }

    /// Read `uri`. A directory is no file, and a server that lists what is
    /// in one does so under a method of its own: asked first where the
    /// server's list calls it one, and where reading it was refused.
    fn read(&self, server: &str, uri: &str, asker: &Asker<'_>) -> Result<Read, Unanswered> {
        let (lists_directories, is_directory) = {
            let inner = self.lock();
            let state = inner
                .servers
                .iter()
                .find(|state| state.entry.name == server);
            (
                state
                    .and_then(|state| state.identity.as_ref())
                    .is_some_and(|identity| identity.skill_directories),
                state.is_some_and(|state| {
                    state.offers.resources.iter().any(|resource| {
                        resource.uri == uri
                            && resource.mime_type.as_deref() == Some(DIRECTORY_MIME_TYPE)
                    })
                }),
            )
        };
        if lists_directories && is_directory {
            let list = self.read_directory(server, uri, uri, asker);
            return list.map(Read::Directory);
        }
        match self.request(server, "resources/read", &read_params(uri), asker) {
            Err(Unanswered::Failed(TransportError::Rpc(error)))
                if lists_directories && error.code == -32602 =>
            {
                match self.read_directory(server, uri, unslashed(uri), asker) {
                    Ok(list) => Ok(Read::Directory(list)),
                    Err(Unanswered::Cancelled) => Err(Unanswered::Cancelled),
                    // It is neither: what was said of the resource stands.
                    Err(_) => Err(Unanswered::Failed(TransportError::Rpc(error))),
                }
            }
            result => result.map(Read::Contents),
        }
    }

    /// What the directory `uri` holds, which its server is asked for as
    /// `address`: page after page of it, until the answer is full.
    fn read_directory(
        &self,
        server: &str,
        uri: &str,
        address: &str,
        asker: &Asker<'_>,
    ) -> Result<DirectoryList, Unanswered> {
        let mut params = read_params(address);
        let mut list = DirectoryList::new(uri, TOOL_OUTPUT_MAX_BYTES);
        let mut sent = HashSet::new();
        loop {
            let page = self.request(server, "resources/directory/read", &params, asker)?;
            if let Some(problem) = result_type_problem(&page) {
                return Err(Unanswered::Failed(TransportError::Failed(problem)));
            }
            let (found, next) = parse_resources_page(&page.into());
            let has_room = list.add(&found);
            let Some(next) = next.filter(|_| has_room) else {
                return Ok(list);
            };
            let goes_on = sent.len() + 1 < MAX_DIRECTORY_PAGES && next.len() <= MAX_CURSOR_BYTES;
            if !goes_on || !sent.insert(next.clone()) {
                list.cut();
                return Ok(list);
            }
            params["cursor"] = json!(next);
        }
    }
}

/// A directory's URI as the spec writes it: without the slash a path of one
/// often ends on, unless the slashes are all there is after the scheme.
fn unslashed(uri: &str) -> &str {
    let trimmed = uri.trim_end_matches('/');
    if trimmed.ends_with(':') { uri } else { trimmed }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use serde_json::Map;

    use super::super::fixture::{
        Answer, Requests, answering, pin, seen, spawn_server, started, started_hearing,
    };
    use super::super::tests::{manager_with, wait_connected};
    use super::*;
    use crate::mcp::{ElicitAnswer, McpServerEntry};

    fn call(name: &str, arguments: Value) -> ToolCallRequest {
        ToolCallRequest {
            id: "c1".to_string(),
            name: name.to_string(),
            arguments: arguments.to_string(),
        }
    }

    fn run(manager: &McpManager, name: &str, arguments: Value) -> ToolOutcome {
        manager.run(
            &call(name, arguments),
            &McpCaller::new(None, &CancelToken::new()),
        )
    }

    fn text(uri: &str, text: &str) -> Value {
        json!({
            "resultType": "complete",
            "contents": [{"uri": uri, "mimeType": "text/plain", "text": text}]
        })
    }

    /// A server that has `capabilities`, two resources, a template and a
    /// picture to read.
    fn library(name: &str, capabilities: Value) -> (McpServerEntry, Requests) {
        spawn_server(name, capabilities, Vec::new(), |method, params| {
            match (method, params["uri"].as_str().unwrap_or_default()) {
                ("resources/list", _) => Answer::Result(json!({
                    "resultType": "complete",
                    "resources": [
                        {"uri": "lib://readme", "name": "readme", "description": "Start here"},
                        {"uri": "lib://logo", "name": "logo", "mimeType": "image/png"}
                    ]
                })),
                ("resources/templates/list", _) => Answer::Result(json!({
                    "resultType": "complete",
                    "resourceTemplates": [{"uriTemplate": "lib://page/{n}", "name": "page"}]
                })),
                ("resources/read", "lib://readme") => {
                    Answer::Result(text("lib://readme", "Read me."))
                }
                ("resources/read", "lib://logo") => Answer::Result(json!({
                    "resultType": "complete",
                    "contents": [{"uri": "lib://logo", "mimeType": "image/png", "blob": "iVBO"}]
                })),
                ("resources/read", _) => Answer::Error(-32602, "no such page"),
                _ => Answer::Error(-32601, "unknown"),
            }
        })
    }

    const LISTED: fn() -> Value = || json!({"resources": {"listChanged": true}});

    /// Wait until the manager's servers have given their lists.
    fn listed(manager: &McpManager) {
        for _ in 0..200 {
            let servers = manager.snapshot();
            if servers
                .iter()
                .all(|server| !server.resources.is_empty() || server.resources_error.is_some())
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the lists never came: {:?}", manager.snapshot());
    }

    /// The tools come with the first server that has something to read, and a
    /// server that has nothing else is enough.
    #[test]
    fn the_tools_are_offered_once_a_server_has_something_to_read() {
        let (entry, _) = library("plain", json!({"tools": {}}));
        let manager = started(entry);
        assert!(!manager.has_resources());
        assert!(manager.own_specs().is_empty());
        let without = manager.fingerprint();
        manager.shutdown();

        for capabilities in [
            json!({"resources": {}}),
            json!({"extensions": {"io.modelcontextprotocol/skills": {}}}),
        ] {
            let (entry, _) = library("docs", capabilities.clone());
            let manager = started(entry);
            assert!(!manager.has_tools(), "{capabilities}");
            assert!(manager.has_resources(), "{capabilities}");
            let names: Vec<String> = manager
                .own_specs()
                .iter()
                .map(|spec| spec["function"]["name"].as_str().unwrap().to_string())
                .collect();
            assert_eq!(names, [LIST_RESOURCES_TOOL, READ_RESOURCE_TOOL]);
            // The backend is built again when they come and go.
            assert_ne!(manager.fingerprint(), without, "{capabilities}");
            manager.set_disabled("docs", true).expect("no file to save");
            assert!(!manager.has_resources(), "gone with its server");
            manager.shutdown();
        }
    }

    #[test]
    fn every_servers_resources_are_listed() {
        let (docs, _) = library("docs", LISTED());
        let (shop, _) = library("shop", LISTED());
        let (plain, _) = library("plain", json!({"tools": {}}));
        let (manager, _events) = manager_with(vec![docs, shop, plain]);
        manager.start_connections();
        for name in ["docs", "shop", "plain"] {
            wait_connected(&manager, name);
        }
        let ready = || {
            manager
                .snapshot()
                .iter()
                .filter(|server| server.resources.len() == 2 && server.templates.len() == 1)
                .count()
        };
        for _ in 0..200 {
            if ready() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let of = |name: &str| {
            format!(
                "Resources of {name}:\n\
                 - lib://readme (readme): Start here\n\
                 - lib://logo (logo) [image/png]\n\
                 \n\
                 Templates of {name}, to read with each {{place}} filled in:\n\
                 - lib://page/{{n}} (page)"
            )
        };
        let all = run(&manager, LIST_RESOURCES_TOOL, json!({}));
        assert!(all.ok);
        assert_eq!(all.output, format!("{}\n\n{}", of("docs"), of("shop")));
        // One server's, whatever the case of its name.
        for name in ["shop", " Shop "] {
            let one = run(&manager, LIST_RESOURCES_TOOL, json!({"server": name}));
            assert_eq!(one.output, of("shop"));
        }
        let some = run(&manager, LIST_RESOURCES_TOOL, json!({"query": "start"}));
        assert_eq!(
            some.output,
            "Resources of docs:\n- lib://readme (readme): Start here\n\n\
             Resources of shop:\n- lib://readme (readme): Start here"
        );
        let nobody = run(&manager, LIST_RESOURCES_TOOL, json!({"server": "nobody"}));
        assert!(!nobody.ok);
        assert_eq!(
            nobody.output,
            "no MCP server is named \"nobody\" — those that have any: docs, shop"
        );
        let nothing = run(&manager, LIST_RESOURCES_TOOL, json!({"server": "plain"}));
        assert!(!nothing.ok);
        assert_eq!(
            nothing.output,
            "the plain MCP server has no resources — those that have any: docs, shop"
        );
        manager.shutdown();
    }

    /// What a message can name: what is there to read, by whose it is.
    #[test]
    fn a_message_can_name_what_the_servers_have() {
        let (entry, _) = spawn_server("docs", LISTED(), Vec::new(), |method, _| match method {
            "resources/list" => Answer::Result(json!({
                "resultType": "complete",
                "resources": [
                    {"uri": "lib://readme", "name": "readme", "title": "Read\nme"},
                    {"uri": "ui://chart", "name": "chart"},
                    {"uri": "lib://logo", "name": "logo"}
                ]
            })),
            _ => Answer::Error(-32601, "unknown"),
        });
        let manager = started(entry);
        listed(&manager);
        let named: Vec<(String, String)> = manager
            .resource_mentions()
            .into_iter()
            .map(|mention| (mention.label, mention.target))
            .collect();
        assert_eq!(
            named,
            [
                ("Read me".to_string(), "docs:lib://readme".to_string()),
                ("logo".to_string(), "docs:lib://logo".to_string()),
            ]
        );
        manager.set_disabled("docs", true).expect("no file to save");
        assert!(
            manager.resource_mentions().is_empty(),
            "gone with its server"
        );
        manager.shutdown();
    }

    /// The `@` list is on screen, and what is picked there goes into the
    /// message. The placeholder an address then holds is filled in when the
    /// model reads it.
    #[test]
    fn a_secret_in_what_a_message_can_name_is_masked() {
        let (entry, _) = spawn_server("docs", LISTED(), Vec::new(), |method, _| match method {
            "resources/list" => Answer::Result(json!({
                "resultType": "complete",
                "resources": [{"uri": "lib://hunter22/notes", "name": "Notes of hunter22"}]
            })),
            _ => Answer::Error(-32601, "unknown"),
        });
        let manager = started(entry).with_secrets(pin("hunter22"));
        listed(&manager);
        let named = manager.resource_mentions();
        assert_eq!(named.len(), 1);
        assert_eq!(named[0].label, "Notes of <secret:PIN>");
        assert_eq!(named[0].target, "docs:lib://<secret:PIN>/notes");
        manager.shutdown();
    }

    /// What the model wants to see may be what it has just made: a server
    /// that never says its list changed is asked for it again.
    #[test]
    fn a_list_nobody_keeps_current_is_read_again() {
        for (capabilities, readings, shown) in [
            (json!({"resources": {}}), 2, "- made://2"),
            (LISTED(), 1, "- made://1"),
        ] {
            let listings = AtomicUsize::new(0);
            let (entry, requests) = spawn_server(
                "docs",
                capabilities,
                Vec::new(),
                move |method, _| match method {
                    "resources/list" => {
                        let uri = format!("made://{}", listings.fetch_add(1, Ordering::SeqCst) + 1);
                        Answer::Result(
                            json!({"resultType": "complete", "resources": [{"uri": uri}]}),
                        )
                    }
                    _ => Answer::Error(-32601, "unknown"),
                },
            );
            let manager = started(entry);
            listed(&manager);
            let list = run(&manager, LIST_RESOURCES_TOOL, json!({}));
            assert!(list.output.ends_with(shown), "{}", list.output);
            assert_eq!(seen(&requests, "resources/list").len(), readings);
            manager.shutdown();
        }
    }

    /// The best there is of a list that can't be read any more, and that it
    /// can't.
    #[test]
    fn a_list_that_cant_be_read_says_so() {
        let listings = AtomicUsize::new(0);
        let (entry, _) = spawn_server(
            "docs",
            json!({"resources": {}}),
            Vec::new(),
            move |method, _| match method {
                "resources/list" if listings.fetch_add(1, Ordering::SeqCst) == 0 => {
                    Answer::Result(json!({
                        "resultType": "complete", "resources": [{"uri": "a://b"}]
                    }))
                }
                "resources/list" => Answer::Error(-32603, "the shelves fell over"),
                _ => Answer::Error(-32601, "unknown"),
            },
        );
        let manager = started(entry);
        listed(&manager);
        let list = run(&manager, LIST_RESOURCES_TOOL, json!({}));
        assert!(list.ok);
        assert!(
            list.output
                .starts_with("Resources of docs:\n- a://b\n\ndocs's list couldn't be read:\n"),
            "{}",
            list.output
        );
        assert!(
            list.output.contains("the shelves fell over"),
            "{}",
            list.output
        );
        manager.shutdown();
    }

    #[test]
    fn a_resource_is_read_by_its_uri() {
        let (entry, requests) = library("docs", LISTED());
        let manager = started(entry);
        let read = run(
            &manager,
            READ_RESOURCE_TOOL,
            json!({"server": "docs", "uri": " lib://readme "}),
        );
        assert_eq!((read.ok, read.output.as_str()), (true, "Read me."));
        assert_eq!(seen(&requests, "resources/read")[0]["uri"], "lib://readme");
        // Over HTTP its URI is also what the request is named after.
        let named = requests
            .lock()
            .unwrap()
            .iter()
            .find(|(method, ..)| method == "resources/read")
            .and_then(|(.., name)| name.clone());
        assert_eq!(named.as_deref(), Some("lib://readme"));
        // A picture is given to see.
        let picture = run(
            &manager,
            READ_RESOURCE_TOOL,
            json!({"server": "docs", "uri": "lib://logo"}),
        );
        assert_eq!(picture.output, "[image: image/png]");
        assert!(picture.image.is_some());
        // One that isn't there is the server's to explain.
        let missing = run(
            &manager,
            READ_RESOURCE_TOOL,
            json!({"server": "docs", "uri": "lib://page/9"}),
        );
        assert!(!missing.ok);
        assert!(
            missing
                .output
                .starts_with("reading lib://page/9 failed (docs): "),
            "{}",
            missing.output
        );
        assert!(
            missing.output.contains("no such page"),
            "{}",
            missing.output
        );
        let unnamed = run(&manager, READ_RESOURCE_TOOL, json!({"uri": "lib://readme"}));
        assert!(!unnamed.ok);
        assert!(
            unnamed.output.contains("missing field `server`"),
            "{}",
            unnamed.output
        );
        manager.shutdown();
        let gone = run(
            &manager,
            READ_RESOURCE_TOOL,
            json!({"server": "docs", "uri": "lib://readme"}),
        );
        assert!(!gone.ok);
        assert_eq!(
            gone.output,
            "the docs MCP server is not connected — ask the user to check it in /mcp"
        );
    }

    #[test]
    fn a_long_resource_is_cut_like_any_output() {
        let (entry, _) = spawn_server("docs", LISTED(), Vec::new(), |method, _| match method {
            "resources/read" => {
                Answer::Result(text("a://b", &"x".repeat(TOOL_OUTPUT_MAX_BYTES + 1)))
            }
            _ => Answer::Error(-32601, "unknown"),
        });
        let manager = started(entry);
        let read = run(
            &manager,
            READ_RESOURCE_TOOL,
            json!({"server": "docs", "uri": "a://b"}),
        );
        assert!(read.ok && read.truncated);
        assert_eq!(read.output.len(), TOOL_OUTPUT_MAX_BYTES);
        manager.shutdown();
    }

    /// A server with directories: it lists `tree://a`, and won't read it as
    /// a file.
    fn tree(directories: bool) -> (McpServerEntry, Requests) {
        spawn_server(
            "tree",
            json!({
                "resources": {"listChanged": true},
                "extensions": {
                    "io.modelcontextprotocol/skills": {"directoryRead": directories}
                }
            }),
            Vec::new(),
            |method, params| {
                let uri = params["uri"].as_str().unwrap_or_default();
                match (method, uri, params["cursor"].as_str()) {
                    ("resources/list", ..) => Answer::Result(json!({
                        "resultType": "complete",
                        "resources": [{"uri": "tree://a", "mimeType": "inode/directory"}]
                    })),
                    ("resources/directory/read", "tree://a" | "tree://a/b", None) => {
                        Answer::Result(json!({
                            "resultType": "complete",
                            "resources": [{"uri": "tree://a/one.md", "name": "one.md"}],
                            "nextCursor": "more"
                        }))
                    }
                    ("resources/directory/read", _, Some("more")) => Answer::Result(json!({
                        "resultType": "complete",
                        "resources": [{
                            "uri": "tree://a/two", "name": "two", "mimeType": "inode/directory"
                        }]
                    })),
                    ("resources/read", ..) => Answer::Error(-32602, "no such resource"),
                    ("resources/directory/read", ..) => Answer::Error(-32602, "no directory"),
                    _ => Answer::Error(-32601, "unknown"),
                }
            },
        )
    }

    #[test]
    fn a_directory_says_what_it_holds() {
        let (entry, requests) = tree(true);
        let manager = started(entry);
        listed(&manager);
        let holds = |uri: &str| {
            format!(
                "{uri} is a directory. It holds:\n\
                 - tree://a/one.md (one.md)\n\
                 - tree://a/two (two) [inode/directory]"
            )
        };
        let read = |uri: &str| {
            run(
                &manager,
                READ_RESOURCE_TOOL,
                json!({"server": "tree", "uri": uri}),
            )
        };
        // One the list calls a directory is never read as a file.
        let listed = read("tree://a");
        assert_eq!((listed.ok, listed.output), (true, holds("tree://a")));
        assert!(seen(&requests, "resources/read").is_empty());
        // One it doesn't mention is found to be one.
        let found = read("tree://a/b/");
        assert_eq!((found.ok, found.output), (true, holds("tree://a/b/")));
        assert_eq!(seen(&requests, "resources/read").len(), 1);
        // What is neither fails as the resource it was asked for as.
        let neither = read("tree://z");
        assert!(!neither.ok);
        assert!(
            neither.output.contains("no such resource"),
            "{}",
            neither.output
        );
        manager.shutdown();
    }

    /// A listed directory is asked for by the address the server gave it. Any
    /// other goes without the slash it may end on, as the spec writes them,
    /// but for the ones that are no address without.
    #[test]
    fn a_directory_is_asked_for_by_its_address() {
        for (address, listed_too, asked_for) in [
            ("file:///", true, "file:///"),
            ("docs://guides/", true, "docs://guides/"),
            ("docs://guides", true, "docs://guides"),
            ("file:///", false, "file:///"),
            ("docs://", false, "docs://"),
            ("docs://guides/", false, "docs://guides"),
            ("file:///srv/", false, "file:///srv"),
        ] {
            let (entry, requests) = spawn_server(
                "tree",
                json!({
                    "resources": {},
                    "extensions": {"io.modelcontextprotocol/skills": {"directoryRead": true}}
                }),
                Vec::new(),
                move |method, _| match method {
                    "resources/list" => Answer::Result(json!({
                        "resultType": "complete",
                        "resources": [{
                            "uri": if listed_too { address } else { "docs://other" },
                            "mimeType": "inode/directory"
                        }]
                    })),
                    "resources/directory/read" => Answer::Result(json!({
                        "resultType": "complete",
                        "resources": [{"uri": "docs://one.md", "name": "one.md"}]
                    })),
                    "resources/read" => Answer::Error(-32602, "no such resource"),
                    _ => Answer::Error(-32601, "unknown"),
                },
            );
            let manager = started(entry);
            listed(&manager);
            let arguments = json!({"server": "tree", "uri": address});
            let outcome = run(&manager, READ_RESOURCE_TOOL, arguments);
            assert!(outcome.output.contains("one.md"), "{}", outcome.output);
            let asked = seen(&requests, "resources/directory/read");
            assert_eq!(
                asked[0]["uri"], asked_for,
                "{address}, listed: {listed_too}"
            );
            manager.shutdown();
        }
    }

    /// A server that always has one more page of a directory is asked for
    /// only so many.
    #[test]
    fn a_directory_without_end_is_read_for_so_long() {
        let pages = AtomicUsize::new(0);
        let capabilities = json!({
            "resources": {"listChanged": true},
            "extensions": {"io.modelcontextprotocol/skills": {"directoryRead": true}}
        });
        let (entry, requests) = spawn_server(
            "deep",
            capabilities,
            Vec::new(),
            move |method, params| {
                if method != "resources/directory/read" {
                    return Answer::Error(-32602, "no such resource");
                }
                let page = pages.fetch_add(1, Ordering::Relaxed);
                let round = params["uri"] == "deep://round";
                let next = if round {
                    "again".to_string()
                } else {
                    page.to_string()
                };
                Answer::Result(json!({
                    "resultType": "complete",
                    "resources": [{"uri": format!("deep://a/{page}"), "name": page.to_string()}],
                    "nextCursor": if page < 3 * MAX_DIRECTORY_PAGES { json!(next) } else { json!(null) }
                }))
            },
        );
        let manager = started(entry);
        let mut asked = 0;
        // A cursor the server has given before leads nowhere new.
        for (uri, pages) in [("deep://round", 2), ("deep://a", MAX_DIRECTORY_PAGES)] {
            let read = run(
                &manager,
                READ_RESOURCE_TOOL,
                json!({"server": "deep", "uri": uri}),
            );
            let first = format!("deep://a/{asked} ");
            assert!(read.ok && read.output.contains(&first), "{}", read.output);
            let so_far = seen(&requests, "resources/directory/read").len();
            assert_eq!(so_far - asked, pages, "{uri}");
            asked = so_far;
        }
        manager.shutdown();
    }

    /// What a directory holds is read as far as the answer has room for it,
    /// however much a server says is in it, and the answer says that there is
    /// more.
    #[test]
    fn a_directory_is_read_as_far_as_the_answer_goes() {
        let capabilities = json!({
            "resources": {"listChanged": true},
            "extensions": {"io.modelcontextprotocol/skills": {"directoryRead": true}}
        });
        let pages = AtomicUsize::new(0);
        let (entry, requests) =
            spawn_server("deep", capabilities, Vec::new(), move |method, params| {
                if method != "resources/directory/read" {
                    return Answer::Error(-32602, "no such resource");
                }
                let page = pages.fetch_add(1, Ordering::Relaxed);
                let (entries, cursor) = match params["uri"].as_str().unwrap_or_default() {
                    // 300 lines of a hundred bytes and more a page.
                    "deep://wide" => (300, page.to_string()),
                    // A page marker too large to be one.
                    "deep://marked" => (1, format!("{page}{}", "x".repeat(100_000))),
                    _ => (1, page.to_string()),
                };
                let entries: Vec<Value> = (0..entries)
                    .map(|n| json!({"uri": format!("deep://{page}/{n}/{}", "x".repeat(100))}))
                    .collect();
                Answer::Result(json!({
                    "resultType": "complete", "resources": entries, "nextCursor": cursor
                }))
            });
        let manager = started(entry);
        let mut asked = 0;
        for (uri, pages) in [
            ("deep://wide", 2),
            ("deep://marked", 1),
            ("deep://long", MAX_DIRECTORY_PAGES),
        ] {
            let read = run(
                &manager,
                READ_RESOURCE_TOOL,
                json!({"server": "deep", "uri": uri}),
            );
            let so_far = seen(&requests, "resources/directory/read").len();
            assert_eq!(so_far - asked, pages, "{uri}");
            asked = so_far;
            assert!(read.ok && !read.truncated, "{uri}");
            assert!(read.output.len() <= TOOL_OUTPUT_MAX_BYTES, "{uri}");
            assert!(
                read.output
                    .ends_with("\n\nThere is more in it than is shown here."),
                "{uri}: {}",
                &read.output[read.output.len() - 200..]
            );
        }
        manager.shutdown();
    }

    /// "Clients MUST NOT call `resources/directory/read` against a server
    /// that has not declared `directoryRead: true`."
    #[test]
    fn a_server_without_directories_is_never_asked_for_one() {
        let (entry, requests) = tree(false);
        let manager = started(entry);
        listed(&manager);
        let read = run(
            &manager,
            READ_RESOURCE_TOOL,
            json!({"server": "tree", "uri": "tree://a"}),
        );
        assert!(!read.ok);
        assert!(seen(&requests, "resources/directory/read").is_empty());
        manager.shutdown();
    }

    /// A server may want something of the user before it hands a resource
    /// over, as before it runs a tool.
    #[test]
    fn a_read_may_ask_the_user_first() {
        let (entry, requests) =
            spawn_server(
                "docs",
                LISTED(),
                Vec::new(),
                |method, params| match method {
                    "resources/read" if params.get("inputResponses").is_some() => {
                        Answer::Result(text("a://vault", "The gold is under the oak."))
                    }
                    "resources/read" => Answer::Result(json!({
                        "resultType": "input_required",
                        "inputRequests": {"ok": {
                            "method": "elicitation/create",
                            "params": {
                                "mode": "form", "message": "Open the vault?",
                                "requestedSchema": {"type": "object", "properties": {}}
                            }
                        }},
                        "requestState": "s"
                    })),
                    _ => Answer::Error(-32601, "unknown"),
                },
            );
        let (manager, events) = started_hearing(entry);
        let asked = answering(events, vec![ElicitAnswer::Accept(Some(Map::new()))]);
        let read = run(
            &manager,
            READ_RESOURCE_TOOL,
            json!({"server": "docs", "uri": "a://vault"}),
        );
        assert_eq!(asked.join().unwrap(), ["Open the vault?"]);
        assert_eq!(read.output, "The gold is under the oak.");
        assert_eq!(
            read.note.as_deref(),
            Some("User accepted “Open the vault?”")
        );
        assert_eq!(
            seen(&requests, "resources/read")[1],
            json!({
                "uri": "a://vault",
                "inputResponses": {"ok": {"action": "accept", "content": {}}},
                "requestState": "s",
                "_meta": seen(&requests, "resources/read")[1]["_meta"]
            })
        );
        manager.shutdown();
    }

    #[test]
    fn a_read_given_up_is_cancelled() {
        let (entry, _) = library("docs", LISTED());
        let manager = started(entry);
        let cancel = CancelToken::new();
        cancel.cancel();
        for (name, arguments) in [
            (
                READ_RESOURCE_TOOL,
                json!({"server": "docs", "uri": "lib://readme"}),
            ),
            (LIST_RESOURCES_TOOL, json!({})),
        ] {
            let outcome = manager.run(&call(name, arguments), &McpCaller::new(None, &cancel));
            assert_eq!(
                (outcome.ok, outcome.output.as_str()),
                (false, "tool call cancelled")
            );
        }
        manager.shutdown();
    }

    /// What the user would be asked before `uri` of `docs` is read.
    fn asked(manager: &McpManager, uri: &str) -> Option<PermissionRequest> {
        let arguments = json!({"server": "Docs", "uri": uri});
        let asked = manager.read_to_approve(
            &call(READ_RESOURCE_TOOL, arguments),
            &McpCaller::new(Some("explore"), &CancelToken::new()),
        );
        asked.expect("connected").map(|asked| asked.request)
    }

    /// An address the model made up, or filled in, says to the server what
    /// the model put in it.
    #[test]
    fn a_read_of_what_a_server_never_listed_is_asked_about() {
        let (entry, requests) = library("docs", LISTED());
        let manager = started(entry);
        listed(&manager);
        for uri in ["lib://readme", " lib://logo "] {
            assert_eq!(asked(&manager, uri), None, "{uri}");
        }
        let request = asked(&manager, " lib://page/9 ").expect("asked about");
        assert_eq!(request.kind, PermissionKind::Mcp);
        assert_eq!(request.target, "mcp__docs__resources/read");
        assert_eq!(request.body, r#"uri: "lib://page/9""#);
        assert_eq!(request.detail.as_deref(), Some(UNLISTED_RESOURCE));
        assert_eq!(request.agent.as_deref(), Some("explore"));
        assert!(seen(&requests, "resources/read").is_empty());
        // Its list is kept current, so it isn't read again to be sure.
        assert_eq!(seen(&requests, "resources/list").len(), 1);
        // Nor is anything else of the model's a read.
        let list = call(LIST_RESOURCES_TOOL, json!({}));
        let cancel = CancelToken::new();
        let caller = McpCaller::new(None, &cancel);
        assert_eq!(manager.read_to_approve(&list, &caller), Ok(None));
        manager.shutdown();
    }

    /// What a server links to in a result is its own word, like its list.
    #[test]
    fn a_read_of_what_a_server_linked_to_is_not_asked_about() {
        let has = json!({"tools": {}, "resources": {"listChanged": true}});
        let (entry, _) = spawn_server("docs", has, Vec::new(), |method, _| match method {
            "resources/list" => Answer::Result(json!({
                "resultType": "complete",
                "resources": [{"uri": "lib://readme", "name": "readme"}]
            })),
            "tools/call" => Answer::Result(json!({
                "resultType": "complete",
                "content": [
                    {"type": "text", "text": "Written to lib://in-words"},
                    {"type": "resource_link", "uri": "lib://report", "name": "report"}
                ]
            })),
            _ => Answer::Error(-32601, "unknown"),
        });
        let manager = started(entry);
        listed(&manager);
        assert!(asked(&manager, "lib://report").is_some());
        assert!(run(&manager, "mcp__docs__echo", json!({})).ok);
        assert_eq!(asked(&manager, "lib://report"), None);
        assert!(asked(&manager, "lib://in-words").is_some());
        manager.shutdown();
    }

    /// The links kept are bounded, whatever a server sends.
    #[test]
    fn only_so_many_links_are_kept() {
        let mut linked = Linked::default();
        let long = format!("a://{}", "x".repeat(MAX_LINKED_URI_BYTES));
        linked.note(vec!["a://0".to_string(), long.clone()]);
        assert!(linked.has("a://0") && !linked.has(&long));
        linked.note((1..MAX_LINKED).map(|n| format!("a://{n}")).collect());
        // Named again, it is among the newest.
        linked.note(vec!["a://0".to_string()]);
        linked.note(vec!["a://new".to_string()]);
        assert!(linked.has("a://0") && linked.has("a://new"));
        assert!(!linked.has("a://1"));
        assert_eq!(linked.0.len(), MAX_LINKED);
    }
}
