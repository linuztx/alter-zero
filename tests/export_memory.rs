//! `/export` must cost memory in proportion to the text it writes, not to
//! the styled rows the transcript is built of (`docs/slash-commands/export.md`,
//! `docs/performance/memory.md`).
//!
//! The export renders the Ctrl+O transcript — compact rows, one text slab
//! and a span stream — and used to expand every row of it into owned
//! ratatui spans (a `String` and a `Style` per highlighted token, about 72
//! bytes a token before its text), then a `String` per row, a trimmed copy
//! of each, and the joined text. Measured here on a 3.0 MB export, the peak
//! grew by **84.6 MB, 28 times the text**, and **78.7 MB** of it was still
//! resident once the text was dropped: glibc does not return small blocks
//! like those. Reading each row's text straight out of the slab into one
//! pre-sized `String` peaks at **9.7 MB, 3.2 times** the text — the compact
//! rows the walk builds (the slab, 32 bytes a row, a few bytes a span), the
//! text itself, one item's rows at a time while it renders — and leaves
//! 0.3–0.5 MB behind.
//!
//! An integration test for the reason `model_parse_memory.rs` is one: the
//! reading is process-wide, and a lone `#[test]` in its own binary has
//! nothing running beside it to pollute it.

use alter_zero::app::App;
use alter_zero::llm::tools::write_report;

/// A `/proc/self/status` field in KiB — `None` where `/proc` isn't
/// available (the probe then skips rather than asserting on noise).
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

/// Reset the peak resident set to what is resident now (Linux 4.0+:
/// `VmHWM := VmRSS`), so the next `VmHWM` reading is this test's own peak.
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

/// `lines` lines of ordinary TypeScript — a few syntax tokens each, the
/// shape a model writes.
fn typescript(lines: usize, seed: usize) -> String {
    (0..lines)
        .map(|i| match i % 3 {
            0 => format!("export function task{seed}_{i}(id: number): Task {{\n"),
            1 => format!("  return {{ id, title: 'Task {i}', done: false, rank: {seed} }};\n"),
            _ => "}\n".to_string(),
        })
        .collect()
}

/// One turn of a code-generation session: the user's ask, a reply with
/// prose, a link and a fenced block, a `write` of a whole module and a test
/// run's output.
fn record_turn(app: &mut App, turn: usize) {
    app.record_user_message(&format!("turn {turn}: write the next module and test it"));
    app.begin_stream();
    app.push_chunk(&format!(
        "Here is module {turn}, following [the guide](https://example.com/guide/{turn}).\n\n\
         ```ts\n{}```\n\nI'll write it now.",
        typescript(120, turn)
    ));
    app.flush_streaming_segment();
    let path = format!("src/tasks/module-{turn}.ts");
    app.start_tool("Write", &path, None);
    app.end_tool(&write_report(&path, &typescript(400, turn)), true);
    let output: String = (0..200)
        .map(|i| format!("test tasks::module_{turn}::case_{i} ... ok ({i} ms)\n"))
        .collect();
    app.start_tool("Bash", "npm test", None);
    app.end_tool(&output, true);
    app.push_chunk(&format!("Module {turn} is written and its tests pass."));
    app.finish_stream();
}

#[test]
fn exporting_a_long_transcript_costs_a_few_copies_of_its_text() {
    if status_kib("VmRSS").is_none() || !reset_peak() {
        eprintln!("no /proc peak reset — skipping the resident-memory probe");
        return;
    }
    // A small export through the same path first: the highlighter's
    // grammars load once per process, on first use, and are no part of
    // what an export of a long session costs.
    let mut warm = App::new();
    record_turn(&mut warm, 0);
    drop(alter_zero::ui::export_text(&warm, 120));
    drop(warm);

    let turns = 90;
    let mut app = App::new();
    for turn in 1..=turns {
        record_turn(&mut app, turn);
    }

    let before = status_kib("VmRSS").expect("rss");
    assert!(reset_peak(), "the peak resets");
    let text = alter_zero::ui::export_text(&app, 120);
    let peak = status_kib("VmHWM").expect("hwm");
    let growth = peak.saturating_sub(before) * 1024;

    // It really is the whole conversation, every tool call's full output.
    assert!(
        text.len() > 3_000_000,
        "a multi-megabyte export: {}",
        text.len()
    );
    assert_eq!(text.matches("● Write(src/tasks/module-").count(), turns);
    assert_eq!(text.matches("● Bash(npm test)").count(), turns);
    assert!(text.contains("case_199 ... ok"), "the last output row");
    assert!(
        text.contains("the guide (https://example.com/guide/90)"),
        "the address spelled out"
    );

    let ratio = growth as f64 / text.len() as f64;
    eprintln!(
        "export: {} bytes of text, peak growth {growth} bytes ({ratio:.1}x)",
        text.len()
    );
    // The compact rows the walk builds are about the text again, the text
    // is one copy, and one item renders at a time: budget four copies. The
    // owned expansion this replaced peaked near thirteen.
    let budget = 4 * text.len();
    let len = text.len();
    drop(text);
    let kept = status_kib("VmRSS").expect("rss").saturating_sub(before) * 1024;
    eprintln!("export: {kept} bytes still resident once the text is dropped");
    assert!(
        growth < budget,
        "exporting {len} bytes of text grew the peak resident set by {growth} bytes \
         (budget {budget}, {ratio:.1}x) — the rows are being expanded into owned spans"
    );
    // The page and the text are a few large blocks, handed back when they
    // go. What stays is the churn of rendering one item at a time — a
    // tenth of the text; the owned expansion left twenty-six times it.
    assert!(
        kept < len,
        "an export of {len} bytes of text left {kept} bytes resident after it \
         was dropped — small blocks the size of the transcript were allocated"
    );
}
