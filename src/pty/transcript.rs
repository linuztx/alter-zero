//! A terminal's output as **lines of text** — the view an interactive
//! session hands the model (`docs/tools/interactive-shell.md`).
//!
//! A pseudo-terminal's byte stream is written for a screen: a progress bar
//! redraws one line with `\r`, a REPL repaints its prompt with column moves
//! and erases, colour codes wrap every other word. [`Transcript`] folds that
//! stream into the lines a person would read back — carriage returns and
//! backspaces overwrite, erase-in-line/-display and cursor moves apply,
//! every escape sequence that only styles or titles is dropped — using the
//! same `vte` grammar the screen emulator parses with, so the two views never
//! disagree about where a sequence ends.
//!
//! It is not a screen: lines are logical (never wrapped at the terminal's
//! width), content written while a program is on the **alternate screen** is
//! left to the screen view, and absolute cursor addressing is only
//! *noticed* ([`Transcript::screen_addressed`]) so the session can show the
//! screen instead for that stretch.
//!
//! Two readers take from it:
//!
//! - the **model** — [`Transcript::take_update`]: every line that is new or
//!   whose text changed since the previous look, in order — a prompt the
//!   model answered comes back with its answer echoed after it, and a
//!   progress bar redrawn in place comes back once, as it stands now, while
//!   the lines around it that did not change are not repeated;
//! - the **stream** — [`Transcript::take_committed`]: each line once the
//!   cursor has left it, for the running cell's tail and the interim-output
//!   file; [`Transcript::take_rest`] flushes the last line at exit.
//!
//! It also tells a **redrawn** line from a written one. The session cuts the
//! output into bursts ([`Transcript::new_burst`] — output close together in
//! time); a burst that changes the text an earlier one left on a line —
//! overwriting it after a `\r`, erasing it, extending it — redraws that
//! line. A line redrawn by two bursts since the program was last typed into
//! ([`Transcript::new_input`]) is **animated** — a progress bar, a spinner, a
//! counter — and never a prompt, whatever the cursor next to it looks like
//! ([`Transcript::cursor_line_animated`]).
//!
//! Bounded: at most [`MAX_RETAINED_LINES`] lines are kept (older unread ones
//! are counted into the next update's `omitted_lines`), and
//! [`MAX_LINE_CHARS`] columns of a line. Of a longer one — a line of JSON in
//! a server's log — its start and its latest end are held: the look shows
//! both around a mark that counts what is missing, and the stream has taken
//! what went.

/// How many lines a transcript keeps at most. Lines both readers have passed
/// are let go sooner (minus a small reach-back window a cursor-up redraw can
/// still land in); past this, the oldest are dropped and counted.
pub const MAX_RETAINED_LINES: usize = 2000;

/// The most of a single line that is held, in columns — a program writing a
/// megabyte with no newline costs a bounded line.
pub const MAX_LINE_CHARS: usize = 8192;

/// How much of a line longer than that is held from its start: a quarter, as
/// of a whole output (`pty::fold::HEAD_BYTES`).
const LINE_START: usize = MAX_LINE_CHARS / 4;

/// What the model is handed at a look: the lines new or changed since its
/// previous one, and how many unread lines were dropped by the retention cap
/// in between.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    /// The text — lines right-trimmed, blank lines at either end dropped.
    /// Empty when nothing changed since the previous look.
    pub text: String,
    /// Unread lines the retention cap let go before this look.
    pub omitted_lines: usize,
}

/// What a waiting call streams to the running cell
/// ([`Transcript::take_stream`]): `settled` text to append for good, and the
/// `live` rows that replace the ones it streamed last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stream {
    /// Lines drawn since the model's last look that scrolled out of the
    /// cursor's reach since the last take, each ending in `\n`.
    pub settled: String,
    /// The lines drawn since that look still in reach, as they stand — no
    /// trailing newline.
    pub live: String,
}

/// See the module docs.
pub struct Transcript {
    parser: super::parser::Parser,
    lines: Lines,
}

impl Default for Transcript {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Transcript {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transcript").finish_non_exhaustive()
    }
}

impl Transcript {
    #[must_use]
    pub fn new() -> Self {
        Self {
            parser: super::parser::Parser::default(),
            lines: Lines {
                reach: usize::from(super::screen::ROWS),
                ..Lines::default()
            },
        }
    }

    /// A transcript of output written to a **pipe** — a session with no
    /// terminal (`run_in_background` without `tty`). No terminal turned the
    /// program's `\n` into `\r\n` on the way (a TTY's `onlcr`), so a line
    /// feed here also returns to the left edge: VT's new-line mode. Read as
    /// a terminal's line feed, every line began where the one before it
    /// ended, and once that passed [`MAX_LINE_CHARS`] the newest lines were
    /// lost.
    #[must_use]
    pub fn for_pipe() -> Self {
        let mut transcript = Self::new();
        transcript.lines.new_line = true;
        transcript
    }

    /// Fold a chunk of the terminal's output in. Chunks may split anywhere —
    /// inside a UTF-8 character or an escape sequence — the parser carries
    /// the partial state to the next call.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.lines, bytes);
    }

    /// The model's look: every line that is new or changed since the
    /// previous look (see the module docs), marking them delivered.
    pub fn take_update(&mut self) -> Update {
        let lines = &mut self.lines;
        // A look consumes the addressing notice whether or not any text
        // changed — the session has shown the screen for that stretch.
        lines.addressed = false;
        lines.edited = false;
        if !lines.dirty && lines.omitted == 0 {
            return Update::default();
        }
        let mut changed = Vec::new();
        let start = lines.look.max(lines.first) - lines.first;
        for row in lines.rows.iter_mut().skip(start) {
            if !std::mem::take(&mut row.touched) {
                continue;
            }
            let text = row.text(&lines.marked);
            let hash = hash_of(&text);
            if row.delivered != Some(hash) {
                row.delivered = Some(hash);
                changed.push(text);
            }
        }
        lines.look = lines.row;
        lines.stream_from = lines.reach_top();
        lines.stream_started = false;
        lines.dirty = false;
        let omitted_lines = std::mem::take(&mut lines.omitted);
        lines.trim();
        Update {
            text: trim_blank_lines(&changed.join("\n")),
            omitted_lines,
        }
    }

    /// The lines the cursor has left since the previous call, each ending in
    /// `\n` — the append-only stream — and, of one longer than is held, what
    /// a redraw no longer reaches, while the cursor is on it still.
    pub fn take_committed(&mut self) -> String {
        let lines = &mut self.lines;
        lines.commit_left();
        lines.trim();
        std::mem::take(&mut lines.committed)
    }

    /// Everything the stream has not taken yet, the cursor's own line
    /// included — the final flush once the program has exited.
    pub fn take_rest(&mut self) -> String {
        let lines = &mut self.lines;
        let start = lines.commit.max(lines.first);
        let end = lines.end();
        lines.commit = end;
        let mut text = std::mem::take(&mut lines.committed);
        text.push_str(trim_trailing_blank_lines(&lines.render(start, end)));
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text
    }

    /// A transcript whose screen is `reach` rows tall — how far back the
    /// cursor can go to redraw a line, and so how much of the tail stays
    /// **live** in [`take_stream`](Self::take_stream). [`new`](Self::new)
    /// uses the session's own screen height.
    #[must_use]
    pub fn with_reach(reach: usize) -> Self {
        let mut transcript = Self::new();
        transcript.lines.reach = reach.max(1);
        transcript
    }

    /// The stream a waiting call shows while the next look builds up (see
    /// the module docs): the lines the program has drawn since the model's
    /// previous look, split at the screen's reach — `settled` the ones that
    /// scrolled out of it since the previous call, final and never streamed
    /// again, and `live` the ones still in reach, as they stand now. A line
    /// drawn back to the text that look was handed streams too: the look
    /// leaves it out, having nothing new to say about it, but the program is
    /// still drawing it — npm's spinner coming round to the frame the model
    /// saw — and a cell that dropped it emptied once a cycle. Taking it
    /// changes nothing the look will say.
    pub fn take_stream(&mut self) -> Stream {
        let lines = &mut self.lines;
        let end = lines.first + lines.rows.len();
        let top = lines.reach_top();
        let mut settled = String::new();
        let from = lines.stream_from.max(lines.look).max(lines.first);
        for index in from..top {
            let Some(text) = lines.rows[index - lines.first].drawn_text(&lines.marked) else {
                continue;
            };
            if !lines.stream_started && text.is_empty() {
                continue;
            }
            lines.stream_started = true;
            settled.push_str(&text);
            settled.push('\n');
        }
        lines.stream_from = lines.stream_from.max(top);
        let mut live: Vec<String> = (top.max(lines.first)..end)
            .filter_map(|index| lines.rows[index - lines.first].drawn_text(&lines.marked))
            .collect();
        if !lines.stream_started {
            let blank = live.iter().take_while(|text| text.is_empty()).count();
            live.drain(..blank);
        }
        while live.last().is_some_and(String::is_empty) {
            live.pop();
        }
        Stream {
            settled,
            live: live.join("\n"),
        }
    }

    /// Start a new burst: output from here on that changes a line an
    /// earlier burst wrote is a redraw of it (see the module docs).
    pub fn new_burst(&mut self) {
        self.lines.close_burst();
        self.lines.burst += 1;
    }

    /// The program was typed into: what it draws from here on answers the
    /// keys, so the redraws counted so far no longer say it is animating.
    pub fn new_input(&mut self) {
        self.new_burst();
        self.lines.epoch += 1;
        self.lines.drawn = false;
        self.lines.typed = Some(self.lines.row);
    }

    /// Has the program printed any **visible** text since it was last typed
    /// into ([`Transcript::new_input`]) — on either screen? A bare line
    /// break, spaces and escapes that draw nothing are no answer: sudo
    /// breaks the line the moment it has read a password, and says whether
    /// it was right only seconds later (`pty::session`).
    #[must_use]
    pub fn answered(&self) -> bool {
        self.lines.drawn
    }

    /// Is the line under the cursor **animated** — redrawn in place by at
    /// least [`ANIMATION_REDRAWS`] bursts since the program was last typed
    /// into? A progress bar or a spinner, never a prompt. Never on the
    /// alternate screen, which the lines do not follow.
    #[must_use]
    pub fn cursor_line_animated(&self) -> bool {
        let lines = &self.lines;
        if lines.alt {
            return false;
        }
        let Some(row) = lines
            .row
            .checked_sub(lines.first)
            .and_then(|at| lines.rows.get(at))
        else {
            return false;
        };
        let counted = if row.epoch == lines.epoch {
            row.redraws
        } else {
            0
        };
        let now = hash_of(&row.text(&lines.marked));
        let open = lines
            .burst_before
            .iter()
            .any(|&(index, before)| index == lines.row && before != now);
        counted + u32::from(open) >= ANIMATION_REDRAWS
    }

    /// The program wrote at the cursor above output it already reached.
    /// A status display updates earlier rows this way; merely parking the
    /// cursor above menu choices does not. Explicitly erased rows no longer
    /// extend the output, but a fresh trailing newline still does.
    #[must_use]
    pub fn redrew_above_output(&self) -> bool {
        let lines = &self.lines;
        !lines.alt
            && !lines.addressed
            && lines.last_written == Some(lines.row)
            && lines
                .rows
                .iter()
                .skip(lines.row.saturating_sub(lines.first) + 1)
                .any(|row| row.live_output)
    }

    /// A first, paused progress frame has not animated yet. A numeric
    /// percentage together with a bar or transfer rate provides evidence
    /// without rejecting questions that happen to contain a percentage.
    /// Only text before the cursor counts: a question may overwrite the
    /// start of a bar and leave its old suffix on the screen.
    #[must_use]
    pub fn cursor_line_progress(&self) -> bool {
        let lines = &self.lines;
        if lines.alt || lines.addressed {
            return false;
        }
        let Some(row) = lines
            .row
            .checked_sub(lines.first)
            .and_then(|at| lines.rows.get(at))
        else {
            return false;
        };
        let text = lines.marked.text(row.cells.iter().take(lines.col));
        let Some((prefix, percent)) = text
            .trim_end()
            .strip_suffix('%')
            .and_then(|text| text.rsplit_once(char::is_whitespace))
        else {
            return false;
        };
        if !percent.chars().all(|c| c.is_ascii_digit() || c == '.')
            || !percent
                .parse::<f64>()
                .is_ok_and(|n| (0.0..=100.0).contains(&n))
        {
            return false;
        }
        let bar = prefix
            .trim_end()
            .strip_suffix(']')
            .and_then(|text| text.rsplit_once('['))
            .is_some_and(|(_, bar)| {
                bar.chars().count() >= 2
                    && bar
                        .chars()
                        .all(|c| c.is_whitespace() || "#=-_><oOCc.|/\\░▒▓█━─".contains(c))
            });
        let rate = prefix.split_whitespace().any(|part| {
            ["B/s", "KiB/s", "MiB/s", "GiB/s", "kB/s", "MB/s", "GB/s"]
                .iter()
                .any(|unit| part.ends_with(unit))
        });
        bar || rate
    }

    /// The cursor: an absolute row and a column.
    #[must_use]
    pub fn cursor(&self) -> (usize, usize) {
        (self.lines.row, self.lines.col)
    }

    /// Hold the cursor's line until its caller recognizes an answer.
    /// Echo, line breaks and later logs do not answer a submitted REPL
    /// evaluation. A visible screen takeover does end the hold.
    pub fn hold_line(&mut self) {
        self.lines.held = Some(Held {
            row: self.lines.row,
            addressed: false,
        });
    }

    /// Is a line held by [`Transcript::hold_line`] still waiting for its
    /// answer?
    #[must_use]
    pub fn line_held(&self) -> bool {
        self.lines.held.is_some()
    }

    /// The cursor is still on the held line, where typed text echoes.
    #[must_use]
    pub fn cursor_on_held_line(&self) -> bool {
        self.lines
            .held
            .is_some_and(|held| held.row == self.lines.row)
    }

    /// Text before the cursor, preserving the spaces in a prompt.
    #[must_use]
    pub fn cursor_prefix(&self) -> String {
        let lines = &self.lines;
        lines
            .row
            .checked_sub(lines.first)
            .and_then(|at| lines.rows.get(at))
            .map(|row| lines.marked.text(row.cells.iter().take(lines.col)))
            .unwrap_or_default()
    }

    /// The retained line immediately above the cursor, without trailing blanks.
    #[must_use]
    pub fn previous_line(&self) -> Option<String> {
        self.lines
            .row
            .checked_sub(self.lines.first + 1)
            .and_then(|at| self.lines.rows.get(at))
            .map(|row| row.end(&self.lines.marked))
    }

    /// The lines above the cursor, the latest first and at most `most`,
    /// while it is on an empty line, where output that ended its line leaves
    /// it. None with text on the cursor's own line — a prompt, or a line
    /// being redrawn — or on the alternate screen.
    #[must_use]
    pub fn lines_above(&self, most: usize) -> Vec<String> {
        let lines = &self.lines;
        let Some(at) = lines.row.checked_sub(lines.first) else {
            return Vec::new();
        };
        let written = lines
            .rows
            .get(at)
            .is_some_and(|row| !row.text(&lines.marked).is_empty());
        if lines.alt || lines.col != 0 || written {
            return Vec::new();
        }
        lines
            .rows
            .iter()
            .take(at)
            .rev()
            .take(most)
            .map(|row| row.end(&lines.marked))
            .collect()
    }

    /// The caller recognized an answer to its held line.
    pub fn release_line(&mut self) {
        self.lines.held = None;
    }

    /// Is the program on the alternate screen (a full-screen program's
    /// canvas) right now?
    #[must_use]
    pub fn in_alt_screen(&self) -> bool {
        self.lines.alt
    }

    /// Has the program addressed the screen absolutely — moved the cursor to
    /// a row, cleared the display, set a scroll region — since the previous
    /// look? The lines are then a poor record, and the session shows the
    /// screen instead.
    #[must_use]
    pub fn screen_addressed(&self) -> bool {
        self.lines.addressed
    }

    /// Has the program **edited what it already wrote** since the previous
    /// look — moved the cursor back over it or up and down (a backspace, a
    /// relative or column move, a saved cursor), or inserted and deleted
    /// characters in it? Writing on, returns, line feeds and tabs, and the
    /// erases a progress bar redraws with, are plain output. What decides
    /// whether a program that drew on the main screen still shows its
    /// screen (`pty::session`): a full-screen program redraws in place, an
    /// ordinary command writes lines.
    #[must_use]
    pub fn edited_in_place(&self) -> bool {
        self.lines.edited
    }
}

/// `text` without the blank lines a trailing newline (or an erased tail)
/// leaves at its end.
fn trim_trailing_blank_lines(text: &str) -> &str {
    text.trim_end_matches(['\n', ' '])
}

/// `text` without blank lines at either end — a look's lines are what
/// changed, and a blank line opening them says nothing.
fn trim_blank_lines(text: &str) -> String {
    trim_trailing_blank_lines(text.trim_start_matches('\n')).to_string()
}

/// A line's text, reduced to what a look compares it by.
fn hash_of(text: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::hash::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// The right half of a wide character: the column it covers, holding no
/// character of its own. A NUL can never be printed (it reaches `execute`,
/// not `print`), so it cannot collide with real content.
const WIDE_PAD: char = '\0';

/// How many lines above both readers' cursors stay retained, so a cursor-up
/// redraw (a multi-line progress display, a REPL repainting a wrapped input)
/// still has the lines it means to land on.
const REACH_BACK_LINES: usize = 64;

/// A tab stop every this many columns — a terminal's default.
const TAB_WIDTH: usize = 8;

/// How many bursts must redraw a line, since the program was last typed
/// into, before it counts as animated: one is a prompt redrawn once (a menu
/// answering a key, a REPL repainting after a terminal query), two is a
/// pattern.
pub const ANIMATION_REDRAWS: u32 = 2;

/// One line: its columns, and what the model and the animation count know
/// about it.
#[derive(Default)]
struct Row {
    /// One `char` per column ([`WIDE_PAD`] for a wide character's right half,
    /// a stand-in for one with marks, [`Marked`]).
    cells: Vec<char>,
    /// What it lacks, being longer than is held ([`Lines::slide`]).
    cut: Option<Cut>,
    /// Reached by printed text or a line feed and not subsequently erased.
    /// Allocation alone is not output: collapsed menus retain blank rows.
    live_output: bool,
    /// Created or edited since the model's last look — its text may differ
    /// from what the model was handed.
    touched: bool,
    /// The text the model was last handed for this line, hashed — `None`
    /// until a look delivers it.
    delivered: Option<u64>,
    /// The burst that last edited it, so its text from before that burst is
    /// kept once.
    edited_in: Option<u64>,
    /// Bursts that redrew it, counted in the typing epoch `epoch`.
    redraws: u32,
    epoch: u64,
}

/// Characters that a line longer than is held let go of, after its first
/// [`LINE_START`] columns.
#[derive(Clone, Copy)]
struct Cut {
    chars: usize,
    /// The stream has them, and the line's start: all it lacks is the end.
    streamed: bool,
    /// The program went back before them, and is drawing the line again.
    redrawn: bool,
}

impl Row {
    /// A line the output just reached — news for the next look.
    fn new_line() -> Self {
        Self {
            touched: true,
            ..Self::default()
        }
    }

    /// Its text: wide-character halves dropped, right-trimmed — and where
    /// characters were let go of, a line of its own that counts them.
    fn text(&self, marked: &Marked) -> String {
        self.start(marked) + &self.end(marked)
    }

    /// Its text up to where characters were let go of, and the line that
    /// counts them — nothing where none were.
    fn start(&self, marked: &Marked) -> String {
        let Some(cut) = self.cut else {
            return String::new();
        };
        let start = marked.text(&self.cells[..self.cut_at()]);
        format!("{start}\n{}\n", super::fold::cut_mark(0, cut.chars, None))
    }

    /// Its text from there on — all of it where none were.
    fn end(&self, marked: &Marked) -> String {
        let from = self.cut.map_or(0, |_| self.cut_at());
        let text = marked.text(&self.cells[from..]);
        text.trim_end().to_string()
    }

    /// What the stream lacks of it.
    fn unstreamed(&self, marked: &Marked) -> String {
        if self.cut.is_some_and(|cut| cut.streamed) {
            self.end(marked)
        } else {
            self.text(marked)
        }
    }

    /// Where its characters are let go of: past its start, and past a wide
    /// character that ends there.
    fn cut_at(&self) -> usize {
        let at = LINE_START.min(self.cells.len());
        at + usize::from(self.cells.get(at) == Some(&WIDE_PAD))
    }

    /// Its text if the program has drawn on it since the model's last look
    /// — what the running cell streams ([`Transcript::take_stream`]): the
    /// line as it stands, even when it reads as it did at that look. A
    /// spinner cycling back to the frame the model was handed is a line
    /// still being drawn, and the next look leaving it out (it carries only
    /// what changed) is no reason to blank it on screen.
    fn drawn_text(&self, marked: &Marked) -> Option<String> {
        self.touched.then(|| self.text(marked))
    }
}

/// The characters drawn with marks that take no column of their own — an
/// accent written after its letter, as a Mac spells a file's name, the vowel
/// signs of Thai and Hindi, the joiner in `👩‍💻`. A cell holds one `char`: for
/// one of these it holds a stand-in, and this what that stands for.
#[derive(Default)]
struct Marked {
    texts: Vec<std::sync::Arc<str>>,
    known: std::collections::HashMap<std::sync::Arc<str>, char>,
}

/// The first of the stand-ins: the last private-use plane, whose 65,534
/// characters no program is expected to print. One that is printed gets a
/// stand-in like any other.
const FIRST_STAND_IN: char = '\u{100000}';
const LAST_STAND_IN: char = '\u{10FFFD}';

/// The most a character is given marks for, in bytes: more than any script
/// needs, and an end to text that stacks them for show.
const MARKED_MAX_BYTES: usize = 64;

impl Marked {
    /// What a cell holds for `text`, a character and its marks — `None` when
    /// it is too long, or there is no stand-in left.
    fn stand_in(&mut self, text: &str) -> Option<char> {
        if let Some(&known) = self.known.get(text) {
            return Some(known);
        }
        let next = u32::try_from(self.texts.len()).ok()?;
        let next = char::from_u32(u32::from(FIRST_STAND_IN) + next)?;
        if next > LAST_STAND_IN || text.len() > MARKED_MAX_BYTES {
            return None;
        }
        let text: std::sync::Arc<str> = text.into();
        self.texts.push(std::sync::Arc::clone(&text));
        self.known.insert(text, next);
        Some(next)
    }

    /// The characters in a stretch of a row.
    fn text<'c>(&self, cells: impl IntoIterator<Item = &'c char>) -> String {
        let mut text = String::new();
        for &cell in cells {
            if cell == WIDE_PAD {
                continue;
            }
            let stands_for = u32::from(cell)
                .checked_sub(u32::from(FIRST_STAND_IN))
                .and_then(|at| self.texts.get(at as usize));
            match stands_for {
                Some(marked) => text.push_str(marked),
                None => text.push(cell),
            }
        }
        text
    }
}

/// A line held for its answer ([`Transcript::hold_line`]).
#[derive(Clone, Copy)]
struct Held {
    /// Its row (absolute).
    row: usize,
    /// Absolute addressing since it was held: what is drawn next answers
    /// it, wherever the lines put it.
    addressed: bool,
}

/// The line model the parser drives: rows addressed absolutely (`first` is
/// the absolute index of `rows[0]`), the two readers' cursors, and the
/// bursts that tell a redrawn line from a written one.
#[derive(Default)]
struct Lines {
    rows: std::collections::VecDeque<Row>,
    /// What the rows' stand-ins stand for.
    marked: Marked,
    /// The absolute index of `rows[0]` — how many rows were let go before it.
    first: usize,
    /// The cursor: an absolute row and a column.
    row: usize,
    col: usize,
    /// The row written with visible text since the last vertical move.
    /// Returning to an old insertion point without writing is not a redraw.
    last_written: Option<usize>,
    /// A saved cursor (`ESC 7`, `CSI s`, entering the alternate screen).
    saved: Option<(usize, usize)>,
    /// The model's cursor: no row before it has anything the model has not
    /// been handed — the cursor's row at the last look, or the first row
    /// touched since, if that is earlier.
    look: usize,
    /// The stream's cursor: the first row not yet taken.
    commit: usize,
    /// What the stream takes next: the rows before `commit` and, of the one
    /// there, what was let go of.
    committed: String,
    /// Did any content change since the model's last look?
    dirty: bool,
    /// Rows the model had not read that the retention cap let go.
    omitted: usize,
    /// On the alternate screen — content is the screen view's alone.
    alt: bool,
    /// Absolute addressing seen since the last look.
    addressed: bool,
    /// An edit in place seen since the last look
    /// ([`Transcript::edited_in_place`]).
    edited: bool,
    /// The current burst ([`Transcript::new_burst`]).
    burst: u64,
    /// The rows the current burst has edited that held text before it, with
    /// that text hashed — what closing the burst compares against.
    burst_before: Vec<(usize, u64)>,
    /// The typing epoch ([`Transcript::new_input`]).
    epoch: u64,
    /// Visible text was printed since the program was last typed into
    /// ([`Transcript::answered`]).
    drawn: bool,
    /// A line waiting for its answer ([`Transcript::hold_line`]).
    held: Option<Held>,
    /// The screen's height: the cursor reaches back no further, so a row
    /// above the last `reach` rows can never change again.
    reach: usize,
    /// The stream's cursor ([`Transcript::take_stream`]): the first row it
    /// has not settled yet.
    stream_from: usize,
    /// The stream has settled a line since the last look — from then on a
    /// blank line is part of the text, not a gap leading it.
    stream_started: bool,
    /// The character sets — a box drawn in DEC line drawing reads as one
    /// ([`super::charset`]).
    charsets: super::charset::Charsets,
    /// Insert mode (IRM): a character pushes the rest of the line right.
    insert: bool,
    /// The last character printed — what REP (`CSI n b`) writes again.
    last: Option<char>,
    /// How many blanks were printed last, with nothing else since.
    blanks: usize,
    /// The row where the program was last typed into: its echo's.
    typed: Option<usize>,
    /// A line feed also returns to the left edge (new-line mode) — output
    /// that went through a pipe ([`Transcript::for_pipe`]).
    new_line: bool,
}

impl Lines {
    /// One past the last retained row (the cursor's row always exists).
    fn end(&self) -> usize {
        (self.first + self.rows.len()).max(self.row + 1)
    }

    /// The first row still in the cursor's reach — the top of the screen,
    /// counted back from the last row.
    fn reach_top(&self) -> usize {
        (self.first + self.rows.len())
            .saturating_sub(self.reach)
            .max(self.first)
    }

    /// Make sure row `index` (absolute) exists, creating it — and any rows
    /// before it — as new lines.
    fn ensure(&mut self, index: usize) {
        while self.first + self.rows.len() <= index {
            self.look = self.look.min(self.first + self.rows.len());
            self.rows.push_back(Row::new_line());
            self.dirty = true;
        }
    }

    /// The cursor's row, to edit ([`edit_row`](Self::edit_row)).
    fn edit(&mut self) -> &mut Vec<char> {
        self.edit_row(self.row);
        self.draw_again();
        &mut self.rows[self.row - self.first].cells
    }

    /// The cursor's line is about to change where it is. Of one that lacks
    /// characters the stream has begun: with the cursor back before them the
    /// program is drawing the line again, so the stream ends the line as it
    /// was. Where the new drawing gets to them, the old one has no more to
    /// say.
    fn draw_again(&mut self) {
        let row = &mut self.rows[self.row - self.first];
        let at = row.cut_at();
        let Some(cut) = &mut row.cut else {
            return;
        };
        if self.col < at {
            cut.redrawn = true;
            self.end_streamed(self.row);
        } else if cut.redrawn && self.col <= at + 1 {
            row.cells.truncate(self.col);
            row.cut = None;
        }
    }

    /// The line in row `index` (absolute) that the stream has begun is about
    /// to be another: end it as it stands.
    fn end_streamed(&mut self, index: usize) {
        let row = &mut self.rows[index - self.first];
        let begun = row
            .cut
            .as_mut()
            .is_some_and(|cut| std::mem::take(&mut cut.streamed));
        if begun && index >= self.commit {
            self.committed.push_str(&row.end(&self.marked));
            self.committed.push('\n');
        }
    }

    /// What the line in row `index` (absolute) lacks is erased with what is
    /// around it.
    fn drop_cut(&mut self, index: usize) {
        self.end_streamed(index);
        self.rows[index - self.first].cut = None;
    }

    /// Row `index` (absolute), to edit: created when missing, its text from
    /// before this burst kept the first time the burst edits it, and marked
    /// for the next look.
    fn edit_row(&mut self, index: usize) -> &mut Vec<char> {
        self.ensure(index);
        self.look = self.look.min(index);
        self.dirty = true;
        let row = &mut self.rows[index - self.first];
        row.touched = true;
        if row.edited_in != Some(self.burst) {
            row.edited_in = Some(self.burst);
            let before = row.text(&self.marked);
            if !before.is_empty() {
                self.burst_before.push((index, hash_of(&before)));
            }
        }
        &mut row.cells
    }

    /// Close the current burst: every line it changed from the text an
    /// earlier burst left there counts one more redraw.
    fn close_burst(&mut self) {
        for (index, before) in std::mem::take(&mut self.burst_before) {
            let Some(row) = index
                .checked_sub(self.first)
                .and_then(|at| self.rows.get_mut(at))
            else {
                continue;
            };
            if hash_of(&row.text(&self.marked)) != before {
                if row.epoch != self.epoch {
                    row.epoch = self.epoch;
                    row.redraws = 0;
                }
                row.redraws += 1;
            }
        }
    }

    /// The rows the cursor has left go to the stream.
    fn commit_left(&mut self) {
        let start = self.commit.max(self.first);
        if start < self.row {
            let left = self.render(start, self.row);
            self.committed.push_str(&left);
            self.committed.push('\n');
            self.commit = self.row;
        }
    }

    /// Rows `start..end` (absolute) as text the stream has not taken, joined
    /// by newlines.
    fn render(&self, start: usize, end: usize) -> String {
        let mut out = String::new();
        for absolute in start..end {
            if absolute > start {
                out.push('\n');
            }
            if let Some(row) = absolute
                .checked_sub(self.first)
                .and_then(|index| self.rows.get(index))
            {
                out.push_str(&row.unstreamed(&self.marked));
            }
        }
        out
    }

    /// The cursor's line is as long as is held of one: let go of the older
    /// half of what follows its start, once the stream has it. `false` where
    /// the cursor was only moved there, past the end of the line.
    fn slide(&mut self) -> bool {
        let at = self.row.saturating_sub(self.first);
        let Some(row) = self.rows.get(at) else {
            return false;
        };
        if row.cells.len() < self.col {
            return false;
        }
        let from = row.cut_at();
        // By whole tab stops, so that those to come stay where they are —
        // unless each of a few near the half is in the middle of a character.
        let half = from + (MAX_LINE_CHARS - from) / 2 / TAB_WIDTH * TAB_WIDTH;
        let to = (half..half + 8 * TAB_WIDTH)
            .step_by(TAB_WIDTH)
            .find(|&to| row.cells[to] != WIDE_PAD)
            .unwrap_or(half + 1);
        let streamed = self.row >= self.commit;
        if streamed {
            self.commit_left();
            let row = &self.rows[at];
            let lacks = match row.cut {
                None => 0..to,
                Some(cut) => {
                    if !cut.streamed {
                        self.committed.push_str(&row.start(&self.marked));
                    }
                    from..to
                }
            };
            self.committed
                .push_str(&self.marked.text(&row.cells[lacks]));
        }
        let row = &mut self.rows[at];
        let taken = self.marked.text(&row.cells[from..to]).chars().count();
        row.cut = Some(Cut {
            chars: row.cut.map_or(0, |cut| cut.chars) + taken,
            streamed,
            redrawn: false,
        });
        row.cells.drain(from..to);
        self.col -= to - from;
        true
    }

    /// Let go of what nobody can read any more, and of the oldest rows past
    /// the retention cap (counting the ones the model had not read).
    fn trim(&mut self) {
        let floor = self
            .look
            .min(self.commit)
            .min(self.row)
            .saturating_sub(REACH_BACK_LINES);
        while self.first < floor && !self.rows.is_empty() {
            self.pop_front();
        }
        while self.rows.len() > MAX_RETAINED_LINES {
            self.pop_front();
        }
    }

    fn pop_front(&mut self) {
        if self.rows.pop_front().is_some_and(|row| row.touched) {
            self.omitted += 1;
        }
        self.first += 1;
        self.look = self.look.max(self.first);
        self.commit = self.commit.max(self.first);
        self.stream_from = self.stream_from.max(self.first);
        self.row = self.row.max(self.first);
        if let Some((row, _)) = &mut self.saved {
            *row = (*row).max(self.first);
        }
    }

    /// Put `c` at the cursor, the way a terminal does: overwrite, pad a gap
    /// with spaces, blank the other half of any wide character it lands on.
    fn put(&mut self, c: char) {
        use unicode_width::UnicodeWidthChar as _;
        let width = c.width().unwrap_or(0);
        if width == 0 {
            self.mark(c);
            return;
        }
        if self.col + width > MAX_LINE_CHARS && !self.slide() {
            return;
        }
        let c = if (FIRST_STAND_IN..=LAST_STAND_IN).contains(&c) {
            self.marked
                .stand_in(c.encode_utf8(&mut [0; 4]))
                .unwrap_or(char::REPLACEMENT_CHARACTER)
        } else {
            c
        };
        let col = self.col;
        let row = self.edit();
        if row.len() < col + width {
            row.resize(col + width, ' ');
        }
        split_wide_at(row, col);
        split_wide_at(row, col + width - 1);
        row[col] = c;
        if width == 2 {
            row[col + 1] = WIDE_PAD;
        }
        self.col += width;
        if !c.is_whitespace() {
            self.last_written = Some(self.row);
            self.rows[self.row - self.first].live_output = true;
        }
        self.dirty = true;
    }

    /// Put `mark`, which takes no column, on the character before the cursor.
    /// With none there it has nothing to sit on, and is dropped.
    fn mark(&mut self, mark: char) {
        let row = self
            .row
            .checked_sub(self.first)
            .and_then(|at| self.rows.get(at));
        let Some((row, before)) = row.zip(self.col.checked_sub(1)) else {
            return;
        };
        let wide = row.cells.get(before) == Some(&WIDE_PAD);
        let before = before.saturating_sub(usize::from(wide));
        let Some(cell) = row.cells.get(before) else {
            return;
        };
        let mut text = self.marked.text([cell]);
        text.push(mark);
        if let Some(marked) = self.marked.stand_in(&text) {
            self.edit()[before] = marked;
        }
    }

    /// A tab: on to the next stop, over what is written there. Past the end
    /// of the line it leaves blanks, as the character after it would.
    fn tab(&mut self) {
        let next = |col: usize| (col / TAB_WIDTH + 1) * TAB_WIDTH;
        if next(self.col) > MAX_LINE_CHARS {
            self.slide();
        }
        let stop = next(self.col).min(MAX_LINE_CHARS);
        self.ensure(self.row);
        let cells = &mut self.rows[self.row - self.first].cells;
        if (self.col..stop).contains(&cells.len()) {
            cells.resize(stop, ' ');
        }
        self.col = stop;
    }

    /// A carriage return: back to the start of the line — but two are to that
    /// of a row, which a shell with a line editor got to by writing past the
    /// end of the one before it. Neither is one in a pipe, which has no rows.
    fn carriage_return(&mut self) {
        let columns = usize::from(super::screen::COLUMNS);
        if self.new_line {
            self.col = 0;
        } else if self.blanks.abs_diff(columns) <= 1
            && let Some(end) = self.col.checked_sub(columns)
            && end > 0
        {
            // Before a prompt, zsh and fish make sure of a line of their own:
            // a mark and blanks, a row wide, end on the next row where the
            // output before them left its line open. It stays, less the mark.
            self.edit().truncate(end);
            self.line_feed();
            self.col = 0;
        } else if self.typed == Some(self.row) && self.col > columns && self.col % columns == 1 {
            // The echo of a long command: zsh gets to the next row by
            // writing one character there.
            self.col -= 1;
        } else {
            self.col = 0;
        }
    }

    /// Write `c` at the cursor — in insert mode after making room for it.
    fn write(&mut self, c: char) {
        use unicode_width::UnicodeWidthChar as _;
        if self.insert {
            self.insert_blanks(c.width().unwrap_or(0));
        }
        self.put(c);
    }

    /// A line feed: down one row, creating it at the end — and, now that a
    /// row may have been added, the retention cap applied.
    fn line_feed(&mut self) {
        self.last_written = None;
        self.row += 1;
        self.ensure(self.row);
        self.rows[self.row - self.first].live_output = true;
        self.trim();
    }

    /// Move the cursor `n` rows up (negative) or down, never above the first
    /// retained row nor below the last.
    fn move_rows(&mut self, delta: isize) {
        let last = self.end() - 1;
        let target = self.row.saturating_add_signed(delta);
        let row = target.clamp(self.first, last);
        if row != self.row {
            self.last_written = None;
        }
        self.row = row;
    }

    /// Erase in line: 0 cursor→end, 1 start→cursor, 2 the whole line.
    fn erase_in_line(&mut self, mode: u16) {
        let col = self.col;
        self.edit_row(self.row);
        // What was let go of is erased with what is around it.
        let at = self.rows[self.row - self.first].cut_at();
        if match mode {
            0 => col <= at,
            1 => col >= at,
            _ => true,
        } {
            self.drop_cut(self.row);
        }
        let row = self.edit();
        match mode {
            0 => {
                split_wide_at(row, col);
                row.truncate(col);
            }
            1 => {
                let upto = (col + 1).min(row.len());
                split_wide_at(row, col);
                row[..upto].fill(' ');
            }
            _ => row.clear(),
        }
        self.discard_erased_output();
        self.dirty = true;
    }

    /// An erase can leave a retained row with no output on it. Keep this
    /// separate from allocation: a fresh newline is still a live boundary.
    fn discard_erased_output(&mut self) {
        let row = &mut self.rows[self.row - self.first];
        if row
            .cells
            .iter()
            .all(|c| c.is_whitespace() || *c == WIDE_PAD)
        {
            row.live_output = false;
        }
    }

    /// Erase in display. Only "cursor to the end" is a line edit here (a REPL
    /// clearing below its redrawn prompt, a menu about to redraw its
    /// options) — the lines below go blank, as they do on a screen, so what
    /// is drawn there again is compared with what was there; "start to
    /// cursor" blanks the line up to the cursor; the rest clear the
    /// *screen*, which is the screen view's business.
    fn erase_in_display(&mut self, mode: u16) {
        match mode {
            0 => {
                self.erase_in_line(0);
                for index in self.row + 1..self.first + self.rows.len() {
                    self.edit_row(index);
                    self.drop_cut(index);
                    let row = &mut self.rows[index - self.first];
                    row.cells.clear();
                    row.live_output = false;
                }
            }
            1 => self.erase_in_line(1),
            _ => self.addressed = true,
        }
        self.dirty = true;
    }

    /// Delete `n` characters at the cursor, pulling the rest of the line left.
    fn delete_chars(&mut self, n: usize) {
        let col = self.col;
        let row = self.edit();
        if col < row.len() {
            split_wide_at(row, col);
            let end = (col + n).min(row.len());
            split_wide_at(row, end);
            row.drain(col..end);
            self.dirty = true;
            self.discard_erased_output();
        }
    }

    /// Insert `n` blanks at the cursor, pushing the rest of the line right.
    fn insert_blanks(&mut self, n: usize) {
        let col = self.col;
        let row = self.edit();
        if col < row.len() {
            split_wide_at(row, col);
            let n = n.min(MAX_LINE_CHARS.saturating_sub(row.len()));
            row.splice(col..col, std::iter::repeat_n(' ', n));
            self.dirty = true;
        }
    }

    /// Blank `n` characters from the cursor, in place.
    fn erase_chars(&mut self, n: usize) {
        let col = self.col;
        let row = self.edit();
        if col < row.len() {
            let end = (col + n).min(row.len());
            split_wide_at(row, col);
            split_wide_at(row, end.saturating_sub(1));
            row[col..end].fill(' ');
            self.dirty = true;
            self.discard_erased_output();
        }
    }

    fn save_cursor(&mut self) {
        self.saved = Some((self.row, self.col));
    }

    fn restore_cursor(&mut self) {
        if let Some((row, col)) = self.saved {
            if row.max(self.first) != self.row {
                self.last_written = None;
            }
            self.row = row.max(self.first);
            self.col = col;
        }
    }

    /// Absolute addressing: the screen view's to follow, and — for a held
    /// line — what is drawn after it answers the line wherever the lines put
    /// it ([`Transcript::hold_line`]).
    fn address(&mut self) {
        self.addressed = true;
        if let Some(held) = &mut self.held {
            held.addressed = true;
        }
    }

    /// Visible text after a screen takeover ends the hold. Ordinary output
    /// may be a diagnostic while the same evaluation keeps running.
    fn drew_visible(&mut self) {
        if let Some(held) = self.held
            && (self.alt || held.addressed)
        {
            self.held = None;
        }
    }

    /// DECSET/DECRST: only the alternate-screen modes matter here — 1049
    /// saves the cursor on the way in and restores it on the way out, like
    /// the terminal it describes.
    fn private_mode(&mut self, params: &vte::Params, set: bool) {
        for mode in params.iter().filter_map(|p| p.first().copied()) {
            if matches!(mode, 1049 | 1047 | 47) {
                if set && !self.alt {
                    if mode == 1049 {
                        self.save_cursor();
                    }
                    self.alt = true;
                } else if !set && self.alt {
                    self.alt = false;
                    if mode == 1049 {
                        self.restore_cursor();
                    }
                }
            }
        }
    }
}

/// If column `col` of `row` is half of a wide character, blank both halves —
/// what a terminal does when something is written over one of them.
fn split_wide_at(row: &mut [char], col: usize) {
    let Some(&cell) = row.get(col) else {
        return;
    };
    if cell == WIDE_PAD {
        row[col] = ' ';
        if col > 0 {
            row[col - 1] = ' ';
        }
    } else if row.get(col + 1) == Some(&WIDE_PAD) {
        row[col] = ' ';
        row[col + 1] = ' ';
    }
}

/// The first parameter of a sequence, or `default` when absent or zero —
/// the ECMA-48 rule for counts and positions.
fn first_param(params: &vte::Params, default: u16) -> u16 {
    match params.iter().next().and_then(|p| p.first().copied()) {
        None | Some(0) => default,
        Some(n) => n,
    }
}

impl vte::Perform for Lines {
    fn print(&mut self, c: char) {
        let c = self.charsets.map(c);
        self.last = Some(c);
        self.blanks = if c == ' ' { self.blanks + 1 } else { 0 };
        self.drawn |= !c.is_whitespace();
        if !c.is_whitespace() {
            self.drew_visible();
        }
        if !self.alt {
            self.write(c);
        }
    }

    fn execute(&mut self, byte: u8) {
        if self.charsets.execute(byte) || self.alt {
            return;
        }
        match byte {
            b'\n' | 0x0b | 0x0c => {
                if self.new_line {
                    self.col = 0;
                }
                self.line_feed();
            }
            b'\r' => self.carriage_return(),
            0x08 => {
                self.col = self.col.saturating_sub(1);
                self.edited = true;
            }
            b'\t' => self.tab(),
            _ => {}
        }
        self.blanks = 0;
    }

    fn csi_dispatch(
        &mut self,
        params: &vte::Params,
        intermediates: &[u8],
        _ignore: bool,
        action: char,
    ) {
        self.blanks = 0;
        if intermediates.first() == Some(&b'?') {
            match action {
                'h' => self.private_mode(params, true),
                'l' => self.private_mode(params, false),
                _ => {}
            }
            return;
        }
        if self.alt || !intermediates.is_empty() {
            return;
        }
        let n = usize::from(first_param(params, 1));
        if matches!(
            action,
            'G' | '`' | 'C' | 'a' | 'D' | 'A' | 'B' | 'e' | 'E' | 'F' | 'P' | '@' | 'X' | 's' | 'u'
        ) {
            self.edited = true;
        }
        match action {
            // REP: the last character, `n` times more.
            'b' => {
                if let Some(c) = self.last {
                    self.drawn |= !c.is_whitespace();
                    for _ in 0..n.min(MAX_LINE_CHARS) {
                        self.write(c);
                    }
                    if !c.is_whitespace() {
                        self.drew_visible();
                    }
                }
            }
            // Insert mode (IRM, mode 4) on or off.
            'h' | 'l' if params.iter().any(|p| p.first() == Some(&4)) => {
                self.insert = action == 'h';
            }
            'K' => self.erase_in_line(first_param(params, 0)),
            'J' => self.erase_in_display(first_param(params, 0)),
            'G' | '`' => self.col = n - 1,
            'C' | 'a' => self.col = (self.col + n).min(MAX_LINE_CHARS),
            'D' => self.col = self.col.saturating_sub(n),
            'A' => self.move_rows(-(n as isize)),
            'B' | 'e' => self.move_rows(n as isize),
            'E' => {
                self.move_rows(n as isize);
                self.col = 0;
            }
            'F' => {
                self.move_rows(-(n as isize));
                self.col = 0;
            }
            'H' | 'f' => {
                // Absolute addressing: the column still applies to the
                // line in hand, the row is the screen view's to honour.
                let col = params
                    .iter()
                    .nth(1)
                    .and_then(|p| p.first().copied())
                    .filter(|&c| c > 0)
                    .unwrap_or(1);
                self.col = usize::from(col) - 1;
                self.address();
            }
            'd' | 'r' | 'S' | 'T' | 'L' | 'M' => self.address(),
            'P' => self.delete_chars(n),
            '@' => self.insert_blanks(n),
            'X' => self.erase_chars(n),
            's' => self.save_cursor(),
            'u' => self.restore_cursor(),
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        self.blanks = 0;
        if let [slot] = intermediates
            && self.charsets.designate(*slot, byte)
        {
            return;
        }
        if byte == b'c' && intermediates.is_empty() {
            self.charsets = super::charset::Charsets::default();
            self.insert = false;
        }
        if self.alt || !intermediates.is_empty() {
            return;
        }
        if matches!(byte, b'7' | b'8' | b'M') {
            self.edited = true;
        }
        match byte {
            b'7' => self.save_cursor(),
            b'8' => self.restore_cursor(),
            b'M' => self.move_rows(-1),
            b'D' => self.line_feed(),
            b'E' => {
                self.col = 0;
                self.line_feed();
            }
            b'c' => {
                self.address();
                self.col = 0;
                self.line_feed();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fed(bytes: &[u8]) -> Transcript {
        let mut t = Transcript::new();
        t.feed(bytes);
        t
    }

    fn update(bytes: &[u8]) -> String {
        fed(bytes).take_update().text
    }

    #[test]
    fn only_visible_text_after_input_answers_it() {
        let mut t = fed(b"Password: ");
        t.new_input();
        assert!(!t.answered());
        // sudo's bare line break, and escapes that draw nothing.
        t.feed(b"\r\n\x1b[0m\x1b[?25h\t ");
        assert!(!t.answered());
        t.feed(b"Sorry, try again.\r\n");
        assert!(t.answered());
        t.new_input();
        assert!(!t.answered(), "new keys wait for an answer of their own");
        // A full-screen program's drawing answers too.
        t.feed(b"\x1b[?1049hq");
        assert!(t.answered());
    }

    #[test]
    fn the_lines_above_an_empty_line_read_back_latest_first() {
        assert_eq!(fed(b"a\r\n\r\nb\r\n").lines_above(5), ["b", "", "a"]);
        assert_eq!(fed(b"a\r\nb\r\n").lines_above(1), ["b"]);
        let none: [&str; 0] = [];
        assert_eq!(fed(b"").lines_above(5), none);
        // A line under the cursor is what the screen is at, not those above.
        assert_eq!(fed(b"a\r\nb> ").lines_above(5), none);
        assert_eq!(fed(b"a\r\n 40%\r").lines_above(5), none, "being redrawn");
        assert_eq!(fed(b"a?\r\n\x1b[?1049h").lines_above(5), none, "a screen");
    }

    #[test]
    fn plain_lines_read_back_as_lines() {
        assert_eq!(update(b"hello\r\nworld\r\n"), "hello\nworld");
    }

    #[test]
    fn a_pipes_line_feed_starts_the_next_line_at_the_left_edge() {
        // `python3 -m http.server` in the background: no terminal turned its
        // `\n` into `\r\n`, and read as a terminal's line feed each line
        // began where the one before it ended.
        let mut t = Transcript::for_pipe();
        t.feed(b"\"GET / HTTP/1.1\" 200 -\nServing HTTP ...\n\nexiting.\n");
        assert_eq!(
            t.take_update().text,
            "\"GET / HTTP/1.1\" 200 -\nServing HTTP ...\n\nexiting."
        );
        t.feed(b"a\x0bb\x0cc\r\n");
        assert_eq!(t.take_update().text, "a\nb\nc", "VT and FF feed lines too");
        // A terminal's line feed keeps the column, as ever.
        assert_eq!(update(b"ab\ncd\r\n"), "ab\n  cd");
    }

    #[test]
    fn a_carriage_return_overwrites_so_a_progress_bar_keeps_its_last_state() {
        assert_eq!(
            update(b"Downloading 10%\rDownloading 50%\rDownloading 100%\r\ndone\r\n"),
            "Downloading 100%\ndone"
        );
    }

    #[test]
    fn a_shorter_overwrite_keeps_the_rest_of_the_line_unless_erased() {
        assert_eq!(update(b"abcdef\rxy\r\n"), "xycdef", "a terminal's own rule");
        assert_eq!(update(b"abcdef\rxy\x1b[K\r\n"), "xy");
        assert_eq!(update(b"abcdef\x1b[3D\x1b[1K\r\n"), "    ef");
        assert_eq!(update(b"abcdef\x1b[2K\rz\r\n"), "z");
    }

    #[test]
    fn backspace_steps_back_over_what_it_overwrites() {
        assert_eq!(update(b"abc\x08\x08XY\r\n"), "aXY");
        // `man`'s overstrike bold: the letter, a backspace, the letter again.
        assert_eq!(update(b"N\x08NA\x08AM\x08ME\x08E\r\n"), "NAME");
    }

    #[test]
    fn colour_titles_and_hyperlinks_vanish() {
        assert_eq!(update(b"\x1b[1;31mred\x1b[0m plain\r\n"), "red plain");
        assert_eq!(update(b"\x1b]0;my title\x07text\r\n"), "text");
        assert_eq!(
            update(b"\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\\r\n"),
            "link"
        );
        assert_eq!(update(b"\x1bP1$r0m\x1b\\after\r\n"), "after", "a DCS reply");
    }

    #[test]
    fn a_node_style_prompt_redraw_reads_as_the_prompt_and_what_was_typed() {
        let bytes = b"Welcome\r\n\x1b[1G\x1b[0J> \x1b[3Glet x = 1\r\r\n\x1b[90mundefined\x1b[39m\r\n\x1b[1G\x1b[0J> \x1b[3G";
        assert_eq!(update(bytes), "Welcome\n> let x = 1\nundefined\n>");
    }

    #[test]
    fn column_moves_and_character_edits_apply_within_the_line() {
        assert_eq!(update(b"abc\x1b[1Gz\r\n"), "zbc", "CHA");
        assert_eq!(update(b"abc\x1b[2DZ\r\n"), "aZc", "CUB");
        assert_eq!(update(b"a\x1b[3Cb\r\n"), "a   b", "CUF pads");
        assert_eq!(update(b"abcdef\x1b[1G\x1b[2P\r\n"), "cdef", "DCH");
        assert_eq!(update(b"abc\x1b[1G\x1b[2@\r\n"), "  abc", "ICH");
        assert_eq!(update(b"abcdef\x1b[2G\x1b[3X\r\n"), "a   ef", "ECH");
    }

    #[test]
    fn line_drawing_reads_as_the_box_characters_it_stands_for() {
        // `pstree`, `dialog` on the main screen: the DEC line-drawing set,
        // G0 designated or G1 shifted in.
        assert_eq!(
            update(b"\x1b(0tqq\x1b(B init\r\n\x1b(0mqq\x1b(B sh\r\n"),
            "├── init\n└── sh"
        );
        assert_eq!(update(b"\x1b)0a\x0eqq\x0fb\r\n"), "a──b");
    }

    #[test]
    fn a_repeat_writes_the_last_character_again() {
        // REP, ncurses' way to write a run of one character.
        assert_eq!(update(b"ab\x1b[3bc\r\n"), "abbbbc");
        assert_eq!(update(b"\x1b(0q\x1b[4b\x1b(B\r\n"), "─────");
        assert_eq!(update(b"x\x1b[b\r\n"), "xx", "a count of one by default");
    }

    #[test]
    fn insert_mode_pushes_the_line_right() {
        assert_eq!(update(b"world\r\x1b[4hhello \x1b[4l\r\n"), "hello world");
        assert_eq!(
            update(b"world\r\x1b[4hX\x1b[4lY\r\n"),
            "XYorld",
            "insert mode off: Y overwrites"
        );
    }

    #[test]
    fn a_tab_advances_to_the_next_stop() {
        assert_eq!(update(b"a\tb\r\n"), "a       b");
        assert_eq!(update(b"12345678\tx\r\n"), "12345678        x");
    }

    #[test]
    fn cursor_up_lets_a_multi_line_progress_display_redraw_in_place() {
        let bytes = b"a: 0%\r\nb: 0%\r\n\x1b[2A\ra: 50%\x1b[K\r\nb: 50%\x1b[K\r\n";
        assert_eq!(update(bytes), "a: 50%\nb: 50%");
        // Save/restore cursor does the same job.
        let bytes = b"x\r\n\x1b7one\r\ntwo\x1b8ONE\r\n";
        assert_eq!(update(bytes), "x\nONE\ntwo");
    }

    #[test]
    fn wide_characters_take_two_columns() {
        assert_eq!(update("日本\r\n".as_bytes()), "日本");
        // Overwriting half of a wide character blanks its other half.
        assert_eq!(update("日本\rx\r\n".as_bytes()), "x 本");
        assert_eq!(update("日本\x1b[2Gx\r\n".as_bytes()), " x本");
    }

    #[test]
    fn a_character_split_across_chunks_survives() {
        let mut t = Transcript::new();
        t.feed(b"\xe6\x97");
        t.feed(b"\xa5\r\n");
        assert_eq!(t.take_update().text, "日");
    }

    #[test]
    fn what_follows_a_character_split_across_chunks_survives() {
        let mut t = Transcript::new();
        t.feed(b"\xd0");
        t.feed("\u{438} \u{432}\r\n".as_bytes().split_at(1).1);
        assert_eq!(t.take_committed(), "и в\n");
    }

    #[test]
    fn an_escape_sequence_split_across_chunks_survives() {
        let mut t = Transcript::new();
        t.feed(b"red\x1b[3");
        t.feed(b"1m text\r\n");
        assert_eq!(t.take_update().text, "red text");
    }

    #[test]
    fn a_look_starts_at_the_line_the_cursor_sat_on_at_the_previous_one() {
        // The prompt the model answered comes back with its answer echoed
        // after it — a terminal transcript, not a fragment.
        let mut t = fed(b"Python 3.11\r\n>>> ");
        assert_eq!(t.take_update().text, "Python 3.11\n>>>");
        t.feed(b"print(1)\r\n1\r\n>>> ");
        assert_eq!(t.take_update().text, ">>> print(1)\n1\n>>>");
    }

    #[test]
    fn a_look_with_nothing_new_is_empty() {
        let mut t = fed(b"$ ");
        assert_eq!(t.take_update().text, "$");
        assert_eq!(t.take_update(), Update::default(), "nothing changed");
    }

    #[test]
    fn a_look_after_a_finished_line_does_not_repeat_it() {
        let mut t = fed(b"one\r\n");
        assert_eq!(t.take_update().text, "one");
        t.feed(b"two\r\n");
        assert_eq!(t.take_update().text, "two");
    }

    #[test]
    fn a_look_repeats_no_line_that_did_not_change() {
        // pacman's download bars: the finished ones stay put while the
        // cursor parks on the one still moving and redraws it in place.
        let mut t = fed(b" core     100%\r\n extra      10%\r\n multilib 100%\r\n");
        assert_eq!(
            t.take_update().text,
            " core     100%\n extra      10%\n multilib 100%"
        );
        t.feed(b"\x1b[2F extra      50%\r");
        assert_eq!(
            t.take_update().text,
            " extra      50%",
            "the bar above the previous look's cursor, and only it"
        );
        t.feed(b" extra     100%\r");
        assert_eq!(
            t.take_update().text,
            " extra     100%",
            "not the unchanged bar below the cursor"
        );
    }

    #[test]
    fn a_line_repainted_unchanged_is_not_repeated() {
        let mut t = fed(b"$ ");
        assert_eq!(t.take_update().text, "$");
        t.feed(b"\r\x1b[K$ ");
        assert_eq!(t.take_update(), Update::default());
    }

    #[test]
    fn a_held_line_keeps_its_echo_and_waits_for_the_caller_to_recognize_an_answer() {
        // Node's REPL, typed into at its prompt: the line it echoes, grey
        // hints and all, is the line's own; the bare line break of the Enter
        // is no answer. Its caller recognizes a result followed by a prompt.
        let mut t = fed(b"> ");
        t.hold_line();
        assert!(t.line_held());
        t.feed(b"aw\x1b[90mait\x1b[39m\x1b[5G\x1b[0Kait x\r\r\n");
        assert!(t.line_held(), "the echo and the Enter's line break");
        t.feed(b"\x1b[J\x1b[0m\t ");
        assert!(t.line_held(), "escapes and blanks that draw nothing");
        t.feed(b"\x1b[90mundefined\x1b[39m\r\n> ");
        assert!(t.line_held());
        assert!(!t.cursor_on_held_line());
        assert_eq!(t.cursor_prefix(), "> ");
        assert_eq!(t.previous_line().as_deref(), Some("         undefined"));
        t.release_line();
        assert!(!t.line_held());
        // Text on the alternate screen answers it — a program that took the
        // screen over.
        let mut t = fed(b"> ");
        t.hold_line();
        t.feed(b"vim x\r\n\x1b[?1049hx");
        assert!(!t.line_held());
        // So does text after absolute addressing, even on the line's own row.
        let mut t = fed(b"> ");
        t.hold_line();
        t.feed(b"ls\r\n\x1b[1A\x1b[1;1H");
        assert!(t.line_held(), "moved, drew nothing");
        t.feed(b"x");
        assert!(!t.line_held());
    }

    #[test]
    fn a_held_line_survives_logs_but_not_screen_takeovers() {
        let mut t = fed(b"> ");
        t.hold_line();
        t.feed(b"await x\r\r\nstarting\r\ntick\r\n");
        assert!(t.line_held(), "ordinary logs do not settle an evaluation");
    }

    #[test]
    fn every_absolute_or_scrolling_control_marks_a_held_line_addressed() {
        for control in [b'd', b'r', b'S', b'T', b'L', b'M'] {
            let mut t = fed(b"> ");
            t.hold_line();
            t.feed(&[0x1b, b'[', b'1', control]);
            assert!(t.line_held(), "moving alone draws no answer");
            t.feed(b"screen");
            assert!(!t.line_held(), "screen takeover after {control}");
        }
    }

    #[test]
    fn a_block_redrawn_below_an_erase_repeats_only_what_changed() {
        // An arrow-key menu answering a key: back up over its options, clear
        // below, draw them again with the highlight moved.
        let mut t = fed(b"? Pick one\r\n> Apple\r\n  Banana\r\n  Cherry\r\n");
        let _ = t.take_update();
        t.feed(b"\x1b[3F\x1b[J  Apple\r\n> Banana\r\n  Cherry\r\n");
        assert_eq!(t.take_update().text, "  Apple\n> Banana");
    }

    #[test]
    fn blank_lines_between_new_lines_are_kept_but_none_lead_a_look() {
        assert_eq!(update(b"a\r\n\r\nb\r\n"), "a\n\nb");
        let mut t = fed(b"one\r\n");
        let _ = t.take_update();
        t.feed(b"\r\n\r\ntwo\r\n");
        assert_eq!(t.take_update().text, "two");
    }

    fn stream(t: &mut Transcript) -> (String, String) {
        let Stream { settled, live } = t.take_stream();
        (settled, live)
    }

    #[test]
    fn a_stream_settles_what_scrolled_out_of_reach_and_keeps_the_rest_live() {
        // A screen three rows tall: the cursor can reach back two rows at
        // most, so anything further up is final — streamed once, appended —
        // while what is in reach may still be redrawn and is replaced whole.
        let mut t = Transcript::with_reach(3);
        t.feed(b"one\r\ntwo\r\n");
        assert_eq!(stream(&mut t), (String::new(), "one\ntwo".to_string()));
        t.feed(b"three\r\nfour\r\n");
        assert_eq!(
            stream(&mut t),
            ("one\ntwo\n".to_string(), "three\nfour".to_string())
        );
        // A redraw in reach changes the live rows only.
        t.feed(b"\x1b[1F four!\r\n");
        assert_eq!(stream(&mut t), (String::new(), "three\n four!".to_string()));
        assert_eq!(stream(&mut t), (String::new(), "three\n four!".to_string()));
    }

    #[test]
    fn a_stream_carries_only_what_was_drawn_since_the_look() {
        // pacman's bars: the look handed the model all three; afterwards the
        // stream shows the one pacman redraws, never the ones it left alone.
        let mut t = fed(b" core     100%\r\n extra      10%\r\n multilib 100%\r\n");
        let _ = t.take_update();
        assert_eq!(stream(&mut t), (String::new(), String::new()));
        t.feed(b"\x1b[2F extra      50%\r");
        assert_eq!(
            stream(&mut t),
            (String::new(), " extra      50%".to_string())
        );
        t.feed(b" extra     100%\r");
        assert_eq!(
            stream(&mut t),
            (String::new(), " extra     100%".to_string())
        );
        assert_eq!(t.take_update().text, " extra     100%");
    }

    #[test]
    fn a_line_drawn_back_to_what_the_look_saw_stays_live() {
        // npm's spinner — `⠋⠙⠹…`, a frame every 80 ms, each one a return,
        // an erase and the glyph — cycles back to the frame the model's look
        // was handed. The program is still drawing that line: dropping it as
        // old news emptied the running cell once a cycle, flashing it back to
        // `Running…` and moving the box a row each way.
        let mut t = fed("installing\r\n⠙".as_bytes());
        let _ = t.take_update();
        t.feed("\x1b[1G\x1b[0K⠹".as_bytes());
        assert_eq!(stream(&mut t), (String::new(), "⠹".to_string()));
        t.feed("\x1b[1G\x1b[0K⠙".as_bytes());
        assert_eq!(
            stream(&mut t),
            (String::new(), "⠙".to_string()),
            "the frame the look saw is still the line being drawn"
        );
        assert_eq!(
            t.take_update().text,
            "",
            "the model is still not told twice: its look carries what changed"
        );
    }

    #[test]
    fn a_stream_never_repeats_a_settled_line_and_starts_again_after_a_look() {
        let mut t = Transcript::with_reach(2);
        t.feed(b"\r\na\r\nb\r\nc\r\n");
        let (settled, live) = stream(&mut t);
        assert_eq!(settled, "a\nb\n", "no blank line leads the stream");
        assert_eq!(live, "c");
        t.feed(b"d\r\n");
        assert_eq!(stream(&mut t), ("c\n".to_string(), "d".to_string()));
        assert_eq!(t.take_update().text, "a\nb\nc\nd");
        t.feed(b"e\r\n");
        assert_eq!(
            stream(&mut t),
            (String::new(), "e".to_string()),
            "the look delivered `d`: settling it later streams nothing"
        );
    }

    #[test]
    fn a_line_changed_in_place_by_two_later_bursts_is_animated() {
        let mut t = fed(b" 10% [#---] ");
        assert!(!t.cursor_line_animated(), "a fresh line");
        t.new_burst();
        t.feed(b"\r 20% [##--] ");
        assert!(!t.cursor_line_animated(), "one redraw is no pattern yet");
        t.new_burst();
        t.feed(b"\r 30% [###-] ");
        assert!(t.cursor_line_animated());
        t.new_burst();
        t.feed(b"\r\nContinue? [Y/n] ");
        assert!(!t.cursor_line_animated(), "a fresh line after it is not");
    }

    #[test]
    fn a_line_growing_across_bursts_is_animated() {
        let mut t = fed(b"Downloading .");
        for _ in 0..2 {
            t.new_burst();
            t.feed(b".");
        }
        assert!(t.cursor_line_animated());
    }

    #[test]
    fn writes_within_one_burst_or_unchanged_repaints_are_no_animation() {
        let mut t = Transcript::new();
        t.feed(b"Na");
        t.feed(b"me? ");
        t.feed(b"\rName? ");
        assert!(!t.cursor_line_animated(), "one burst, however many writes");
        for _ in 0..3 {
            t.new_burst();
            t.feed(b"\r\x1b[KName? ");
        }
        assert!(!t.cursor_line_animated(), "repainted, never changed");
    }

    #[test]
    fn typing_into_the_program_starts_the_count_again() {
        // A menu moves its highlight once per key it is sent: only the
        // redraws nobody asked for make an animation.
        let mut t = fed(b"? Pick: Apple");
        for fruit in ["Banana", "Cherry"] {
            t.new_burst();
            t.feed(format!("\r? Pick: {fruit}").as_bytes());
        }
        assert!(t.cursor_line_animated());
        t.new_input();
        t.feed(b"\r? Pick: Durian");
        assert!(!t.cursor_line_animated(), "one redraw since the key");
    }

    #[test]
    fn the_alternate_screen_is_left_to_the_screen_view() {
        let mut t = fed(b"before\r\n\x1b[?1049h\x1b[H\x1b[2Jvim stuff");
        assert!(t.in_alt_screen());
        t.feed(b"\x1b[?1049lafter\r\n");
        assert!(!t.in_alt_screen());
        assert_eq!(t.take_update().text, "before\nafter");
    }

    #[test]
    fn absolute_addressing_is_noticed_until_the_next_look() {
        let mut t = fed(b"plain\r\n");
        assert!(!t.screen_addressed());
        t.feed(b"\x1b[5;10Hx");
        assert!(t.screen_addressed());
        let _ = t.take_update();
        assert!(!t.screen_addressed(), "a look resets it");
        t.feed(b"\x1b[H\x1b[2J");
        assert!(t.screen_addressed(), "clearing the display counts");
        let _ = t.take_update();
        t.feed(b"\x1b[3;20r");
        assert!(t.screen_addressed(), "a scroll region counts");
        let _ = t.take_update();
        t.feed(b"\x1b[?1049h\x1b[5;10Hx\x1b[?1049l");
        assert!(
            !t.screen_addressed(),
            "the alternate screen's own addressing is the screen view's business"
        );
    }

    #[test]
    fn edits_in_place_are_noticed_until_the_next_look() {
        let mut t = fed(b"plain lines\r\n\tand a tab\r\n");
        assert!(
            !t.edited_in_place(),
            "writing, returns and line feeds are plain"
        );
        t.feed(b"abc\x08x");
        assert!(t.edited_in_place(), "a backspace moves back over the text");
        let _ = t.take_update();
        assert!(!t.edited_in_place(), "a look resets it");
        for edit in [
            &b"\x1b[3D"[..],
            b"\x1b[2A",
            b"\x1b[5G",
            b"\x1b[2P",
            b"\x1b[4X",
            b"\x1b[@",
            b"\x1b7",
            b"\x1bM",
        ] {
            t.feed(edit);
            assert!(t.edited_in_place(), "{edit:?}");
            let _ = t.take_update();
        }
        t.feed(b"\rDownloading 50%\x1b[K\r\n");
        assert!(
            !t.edited_in_place(),
            "a return and an erase are a progress bar's own"
        );
    }

    #[test]
    fn the_stream_takes_each_line_once_the_cursor_has_left_it() {
        let mut t = fed(b"one\r\ntwo");
        assert_eq!(t.take_committed(), "one\n");
        assert_eq!(t.take_committed(), "", "nothing new has been left");
        t.feed(b"\r\nthree\r\n>>> ");
        assert_eq!(t.take_committed(), "two\nthree\n");
        assert_eq!(t.take_rest(), ">>>\n");
        assert_eq!(t.take_rest(), "", "the rest is taken once");
    }

    #[test]
    fn the_two_readers_do_not_disturb_each_other() {
        let mut t = fed(b"a\r\nb\r\n");
        assert_eq!(t.take_committed(), "a\nb\n");
        assert_eq!(t.take_update().text, "a\nb", "the model still sees it all");
    }

    #[test]
    fn unread_lines_past_the_retention_cap_are_counted_not_kept() {
        let mut t = Transcript::new();
        for i in 0..(MAX_RETAINED_LINES + 500) {
            t.feed(format!("line {i}\r\n").as_bytes());
        }
        let update = t.take_update();
        assert!(update.omitted_lines >= 500, "{}", update.omitted_lines);
        assert!(
            update
                .text
                .ends_with(&format!("line {}", MAX_RETAINED_LINES + 499)),
            "the newest lines are kept"
        );
        assert!(
            update.text.lines().count() <= MAX_RETAINED_LINES,
            "{} lines kept",
            update.text.lines().count()
        );
    }

    #[test]
    fn a_mark_that_takes_no_column_stays_on_its_letter() {
        // Accents of their own, as a Mac writes a file's name, Thai and Hindi
        // vowel signs, an emoji joined of two: none of them has a column, and
        // all were lost from the report and the log.
        for text in [
            "cafe\u{301}.txt",
            "ที่นี่",
            "हिन्दी में",
            "👩\u{200d}💻 ok",
            "⚠\u{fe0f} careful",
            "a\u{300}\u{301}b",
            "ends in e\u{301}",
        ] {
            let mut t = Transcript::new();
            for byte in format!("{text}\r\n").as_bytes().chunks(1) {
                t.feed(byte);
            }
            assert_eq!(t.take_stream().live, text);
            assert_eq!(t.take_update().text, text);
            assert_eq!(t.take_committed(), format!("{text}\n"));
        }
    }

    #[test]
    fn a_mark_goes_with_its_letter() {
        let mut t = Transcript::new();
        t.feed("e\u{301}e\u{301}\rx".as_bytes());
        assert_eq!(t.take_update().text, "xe\u{301}", "overwritten with it");
        t.feed("\x1b[D\u{300}\x1b[C\u{300}\r\n\u{301}y".as_bytes());
        assert_eq!(
            t.take_update().text,
            "x\u{300}e\u{301}\ny",
            "on the letter before the cursor, and nowhere without one"
        );
        // The cell's width is the letter's: what follows is where it was.
        t.feed("\r\nn\u{303}o\x1b[3G!".as_bytes());
        assert_eq!(t.cursor_prefix(), "n\u{303}o!");
    }

    #[test]
    fn a_private_character_is_no_stand_in() {
        // The cells hold stand-ins from the last private plane for letters
        // with marks; a font's own characters there are characters.
        let mut t = Transcript::new();
        t.feed("e\u{301}\u{100000}\u{10FFFD}\u{F0001}".as_bytes());
        assert_eq!(
            t.take_update().text,
            "e\u{301}\u{100000}\u{10FFFD}\u{F0001}"
        );
    }

    #[test]
    fn marks_without_end_cost_no_more_than_a_few() {
        let mut t = Transcript::new();
        t.feed(format!("e{}x", "\u{301}".repeat(100_000)).as_bytes());
        let text = t.take_update().text;
        assert!(text.starts_with("e\u{301}\u{301}") && text.ends_with('x'));
        assert!(text.len() < 200, "{}", text.len());
    }

    /// `n` characters that say where they are: `0000 0001 0002 …`.
    fn counted(n: usize) -> String {
        let mut text: String = (0..=n / 5).map(|i| format!("{i:04} ")).collect();
        text.truncate(n - 1);
        text + "."
    }

    /// A cut line's start, how many characters it says are missing, its end.
    fn both_ends(text: &str) -> (&str, usize, &str) {
        let (start, rest) = text.split_once("\n[… ").expect("a mark");
        let (count, end) = rest
            .split_once(" characters omitted]\n")
            .expect("the characters counted");
        (start, count.parse().expect("a number"), end)
    }

    #[test]
    fn a_line_longer_than_is_held_shows_both_its_ends() {
        // One line of JSON in a server's log: all past its 8,192nd column
        // was dropped, and nothing said so.
        let line = counted(30_000);
        let mut t = Transcript::new();
        t.feed(format!("before\r\n{line}\r\nafter").as_bytes());
        let update = t.take_update();
        let text = update
            .text
            .strip_prefix("before\n")
            .and_then(|text| text.strip_suffix("\nafter"))
            .expect("the lines around it");
        let (start, omitted, end) = both_ends(text);
        assert!(line.starts_with(start) && line.ends_with(end), "{text}");
        assert_eq!(start.len() + omitted + end.len(), line.len());
        assert!(start.len() >= 1_000 && end.len() >= 3_000, "of both");
        assert!(start.len() + end.len() <= MAX_LINE_CHARS, "no more is held");
        assert_eq!(update.omitted_lines, 0);
    }

    #[test]
    fn a_line_just_as_long_as_is_held_is_whole() {
        for n in [MAX_LINE_CHARS - 1, MAX_LINE_CHARS] {
            let line = counted(n);
            let mut t = Transcript::new();
            t.feed(format!("{line}\r\n").as_bytes());
            assert_eq!(t.take_update().text, line);
        }
    }

    #[test]
    fn a_long_line_that_goes_on_is_news() {
        // The same characters at both its ends, and more of them between.
        let mut t = Transcript::new();
        t.feed(&[b'x'; 40_000]);
        let first = t.take_update().text;
        t.feed(&[b'x'; 40_000]);
        let second = t.take_update().text;
        for (text, written) in [(first, 40_000), (second, 80_000)] {
            let (start, omitted, end) = both_ends(&text);
            assert_eq!(start.len() + omitted + end.len(), written);
        }
        assert_eq!(t.take_update(), Update::default(), "and only then");
    }

    #[test]
    fn the_stream_has_every_character_of_a_long_line() {
        // The log a report sends the model to for the rest of it.
        let mut state = 0x10_6EED;
        for case in 0..30 {
            let mut text = String::new();
            for _ in 0..1 + next_random(&mut state) % 4 {
                let width = match next_random(&mut state) % 3 {
                    0 => next_random(&mut state) % 100,
                    1 => MAX_LINE_CHARS as u64 - 4 + next_random(&mut state) % 8,
                    _ => next_random(&mut state) % 40_000,
                };
                for _ in 0..width {
                    text.push(match next_random(&mut state) % 7 {
                        0 => '日',
                        1 => ' ',
                        2 => 'é',
                        3 if !text.is_empty() && !text.ends_with('\n') => '\u{301}',
                        _ => char::from(b'a' + (next_random(&mut state) % 26) as u8),
                    });
                }
                text.push_str(".\r\n");
            }
            let mut t = Transcript::new();
            let mut log = String::new();
            for chunk in text
                .as_bytes()
                .chunks(1 + (next_random(&mut state) % 9_000) as usize)
            {
                t.feed(chunk);
                log.push_str(&t.take_committed());
            }
            log.push_str(&t.take_rest());
            assert_eq!(log, text.replace('\r', ""), "case {case}");
            // Whole characters at the cut, wide ones included.
            assert!(
                t.take_update()
                    .text
                    .lines()
                    .all(|line| line.starts_with("[… ") || text.contains(line)),
                "case {case}"
            );
        }
    }

    #[test]
    fn the_last_line_reaches_the_stream_as_it_comes() {
        // A program that never ends its line: what is out of reach of a
        // redraw is taken, not held until it exits.
        let mut t = Transcript::new();
        let mut taken = 0;
        for _ in 0..50 {
            t.feed(&[b'x'; 4096]);
            taken += t.take_committed().len();
        }
        assert!(taken + MAX_LINE_CHARS >= 50 * 4096, "{taken}");
        taken += t.take_rest().len();
        assert_eq!(taken, 50 * 4096 + 1);
    }

    #[test]
    fn a_long_line_redrawn_after_the_stream_took_it_is_not_streamed_again() {
        let mut t = Transcript::new();
        t.feed(format!("{}\r\n$ ", counted(20_000)).as_bytes());
        assert_eq!(t.take_committed().len(), 20_001);
        // Back up to it, and on where it ended.
        t.feed(format!("\x1b[A\x1b[8000C{}", counted(20_000)).as_bytes());
        assert_eq!(t.take_committed(), "");
        t.feed(b"\r\n\r\n");
        assert_eq!(t.take_committed(), "$\n");
    }

    #[test]
    fn text_moved_past_the_longest_line_is_no_long_line() {
        // `ESC[9999G`: a jump, with nothing written on the way.
        let mut t = Transcript::new();
        t.feed(b"left\x1b[9999Gright\rLEFT\r\n");
        assert_eq!(t.take_update().text, "LEFT");
        // A tab at the very end is a gap like any other.
        let line = counted(MAX_LINE_CHARS - 2);
        let mut t = Transcript::new();
        t.feed(format!("{line}\tnext").as_bytes());
        assert_eq!(t.take_rest(), format!("{line}  next\n"));
    }

    #[test]
    fn an_erased_long_line_leaves_no_mark() {
        let mut t = Transcript::new();
        t.feed(format!("{}\r\x1b[Kshort", counted(20_000)).as_bytes());
        assert_eq!(t.take_update().text, "short");
        for erase in ["\x1b[2K", "\x1b[1K"] {
            let mut t = Transcript::new();
            t.feed(format!("{}{erase}\rshort", counted(20_000)).as_bytes());
            assert_eq!(t.take_update().text, "short", "{erase:?}");
        }
        // Erased from its end only, it is a long line still.
        let mut t = Transcript::new();
        t.feed(format!("{}\x1b[100D\x1b[K", counted(20_000)).as_bytes());
        assert!(t.take_update().text.contains(" characters omitted]\n"));
    }

    /// All that `output` leaves in the stream, read as it comes.
    fn streamed(output: &str) -> String {
        let mut t = Transcript::new();
        let mut log = String::new();
        for chunk in output.as_bytes().chunks(777) {
            t.feed(chunk);
            log.push_str(&t.take_committed());
        }
        log + &t.take_rest()
    }

    #[test]
    fn a_long_line_of_fields_keeps_each_of_them() {
        // One row of a table, tabs between its fields and most of them empty.
        for (tabs, count) in [(1, 6_000), (2, 6_000), (4, 3_000), (1_100, 20)] {
            let fields: Vec<String> = (0..count).map(|i| i.to_string()).collect();
            let line = fields.join(&"\t".repeat(tabs));
            let log = streamed(&line);
            assert!(log.split_whitespace().eq(&fields), "{tabs} tabs between");
            let mut t = Transcript::new();
            t.feed(line.as_bytes());
            let text = t.take_update().text;
            let (start, omitted, end) = both_ends(&text);
            assert!(log.starts_with(start) && log.trim_end().ends_with(end));
            assert_eq!(start.len() + omitted + end.len(), log.trim_end().len());
        }
    }

    #[test]
    fn what_is_let_go_of_is_half_wherever_wide_characters_fall() {
        // Behind one narrow character, every wide one sits across the tab
        // stops up to the next.
        let line = format!("{}a{}b", "漢".repeat(1_500), "漢".repeat(2_580));
        let mut t = Transcript::new();
        t.feed(format!("{line}{}", "漢".repeat(40)).as_bytes());
        let text = t.take_update().text;
        let (_, _, end) = both_ends(&text);
        assert!(end.chars().count() >= 1_500, "{}", end.chars().count());
    }

    #[test]
    fn a_tab_in_the_last_column_held_is_a_gap_too() {
        let line = counted(MAX_LINE_CHARS);
        let mut t = Transcript::new();
        t.feed(format!("{line}\tnext").as_bytes());
        assert_eq!(t.take_rest(), format!("{line}        next\n"));
    }

    #[test]
    fn a_long_line_drawn_over_from_its_start_is_in_the_stream_as_it_was() {
        let line = counted(9_000);
        let cut = format!(
            "DONE{}\n[… 3072 characters omitted]\n{}",
            &line[4..2_048],
            &line[5_120..]
        );
        for (over, left) in [
            ("\rDONE", cut.as_str()),
            ("\r\x1b[KDONE", "DONE"),
            ("\x1b[2K\rDONE", "DONE"),
            ("\x1b[1K\rDONE", "DONE"),
            ("\x1b[1000G\x1b[K", &line[..999]),
            ("\x1b[2049G\x1b[K", line[..2_048].trim_end()),
        ] {
            let mut t = Transcript::new();
            t.feed(format!("{line}{over}").as_bytes());
            assert_eq!(t.take_update().text, left, "{over:?}");
            assert_eq!(
                streamed(&format!("one\r\n{line}{over}\r\ntwo")),
                format!("one\n{line}\n{left}\ntwo\n"),
                "{over:?}"
            );
        }
    }

    #[test]
    fn a_long_line_drawn_again_counts_what_it_lacks_once() {
        let line = counted(9_000);
        let mut t = Transcript::new();
        t.feed([line.as_str(); 10].join("\r").as_bytes());
        let text = t.take_update().text;
        let (start, omitted, end) = both_ends(&text);
        assert_eq!(start.len() + omitted + end.len(), line.len());
        assert!(line.starts_with(start) && line.ends_with(end));
        assert_eq!(
            streamed(&[line.as_str(); 10].join("\r")),
            format!("{line}\n").repeat(10)
        );
        // A shorter one leaves nothing behind of the one before.
        let mut t = Transcript::new();
        t.feed(format!("{line}\r{}", counted(3_000)).as_bytes());
        assert_eq!(t.take_update().text, counted(3_000));
    }

    /// What zsh and fish send before a prompt, to have a line to themselves:
    /// a mark, blanks to the end of the row — onto the next one, when there
    /// was output before the mark — and back to its start.
    fn before_prompt() -> [String; 2] {
        let blanks = " ".repeat(usize::from(crate::pty::screen::COLUMNS) - 1);
        [
            format!(
                "\x1b[1m\x1b[7m%\x1b[27m\x1b[1m\x1b[0m{blanks}\r \r\
                 \r\x1b[0m\x1b[27m\x1b[24m\x1b[Jhost% \x1b[K\x1b[?2004h"
            ),
            format!("\x1b[2m⏎\x1b(B\x1b[m{blanks}\r⏎ \r\x1b[Khost% \x1b[K"),
        ]
    }

    #[test]
    fn output_that_ends_no_line_stays_above_a_shells_prompt() {
        for prompt in before_prompt() {
            for output in ["{\"id\": 7}", "42%", &"x".repeat(120), &counted(300)] {
                let mut t = Transcript::new();
                t.feed(format!("host% cat it\r\n{output}{prompt}").as_bytes());
                assert_eq!(
                    t.take_update().text,
                    format!("host% cat it\n{output}\nhost%")
                );
                assert_eq!(t.take_committed(), format!("host% cat it\n{output}\n"));
            }
            // After a line that did end there is no output to keep.
            let mut t = Transcript::new();
            t.feed(format!("host% ls\r\na  b\r\n{prompt}").as_bytes());
            assert_eq!(t.take_update().text, "host% ls\na  b\nhost%");
            // A line longer than is held.
            let line = counted(20_000);
            assert_eq!(
                streamed(&format!("{line}{prompt}exit\r\n")),
                format!("{line}\nhost% exit\n")
            );
        }
    }

    #[test]
    fn blanks_that_clear_a_line_leave_it_to_be_drawn_again() {
        for blanks in [100, 119, 120, 121, 300] {
            let mut t = Transcript::new();
            let blanks = " ".repeat(blanks);
            t.feed(format!("working\r{blanks}\rdone").as_bytes());
            assert_eq!(t.take_update().text, "done");
        }
        // A pipe has no rows.
        let mut t = Transcript::for_pipe();
        t.feed(format!("foo%{}\rbar", " ".repeat(119)).as_bytes());
        assert_eq!(t.take_update().text, "bar%");
    }

    #[test]
    fn a_command_typed_past_the_end_of_the_row_is_echoed_whole() {
        // zsh goes on to the next row by writing a character there, and
        // returns to its start.
        let command: String = (0..40).map(|i| format!("word{i:02} ")).collect();
        let columns = usize::from(crate::pty::screen::COLUMNS);
        let mut echo = String::from("e\x08");
        let mut rest = command.as_str();
        let mut room = columns - "host% ".len();
        while rest.len() > room {
            let (row, after) = rest.split_at(room);
            echo += &format!("{row} \r\x1b[K{}\r", &after[..1]);
            rest = after;
            room = columns;
        }
        echo += rest;
        let mut t = Transcript::new();
        t.feed(b"host% ");
        t.new_input();
        t.feed(format!("{echo}\x1b[?2004l\r\r\nout\r\n").as_bytes());
        assert_eq!(
            t.take_update().text,
            format!("host% {}\nout", command.trim_end())
        );
        // What no one typed is redrawn from its start, however long it is.
        let mut t = Transcript::new();
        t.feed(format!("{}\r{}", "x".repeat(121), "y".repeat(121)).as_bytes());
        assert_eq!(t.take_update().text, "y".repeat(121));
    }

    /// The next of a sequence of pseudo-random numbers (SplitMix64).
    fn next_random(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}
