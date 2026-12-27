//! The scripted servers the manager's tests connect to, each on a real
//! socket.

use std::net::TcpStream;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::mcp::{ElicitAnswer, McpServerEntry};
use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};
use crate::stream::CancelToken;

use super::super::question::McpQuestion;
use super::super::transport::fixture::{
    LONG, http_fixture, open_events, question, result_for, write_event, write_json, write_status,
};
use super::tests::{http_entry, manager_with, wait_connected};
use super::{McpCaller, McpEvent, McpManager};
use crate::llm::tools::{ToolCallRequest, ToolOutcome};

/// What a scripted server says to one request.
pub(crate) enum Answer {
    Result(Value),
    Error(i64, &'static str),
    /// An error with something to say about it.
    ErrorWith(i64, Value),
    /// The result, but not before this long.
    Late(Duration, Value),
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
        };
        write_json(stream, "200 OK", "", &reply);
    });
    (http_entry(name, &url, None), requests)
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
pub(super) fn started(entry: McpServerEntry) -> McpManager {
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
pub(super) fn pin(value: &str) -> SecretRegistry {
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

/// Wait until `done` says so.
pub(super) fn until(done: impl Fn() -> bool) {
    let limit = std::time::Instant::now() + LONG;
    while !done() {
        assert!(std::time::Instant::now() < limit, "it never came to it");
        std::thread::sleep(Duration::from_millis(10));
    }
}
