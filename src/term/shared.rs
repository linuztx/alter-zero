//! A frame for a terminal attached through the command center
//! (`docs/sessions/command-center.md`). Like `term::anchor`, this is pure
//! bookkeeping before the viewport stamps images and emits terminal bytes.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::Path;

use ratatui::buffer::{Buffer, Cell, CellWidth};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Clear, Widget};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

use crate::{images, links};

// A packet can hold a screenful. Keep a single cell or a process-lifetime
// interned path/URL from retaining that much, even on a malformed frame.
const MAX_GLYPH_BYTES: usize = 1024;
const MAX_TARGET_BYTES: usize = 64 * 1024;

fn plain(text: &str, limit: usize) -> bool {
    !text.is_empty() && text.len() <= limit && !text.contains(char::is_control)
}

/// One self-contained screen for a live viewer. Each row holds runs of
/// (style index, text), with an implicit blank tail. The palette and picture
/// list are in order of use, so repeated captures of a still screen compare
/// equal. No app state, picture bytes or terminal commands cross this seam.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedFrame {
    size: (u16, u16),
    cursor: Option<(u16, u16)>,
    rows: Vec<Vec<(usize, String)>>,
    palette: Vec<Ink>,
    pictures: Vec<Picture>,
}

/// Foreground and background in ratatui's own round-trippable spelling,
/// modifier bits and the meaning of the cell's underline colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Ink(String, String, u16, Option<Carrier>);

/// Neither interner's ids have meaning in another process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Carrier {
    Link(String),
    /// Index into this frame's pictures, then the row in the full block.
    Image(usize, u16),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Picture {
    path: String,
    cols: u16,
    rows: u16,
}

impl SharedFrame {
    /// Capture a rendered screen *before* image stamping. The caret is
    /// relative to the screen and absent on pages that hide it.
    #[must_use]
    pub fn capture(buf: &Buffer, cursor: Option<(u16, u16)>, cwd: &Path) -> Self {
        let mut frame = Self {
            size: (buf.area.width, buf.area.height),
            cursor,
            rows: Vec::with_capacity(usize::from(buf.area.height)),
            palette: Vec::new(),
            pictures: Vec::new(),
        };
        let mut styles = HashMap::new();
        let mut slots = HashMap::new();
        for cells in buf.content.chunks(usize::from(buf.area.width.max(1))) {
            let mut row = Vec::new();
            let end = cells
                .iter()
                .rposition(|c| *c != Cell::EMPTY)
                .map_or(0, |i| i + 1);
            let mut x = 0;
            while x < end {
                let first = &cells[x];
                let style = first.style();
                let index = *styles.entry(style).or_insert_with(|| {
                    let marker = frame.carrier(first.underline_color, cwd, &mut slots);
                    let ink = Ink(
                        first.fg.to_string(),
                        first.bg.to_string(),
                        first.modifier.bits(),
                        marker,
                    );
                    frame.palette.push(ink);
                    frame.palette.len() - 1
                });
                let mut text = String::new();
                while x < end && cells[x].style() == style {
                    let cell = &cells[x];
                    // The blank shadow of a wide glyph is part of that
                    // glyph. Sending it as a space shifts every later run.
                    if !plain(cell.symbol(), MAX_GLYPH_BYTES) {
                        text.push(' ');
                        x += 1;
                    } else {
                        text.push_str(cell.symbol());
                        x += usize::from(cell.cell_width().max(1));
                    }
                }
                row.push((index, text));
            }
            frame.rows.push(row);
        }
        frame
    }

    fn carrier(
        &mut self,
        color: Color,
        cwd: &Path,
        slots: &mut HashMap<u32, usize>,
    ) -> Option<Carrier> {
        if let Some(url) = links::carrier_id(color).and_then(links::link_url) {
            return plain(&url, MAX_TARGET_BYTES).then(|| Carrier::Link(url.to_string()));
        }
        let (id, row) = images::carrier_parts(color)?;
        let index = match slots.entry(id) {
            Entry::Occupied(slot) => *slot.get(),
            Entry::Vacant(slot) => {
                let place = images::placement(id)?;
                let absolute = cwd.join(place.path);
                let path = absolute.to_str().filter(|p| plain(p, MAX_TARGET_BYTES))?;
                let index = self.pictures.len();
                self.pictures.push(Picture {
                    path: path.to_owned(),
                    cols: place.cols,
                    rows: place.rows,
                });
                slot.insert(index);
                index
            }
        };
        Some(Carrier::Image(index, row))
    }

    /// The requested screen dimensions, used to drop stale resize replies.
    #[must_use]
    pub const fn size(&self) -> (u16, u16) {
        self.size
    }

    /// The caret in terminal coordinates, clipped inside the display area.
    #[must_use]
    pub fn cursor(&self, area: Rect) -> Option<(u16, u16)> {
        let (x, y) = self.cursor?;
        let bounds = self.bounds(area);
        (!bounds.is_empty()).then(|| {
            (
                bounds.x + x.min(bounds.width - 1),
                bounds.y + y.min(bounds.height - 1),
            )
        })
    }

    fn bounds(&self, area: Rect) -> Rect {
        Rect::new(
            area.x,
            area.y,
            area.width.min(self.size.0),
            area.height.min(self.size.1),
        )
    }

    /// Lay the screen below the viewer's local header. Only visible rows
    /// and their styles are expanded. The viewport's ordinary image stamp
    /// and wide-cell handling follow this paint.
    pub fn paint(&self, area: Rect, buf: &mut Buffer) {
        let bounds = self.bounds(area);
        let clip = bounds.intersection(buf.area);
        if clip.is_empty() {
            return;
        }
        Clear.render(clip, buf);
        let mut styles = HashMap::new();
        let rows = self.rows.iter().skip(usize::from(clip.y - area.y));
        for (y, row) in (clip.y..clip.bottom()).zip(rows) {
            let mut x = area.x;
            // Even zero-width text must consume the row's budget.
            let mut budget = usize::from(clip.right() - x) * MAX_GLYPH_BYTES;
            'runs: for (index, text) in row.iter().take(usize::from(bounds.width)) {
                if x >= clip.right() || budget == 0 {
                    break;
                }
                let Some(ink) = self.palette.get(*index) else {
                    break;
                };
                let style = *styles
                    .entry(*index)
                    .or_insert_with(|| self.local_style(ink, clip.width));
                let end = text.floor_char_boundary(budget);
                budget = budget.saturating_sub(text.len());
                for glyph in text[..end]
                    .graphemes(true)
                    .filter(|g| plain(g, MAX_GLYPH_BYTES))
                {
                    let width = glyph.cell_width();
                    if width > clip.right() - x {
                        break 'runs;
                    }
                    if x >= clip.x && width != 0 {
                        buf[(x, y)].set_symbol(glyph).set_style(style);
                    }
                    x += width;
                }
            }
        }
    }

    fn local_style(&self, Ink(fg, bg, bits, marker): &Ink, width: u16) -> Style {
        // The longest Display spelling is LightMagenta. Bound the input
        // before the parser allocates copies to normalize alternate names.
        let color = |s: &str| {
            if s.len() <= "LightMagenta".len() {
                s.parse().unwrap_or_default()
            } else {
                Color::Reset
            }
        };
        let style = Style::new()
            .fg(color(fg))
            .bg(color(bg))
            .add_modifier(Modifier::from_bits_truncate(*bits));
        match marker {
            Some(Carrier::Link(url)) if plain(url, MAX_TARGET_BYTES) => links::linked(style, url),
            Some(Carrier::Image(index, row)) => {
                // The full block can extend above or below the screen. Only
                // its width and the visible row's index have to fit here.
                if let Some(p) = self.pictures.get(*index)
                    && Path::new(&p.path).is_absolute()
                    && plain(&p.path, MAX_TARGET_BYTES)
                    && (1..=width).contains(&p.cols)
                    && *row < p.rows
                    && p.rows <= images::IMAGE_MAX_ROWS
                    && let Some(place) = images::registry::place_cells(&p.path, p.cols, p.rows)
                {
                    return style.underline_color(images::carrier(place.id, *row));
                }
                style
            }
            _ => style,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::{images, links};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Modifier, Style};

    use super::{Carrier, Ink, Picture, SharedFrame};

    #[test]
    fn a_shared_frame_keeps_styles_and_wide_cells_below_the_viewers_header() {
        let mut owner = Buffer::empty(Rect::new(0, 0, 28, 2));
        let style = Style::new()
            .fg(Color::from_u32(0x42_18_dd))
            .bg(Color::Indexed(242))
            .add_modifier(Modifier::ITALIC | Modifier::BOLD);
        owner.set_string(0, 0, "❯ 明日 👩‍💻 e\u{301} next  ", style);
        owner.set_string(3, 1, "● Hello", Color::LightCyan);
        let frame = SharedFrame::capture(&owner, Some((6, 0)), Path::new("/"));
        let bytes = serde_json::to_vec(&frame).expect("encoded");
        let received: SharedFrame = serde_json::from_slice(&bytes).expect("decoded");
        assert_eq!(received, frame);
        assert_eq!(
            frame,
            SharedFrame::capture(&owner, Some((6, 0)), Path::new("/"))
        );
        assert_ne!(
            frame,
            SharedFrame::capture(&owner, Some((7, 0)), Path::new("/"))
        );
        let mut viewer = Buffer::empty(Rect::new(0, 0, 35, 4));
        viewer.set_string(0, 0, "header", Color::Blue);
        let area = Rect::new(2, 1, 28, 2);
        received.paint(area, &mut viewer);
        assert_eq!(viewer[(0, 0)].symbol(), "h");
        for (x, y) in owner.area.positions().map(|p| (p.x, p.y)) {
            assert_eq!(viewer[(x + 2, y + 1)], owner[(x, y)], "cell {x},{y}");
        }
        assert!(
            bytes.len() < 512,
            "send styled runs, not one record per cell"
        );
    }

    #[test]
    fn a_smaller_view_clips_whole_glyphs_and_clamps_or_hides_the_caret() {
        let mut owner = Buffer::empty(Rect::new(0, 0, 80, 24));
        owner.set_string(0, 0, "abc界!", Style::new());
        owner.set_string(0, 1, "other row", Style::new());
        let frame = SharedFrame::capture(&owner, Some((76, 21)), Path::new("/"));
        assert_eq!(frame.size(), (80, 24));
        let mut viewer = Buffer::empty(Rect::new(0, 0, 8, 3));
        let area = Rect::new(2, 1, 4, 1);
        viewer.set_string(6, 1, "x", Style::new());
        frame.paint(area, &mut viewer);
        assert_eq!(viewer[(4, 1)].symbol(), "c");
        assert_eq!(viewer[(5, 1)].symbol(), " ", "no half glyph");
        assert_eq!(viewer[(6, 1)].symbol(), "x", "outside the frame");
        assert_eq!(viewer[(2, 2)].symbol(), " ", "no second row");
        assert_eq!(frame.cursor(area), Some((5, 1)));
        assert_eq!(frame.cursor(Rect::ZERO), None);
        assert_eq!(
            SharedFrame::capture(&owner, None, Path::new("/")).cursor(area),
            None
        );
    }

    #[test]
    fn the_wire_carries_the_whole_link_behind_a_label() {
        let mut owner = Buffer::empty(Rect::new(0, 0, 50, 2));
        let url = "https://example.org/this/target/is/not/the/shown/label";
        let style = links::linked(Style::new().add_modifier(Modifier::UNDERLINED), url);
        owner.set_string(0, 0, "Read the docs", style);
        owner.set_string(0, 1, "Second row", style);
        let frame = SharedFrame::capture(&owner, None, Path::new("/"));
        let wire = serde_json::to_string(&frame).expect("encoded");
        assert_eq!(wire.matches(url).count(), 1);
        let received: SharedFrame = serde_json::from_str(&wire).expect("decoded");
        let mut viewer = Buffer::empty(owner.area);
        received.paint(viewer.area, &mut viewer);
        assert_eq!(
            links::style_link(&viewer[(5, 1)].style()).as_deref(),
            Some(url)
        );
        assert_eq!(viewer, owner);
    }

    #[test]
    fn a_cut_picture_keeps_its_size_and_row_offsets_under_a_local_placement() {
        let cwd = Path::new(if cfg!(windows) { r"C:\owner" } else { "/owner" });
        let file = "attached-image.png";
        let picture = images::registry::place_cells(file, 4, 6).expect("reserved");
        let mut owner = Buffer::empty(Rect::new(0, 0, 12, 3));
        for y in 0..3 {
            let marker = Style::new().underline_color(images::carrier(picture.id, y + 2));
            owner.set_string(1, y, "    ", marker);
        }
        let frame = SharedFrame::capture(&owner, None, cwd);
        let wire = serde_json::to_string(&frame).expect("encoded");
        assert_eq!(wire.matches(file).count(), 1, "one placement for the block");
        let received: SharedFrame = serde_json::from_str(&wire).expect("decoded");
        let mut viewer = Buffer::empty(Rect::new(0, 0, 12, 4));
        received.paint(Rect::new(0, 1, 12, 3), &mut viewer);
        for y in 1..=3 {
            for x in 1..=4 {
                let (id, row) = images::carrier_parts(viewer[(x, y)].underline_color)
                    .expect("ready for this terminal's image store");
                assert_eq!(row, y + 1);
                let local = images::placement(id).expect("local placement");
                assert_ne!(id, picture.id, "a different absolute path");
                assert_eq!(Path::new(&local.path), cwd.join(file));
                assert_eq!((local.cols, local.rows), (4, 6));
            }
        }
    }

    #[test]
    fn a_malformed_picture_never_requests_a_decode_or_resolves_a_path_in_the_viewer() {
        let absolute = if cfg!(windows) {
            r"C:\owner\a.png"
        } else {
            "/owner/a.png"
        };
        for (path, cols, rows, row) in [
            ("relative.png", 2, 2, 0),
            (absolute, 0, 1, 0),
            (absolute, u16::MAX, 2, 0),
            (absolute, 2, u16::MAX, 0),
            (absolute, 2, 1, 1),
        ] {
            let bad = SharedFrame {
                size: (u16::MAX, u16::MAX),
                cursor: None,
                rows: vec![vec![(0, "  ".into())]],
                palette: vec![Ink(
                    "Reset".into(),
                    "Reset".into(),
                    0,
                    Some(Carrier::Image(0, row)),
                )],
                pictures: vec![Picture {
                    path: path.to_owned(),
                    cols,
                    rows,
                }],
            };
            let mut viewer = Buffer::empty(Rect::new(0, 0, 6, 2));
            bad.paint(Rect::new(0, 0, u16::MAX, u16::MAX), &mut viewer);
            assert_eq!(viewer[(0, 0)].underline_color, Color::Reset, "{bad:?}");
        }
    }

    #[test]
    fn a_malformed_run_cannot_send_controls_or_overwrite_the_header() {
        let mut owner = Buffer::empty(Rect::new(0, 0, 8, 1));
        owner.set_string(0, 0, "safe", Color::Cyan);
        owner[(4, 0)].set_symbol("\x1b[2J");
        let mut frame = SharedFrame::capture(&owner, None, Path::new("/"));
        assert!(
            frame.rows[0]
                .iter()
                .all(|(_, run)| !run.contains(char::is_control))
        );
        frame.rows[0][0].1 = "a\u{1b}\u{7}\u{9b}b".into();
        frame.palette[0].3 = Some(Carrier::Link("https://example.org/\u{1b}]".into()));
        frame.rows[0].push((usize::MAX, "broken".into()));
        let mut viewer = Buffer::empty(Rect::new(0, 0, 8, 2));
        viewer.set_string(0, 0, "H", Color::Cyan);
        frame.paint(Rect::new(0, 1, 8, 1), &mut viewer);
        assert_eq!(viewer[(0, 0)].symbol(), "H");
        assert_eq!(viewer[(0, 1)].symbol(), "a");
        assert_eq!(viewer[(1, 1)].symbol(), "b");
        assert_eq!(viewer[(0, 1)].underline_color, Color::Reset);
    }

    #[test]
    fn control_bytes_in_a_link_do_not_leave_the_owner() {
        let mut owner = Buffer::empty(Rect::new(0, 0, 10, 1));
        let style = links::linked(Style::new(), "https://example.org/\x1b[2J");
        owner.set_string(0, 0, "link", style);
        let frame = SharedFrame::capture(&owner, None, Path::new("/"));
        assert!(frame.palette[0].3.is_none());
    }

    #[test]
    fn a_single_glyph_or_link_cannot_expand_to_the_whole_packet() {
        let mut owner = Buffer::empty(Rect::new(0, 0, 1, 1));
        owner.set_string(0, 0, "A", Color::Cyan);
        let mut frame = SharedFrame::capture(&owner, None, Path::new("/"));
        frame.rows[0][0].1.push_str(&"\u{301}".repeat(100_000));
        frame.palette[0].3 = Some(Carrier::Link("https://example.org/".repeat(10_000)));
        let mut viewer = Buffer::empty(owner.area);
        frame.paint(viewer.area, &mut viewer);
        assert_eq!(viewer[(0, 0)].underline_color, Color::Reset);
        assert!(viewer[(0, 0)].symbol().len() < 1024);
    }

    #[test]
    fn only_short_wire_color_names_reach_the_theme_parser() {
        let mut owner = Buffer::empty(Rect::new(0, 0, 1, 1));
        owner.set_string(0, 0, "A", Color::Cyan);
        let mut frame = SharedFrame::capture(&owner, None, Path::new("/"));
        // The normalizer strips spaces, allocating a copy for each pass.
        frame.palette[0].0.push_str(&" ".repeat(100_000));
        let mut viewer = Buffer::empty(owner.area);
        frame.paint(viewer.area, &mut viewer);
        assert_eq!(viewer[(0, 0)].fg, Color::Reset);
    }
}
