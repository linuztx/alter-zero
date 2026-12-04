//! An MCP server's notifications must not pile up between calls
//! (`docs/performance/memory.md`, *Notifications nobody read*).
//!
//! The stdio transport's reader thread forwarded every line the server wrote
//! to a channel that only a waiting request drained, and that request
//! ignored notifications. A server that logs while the session is idle —
//! `notifications/message`, a progress stream, a heartbeat — grew the
//! process by every line, for as long as it ran. A notification is now
//! handed to the change sink and dropped where it is read; and telling one
//! apart no longer builds a JSON tree of every line, a tool's multi-megabyte
//! result included.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::time::Duration;

use alter_zero::llm::mcp::{StdioTransport, Transport};
use alter_zero::stream::CancelToken;

fn vm_kb(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix(field))?;
    line.trim().trim_end_matches(" kB").trim().parse().ok()
}

/// A server that answers each request, and between the first and the second
/// writes 200,000 log notifications nobody asked for.
const CHATTY_SERVER: &str = r#"
answer() { read line; id=$(printf '%s' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/'); printf '{"jsonrpc":"2.0","id":%s,"result":{"ok":true}}\n' "$id"; }
answer
yes '{"jsonrpc":"2.0","method":"notifications/message","params":{"level":"info","data":"a chatty server logs this line while the session is idle"}}' | head -n 200000
answer
"#;

#[test]
fn notifications_between_calls_are_not_kept() {
    let Some(_) = vm_kb("VmRSS:") else {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    };
    let stdio = StdioTransport::spawn(
        "sh",
        &["-c".to_string(), CHATTY_SERVER.to_string()],
        &BTreeMap::new(),
        None,
        None,
    )
    .expect("the server starts");
    let mut transport = Transport::Stdio(stdio);
    let cancel = CancelToken::new();
    let first = transport
        .request(
            "ping",
            serde_json::json!({}),
            Duration::from_secs(20),
            &cancel,
        )
        .expect("the first answer");
    assert_eq!(first["ok"], true);

    // The session is idle: nobody waits on the server while it logs.
    let before = vm_kb("VmRSS:").expect("rss");
    std::thread::sleep(Duration::from_secs(3));
    let idle = vm_kb("VmRSS:").expect("rss");
    let growth = idle.saturating_sub(before) * 1024;

    let second = transport
        .request(
            "ping",
            serde_json::json!({}),
            Duration::from_secs(20),
            &cancel,
        )
        .expect("the second answer, past the notifications");
    assert_eq!(second["ok"], true);
    eprintln!("200,000 notifications while idle: +{growth} bytes resident");
    assert!(
        growth < 4 * 1024 * 1024,
        "200,000 notifications while idle grew the process by {growth} bytes — \
         they are queued for a request that ignores them"
    );
}
