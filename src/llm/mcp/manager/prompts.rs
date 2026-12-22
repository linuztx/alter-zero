//! The manager's side of MCP prompts (`docs/extensions/mcp-prompts.md`): the
//! servers' prompts for the slash commands made of them, and one prompt's
//! text fetched when its command is run.

use crate::mcp::{McpPromptServer, McpServerStatus, parse_prompt_result, prompt_params};
use crate::stream::CancelToken;

use super::{McpManager, Unanswered, call_once};
use crate::llm::mcp::transport::TransportError;

/// How much of a server's own error message is repeated: it is read in one
/// notice, and some hand back a whole validation report.
const MAX_ERROR_CHARS: usize = 400;

/// Why a prompt's text couldn't be had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptError {
    /// The user gave it up: nothing to say.
    Cancelled,
    /// Everything else, in words for the user.
    Failed(String),
}

impl McpManager {
    /// Every configured server as far as its prompts go, in the order `/mcp`
    /// lists them — what [`crate::mcp::McpPrompts`] makes the slash commands
    /// from. One still reading its list for the first time is still
    /// connecting: "it has no such prompt" isn't known yet.
    #[must_use]
    pub fn prompt_servers(&self) -> Vec<McpPromptServer> {
        self.lock()
            .servers
            .iter()
            .map(|server| {
                let reading = server.prompts_relisting.running && server.prompts.is_empty();
                McpPromptServer {
                    name: server.entry.name.clone(),
                    status: match &server.status {
                        McpServerStatus::Connected if reading => McpServerStatus::Pending,
                        status => status.clone(),
                    },
                    prompts: server.prompts.clone(),
                }
            })
            .collect()
    }

    /// Fetch one prompt's text (`prompts/get`), waiting for it: a worker's
    /// call, never the event loop's. It goes the way a tool call does
    /// (`McpManager::send`), under a tool call's budget; what comes back is
    /// worded for the user, who asked, where a tool call's failure is worded
    /// for the model.
    pub fn get_prompt(
        &self,
        server: &str,
        prompt: &str,
        arguments: &[(String, String)],
        cancel: &CancelToken,
    ) -> Result<String, PromptError> {
        let failed = |why: String| Err(PromptError::Failed(why));
        let route = {
            let inner = self.lock();
            if !inner.active {
                return failed("MCP is off — /settings".to_string());
            }
            inner
                .servers
                .iter()
                .find(|entry| entry.entry.name == server)
                .and_then(|entry| entry.route(inner.auth_path.as_ref(), inner.tool_timeout))
        };
        let Some(route) = route else {
            return failed(format!("{server} is not connected — /mcp"));
        };
        let params = |state: Option<&str>| prompt_params(prompt, arguments, state);
        let result = self.send(&route, cancel, &mut |transport| {
            call_once(transport, "prompts/get", &params, route.timeout, cancel)
        });
        match result {
            Ok(result) => parse_prompt_result(&result).map_err(PromptError::Failed),
            Err(Unanswered::Cancelled) => Err(PromptError::Cancelled),
            Err(Unanswered::RefreshFailed(detail)) => failed(format!(
                "{server}'s sign-in couldn't be renewed ({detail}) — try again in a moment"
            )),
            Err(Unanswered::NeedsAuth) => failed(format!("{server} needs authentication — /mcp")),
            Err(Unanswered::Stopped {
                detail,
                restarting: true,
            }) => failed(format!(
                "{server} stopped ({detail}) and is being restarted — try again in a moment"
            )),
            Err(Unanswered::Stopped {
                detail,
                restarting: false,
            }) => failed(format!(
                "{server} stopped again ({detail}) — check it in /mcp"
            )),
            // The server's own words: it knows which argument it didn't like.
            Err(Unanswered::Failed(TransportError::Rpc(error))) => {
                let message = crate::llm::tools::flatten_one_line(&error.message);
                failed(if message.is_empty() {
                    format!("the server gave error {}", error.code)
                } else if message.chars().count() > MAX_ERROR_CHARS {
                    let head: String = message.chars().take(MAX_ERROR_CHARS - 1).collect();
                    format!("{}…", head.trim_end())
                } else {
                    message
                })
            }
            Err(Unanswered::Failed(error)) => failed(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use super::super::tests::{
        TokenMode, http_entry, manager_with, oauth_manager, seed_tokens, spawn_oauth_fixture,
        wait_connected, wait_status,
    };
    use super::*;
    use crate::llm::mcp::McpEvent;

    /// What the scripted server says to one request.
    enum Answer {
        Result(Value),
        Error(i64, &'static str),
        /// The result, but not before this long.
        Late(Duration, Value),
    }

    /// Every request the scripted server was sent: its method, its params
    /// and its `Mcp-Name` header.
    type Seen = Arc<Mutex<Vec<(String, Value, Option<String>)>>>;

    fn seen(seen: &Seen, method: &str) -> Vec<Value> {
        seen.lock()
            .unwrap()
            .iter()
            .filter(|(asked, ..)| asked == method)
            .map(|(_, params, _)| params.clone())
            .collect()
    }

    /// Read one HTTP request, its body as JSON.
    fn read_request(stream: &TcpStream) -> Option<(Value, Option<String>)> {
        let mut reader = BufReader::new(stream.try_clone().ok()?);
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let (mut length, mut name) = (0usize, None);
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                break;
            }
            let Some((key, value)) = header.split_once(':') else {
                continue;
            };
            match key.to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap_or(0),
                "mcp-name" => name = Some(value.trim().to_string()),
                _ => {}
            }
        }
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).ok()?;
        Some((serde_json::from_slice(&body).unwrap_or_default(), name))
    }

    /// A 2026-07-28 server on a real socket with `capabilities` and one tool,
    /// everything else answered by `answer`, each request on a thread of its
    /// own. `events` go out on the change stream the client opens, each once
    /// its wait is over. Returns its entry and what it was sent.
    fn spawn_server(
        name: &str,
        capabilities: Value,
        events: Vec<(Duration, &'static str)>,
        answer: impl Fn(&str, &Value) -> Answer + Send + Sync + 'static,
    ) -> (crate::mcp::McpServerEntry, Seen) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!(
            "http://127.0.0.1:{}/mcp",
            listener.local_addr().unwrap().port()
        );
        let requests = Seen::default();
        let record = Arc::clone(&requests);
        let answer = Arc::new(answer);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let (record, answer) = (Arc::clone(&record), Arc::clone(&answer));
                let (capabilities, events) = (capabilities.clone(), events.clone());
                std::thread::spawn(move || {
                    let Some((request, name)) = read_request(&stream) else {
                        return;
                    };
                    // The connect also looks for a sign-in the server would
                    // offer, with a GET that has no method: not a request
                    // the script answers, or counts.
                    let Some(method) = request["method"].as_str().map(str::to_string) else {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                        return;
                    };
                    let id = request["id"].clone();
                    let params = request["params"].clone();
                    record
                        .lock()
                        .unwrap()
                        .push((method.clone(), params.clone(), name));
                    if method == "subscriptions/listen" {
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n",
                        );
                        for (wait, method) in events {
                            std::thread::sleep(wait);
                            let event = json!({"jsonrpc": "2.0", "method": method, "params": {}});
                            let _ = stream.write_all(format!("data: {event}\n\n").as_bytes());
                        }
                        std::thread::sleep(Duration::from_secs(10));
                        return;
                    }
                    let answer = match method.as_str() {
                        "server/discover" => Answer::Result(json!({
                            "resultType": "complete",
                            "supportedVersions": ["2026-07-28"],
                            "capabilities": capabilities
                        })),
                        "tools/list" => Answer::Result(json!({
                            "resultType": "complete",
                            "tools": [{"name": "echo", "inputSchema": {"type": "object"}}]
                        })),
                        _ => answer(&method, &params),
                    };
                    let reply = match answer {
                        Answer::Result(result) => {
                            json!({"jsonrpc": "2.0", "id": id, "result": result})
                        }
                        Answer::Late(wait, result) => {
                            std::thread::sleep(wait);
                            json!({"jsonrpc": "2.0", "id": id, "result": result})
                        }
                        Answer::Error(code, message) => json!({
                            "jsonrpc": "2.0", "id": id,
                            "error": {"code": code, "message": message}
                        }),
                    }
                    .to_string();
                    let _ = stream.write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                            reply.len()
                        )
                        .as_bytes(),
                    );
                });
            }
        });
        (http_entry(name, &url, None), requests)
    }

    fn listing(names: &[&str]) -> Value {
        let prompts: Vec<Value> = names.iter().map(|name| json!({"name": name})).collect();
        json!({"resultType": "complete", "prompts": prompts})
    }

    fn text(text: &str) -> Value {
        json!({
            "resultType": "complete",
            "messages": [{"role": "user", "content": {"type": "text", "text": text}}]
        })
    }

    fn names(manager: &McpManager, server: &str) -> Vec<String> {
        manager
            .prompt_servers()
            .into_iter()
            .find(|entry| entry.name == server)
            .expect("declared")
            .prompts
            .into_iter()
            .map(|prompt| prompt.name)
            .collect()
    }

    fn wait_for_prompts(manager: &McpManager, server: &str, wanted: &[&str]) {
        for _ in 0..200 {
            if names(manager, server) == wanted {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!(
            "{server} never offered {wanted:?} (has {:?})",
            names(manager, server)
        );
    }

    fn started(entry: crate::mcp::McpServerEntry) -> McpManager {
        let name = entry.name.clone();
        let (manager, _rx) = manager_with(vec![entry]);
        manager.start_connections();
        wait_connected(&manager, &name);
        manager
    }

    #[test]
    fn a_connected_servers_prompts_are_listed_every_page() {
        let (entry, requests) = spawn_server(
            "docs",
            json!({"tools": {}, "prompts": {}}),
            Vec::new(),
            |method, params| match (method, params["cursor"].as_str()) {
                ("prompts/list", None) => {
                    let mut page = listing(&["one", "two"]);
                    page["nextCursor"] = json!("next");
                    Answer::Result(page)
                }
                // A prompt a later page lists again is the same prompt.
                ("prompts/list", Some("next")) => Answer::Result(listing(&["two", "three"])),
                _ => Answer::Error(-32601, "unknown"),
            },
        );
        let manager = started(entry);
        wait_for_prompts(&manager, "docs", &["one", "two", "three"]);
        let snapshot = &manager.snapshot()[0];
        assert_eq!(snapshot.prompts.len(), 3);
        assert_eq!(snapshot.prompts_error, None);
        assert_eq!(snapshot.tools.len(), 1);
        assert_eq!(
            manager.prompt_servers()[0].status,
            McpServerStatus::Connected
        );
        assert_eq!(seen(&requests, "prompts/list").len(), 2);
        manager.shutdown();
    }

    /// Only a server that declares prompts is asked for them: one that
    /// doesn't has nothing to say, and may call the question an error.
    #[test]
    fn a_server_that_declares_no_prompts_is_never_asked() {
        let (entry, requests) = spawn_server("plain", json!({"tools": {}}), Vec::new(), |_, _| {
            Answer::Error(-32601, "unknown")
        });
        let manager = started(entry);
        std::thread::sleep(Duration::from_millis(200));
        assert!(names(&manager, "plain").is_empty());
        assert!(seen(&requests, "prompts/list").is_empty());
        assert_eq!(manager.snapshot()[0].prompts_error, None);
        manager.shutdown();
    }

    #[test]
    fn a_server_that_cannot_list_its_prompts_keeps_its_tools() {
        let (entry, _) = spawn_server(
            "docs",
            json!({"tools": {}, "prompts": {}}),
            Vec::new(),
            |_, _| Answer::Error(-32603, "the prompts are on fire"),
        );
        let manager = started(entry);
        for _ in 0..200 {
            if manager.snapshot()[0].prompts_error.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let snapshot = &manager.snapshot()[0];
        assert_eq!(snapshot.status, McpServerStatus::Connected);
        assert_eq!(snapshot.tools.len(), 1);
        assert!(snapshot.prompts.is_empty());
        let error = snapshot.prompts_error.as_deref().unwrap_or_default();
        assert!(error.contains("the prompts are on fire"), "{error}");
        manager.shutdown();
    }

    /// The tools are offered while the prompts are still being read, and
    /// until they are the server is "still connecting" as far as a typed
    /// command goes.
    #[test]
    fn a_servers_tools_never_wait_for_its_prompts() {
        let (entry, _) = spawn_server(
            "slow",
            json!({"tools": {}, "prompts": {}}),
            Vec::new(),
            |_, _| Answer::Late(Duration::from_millis(1200), listing(&["help"])),
        );
        let manager = started(entry);
        assert!(manager.has_tools());
        assert_eq!(manager.prompt_servers()[0].status, McpServerStatus::Pending);
        wait_for_prompts(&manager, "slow", &["help"]);
        assert_eq!(
            manager.prompt_servers()[0].status,
            McpServerStatus::Connected
        );
        manager.shutdown();
    }

    /// A server that says its prompts changed is listed again — asked for
    /// that notice by name, since a 2026-07-28 server may not send one it
    /// was not asked for — and its tools are left alone.
    #[test]
    fn a_server_announcing_new_prompts_is_listed_again() {
        let lists = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (entry, requests) = spawn_server(
            "live",
            json!({"tools": {}, "prompts": {"listChanged": true}}),
            vec![(
                Duration::from_millis(300),
                "notifications/prompts/list_changed",
            )],
            move |_, _| {
                let first = lists.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
                Answer::Result(listing(if first { &["one"] } else { &["one", "two"] }))
            },
        );
        let manager = started(entry);
        wait_for_prompts(&manager, "live", &["one", "two"]);
        let listens = seen(&requests, "subscriptions/listen");
        assert_eq!(
            listens[0]["notifications"],
            json!({"promptsListChanged": true})
        );
        assert_eq!(seen(&requests, "tools/list").len(), 1);
        manager.shutdown();
    }

    /// A reconnect while the first listing is still out starts one of its
    /// own: the one it superseded never comes back to say it is done.
    #[test]
    fn a_reconnect_lists_the_prompts_again() {
        let lists = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (entry, requests) = spawn_server(
            "docs",
            json!({"tools": {}, "prompts": {}}),
            Vec::new(),
            move |_, _| {
                if lists.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    Answer::Late(Duration::from_secs(3), listing(&["old"]))
                } else {
                    Answer::Result(listing(&["new"]))
                }
            },
        );
        let manager = started(entry);
        for _ in 0..200 {
            if !seen(&requests, "prompts/list").is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        manager.reconnect("docs");
        wait_for_prompts(&manager, "docs", &["new"]);
        manager.shutdown();
    }

    // ===== prompts/get =====

    fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn a_prompt_is_fetched_with_its_arguments() {
        let (entry, requests) = spawn_server(
            "docs",
            json!({"tools": {}, "prompts": {}}),
            Vec::new(),
            |method, params| match method {
                "prompts/list" => Answer::Result(listing(&["weather"])),
                "prompts/get" => Answer::Result(text(&format!(
                    "What's the weather in {}?",
                    params["arguments"]["city"].as_str().unwrap_or("nowhere")
                ))),
                _ => Answer::Error(-32601, "unknown"),
            },
        );
        let manager = started(entry);
        assert_eq!(
            manager.get_prompt(
                "docs",
                "weather",
                &pairs(&[("city", "Paris")]),
                &CancelToken::new()
            ),
            Ok("What's the weather in Paris?".to_string())
        );
        let requests = requests.lock().unwrap();
        let (_, params, name) = requests
            .iter()
            .find(|(method, ..)| method == "prompts/get")
            .expect("asked");
        assert_eq!(params["name"], "weather");
        assert_eq!(params["arguments"], json!({"city": "Paris"}));
        // The spec's header for a gateway to route on.
        assert_eq!(name.as_deref(), Some("weather"));
        drop(requests);
        manager.shutdown();
    }

    /// What the server says is what the user is told: it names the argument
    /// it didn't like, which nothing here could.
    #[test]
    fn a_refusal_is_told_in_the_servers_words() {
        let (entry, _) = spawn_server(
            "docs",
            json!({"tools": {}, "prompts": {}}),
            Vec::new(),
            |method, params| match (method, params["name"].as_str()) {
                ("prompts/list", _) => Answer::Result(listing(&[])),
                (_, Some("silent")) => Answer::Error(-32603, "  "),
                (_, Some("empty")) => Answer::Result(text("")),
                _ => Answer::Error(
                    -32602,
                    "Invalid arguments for prompt weather: [\n  {\n    \"path\": [\"city\"]\n  }\n]",
                ),
            },
        );
        let manager = started(entry);
        let failure =
            |prompt: &str| match manager.get_prompt("docs", prompt, &[], &CancelToken::new()) {
                Err(PromptError::Failed(why)) => why,
                other => panic!("{prompt}: {other:?}"),
            };
        // On one line, whatever it was laid out as.
        assert_eq!(
            failure("weather"),
            "Invalid arguments for prompt weather: [ { \"path\": [\"city\"] } ]"
        );
        assert_eq!(failure("silent"), "the server gave error -32603");
        assert_eq!(failure("empty"), "the prompt has no text");
        manager.shutdown();
    }

    #[test]
    fn a_prompt_asked_to_wait_is_asked_for_again() {
        let (entry, requests) = spawn_server(
            "busy",
            json!({"tools": {}, "prompts": {}}),
            Vec::new(),
            |method, params| match (method, params["requestState"].as_str()) {
                ("prompts/list", _) => Answer::Result(listing(&["help"])),
                (_, Some("busy-1")) => Answer::Result(text("done after retry")),
                _ => Answer::Result(
                    json!({"resultType": "input_required", "requestState": "busy-1"}),
                ),
            },
        );
        let manager = started(entry);
        assert_eq!(
            manager.get_prompt("busy", "help", &[], &CancelToken::new()),
            Ok("done after retry".to_string())
        );
        let asked = seen(&requests, "prompts/get");
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[1]["arguments"], json!({}));
        manager.shutdown();
    }

    /// Esc while the server thinks: the fetch lets go at once.
    #[test]
    fn a_fetch_given_up_returns_at_once() {
        let (entry, _) = spawn_server(
            "slow",
            json!({"tools": {}, "prompts": {}}),
            Vec::new(),
            |method, _| match method {
                "prompts/list" => Answer::Result(listing(&["help"])),
                "prompts/get" => Answer::Late(Duration::from_secs(5), text("too late")),
                _ => Answer::Error(-32601, "unknown"),
            },
        );
        let manager = started(entry);
        let cancel = CancelToken::new();
        let canceller = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            canceller.cancel();
        });
        let asked = Instant::now();
        assert_eq!(
            manager.get_prompt("slow", "help", &[], &cancel),
            Err(PromptError::Cancelled)
        );
        assert!(asked.elapsed() < Duration::from_secs(2));
        manager.shutdown();
    }

    /// A prompt goes through a tool call's own path, so an access token that
    /// expired mid-session renews itself for either.
    #[test]
    fn a_prompt_renews_an_expired_token() {
        let dir = tempfile::tempdir().unwrap();
        let auth_path = dir.path().join("mcp-auth.json");
        let fixture = spawn_oauth_fixture(TokenMode::Rotate);
        seed_tokens(&auth_path, &fixture, None);
        let manager = oauth_manager(&fixture, &auth_path);
        manager.start_connections();
        wait_connected(&manager, "fix");
        fixture
            .required
            .store(2, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            manager.get_prompt("fix", "help", &[], &CancelToken::new()),
            Ok("authed prompt".to_string())
        );
        manager.shutdown();
    }

    #[test]
    fn a_prompt_refused_for_good_asks_for_a_sign_in() {
        let dir = tempfile::tempdir().unwrap();
        let auth_path = dir.path().join("mcp-auth.json");
        let fixture = spawn_oauth_fixture(TokenMode::InvalidGrant);
        seed_tokens(&auth_path, &fixture, None);
        let manager = oauth_manager(&fixture, &auth_path);
        manager.start_connections();
        wait_connected(&manager, "fix");
        fixture
            .required
            .store(2, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            manager.get_prompt("fix", "help", &[], &CancelToken::new()),
            Err(PromptError::Failed(
                "fix needs authentication — /mcp".to_string()
            ))
        );
        wait_status(&manager, "fix", |status| {
            *status == McpServerStatus::NeedsAuth
        });
        // And a server that isn't connected is refused before anything is
        // sent to it.
        assert_eq!(
            manager.get_prompt("fix", "help", &[], &CancelToken::new()),
            Err(PromptError::Failed(
                "fix is not connected — /mcp".to_string()
            ))
        );
        manager.shutdown();
    }

    /// A stdio server that dies under a prompt is restarted, as one that dies
    /// under a tool call is.
    #[cfg(unix)]
    #[test]
    fn a_server_that_dies_under_a_prompt_is_restarted() {
        let script = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"server/discover"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"prompts":{}}}}\n' "$id" ;;
    *'"prompts/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"resultType":"complete","prompts":[{"name":"help"}]}}\n' "$id" ;;
    *'"prompts/get"'*) exit 3 ;;
  esac
done
"#;
        let mut entry = http_entry("crashy", "https://unused.test/mcp", None);
        entry.config = crate::mcp::McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec!["-c".to_string(), script.to_string()],
            env: Default::default(),
            cwd: None,
        };
        let manager = started(entry);
        wait_for_prompts(&manager, "crashy", &["help"]);
        let Err(PromptError::Failed(why)) =
            manager.get_prompt("crashy", "help", &[], &CancelToken::new())
        else {
            panic!("the server is gone");
        };
        assert!(
            why.starts_with("crashy stopped (") && why.ends_with("try again in a moment"),
            "{why}"
        );
        wait_connected(&manager, "crashy");
        wait_for_prompts(&manager, "crashy", &["help"]);
        // Again so soon is a crash loop, and stays down.
        let Err(PromptError::Failed(why)) =
            manager.get_prompt("crashy", "help", &[], &CancelToken::new())
        else {
            panic!("the server is gone");
        };
        assert!(why.ends_with("check it in /mcp"), "{why}");
        manager.shutdown();
    }

    /// A server that never says what prompts it has is stopped as promptly as
    /// any other: the listing gives its connection up instead of keeping it,
    /// and the server's process, past a quit.
    #[cfg(unix)]
    #[test]
    fn a_server_still_being_asked_for_its_prompts_is_stopped() {
        let dir = tempfile::tempdir().expect("tempdir");
        for quits in [true, false] {
            let asked = dir.path().join(format!("asked-{quits}"));
            let script = format!(
                r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"server/discover"'*)
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{{"prompts":{{}}}}}}}}\n' "$id" ;;
    *'"prompts/list"'*) echo "pid $$" > '{asked}' ;;
  esac
done
"#,
                asked = asked.display()
            );
            let mut entry = http_entry("mute", "https://unused.test/mcp", None);
            entry.config = crate::mcp::McpServerConfig::Stdio {
                command: "sh".to_string(),
                args: vec!["-c".to_string(), script],
                env: Default::default(),
                cwd: None,
            };
            let manager = started(entry);
            let mut pid = None;
            for _ in 0..500 {
                pid = std::fs::read_to_string(&asked)
                    .ok()
                    .and_then(|text| text.strip_prefix("pid ")?.trim().parse().ok())
                    .and_then(rustix::process::Pid::from_raw);
                if pid.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let pid = pid.expect("the server was asked for its prompts");
            if quits {
                manager.shutdown();
            } else {
                manager.set_disabled("mute", true).expect("nothing to save");
                // The listing holds the connection last, and drops it on its
                // own thread.
                for _ in 0..200 {
                    if rustix::process::test_kill_process(pid).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            assert!(
                rustix::process::test_kill_process(pid).is_err(),
                "still running (quits: {quits})"
            );
        }
    }

    #[test]
    fn nothing_is_fetched_while_mcp_is_off() {
        let (entry, requests) = spawn_server(
            "docs",
            json!({"tools": {}, "prompts": {}}),
            Vec::new(),
            |_, _| Answer::Result(listing(&["help"])),
        );
        let (manager, mut rx) = manager_with(vec![entry]);
        manager.start_connections();
        wait_connected(&manager, "docs");
        wait_for_prompts(&manager, "docs", &["help"]);
        assert!(matches!(rx.try_recv(), Ok(McpEvent::Changed)));
        manager.set_active(false);
        assert_eq!(manager.prompt_servers()[0].status, McpServerStatus::Off);
        assert!(names(&manager, "docs").is_empty());
        assert_eq!(
            manager.get_prompt("docs", "help", &[], &CancelToken::new()),
            Err(PromptError::Failed("MCP is off — /settings".to_string()))
        );
        assert!(seen(&requests, "prompts/get").is_empty());
        manager.shutdown();
    }
}
