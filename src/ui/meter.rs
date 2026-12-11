//! A share of a whole as the screen shows it — a whole percent and a bar's
//! filled cells — one rule for `/usage`'s limits, `/context`'s cache share
//! and the footer's context gauge, so a share reads the same wherever it is
//! drawn (`docs/architecture/tui-design.md` *Copy*, `docs/screen/footer.md`).

/// A share as a whole percent that never claims all or none it isn't: `<1%`
/// for a sliver, `>99%` short of the whole, and a share past the whole (an
/// allowance run into overage, a context past its window) as `100%`.
/// `percent` is 0–100; it rounds half away from zero (`49.5` → `50%`).
pub(super) fn percent_text(percent: f64) -> String {
    let percent = percent.clamp(0.0, 100.0);
    if percent > 0.0 && percent < 0.5 {
        "<1%".to_string()
    } else if (99.5..100.0).contains(&percent) {
        ">99%".to_string()
    } else {
        format!("{:.0}%", percent.round())
    }
}

/// The filled cells of a `length`-cell bar at `percent` (0–100): its share,
/// rounded — any use at all keeps one cell, a share short of the whole
/// never fills the bar, and one used up always does.
pub(super) fn filled_cells(percent: f64, length: usize) -> usize {
    if length == 0 || percent <= 0.0 {
        return 0;
    }
    if percent >= 100.0 {
        return length;
    }
    let cells = (percent / 100.0 * length as f64).round() as usize;
    cells.clamp(1, length.saturating_sub(1).max(1))
}
