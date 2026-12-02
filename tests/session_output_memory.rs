//! A command in a terminal of its own that prints faster than its session's
//! monitor folds the output must be held back, not queued (`docs/performance/memory.md`,
//! *A flood of output queued without bound*) — the session twin of
//! `shell_output_memory.rs`, which holds the pipe runner to the same.
//!
//! The terminal's reader thread hands what it reads to the monitor over a
//! bounded channel, so a reader that finds it full waits and the program
//! waits on a full terminal, as a slow emulator makes it wait.
//!
//! Its own binary because the reading is process-wide (`model_parse_memory.rs`'s
//! pattern); it skips where `/proc` (or the peak reset, Linux 4.0+) is absent,
//! and where no terminal can be had for the command.

#![cfg(unix)]

use alter_zero::background::BackgroundRegistry;
use alter_zero::llm::exec::{RealToolExecutor, ToolExecutor};
use alter_zero::llm::tools::{ToolCallRequest, ToolOutcome};
use alter_zero::stream::CancelToken;

/// A `/proc/self/status` field in KiB.
fn status_kib(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let value = status.lines().find_map(|l| l.strip_prefix(field))?;
    value
        .trim_start_matches(':')
        .trim()
        .trim_end_matches(" kB")
        .trim()
        .parse()
        .ok()
}

/// Set the peak (`VmHWM`) back to what is resident now.
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

fn bash(executor: &RealToolExecutor, command: &str) -> ToolOutcome {
    let call = ToolCallRequest {
        id: "gate".to_string(),
        name: "bash".to_string(),
        arguments: serde_json::json!({ "command": command, "wait": 300 }).to_string(),
    };
    executor.execute(&call, &CancelToken::new(), &mut |_| {})
}

#[test]
fn a_session_printing_faster_than_it_is_folded_costs_what_is_kept() {
    if status_kib("VmRSS").is_none() || !reset_peak() {
        eprintln!("no /proc peak reset — skipping the resident-memory probe");
        return;
    }
    let dir = std::env::temp_dir().join(format!("alter-zero-session-flood-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    let (events, _keep) = tokio::sync::mpsc::unbounded_channel();
    let executor =
        RealToolExecutor::new().with_background(BackgroundRegistry::new(events, dir.clone()));

    // Warm the path — the terminal, the threads, the fold — so the reading
    // below is this output's cost and not first-touch page faults.
    let warm = bash(&executor, "seq 1 1000");
    assert!(warm.ok, "{}", warm.output);

    // 60 MB of fifty-six-byte lines, as fast as `yes` can write them.
    const BYTES: usize = 60_000_000;
    let before = status_kib("VmRSS").expect("rss");
    assert!(reset_peak());
    let out = bash(
        &executor,
        &format!("yes 'lorem ipsum dolor sit amet, consectetur adipiscing' | head -c {BYTES}"),
    );
    let peak = status_kib("VmHWM").expect("hwm").saturating_sub(before);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(out.ok, "{}", &out.output[..out.output.len().min(300)]);
    assert!(out.output.contains("lorem ipsum"), "the output is reported");
    eprintln!("printing {BYTES} bytes in a terminal raised the peak by {peak} KiB");
    assert!(
        peak < 32 * 1024,
        "printing {BYTES} bytes in a terminal raised the peak resident set by {peak} KiB — the \
         terminal's reader is queueing the output faster than the monitor folds it"
    );
}
