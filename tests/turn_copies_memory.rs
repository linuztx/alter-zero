//! A turn must not copy the conversation's text once per round
//! (`docs/performance/memory.md`, *A turn copied the conversation every round*).
//!
//! Every request re-sends the whole conversation, and the turn thread built
//! it as owned strings: the context the loop derived was kept for the whole
//! turn beside the request built from it, the retained wire prefix copied
//! every message again each round, and each attempt copied the list once
//! more for the thread that serializes the body. On a long session that is
//! the conversation three and four times over at every round's peak, on a
//! thread arena that keeps what it is given. The text is now shared between
//! those copies, and the request is built by moving the context's strings.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use alter_zero::app::App;
use alter_zero::context::context_messages;
use alter_zero::llm::{LlmBackend, ModelConfig};
use alter_zero::stream::{CancelToken, ReplySource, StreamEvent};

fn vm_kb(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix(field))?;
    line.trim().trim_end_matches(" kB").trim().parse().ok()
}

/// A round in which the model reads a file that is not there.
const TOOL_ROUND: &str = concat!(
    r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_round","type":"function","function":{"name":"read","arguments":"{\"file_path\":\"/nonexistent/alter-zero-turn-copies\"}"}}]}}]}"#,
    "\n\n",
    r#"data: {"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
    "\n\n",
    "data: [DONE]\n\n",
);

/// The round that ends the turn.
const TEXT_ROUND: &str = concat!(
    r#"data: {"choices":[{"delta":{"content":"done"}}]}"#,
    "\n\n",
    r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
    "\n\n",
    "data: [DONE]\n\n",
);

/// Read one request off `stream` and throw it away a few kilobytes at a
/// time — never held, so the stand-in costs the reading nothing.
fn discard_request(stream: &mut TcpStream) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte).expect("request bytes");
        assert!(n > 0, "the request ended before its headers did");
        head.push(byte[0]);
    }
    let headers = String::from_utf8_lossy(&head).to_ascii_lowercase();
    let mut left: usize = headers
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|value| value.trim().parse().ok())
        .expect("a sized request body");
    let mut chunk = [0u8; 16 * 1024];
    while left > 0 {
        let n = stream
            .read(&mut chunk[..left.min(16 * 1024)])
            .expect("body bytes");
        assert!(n > 0, "the request ended before its body did");
        left -= n;
    }
}

/// A provider on the loopback: a reply for the warm-up turn, then `rounds`
/// tool rounds and a reply for the measured one.
fn stand_in(rounds: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let base = format!("http://{}/v1", listener.local_addr().expect("the address"));
    std::thread::spawn(move || {
        for request in 0..rounds + 2 {
            let (mut stream, _) = listener.accept().expect("a connection");
            discard_request(&mut stream);
            let body = if request == 0 || request == rounds + 1 {
                TEXT_ROUND
            } else {
                TOOL_ROUND
            };
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).expect("the reply");
            stream.flush().expect("the flush");
        }
    });
    base
}

/// Run one turn on `backend` to its reply.
fn run_turn(backend: &LlmBackend, prompt: &str, context: Vec<alter_zero::context::ContextMessage>) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let handle = backend.spawn(prompt.into(), vec![], context, tx, CancelToken::new());
    let mut done = false;
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::StreamDone => {
                done = true;
                break;
            }
            StreamEvent::Error(error) => panic!("backend error: {error}"),
            _ => {}
        }
    }
    handle.join().expect("the turn thread joins");
    assert!(done, "the turn ran to its reply");
}

/// A command's output, 64 KiB of it.
fn output(call: usize) -> String {
    let mut out = String::new();
    let mut line = 0;
    while out.len() < 64 * 1024 {
        out.push_str(&format!("{call:04} line {line:05} of a long build log\n"));
        line += 1;
    }
    out
}

#[test]
fn a_turn_shares_the_conversation_between_its_rounds() {
    let Some(_) = vm_kb("VmHWM:") else {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    };
    let rounds = 8;
    let mut cfg = ModelConfig::fallback();
    cfg.api_base = stand_in(rounds);
    cfg.api_key = Some("stand-in".to_string());
    let backend =
        LlmBackend::configure(cfg, Some("be terse".to_string()), true).with_max_retries(0);
    // Pay what the first request of any session pays — the HTTP client, its
    // runtime and transport threads — before measuring.
    let mut warm = App::new();
    warm.record_user_message("hello");
    run_turn(&backend, "hello", context_messages(&warm.history));

    let mut app = App::new();
    app.record_user_message("build it and read the logs");
    let calls = 48;
    for call in 0..calls {
        app.start_tool("Bash", "make", Some(r#"{"command":"make"}"#));
        app.end_tool(&output(call), true);
    }
    app.record_user_message("now fix what failed");
    let text: usize = (0..calls).map(|call| output(call).len()).sum();

    let context = context_messages(&app.history);
    // The peak from here on is the turn's own.
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let before = vm_kb("VmRSS:").expect("rss");
    run_turn(&backend, "now fix what failed", context);
    let peak = vm_kb("VmHWM:").expect("hwm");
    let growth = peak.saturating_sub(before) * 1024;
    eprintln!(
        "a {rounds}-round turn over {text} bytes of conversation: peak +{growth} bytes ({:.1}x)",
        growth as f64 / text as f64
    );
    // The request is built from the context's own strings, and every copy
    // after it shares them: what is left is the body's pipe and the small
    // per-message records. A copy of the text per round was several times
    // the conversation.
    assert!(
        growth < text,
        "a {rounds}-round turn over {text} bytes of conversation raised the peak by \
         {growth} bytes — the rounds copy the conversation's text"
    );
}
