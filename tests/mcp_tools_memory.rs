//! What an MCP server's tools weigh in a session that is only open
//! (`docs/performance/memory.md`, `docs/extensions/mcp.md`).
//!
//! A connected server's tools are kept for as long as the session is open,
//! so what they weigh once it is connected is what the idle app weighs. Each
//! tool's schema was kept as two `serde_json::Value` trees, the manager's
//! and the deferred catalog's, nine times its text apiece; the whole listing
//! was built as another on the thread that reads the server, whose arena
//! keeps the room; and all of them were copied once more for the `/mcp`
//! page, closed or not, at every one of the lists a server is asked for
//! after it connects.
//!
//! This connects the real manager to a scripted server of 400 tools and does
//! on each of its events what the event loop does: a snapshot, and a backend
//! built afresh when the tools it offers moved. A listing of 384 KB left
//! 9.8 to 13.0 MB behind before (seven runs), **25 to 34 times its text**,
//! and 1.5 MB after (twelve), four times: the tools themselves, held twice
//! as text, and what reading the listing left. The gate is six copies.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use alter_zero::llm::mcp::{McpEvent, McpManager, McpSources};
use alter_zero::llm::{LlmBackend, ModelConfig};
use alter_zero::mcp::{McpScope, McpServerConfig, McpServerEntry, McpServerStatus};
use alter_zero::stream::ReplySource;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

/// The process's resident heap, stacks and arenas in bytes: what it
/// allocated, without the pages of its own code a first call maps in. `None`
/// without `/proc`.
fn anonymous_bytes() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("RssAnon:"))?;
    let kib: usize = line.trim().trim_end_matches(" kB").trim().parse().ok()?;
    Some(kib * 1024)
}

/// Answers every request by its method, whatever order they come in, each on
/// a line of its own: the tools from `$1`, the prompts from `$2` and the
/// resources from `$3`, files that hold a result and no newline.
const SERVER: &str = r#"
answer() { printf '{"jsonrpc":"2.0","id":%s,"result":' "$id"; cat; printf '}\n'; }
while read -r line; do
  id=${line#*\"id\":}; id=${id%%[,\}]*}
  case $line in
    *'"method":"initialize"'*) printf '{"protocolVersion":"2025-06-18","capabilities":{"tools":{},"prompts":{},"resources":{}},"serverInfo":{"name":"big","version":"1"}}' | answer ;;
    *'"method":"tools/list"'*) answer < "$1" ;;
    *'"method":"prompts/list"'*) answer < "$2" ;;
    *'"method":"resources/list"'*) answer < "$3" ;;
    *'"method":"resources/templates/list"'*) printf '{"resourceTemplates":[]}' | answer ;;
    *'"method":"notifications/'*) ;;
    *) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"Method not found"}}\n' "$id" ;;
  esac
done
"#;

/// One tool as a server of an issue tracker lists it.
fn tool(index: usize) -> Value {
    json!({
        "name": format!("tool_number_{index:03}"),
        "description": format!(
            "Does thing number {index} to a repository. Use it when the user asks about item \
             {index}, and prefer the narrower tools beside it when one of them fits better."
        ),
        "inputSchema": {
            "$schema": "http://json-schema.org/draft-07/schema#",
            "type": "object",
            "properties": {
                "owner": {"type": "string", "description": "Repository owner, an account or an organization name"},
                "repo": {"type": "string", "description": "Repository name, without the .git suffix"},
                "query": {"type": "string", "description": format!("What to look for in case {index}")},
                "page": {"type": "number", "description": "Page number (min 1)", "minimum": 1},
                "perPage": {"type": "number", "description": "Results per page (min 1, max 100)", "minimum": 1, "maximum": 100},
                "state": {"type": "string", "enum": ["open", "closed", "all"], "description": "Which state to filter by"},
                "labels": {"type": "array", "items": {"type": "string"}, "description": "Labels to filter by"}
            },
            "required": ["owner", "repo"],
            "additionalProperties": false
        }
    })
}

/// Write the lists of a server with `tools` tools to `dir`, a tool at a time
/// so that nothing the size of the listing is left here for the measured
/// connect to reuse. Returns the tools listing's length.
fn write_lists(dir: &Path, tools: usize) -> usize {
    use std::io::Write;
    std::fs::create_dir_all(dir).expect("dir");
    let mut out = std::fs::File::create(dir.join("tools.json")).expect("create");
    write!(out, r#"{{"tools":["#).expect("write");
    for index in 0..tools {
        let comma = if index == 0 { "" } else { "," };
        write!(out, "{comma}{}", tool(index)).expect("write");
    }
    write!(out, "]}}").expect("write");
    let prompts: Vec<Value> = (0..20)
        .map(|i| json!({"name": format!("prompt_{i}"), "description": "Writes something up"}))
        .collect();
    let resources: Vec<Value> = (0..20)
        .map(|i| json!({"uri": format!("file:///docs/{i}.md"), "name": format!("{i}.md")}))
        .collect();
    for (name, list) in [
        ("prompts.json", json!({"prompts": prompts})),
        ("resources.json", json!({"resources": resources})),
    ] {
        std::fs::write(dir.join(name), list.to_string()).expect("write");
    }
    std::fs::metadata(dir.join("tools.json"))
        .expect("stat")
        .len() as usize
}

/// A manager over the scripted server that serves `dir`'s lists.
fn manager(dir: &Path) -> (McpManager, UnboundedReceiver<McpEvent>) {
    let (sent, events) = tokio::sync::mpsc::unbounded_channel();
    let file = |name: &str| dir.join(name).display().to_string();
    let manager = McpManager::new(
        sent,
        McpSources {
            entries: vec![McpServerEntry {
                name: "big".to_string(),
                config: McpServerConfig::Stdio {
                    command: "sh".to_string(),
                    args: vec![
                        "-c".to_string(),
                        SERVER.to_string(),
                        "sh".to_string(),
                        file("tools.json"),
                        file("prompts.json"),
                        file("resources.json"),
                    ],
                    env: BTreeMap::new(),
                    cwd: None,
                },
                scope: McpScope::User,
                config_path: "<test>".to_string(),
                literal: false,
            }],
            project: ".".to_string(),
            startup_timeout: Duration::from_secs(60),
            tool_timeout: Duration::from_secs(60),
            ..McpSources::default()
        },
    );
    (manager, events)
}

/// Connect, and answer every event as the session's loop does, until the
/// server's lists are all in. Returns the backend the session is left with.
fn connect(
    manager: &McpManager,
    events: &mut UnboundedReceiver<McpEvent>,
    tools: usize,
) -> LlmBackend {
    let build = || LlmBackend::configure(ModelConfig::fallback(), None, true);
    let (mut backend, mut offered) = (build(), Vec::new());
    manager.start_connections();
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        while events.try_recv().is_ok() {
            // What the `/mcp` page would show, and the tools of the next
            // request (`Session::on_mcp_event`, `ModelSession::refresh_mcp`).
            drop(manager.snapshot());
            let now = manager.fingerprint();
            if now != offered {
                offered = now;
                backend = build().with_mcp(manager.clone());
            }
            let _ = backend.deferred_tool_listing(4_000);
        }
        let server = &manager.snapshot()[0];
        assert!(
            !matches!(server.status, McpServerStatus::Failed(_)),
            "{}",
            server.status_line()
        );
        if server.tools.len() == tools
            && !server.prompts.is_empty()
            && !server.resources.is_empty()
            && offered.len() > tools
            && events.is_empty()
        {
            return backend;
        }
        assert!(Instant::now() < deadline, "{}", server.status_line());
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_big_servers_tools_rest_at_a_few_copies_of_their_text() {
    if anonymous_bytes().is_none() {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");

    // A server of one tool warms the path: its threads and their arenas, and
    // whatever the first backend sets up for good.
    let small = dir.path().join("small");
    write_lists(&small, 1);
    let (warm, mut warm_events) = manager(&small);
    let warm_backend = connect(&warm, &mut warm_events, 1);

    let big = dir.path().join("big");
    let text = write_lists(&big, 400);
    let before = anonymous_bytes().expect("rss");
    let (server, mut events) = manager(&big);
    let backend = connect(&server, &mut events, 400);
    let growth = anonymous_bytes().expect("rss").saturating_sub(before);

    let listing = backend.deferred_tool_listing(100_000);
    assert!(listing.contains("tool_number_399"), "{listing:.200}");
    drop((backend, warm_backend));
    server.shutdown();
    warm.shutdown();

    eprintln!(
        "400 tools listed in {text} bytes keep {growth} bytes resident ({:.1} times their text)",
        growth as f64 / text as f64
    );
    assert!(
        growth < 6 * text,
        "400 tools listed in {text} bytes keep {growth} bytes resident — more than six copies \
         of their text, so their schemas are held or left behind as JSON trees"
    );
}
