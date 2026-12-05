//! The **Agents** page — every live session side by side in this terminal,
//! opened by ← on an empty composer. See `docs/sessions/live-sessions.md`.
//!
//! The `/export` page's frame — the family's rules and two-column inset, the
//! `❯` marker on the highlighted row, the dim hint — over one row per live
//! session: its number, the `●` on the session on screen (`◯` on the others,
//! the ↓ roster's marks), its title, and what it is doing, flush at the
//! row's right inset. [`sessions_view_lines`] builds the whole framed body
//! line by line, so the height is content-driven and falls out as
//! `lines.len()`.

use super::model_view::{model_placeholder_row, model_rule, model_wrapped_rows};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize};
use super::*;

use crate::app::{LiveSessionRow, LiveSessionState};

/// The title row: `Agents`, in the pages' title dress
/// ([`page_title_line`](super::header::page_title_line)).
fn title_line(width: u16) -> Line<'static> {
    super::header::page_title_line(SESSIONS_TITLE, width)
}

/// The colour a state reads in.
fn state_color(state: LiveSessionState) -> Color {
    match state {
        LiveSessionState::Working(_) => sessions_working_color(),
        LiveSessionState::Waiting => sessions_waiting_color(),
        LiveSessionState::Finished => sessions_finished_color(),
        LiveSessionState::Idle => sessions_idle_color(),
    }
}

/// One session's row: `{marker}{n}. {bullet}{title}{pad}{state}`. The `❯`
/// marker, number and title in the accent on the highlighted row (the
/// palette's whole-row rule), the muted ink and a blank marker on the
/// others; the `●` on the session on screen in green. The state sits flush
/// at the row's right inset — the frame's own two columns — and the title is
/// what gives way when the row is narrow.
fn session_line(
    index: usize,
    row: &LiveSessionRow,
    selected: bool,
    current: bool,
    width: u16,
) -> Line<'static> {
    let accent = Style::new().fg(model_selected_color());
    let (marker, marker_style, number_style, title_style) = if selected {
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
    let (bullet, bullet_style) = if current {
        (
            SESSIONS_CURRENT_BULLET,
            Style::new().fg(sessions_current_color()),
        )
    } else {
        (SESSIONS_OTHER_BULLET, Style::new().fg(model_meta_color()))
    };
    let number = format!("{}. ", index + 1);
    let state = row.state.label();
    let title = row.title.as_deref().unwrap_or(SESSIONS_UNTITLED);
    // The row spans the frame's inset on both sides.
    let inner = (width as usize).saturating_sub(cols(MODEL_INDENT));
    let head = cols(MODEL_INDENT) + cols(marker) + cols(&number) + cols(bullet);
    let room = inner.saturating_sub(head + SESSIONS_STATE_GAP + cols(&state));
    let title = ellipsize(title, room);
    let pad = inner.saturating_sub(head + cols(&title) + cols(&state));
    clamp_spans(
        vec![
            Span::raw(MODEL_INDENT),
            Span::styled(marker.to_string(), marker_style),
            Span::styled(number, number_style),
            Span::styled(bullet.to_string(), bullet_style),
            Span::styled(title, title_style),
            Span::raw(" ".repeat(pad)),
            Span::styled(state, Style::new().fg(state_color(row.state))),
        ],
        width as usize,
    )
}

/// The whole framed page as lines: a top rule, the title, the dim blurb,
/// one row per live session, the key hint, and a bottom rule — built as
/// **blocks** joined by exactly one blank row (the `/login` page rule), so no
/// two blank rows ever stack and none hugs either rule
/// (`docs/architecture/view-flow.md` *The frame hugs its content*). What
/// [`render_sessions_picker`] paints (bottom-anchored) and
/// `sessions_menu_rows` counts, so the reserved height and the painted rows
/// can never disagree. Empty when the page is closed.
#[must_use]
pub fn sessions_view_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let Some(picker) = app.sessions_picker.as_ref() else {
        return Vec::new();
    };
    let (rows, current) = app.live_sessions().map_or((&[][..], 0), |sessions| {
        (sessions.rows.as_slice(), sessions.current)
    });
    let rows: Vec<Line<'static>> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| session_line(i, row, i == picker.selected, i == current, width))
        .collect();
    let blocks: Vec<Vec<Line<'static>>> = vec![
        vec![title_line(width)],
        model_wrapped_rows(SESSIONS_BLURB, model_meta_color(), width),
        rows,
        vec![model_placeholder_row(
            SESSIONS_HINT,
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
/// ([`sessions_view_lines`]). What [`sessions_picker_height`] reserves under
/// the strip, and what `render_live` hands [`render_sessions_picker`].
#[must_use]
pub(super) fn sessions_menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(sessions_view_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the Agents page is open, or `None`
/// when it isn't (the caller then falls back to [`live_height`]). Like every
/// sibling picker it **replaces** the composer — and only the composer: the
/// streaming strip keeps its rows above it, so opening the page mid-turn
/// never hides the running turn. Clamped to the terminal height.
#[must_use]
pub fn sessions_picker_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.sessions_picker.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        sessions_menu_rows(app, width),
        term_height,
    ))
}

/// Render the **inline** Agents page into the live region, in place of the
/// composer — bottom-anchored, so a squeezed area keeps the rows, the hint
/// and the closing rule on screen while the skipped top flows into
/// scrollback (`docs/architecture/view-flow.md`). Pure — `render_live`
/// paints this.
pub fn render_sessions_picker(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, sessions_view_lines(app, area.width));
}
