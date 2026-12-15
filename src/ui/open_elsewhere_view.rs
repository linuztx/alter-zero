//! The open-elsewhere notice's page. See `docs/sessions/session-lock.md`
//! and `docs/sessions/agent-center.md`.
//!
//! The framed page in the composer's seat while the conversation on screen
//! is another alter-zero's — codex's read-only card
//! (`ReadOnlyThread::ExternalWriter`) in the house frame: the `🔒` and the
//! title in the page-title dress with `r to retry` flush right beside it (on a
//! row of its own when the title leaves no room), the dim message hanging
//! under the title's text, a gap and the key hint, between the two rules.
//! Built line by line, so the height the region reserves
//! ([`open_elsewhere_height`]) and the rows the paint draws
//! ([`render_open_elsewhere`]) can never disagree.
//!
//! The notice opens on a `--continue` boot's first frame, so it must never
//! flow: a flowed page purge-rebuilds the screen when it closes, which at
//! startup would wipe the terminal's own scrollback (the startup review's
//! rule, `docs/config/config-review.md`). On a terminal too short for it the
//! page sheds rows instead (`docs/architecture/view-flow.md`) — the gap, a
//! wrapped agents hint, the other hints, the message, then the rules. On
//! fewer rows than the title takes, the title is cut to one, so every
//! terminal at least a row tall gets a page that fits.

use super::header::page_title_spans;
use super::model_view::model_rule;
use super::theme::*;
use super::wrap::{cols, ellipsize, wrap_text};
use super::*;

use crate::app::OPEN_ELSEWHERE_TITLE;

/// What one rung of the shed ladder keeps besides the title.
#[derive(Debug, Clone, Copy)]
struct Shape {
    rules: bool,
    message: bool,
    hint: bool,
    gap: bool,
}

/// The rungs, most complete first, each a page no taller than the one
/// before it — so the region's height, the paint and the cursor seat build
/// the same page whichever of the terminal's height and the region's they
/// are handed (`model_view::first_page_that_fits`'s rule). The last rung,
/// the title cut to one row, follows them ([`cut_title`]).
const LADDER: [Shape; 5] = [
    Shape {
        rules: true,
        message: true,
        hint: true,
        gap: true,
    },
    Shape {
        rules: true,
        message: true,
        hint: true,
        gap: false,
    },
    Shape {
        rules: true,
        message: true,
        hint: false,
        gap: false,
    },
    Shape {
        rules: true,
        message: false,
        hint: false,
        gap: false,
    },
    Shape {
        rules: false,
        message: false,
        hint: false,
        gap: false,
    },
];

/// The columns the title's text hangs at: the frame's inset and the glyph.
fn hang() -> usize {
    cols(MODEL_INDENT) + cols(OPEN_ELSEWHERE_MARK)
}

/// The room a row hanging under the title's text has for its words.
fn hung_room(width: u16) -> u16 {
    u16::try_from(usize::from(width).saturating_sub(hang()).max(1)).unwrap_or(u16::MAX)
}

/// A row's lead: the inset and the glyph on the title's first row, blanks
/// as wide under it.
fn lead(first: bool) -> Vec<Span<'static>> {
    if first {
        vec![Span::raw(MODEL_INDENT), Span::raw(OPEN_ELSEWHERE_MARK)]
    } else {
        vec![Span::raw(" ".repeat(hang()))]
    }
}

/// `r to retry`: the key in the accent, its label dim.
fn retry_spans() -> [Span<'static>; 2] {
    let (key, label) = OPEN_ELSEWHERE_RETRY;
    [
        Span::styled(key, Style::new().fg(model_selected_color())),
        Span::styled(label, Style::new().fg(model_meta_color())),
    ]
}

/// The title's rows: the glyph and the title in the page-title dress,
/// word-wrapped under its own first column, with `r to retry` flush right
/// on its row when the title takes one row and leaves
/// [`OPEN_ELSEWHERE_RETRY_GAP`] columns before it — codex's rule, with the
/// frame's inset kept on the right as on the left — or on a row of its own
/// under the title's text when it does not.
fn title_rows(width: u16) -> Vec<Line<'static>> {
    let wrapped = wrap_text(OPEN_ELSEWHERE_TITLE, hung_room(width));
    let mut rows: Vec<Line<'static>> = wrapped
        .iter()
        .enumerate()
        .map(|(i, part)| {
            let mut spans = lead(i == 0);
            spans.extend(page_title_spans(part));
            Line::from(spans)
        })
        .collect();
    let (key, label) = OPEN_ELSEWHERE_RETRY;
    let retry = cols(key) + cols(label);
    let title = hang() + cols(OPEN_ELSEWHERE_TITLE);
    let edge = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    match rows.as_mut_slice() {
        [row] if title + OPEN_ELSEWHERE_RETRY_GAP + retry <= edge => {
            row.spans.push(Span::raw(" ".repeat(edge - retry - title)));
            row.spans.extend(retry_spans());
        }
        _ => {
            let mut spans = lead(false);
            spans.extend(retry_spans());
            rows.push(Line::from(spans));
        }
    }
    rows
}

/// The dim message, word-wrapped under the title's text.
fn message_rows(width: u16) -> Vec<Line<'static>> {
    let style = Style::new().fg(model_meta_color());
    wrap_text(OPEN_ELSEWHERE_MESSAGE, hung_room(width))
        .into_iter()
        .map(|row| {
            let mut spans = lead(false);
            spans.push(Span::styled(row, style));
            Line::from(spans)
        })
        .collect()
}

/// The key hint at the frame's inset: each key in the accent beside its dim
/// label, joined by the dim separator, and broken between entries rather
/// than inside one where the row is too narrow for them all (a label too
/// wide for any row is `…`-cut).
fn hint_rows(width: u16, agents: bool) -> Vec<Line<'static>> {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT)).max(1);
    let accent = Style::new().fg(model_selected_color());
    let dim = Style::new().fg(model_meta_color());
    let separator = cols(OPEN_ELSEWHERE_HINT_SEPARATOR);
    let mut rows: Vec<(usize, Vec<Span<'static>>)> = Vec::new();
    let last = agents.then_some(FOOTER_AGENTS_HINT);
    for (key, label) in OPEN_ELSEWHERE_HINTS.iter().copied().chain(last) {
        let label = ellipsize(label, room.saturating_sub(cols(key)));
        let entry = cols(key) + cols(&label);
        let spans = [Span::styled(key, accent), Span::styled(label, dim)];
        match rows.last_mut() {
            Some((used, row)) if *used + separator + entry <= room => {
                row.push(Span::styled(OPEN_ELSEWHERE_HINT_SEPARATOR, dim));
                row.extend(spans);
                *used += separator + entry;
            }
            _ => {
                let mut row = vec![Span::raw(MODEL_INDENT)];
                row.extend(spans);
                rows.push((entry, row));
            }
        }
    }
    rows.into_iter().map(|(_, row)| Line::from(row)).collect()
}

/// One rung's page.
fn build(shape: Shape, width: u16, agents: bool) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if shape.rules {
        lines.push(model_rule(width));
    }
    lines.extend(title_rows(width));
    if shape.message {
        lines.extend(message_rows(width));
    }
    if shape.hint {
        if shape.gap {
            lines.push(Line::default());
        }
        lines.extend(hint_rows(width, agents));
    }
    if shape.rules {
        lines.push(model_rule(width));
    }
    lines
}

/// The last rung: the glyph and the title `…`-cut to one row, for a terminal
/// with fewer rows than the title takes.
fn cut_title(width: u16) -> Vec<Line<'static>> {
    let mut spans = lead(true);
    spans.extend(page_title_spans(&ellipsize(
        OPEN_ELSEWHERE_TITLE,
        usize::from(width).saturating_sub(hang()),
    )));
    vec![Line::from(spans)]
}

/// The framed notice for a terminal `height` rows tall, as lines — the first
/// rung of the ladder that fits it. What [`render_open_elsewhere`] paints
/// and `open_elsewhere_rows` counts. Empty when the notice is closed.
#[must_use]
pub fn open_elsewhere_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    if app.open_elsewhere.is_none() {
        return Vec::new();
    }
    let agents = app.agent_center_enabled();
    let rows = usize::from(height);
    for shape in LADDER {
        let page = build(shape, width, agents);
        if page.len() <= rows {
            return page;
        }
        // Once the gap has gone, preserve the other shortcuts if the
        // optional last entry alone pushed them onto an extra row.
        if agents && shape.hint && !shape.gap && page.len() == rows + 1 {
            let shorter = build(shape, width, false);
            if shorter.len() <= rows {
                return shorter;
            }
        }
    }
    cut_title(width)
}

/// The rows the notice's own frame occupies — the built page's line count.
pub(super) fn open_elsewhere_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(open_elsewhere_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height while the notice is open, `None` when it
/// isn't. Like every page in the composer's seat it replaces only the
/// composer: the streaming strip keeps its rows above it, so a retry's toast
/// shows over the notice. Clamped to the terminal height.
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
/// bottom-anchored like every framed page (`docs/architecture/view-flow.md`),
/// though its ladder keeps it from ever needing to be. Pure — `render_live`
/// paints this.
pub fn render_open_elsewhere(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        open_elsewhere_lines(app, area.width, area.height),
    );
}
