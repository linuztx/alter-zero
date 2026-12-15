//! Sharing a rendered screen with another terminal (docs/sessions/agent-center.md).
//!
//! Capture runs **before** the image stamp. Colours and modifiers belong to
//! the owner, but image encodings and OSC 8 ids belong to each terminal.
//! Carry the file or link once per frame and translate it back to a local
//! carrier on paint (docs/rendering/images.md, docs/rendering/links.md).

use std::collections::HashMap;
use std::path::Path;

use ratatui::buffer::{Buffer, Cell, CellDiffOption, CellWidth};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use serde::{Deserialize, Serialize};

use crate::{images, links};

/// One complete screen. A newer frame can replace a pending one without
/// losing a cell changed by the older draw.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SharedFrame {
    size: (u16, u16),
    cursor: Option<(u16, u16)>,
    runs: Vec<Run>,
    targets: Vec<Target>,
}

/// Consecutive glyphs of one style in one row. The change of colour a
/// wide glyph's blank shadow appears to make is deliberately skipped.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Run {
    at: (u16, u16),
    text: String,
    ink: (Color, Color, u16),
    /// Index in this frame's target table, and the row within a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    mark: Option<(usize, u16)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Target {
    Link(String),
    Image { path: String, cols: u16, rows: u16 },
}

/// Local carrier for one target, shared over its wrapped or clipped rows.
#[derive(Clone, Copy)]
enum Local {
    Link(links::Carrier),
    Image { id: u32, rows: u16 },
}

impl Target {
    fn local(&self) -> Option<Local> {
        match self {
            Self::Link(url) if !url.contains(char::is_control) => {
                links::carrier(url).map(Local::Link)
            }
            // These dimensions reach the encoder. Keep its ordinary bounds
            // even if a peer sends an impossible footprint.
            Self::Image { path, cols, rows }
                if Path::new(path).is_absolute()
                    && (1..=images::DEFAULT_IMAGE_WIDTH).contains(cols)
                    && (1..=images::IMAGE_MAX_ROWS).contains(rows) =>
            {
                let place = images::registry::intern_placement(path, *cols, *rows)?;
                Some(Local::Image {
                    id: place.id,
                    rows: *rows,
                })
            }
            _ => None,
        }
    }
}

fn shareable(cell: &Cell) -> bool {
    !matches!(
        cell.diff_option,
        CellDiffOption::Skip | CellDiffOption::ForcedWidth(_)
    ) && !cell.symbol().contains(char::is_control)
}

impl SharedFrame {
    /// Capture the owner's unencoded screen and visible cursor, both
    /// relative to (0, 0). Resolve relative image paths in the owner's cwd.
    #[must_use]
    pub fn capture(buf: &Buffer, cursor: Option<(u16, u16)>, cwd: &Path) -> Self {
        let mut frame = Self {
            size: (buf.area.width, buf.area.height),
            cursor,
            runs: Vec::new(),
            targets: Vec::new(),
        };
        let mut indices = HashMap::new();
        let width = usize::from(buf.area.width.max(1));
        for (y, row) in (0..buf.area.height).zip(buf.content.chunks(width)) {
            let Some(last) = row.iter().rposition(|cell| *cell != Cell::EMPTY) else {
                continue;
            };
            let mut x = 0;
            while x <= last {
                let first = &row[x];
                if *first == Cell::EMPTY || !shareable(first) {
                    x += 1;
                    continue;
                }
                let at = (x as u16, y);
                let mut text = String::new();
                while x <= last && row[x].style() == first.style() && shareable(&row[x]) {
                    text.push_str(row[x].symbol());
                    x += usize::from(row[x].cell_width().max(1));
                }
                let mark = frame.mark(first.underline_color, cwd, &mut indices);
                frame.runs.push(Run {
                    at,
                    text,
                    ink: (first.fg, first.bg, first.modifier.bits()),
                    mark,
                });
            }
        }
        frame
    }

    /// A placement id is common to all rows of the same picture, even if
    /// only a fragment of its height is visible in the transcript.
    fn mark(
        &mut self,
        colour: Color,
        cwd: &Path,
        indices: &mut HashMap<Color, usize>,
    ) -> Option<(usize, u16)> {
        if colour == Color::Reset {
            return None;
        }
        let picture = images::carrier_parts(colour);
        let (key, row) = picture.map_or((colour, 0), |(id, row)| (images::carrier(id, 0), row));
        if let Some(&index) = indices.get(&key) {
            return Some((index, row));
        }
        let target = match picture {
            Some((id, _)) => {
                let place = images::placement(id)?;
                Target::Image {
                    path: cwd.join(place.path).to_str()?.to_owned(),
                    cols: place.cols,
                    rows: place.rows,
                }
            }
            None => Target::Link(links::link_url(links::carrier_id(colour)?)?.to_string()),
        };
        let index = self.targets.len();
        self.targets.push(target);
        indices.insert(key, index);
        Some((index, row))
    }

    /// The owner's screen size in cells.
    #[must_use]
    pub const fn size(&self) -> (u16, u16) {
        self.size
    }

    /// Paint inside the local area and return the visible cursor in local
    /// buffer coordinates. A resize can precede the next frame, so clip it
    /// without allocating anything from the peer's reported dimensions.
    /// The viewport stamps pictures with its own graphics protocol as usual.
    pub fn paint(&self, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
        let area = area.intersection(buf.area);
        if area.is_empty() {
            return None;
        }
        for y in area.top()..area.bottom() {
            let start = buf.index_of(area.left(), y);
            buf.content[start..start + usize::from(area.width)].fill(Cell::EMPTY);
        }
        let width = self.size.0.min(area.width);
        let height = self.size.1.min(area.height);
        let mut locals = HashMap::new();
        for run in &self.runs {
            let (x, y) = run.at;
            if x >= width || y >= height {
                continue;
            }
            let (fg, bg, modifiers) = run.ink;
            let mut style = Style::new()
                .fg(fg)
                .bg(bg)
                .add_modifier(Modifier::from_bits_truncate(modifiers));
            if let Some((index, row)) = run.mark
                && let Some(target) = self.targets.get(index)
            {
                let local = locals.entry(index).or_insert_with(|| target.local());
                style = match *local {
                    Some(Local::Link(link)) => link.stamp(style),
                    Some(Local::Image { id, rows }) if row < rows => {
                        style.underline_color(images::carrier(id, row))
                    }
                    _ => style,
                };
            }
            // set_stringn skips control characters and wide glyphs that
            // would straddle the right edge. No peer-supplied escapes are
            // ever handed to a raw terminal writer.
            buf.set_stringn(
                area.x + x,
                area.y + y,
                &run.text,
                usize::from(width - x),
                style,
            );
        }
        self.cursor
            .filter(|&(x, y)| x < width && y < height)
            .map(|(x, y)| (area.x + x, area.y + y))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ratatui::buffer::{Buffer, Cell, CellDiffOption};
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Modifier, Style};
    use ratatui::widgets::{Paragraph, Widget};

    use super::SharedFrame;
    use crate::app::Role;
    use crate::{images, links, ui};

    fn encode(buf: &Buffer, cursor: Option<(u16, u16)>) -> String {
        serde_json::to_string(&SharedFrame::capture(buf, cursor, Path::new(".")))
            .expect("encode frame")
    }

    fn decode(text: &str) -> SharedFrame {
        serde_json::from_str(text).expect("decode frame")
    }

    #[test]
    fn a_frame_preserves_the_bubble_wide_glyphs_colours_styles_and_cursor() {
        let source = Rect::new(0, 0, 45, 3);
        let mut buf = Buffer::empty(source);
        Paragraph::new(ui::message_lines(
            Role::User,
            "Hi  日本語 🏳️‍🌈 e\u{301} ☀️ ok",
            45,
        ))
        .render(source, &mut buf);
        let style = Style::new()
            .fg(Color::LightCyan)
            .bg(Color::Indexed(217))
            .add_modifier(Modifier::ITALIC | Modifier::BOLD | Modifier::UNDERLINED);
        buf.set_string(7, 1, "  Tools ●  ", style);
        buf.set_string(0, 2, "❯ draft", Style::default());
        let frame = decode(&encode(&buf, Some((7, 2))));
        assert_eq!(frame.size(), (45, 3));

        let sentry = Cell::new("x").set_style(style).clone();
        let mut dest = Buffer::filled(Rect::new(0, 0, 60, 8), sentry.clone());
        let at = Rect::new(5, 2, 45, 3);
        assert_eq!(frame.paint(at, &mut dest), Some((12, 4)));
        for y in 0..dest.area.height {
            for x in 0..dest.area.width {
                let expected = if at.contains((x, y).into()) {
                    &buf[(x - at.x, y - at.y)]
                } else {
                    &sentry
                };
                assert_eq!(&dest[(x, y)], expected, "column {x}, row {y}");
            }
        }
    }

    #[test]
    fn wide_glyphs_and_cursor_never_overflow_a_smaller_target() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 3));
        buf.set_string(0, 0, "abc界xy", Style::new());
        buf.set_string(0, 1, "second", Style::new());
        let frame = decode(&encode(&buf, Some((6, 0))));
        let mut dest = Buffer::filled(Rect::new(2, 3, 6, 2), Cell::new("!"));
        assert_eq!(frame.paint(Rect::new(3, 3, 4, 1), &mut dest), None);
        assert_eq!(dest[(2, 3)].symbol(), "!");
        assert_eq!(dest[(5, 3)].symbol(), "c");
        assert_eq!(dest[(6, 3)], Cell::EMPTY);
        assert_eq!(dest[(7, 3)].symbol(), "!");
        assert_eq!(dest[(3, 4)].symbol(), "!");
        assert_eq!(frame.paint(Rect::new(7, 4, 100, 50), &mut dest), None);
        assert_eq!(dest[(7, 4)].symbol(), "a");
        assert_eq!(frame.paint(Rect::default(), &mut dest), None);
        let empty = Buffer::empty(Rect::new(0, 0, 0, 3));
        assert_eq!(decode(&encode(&empty, Some((0, 0)))).size(), (0, 3));
    }

    #[test]
    fn sends_text_by_run_and_a_wrapped_link_target_only_once() {
        let url = "https://example.org/a/long/address?x=7";
        let mut buf = Buffer::empty(Rect::new(0, 0, 180, 60));
        let style = links::linked(Style::new().fg(Color::Blue), url);
        buf.set_string(4, 1, "Open the ", style);
        buf.set_string(0, 2, "next page", style.add_modifier(Modifier::BOLD));
        buf.set_string(8, 7, "z".repeat(150), Style::new());
        let wire = encode(&buf, None);
        assert!(wire.contains(&"z".repeat(150)));
        assert_eq!(wire.matches(url).count(), 1);
        assert!(wire.len() < 1000, "empty space should cost no runs");
        let mut target = Buffer::empty(buf.area);
        assert_eq!(decode(&wire).paint(buf.area, &mut target), None);
        assert_eq!(
            links::style_link(&target[(0, 2)].style()).as_deref(),
            Some(url)
        );
        assert_eq!(target, buf);
    }

    #[test]
    fn no_control_characters_or_previous_graphics_uploads_reach_the_terminal() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 1));
        buf[(0, 0)]
            .set_symbol("\x1b_Gupload\x1b\\")
            .set_diff_option(CellDiffOption::ForcedWidth(1.try_into().unwrap()));
        buf[(1, 0)]
            .set_symbol("secret")
            .set_diff_option(CellDiffOption::Skip);
        buf[(2, 0)].set_symbol("\x1b");
        let url = "https://example.org";
        buf.set_string(5, 0, "hello", links::linked(Style::new(), url));
        let wire = encode(&buf, None);
        assert!(
            wire.contains("hello"),
            "preserve ordinary text around a rejected cell"
        );
        assert!(!wire.contains("upload") && !wire.contains("secret"));
        assert!(!wire.contains("\\u001b"));
        let wire = wire
            .replace("hello", r"he\u001b]52;c;payload\u0007\u009blo")
            .replace(url, r"https://example.org/\u001b]52;c;payload\u0007");
        let mut dest = Buffer::empty(buf.area);
        assert_eq!(decode(&wire).paint(dest.area, &mut dest), None);
        assert!(
            dest.content
                .iter()
                .all(|c| !c.symbol().contains(char::is_control))
        );
        assert!(links::style_link(&dest[(5, 0)].style()).is_none());
    }

    #[test]
    fn an_image_carries_its_owner_path_full_footprint_and_clipped_row_indices() {
        use ratatui_image::picker::ProtocolType;

        let dir = tempfile::tempdir().expect("owner directory");
        let cwd = dir.path();
        let file = "nested-image.png";
        image::RgbImage::from_pixel(40, 60, image::Rgb([10, 80, 100]))
            .save(cwd.join(file))
            .expect("save an 8×6 cell image");
        let original = images::registry::intern_placement(file, 8, 6).expect("owner placement");
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 3));
        for row in 0..3 {
            let colour = images::carrier(original.id, row + 2);
            buf.set_string(0, row, "        ", Style::new().underline_color(colour));
        }
        let wire = serde_json::to_string(&SharedFrame::capture(&buf, None, cwd)).expect("frame");
        assert_eq!(wire.matches(file).count(), 1);
        let mut dest = Buffer::empty(buf.area);
        assert_eq!(decode(&wire).paint(dest.area, &mut dest), None);
        for row in 0..3 {
            for x in 0..8 {
                let (id, offset) =
                    images::carrier_parts(dest[(x, row)].underline_color).expect("image cell");
                assert_eq!(offset, row + 2);
                assert_ne!(id, original.id, "a relative path needs a fresh local id");
                let local = images::placement(id).expect("local placement");
                assert_eq!(Path::new(&local.path), cwd.join(file));
                assert_eq!((local.cols, local.rows), (8, 6));
            }
        }
        let mut disabled = dest.clone();
        images::ImageStore::disabled().stamp(&mut disabled);
        assert_eq!(
            disabled,
            Buffer::empty(buf.area),
            "no leaked underline colours"
        );

        let mut store = images::ImageStore::with_protocol(ProtocolType::Halfblocks, (5, 10));
        store.stamp(&mut dest);
        for row in 0..3 {
            for x in 0..8 {
                assert_ne!(dest[(x, row)].fg, Color::Reset);
            }
            assert_eq!(dest[(8, row)], Cell::EMPTY);
        }
    }

    #[test]
    fn a_bad_size_or_target_on_the_wire_cannot_expand_the_canvas_or_name_a_local_carrier() {
        let mut source = Buffer::empty(Rect::new(0, 0, 12, 2));
        source.set_string(0, 0, "Hi", Style::default());
        let mut frame = decode(&encode(&source, None));
        frame.size = (u16::MAX, u16::MAX);
        frame.cursor = Some((u16::MAX - 1, u16::MAX - 1));
        frame.targets.push(super::Target::Image {
            path: std::env::current_dir()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            cols: u16::MAX,
            rows: u16::MAX,
        });
        for index in [usize::MAX, 0] {
            frame.runs[0].mark = Some((index, 1));
            let mut dest = Buffer::empty(Rect::new(7, 9, 3, 1));
            assert_eq!(frame.paint(dest.area, &mut dest), None);
            assert_eq!(dest.content.len(), 3);
            assert_eq!(dest[(7, 9)], Cell::new("H"));
        }
    }
}
