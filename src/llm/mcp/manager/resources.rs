//! The tools the model reads the servers' resources with
//! (`docs/extensions/mcp-resources.md`): `listmcpresources` says what there
//! is, `readmcpresource` reads one of them. Offered while a connected server
//! says it has any.

use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::llm::tools::{
    TOOL_OUTPUT_MAX_BYTES, ToolCallRequest, ToolOutcome, function_spec, parse_args, truncate_output,
};
use crate::mcp::{
    McpServerStatus, ResourceContent, ResourceMention, ResourceShelf, parse_read_result,
    read_params, resource_list,
};
use crate::stream::CancelToken;

use super::super::client::ConnectError;
use super::super::transport::TransportError;
use super::{Asker, Catalog, McpCaller, McpEvent, McpManager, ServerState, Unanswered};

/// The tool that lists what the servers have to read.
pub const LIST_RESOURCES_TOOL: &str = "listmcpresources";
/// Its name on the screen.
pub const LIST_RESOURCES_DISPLAY: &str = "ListMcpResources";
/// The tool that reads one.
pub const READ_RESOURCE_TOOL: &str = "readmcpresource";
/// Its name on the screen.
pub const READ_RESOURCE_DISPLAY: &str = "ReadMcpResource";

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
            "Read a resource of an MCP server.",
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
struct ReadArgs {
    server: String,
    uri: String,
}

/// What was read, as the call's result, cut at the tools' cap.
fn read_outcome(content: ResourceContent) -> ToolOutcome {
    let (text, truncated) = truncate_output(content.text, TOOL_OUTPUT_MAX_BYTES);
    let outcome = ToolOutcome::ok(text).with_truncated(truncated);
    match content.image {
        Some(image) => outcome.with_image(image),
        None => outcome,
    }
}

impl ServerState {
    /// Does it say it has something to read? By its own word, not by its
    /// list: a server may keep no list of what it serves, and a turn's tools
    /// are settled before a list is in.
    pub(super) fn has_resources(&self) -> bool {
        self.status == McpServerStatus::Connected
            && self
                .identity
                .as_ref()
                .is_some_and(|identity| identity.offers("resources"))
    }
}

impl McpManager {
    /// Has any connected server something to read?
    #[must_use]
    pub fn has_resources(&self) -> bool {
        self.lock().servers.iter().any(ServerState::has_resources)
    }

    /// The resources a message can name behind an `@`, in the servers' order
    /// and each server's own.
    #[must_use]
    pub fn resource_mentions(&self) -> Vec<ResourceMention> {
        self.lock()
            .servers
            .iter()
            .filter(|server| server.has_resources())
            .flat_map(|server| {
                let resources = server.offers.resources.iter();
                resources.map(|resource| ResourceMention::new(&server.entry.name, resource))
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
    /// configured under; or, when it isn't one or has nothing to read, the
    /// word on it and the servers that have.
    fn server_to_read(&self, name: &str) -> Result<String, String> {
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
                .filter(|server| server.has_resources())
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
        if server.status == McpServerStatus::Connected && !server.has_resources() {
            return Err(format!(
                "the {} MCP server has no resources — {}",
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
        // A list whose server says when it changes is kept current. One of a
        // server that doesn't would be as old as the connection, and what the
        // model wants to see may be what it has just made there.
        let stale: Vec<String> = self
            .lock()
            .servers
            .iter()
            .filter(|server| {
                asked(server)
                    && server.identity.as_ref().is_some_and(|identity| {
                        identity.offers("resources") && !identity.resources_list_changed
                    })
            })
            .map(|server| server.entry.name.clone())
            .collect();
        std::thread::scope(|scope| {
            for name in &stale {
                scope.spawn(move || self.reread_resources(name, cancel));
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

    /// Read `name`'s list again and wait for it, the way a call is made: a
    /// grant that lapsed since is renewed.
    fn reread_resources(&self, name: &str, cancel: &CancelToken) {
        let Ok(route) = self.route(name) else {
            return;
        };
        let budget = self.lock().startup_timeout;
        let mut read = None;
        let answered = self.send(
            &route,
            cancel,
            &mut |transport| match Catalog::Resources.read(
                transport,
                Instant::now() + budget,
                cancel,
            ) {
                Ok(listing) => {
                    read = Some(listing);
                    Ok(Value::Null)
                }
                Err(ConnectError::NeedsAuth(challenge)) => {
                    Err(TransportError::NeedsAuth(challenge))
                }
                Err(ConnectError::Failed(detail)) => Err(TransportError::Failed(detail)),
            },
        );
        let listing = match answered {
            Err(Unanswered::Cancelled) => return,
            Err(unanswered) => Err(ConnectError::Failed(unanswered.for_user(name))),
            Ok(_) => match read {
                Some(listing) => Ok(listing),
                None => return,
            },
        };
        if let Some(server) = self.lock().connection(name, route.generation) {
            server.take_listing(Catalog::Resources, listing);
        }
        self.notify(McpEvent::Changed);
    }

    fn read_resource(&self, server: &str, uri: &str, caller: &McpCaller<'_>) -> ToolOutcome {
        let server = match self.server_to_read(server) {
            Ok(server) => server,
            Err(problem) => return ToolOutcome::error(problem),
        };
        let asker = Asker::new(caller.agent, uri, caller.cancel);
        let outcome = match self.request(&server, "resources/read", &read_params(uri), &asker) {
            Ok(result) => match parse_read_result(&result, true) {
                Ok(content) => read_outcome(content),
                Err(problem) => {
                    ToolOutcome::error(format!("reading {uri} failed ({server}): {problem}"))
                }
            },
            Err(unanswered) => {
                ToolOutcome::error(unanswered.for_model(&server, &format!("reading {uri}")))
            }
        };
        asker.told(outcome)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use serde_json::Map;

    use super::super::fixture::{
        Answer, Requests, answering, seen, spawn_server, started, started_hearing,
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

        let (entry, _) = library("docs", json!({"resources": {}}));
        let manager = started(entry);
        assert!(!manager.has_tools());
        assert!(manager.has_resources());
        let names: Vec<String> = manager
            .own_specs()
            .iter()
            .map(|spec| spec["function"]["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(names, [LIST_RESOURCES_TOOL, READ_RESOURCE_TOOL]);
        // The backend is built again when they come and go.
        assert_ne!(manager.fingerprint(), without);
        manager.set_disabled("docs", true).expect("no file to save");
        assert!(!manager.has_resources(), "gone with its server");
        manager.shutdown();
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
}
