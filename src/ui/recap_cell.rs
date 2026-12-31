//! The recap's cell in the conversation (`docs/slash-commands/recap.md`),
//! which `● Recapping… (1s)` in the strip leaves. That row is a loading
//! prompt's ([`prompt_cell`](super::prompt_cell)) with a clock beside its
//! name; the cell is the goal cell's ([`message`](super::message)) — a bold
//! heading over a body in the `⎿` gutter — with how long it took behind the
//! heading, as the `/compact` marker has it, its words set as a thought's
//! are, dim and italic, and the next action on a row of its own behind an
//! accent `Next:`.

use super::file_cell::gutter_row_spans;
use super::theme::*;
use super::wrap::{cols, spans_cols};
use super::*;
use crate::recap::Recap;

/// A finished recap's cell: `● Recap · 4s`, the summary hanging under it, and
/// `Next: …` when the conversation says what to do. All of the body is dim
/// and italic, an aside on the conversation, but for that label.
#[must_use]
pub fn recap_lines(recap: &Recap, width: u16) -> Vec<Line<'static>> {
    recap_cell(recap, width).0
}

/// The same cell with its heading's height, which the Ctrl+O pager pins above
/// a long one (docs/rendering/transcript-navigation.md).
pub(super) fn recap_cell(recap: &Recap, width: u16) -> (Vec<Line<'static>>, usize) {
    let gutter = u16::try_from(cols(TOOL_RESULT_PREFIX)).unwrap_or(u16::MAX);
    let room = width.saturating_sub(gutter).max(1);
    let words = Style::new()
        .fg(tool_dim_color())
        .add_modifier(RECAP_TEXT_MODIFIER);
    let label = words.fg(system_color()).add_modifier(Modifier::BOLD);
    let mut lines = message_lines(Role::Local, RECAP_HEADING, width);
    let header = lines.len();
    // The one row the heading takes, where the time fits on it whole.
    if recap.secs > 0
        && let [heading] = lines.as_mut_slice()
    {
        let took = format!("{FOOTER_SEPARATOR}{}", format_elapsed(recap.secs));
        if spans_cols(&heading.spans) + cols(&took) <= usize::from(width) {
            heading.push_span(Span::styled(took, Style::new().fg(tool_dim_color())));
        }
    }
    let mut body: Vec<Vec<Span<'static>>> = wrap_text(&recap.summary, room)
        .into_iter()
        .map(|row| vec![Span::styled(row, words)])
        .collect();
    if let Some(next) = &recap.next_action {
        // What is still to come of the label: a narrow terminal breaks it.
        let mut left = RECAP_NEXT_LABEL.len();
        for mut row in wrap_text(&format!("{RECAP_NEXT_LABEL} {next}"), room) {
            let rest = row.split_off(left.min(row.len()));
            left -= row.len();
            let runs = [Span::styled(row, label), Span::styled(rest, words)];
            let written = runs.into_iter().filter(|run| !run.content.is_empty());
            body.push(written.collect());
        }
    }
    lines.extend(
        body.into_iter()
            .enumerate()
            .map(|(i, row)| gutter_row_spans(i, row)),
    );
    (lines, header)
}
