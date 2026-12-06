//! The notice a conversation open in another app shows in place of the
//! composer. See `docs/sessions/session-lock.md`.
//!
//! codex's card in the page family's frame: the top rule; the 🔒 and the
//! title in the pages' dress, with `r to retry` right-aligned on the same
//! row when the title is one row with room beside it, and on a row of its
//! own under the title when it is not; the dim line saying what to do; a
//! gap; the hint row; the bottom rule. The title's wrapped rows and the
//! body hang at the title's column. [`open_elsewhere_lines`] builds it line
//! by line, so the height is the line count, and a terminal too short for
//! it sheds the hint row first.

use super::model_view::{first_page_that_fits, model_rule};
use super::theme::*;
use super::wrap::{clamp_spans, cols, wrap_text};
use super::*;

use crate::app::{OPEN_ELSEWHERE_BODY, OPEN_ELSEWHERE_TITLE};

/// The column the title, its wrapped rows, the retry key's own row and the
/// body hang at: the inset, the lock and the gap after it.
fn title_column() -> usize {
    cols(MODEL_INDENT) + cols(OPEN_ELSEWHERE_LOCK) + cols(OPEN_ELSEWHERE_LOCK_GAP)
}

/// `text` word-wrapped to the room right of the title column.
fn wrapped_at_title_column(text: &str, width: u16) -> Vec<String> {
    let room = usize::from(width).saturating_sub(title_column()).max(1);
    wrap_text(text, u16::try_from(room).unwrap_or(u16::MAX))
}

/// The retry key in the accent, then its dim label.
fn retry_spans() -> [Span<'static>; 2] {
    [
        Span::styled(
            OPEN_ELSEWHERE_RETRY_KEY,
            Style::new().fg(open_elsewhere_key_color()),
        ),
        Span::styled(
            OPEN_ELSEWHERE_RETRY_LABEL,
            Style::new().fg(open_elsewhere_text_color()),
        ),
    ]
}

/// The lock and the title, then `r to retry`: on the title's row, two
/// columns in from the edge (the inset's mirror), when the title is one row
/// with room for both; else on a row of its own at the title column.
fn title_rows(width: u16) -> Vec<Line<'static>> {
    let column = title_column();
    let mut rows: Vec<Vec<Span<'static>>> = wrapped_at_title_column(OPEN_ELSEWHERE_TITLE, width)
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let mut spans = if i == 0 {
                vec![
                    Span::raw(MODEL_INDENT),
                    Span::raw(OPEN_ELSEWHERE_LOCK),
                    Span::raw(OPEN_ELSEWHERE_LOCK_GAP),
                ]
            } else {
                vec![Span::raw(" ".repeat(column))]
            };
            spans.extend(super::header::page_title_spans(text));
            spans
        })
        .collect();
    let retry = cols(OPEN_ELSEWHERE_RETRY_KEY) + cols(OPEN_ELSEWHERE_RETRY_LABEL);
    let width = usize::from(width);
    let first: usize = rows
        .first()
        .map_or(0, |spans| spans.iter().map(|s| cols(&s.content)).sum());
    if rows.len() == 1 && first + OPEN_ELSEWHERE_RETRY_GAP + retry + cols(MODEL_INDENT) <= width {
        let gap = width - first - retry - cols(MODEL_INDENT);
        rows[0].push(Span::raw(" ".repeat(gap)));
        rows[0].extend(retry_spans());
    } else {
        let mut spans = vec![Span::raw(" ".repeat(column))];
        spans.extend(retry_spans());
        rows.push(spans);
    }
    rows.into_iter()
        .map(|spans| clamp_spans(spans, width))
        .collect()
}

/// The dim line under the title, wrapped at the title column.
fn body_rows(width: u16) -> Vec<Line<'static>> {
    let indent = " ".repeat(title_column());
    wrapped_at_title_column(OPEN_ELSEWHERE_BODY, width)
        .into_iter()
        .map(|text| {
            clamp_spans(
                vec![
                    Span::raw(indent.clone()),
                    Span::styled(text, Style::new().fg(open_elsewhere_text_color())),
                ],
                usize::from(width),
            )
        })
        .collect()
}

/// The hint row: as many of the [`OPEN_ELSEWHERE_HINTS`] pairs as fit the
/// width, from the left — a pair is shed whole, never wrapped or cut.
/// `None` when not even the first fits.
fn hint_row(width: u16) -> Option<Line<'static>> {
    let key = Style::new().fg(open_elsewhere_key_color());
    let text = Style::new().fg(open_elsewhere_text_color());
    let mut spans = vec![Span::raw(MODEL_INDENT)];
    let mut used = cols(MODEL_INDENT);
    for (i, (name, label)) in OPEN_ELSEWHERE_HINTS.iter().enumerate() {
        let separator = if i == 0 {
            ""
        } else {
            OPEN_ELSEWHERE_HINT_SEPARATOR
        };
        let need = cols(separator) + cols(name) + cols(label);
        if used + need > usize::from(width) {
            break;
        }
        if !separator.is_empty() {
            spans.push(Span::styled(separator, text));
        }
        spans.push(Span::styled(*name, key));
        spans.push(Span::styled(*label, text));
        used += need;
    }
    (spans.len() > 1).then(|| Line::from(spans))
}

/// The framed page as lines: the rule, the title rows, the body, a gap and
/// the hint row, the rule — or, on a terminal too short for that, the same
/// without the gap and the hint row (the retry key stays on the title's
/// row). What [`render_open_elsewhere`] paints and `open_elsewhere_rows`
/// counts, so the reserved height and the painted rows can never disagree
/// (`docs/architecture/view-flow.md`). Empty while the notice is not showing.
#[must_use]
pub fn open_elsewhere_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    if app.open_elsewhere.is_none() {
        return Vec::new();
    }
    let page = |hints: bool| {
        let mut lines = vec![model_rule(width)];
        lines.extend(title_rows(width));
        lines.extend(body_rows(width));
        if hints && let Some(hint) = hint_row(width) {
            lines.push(Line::default());
            lines.push(hint);
        }
        lines.push(model_rule(width));
        lines
    };
    first_page_that_fits(height, &[&|| page(true), &|| page(false)])
}

/// The rows the page occupies — the built page's line count.
pub(super) fn open_elsewhere_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(open_elsewhere_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height while the notice shows, or `None` when it
/// does not. Like every page it replaces only the composer, the strip above
/// keeping its rows. Clamped to the terminal height.
#[must_use]
pub fn open_elsewhere_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.open_elsewhere.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        open_elsewhere_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the notice into the live region in place of the composer —
/// bottom-anchored like every framed page (`docs/architecture/view-flow.md`).
/// Pure — `render_live` paints this.
pub fn render_open_elsewhere(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        open_elsewhere_lines(app, area.width, area.height),
    );
}
