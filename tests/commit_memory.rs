//! Writing rows into scrollback must hold memory in proportion to the
//! **screen**, never to how many rows are written (`docs/performance/memory.md`).
//!
//! `InlineViewport::write_above_chunk` used to render a whole commit — up to
//! 65,535 rows — into one `Buffer` before writing it out a screenful at a
//! time. A cell is about 40 bytes, so the purge rebuild of a 3,500-row
//! conversation at 120 columns (every resize, `/clear`, `/resume` and rewind)
//! held 17 MB, and the 10,000-row cap at 200 columns 80 MB. The block was
//! freed at once, but one that size raises glibc's dynamic mmap threshold,
//! and every large block the session asked for afterwards was carved from the
//! heap and kept: a 1 MB rollout's `/resume` left the process 24 MB bigger.
//!
//! An integration test for the reason `model_parse_memory.rs` is one: the
//! reading is process-wide, and a lone `#[test]` in its own binary has
//! nothing running beside it to pollute it.

use alter_zero::app::App;
use alter_zero::term::InlineViewport;
use ratatui::text::Line;

/// A field of `/proc/self/status` in KiB — `None` where `/proc` isn't
/// available (the gate then skips rather than asserting on noise).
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

/// Reset the process's peak resident set to what is resident now, so the
/// next `VmHWM` reading is the peak of what runs in between (Linux 4.0+).
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

/// `n` rows of `width` columns of plain text, numbered.
fn rows(n: usize, width: usize) -> Vec<Line<'static>> {
    (0..n)
        .map(|i| Line::from(format!("{i:>6} {}", "x".repeat(width - 8))))
        .collect()
}

/// How much the peak resident set rose while `paint` ran, in KiB.
fn peak_growth_kib(paint: impl FnOnce()) -> Option<usize> {
    let before = status_kib("VmRSS")?;
    if !reset_peak() {
        return None;
    }
    paint();
    Some(status_kib("VmHWM")?.saturating_sub(before))
}

#[test]
fn writing_ten_thousand_rows_above_the_region_holds_a_slice_not_the_batch() {
    const WIDTH: u16 = 200;
    const ROWS: usize = 10_000;
    // The old whole-batch buffer: ~40 bytes a cell. Its own figure, so the
    // bound below is stated against what it replaced.
    let batch_kib = ROWS * usize::from(WIDTH) * 40 / 1024;
    let bound_kib = 4 * 1024;
    let app = App::new();
    let mut term = InlineViewport::offscreen(WIDTH, 50);

    // An ordinary commit: queued, then written by the next draw.
    term.insert_before(rows(ROWS, usize::from(WIDTH)));
    let Some(grew) = peak_growth_kib(|| term.draw(5, |_, _| {}, &app).expect("the paint")) else {
        eprintln!("skipping: no /proc/self/status or clear_refs here");
        return;
    };
    assert!(
        grew < bound_kib,
        "a {ROWS}-row commit raised the peak by {grew} KiB (the whole batch \
         as one buffer is {batch_kib} KiB; the bound is {bound_kib} KiB)"
    );

    // A purge rebuild writes its whole tail the same way.
    let tail = rows(ROWS, usize::from(WIDTH));
    let grew = peak_growth_kib(|| {
        term.reflow(tail, None, 5, |_, _| {}, &app)
            .expect("the rebuild")
    })
    .expect("read above");
    assert!(
        grew < bound_kib,
        "a {ROWS}-row rebuild raised the peak by {grew} KiB (the whole batch \
         as one buffer is {batch_kib} KiB; the bound is {bound_kib} KiB)"
    );
}
