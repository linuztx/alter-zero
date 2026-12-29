//! A large MCP tool result must cost the process one parse of itself, not a
//! copy for every step that looks at it (`docs/performance/memory.md`, `docs/extensions/mcp.md`).
//!
//! A `tools/call` answer is one JSON-RPC message, and a server can send
//! megabytes of it: a file read, a page of search results, a query's rows.
//! On its way to the 64 KiB tool-output cap, a stdio server's answer was
//! copied once more after it was read (decoded lossily even when it was
//! valid UTF-8), parsed into a whole `serde_json::Value` tree on the reader
//! thread only to learn that it was not a notification, parsed into a second
//! tree by the request it answered, and deep-copied out of that one. Each
//! tree carries its own copy of the text, and the reader thread's stays in
//! that thread's own malloc arena when it is freed.
//!
//! This drives the real stdio transport against a scripted server, with an
//! ear lent the way the manager lends one to every connected server:
//! the server's answer is read, checked for a notification, parsed, mapped
//! and capped exactly as a call's is. A 5 MiB result raised the peak by
//! 26.2 MB before (26.2 to 26.4 over three runs) — **five times its text** —
//! and by 15.9 MB after (15.8 to 16.1 over seven), three times: the message
//! as read, `serde_json`'s working copy of its escaped text while it parses,
//! and the parsed text. The gate is four copies of the text.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

use std::collections::BTreeMap;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use alter_zero::llm::mcp::{ServerEar, ServerReply, StdioTransport, Transport};
use alter_zero::llm::tools::{TOOL_OUTPUT_MAX_BYTES, truncate_output};
use alter_zero::mcp::ServerRequest;
use alter_zero::stream::CancelToken;

/// A `/proc/self/status` field in KiB — `None` without `/proc`.
fn status_kib(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let value = status.lines().find_map(|line| line.strip_prefix(field))?;
    value
        .trim_start_matches(':')
        .trim()
        .trim_end_matches(" kB")
        .trim()
        .parse()
        .ok()
}

/// Reset `VmHWM` to the current resident set (Linux 4.0 and later).
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

/// One line of the result's text, as the server's JSON spells it (a quote
/// and a newline escaped, the way a file read's text always is) and as the
/// text it decodes to.
fn text_line(index: usize) -> (String, String) {
    let text = format!("{index:06}  let label = format!(\"{{}} of {{}}\", index, total);\n");
    let json = serde_json::to_string(&text).expect("a string encodes");
    (json[1..json.len() - 1].to_string(), text)
}

/// Write a `tools/call` answer for request `id` to `path`, its text at least
/// `text_bytes` long — streamed to the file a line at a time, so building it
/// leaves nothing in this process for the measured call to reuse. In the
/// order the TypeScript SDK writes an answer: the result first, the id last.
/// Returns the text's length.
fn write_answer(path: &Path, id: u64, text_bytes: usize) -> usize {
    let mut out = BufWriter::new(std::fs::File::create(path).expect("create"));
    out.write_all(br#"{"result":{"content":[{"type":"text","text":""#)
        .expect("write");
    let mut written = 0;
    let mut index = 0;
    while written < text_bytes {
        let (json, text) = text_line(index);
        out.write_all(json.as_bytes()).expect("write");
        written += text.len();
        index += 1;
    }
    write!(out, r#""}}],"isError":false}},"jsonrpc":"2.0","id":{id}}}"#).expect("write");
    out.write_all(b"\n").expect("write");
    out.flush().expect("flush");
    written
}

/// An ear that does nothing with what it hears.
struct NoEar;

impl ServerEar for NoEar {
    fn told(&self, _method: &str, _params: &serde_json::Value) {}
    fn asked(&self, _asked: ServerRequest, _during: Option<u64>, _reply: ServerReply) {}
    fn request_over(&self, _id: u64) {}
    fn session_over(&self) {}
    fn missed(&self) {}
}

/// One `tools/call` as the manager makes it: the answer read, parsed, mapped
/// and held to the tool-output cap.
fn call(transport: &Transport) -> (String, bool) {
    let cancel = CancelToken::new();
    let result = transport
        .request(
            "tools/call",
            alter_zero::mcp::call_params("read", &serde_json::json!({})),
            Duration::from_secs(60),
            &cancel,
        )
        .expect("the server answers");
    let outcome = alter_zero::mcp::parse_call_result(&result);
    drop(result);
    assert!(outcome.ok, "the call succeeded");
    truncate_output(outcome.text, TOOL_OUTPUT_MAX_BYTES)
}

#[test]
fn a_large_tool_result_costs_one_parse_of_itself() {
    if status_kib("VmRSS").is_none() || !reset_peak() {
        eprintln!("no /proc (or no peak reset) — skipping the resident-memory probe");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let small = dir.path().join("small.jsonl");
    let big = dir.path().join("big.jsonl");
    write_answer(&small, 1, 16 * 1024);
    let text_bytes = write_answer(&big, 2, 5 * 1024 * 1024);

    // A server that answers two calls, then waits for its stdin to close.
    let script = r#"read -r _; cat "$1"; read -r _; cat "$2"; read -r _"#;
    let args = [
        "-c".to_string(),
        script.to_string(),
        "sh".to_string(),
        small.display().to_string(),
        big.display().to_string(),
    ];
    let server = StdioTransport::spawn("sh", &args, &BTreeMap::new(), None, None).expect("spawn");
    let transport = Transport::Stdio(server);
    // The ear the manager lends every connected server: from here the reader
    // thread checks each line it reads for a notification or a question.
    transport.listen(Arc::new(NoEar), None);

    // The first call warms the path — its threads, their arenas, the parse —
    // so the measured one sees the answer's cost and not first-touch costs.
    let (warm, warm_truncated) = call(&transport);
    assert!(warm.starts_with("000000  let label"), "{warm:.80}");
    assert!(!warm_truncated, "the warm-up answer fits the cap");

    let before = status_kib("VmRSS").expect("rss");
    assert!(reset_peak(), "the peak resets");
    let (text, truncated) = call(&transport);
    let peak = status_kib("VmHWM").expect("hwm");
    transport.shutdown(Duration::from_millis(500));

    assert!(text.starts_with("000000  let label"), "{text:.80}");
    assert!(truncated, "a 5 MiB text is held to the cap");
    assert!(text.len() <= TOOL_OUTPUT_MAX_BYTES);

    let growth = peak.saturating_sub(before) * 1024;
    eprintln!(
        "a {text_bytes}-byte result raised the peak by {growth} bytes ({:.1} times its text)",
        growth as f64 / text_bytes as f64
    );
    assert!(
        growth < 4 * text_bytes,
        "a {text_bytes}-byte tool result raised the peak by {growth} bytes — \
         more than four copies of its text are being made on its way in"
    );
}
