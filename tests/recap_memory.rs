//! A recap must cost what one request costs, and leave nothing behind
//! (`docs/performance/memory.md`, *A recap is a request and no more*).
//!
//! It is asked for beside a conversation of any size — often of an app that
//! has sat idle for minutes, whose resident memory is the whole point —
//! and it reads that conversation, builds a client, starts a thread and waits
//! for a model. So the request is cut to its budget on borrowed text before
//! anything is copied, and the client and the thread go with the answer: a
//! session that has been recapped all day is no bigger than one that has
//! been recapped once.
//!
//! A prompt suggestion (`docs/input/prompt-suggestion.md`) is the same request
//! in a smaller frame, after every turn, and is held to the same.
//!
//! Its own binary because the reading is process-wide
//! (`tests/turn_copies_memory.rs`'s pattern); skips where `/proc` is absent.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use alter_zero::app::{HistoryItem, Message, Role};
use alter_zero::llm::{LlmBackend, ModelConfig};
use alter_zero::prompt_suggestion::SuggestionRequest;
use alter_zero::recap::{RecapRequest, RecapTrigger};
use alter_zero::stream::{CancelToken, ReplySource, StreamEvent};

fn vm_kb(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix(field))?;
    line.trim().trim_end_matches(" kB").trim().parse().ok()
}

/// A model's answer, as the wire streams it: a recap, and a suggestion in the
/// same object, each read for its own keys.
const ANSWER: &str = concat!(
    r#"data: {"choices":[{"delta":{"content":"{\"summary\":\"The build is fixed.\",\"next_action\":\"Run the tests.\",\"suggestion\":\"run the tests\"}"}}]}"#,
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

/// A provider on the loopback that answers every request with a recap.
fn stand_in() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let base = format!("http://{}/v1", listener.local_addr().expect("the address"));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.expect("a connection");
            discard_request(&mut stream);
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{ANSWER}",
                ANSWER.len()
            );
            stream.write_all(reply.as_bytes()).expect("the reply");
            stream.flush().expect("the flush");
        }
    });
    base
}

fn message(role: Role, text: String) -> HistoryItem {
    HistoryItem::Message(Message {
        role,
        text,
        timestamp: String::new(),
        images: Vec::new(),
        queued: false,
        answering: Vec::new(),
    })
}

/// `kib` KiB of a pasted log.
fn log(kib: usize) -> String {
    let mut text = String::new();
    let mut line = 0;
    while text.len() < kib * 1024 {
        text.push_str(&format!("line {line:05} of a long build log\n"));
        line += 1;
    }
    text
}

/// Run one turn to its reply, whatever the reply says.
fn turn(backend: &LlmBackend) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let thread = backend.spawn("hello".into(), vec![], vec![], tx, CancelToken::new());
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::StreamDone => break,
            StreamEvent::Error(error) => panic!("backend error: {error}"),
            _ => {}
        }
    }
    thread.join().expect("the turn's thread joins");
}

/// Ask for one recap the way the app does, and wait for it.
fn recap(backend: &LlmBackend, round: u64, history: &[HistoryItem]) {
    let request =
        RecapRequest::new(round, RecapTrigger::Away, history, None).expect("something was said");
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let thread = backend
        .spawn_recap(request, tx, CancelToken::new())
        .expect("a real backend writes recaps");
    let answer = rx.blocking_recv().expect("an answer");
    thread.join().expect("the recap's thread joins");
    assert_eq!(answer.round, round);
    assert_eq!(
        answer.recap.expect("a recap").summary,
        "The build is fixed."
    );
}

/// …and for one suggestion.
fn suggestion(backend: &LlmBackend, round: u64, history: &[HistoryItem]) {
    let request = SuggestionRequest::new(round, history, None).expect("something was said");
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let thread = backend
        .spawn_prompt_suggestion(request, tx, CancelToken::new())
        .expect("a real backend suggests messages");
    let answer = rx.blocking_recv().expect("an answer");
    thread.join().expect("the suggestion's thread joins");
    assert_eq!(answer.round, round);
    assert_eq!(answer.suggestion.as_deref(), Some("run the tests"));
}

#[test]
fn a_recap_and_a_suggestion_cost_one_request_and_leave_nothing() {
    let (Some(_), Some(_)) = (vm_kb("VmHWM:"), vm_kb("RssAnon:")) else {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    };
    let mut cfg = ModelConfig::fallback();
    cfg.api_base = stand_in();
    cfg.api_key = Some("stand-in".to_string());
    let backend =
        LlmBackend::configure(cfg, Some("be terse".to_string()), true).with_max_retries(0);

    // Eight megabytes said in the exchanges a request reads: a log pasted in
    // each, and one quoted back.
    let mut history = Vec::new();
    for _ in 0..8 {
        history.push(message(Role::User, log(512)));
        history.push(message(Role::Assistant, log(512)));
    }

    // Pay what the first request of any session pays — the HTTP client, its
    // runtime and transport threads — with the turn that comes before any
    // recap. The first recap's own cost is measured with the rest.
    turn(&backend);
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let before = vm_kb("VmRSS:").expect("rss");
    let private = vm_kb("RssAnon:").expect("the private part");
    for round in 1..=20 {
        recap(&backend, round, &history);
        suggestion(&backend, round, &history);
    }
    let peak = vm_kb("VmHWM:").expect("hwm").saturating_sub(before);
    // Whatever outlives a recap is private memory. The resident size counts
    // the program's own code too, and how much of that the kernel has mapped
    // by now differs by hundreds of kilobytes from one run to the next.
    let kept = vm_kb("RssAnon:")
        .expect("the private part")
        .saturating_sub(private);
    eprintln!(
        "20 recaps of an 8 MB conversation, and 20 suggestions after it: \
         peak +{peak} KB, kept +{kept} KB"
    );
    assert!(
        peak < 1024,
        "20 recaps of an 8 MB conversation and 20 suggestions raised the peak by {peak} KB \
         — a request copies more of it than it sends"
    );
    assert!(
        kept < 512,
        "20 recaps and 20 suggestions left {kept} KB behind — a client, a thread or a \
         request outlives its answer"
    );
}
