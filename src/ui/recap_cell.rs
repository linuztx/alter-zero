//! The recap's rows in the conversation (`docs/slash-commands/recap.md`):
//! `● Recapping the conversation…` in the strip while one is written, and the
//! `● Recap` cell it leaves. The live row is a loading prompt's
//! ([`prompt_cell`](super::prompt_cell)) with the status line's Esc hint; the
//! cell is the goal cell's ([`message`](super::message)) — a bold heading
//! over a body in the `⎿` gutter — with the next action on a row of its own.

use super::file_cell::gutter_row_spans;
use super::theme::*;
use super::tool::{bullet_span, tool_status_color};
use super::wrap::{cols, ellipsize};
use super::*;
use crate::recap::Recap;

/// The strip's row for a recap still being written, its bullet blinking like
/// a running call's. There is no status line beside it to name the key that
/// stops it, so the row does — whole, or not at all where it does not fit.
pub(super) fn recapping_line(pulse: Duration, width: u16) -> Line<'static> {
    let room = usize::from(width).saturating_sub(cols(TOOL_BULLET)).max(1);
    let hint = format!(" ({STATUS_INTERRUPT_HINT})");
    let mut spans = vec![
        bullet_span(tool_status_color(ToolStatus::Running), Some(pulse)),
        Span::styled(
            ellipsize(RECAP_LIVE, room),
            Style::new()
                .fg(tool_name_color())
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if cols(RECAP_LIVE) + cols(&hint) <= room {
        spans.push(Span::styled(hint, Style::new().fg(tool_dim_color())));
    }
    Line::from(spans)
}

/// A finished recap's cell: `● Recap`, the summary hanging under it, and
/// `Next: …` when the conversation says what to do.
#[must_use]
pub fn recap_lines(recap: &Recap, width: u16) -> Vec<Line<'static>> {
    recap_cell(recap, width).0
}

/// The same cell with its heading's height, which the Ctrl+O pager pins above
/// a long one (docs/rendering/transcript-navigation.md).
pub(super) fn recap_cell(recap: &Recap, width: u16) -> (Vec<Line<'static>>, usize) {
    let gutter = u16::try_from(cols(TOOL_RESULT_PREFIX)).unwrap_or(u16::MAX);
    let room = width.saturating_sub(gutter).max(1);
    let ink = Style::new().fg(tool_output_color());
    let label = Style::new().fg(system_color()).add_modifier(Modifier::BOLD);
    let mut lines = message_lines(Role::Local, RECAP_HEADING, width);
    let header = lines.len();
    let mut body: Vec<Vec<Span<'static>>> = wrap_text(&recap.summary, room)
        .into_iter()
        .map(|row| vec![Span::styled(row, ink)])
        .collect();
    if let Some(next) = &recap.next_action {
        let rows = wrap_text(&format!("{RECAP_NEXT_LABEL} {next}"), room);
        body.extend(rows.into_iter().enumerate().map(|(i, row)| {
            match row.strip_prefix(RECAP_NEXT_LABEL).filter(|_| i == 0) {
                Some(rest) => vec![
                    Span::styled(RECAP_NEXT_LABEL, label),
                    Span::styled(rest.to_string(), ink),
                ],
                None => vec![Span::styled(row, ink)],
            }
        }));
    }
    lines.extend(
        body.into_iter()
            .enumerate()
            .map(|(i, row)| gutter_row_spans(i, row)),
    );
    (lines, header)
}
