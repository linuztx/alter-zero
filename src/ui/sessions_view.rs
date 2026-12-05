//! The **Agents** page: the agents running side by side, and the switch
//! between them. See `docs/sessions/live-sessions.md`.
//!
//! The `/export` page's frame — the family's rules and two-column inset, the
//! `❯` marker on the highlighted row, the dim hint — over the roster the deck
//! injected ([`App::live_sessions`]): one row per agent, `{n}. {title}`, the
//! agent on screen marked `(current)`, every row ending on its status in one
//! column (`working`, `needs input`, `done`, `ready`). At most
//! [`SESSIONS_MENU_MAX_ROWS`] rows show at once, windowed round the highlight.
//! An armed `x` turns the hint row into the warning of what a second `x`
//! stops. [`sessions_view_lines`] builds the whole framed body line by line,
//! so the height is content-driven and falls out as `lines.len()`.

use super::menu::menu_window;
use super::model_view::{model_placeholder_row, model_rule, model_wrapped_rows};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize};
use super::*;

use crate::app::{LiveSession, LiveSessionState};

/// The title row, in the pages' title dress.
fn title_line(width: u16) -> Line<'static> {
    super::header::page_title_line(SESSIONS_TITLE, width)
}

/// A status's word on its row.
const fn status_label(state: LiveSessionState) -> &'static str {
    match state {
        LiveSessionState::Ready => "ready",
        LiveSessionState::Working => "working",
        LiveSessionState::NeedsInput => "needs input",
        LiveSessionState::Done => "done",
    }
}

/// A status's colour: the ones that call for a look stand out, the idle one
/// rests dim.
fn status_color(state: LiveSessionState) -> Color {
    match state {
        LiveSessionState::Ready => model_meta_color(),
        LiveSessionState::Working => sessions_working_color(),
        LiveSessionState::NeedsInput => sessions_attention_color(),
        LiveSessionState::Done => sessions_done_color(),
    }
}

/// The columns a row takes before its status: indent, marker, number, title
/// and the `(current)` mark — what the status column lines up after.
fn left_cols(index: usize, session: &LiveSession) -> usize {
    let title = session.title.as_deref().unwrap_or(SESSIONS_UNTITLED);
    let current = if session.current {
        cols(SESSIONS_CURRENT)
    } else {
        0
    };
    cols(MODEL_INDENT)
        + cols(HOOKS_MARKER)
        + cols(&format!("{}. ", index + 1))
        + cols(title)
        + current
}

/// One agent's row: `{marker}{n}. {title}[ (current)]`, padded to `column`,
/// then the gap and the status. The highlighted row wears the accent and the
/// marker (the palette's whole-row rule); the others the muted ink. The title
/// gives way first when the row is too narrow, then everything is clamped to
/// `width`.
fn session_line(
    index: usize,
    session: &LiveSession,
    selected: bool,
    column: usize,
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
    let number = format!("{}. ", index + 1);
    let current = if session.current {
        SESSIONS_CURRENT
    } else {
        ""
    };
    let lead = cols(MODEL_INDENT) + cols(marker) + cols(&number);
    let room = column.saturating_sub(lead + cols(current)).max(1);
    let title = ellipsize(session.title.as_deref().unwrap_or(SESSIONS_UNTITLED), room);
    let used = lead + cols(&title) + cols(current);
    let pad = column.saturating_sub(used);
    clamp_spans(
        vec![
            Span::raw(MODEL_INDENT),
            Span::styled(marker.to_string(), marker_style),
            Span::styled(number, number_style),
            Span::styled(title, title_style),
            Span::styled(current.to_string(), Style::new().fg(model_meta_color())),
            Span::raw(" ".repeat(pad)),
            Span::raw(SESSIONS_STATUS_GAP),
            Span::styled(
                status_label(session.state).to_string(),
                Style::new().fg(status_color(session.state)),
            ),
        ],
        width as usize,
    )
}

/// The row under the list: the key hint — or, while an `x` is armed, what a
/// second one stops.
fn hint_rows(app: &App, width: u16) -> Vec<Line<'static>> {
    let armed = app
        .sessions_page
        .as_ref()
        .and_then(|page| page.confirm_end)
        .and_then(|index| Some((index, app.live_sessions.get(index)?)));
    match armed {
        Some((index, session)) => {
            let doing = if session.state == LiveSessionState::NeedsInput {
                "it is waiting for you"
            } else {
                "it is still working"
            };
            model_wrapped_rows(
                &format!("x again to end agent {} — {doing}", index + 1),
                sessions_attention_color(),
                width,
            )
        }
        None => vec![model_placeholder_row(
            SESSIONS_HINT,
            model_meta_color(),
            width,
        )],
    }
}

/// The whole framed page as lines: a top rule, the title, the dim blurb, the
/// windowed rows, the hint, and a bottom rule — built as **blocks** joined by
/// exactly one blank row, so no two blank rows ever stack and none hugs
/// either rule (`docs/architecture/view-flow.md` *The frame hugs its
/// content*). What [`render_sessions_page`] paints and `sessions_menu_rows`
/// counts. Empty when the page is closed.
#[must_use]
pub fn sessions_view_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let Some(page) = app.sessions_page.as_ref() else {
        return Vec::new();
    };
    let sessions = &app.live_sessions;
    let selected = page.selected.min(sessions.len().saturating_sub(1));
    let offset = menu_window(sessions.len(), selected, SESSIONS_MENU_MAX_ROWS);
    let shown = sessions
        .iter()
        .enumerate()
        .skip(offset)
        .take(SESSIONS_MENU_MAX_ROWS);
    // The status column sits after the widest row on screen — clamped so the
    // widest status still fits on the row.
    let widest_status = cols(status_label(LiveSessionState::NeedsInput));
    let column = shown
        .clone()
        .map(|(i, session)| left_cols(i, session))
        .max()
        .unwrap_or(0)
        .min((width as usize).saturating_sub(cols(SESSIONS_STATUS_GAP) + widest_status));
    let rows: Vec<Line<'static>> = shown
        .map(|(i, session)| session_line(i, session, i == selected, column, width))
        .collect();
    let blocks: Vec<Vec<Line<'static>>> = vec![
        vec![title_line(width)],
        model_wrapped_rows(SESSIONS_BLURB, model_meta_color(), width),
        rows,
        hint_rows(app, width),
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

/// The rows the page's frame occupies — the built page's line count
/// ([`sessions_view_lines`]).
pub(super) fn sessions_menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(sessions_view_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height while the Agents page is open, or `None`
/// when it isn't. Like every sibling page it replaces the composer, and only
/// the composer: the streaming strip keeps its rows above it, so opening the
/// page mid-turn never hides the running turn. Clamped to the terminal.
#[must_use]
pub fn sessions_page_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.sessions_page.as_ref()?;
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
pub fn render_sessions_page(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, sessions_view_lines(app, area.width));
}
