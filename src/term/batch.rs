//! The cells of one commit batch, handed out a piece at a time in the order
//! [`InlineViewport::write_above`](super::InlineViewport) draws them.
//!
//! A purge rebuild — every resize, `/clear`, rewind and `--resume` — writes
//! the conversation's tail above the live region in one batch, up to
//! `RESIZE_REFLOW_MAX_ROWS` rows, and the batch is drawn a screenful at a
//! time. Rendering all of it into one buffer first cost 48 bytes a cell:
//! 26 MB for the 4,500 rows of a long session at 120 columns, 96 MB at the
//! row cap at 200 — on every rebuild, and glibc kept what it was given
//! (`docs/memory.md`, *A rebuild rendered the whole tail at once*). A text
//! batch is now rendered piece by piece as the pieces are drawn, into one
//! buffer the size of a piece, reused. A `Paragraph` puts line *i* on row
//! *i* and nothing else, so a piece's cells are exactly the whole batch's
//! cells for those rows.
//!
//! A batch holding a **picture** is rendered whole and stamped once, as
//! before: the stamp draws each reserved block into its whole extent, and a
//! block cut at a piece's edge would be sliced (`docs/images.md`).

use std::vec::IntoIter;

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget};

use crate::images::{self, ImageStore};

/// A batch's rows, rendered as they are drawn.
pub(super) struct BatchCells {
    width: u16,
    /// The rows a text batch has still to render.
    lines: IntoIter<Line<'static>>,
    /// Whether the batch was rendered whole up front (it holds a picture).
    whole: bool,
    /// The next row of a whole batch to hand out.
    next: usize,
    /// A whole batch, or the piece a text batch rendered last.
    buffer: Buffer,
}

impl BatchCells {
    /// The batch `lines` at `width` columns.
    pub(super) fn new(lines: Vec<Line<'static>>, width: u16) -> Self {
        if lines.iter().any(holds_picture) {
            let area = Rect::new(0, 0, width, lines.len() as u16);
            let mut buffer = Buffer::empty(area);
            Paragraph::new(lines).render(area, &mut buffer);
            return Self {
                width,
                lines: Vec::new().into_iter(),
                whole: true,
                next: 0,
                buffer,
            };
        }
        Self {
            width,
            lines: lines.into_iter(),
            whole: false,
            next: 0,
            buffer: Buffer::empty(Rect::new(0, 0, width, 0)),
        }
    }

    /// Turn the batch's reserved blocks into pictures. Only a batch rendered
    /// whole holds any.
    pub(super) fn stamp(&mut self, images: &mut ImageStore) {
        if self.whole {
            images.stamp(&mut self.buffer);
        }
    }

    /// The cells of the next `rows` rows, row after row.
    pub(super) fn take(&mut self, rows: u16) -> &[Cell] {
        let width = usize::from(self.width);
        if self.whole {
            let start = self.next * width;
            self.next += usize::from(rows);
            return &self.buffer.content[start..start + usize::from(rows) * width];
        }
        let area = Rect::new(0, 0, self.width, rows);
        self.buffer.resize(area);
        self.buffer.reset();
        let piece: Vec<Line<'static>> = self.lines.by_ref().take(usize::from(rows)).collect();
        Paragraph::new(piece).render(area, &mut self.buffer);
        &self.buffer.content
    }
}

/// Whether `line` is a row of a reserved picture block — its cells carry the
/// block's marker ([`images::carrier_parts`]).
fn holds_picture(line: &Line<'_>) -> bool {
    let carries = |style: &Style| {
        style
            .underline_color
            .is_some_and(|color| images::carrier_parts(color).is_some())
    };
    carries(&line.style) || line.spans.iter().any(|span| carries(&span.style))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Alignment;
    use ratatui::style::{Color, Modifier, Style};
    use ratatui::text::Span;

    /// Rows that exercise what a row can carry: styles, a wide glyph, a
    /// link carrier, alignment, a row too long for the width, an empty row.
    fn batch() -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        for i in 0..23 {
            lines.push(match i % 6 {
                0 => Line::from(vec![
                    Span::styled(
                        format!("● Read(file_{i}.rs)"),
                        Style::new().fg(Color::Green),
                    ),
                    Span::raw(" done"),
                ]),
                1 => Line::from(format!("表格 {i} 👩‍💻 wide glyphs line up")),
                2 => Line::from(Span::styled(
                    format!("https://example.com/{i}"),
                    Style::new()
                        .underline_color(Color::Rgb(0, 1, i as u8))
                        .add_modifier(Modifier::UNDERLINED),
                )),
                3 => Line::from(format!("{i}:30 PM")).alignment(Alignment::Right),
                4 => Line::from("x".repeat(70)),
                _ => Line::default(),
            });
        }
        lines
    }

    /// The batch rendered whole — the cells the pieces must add up to.
    fn whole(lines: &[Line<'static>], width: u16) -> Vec<Cell> {
        let area = Rect::new(0, 0, width, lines.len() as u16);
        let mut buffer = Buffer::empty(area);
        Paragraph::new(lines.to_vec()).render(area, &mut buffer);
        buffer.content
    }

    #[test]
    fn the_pieces_are_the_whole_batchs_rows() {
        let width = 31;
        let expected = whole(&batch(), width);
        for piece in [1u16, 2, 5, 7, 23] {
            let mut cells = BatchCells::new(batch(), width);
            let mut got = Vec::new();
            let mut left = batch().len();
            while left > 0 {
                let rows = usize::from(piece).min(left);
                got.extend_from_slice(cells.take(rows as u16));
                left -= rows;
            }
            assert_eq!(got, expected, "pieces of {piece} rows");
        }
    }

    #[test]
    fn a_text_batch_holds_one_piece_at_a_time() {
        // A purge rebuild's tail: thousands of rows drawn a screenful at a
        // time. Holding them all at once was 48 bytes a cell.
        let lines: Vec<Line<'static>> =
            (0..5_000).map(|i| Line::from(format!("row {i}"))).collect();
        let mut cells = BatchCells::new(lines, 120);
        for _ in 0..5_000 / 40 {
            assert_eq!(cells.take(40).len(), 40 * 120);
            assert!(
                cells.buffer.content.capacity() <= 40 * 120,
                "the batch holds {} cells for a 40-row piece",
                cells.buffer.content.capacity()
            );
        }
        assert!(cells.take(0).is_empty());
    }

    #[test]
    fn a_batch_with_a_picture_is_rendered_whole() {
        // The stamp draws each reserved block into its whole extent, so a
        // block must never reach it cut at a piece's edge (docs/images.md).
        let mut lines = batch();
        let picture = Style::new().underline_color(crate::images::carrier(1, 0));
        lines.insert(4, Line::from(Span::styled(" ".repeat(10), picture)));
        let expected = whole(&lines, 31);
        let total = lines.len();
        let mut cells = BatchCells::new(lines, 31);
        assert_eq!(cells.buffer.content.len(), total * 31, "rendered up front");
        let mut got = Vec::new();
        for _ in 0..total {
            got.extend_from_slice(cells.take(1));
        }
        assert_eq!(got, expected);
    }

    #[test]
    fn a_link_carrier_is_not_a_picture() {
        // Links ride the same channel below the picture flag (`links`).
        let link = Style::new().underline_color(Color::Rgb(0, 0, 7));
        assert!(!holds_picture(&Line::from(Span::styled("x", link))));
        let picture = Style::new().underline_color(crate::images::carrier(3, 2));
        assert!(holds_picture(&Line::from(Span::styled("x", picture))));
        assert!(holds_picture(&Line::from("x").style(picture)));
    }
}
