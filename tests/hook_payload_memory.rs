//! A tool call must cost the hooks nothing when no hook is for it
//! (`docs/extensions/hooks.md`, `docs/performance/memory.md`).
//!
//! Every hook is handed its event as JSON on stdin, and a tool event's
//! payload carries the call: the arguments parsed into `tool_input`, and
//! for `PostToolUse` the whole output. The payload used to be built before
//! the event's handlers were chosen, so one `Stop` hook anywhere in
//! `hooks.json` had every `write` parse its arguments into a tree and
//! serialize them again for each of its tool events, with no handler to
//! read them. The four tool events of one `write` with 8.9 MB of arguments
//! raised the peak by 29.7 MB before, over three times the arguments, and by
//! nothing after (five runs). The gate is a megabyte.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

use std::sync::Arc;

use alter_zero::hooks::{HookContext, HooksFile};
use alter_zero::llm::hooks::{CommandHooks, HookHandles, HookSink};
use alter_zero::llm::tools::{ToolCallRequest, ToolOutcome};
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

/// A `write` call's arguments: a source file of at least `bytes`, with the
/// quotes and newlines a file's text always has escaped.
fn write_arguments(bytes: usize) -> String {
    let line = "    let label = format!(\"{} of {}\", index, total);\n";
    let content = line.repeat(bytes / line.len() + 1);
    serde_json::json!({"file_path": "/work/src/generated.rs", "content": content}).to_string()
}

/// Every tool event of one call, the way the agent loop raises them.
fn tool_events(hooks: &CommandHooks, call: &ToolCallRequest, cancel: &CancelToken) {
    let verdict = hooks.pre_tool_use(call, cancel);
    assert!(
        verdict.blocked.is_none() && verdict.note.is_none(),
        "no hook answered"
    );
    assert!(hooks.permission_request(call, cancel).is_none());
    let wrote = ToolOutcome::ok("Wrote 1 line to /work/src/generated.rs");
    let verdict = hooks.post_tool_use(call, &wrote, cancel);
    assert!(verdict.note.is_none());
    let failed = ToolOutcome::error("the file is read-only");
    let verdict = hooks.post_tool_use_failure(call, &failed, cancel);
    assert!(verdict.note.is_none());
}

#[test]
fn tool_events_build_no_payload_when_only_another_event_has_hooks() {
    if status_kib("VmRSS").is_none() || !reset_peak() {
        eprintln!("no /proc (or no peak reset) — skipping the resident-memory probe");
        return;
    }
    let file =
        HooksFile::parse(r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"true"}]}]}}"#)
            .expect("parses");
    let hooks = CommandHooks::new(
        Arc::new(file),
        HookContext {
            session_id: "s".into(),
            cwd: "/work".into(),
            model: "m".into(),
            permission_mode: Some("auto".into()),
            ..HookContext::default()
        },
        None,
        std::env::temp_dir(),
        HookHandles::default(),
    )
    .expect("a Stop hook is something to run");
    let cancel = CancelToken::new();

    // Warm the path on a small call, so the measured one sees the arguments'
    // cost and nothing paid once.
    let small = ToolCallRequest {
        id: "call-0".into(),
        name: "write".into(),
        arguments: write_arguments(1024),
    };
    tool_events(&hooks, &small, &cancel);

    let arguments = write_arguments(8 * 1024 * 1024);
    let size = arguments.len();
    let call = ToolCallRequest {
        id: "call-1".into(),
        name: "write".into(),
        arguments,
    };
    let before = status_kib("VmRSS").expect("rss");
    assert!(reset_peak(), "the peak resets");
    tool_events(&hooks, &call, &cancel);
    let peak = status_kib("VmHWM").expect("hwm");

    let growth = peak.saturating_sub(before) * 1024;
    eprintln!("the tool events of a {size}-byte call raised the peak by {growth} bytes");
    assert!(
        growth < 1024 * 1024,
        "the tool events of a call with {size} bytes of arguments raised the peak by \
         {growth} bytes, with no hook for any of them — their payloads are being built"
    );
}
