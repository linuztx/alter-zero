//! The `/archive` confirmation page and the two-answer frame shared with
//! `/goal` and `/logout` (docs/providers/logout.md). See `docs/sessions/archive.md` and `docs/slash-commands/goal.md`.
//!
//! The `/export` page's frame ([`super::export_view`]) — the family's rules
//! and two-column inset, the `❯` marker on the highlighted row, the dim hint
//! — over the page's two answers, with the warning as the blurb under the
//! title and the highlighted answer's description under the list.
//! [`archive_view_lines`] builds the whole framed body line by line, so the
//! height is content-driven and falls out as `lines.len()`.

use super::model_view::{model_placeholder_row, model_rule, model_wrapped_rows};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize};
use super::*;

use crate::app::ArchiveChoice;

/// One answer's row: `{marker}{n}. {label}` — the `❯` marker, number and
/// label in the accent on the highlighted row, the muted ink and a blank
/// marker on the other. Nothing follows the label: what the answer does is
/// the description under the list.
pub(super) fn answer_line(index: usize, label: &str, selected: bool, width: u16) -> Line<'static> {
    let accent = Style::new().fg(model_selected_color());
    let (marker, marker_style, number_style, label_style) = if selected {
        (
            HOOKS_MARKER,
            accent,
            accent,
            accent.add_modifier(Modifier::BOLD),
        )
    } else {
        (
            "  ",
            Style::default(),
            Style::new().fg(model_meta_color()),
            Style::new().fg(model_id_color()),
        )
    };
    let number = format!("{}. ", index + 1);
    let used = cols(MODEL_INDENT) + cols(marker) + cols(&number);
    let room = (width as usize).saturating_sub(used);
    clamp_spans(
        vec![
            Span::raw(MODEL_INDENT),
            Span::styled(marker.to_string(), marker_style),
            Span::styled(number, number_style),
            Span::styled(ellipsize(label, room), label_style),
        ],
        width as usize,
    )
}

/// The warning under the title, derived from the turn state on every frame
/// rather than stored: Yes stops a running turn, and the page says so for
/// as long as one runs.
fn warning(app: &App) -> &'static str {
    if app.turn_active() {
        ARCHIVE_WARNING_TURN
    } else {
        ARCHIVE_WARNING_IDLE
    }
}

/// The highlighted answer's description.
const fn description(choice: ArchiveChoice) -> &'static str {
    match choice {
        ArchiveChoice::Keep => ARCHIVE_KEEP_DESC,
        ArchiveChoice::Archive => ARCHIVE_DESC,
    }
}

/// The whole framed page as lines: a top rule, the title, the dim warning,
/// the two answers, the highlighted answer's description, the key hint, and
/// a bottom rule — built as **blocks** joined by exactly one blank row (the
/// `/login` page rule), so no two blank rows ever stack and none hugs
/// either rule (`docs/architecture/view-flow.md` *The frame hugs its
/// content*). What [`render_archive_confirm`] paints (bottom-anchored) and
/// `archive_menu_rows` counts, so the reserved height and the painted rows
/// can never disagree. Empty when the page is closed.
#[must_use]
pub fn archive_view_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let Some(confirm) = app.archive_confirm.as_ref() else {
        return Vec::new();
    };
    confirmation_lines(
        ARCHIVE_TITLE,
        warning(app),
        ArchiveChoice::ALL.map(|choice| (choice.label(), description(choice))),
        confirm.selected,
        width,
    )
}

/// A confirmation in the `/archive` frame. Each answer pairs its label with
/// the description shown when selected. The first answer keeps the prior state.
pub(super) fn confirmation_lines(
    title: &str,
    blurb: &str,
    answers: [(&str, &str); 2],
    selected: usize,
    width: u16,
) -> Vec<Line<'static>> {
    confirmation_with_hint(title, blurb, answers, selected, ARCHIVE_HINT, width)
}

/// A nested confirmation can go back to its list instead of closing.
pub(super) fn confirmation_with_hint(
    title: &str,
    blurb: &str,
    answers: [(&str, &str); 2],
    selected: usize,
    hint: &str,
    width: u16,
) -> Vec<Line<'static>> {
    let rows = answers
        .iter()
        .enumerate()
        .map(|(i, (label, _))| answer_line(i, label, i == selected, width))
        .collect();
    let (_, detail) = answers.get(selected).unwrap_or(&answers[0]);
    let blocks: Vec<Vec<Line<'static>>> = vec![
        vec![super::header::page_title_line(title, width)],
        model_wrapped_rows(blurb, model_meta_color(), width),
        rows,
        model_wrapped_rows(detail, model_meta_color(), width),
        vec![model_placeholder_row(hint, model_meta_color(), width)],
    ];

    let mut lines = vec![model_rule(width)];
    for (i, block) in blocks.into_iter().filter(|b| !b.is_empty()).enumerate() {
        if i > 0 {
            lines.push(Line::default());
        }
        lines.extend(block);
    }
    lines.push(model_rule(width));
    lines
}

/// The rows the page's own frame occupies — the built page's line count
/// ([`archive_view_lines`]). What [`archive_confirm_height`] reserves under
/// the strip, and what `render_live` hands [`render_archive_confirm`].
pub(super) fn archive_menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(archive_view_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/archive` confirmation is open,
/// or `None` when it isn't. Like every sibling page it **replaces** the
/// composer — and only the composer: the streaming strip keeps its rows
/// above it, so asking mid-turn never hides the running turn. Clamped to the
/// terminal height.
#[must_use]
pub fn archive_confirm_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.archive_confirm.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        archive_menu_rows(app, width),
        term_height,
    ))
}

/// Render the **inline** `/archive` confirmation into the live region, in
/// place of the composer: the question, the warning, the two answers, the
/// description, the hint, between the family's rules — bottom-anchored, so a
/// squeezed area keeps the answers, the hint and the closing rule on screen
/// while the skipped top flows into scrollback
/// (`docs/architecture/view-flow.md`). Pure — `render_live` paints this.
pub fn render_archive_confirm(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, archive_view_lines(app, area.width));
}
