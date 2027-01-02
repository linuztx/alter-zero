//! The `/warnings` page (`docs/screen/warnings.md` *The page*): what isn't
//! working, and for the highlighted one what it costs and how to fix it.
//!
//! The `/hooks` menu's list ([`super::hooks_view`]): the `❯` on the
//! highlighted row, the window's `↑`/`↓` in its marker column, its five
//! rows. The frame and the shedding are the pages' kit's
//! ([`super::model_view`]), as `/worktree` lays its checkouts out: on a short
//! terminal the detail yields, then the subtitle, then the list. Each row
//! leads with the cell's mark ([`super::warning_cell`]).

use super::model_view::{
    compact_page, first_page_that_fits, framed_page, list_counter_line, list_window,
    marked_row_head_with, model_placeholder_row, model_wrapped_rows, picker_header,
    placeholder_window, spoken_hint_row,
};
use super::theme::*;
use super::warning_cell::severity_mark;
use super::wrap::{cols, ellipsize};
use super::*;
use crate::warnings::{Fix, Warning};

/// What Enter does to a warning, as the hint says it — nothing for one it
/// does nothing to.
fn enter_hint(fix: &Fix) -> Option<String> {
    match fix {
        Fix::Copy(_) => Some(WARNINGS_HINT_COPY.to_string()),
        fix => fix
            .command()
            .map(|command| format!("{WARNINGS_HINT_OPEN}{command}")),
    }
}

/// The page's hint: what each key does now.
fn hint(lit: Option<&Warning>, width: u16) -> Vec<Line<'static>> {
    let mut clauses = Vec::new();
    if let Some(warning) = lit {
        clauses.push(WARNINGS_HINT_MOVE.to_string());
        clauses.extend(enter_hint(&warning.fix));
    }
    clauses.push(WARNINGS_HINT_CLOSE.to_string());
    vec![spoken_hint_row(&clauses.join(FOOTER_SEPARATOR), width)]
}

/// One warning's row behind `marker`: its mark, and its title cut to the
/// row, since what it cuts the detail says.
fn warning_row(
    warning: &Warning,
    marker: &'static str,
    selected: bool,
    width: u16,
) -> Line<'static> {
    let mark = severity_mark(warning.severity);
    let lead = cols(MODEL_INDENT) + cols(marker) + cols(&mark.content) + 1;
    let title = ellipsize(&warning.title, usize::from(width).saturating_sub(lead));
    // The head is the indent, the marker and the name: the mark goes between
    // the last two.
    let mut spans = marked_row_head_with(HOOKS_MARKER, &title, selected);
    if !selected {
        spans[1] = Span::styled(marker, Style::new().fg(model_meta_color()));
    }
    spans.insert(2, Span::raw(" "));
    spans.insert(2, mark);
    super::wrap::clamp_spans(spans, usize::from(width))
}

/// The whole framed page as lines on a terminal `height` rows tall: a top
/// rule, the title over its subtitle, the warnings, the highlighted one's
/// detail, the key hint, and a bottom rule — the first of its pages that
/// fits (`first_page_that_fits`). What [`render_warnings_page`] paints
/// (bottom-anchored) and `warnings_menu_rows` counts, so the reserved height
/// and the painted rows can never disagree. Empty when the page is closed.
#[must_use]
pub fn warnings_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let Some(page) = app.warnings_page.as_ref() else {
        return Vec::new();
    };
    let warnings = app.warnings().open();
    let len = warnings.len();
    let selected = page.selected.min(len.saturating_sub(1));
    let lit = warnings.get(selected).copied();
    let title = super::header::page_title_line(WARNINGS_TITLE, width);
    let hint = hint(lit, width);
    let Some(lit) = lit else {
        // The last one was fixed with the page open.
        let fixed = model_wrapped_rows(WARNINGS_NONE, model_meta_color(), width);
        return first_page_that_fits(
            height,
            &[
                &|| {
                    framed_page(
                        vec![vec![title.clone()], fixed.clone(), hint.clone()],
                        width,
                    )
                },
                &|| {
                    let window = |max: usize| placeholder_window(&fixed, max);
                    compact_page(height, &title, &window, &hint, width)
                },
            ],
        );
    };
    let window = |max: usize| {
        let (above, range, below) = list_window(len, selected, max);
        let (first, last) = (range.start, range.end.saturating_sub(1));
        let rows: Vec<Line<'static>> = range
            .map(|i| {
                // The window's own arrows, where a row hides others; the
                // compact page has a slot for them, and one row no column.
                let marker = if max < HOOKS_MENU_MAX_ROWS {
                    WARNINGS_NO_MARKER
                } else if i == first && above > 0 {
                    HOOKS_UP_MARKER
                } else if i == last && below > 0 {
                    HOOKS_DOWN_MARKER
                } else {
                    WARNINGS_NO_MARKER
                };
                warning_row(warnings[i], marker, i == selected, width)
            })
            .collect();
        (above, rows, below)
    };
    let list = || {
        let (_, mut rows, _) = window(HOOKS_MENU_MAX_ROWS);
        if len > HOOKS_MENU_MAX_ROWS {
            rows.push(list_counter_line(selected, len));
        }
        rows
    };
    let header = || picker_header(WARNINGS_TITLE, WARNINGS_SUBTITLE, width);
    first_page_that_fits(
        height,
        &[
            &|| {
                let detail = model_wrapped_rows(&lit.detail, model_meta_color(), width);
                framed_page(vec![header(), list(), detail, hint.clone()], width)
            },
            &|| {
                let detail = model_placeholder_row(&lit.detail, model_meta_color(), width);
                framed_page(vec![header(), list(), vec![detail], hint.clone()], width)
            },
            &|| framed_page(vec![header(), list(), hint.clone()], width),
            &|| framed_page(vec![vec![title.clone()], list(), hint.clone()], width),
            &|| compact_page(height, &title, &window, &hint, width),
        ],
    )
}

/// The rows the page's own frame occupies — the built page's line count
/// ([`warnings_view_lines`]). What [`warnings_page_height`] reserves under
/// the strip, and what `render_live` hands [`render_warnings_page`].
pub(super) fn warnings_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(warnings_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/warnings` page is open, or
/// `None` when it isn't. Like every sibling page it replaces the composer —
/// and only the composer: the streaming strip keeps its rows above it.
/// Clamped to the terminal height.
#[must_use]
pub fn warnings_page_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.warnings_page.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        warnings_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the inline `/warnings` page into the live region, in place of the
/// composer — bottom-anchored (`docs/architecture/view-flow.md`). Pure —
/// `render_live` paints this. See `docs/screen/warnings.md`.
pub fn render_warnings_page(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        warnings_view_lines(app, area.width, area.height),
    );
}
