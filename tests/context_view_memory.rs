//! Opening Ctrl+D must not cost many times the context it shows
//! (`docs/performance/memory.md`, *The Ctrl+D window*).
//!
//! The context-debug view builds the whole derived context window when it
//! opens, so that scrolling it is O(viewport). Built as owned ratatui rows —
//! a `Line`, a `Vec<Span>` and a `String` per span, for every wrapped row —
//! a command's output of short lines (`seq`, `ls -1`, a log) cost some
//! 230 bytes a row for six bytes of text: a twelve-turn session that sent the
//! model 4.2 MB grew by 40 MB the moment Ctrl+D opened, and glibc kept most of
//! it after the view closed. The window is now kept as compact rows, the
//! Ctrl+O transcript's own store, built a row at a time.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

use alter_zero::app::App;
use alter_zero::ui::ContextCache;

fn rss_bytes() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let field = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    Some(field.split_whitespace().next()?.parse::<usize>().ok()? * 1024)
}

/// A command's output as the model reads it: 64 KiB of short lines, the
/// shape of `seq`, `ls -1` or a log.
fn short_lines(call: usize) -> String {
    let mut out = String::new();
    let mut line = 0;
    while out.len() < 64 * 1024 {
        out.push_str(&format!("{}\n", call * 100_000 + line));
        line += 1;
    }
    out
}

fn record_command(app: &mut App, command: &str, output: &str) {
    let arguments = format!(r#"{{"command":"{command}"}}"#);
    app.start_tool("Bash", command, Some(&arguments));
    app.end_tool(output, true);
}

#[test]
fn the_context_window_keeps_its_rows_compact() {
    let Some(_) = rss_bytes() else {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    };
    let mut app = App::new();
    // Pay the first-use costs (the theme, the wrap tables) before measuring.
    record_command(&mut app, "seq 1 3", "1\n2\n3\n");
    ContextCache::new().line_count(&app, 120);

    let calls = 12;
    for call in 0..calls {
        record_command(&mut app, &format!("seq {call}"), &short_lines(call));
    }
    let mut cache = ContextCache::new();
    let before = rss_bytes().expect("rss");
    let rows = cache.line_count(&app, 120);
    let after = rss_bytes().expect("rss");
    let growth = after.saturating_sub(before);
    eprintln!(
        "Ctrl+D window: {rows} rows, {growth} resident bytes ({} a row)",
        growth / rows.max(1)
    );
    assert!(rows > calls * 8_000, "every output row is in the window");
    // A compact row is its text, its span stream and a sixteen-byte row
    // header — some thirty-five bytes for a short one. An owned
    // `Line`/`Span`/`String` row was about 230, and a 32-byte header made 49.
    let budget = rows * 48;
    assert!(
        growth < budget,
        "building the Ctrl+D window grew RSS by {growth} bytes for {rows} rows \
         (budget {budget}) — its rows are held as owned lines"
    );
}
