//! A command that prints faster than its output is folded must cost the
//! process the output it **keeps** — both ends of it, 64 KiB — not the
//! output it prints (`docs/tools/bash-tools.md`, `docs/performance/memory.md`).
//!
//! A command's pipes are read on threads of their own, which hand what they
//! read to the thread that folds it the way a terminal shows it. That hand-off
//! was an unbounded channel: the readers never waited, so `yes`, a `cat` of a
//! big log or a `git log -p` queued its whole output in memory while the fold
//! — a parser run over every byte — caught up. The channel holds sixteen
//! reads now, and a reader that finds it full waits, which leaves the command
//! waiting on a full pipe, as a slow terminal makes it wait.
//!
//! An integration test for the reason `model_parse_memory.rs` is one: the
//! reading is process-wide, and a lone `#[test]` in its own binary has
//! nothing running beside it to pollute it. It skips where `/proc` (or the
//! peak reset, Linux 4.0+) is absent.

use alter_zero::llm::exec::{RealToolExecutor, ToolExecutor};
use alter_zero::llm::tools::ToolCallRequest;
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

/// `command` through the model's `bash` tool, on a pipe: an executor with no
/// background registry has no terminal to give it (`docs/tools/bash-tools.md`).
fn bash(command: &str) -> alter_zero::llm::tools::ToolOutcome {
    let call = ToolCallRequest {
        id: "gate".to_string(),
        name: "bash".to_string(),
        arguments: serde_json::json!({ "command": command }).to_string(),
    };
    RealToolExecutor::new().execute(&call, &CancelToken::new(), &mut |_| {})
}

#[test]
fn a_command_printing_faster_than_it_is_read_costs_what_is_kept() {
    if status_kib("VmRSS").is_none() || !reset_peak() {
        eprintln!("no /proc peak reset — skipping the resident-memory probe");
        return;
    }
    // Warm the path — the threads, the fold, the first allocations — so the
    // reading below is this output's cost and not first-touch page faults.
    let warm = bash("seq 1 1000");
    assert!(warm.ok, "{}", warm.output);

    // 64 MB of eighty-byte lines, as fast as `yes` can write them.
    const LINES: usize = 800_000;
    let line = "a line of about eighty bytes, the shape of a log a command prints at full speed";
    assert_eq!(line.len() + 1, 80);
    let before = status_kib("VmRSS").expect("rss");
    assert!(reset_peak());
    let out = bash(&format!("yes '{line}' | head -n {LINES}"));
    let peak = status_kib("VmHWM").expect("hwm").saturating_sub(before);

    assert!(out.ok, "{}", &out.output[..out.output.len().min(300)]);
    assert!(
        out.output.contains(" lines omitted]\n") && out.output.ends_with(&format!("{line}\n")),
        "both ends of the output are kept, the cut marked"
    );
    let printed = LINES * 80;
    eprintln!("printing {printed} bytes raised the peak by {peak} KiB");
    assert!(
        peak < 16 * 1024,
        "printing {printed} bytes raised the peak resident set by {peak} KiB — the pipe \
         readers are queueing the output faster than it is folded"
    );
}
