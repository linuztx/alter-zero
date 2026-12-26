//! What a frame **moves** before it paints: the rows the terminal shifts
//! itself, so that a row which only moved is never written again and the
//! composer, which hardly ever does, is never touched
//! (`docs/architecture/flicker.md` *The box is never rewritten*).
//!
//! A frame used to make room by scrolling the whole screen up and painting
//! the live region over whatever that left. Inside a synchronized update
//! nobody sees the middle of it. A terminal without one draws as it reads:
//! for every committed line the box jumped up a row, and was wiped and
//! rebuilt from its top down.
//!
//! Every terminal can shift a part of its screen instead. The rows above the
//! region scroll inside margins whose top is the screen's own, so what
//! leaves them still enters the scrollback; a region with room under it is
//! pushed down, or pulled up, whole. All that is left to write is the
//! committed rows, and the cells that differ from what the old region's rows
//! show where they are now ([`Moves::carry`]).
//!
//! This is the pure half: which moves, and what the screen shows after them.
//! The escapes are [`InlineViewport`](super::InlineViewport)'s.

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;

/// The rows one frame shifts, in the order it shifts them: rows opened or
/// closed at the seam, then the scroll its rows are written into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Moves {
    /// Where the live region ends up.
    pub(super) area: Rect,
    /// The screen row the old region parts at: the rows from here on go with
    /// the box, the region's rows above it with the conversation.
    pub(super) seam: u16,
    /// Blank rows opened at the seam, pushing what is under it down into the
    /// room below the region.
    pub(super) opened: u16,
    /// Rows closed up at the seam, pulling what is under them up.
    pub(super) closed: u16,
    /// What the frame's rows are written into.
    pub(super) floor: Floor,
    /// Whether the rows written land on blank ones only, never over rows
    /// the old region gave up.
    pub(super) fresh: bool,
}

/// The rows a commit is written into, and how far down them it may reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Floor {
    /// How many rows, from the top of the screen, scroll to make room.
    pub(super) margin: u16,
    /// How many of those, at the bottom, stay the live region's.
    pub(super) reserve: u16,
}

impl Moves {
    /// The moves that take the region from the rows it was last painted on,
    /// `old`, to `height` rows with `commits` rows written above it, on a
    /// screen `screen` rows tall — the region parting under its first `head`
    /// rows ([`parting`]; none of them go up without the box while rows go
    /// in above them).
    ///
    /// Its bottom is where the box stands, so that is what the rows are
    /// lined up by: the region goes down with its commits as far as the
    /// screen has room, and from there the rows above it scroll. `None`
    /// where that would scroll a single row: margins hold two at least, and
    /// the whole screen has to scroll for it.
    pub(super) fn plan(
        old: Rect,
        head: u16,
        commits: usize,
        height: u16,
        screen: u16,
    ) -> Option<Self> {
        let commits = u16::try_from(commits).unwrap_or(u16::MAX);
        let bottom = old
            .y
            .saturating_add(commits)
            .saturating_add(height)
            .min(screen);
        let area = Rect::new(old.x, bottom.checked_sub(height)?, old.width, height);
        let seam = old.y + head.min(old.height);
        let opened = bottom.saturating_sub(old.bottom());
        let closed = old.bottom().saturating_sub(bottom);
        let grown = height.saturating_sub(old.height);
        let given = old.height.saturating_sub(height);
        let floor = Floor {
            margin: seam + opened + given,
            reserve: grown + closed,
        };
        let moves = Self {
            area,
            seam,
            opened,
            closed,
            floor,
            fresh: given == 0,
        };
        let scrolls = moves.scrolls(commits);
        (!scrolls || floor.margin >= 2 || floor.margin >= screen).then_some(moves)
    }

    /// Whether the frame's `commits` rows, or the region's own, push any row
    /// off the top of the screen.
    pub(super) fn scrolls(&self, commits: u16) -> bool {
        let below = u32::from(self.seam) + u32::from(commits) + u32::from(self.floor.reserve);
        below > u32::from(self.floor.margin)
    }

    /// What the region's rows show once the moves are made and the commit is
    /// written: the rows of `old`, the region as it was last painted, where
    /// they are now, and blank ones where it grew. What the frame has left
    /// to paint is what differs from this.
    pub(super) fn carry(&self, mut old: Buffer) -> Buffer {
        let width = usize::from(old.area.width);
        let at = usize::from(self.seam - old.area.y) * width;
        let (was, now) = (usize::from(old.area.height), usize::from(self.area.height));
        if now > was {
            let blank = std::iter::repeat_n(Cell::EMPTY, (now - was) * width);
            old.content.splice(at..at, blank);
        } else {
            old.content.drain(at..at + (was - now) * width);
        }
        old.area = self.area;
        old
    }
}

/// Where a region that changes height parts: how many rows of `old` go with
/// the conversation above it, the rest going with the box. The parting that
/// leaves the most rows of `new` reading as they already do — a strip that
/// grew parts at its top, a draft that wrapped under the row it wrapped
/// from, a band that opened under the box.
pub(super) fn parting(old: &Buffer, new: &Buffer) -> u16 {
    let width = usize::from(old.area.width);
    let row = |y: u16| usize::from(y) * width..(usize::from(y) + 1) * width;
    let (was, now) = (old.area.height, new.area.height);
    let shared = was.min(now);
    let same = |from: u16, to: u16| old.content[row(from)] == new.content[row(to)];
    let in_head = |y: u16| same(y, y);
    let in_tail = |y: u16| same(was - shared + y, now - shared + y);
    let mut kept = (0..shared).filter(|&y| in_tail(y)).count();
    let mut best = (kept, 0);
    for y in 0..shared {
        kept = kept + usize::from(in_head(y)) - usize::from(in_tail(y));
        if kept > best.0 {
            best = (kept, y + 1);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use ratatui::backend::CrosstermBackend;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};
    use ratatui::text::Line;

    use super::super::{InlineViewport, Output};
    use super::{Moves, parting};
    use crate::app::App;

    /// The composer and the footer under it, which no frame below changes.
    const BOX: [&str; 4] = ["=======", "> draft", "=======", " footer"];

    /// One cell as a terminal shows it: what it reads and its two colours.
    type Shown = (String, vt100::Color, vt100::Color);

    /// A terminal that keeps what scrolls off its top whether the whole
    /// screen scrolled or only the rows inside its margins, as terminals do
    /// (`vt100` alone drops the second kind).
    struct Terminal {
        parser: vt100::Parser,
        margins: Option<(u16, u16)>,
        scrollback: Vec<Vec<Shown>>,
    }

    impl Terminal {
        fn new(width: u16, height: u16) -> Self {
            Self {
                parser: vt100::Parser::new(height, width, 0),
                margins: None,
                scrollback: Vec::new(),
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

        fn rows(&self) -> Vec<Vec<Shown>> {
            (0..self.parser.screen().size().0)
                .map(|y| self.row(y))
                .collect()
        }

        /// The screen's rows as text.
        fn text(&self) -> Vec<String> {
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
        fn feed(&mut self, bytes: &[u8], mut each: impl FnMut(&Self, &str)) {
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
            if token == "\n" && self.parser.screen().cursor_position().0 == bottom && top == 0 {
                let leaving = self.row(0);
                self.scrollback.push(leaving);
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
    struct Rig {
        term: InlineViewport,
        bytes: Arc<Mutex<Vec<u8>>>,
        terminal: Terminal,
        app: App,
    }

    impl Rig {
        fn new(width: u16, height: u16) -> Self {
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
        fn frame(
            &mut self,
            commit: &[String],
            region: &[String],
            each: impl FnMut(&Terminal, &str),
        ) {
            self.term.insert_before(
                commit
                    .iter()
                    .map(|row| Line::styled(row.clone(), Style::default().fg(Color::Indexed(3))))
                    .collect(),
            );
            let region = region.to_vec();
            let height = u16::try_from(region.len()).expect("a screen's rows");
            let render = move |area: Rect, buf: &mut Buffer| {
                for (y, row) in (area.y..).zip(&region) {
                    buf.set_string(area.x, y, row, Style::default());
                }
            };
            self.term
                .draw(height, render, &self.app)
                .expect("the frame");
            let bytes = std::mem::take(&mut *self.bytes.lock().expect("the bytes"));
            self.terminal.feed(&bytes, each);
        }
    }

    /// A live region: `strip` over the box.
    fn region(strip: &[&str]) -> Vec<String> {
        strip.iter().chain(&BOX).map(ToString::to_string).collect()
    }

    fn rows(texts: &[&str]) -> Vec<String> {
        texts.iter().map(ToString::to_string).collect()
    }

    /// Whether the box stands on the screen whole, and once.
    fn box_is_whole(screen: &[String]) -> bool {
        screen
            .windows(BOX.len())
            .filter(|rows| rows.iter().zip(BOX).all(|(row, want)| row == want))
            .count()
            == 1
    }

    #[test]
    fn a_line_committed_over_a_full_screen_never_touches_the_box() {
        // The whole screen used to scroll up for the line, the box with it,
        // and the region was painted over what was left: on a terminal that
        // draws as it reads, the box jumped up a row and was wiped and
        // rebuilt from its top down, once for every line of a reply.
        let mut rig = Rig::new(20, 10);
        let history: Vec<String> = (0..9).map(|i| format!("history {i}")).collect();
        rig.frame(
            &history,
            &region(&["reply 1", "", "working", ""]),
            |_, _| {},
        );
        assert!(box_is_whole(&rig.terminal.text()));
        for line in 1..6 {
            let commit = rows(&[&format!("reply {line}")]);
            let strip = format!("reply {}", line + 1);
            rig.frame(
                &commit,
                &region(&[&strip, "", "working", ""]),
                |terminal, token| {
                    let screen = terminal.text();
                    assert!(box_is_whole(&screen), "after {token:?}: {screen:#?}");
                },
            );
        }
        assert_eq!(
            rig.terminal.text(),
            [
                "reply 4", "reply 5", "reply 6", "", "working", "", BOX[0], BOX[1], BOX[2], BOX[3]
            ]
        );
    }

    /// A repeatable run of numbers.
    struct Dice(u64);

    impl Dice {
        /// A number under `below`.
        fn roll(&mut self, below: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 % below.max(1) as u64).expect("small")
        }
    }

    /// One frame of a turn: `commit` rows for scrollback, and the region
    /// under them.
    struct Step {
        commit: Vec<String>,
        region: Vec<String>,
    }

    /// A turn of random frames on a screen `height` rows tall: a strip that
    /// grows and settles, rows committed a few at a time and now and then a
    /// screenful, and the box — changing its own height too where `typing`
    /// says so.
    fn turn(dice: &mut Dice, width: usize, height: usize, typing: bool) -> Vec<Step> {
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

    #[test]
    fn moving_the_rows_leaves_what_scrolling_the_whole_screen_does() {
        // The whole-screen path is the reference: it is what every frame did
        // until the box stood still, and it needs nothing of a terminal but
        // a newline on its last row. Whatever the frames, the screen, the
        // scrollback and the cursor must come out the same.
        for seed in 1..=150u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let (width, height) = (8 + dice.roll(20), 2 + dice.roll(13));
            let steps = turn(&mut dice, width, height, seed % 2 == 0);
            let size = (
                u16::try_from(width).expect("small"),
                u16::try_from(height).expect("small"),
            );
            let mut moved = Rig::new(size.0, size.1);
            let mut whole = Rig::new(size.0, size.1);
            whole.term.margins = false;
            // The banner, whose mascot moves for as long as its rows are on
            // the screen and has to be standing still when they leave it.
            let banner = |mascot: &str| vec![Line::from(mascot.to_string()), Line::from("hello")];
            for rig in [&mut moved, &mut whole] {
                rig.term.insert_before(banner("(o)"));
                rig.term.anchor_above(banner("(o)"));
            }
            for (at, step) in steps.iter().enumerate() {
                if let Some(pose) = [None, Some("(-)"), Some("(^)")][dice.roll(3)] {
                    moved.term.pose_anchor(banner(pose));
                    whole.term.pose_anchor(banner(pose));
                }
                if dice.roll(10) == 0 {
                    // The return from an overlay, or a resize back: nothing
                    // on screen may be taken as known.
                    moved.term.prev = None;
                }
                moved.frame(&step.commit, &step.region, |_, _| {});
                whole.frame(&step.commit, &step.region, |_, token| {
                    let margins = token.starts_with('\x1b') && token.ends_with('r');
                    assert!(!margins, "no margins asked for");
                });
                let frame = format!("seed {seed}, frame {at}, {width}x{height}");
                assert_eq!(moved.terminal.text(), whole.terminal.text(), "{frame}");
                assert_eq!(moved.terminal.rows(), whole.terminal.rows(), "{frame}");
                assert_eq!(
                    moved.terminal.scrollback, whole.terminal.scrollback,
                    "{frame}"
                );
                assert_eq!(
                    moved.terminal.parser.screen().cursor_position(),
                    whole.terminal.parser.screen().cursor_position(),
                    "{frame}"
                );
                assert_eq!(moved.terminal.margins, None, "{frame}: margins left set");
                assert_eq!(moved.term.view, whole.term.view, "{frame}");
                assert_eq!(moved.term.painted_bottom, whole.term.painted_bottom);
            }
        }
    }

    #[test]
    fn no_frame_of_a_turn_ever_breaks_the_box() {
        // Every state between two escapes is one a terminal may present.
        // Whatever settles, grows or commits around it, the box is on the
        // screen in all of them, whole and once.
        for seed in 1..=60u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let (width, height) = (24, 13 + dice.roll(8));
            let steps = turn(&mut dice, width, height, false);
            let mut rig = Rig::new(24, u16::try_from(height).expect("small"));
            for (at, step) in steps.iter().enumerate() {
                let first = at == 0;
                rig.frame(&step.commit, &step.region, |terminal, token| {
                    // A character lands where the escape before it put it.
                    if first || !token.starts_with(char::is_control) {
                        return;
                    }
                    let screen = terminal.text();
                    assert!(
                        box_is_whole(&screen),
                        "seed {seed}, frame {at}, after {token:?}: {screen:#?}"
                    );
                });
                assert!(
                    box_is_whole(&rig.terminal.text()),
                    "seed {seed}, frame {at}"
                );
            }
        }
    }

    #[test]
    fn a_draft_that_wraps_rewrites_neither_its_first_row_nor_the_footer() {
        // The box grew by a row at the bottom of the screen: the rows above
        // the new one go up with the conversation, the ones under it stay,
        // and only the new one is written.
        let mut rig = Rig::new(20, 10);
        let history: Vec<String> = (0..9).map(|i| format!("history {i}")).collect();
        rig.frame(&history, &region(&[]), |_, _| {});
        let mut typed = region(&[]);
        typed.insert(2, "  more".to_string());
        let mut written = String::new();
        rig.frame(&[], &typed, |_, token| {
            if !token.starts_with('\x1b') && token != "\n" {
                written.push_str(token);
            }
        });
        assert_eq!(written.trim(), "more");
        assert_eq!(
            rig.terminal.text()[5..],
            [BOX[0], BOX[1], "  more", BOX[2], BOX[3]]
        );
    }

    #[test]
    fn a_committed_row_is_written_without_the_blanks_after_it() {
        // Copied out of the terminal, a row written to the screen's edge
        // comes with the spaces that filled it.
        let mut rig = Rig::new(30, 10);
        let history: Vec<String> = (0..9).map(|i| format!("history {i}")).collect();
        rig.frame(&history, &region(&["reply", ""]), |_, _| {});
        let mut spaces = 0;
        let commit = rows(&["one two", "", "  three"]);
        rig.frame(&commit, &region(&["reply", ""]), |_, token| {
            spaces += usize::from(token == " ");
        });
        assert_eq!(spaces, 3, "the ones between and before the words");
        // Nor on a screen rebuilt from the conversation.
        let render = |_: Rect, _: &mut Buffer| {};
        rig.term
            .reflow(vec![Line::from("one two")], 1, render, &rig.app)
            .expect("the rebuild");
        let bytes = std::mem::take(&mut *rig.bytes.lock().expect("the bytes"));
        let text = String::from_utf8(bytes).expect("utf-8");
        let row = &text[text.find("one two").expect("the row")..];
        assert!(!row["one two".len()..].starts_with(' '), "{row:?}");
        // A background that fills its row is not blank: a message's bubble
        // still reaches the edge.
        let bubble = Style::default().bg(Color::Indexed(4));
        rig.term
            .insert_before(vec![Line::styled(format!("{:<30}", "> hi"), bubble)]);
        rig.term.draw(1, render, &rig.app).expect("the commit");
        let bytes = std::mem::take(&mut *rig.bytes.lock().expect("the bytes"));
        rig.terminal = Terminal::new(30, 10);
        rig.terminal.feed(&bytes, |_, _| {});
        let filled = rig.terminal.rows().into_iter().any(|row| {
            row.iter()
                .all(|(_, _, background)| *background == vt100::Color::Idx(4))
        });
        assert!(filled, "{:#?}", rig.terminal.text());
    }

    #[test]
    fn under_a_picture_drawn_over_the_cells_the_whole_screen_scrolls() {
        // A sixel is pixels over the rows, and terminals disagree on whether
        // they go with rows that move inside margins.
        let mut rig = Rig::new(20, 10);
        let history: Vec<String> = (0..9).map(|i| format!("history {i}")).collect();
        rig.frame(&history, &region(&["reply"]), |_, _| {});
        let margins = |rig: &mut Rig| {
            let mut set = false;
            rig.frame(&rows(&["line"]), &region(&["reply"]), |terminal, _| {
                set |= terminal.margins.is_some();
            });
            set
        };
        assert!(margins(&mut rig));
        rig.term.pictured = true;
        assert!(!margins(&mut rig));
        // Until the rebuild that takes the picture off the screen.
        rig.term
            .reflow(
                vec![Line::from("history"); 9],
                4,
                |_: Rect, _: &mut Buffer| {},
                &rig.app,
            )
            .expect("the rebuild");
        rig.bytes.lock().expect("the bytes").clear();
        assert!(margins(&mut rig));
    }

    /// The old region: `height` rows from screen row `top`.
    fn at(top: u16, height: u16) -> Rect {
        Rect::new(0, top, 20, height)
    }

    /// A region's rows as a painted buffer at screen row `top`.
    fn painted(top: u16, region: &[&str]) -> Buffer {
        let mut buf = Buffer::with_lines(region.iter().map(|row| format!("{row:<8}")));
        buf.area.y = top;
        buf
    }

    #[test]
    fn a_commit_at_the_bottom_scrolls_only_the_rows_above_the_region() {
        // A region of 6 on the last rows of 24: a line goes in above it, and
        // what scrolls is the 18 rows of conversation.
        let moves = Moves::plan(at(18, 6), 0, 1, 6, 24).expect("margins do it");
        assert_eq!(moves.area, at(18, 6), "the region stays where it is");
        assert_eq!((moves.opened, moves.closed), (0, 0));
        assert_eq!(moves.floor.margin, 18);
        assert_eq!(moves.floor.reserve, 0);
        assert!(moves.fresh);
    }

    #[test]
    fn a_commit_with_room_under_the_region_pushes_it_down_whole() {
        let moves = Moves::plan(at(4, 6), 0, 3, 6, 24).expect("margins do it");
        assert_eq!(moves.area, at(7, 6));
        assert_eq!((moves.seam, moves.opened, moves.closed), (4, 3, 0));
        // The rows opened are the ones the commit fills: nothing scrolls.
        assert_eq!(moves.floor.margin, 7);
        assert_eq!(moves.floor.reserve, 0);
    }

    #[test]
    fn a_commit_that_runs_out_of_room_does_both() {
        // Two rows of room for five: pushed down two, then three scroll off.
        let moves = Moves::plan(at(16, 6), 0, 5, 6, 24).expect("margins do it");
        assert_eq!(moves.area, at(18, 6));
        assert_eq!(moves.opened, 2);
        assert_eq!(moves.floor.margin, 18);
        assert_eq!(moves.floor.reserve, 0);
    }

    #[test]
    fn a_strip_that_gives_up_the_rows_it_commits_moves_nothing() {
        // The reply's last lines were the strip's: they are written where
        // they already stand, and the box keeps its place.
        let moves = Moves::plan(at(18, 6), 0, 2, 4, 24).expect("margins do it");
        assert_eq!(moves.area, at(20, 4));
        assert_eq!((moves.opened, moves.closed), (0, 0));
        assert_eq!(moves.floor.margin, 20, "down to the box, and no scroll");
        assert_eq!(moves.floor.reserve, 0);
        assert!(!moves.fresh, "they are written over the strip's rows");
        // Giving up more than it commits, the box comes up by the rest.
        let moves = Moves::plan(at(18, 6), 0, 1, 3, 24).expect("margins do it");
        assert_eq!(moves.area, at(19, 3));
        assert_eq!((moves.opened, moves.closed), (0, 2));
    }

    #[test]
    fn a_region_that_grows_takes_its_rows_at_the_seam() {
        // At the bottom, one row more under the first two: they go up with
        // the conversation and the four under them stay.
        let moves = Moves::plan(at(18, 6), 2, 0, 7, 24).expect("margins do it");
        assert_eq!(moves.area, at(17, 7));
        assert_eq!((moves.seam, moves.opened, moves.closed), (20, 0, 0));
        assert_eq!(moves.floor.margin, 20);
        assert_eq!(moves.floor.reserve, 1);
        // With room below, the four go down instead and nothing scrolls.
        let moves = Moves::plan(at(10, 6), 2, 0, 7, 24).expect("margins do it");
        assert_eq!(moves.area, at(10, 7));
        assert_eq!((moves.seam, moves.opened, moves.closed), (12, 1, 0));
        // And they come up again when the row goes.
        let moves = Moves::plan(at(10, 7), 2, 0, 6, 24).expect("margins do it");
        assert_eq!(moves.area, at(10, 6));
        assert_eq!((moves.seam, moves.opened, moves.closed), (12, 0, 1));
    }

    #[test]
    fn margins_need_two_rows_to_scroll() {
        // A region that leaves one row above it can't scroll that row alone:
        // no terminal takes margins a row apart.
        assert_eq!(Moves::plan(at(1, 9), 0, 1, 9, 10), None);
        assert_eq!(Moves::plan(at(0, 10), 0, 1, 10, 10), None);
        assert!(Moves::plan(at(2, 8), 0, 1, 8, 10).is_some());
        // Nothing to scroll, nothing to refuse.
        assert!(Moves::plan(at(0, 4), 0, 3, 4, 10).is_some());
        // Rows that all go up are the whole screen scrolling, margins or not.
        assert!(Moves::plan(at(1, 1), 1, 0, 2, 2).is_some());
    }

    #[test]
    fn the_region_parts_where_the_most_rows_read_as_they_did() {
        let old = painted(4, &["status", "", "=====", "> one", "=====", "footer"]);
        // The strip grew: everything under the new rows is as it was.
        let strip = painted(
            4,
            &[
                "reply", "", "status", "", "=====", "> one", "=====", "footer",
            ],
        );
        assert_eq!(parting(&old, &strip), 0);
        assert_eq!(parting(&strip, &old), 0, "and when it goes again");
        // The draft wrapped: its rows part under the first.
        let typed = painted(
            4,
            &["status", "", "=====", "> one", "  two", "=====", "footer"],
        );
        assert_eq!(parting(&old, &typed), 4);
        assert_eq!(parting(&typed, &old), 4);
        // It still does on the frame a second ticks over in the strip.
        let ticked = painted(
            4,
            &["STATUS", "", "=====", "> one", "  two", "=====", "footer"],
        );
        assert_eq!(parting(&old, &ticked), 4);
        // A band opened under the box: it all stays on top.
        let band = painted(
            4,
            &["status", "", "=====", "> one", "=====", "/clear", "/copy"],
        );
        assert_eq!(parting(&old, &band), 5);
    }

    #[test]
    fn the_old_region_s_rows_are_known_where_they_land() {
        let old = painted(18, &["reply", "", "=====", "> one", "=====", "footer"]);
        // Grown by a row under the first two.
        let moves = Moves::plan(old.area, 2, 0, 7, 24).expect("margins do it");
        let shown = moves.carry(old.clone());
        assert_eq!(
            shown,
            painted(17, &["reply", "", "", "=====", "> one", "=====", "footer"])
        );
        // Shrunk by the two it commits.
        let moves = Moves::plan(old.area, 0, 2, 4, 24).expect("margins do it");
        let shown = moves.carry(old);
        assert_eq!(shown, painted(20, &["=====", "> one", "=====", "footer"]));
    }
}
