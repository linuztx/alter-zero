//! A terminal to paint on in a test: the viewport writes its bytes and an
//! emulator reads them, so what a run of frames leaves on the screen and in
//! the scrollback can be asked.

use std::sync::{Arc, Mutex};

use ratatui::backend::CrosstermBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;

use super::{InlineViewport, Output};
use crate::app::App;

/// The composer and the footer under it, which no frame below changes.
pub(super) const BOX: [&str; 4] = ["=======", "> draft", "=======", " footer"];

/// One cell as a terminal shows it: what it reads and its two colours.
pub(super) type Shown = (String, vt100::Color, vt100::Color);

/// A terminal that keeps what scrolls off its top whether the whole
/// screen scrolled or only the rows inside its margins, as terminals do
/// (`vt100` alone drops the second kind) — inside any margins, tmux keeping
/// also what a linefeed pushes off ones that start further down.
pub(super) struct Terminal {
    pub(super) parser: vt100::Parser,
    pub(super) margins: Option<(u16, u16)>,
    pub(super) scrollback: Vec<Vec<Shown>>,
    /// How often rows were deleted from the screen's first one down. Some
    /// terminals drop those; GNOME Terminal, xterm, Alacritty and WezTerm keep
    /// them, as they do rows that scroll off.
    pub(super) deleted_from_the_first: usize,
}

impl Terminal {
    pub(super) fn new(width: u16, height: u16) -> Self {
        Self {
            parser: vt100::Parser::new(height, width, 0),
            margins: None,
            scrollback: Vec::new(),
            deleted_from_the_first: 0,
        }
    }

    fn row(&self, y: u16) -> Vec<Shown> {
        let screen = self.parser.screen();
        (0..screen.size().1)
            .filter_map(|x| screen.cell(y, x))
            .map(|cell| {
                let text = match cell.contents() {
                    "" => " ",
                    text => text,
                };
                (text.to_string(), cell.fgcolor(), cell.bgcolor())
            })
            .collect()
    }

    pub(super) fn rows(&self) -> Vec<Vec<Shown>> {
        (0..self.parser.screen().size().0)
            .map(|y| self.row(y))
            .collect()
    }

    /// The screen's rows as text.
    pub(super) fn text(&self) -> Vec<String> {
        self.rows()
            .iter()
            .map(|row| {
                let text: String = row.iter().map(|(text, ..)| text.as_str()).collect();
                text.trim_end().to_string()
            })
            .collect()
    }

    /// Take `bytes` an escape or a character at a time, showing `each`
    /// the screen after every one: the states a terminal that honours no
    /// synchronized update may present.
    pub(super) fn feed(&mut self, bytes: &[u8], mut each: impl FnMut(&Self, &str)) {
        let text = std::str::from_utf8(bytes).expect("utf-8");
        let mut rest = text;
        while !rest.is_empty() {
            let len = match rest.strip_prefix("\x1b[") {
                Some(tail) => {
                    2 + tail
                        .find(|c: char| ('\x40'..='\x7e').contains(&c))
                        .expect("a whole escape")
                        + 1
                }
                None => rest.chars().next().map_or(0, char::len_utf8),
            };
            let (token, tail) = rest.split_at(len);
            rest = tail;
            self.take(token);
            each(self, token);
        }
    }

    fn take(&mut self, token: &str) {
        let height = self.parser.screen().size().0;
        let (top, bottom) = self.margins.unwrap_or((0, height - 1));
        let at = self.parser.screen().cursor_position().0;
        if token == "\n" && at == bottom {
            let leaving = self.row(top);
            self.scrollback.push(leaving);
        }
        if token == "\x1b[3J" {
            self.scrollback.clear();
        }
        if at == 0 && token.starts_with("\x1b[") && token.ends_with('M') {
            self.deleted_from_the_first += 1;
        }
        if let Some(margins) = token
            .strip_prefix("\x1b[")
            .and_then(|t| t.strip_suffix('r'))
        {
            self.margins = margins.split_once(';').map(|(top, bottom)| {
                let row = |n: &str| n.parse::<u16>().expect("a row") - 1;
                (row(top), row(bottom))
            });
        }
        self.parser.process(token.as_bytes());
    }
}

/// A viewport beside the terminal its bytes go to.
pub(super) struct Rig {
    pub(super) term: InlineViewport,
    pub(super) bytes: Arc<Mutex<Vec<u8>>>,
    pub(super) terminal: Terminal,
    pub(super) app: App,
}

impl Rig {
    pub(super) fn new(width: u16, height: u16) -> Self {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        Self {
            term: InlineViewport {
                backend: CrosstermBackend::new(Output::Captured(Arc::clone(&bytes))),
                ..InlineViewport::offscreen(width, height)
            },
            bytes,
            terminal: Terminal::new(width, height),
            app: App::new(),
        }
    }

    /// Draw one frame, `commit` queued for scrollback ahead of it, whose
    /// live region reads `region`.
    pub(super) fn frame(
        &mut self,
        commit: &[String],
        region: &[String],
        each: impl FnMut(&Terminal, &str),
    ) {
        self.term.insert_before(committed(commit));
        let (height, render) = painter(region);
        self.term
            .draw(height, render, &self.app)
            .expect("the frame");
        self.show(each);
    }

    /// Rebuild the screen and the scrollback from `tail`, `region` under it.
    pub(super) fn rebuild(&mut self, tail: &[String], region: &[String]) -> usize {
        let (height, render) = painter(region);
        self.term
            .reflow(committed(tail), height, render, &self.app)
            .expect("the rebuild");
        self.show(|_, _| {})
    }

    /// The same, the screen first: `tail` is the conversation's end, with
    /// rows `above` it still to be handed over.
    pub(super) fn rebuild_screen(
        &mut self,
        tail: &[String],
        above: bool,
        region: &[String],
    ) -> usize {
        let (height, render) = painter(region);
        self.term
            .reflow_screen(committed(tail), above, height, render, &self.app)
            .expect("the rebuild");
        self.show(|_, _| {})
    }

    /// Write about `bytes` of what the scrollback is owed.
    pub(super) fn refill(&mut self, bytes: usize) -> usize {
        self.term.refill_scrollback(bytes).expect("the refill");
        self.show(|_, _| {})
    }

    /// Let the terminal read what was written, showing `each` the screen as
    /// it goes. Returns how many bytes there were.
    pub(super) fn show(&mut self, each: impl FnMut(&Terminal, &str)) -> usize {
        let bytes = std::mem::take(&mut *self.bytes.lock().expect("the bytes"));
        self.terminal.feed(&bytes, each);
        bytes.len()
    }
}

/// Committed rows, each in a style of its own: some on a background that
/// fills the row, as a message's bubble does.
pub(super) fn committed(rows: &[String]) -> Vec<Line<'static>> {
    let styled = |row: &String| {
        let hue = row.bytes().fold(0u8, |hue, byte| hue.wrapping_add(byte)) % 8;
        let style = Style::default().fg(Color::Indexed(hue));
        match hue {
            0 if row.starts_with(char::is_alphabetic) => {
                Line::styled(format!("{row:<8}"), style.bg(Color::Indexed(4)))
            }
            _ => Line::styled(row.clone(), style),
        }
    };
    rows.iter().map(styled).collect()
}

/// How tall a live region reading `region` is, and what paints it.
fn painter(region: &[String]) -> (u16, impl FnOnce(Rect, &mut Buffer) + use<>) {
    let region = region.to_vec();
    let height = u16::try_from(region.len()).expect("a screen's rows");
    let render = move |area: Rect, buf: &mut Buffer| {
        for (y, row) in (area.y..).zip(&region) {
            buf.set_string(area.x, y, row, Style::default());
        }
    };
    (height, render)
}

/// A live region: `strip` over the box.
pub(super) fn region(strip: &[&str]) -> Vec<String> {
    strip.iter().chain(&BOX).map(ToString::to_string).collect()
}

pub(super) fn rows(texts: &[&str]) -> Vec<String> {
    texts.iter().map(ToString::to_string).collect()
}

/// A repeatable run of numbers.
pub(super) struct Dice(pub(super) u64);

impl Dice {
    /// A number under `below`.
    pub(super) fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % below.max(1) as u64).expect("small")
    }
}

/// One frame of a turn: `commit` rows for scrollback, and the region
/// under them.
pub(super) struct Step {
    pub(super) commit: Vec<String>,
    pub(super) region: Vec<String>,
}

/// A turn of random frames on a screen `height` rows tall: a strip that
/// grows and settles, rows committed a few at a time and now and then a
/// screenful, and the box — changing its own height too where `typing`
/// says so.
pub(super) fn turn(dice: &mut Dice, width: usize, height: usize, typing: bool) -> Vec<Step> {
    let mut said = 0;
    (0..24)
        .map(|_| {
            let commits = match dice.roll(12) {
                0..=4 => 0,
                5..=9 => 1 + dice.roll(3),
                10 => dice.roll(height),
                _ => dice.roll(3 * height),
            };
            let commit = (0..commits)
                .map(|_| {
                    said += 1;
                    let row = format!("said {said} {}", "日本 word ".repeat(dice.roll(3)));
                    let fits = row.char_indices().map(|(at, _)| at);
                    let cut = fits.take(width / 2).last().unwrap_or(0);
                    if said % 5 == 0 {
                        String::new()
                    } else {
                        row[..cut].to_string()
                    }
                })
                .collect();
            let mut region: Vec<String> = (0..dice.roll(6))
                .map(|row| match dice.roll(4) {
                    0 => String::new(),
                    1 => format!("live {row}"),
                    _ => format!("live {row} {}", dice.roll(9)),
                })
                .collect();
            region.extend(BOX.iter().map(ToString::to_string));
            if typing {
                let at = region.len() - 2;
                region.splice(
                    at..at,
                    (0..dice.roll(3)).map(|row| format!("  typed {row}")),
                );
                if dice.roll(6) == 0 {
                    region.pop();
                }
            }
            region.truncate(height);
            Step { commit, region }
        })
        .collect()
}
