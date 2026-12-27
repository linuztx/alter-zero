//! The scripted servers the manager's tests connect to, each on a real
//! socket.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use crate::mcp::McpServerEntry;

use super::super::transport::fixture::{
    LONG, http_fixture, open_events, result_for, write_event, write_json, write_status,
};
use super::McpManager;
use super::tests::{http_entry, manager_with, wait_connected};

/// What a scripted server says to one request.
pub(crate) enum Answer {
    Result(Value),
    Error(i64, &'static str),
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
        };
        write_json(stream, "200 OK", "", &reply);
    });
    (http_entry(name, &url, None), requests)
}

/// The manager with `entry`'s server connected.
pub(super) fn started(entry: McpServerEntry) -> McpManager {
    let name = entry.name.clone();
    let (manager, _) = manager_with(vec![entry]);
    manager.start_connections();
    wait_connected(&manager, &name);
    manager
}

/// Wait until `done` says so.
pub(super) fn until(done: impl Fn() -> bool) {
    let limit = std::time::Instant::now() + LONG;
    while !done() {
        assert!(std::time::Instant::now() < limit, "it never came to it");
        std::thread::sleep(Duration::from_millis(10));
    }
}
