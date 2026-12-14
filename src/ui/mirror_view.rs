//! Native attachment, the live sibling of `agent_center_view`'s saved
//! transcript follower (`docs/agents/agent-center.md`).

use super::agent_center_view::{chat_status, clean, field_line, hint, session_line};
use super::header::page_title_line;
use super::resume_view::{PreviewFrame, hint_line, render_preview};
use super::theme::*;
use super::wrap::{clamp_spans, cols};
use super::*;
use crate::app::ChatStatus;

/// Viewer-local state, over the saved follower's scroll and transcript.
/// `lines` are already sanitized, plain display rows, not Markdown. `draft`
/// belongs to this terminal and is painted only while it controls the chat.
pub struct MirrorView<'a> {
    pub lines: &'a [String],
    pub controlling: bool,
    pub draft: &'a TextArea,
    pub gated: bool,
    /// An open gate expects text rather than a numbered choice.
    pub editing: bool,
    pub status: ChatStatus,
    pub notice: Option<&'a str>,
}

/// Last scroll position in the same window the follower settles, with
/// unsaved display rows counted as a continuation of the saved page.
#[must_use]
pub fn mirror_max_scroll(page: Option<&SessionTranscript>, lines: &[String], height: u16) -> usize {
    let saved = page.map_or(0, SessionTranscript::len);
    resume_preview_max_scroll(saved.saturating_add(lines.len()), height)
}

/// Break neither the title nor the mode for a transient notice. It rides
/// beside the status, leaving the footer for keys and the local field.
fn heading(mirror: &MirrorView<'_>, width: u16) -> Line<'static> {
    let mode = if mirror.controlling {
        MIRROR_CONTROL
    } else {
        MIRROR_TITLE
    };
    let mut spans = page_title_line(mode, width).spans;
    let (label, mark, ink) = chat_status(mirror.status);
    let dim = Style::new().fg(menu_dim_color());
    spans.push(Span::styled(FOOTER_SEPARATOR, dim));
    spans.push(Span::styled(mark, Style::new().fg(ink).bold()));
    spans.push(Span::raw(label));
    if let Some(text) = mirror.notice {
        spans.push(Span::styled(FOOTER_SEPARATOR, dim));
        spans.push(Span::styled(
            clean(text),
            Style::new().fg(status_retry_color()),
        ));
    }
    clamp_spans(spans, width.into())
}

fn footer(mirror: &MirrorView<'_>, width: u16) -> Vec<Line<'static>> {
    // Anchor the control toggle and the return route on separate rows so
    // they survive even when there's no room for the other actions.
    let back = hint(CENTER_BACK, "agents", 0);
    if !mirror.controlling {
        return vec![
            hint_line(
                &[hint(MIRROR_TOGGLE, MIRROR_TAKE, 0), hint("f", "fork", 1)],
                width,
            ),
            hint_line(
                &[
                    back,
                    hint("↑/↓", "scroll", 2),
                    hint("pgup/pgdn", "page", 3),
                    hint("end", "follow", 1),
                ],
                width,
            ),
        ];
    }
    let mut rows = Vec::new();
    let mut actions = vec![hint(MIRROR_TOGGLE, "release", 0)];
    let mut movement = vec![back];
    if !mirror.gated || mirror.editing {
        rows.push(field_line(mirror.draft, PROMPT, prompt_color(), width));
        actions.push(hint(
            "enter",
            if mirror.gated { "answer" } else { "send" },
            1,
        ));
        if !mirror.gated {
            movement.push(hint("ctrl+c", "interrupt", 1));
        }
    } else {
        actions.push(hint("1–9", "choose", 2));
        actions.push(hint("enter", "select", 1));
        movement.push(hint("↑/↓", "move", 1));
    }
    rows.push(hint_line(&actions, width));
    rows.push(hint_line(&movement, width));
    rows
}

/// A live attachment in the agent center. The saved page stays in its
/// original compact storage; the common pager borrows just the visible rows.
pub fn render_mirror(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    page: Option<&SessionTranscript>,
    mirror: &MirrorView<'_>,
) {
    let Some(preview) = app.center_preview() else {
        return;
    };
    let frame = PreviewFrame {
        title: heading(mirror, area.width),
        session: session_line(app, area.width),
        hints: footer(mirror, area.width),
        tail: mirror.lines,
    };
    render_preview(area, buf, preview, page, frame);
}

/// Bound the input *before* parsing Markdown, including a single giant
/// unfinished line, then bound display rows too for very narrow viewers.
fn streaming_tail(app: &App, text: &str, width: u16) -> Vec<Line<'static>> {
    const BYTES: usize = 8 * 1024;
    const ROWS: usize = 100;
    let start = text.ceil_char_boundary(text.len().saturating_sub(BYTES));
    let tail = &text[start..];
    let start = tail
        .rmatch_indices('\n')
        .nth(ROWS - 1)
        .map_or(0, |(i, _)| i + 1);
    // Mask before Markdown and wrapping can split a stored value across
    // display rows. Rendering is not a send and must not generate a toast.
    let (text, _) = app.mask_typed(tail[start..].to_owned());
    let mut rows = message_lines(Role::Assistant, &text, width);
    rows.drain(..rows.len().saturating_sub(ROWS));
    rows
}

/// Display rows for **only** the host's unsaved work. `width` is already
/// inset at the viewer; `height` is its full screen. Select chat cells, not
/// a scrape of the host's live region: no menus, composer, hidden context,
/// queued messages, finished cells or viewer-specific keyboard hints.
#[must_use]
pub fn mirror_lines(app: &App, width: u16, height: u16) -> Vec<String> {
    let mut rows = Vec::new();
    if let Some(text) = app.streaming_text().filter(|text| !text.is_empty()) {
        rows.extend(streaming_tail(app, text, width));
    }
    for run in app
        .visible_agents()
        .into_iter()
        .filter(|run| crate::herdr::agent_busy(run))
    {
        rows.extend(agent::single_live_agent_lines(app, run, false, width));
    }
    live::append_calls(app, width, 0, false, &mut rows);
    rows.extend(live::draft_preview_lines(
        app.tool_drafts(),
        app.pulse(),
        width,
        app.path_display(),
    ));
    if let Some(thought) = app.live_thought() {
        rows.extend(reasoning::live_reasoning_lines(thought, app.pulse(), width));
    }
    if let Some(status) = app.status().filter(|s| !s.shell) {
        rows.push(status::turn_status_line(
            status,
            app.live_verb(),
            app.spinner(),
            width,
            false,
        ));
    }
    // A gate always closes the tail. Its choice rows, not a clock or the
    // host's editor, are what a viewer following the end needs to see.
    if let Some(prompt) = app.ask() {
        rows.extend(ask_view::mirror_ask_lines(prompt, width, height));
    } else if app.permission().is_some() {
        rows.extend(permission_view::permission_page(app, width, height, true));
    }
    rows.into_iter()
        .map(|row| {
            let mut text = row.to_string();
            text.retain(|ch| !ch.is_control());
            // Recheck all visible cells after concatenating their spans.
            app.mask_typed(text).0
        })
        .collect()
}

/// In place of the host's prompt or a modal's local key hints. Keep the
/// reclaim key even when the explanation needs to give way.
pub(super) fn host_indicator(width: u16) -> Line<'static> {
    let dim = Style::new().fg(menu_dim_color());
    let room = usize::from(width);
    let mut spans = vec![Span::raw(INDENT)];
    let hint = cols(INDENT) + cols(MIRROR_TOGGLE) + 1 + cols(MIRROR_TAKE);
    if room >= hint + cols(MIRROR_HOST) + cols(FOOTER_SEPARATOR) {
        spans.push(Span::styled(
            MIRROR_HOST,
            Style::new().fg(status_retry_color()).bold(),
        ));
        spans.push(Span::styled(FOOTER_SEPARATOR, dim));
    }
    spans.push(Span::styled(
        MIRROR_TOGGLE,
        Style::new().fg(menu_selected_color()).bold(),
    ));
    spans.push(Span::styled(format!(" {MIRROR_TAKE}"), dim));
    clamp_spans(spans, room)
}
