//! The recap's cell in the conversation (`docs/slash-commands/recap.md`),
//! which `● Recapping…` in the strip leaves. That row is a loading prompt's
//! ([`prompt_cell`](super::prompt_cell)); the cell is the goal cell's
//! ([`message`](super::message)) — a bold heading over a body in the `⎿`
//! gutter — with the next action on a row of its own, in the accent.

use super::file_cell::gutter_row_spans;
use super::theme::*;
use super::wrap::cols;
use super::*;
use crate::recap::Recap;

/// A finished recap's cell: `● Recap`, the summary hanging under it, and
/// `Next: …` when the conversation says what to do — in the accent, for it is
/// what to act on.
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
    let accent = Style::new().fg(system_color());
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
                    Span::styled(RECAP_NEXT_LABEL, accent.add_modifier(Modifier::BOLD)),
                    Span::styled(rest.to_string(), accent),
                ],
                None => vec![Span::styled(row, accent)],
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
