//! The read-only `/export` page, and the plain-text export it produces.
//! See `docs/slash-commands/export.md`.
//!
//! The `/donate` page's frame — the family's rules and two-column inset,
//! the `❯` marker on the highlighted row, the dim hint — over the two
//! export targets, with the highlighted row's description under the list
//! (the `/settings` shape: the rows stay one glance wide, and what each one
//! does is said once, for the one that is about to be chosen).
//! [`export_view_lines`] builds the whole framed body line by line, so the
//! height is content-driven and falls out as `lines.len()`.
//!
//! [`export_text`] is the other half: the transcript **on screen** — the
//! Ctrl+O view's own rows, built by the same walk — as plain text, at the
//! width it is asked for. The styles are dropped and nothing else is
//! touched, so a file reads exactly as the terminal did.

use super::cached_lines::CachedLines;
use super::model_view::{model_placeholder_row, model_rule, model_wrapped_rows};
use super::theme::*;
use super::transcript::{agent_transcript_rows, transcript_rows};
use super::wrap::{clamp_spans, cols, ellipsize};
use super::*;

use crate::app::ExportTarget;

/// The title row: `Export conversation`, in the pages' title dress
/// ([`page_title_line`](super::header::page_title_line)).
fn title_line(width: u16) -> Line<'static> {
    super::header::page_title_line(EXPORT_TITLE, width)
}

/// One target's row: `{marker}{n}. {label}` — the `❯` marker, number and
/// label in the accent on the highlighted row (the palette's whole-row
/// rule), the muted ink and a blank marker on the other. Nothing follows the
/// label: what the row does is the description under the list.
fn target_line(index: usize, target: ExportTarget, selected: bool, width: u16) -> Line<'static> {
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
            Span::styled(ellipsize(target.label(), room), label_style),
        ],
        width as usize,
    )
}

/// The highlighted target's description: where the clipboard row sends the
/// text, or the file's shape and the directory it lands in — the session's
/// cwd as the footer shows it, so the user knows where to look before the
/// file exists ([`EXPORT_FILE_DESC_DIR_FALLBACK`] until the boundary has
/// injected one).
fn description(app: &App, target: ExportTarget) -> String {
    match target {
        ExportTarget::Clipboard => EXPORT_CLIPBOARD_DESC.to_string(),
        ExportTarget::File => {
            let dir = app
                .session
                .as_ref()
                .map_or(EXPORT_FILE_DESC_DIR_FALLBACK, |s| s.cwd.as_str());
            format!("{EXPORT_FILE_DESC_PREFIX}{dir}.")
        }
    }
}

/// The whole framed page as lines: a top rule, the title, the dim blurb,
/// the two target rows, the highlighted row's description, the key hint,
/// and a bottom rule — built as **blocks** joined by exactly one blank row
/// (the `/login` page rule), so no two blank rows ever stack and none hugs
/// either rule (`docs/architecture/view-flow.md` *The frame hugs its content*). What
/// [`render_export_picker`] paints (bottom-anchored) and `export_menu_rows`
/// counts, so the reserved height and the painted rows can never disagree
/// (`docs/architecture/view-flow.md`). Empty when the page is closed.
#[must_use]
pub fn export_view_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let Some(picker) = app.export_picker.as_ref() else {
        return Vec::new();
    };
    let selected = picker.selected;
    let rows: Vec<Line<'static>> = ExportTarget::ALL
        .iter()
        .enumerate()
        .map(|(i, target)| target_line(i, *target, i == selected, width))
        .collect();
    let highlighted = ExportTarget::ALL
        .get(selected)
        .copied()
        .unwrap_or(ExportTarget::Clipboard);
    let blocks: Vec<Vec<Line<'static>>> = vec![
        vec![title_line(width)],
        model_wrapped_rows(EXPORT_BLURB, model_meta_color(), width),
        rows,
        model_wrapped_rows(&description(app, highlighted), model_meta_color(), width),
        vec![model_placeholder_row(
            EXPORT_HINT,
            model_meta_color(),
            width,
        )],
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
/// ([`export_view_lines`]). What [`export_picker_height`] reserves under the
/// strip, and what [`render_live`] hands [`render_export_picker`].
pub(super) fn export_menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(export_view_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/export` page is open, or `None`
/// when it isn't (the caller then falls back to [`live_height`]). Like every
/// sibling picker it **replaces** the composer — and only the composer: the
/// streaming strip keeps its rows above it, so opening `/export` mid-turn
/// never hides the running turn. Clamped to the terminal height.
#[must_use]
pub fn export_picker_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.export_picker.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        export_menu_rows(app, width),
        term_height,
    ))
}

/// Render the **inline** `/export` page into the live region, in place of
/// the composer: the title, the blurb, the two rows, the description, the
/// hint, between the family's rules — bottom-anchored, so a squeezed area
/// keeps the rows, the hint and the closing rule on screen while the
/// skipped top flows into scrollback (`docs/architecture/view-flow.md`). Pure —
/// `render_live` paints this. See `docs/slash-commands/export.md`.
pub fn render_export_picker(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, export_view_lines(app, area.width));
}

/// The conversation **on screen** as plain text, at `width` columns: the
/// Ctrl+O page's own rows, top to bottom — the startup banner it opens
/// with (the mascot beside `Alter Zero (v…)`, the cwd, the
/// `/ commands  @ files  ? shortcuts` hint), then every message and every
/// tool call's full output, in order, plus the live tail mid-turn — inside a
/// subagent's session view that agent's transcript, else the main one
/// (the `/copy` rule). The styles are dropped; each row loses the padding
/// a cell carries on screen (a full-width user bubble, a right-aligned
/// stamp, the banner's padded rows); trailing blank rows go and the text
/// closes on exactly one newline. The command never exports an empty
/// conversation, so the pager's `Nothing here yet.` placeholder is never
/// reached.
///
/// One thing is rendered differently from the screen on purpose: a link
/// keeps its address — `label (url)` — whatever the terminal shows
/// (`docs/rendering/links.md` *Labelled links*). On screen the address may sit behind
/// the label as a hyperlink; text has nothing behind it, and a style is
/// exactly what this drops.
///
/// The rows are read as the walk leaves them, compact — a row's text is one
/// slice of the page's text — and written into a `String` sized to fit, so
/// the export holds the page and its text and no expanded copy of either: a
/// `String` and a `Style` per highlighted token peaked near thirty times
/// the text, and glibc kept most of it (`tests/export_memory.rs`).
#[must_use]
pub fn export_text(app: &App, width: u16) -> String {
    let rows = crate::links::with_target_display(crate::links::TargetDisplay::Shown, || {
        agent_transcript_rows(app, width).unwrap_or_else(|| transcript_rows(app, width))
    });
    plain_text(&rows)
}

/// `rows` as plain text: each row's text without the padding a cell
/// carries on screen, a line each, the trailing blank rows dropped and the
/// text closed on one newline — or nothing at all when every row is blank.
fn plain_text(rows: &CachedLines) -> String {
    let row = |i: usize| rows.row_text(i).trim_end();
    let Some(last) = (0..rows.len()).rev().find(|&i| !row(i).is_empty()) else {
        return String::new();
    };
    let mut text = String::with_capacity((0..=last).map(|i| row(i).len() + 1).sum());
    for i in 0..=last {
        text.push_str(row(i));
        text.push('\n');
    }
    text
}
