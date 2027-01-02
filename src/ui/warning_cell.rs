//! The warning cell (`docs/screen/warnings.md` *The cell*): what has stopped
//! working, said once in the transcript when it does.
//!
//! The goal cell's shape ([`message`](super::message)): a bold heading
//! behind a bullet, its body in the `⎿` gutter. The bullet is amber, the
//! caution's, where that cell's is the accent. One warning is its own
//! heading over what it costs; several are counted by the heading and listed
//! a row each, every row led by how bad it is and ending on the command that
//! fixes it. The words keep the terminal's own ink, since the cell is there
//! to be read and the footer's count to be glanced at.

use super::file_cell::gutter_row_spans;
use super::theme::*;
use super::wrap::{cols, ellipsize, spans_cols, truncate_cols};
use super::*;
use crate::warnings::{Severity, Warning};

/// A warning's mark in its colour: red for what is broken, amber for what
/// waits. The cell's rows and the `/warnings` page's lead with it.
pub(super) fn severity_mark(severity: Severity) -> Span<'static> {
    let (mark, color) = match severity {
        Severity::Broken => (WARNINGS_BROKEN_MARK, error_color()),
        Severity::Attention => (WARNINGS_ATTENTION_MARK, ask_warning_color()),
    };
    Span::styled(mark, Style::new().fg(color))
}

/// The cell for what has just gone wrong, `warnings` in the order they are
/// listed. Empty for none.
///
/// It is the screen's own, as the startup banner is, and no part of the
/// conversation: the model never reads it, and a rebuilt screen shows what
/// is still wrong by then.
#[must_use]
pub fn warning_lines(warnings: &[Warning], width: u16) -> Vec<Line<'static>> {
    let gutter = cols(TOOL_RESULT_PREFIX);
    let room = usize::from(width).saturating_sub(gutter).max(1);
    let (mut lines, body) = match warnings {
        [] => return Vec::new(),
        [one] => {
            // The command reads on from the sentence, which then has no end
            // of its own.
            let detail = if one.fix.command().is_some() {
                one.detail.trim_end_matches('.')
            } else {
                &one.detail
            };
            (
                heading(&one.title, None, width),
                said(detail, one.fix.command(), room, WARNING_ONE_ROWS),
            )
        }
        many => (
            heading(
                &format!("{} things need attention", many.len()),
                Some(WARNINGS_COMMAND),
                width,
            ),
            listed(many, room),
        ),
    };
    lines.extend(
        body.into_iter()
            .enumerate()
            .map(|(i, row)| gutter_row_spans(i, row)),
    );
    lines
}

/// The bold heading behind the amber bullet, and `command` after it where
/// the row has room.
fn heading(text: &str, command: Option<&'static str>, width: u16) -> Vec<Line<'static>> {
    let mut lines = message_lines(Role::Local, text, width);
    if let Some(bullet) = lines.first_mut().and_then(|line| line.spans.first_mut()) {
        bullet.style = bullet.style.fg(ask_warning_color());
    }
    if let (Some(command), [line]) = (command, lines.as_mut_slice()) {
        let tail = command_spans(command);
        if spans_cols(&line.spans) + spans_cols(&tail) <= usize::from(width) {
            line.spans.extend(tail);
        }
    }
    lines
}

/// Several warnings, a row each and [`WARNING_CELL_MAX`] at most: past that
/// the last row counts the rest, unless only one is left, which takes the
/// same row itself.
fn listed(warnings: &[Warning], room: usize) -> Vec<Vec<Span<'static>>> {
    let shown = if warnings.len() <= WARNING_CELL_MAX + 1 {
        warnings.len()
    } else {
        WARNING_CELL_MAX
    };
    let mut rows = Vec::new();
    for warning in &warnings[..shown] {
        let mark = severity_mark(warning.severity);
        let hang = cols(&mark.content) + 1;
        let words = said(
            &warning.line(),
            warning.fix.command(),
            room.saturating_sub(hang).max(1),
            WARNING_LISTED_ROWS,
        );
        for (i, row) in words.into_iter().enumerate() {
            let mut spans = if i == 0 {
                vec![mark.clone(), Span::raw(" ")]
            } else {
                vec![Span::raw(" ".repeat(hang))]
            };
            spans.extend(row);
            rows.push(spans);
        }
    }
    let rest = warnings.len() - shown;
    if rest > 0 {
        rows.push(vec![Span::styled(
            ellipsize(
                &format!("{}+{rest} more", TOOL_MORE_PREFIX.trim_start()),
                room,
            ),
            Style::new().fg(tool_dim_color()),
        )]);
    }
    rows
}

/// `text` wrapped to `room` columns in `max` rows at most, a longer one cut
/// on a `…`, and the fixing `command` after its last word, or under it where
/// the row is full.
fn said(
    text: &str,
    command: Option<&'static str>,
    room: usize,
    max: usize,
) -> Vec<Vec<Span<'static>>> {
    let tail = command.map_or_else(Vec::new, command_spans);
    let tail_cols = spans_cols(&tail);
    let mut words = wrap_text(text, u16::try_from(room).unwrap_or(u16::MAX));
    if words.len() > max {
        words.truncate(max);
        if let Some(last) = words.last_mut() {
            // Room for the command as well, so the cut row still ends on it.
            let kept = truncate_cols(last, room.saturating_sub(tail_cols + 1));
            *last = format!("{}{STATUS_ELLIPSIS}", kept.trim_end());
        }
    }
    let fits = words
        .last()
        .is_some_and(|last| cols(last) + tail_cols <= room);
    let mut rows: Vec<Vec<Span<'static>>> =
        words.into_iter().map(|row| vec![Span::raw(row)]).collect();
    match rows.last_mut() {
        Some(last) if fits => last.extend(tail),
        // Under it the separator leads, without the space before it.
        _ if !tail.is_empty() => rows.push(under(tail, room)),
        _ => {}
    }
    rows
}

/// ` · /mcp`: the command in the accent, as a key in a hint.
fn command_spans(command: &'static str) -> Vec<Span<'static>> {
    vec![
        Span::styled(FOOTER_SEPARATOR, Style::new().fg(tool_dim_color())),
        Span::styled(command, Style::new().fg(model_selected_color())),
    ]
}

/// The command's spans as a row of their own.
fn under(mut tail: Vec<Span<'static>>, room: usize) -> Vec<Span<'static>> {
    if let Some(separator) = tail.first_mut() {
        separator.content = FOOTER_SEPARATOR.trim_start().into();
    }
    super::wrap::clamp_spans(tail, room).spans
}
