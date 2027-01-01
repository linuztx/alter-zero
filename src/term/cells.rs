//! Painted cells as the escapes that put them on the screen, in as few bytes
//! as they take (`docs/performance/input-latency.md` *12. Three quarters of a
//! rebuild was colours*).
//!
//! The library's writer (`CrosstermBackend::draw`) names a cell's text colour
//! and its background whenever either differs from the last cell's. So code
//! on the default background named that background after every token, and the
//! space between two tokens cost a colour change on each side of it, to print
//! nothing. Three quarters of what a rebuild sent was colours. This one says
//! what changed, and [`quiet_blanks`] has a space change nothing.

use std::io::{self, Write};

use ratatui::backend::IntoCrossterm;
use ratatui::buffer::Cell;
use ratatui::crossterm::cursor::MoveTo;
use ratatui::crossterm::queue;
use ratatui::crossterm::style::{Colors, SetColors};
use ratatui::style::{Color, Modifier};

use super::written_part;

/// What turns each attribute on, and what turns it off. The two that share
/// the second go off together.
const ATTRIBUTES: [(Modifier, u8, u8); 9] = [
    (Modifier::BOLD, 1, 22),
    (Modifier::DIM, 2, 22),
    (Modifier::ITALIC, 3, 23),
    (Modifier::UNDERLINED, 4, 24),
    (Modifier::SLOW_BLINK, 5, 25),
    (Modifier::RAPID_BLINK, 6, 25),
    (Modifier::REVERSED, 7, 27),
    (Modifier::HIDDEN, 8, 28),
    (Modifier::CROSSED_OUT, 9, 29),
];

/// Write `cells`, each with its column and row, and leave the terminal's
/// style as it was before the first.
///
/// Their underline colour is not written: it carries ids, not a colour
/// ([`crate::links`], [`crate::images::carrier`]).
pub(super) fn write_cells<W: Write>(out: &mut W, cells: &[(u16, u16, &Cell)]) -> io::Result<()> {
    let mut pen = Pen::default();
    let mut behind = None;
    for &(x, y, cell) in cells {
        // The cursor stands behind the last cell, one column on. After a wide
        // glyph it is placed again: terminals differ on how wide some are.
        if behind != Some((x, y)) {
            queue!(out, MoveTo(x, y))?;
        }
        behind = Some((x.saturating_add(1), y));
        pen.take_up(out, cell)?;
        out.write_all(cell.symbol().as_bytes())?;
    }
    // Everything at once, and whatever a picture's own escapes left set.
    out.write_all(b"\x1b[0m")
}

/// The style the terminal prints in, as far as the cells so far have set it.
#[derive(Default)]
struct Pen {
    fg: Color,
    bg: Color,
    modifier: Modifier,
}

impl Pen {
    /// Go over to `cell`'s style.
    fn take_up<W: Write>(&mut self, out: &mut W, cell: &Cell) -> io::Result<()> {
        if cell.modifier != self.modifier {
            self.set_modifier(out, cell.modifier)?;
        }
        if (cell.fg, cell.bg) != (self.fg, self.bg) {
            let changed = |from: Color, to: Color| (from != to).then(|| to.into_crossterm());
            queue!(
                out,
                SetColors(Colors {
                    foreground: changed(self.fg, cell.fg),
                    background: changed(self.bg, cell.bg),
                })
            )?;
            (self.fg, self.bg) = (cell.fg, cell.bg);
        }
        Ok(())
    }

    /// Turn off what `to` hasn't, then on what isn't.
    fn set_modifier<W: Write>(&mut self, out: &mut W, to: Modifier) -> io::Result<()> {
        let mut on = self.modifier;
        for (modifier, _, code) in ATTRIBUTES {
            if on.contains(modifier) && !to.contains(modifier) {
                write!(out, "\x1b[{code}m")?;
                for (other, _, _) in ATTRIBUTES.iter().filter(|(.., off)| *off == code) {
                    on.remove(*other);
                }
            }
        }
        for (modifier, code, _) in ATTRIBUTES {
            if to.contains(modifier) && !on.contains(modifier) {
                write!(out, "\x1b[{code}m")?;
            }
        }
        self.modifier = to;
        Ok(())
    }
}

/// Give every blank of a committed row the text colour of the ink before it,
/// or of the first ink after it where the row opens on blanks. A blank shows
/// its background alone, so nothing on the screen changes, and a row of
/// highlighted code comes to a colour a token instead of two.
///
/// Only for rows the cursor never rests on. Many terminals draw the cursor in
/// the text colour of the cell under it.
pub(super) fn quiet_blanks(cells: &mut [Cell], width: usize) {
    for row in cells.chunks_mut(width.max(1)) {
        // The blanks a row ends on aren't written, so they stay as they are.
        let end = written_part(row).len();
        let row = &mut row[..end];
        let Some(first) = row.iter().find(|cell| has_ink(cell)) else {
            continue;
        };
        let mut ink = first.fg;
        for cell in row {
            if has_ink(cell) {
                ink = cell.fg;
            } else {
                cell.fg = ink;
            }
        }
    }
}

/// Whether anything of `cell` shows in its text colour.
fn has_ink(cell: &Cell) -> bool {
    let inked = Modifier::UNDERLINED | Modifier::REVERSED | Modifier::CROSSED_OUT;
    cell.symbol() != " " || cell.modifier.intersects(inked)
}

#[cfg(test)]
mod tests {
    use ratatui::backend::{Backend, CrosstermBackend};
    use ratatui::buffer::Buffer;
    use ratatui::layout::{Position, Rect};
    use ratatui::style::Style;

    use super::super::rig::Dice;
    use super::super::visible_cells;
    use super::*;

    const WIDTH: u16 = 24;
    const HEIGHT: u16 = 6;

    /// What `cells` are written as.
    fn written(cells: &[(u16, u16, &Cell)]) -> String {
        let mut out = Vec::new();
        write_cells(&mut out, cells).expect("a buffer takes everything");
        String::from_utf8(out).expect("utf-8")
    }

    /// The same by the library's own writer: the reference.
    fn by_the_library(cells: &[(u16, u16, &Cell)]) -> String {
        let mut out = Vec::new();
        CrosstermBackend::new(&mut out)
            .draw(cells.iter().copied())
            .expect("a buffer takes everything");
        String::from_utf8(out).expect("utf-8")
    }

    /// The screen `bytes` leave, and an `x` printed behind them with whatever
    /// style they left set.
    fn shown(bytes: &str) -> vt100::Parser {
        let mut parser = vt100::Parser::new(HEIGHT + 1, WIDTH, 0);
        parser.process(bytes.as_bytes());
        parser.process(format!("\x1b[{};1Hx", HEIGHT + 1).as_bytes());
        parser
    }

    /// Whether the two screens look the same: the text and every attribute
    /// of every cell, but for a blank's text colour, which shows nowhere.
    fn assert_look_the_same(one: &vt100::Parser, other: &vt100::Parser, when: &str) {
        for at in (0..=HEIGHT).flat_map(|y| (0..WIDTH).map(move |x| (y, x))) {
            let look = |parser: &vt100::Parser| {
                let cell = parser.screen().cell(at.0, at.1).expect("on the screen");
                let blank =
                    matches!(cell.contents(), "" | " ") && !(cell.underline() || cell.inverse());
                (
                    cell.contents().trim().to_string(),
                    (!blank).then(|| (cell.fgcolor(), cell.bold(), cell.dim(), cell.italic())),
                    (cell.bgcolor(), cell.underline(), cell.inverse()),
                )
            };
            assert_eq!(look(one), look(other), "{when}, at {at:?}");
        }
    }

    /// A screen of cells in random styles, blanks and wide glyphs among them.
    fn painted(dice: &mut Dice) -> Buffer {
        let colors = [
            Color::Reset,
            Color::Rgb(203, 166, 247),
            Color::Rgb(137, 220, 235),
            Color::Indexed(4),
            Color::Red,
        ];
        let modifiers = [
            Modifier::empty(),
            Modifier::empty(),
            Modifier::BOLD,
            Modifier::DIM,
            Modifier::BOLD.union(Modifier::DIM),
            Modifier::ITALIC,
            Modifier::UNDERLINED,
            Modifier::REVERSED,
            Modifier::BOLD.union(Modifier::REVERSED),
            Modifier::CROSSED_OUT,
        ];
        let mut buffer = Buffer::empty(Rect::new(0, 0, WIDTH, HEIGHT));
        for y in 0..HEIGHT {
            let mut x = 0;
            while x < WIDTH - 1 {
                let text = ["let", " ", "  ", "字", "│", "    ", "x"][dice.roll(7)];
                let style = Style::new()
                    .fg(colors[dice.roll(colors.len())])
                    .bg(colors[dice.roll(3).saturating_sub(1)])
                    .add_modifier(modifiers[dice.roll(modifiers.len())]);
                x = buffer
                    .set_stringn(x, y, text, usize::from(WIDTH - x), style)
                    .0;
            }
        }
        buffer
    }

    #[test]
    fn what_is_written_looks_as_the_library_would_have_drawn_it() {
        for seed in 1..=300u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let buffer = painted(&mut dice);
            // A whole screen, or the cells a frame changed: gaps in between.
            let gaps = seed % 2 == 0;
            let cells: Vec<_> = visible_cells(&buffer.content, WIDTH.into(), Position::ORIGIN)
                .filter(|_| !gaps || dice.roll(3) > 0)
                .collect();
            let (ours, theirs) = (written(&cells), by_the_library(&cells));
            assert_look_the_same(&shown(&ours), &shown(&theirs), &format!("seed {seed}"));
            assert!(ours.len() < theirs.len(), "seed {seed}: no shorter");
        }
    }

    #[test]
    fn only_the_colour_that_changes_is_written() {
        let area = Rect::new(0, 0, 8, 1);
        let ground = Style::new().bg(Color::Rgb(30, 60, 40));
        let mut buffer = Buffer::empty(area);
        buffer.set_string(0, 0, "ab", ground.fg(Color::Rgb(1, 2, 3)));
        buffer.set_string(2, 0, "cd", ground.fg(Color::Rgb(4, 5, 6)));
        buffer.set_string(4, 0, "ef", Style::new().fg(Color::Rgb(4, 5, 6)));
        buffer.set_string(6, 0, "gh", Style::new());
        let cells: Vec<_> = visible_cells(&buffer.content, 8, Position::new(0, 2)).collect();
        assert_eq!(
            written(&cells),
            "\x1b[3;1H\x1b[38;2;1;2;3;48;2;30;60;40mab\x1b[38;2;4;5;6mcd\x1b[49mef\x1b[39mgh\x1b[0m"
        );
    }

    #[test]
    fn text_in_the_terminals_own_style_costs_its_place_and_no_colour() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 5, 1));
        buffer.set_string(0, 0, "plain", Style::new());
        let cells: Vec<_> = visible_cells(&buffer.content, 5, Position::ORIGIN).collect();
        assert_eq!(written(&cells), "\x1b[1;1Hplain\x1b[0m");
    }

    #[test]
    fn an_id_in_the_underline_colour_never_reaches_the_terminal() {
        // A terminal that takes underline colours would draw it.
        let mut buffer = Buffer::empty(Rect::new(0, 0, 4, 1));
        buffer.set_string(
            0,
            0,
            "link",
            Style::new().underline_color(Color::Rgb(0x80, 1, 2)),
        );
        let cells: Vec<_> = visible_cells(&buffer.content, 4, Position::ORIGIN).collect();
        assert!(!written(&cells).contains("58;"), "{:?}", written(&cells));
    }

    #[test]
    fn a_blank_takes_the_colour_of_the_ink_beside_it() {
        let (a, b) = (Color::Rgb(1, 1, 1), Color::Rgb(2, 2, 2));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 12, 2));
        buffer.set_string(2, 0, "let", Style::new().fg(a));
        buffer.set_string(6, 0, "x", Style::new().fg(b));
        buffer.set_string(0, 1, "a  b", Style::new().fg(b).underlined());
        let before = buffer.clone();
        quiet_blanks(&mut buffer.content, 12);
        let colors = |y: u16| (0..12).map(|x| buffer[(x, y)].fg).collect::<Vec<_>>();
        // The indent opens in the first token's colour, the space between
        // goes in the one before it — and what follows the last is left
        // empty, for a row to end there.
        let (e, row) = (Color::Reset, colors(0));
        assert_eq!(row, [a, a, a, a, a, a, b, e, e, e, e, e]);
        assert_eq!(written_part(&buffer.content[..12]).len(), 7);
        // An underline shows on a blank, and so does its colour.
        assert_eq!(buffer.content[12..], before.content[12..]);
    }

    #[test]
    fn quiet_rows_look_the_same_in_fewer_bytes() {
        let mut saved = 0;
        for seed in 1..=300u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let buffer = painted(&mut dice);
            let mut quiet = buffer.clone();
            quiet_blanks(&mut quiet.content, WIDTH.into());
            let bytes = |buffer: &Buffer| {
                let cells: Vec<_> =
                    visible_cells(&buffer.content, WIDTH.into(), Position::ORIGIN).collect();
                written(&cells)
            };
            let (loud, quiet) = (bytes(&buffer), bytes(&quiet));
            assert_look_the_same(&shown(&quiet), &shown(&loud), &format!("seed {seed}"));
            assert!(quiet.len() <= loud.len(), "seed {seed}: longer");
            saved += loud.len() - quiet.len();
        }
        assert!(saved > 0, "a blank changes the colour still");
    }
}
