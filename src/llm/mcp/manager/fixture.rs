//! The scripted servers the manager's tests connect to, each on a real
//! socket.

use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::background::BackgroundRegistry;
use crate::mcp::{ElicitAnswer, Elicitation, McpServerEntry};
use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};
use crate::stream::CancelToken;

use super::super::question::McpQuestion;
use super::super::transport::fixture::{
    LONG, http_fixture, open_events, question, result_for, write_event, write_json, write_status,
};
use super::tests::{http_entry, manager_with, wait_connected};
use super::{McpCaller, McpEvent, McpManager, McpTaskEnd, McpTaskStart};
use crate::llm::tools::{ToolCallRequest, ToolOutcome};

/// What a scripted server says to one request.
pub(crate) enum Answer {
    Result(Value),
    Error(i64, &'static str),
    /// An error with something to say about it.
    ErrorWith(i64, Value),
    /// The result, but not before this long.
    Late(Duration, Value),
    /// Not a word: the line goes dead.
    Nothing,
}

/// Every request a scripted server was sent: its method, its params and its
/// `Mcp-Name` header.
pub(crate) type Requests = Arc<Mutex<Vec<(String, Value, Option<String>)>>>;

/// The params of every `method` request in `requests`.
pub(crate) fn seen(requests: &Requests, method: &str) -> Vec<Value> {
    requests
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(asked, ..)| asked == method)
        .map(|(_, params, _)| params.clone())
        .collect()
}

/// A 2026-07-28 server with `capabilities` and one tool, `echo`, everything
/// else answered by `answer`, each request on a thread of its own. `events`
/// go out on the change stream the client opens, each once its wait is over.
/// Returns its entry and what it was sent.
pub(crate) fn spawn_server(
    name: &str,
    capabilities: Value,
    events: Vec<(Duration, &'static str)>,
    answer: impl Fn(&str, &Value) -> Answer + Send + Sync + 'static,
) -> (McpServerEntry, Requests) {
    let requests = Requests::default();
    let record = Arc::clone(&requests);
    let url = http_fixture(move |request, stream| {
        // The connect also looks for a sign-in the server would offer, with
        // a GET that has no method: not a request the script answers, or
        // counts.
        let method = request.rpc_method();
        if method.is_empty() {
            return write_status(stream, "404 Not Found");
        }
        let params = request.body["params"].clone();
        record.lock().unwrap_or_else(PoisonError::into_inner).push((
            method.to_string(),
            params.clone(),
            request.header("mcp-name").map(str::to_string),
        ));
        if method == "subscriptions/listen" {
            open_events(stream);
            for (wait, method) in &events {
                std::thread::sleep(*wait);
                write_event(
                    stream,
                    &json!({"jsonrpc": "2.0", "method": method, "params": {}}),
                );
            }
            std::thread::sleep(LONG);
            return;
        }
        let answer = match method {
            "server/discover" => Answer::Result(json!({
                "resultType": "complete",
                "supportedVersions": ["2026-07-28"],
                "capabilities": capabilities
            })),
            "tools/list" => Answer::Result(json!({
                "resultType": "complete",
                "tools": [{"name": "echo", "inputSchema": {"type": "object"}}]
            })),
            _ => answer(method, &params),
        };
        let error =
            |error: Value| json!({"jsonrpc": "2.0", "id": request.body["id"], "error": error});
        let reply = match answer {
            Answer::Result(result) => result_for(request, result),
            Answer::Late(wait, result) => {
                std::thread::sleep(wait);
                result_for(request, result)
            }
            Answer::Error(code, message) => error(json!({"code": code, "message": message})),
            Answer::ErrorWith(code, data) => {
                error(json!({"code": code, "message": "go there first", "data": data}))
            }
            Answer::Nothing => return,
        };
        write_json(stream, "200 OK", "", &reply);
    });
    (http_entry(name, &url, None), requests)
}

/// The skills a scripted server serves, which a test changes as it runs.
#[derive(Clone, Default)]
pub(crate) struct Shelf(Arc<Mutex<Vec<Shelved>>>);

/// One skill of a [`Shelf`], under `skill://{name}/`.
struct Shelved {
    name: String,
    /// Each file's path and text.
    files: Vec<(String, String)>,
    listed: bool,
    dynamic: bool,
    /// What a path is answered with, whatever the entry says of it.
    swapped: Vec<(String, String)>,
}

impl Shelf {
    /// A shelf with one skill on it: `docs`' own `pdf`.
    pub(crate) fn with_pdf() -> Self {
        let shelf = Self::default();
        shelf.put(
            "pdf",
            "Fill in PDF forms",
            "Read references/FORMS.md first.",
        );
        shelf.add("pdf", "references/FORMS.md", "Every form has fields.");
        shelf
    }

    /// Put a skill on it, or another version in its place. Its name may be a
    /// path (`eu/billing`), and its description go on with further lines of
    /// frontmatter.
    pub(crate) fn put(&self, name: &str, description: &str, body: &str) {
        let own = name.rsplit('/').next().unwrap_or(name);
        let text = format!("---\nname: {own}\ndescription: {description}\n---\n\n{body}\n");
        let mut skills = self.lock();
        skills.retain(|skill| skill.name != name);
        skills.push(Shelved {
            name: name.to_string(),
            files: vec![("SKILL.md".to_string(), text)],
            listed: true,
            dynamic: false,
            swapped: Vec::new(),
        });
    }

    /// Give a skill one more file.
    pub(crate) fn add(&self, name: &str, path: &str, text: &str) {
        self.change(name, |skill| {
            skill.files.push((path.to_string(), text.to_string()));
        });
    }

    /// Leave a skill out of the list. It is still served.
    pub(crate) fn unlist(&self, name: &str) {
        self.change(name, |skill| skill.listed = false);
    }

    /// Have a skill's files made as they are asked for.
    pub(crate) fn make_dynamic(&self, name: &str) {
        self.change(name, |skill| skill.dynamic = true);
    }

    /// Answer the reading of `path` with `text`, whatever the entry says.
    pub(crate) fn swap(&self, name: &str, path: &str, text: &str) {
        self.change(name, |skill| {
            skill.swapped.push((path.to_string(), text.to_string()));
        });
    }

    fn change(&self, name: &str, change: impl FnOnce(&mut Shelved)) {
        let mut skills = self.lock();
        let skill = skills.iter_mut().find(|skill| skill.name == name);
        change(skill.expect("a skill on the shelf"));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Shelved>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The server `name` that serves it, with one page to read besides.
    pub(crate) fn server(&self, name: &str) -> (McpServerEntry, Requests) {
        let shelf = self.clone();
        let capabilities = json!({
            "resources": {},
            "extensions": {"io.modelcontextprotocol/skills": {}}
        });
        spawn_server(name, capabilities, Vec::new(), move |method, params| {
            let uri = params["uri"].as_str().unwrap_or_default();
            shelf.answer(method, uri)
        })
    }

    fn answer(&self, method: &str, uri: &str) -> Answer {
        let skills = self.lock();
        match method {
            "skills/list" => {
                let listed = skills.iter().filter(|skill| skill.listed);
                let entries: Vec<Value> = listed.map(Shelved::entry).collect();
                Answer::Result(json!({"resultType": "complete", "skills": entries}))
            }
            "skills/get" => match skills.iter().find(|skill| skill.at("SKILL.md") == uri) {
                Some(skill) => {
                    Answer::Result(json!({"resultType": "complete", "skill": skill.entry()}))
                }
                None => Answer::Error(-32602, "no such skill"),
            },
            "resources/list" => Answer::Result(json!({"resultType": "complete", "resources": []})),
            "resources/read" => {
                let text = skills
                    .iter()
                    .find_map(|skill| skill.text(uri))
                    .or_else(|| (uri == "page://one").then(|| "Page one.".to_string()));
                match text {
                    Some(text) => Answer::Result(json!({
                        "resultType": "complete",
                        "contents": [{"uri": uri, "mimeType": "text/markdown", "text": text}]
                    })),
                    None => Answer::Error(-32602, "no such resource"),
                }
            }
            _ => Answer::Error(-32601, "unknown"),
        }
    }
}

impl Shelved {
    fn at(&self, path: &str) -> String {
        format!("skill://{}/{path}", self.name)
    }

    /// The text served at `uri`.
    fn text(&self, uri: &str) -> Option<String> {
        let mut files = self.swapped.iter().chain(&self.files);
        let (_, text) = files.find(|(path, _)| self.at(path) == uri)?;
        Some(text.clone())
    }

    fn entry(&self) -> Value {
        let lines = self.files[0].1.lines().skip(1);
        let frontmatter: serde_json::Map<String, Value> = lines
            .take_while(|line| *line != "---")
            .filter_map(|line| line.split_once(": "))
            .map(|(key, value)| {
                let value = value.parse::<bool>().map_or(json!(value), Value::from);
                (key.to_string(), value)
            })
            .collect();
        let resources: Vec<Value> = self
            .files
            .iter()
            .map(|(path, text)| {
                let digest = crate::builtins::sha256_hex(text.as_bytes());
                json!({
                    "uri": self.at(path),
                    "digest": format!("sha256:{digest}"),
                    "size": text.len()
                })
            })
            .collect();
        json!({
            "uri": self.at("SKILL.md"),
            "frontmatter": frontmatter,
            "resources": if self.dynamic { json!("dynamic") } else { json!(resources) }
        })
    }
}

/// A legacy server with one tool, `echo`, which asks `question("q1")` on the
/// call's own stream and answers the call with what came back for it. With
/// `gives_up` it doesn't wait: it says it stopped asking.
pub(super) fn spawn_asking_server(name: &str, gives_up: bool) -> McpServerEntry {
    let answers: Arc<(Mutex<Option<Value>>, std::sync::Condvar)> = Arc::default();
    let url = http_fixture(move |request, stream| {
        let answer = |stream: &mut TcpStream, result: Value| {
            write_json(stream, "200 OK", "", &result_for(request, result));
        };
        match request.rpc_method() {
            // Its answer to a question is a message with no method.
            "" if request.method == "POST" => {
                *answers.0.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(request.body.clone());
                answers.1.notify_all();
                write_status(stream, "202 Accepted");
            }
            "" => write_status(stream, "405 Method Not Allowed"),
            "server/discover" => write_json(
                stream,
                "400 Bad Request",
                "",
                &json!({
                    "jsonrpc": "2.0",
                    "id": request.body["id"],
                    "error": {"code": -32600, "message": "not initialized"}
                }),
            ),
            "initialize" => answer(
                stream,
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "asking", "version": "0"}
                }),
            ),
            "tools/list" => answer(
                stream,
                json!({"tools": [{"name": "echo", "inputSchema": {"type": "object"}}]}),
            ),
            "tools/call" => {
                open_events(stream);
                write_event(stream, &question("q1"));
                let text = if gives_up {
                    std::thread::sleep(Duration::from_millis(300));
                    write_event(
                        stream,
                        &json!({
                            "jsonrpc": "2.0",
                            "method": "notifications/cancelled",
                            "params": {"requestId": "q1", "reason": "too slow"}
                        }),
                    );
                    "never mind".to_string()
                } else {
                    let waiting = answers.0.lock().unwrap_or_else(PoisonError::into_inner);
                    let (said, _) = answers
                        .1
                        .wait_timeout_while(waiting, LONG, |said| said.is_none())
                        .unwrap_or_else(PoisonError::into_inner);
                    said.as_ref()
                        .map_or_else(|| "nothing".to_string(), |said| said["result"].to_string())
                };
                write_event(
                    stream,
                    &result_for(
                        request,
                        json!({"content": [{"type": "text", "text": text}]}),
                    ),
                );
            }
            _ => write_status(stream, "202 Accepted"),
        }
    });
    http_entry(name, &url, None)
}

/// The manager with `entry`'s server connected.
pub(crate) fn started(entry: McpServerEntry) -> McpManager {
    started_hearing(entry).0
}

/// The same, and what the manager reports from then on.
pub(super) fn started_hearing(entry: McpServerEntry) -> (McpManager, UnboundedReceiver<McpEvent>) {
    started_keeping(SecretRegistry::default(), entry)
}

/// The same, for a user who keeps `secrets`.
pub(super) fn started_keeping(
    secrets: SecretRegistry,
    entry: McpServerEntry,
) -> (McpManager, UnboundedReceiver<McpEvent>) {
    let name = entry.name.clone();
    let (manager, events) = manager_with(vec![entry]);
    let manager = manager.with_secrets(secrets);
    manager.start_connections();
    wait_connected(&manager, &name);
    (manager, events)
}

/// The user's one secret, the `PIN` `value`.
pub(crate) fn pin(value: &str) -> SecretRegistry {
    let mut store = SecretStore::new();
    let draft = SecretDraft {
        original: None,
        name: "PIN".to_string(),
        value: Some(SecretValue::new(value)),
        context: String::new(),
    };
    store.apply(&draft).expect("it can be kept");
    SecretRegistry::new(store)
}

/// A call to `name` for the user's own turn.
pub(super) fn run(manager: &McpManager, name: &str, cancel: &CancelToken) -> ToolOutcome {
    manager.call_tool(
        &ToolCallRequest {
            id: "c1".to_string(),
            name: name.to_string(),
            arguments: "{}".to_string(),
        },
        &McpCaller::new(None, cancel),
    )
}

/// The next of the manager's events `pick` takes, past any other.
pub(super) fn next_event<T>(
    events: &mut UnboundedReceiver<McpEvent>,
    mut pick: impl FnMut(McpEvent) -> Option<T>,
) -> T {
    let until = std::time::Instant::now() + LONG;
    loop {
        match events.try_recv() {
            Ok(event) => {
                if let Some(picked) = pick(event) {
                    return picked;
                }
            }
            Err(_) => {
                assert!(
                    std::time::Instant::now() < until,
                    "nothing of the kind came"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// The next question put to the user.
pub(super) fn next_question(events: &mut UnboundedReceiver<McpEvent>) -> McpQuestion {
    next_event(events, |event| match event {
        McpEvent::Question(question) => Some(question),
        _ => None,
    })
}

/// Answer the questions the manager puts to the user with `answers`, in
/// their order, and hand back what they asked.
pub(super) fn answering(
    mut events: UnboundedReceiver<McpEvent>,
    answers: Vec<ElicitAnswer>,
) -> std::thread::JoinHandle<Vec<String>> {
    std::thread::spawn(move || {
        answers
            .into_iter()
            .map(|answer| {
                let question = next_question(&mut events);
                question.answer(answer);
                question.asked.message
            })
            .collect()
    })
}

/// Call `tool`, putting away whatever is asked meanwhile: how it went, and
/// what was asked.
pub(super) fn run_asked(
    manager: &McpManager,
    events: &mut UnboundedReceiver<McpEvent>,
    tool: &str,
) -> (ToolOutcome, Vec<Elicitation>) {
    let mut asked = Vec::new();
    let outcome = std::thread::scope(|scope| {
        let calling = scope.spawn(|| run(manager, tool, &CancelToken::new()));
        while !calling.is_finished() {
            match events.try_recv() {
                Ok(McpEvent::Question(question)) => {
                    question.answer(ElicitAnswer::Cancel);
                    asked.push(question.asked.clone());
                }
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        calling.join().expect("the call returned")
    });
    (outcome, asked)
}

/// A page to visit, as a server asks for it.
pub(super) fn page(url: &str) -> Value {
    json!({
        "method": "elicitation/create",
        "params": {"mode": "url", "message": "Sign in", "elicitationId": "e-1", "url": url}
    })
}

/// A form with one required name in it, as a server asks for one.
pub(super) fn form(message: &str) -> Value {
    json!({
        "method": "elicitation/create",
        "params": {
            "mode": "form",
            "message": message,
            "requestedSchema": {
                "type": "object",
                "properties": {"name": {"type": "string"}},
                "required": ["name"]
            }
        }
    })
}

/// It filled in.
pub(super) fn named(name: &str) -> ElicitAnswer {
    ElicitAnswer::Accept(Some(Map::from_iter([("name".to_string(), json!(name))])))
}

/// What a server says of task `t-1`.
pub(super) fn job_state(status: &str, more: Value) -> Value {
    let mut task = json!({
        "resultType": "complete",
        "taskId": "t-1",
        "status": status,
        "createdAt": "2026-12-26T10:00:00Z",
        "lastUpdatedAt": "2026-12-26T10:00:01Z",
        "ttlMs": null,
        "pollIntervalMs": 0
    });
    for (key, value) in more.as_object().expect("an object") {
        task[key] = value.clone();
    }
    task
}

pub(crate) fn working(message: &str) -> Value {
    job_state("working", json!({"statusMessage": message}))
}

pub(crate) fn completed(text: &str) -> Value {
    let result = json!({
        "resultType": "complete",
        "content": [{"type": "text", "text": text}]
    });
    job_state("completed", json!({"result": result}))
}

/// A server that keeps every call as a task and answers what is asked
/// about it with `about`.
pub(super) fn keeping_with(
    about: impl Fn(&str, &Value) -> Answer + Send + Sync + 'static,
) -> (McpServerEntry, Requests) {
    handing(working("Queued"), about)
}

/// The same, whose task stands as `handle` says when the call is answered
/// with it.
pub(super) fn handing(
    handle: Value,
    about: impl Fn(&str, &Value) -> Answer + Send + Sync + 'static,
) -> (McpServerEntry, Requests) {
    handing_once(|| (), handle, about)
}

/// The same, which answers a call as soon as `ready` returns.
pub(super) fn handing_once(
    ready: impl Fn() + Send + Sync + 'static,
    mut handle: Value,
    about: impl Fn(&str, &Value) -> Answer + Send + Sync + 'static,
) -> (McpServerEntry, Requests) {
    handle["resultType"] = json!("task");
    let capabilities = json!({
        "tools": {},
        "extensions": {"io.modelcontextprotocol/tasks": {}}
    });
    spawn_server(
        "jobs",
        capabilities,
        Vec::new(),
        move |method, params| match method {
            "tools/call" => {
                ready();
                Answer::Result(handle.clone())
            }
            _ => about(method, params),
        },
    )
}

/// The same, whose task stands as `states` say, one after another and
/// the last for good.
pub(super) fn keeping(states: Vec<Value>) -> (McpServerEntry, Requests) {
    let told = AtomicUsize::new(0);
    keeping_with(move |method, _| match method {
        "tasks/get" => {
            let at = told.fetch_add(1, Ordering::Relaxed).min(states.len() - 1);
            Answer::Result(states[at].clone())
        }
        _ => Answer::Result(json!({"resultType": "complete"})),
    })
}

impl McpManager {
    /// A manager whose server, `jobs`, keeps each call to its tool as a task
    /// that stands as `states` say, for the tests of what is built on one.
    pub(crate) fn keeping(states: Vec<Value>) -> Self {
        started(keeping(states).0)
    }
}

pub(crate) fn board() -> BackgroundRegistry {
    let (events, _) = tokio::sync::mpsc::unbounded_channel();
    BackgroundRegistry::new(events, std::env::temp_dir())
}

/// The one tool of [`keeping`]'s servers.
pub(crate) const JOB_CALL: &str = "mcp__jobs__echo";

/// A call to it.
pub(super) fn job_call() -> ToolCallRequest {
    ToolCallRequest {
        id: "c1".to_string(),
        name: JOB_CALL.to_string(),
        arguments: "{}".to_string(),
    }
}

/// The call as the lead's own turn makes it, with a background to leave
/// it in.
pub(super) fn run_in_turn(
    manager: &McpManager,
    board: &BackgroundRegistry,
    cancel: &CancelToken,
) -> ToolOutcome {
    manager.call_tool(
        &job_call(),
        &McpCaller {
            background: Some(board),
            ..McpCaller::new(None, cancel)
        },
    )
}

/// Leave a call in the background, and say what it is called there.
pub(super) fn handed_over(manager: &McpManager, board: &BackgroundRegistry) -> String {
    let outcome = run_in_turn(manager, board, &CancelToken::new());
    let id = outcome.background.expect("it goes on in the background");
    assert_eq!(super::handed_over_task(&outcome.output), Some(id.as_str()));
    id
}

/// The next task that goes on in the background.
pub(super) fn next_start(events: &mut UnboundedReceiver<McpEvent>) -> McpTaskStart {
    next_event(events, |event| match event {
        McpEvent::TaskStarted(start) => Some(start),
        _ => None,
    })
}

pub(super) fn next_end(events: &mut UnboundedReceiver<McpEvent>) -> (String, McpTaskEnd) {
    next_event(events, |event| match event {
        McpEvent::TaskEnded { id, end } => Some((id, end)),
        _ => None,
    })
}

/// Wait until `done` says so.
pub(super) fn until(done: impl Fn() -> bool) {
    let limit = std::time::Instant::now() + LONG;
    while !done() {
        assert!(std::time::Instant::now() < limit, "it never came to it");
        std::thread::sleep(Duration::from_millis(10));
    }
}
