//! A command that prints faster than its output can be folded must be held
//! back, not queued (`docs/performance/memory.md`, *A flood of output queued without
//! bound*).
//!
//! A command's output reaches the monitor that folds it — the pipe runner's
//! poll loop, a terminal session's monitor thread — through a channel its
//! reader threads feed. Unbounded, a `yes`, a `cat` of a big file or a
//! chatty build out-ran the fold and queued the difference, hundreds of
//! megabytes of it; and the loop that emptied the channel before it looked
//! at Esc or the call's `wait` never emptied it, so an endless printer was
//! never stopped. The channel now holds a few chunks and the program waits
//! for room, the way a terminal holds back a program it cannot draw fast
//! enough; and the drain gives way after a few of them.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

#![cfg(unix)]

use std::sync::mpsc;
use std::time::{Duration, Instant};

use alter_zero::background::BackgroundRegistry;
use alter_zero::llm::exec::{RealToolExecutor, ToolExecutor};
use alter_zero::llm::tools::{ToolCallRequest, ToolOutcome};
use alter_zero::stream::CancelToken;

fn vm_kb(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix(field))?;
    line.trim().trim_end_matches(" kB").trim().parse().ok()
}

fn bash(executor: &RealToolExecutor, command: &str, wait: u64) -> ToolOutcome {
    executor.execute(
        &ToolCallRequest {
            id: "call_flood".into(),
            name: "bash".into(),
            arguments: serde_json::json!({ "command": command, "wait": wait }).to_string(),
        },
        &CancelToken::new(),
        &mut |_| {},
    )
}

/// The peak a run of `f` adds to the resident set, in bytes.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let before = vm_kb("VmRSS:").expect("rss");
    let out = f();
    let peak = vm_kb("VmHWM:").expect("hwm");
    (out, peak.saturating_sub(before) * 1024)
}

#[test]
fn a_flood_of_output_is_held_back_not_queued() {
    let Some(_) = vm_kb("VmHWM:") else {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    };
    const FLOOD: &str =
        "yes 'lorem ipsum dolor sit amet, consectetur adipiscing' | head -c 300000000";

    // On a pipe — the runner with no registry to hold a session.
    let pipe = RealToolExecutor::new();
    let (outcome, growth) = peak_of(|| bash(&pipe, FLOOD, 300));
    eprintln!("300 MB through a pipe: peak +{growth} bytes");
    assert!(outcome.ok, "{}", outcome.output);
    assert!(outcome.output.contains("lorem ipsum"), "{}", outcome.output);
    assert!(
        growth < 32 * 1024 * 1024,
        "300 MB of output on a pipe raised the peak by {growth} bytes — the output queued"
    );

    // An endless printer is stopped when its wait passes, flood or not.
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    std::thread::spawn(move || {
        let _ = tx.send(bash(&RealToolExecutor::new(), "yes 'an endless flood'", 3));
    });
    let stopped = rx
        .recv_timeout(Duration::from_secs(90))
        .expect("an endless printer stops when its wait passes");
    assert!(!stopped.ok, "{}", stopped.output);
    assert!(stopped.output.contains("timed out"), "{}", stopped.output);
    eprintln!(
        "an endless printer with a 3 s wait stopped after {:?}",
        started.elapsed()
    );

    // In a terminal of its own — the session path, through its monitor.
    let dir = std::env::temp_dir().join(format!("alter-zero-flood-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    let (events, _keep) = tokio::sync::mpsc::unbounded_channel();
    let tty = RealToolExecutor::new().with_background(BackgroundRegistry::new(events, dir.clone()));
    let (outcome, growth) = peak_of(|| {
        bash(
            &tty,
            "yes 'lorem ipsum dolor sit amet, consectetur adipiscing' | head -c 60000000",
            300,
        )
    });
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!("60 MB through a terminal: peak +{growth} bytes");
    assert!(outcome.ok, "{}", outcome.output);
    assert!(
        growth < 32 * 1024 * 1024,
        "60 MB of output in a terminal raised the peak by {growth} bytes — the output queued"
    );
}
