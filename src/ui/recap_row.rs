//! The strip's row while `/recap` is written (`docs/sessions/recap.md` *While
//! it is written*): a running bullet over a dim `Recapping…`, at rest above
//! the box — built from the `● Thinking…` header's bullet, which blinks the
//! same way. **Live only**: the record is the recap's cell the answer
//! commits. Whether it shows is the pure state on `App`
//! ([`App::recap_pending`]); this module only dresses it.

use super::layout::strip_has_status;
use super::theme::*;
use super::tool::bullet_span;
use super::*;

/// How many strip rows the recap row takes for `app` at `width` — exactly
/// [`recap_row_lines`]'s count. Its share of
/// [`hang_rows`](super::layout::hang_rows).
#[must_use]
pub fn recap_rows(app: &App, width: u16) -> u16 {
    u16::try_from(recap_row_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The row for `app` at `width`: `● Recapping…` while a `/recap` is being
/// written, nothing otherwise.
#[must_use]
pub fn recap_row_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    // A recap is asked only between turns, so the row sits where the idle
    // task block does; with a status line (an agent session view's, say)
    // there is no room for a row about another conversation.
    if !app.recap_pending() || strip_has_status(app) || app.viewed_agent().is_some() {
        return Vec::new();
    }
    let _ = width; // one row, far shorter than any width the box allows
    vec![Line::from(vec![
        bullet_span(tool_running_color(), Some(app.pulse())),
        Span::styled(RECAP_RUNNING.to_string(), Style::new().fg(tool_dim_color())),
    ])]
}
