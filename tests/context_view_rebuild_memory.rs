//! The Ctrl+D window rebuilt while it is open must not hold two windows at
//! once (`docs/context/context.md`, `docs/performance/memory.md`).
//!
//! Every history item that lands while the view is up rebuilds its window,
//! and the new window used to be built while the old one was still alive:
//! on a window of 28,000 rows and 1.4 MB of text the rebuild grew the peak
//! by **6.9 MB**, a second window, and a peak is what glibc keeps. The old
//! window is dropped first, so a rebuild costs the turn that landed.
//! `tests/context_view_memory.rs` holds what the open window itself costs.
//!
//! An integration test for the reason `model_parse_memory.rs` is one: the
//! reading is process-wide, and a lone `#[test]` in its own binary has
//! nothing running beside it to pollute it.

use alter_zero::app::App;
use alter_zero::ui::ContextCache;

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

/// One turn of a long session: a question, a command's output and the
/// reply after it — about 22 KB of context.
fn record_turn(app: &mut App, turn: usize) {
    app.record_user_message(&format!("turn {turn}: run the suite and summarise it"));
    app.begin_stream();
    app.start_tool("Bash", "cargo test", None);
    let output: String = (0..300)
        .map(|i| format!("test tasks::module_{turn}::case_{i} ... ok ({i} ms)\n"))
        .collect();
    app.end_tool(&output, true);
    app.push_chunk(&format!(
        "Turn {turn}: every case passes; the slowest took 299 ms.\n"
    ));
    app.finish_stream();
}

#[test]
fn a_window_rebuilt_while_open_does_not_hold_two_windows() {
    if status_kib("VmRSS").is_none() || !reset_peak() {
        eprintln!("no /proc peak reset — skipping the resident-memory probe");
        return;
    }
    // A small window through the same path first: the estimator's tables
    // and the theme load once per process.
    let mut warm = App::new();
    record_turn(&mut warm, 0);
    let mut cache = ContextCache::new();
    let _ = cache.line_count(&warm, 120);
    cache.release();
    drop(warm);

    let mut app = App::new();
    for turn in 1..=90 {
        record_turn(&mut app, turn);
    }

    let before = status_kib("VmRSS").expect("rss");
    let rows = cache.line_count(&app, 120);
    let open = status_kib("VmRSS").expect("rss").saturating_sub(before) * 1024;
    let text: usize = cache
        .body(&app, 120)
        .lines()
        .iter()
        .flat_map(|line| &line.spans)
        .map(|span| span.content.len())
        .sum();

    // Something lands while the window is open: the next read rebuilds it.
    record_turn(&mut app, 91);
    let before = status_kib("VmRSS").expect("rss");
    assert!(reset_peak(), "the peak resets");
    let rebuilt = cache.line_count(&app, 120);
    let peak = status_kib("VmHWM").expect("hwm");
    let rebuild = peak.saturating_sub(before) * 1024;

    assert!(rebuilt > rows, "the window grew: {rows} → {rebuilt}");
    eprintln!(
        "context window: {rows} rows, {text} bytes of text; open {open} bytes ({:.1}x), \
         rebuild peak growth {rebuild} bytes",
        open as f64 / text as f64
    );
    // The old window goes before the new one is built: its blocks are what
    // the new one is built in, so a rebuild costs the turn that landed, not
    // a second window.
    assert!(
        rebuild < open / 2,
        "rebuilding an open window of {open} bytes grew the peak by {rebuild} bytes \
         — the old window is still alive while the new one is built"
    );
}
