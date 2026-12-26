//! Piped output, **folded** the way a terminal would show it
//! (`docs/tools/interactive-shell.md`).
//!
//! A plain `bash` command's output reaches us through a pipe, not a
//! terminal, but plenty of programs draw on it as if it were one: curl's
//! progress meter, tqdm, ffmpeg and rsync redraw a line with `\r` whether or
//! not anyone is watching, and `--color=always` wraps words in escapes. Kept
//! raw, the model reads every frame a progress bar ever drew, joined on one
//! line. [`Fold`] replays the stream the way a terminal shows it — one line
//! at a time: `\r` returns to the start of the line, backspace and the
//! cursor-column escapes move along it, all overwriting; erase-in-line
//! applies; every other escape vanishes — and
//! hands out each line once it ends ([`Fold::take_settled`]), in its final
//! state, with the line still being drawn readable at any moment
//! ([`Fold::current`]).
//!
//! It is deliberately not the terminal-session [`Transcript`]: a piped
//! command's output is data the model may copy back — a `cat Makefile`, a
//! JSON line — so a tab stays a tab, trailing spaces stay, and a line is
//! handed out whole however long it is, never cut to a terminal's width.
//! Cursor movement between lines means nothing on a pipe and is ignored.
//!
//! [`Transcript`]: super::transcript::Transcript

/// The most of the line in progress that is held, in characters. A longer
/// line is handed out in parts ([`Fold::take_settled`]).
const DEFAULT_LINE_CAP: usize = crate::llm::tools::TOOL_OUTPUT_MAX_BYTES;

/// See the module docs.
pub struct Fold {
    parser: super::parser::Parser,
    line: Line,
}

impl std::fmt::Debug for Fold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fold").finish_non_exhaustive()
    }
}

/// The line model the parser drives.
#[derive(Default)]
struct Line {
    /// The line in progress, one `char` per position.
    cells: Vec<char>,
    /// Where the next character lands.
    col: usize,
    /// Lines that ended since the last [`Fold::take_settled`], each with its
    /// `\n`, and the front of one too long to hold.
    settled: String,
    /// The most characters the line in progress may hold.
    cap: usize,
    /// Drop what a full line cannot hold, rather than settle its front.
    drops: bool,
    /// A character was dropped because the line was full.
    overflowed: bool,
}

impl Fold {
    /// A fold that hands out every line whole, a long one in parts.
    #[must_use]
    pub fn new() -> Self {
        Self::with(DEFAULT_LINE_CAP, false)
    }

    /// A fold whose line in progress stops growing at `cap` characters —
    /// what [`overflowed`](Self::overflowed) then reports.
    #[must_use]
    pub fn with_line_cap(cap: usize) -> Self {
        Self::with(cap, true)
    }

    fn with(cap: usize, drops: bool) -> Self {
        Self {
            parser: super::parser::Parser::default(),
            line: Line {
                cap,
                drops,
                ..Line::default()
            },
        }
    }

    /// Fold a chunk of output in. Chunks may split anywhere — inside a UTF-8
    /// character or an escape sequence — the parser carries the partial state
    /// to the next call.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.line, bytes);
    }

    /// The lines that ended since the previous call, each ending in `\n`,
    /// in their final state. A line longer than is held comes in parts: its
    /// front, with no `\n`, once nothing can redraw it any more, and the rest
    /// in the calls that follow.
    pub fn take_settled(&mut self) -> String {
        std::mem::take(&mut self.line.settled)
    }

    /// The line still being drawn, as it stands now.
    #[must_use]
    pub fn current(&self) -> String {
        self.line.cells.iter().collect()
    }

    /// Has a line lost characters, for being longer than the cap or because
    /// they were put past it?
    #[must_use]
    pub fn overflowed(&self) -> bool {
        self.line.overflowed
    }

    /// Everything not taken yet — the settled lines, then the line still
    /// being drawn (no newline of its own) — the final flush once the
    /// command has exited.
    #[must_use]
    pub fn finish(mut self) -> String {
        let mut text = self.take_settled();
        text.push_str(&self.current());
        text
    }
}

impl Default for Fold {
    fn default() -> Self {
        Self::new()
    }
}

/// How much of a command's output [`HeadTail`] keeps from its **start** — a
/// quarter of the whole cap ([`crate::llm::tools::TOOL_OUTPUT_MAX_BYTES`]):
/// room for what a command said first, a build's first error.
pub const HEAD_BYTES: usize = crate::llm::tools::TOOL_OUTPUT_MAX_BYTES / 4;

/// How much [`HeadTail`] keeps from its **end** — the rest of the cap: where
/// a test run's summary and a failing command's last words are.
pub const TAIL_BYTES: usize = crate::llm::tools::TOOL_OUTPUT_MAX_BYTES - HEAD_BYTES;

/// A command's output kept for the model with **both ends**
/// (`docs/tools/bash-tools.md`): its first lines up to a head cap, then a window
/// over its last lines up to a tail cap — whole lines, a character never
/// split — and a count of what fell between, which
/// [`render`](Self::render) marks on a line of its own. A line longer than
/// the whole tail — one line of JSON, a minified bundle — is cut by the
/// character instead, and what is missing of it counted so: it keeps its end,
/// and its start too where that follows what the head holds.
///
/// The tail is one run of bytes, not a `String` a line: `yes` fills a 48 KiB
/// tail with 24,576 two-byte lines, which as strings of their own cost the
/// process some 1.8 MiB for 48 KiB of text (`docs/performance/memory.md`). A line ends
/// at its `\n`, read off the bytes as the line goes.
#[derive(Debug, Clone)]
pub struct HeadTail {
    head: String,
    /// The head has turned a line away: everything after goes to the tail.
    head_closed: bool,
    /// The last lines, oldest first, as their bytes: UTF-8 that begins with a
    /// line, or with what is left of one cut by the character.
    tail: std::collections::VecDeque<u8>,
    /// How many bytes the tail begins with that are known to hold no line
    /// break: a long line is looked through for its end once, not again for
    /// each line that comes behind it.
    unbroken: usize,
    /// The tail begins with the rest of the line the head ends in.
    split: bool,
    /// Characters left out in front of the tail, of the line it begins in.
    cut: usize,
    /// Characters left out of a line the head shows the start of, once the
    /// tail no longer shows its end.
    chars: usize,
    /// Lines left out whole.
    lines: usize,
    head_cap: usize,
    tail_cap: usize,
}

#[cfg(test)]
thread_local! {
    /// How many bytes of a tail this thread has looked through for the end of
    /// a line: a cost, which only a count can pin.
    static LOOKED_THROUGH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Default for HeadTail {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadTail {
    /// Output kept within [`HEAD_BYTES`] and [`TAIL_BYTES`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_caps(HEAD_BYTES, TAIL_BYTES)
    }

    /// Output kept within `head` bytes from its start and `tail` from its end.
    #[must_use]
    pub fn with_caps(head: usize, tail: usize) -> Self {
        Self {
            head: String::new(),
            head_closed: false,
            tail: std::collections::VecDeque::new(),
            unbroken: 0,
            split: false,
            cut: 0,
            chars: 0,
            lines: 0,
            head_cap: head,
            tail_cap: tail,
        }
    }

    /// Take in `text`: lines each ending in `\n`, the last possibly
    /// unfinished, for the next push to go on with — what
    /// [`Fold::take_settled`] hands out, then [`Fold::finish`].
    pub fn push(&mut self, text: &str) {
        for line in text.split_inclusive('\n') {
            if self.head_closed {
                self.push_tail(line);
            } else if self.head.len() + line.len() <= self.head_cap {
                self.head.push_str(line);
            } else {
                self.head_closed = true;
                // The head keeps whole lines: one it holds the start of goes
                // to the tail with the rest.
                let begun = self.head.rfind('\n').map_or(0, |at| at + 1);
                let begun = self.head.split_off(begun);
                self.push_tail(&begun);
                self.push_tail(line);
            }
        }
    }

    /// Take a line, or a part of one, into the tail.
    fn push_tail(&mut self, mut part: &str) {
        while !part.is_empty() {
            // No more at a time than the tail holds: a character at least,
            // wider than the whole of it though that may be.
            let len = part.floor_char_boundary(self.tail_cap);
            let len = if len == 0 {
                part.chars().next().map_or(part.len(), char::len_utf8)
            } else {
                len
            };
            let (now, rest) = part.split_at(len);
            self.make_room(now.len());
            self.tail.extend(now.as_bytes());
            self.make_room(0);
            self.drop_bare_break();
            part = rest;
        }
    }

    /// Let what the tail begins with go until it has room for `more` bytes.
    fn make_room(&mut self, more: usize) {
        while !self.tail.is_empty() && self.tail.len() + more > self.tail_cap {
            let over = (self.tail.len() + more - self.tail_cap).min(self.tail.len());
            match self.line_end() {
                Some(end) if !self.split && self.cut == 0 => {
                    self.let_go(end + 1);
                    self.lines += 1;
                }
                // More of a line that has lost some already, or of one that
                // nothing else in the tail can make room for.
                end => self.cut_front(over, end),
            }
        }
    }

    /// Where the line that the tail begins with ends, if it has.
    fn line_end(&mut self) -> Option<usize> {
        let from = self.unbroken;
        let more = self.tail.range(from..).position(|&byte| byte == b'\n');
        let end = more.map(|more| from + more);
        #[cfg(test)]
        LOOKED_THROUGH.with(|count| {
            let to = end.map_or(self.tail.len(), |end| end + 1);
            count.set(count.get() + to - from);
        });
        self.unbroken = end.unwrap_or(self.tail.len());
        end
    }

    /// The first `count` bytes of the tail, which no longer has them.
    fn let_go(&mut self, count: usize) -> std::collections::vec_deque::Drain<'_, u8> {
        self.unbroken = self.unbroken.saturating_sub(count);
        self.tail.drain(..count)
    }

    /// Let `over` bytes go of the line the tail begins with, which ends at
    /// `end` if it has ended: into the head, while that has room for the
    /// start of the line that follows what it holds, and out.
    fn cut_front(&mut self, over: usize, end: Option<usize>) {
        let line = end.map_or(self.tail.len(), |end| end + 1);
        let mut over = over.min(line);
        while over < line && !starts_char(self.tail[over]) {
            over += 1;
        }
        let gone = String::from_utf8(self.let_go(over).collect()).unwrap_or_default();
        if self.lines == 0 && self.chars == 0 && self.cut == 0 {
            let room = self.head_cap.saturating_sub(self.head.len());
            let (start, rest) = gone.split_at(gone.floor_char_boundary(room));
            self.head.push_str(start);
            self.split |= !start.is_empty();
            self.cut = rest.chars().count();
        } else {
            self.cut += gone.chars().count();
        }
        if over == line && end.is_some() {
            self.cut_line_gone();
        } else {
            self.drop_bare_break();
        }
    }

    /// Let go of the break that ends a cut line where that is all that is
    /// left of it: an empty line, to whoever reads it.
    fn drop_bare_break(&mut self) {
        if self.cut > 0 && self.tail.front() == Some(&b'\n') {
            self.let_go(1);
            self.cut += 1;
            self.cut_line_gone();
        }
    }

    /// The tail no longer begins in a cut line: one the head shows the start
    /// of is missing characters, and any other is missing.
    fn cut_line_gone(&mut self) {
        let cut = std::mem::take(&mut self.cut);
        if std::mem::take(&mut self.split) {
            self.chars += cut;
        } else {
            self.lines += 1;
        }
    }

    /// The kept output: the head, the cut on a line of its own — naming
    /// `log`, the file that holds all of it, when there is one — then the
    /// tail.
    #[must_use]
    pub fn render(&self, log: Option<&std::path::Path>) -> String {
        let marker = self.marker(log);
        let (front, back) = self.tail.as_slices();
        let mut out = Vec::with_capacity(self.head.len() + marker.len() + self.tail.len());
        out.extend_from_slice(self.head.as_bytes());
        out.extend_from_slice(marker.as_bytes());
        out.extend_from_slice(front);
        out.extend_from_slice(back);
        // Whole characters of UTF-8 make whole UTF-8.
        String::from_utf8(out)
            .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
    }

    /// What the two ends leave out, on a line of its own — nothing while
    /// they meet.
    fn marker(&self, log: Option<&std::path::Path>) -> String {
        let chars = self.chars + self.cut;
        if self.lines + chars == 0 {
            return String::new();
        }
        let open = !self.head.is_empty() && !self.head.ends_with('\n');
        let mark = cut_mark(self.lines, chars, log);
        format!("{}{mark}\n", if open { "\n" } else { "" })
    }
}

/// How a mark of what was left out opens, and what follows the count.
const MARK_OPEN: &str = "[… ";
const MARK_OMITTED: &str = " omitted";

/// The line that stands for what was left out between the two ends of an
/// output, or of one line of it: whole `lines`, and `chars` of a line cut in
/// two — naming `log`, the file that holds all of it, when there is one.
pub(super) fn cut_mark(lines: usize, chars: usize, log: Option<&std::path::Path>) -> String {
    let left_out: Vec<String> = [(lines, "line"), (chars, "character")]
        .into_iter()
        .filter(|&(n, _)| n > 0)
        .map(|(n, one)| super::report::count(n, one))
        .collect();
    let log = log.map_or(String::new(), |path| {
        format!(" — the full output is in {}", path.display())
    });
    format!("{MARK_OPEN}{}{MARK_OMITTED}{log}]", left_out.join(" and "))
}

/// Where a mark in `text` stands for a part of a line ([`cut_mark`]), the
/// line breaks around it included: what is before it may be the start of
/// something, and what is after it the end.
pub(crate) fn line_cuts(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut last = 0;
    text.match_indices(MARK_OPEN).filter_map(move |(at, _)| {
        let end = text[at..].find('\n').map_or(text.len(), |end| at + end + 1);
        let (left_out, _) = text[at..end].split_once(MARK_OMITTED)?;
        let chars = left_out.trim_end_matches('s').ends_with(" character");
        let own_line = at == 0 || text[..at].ends_with('\n');
        // The break before a mark right under another ends that one's line.
        (own_line && chars)
            .then(|| at.saturating_sub(1).max(std::mem::replace(&mut last, end))..end)
    })
}

/// Does a character begin at this byte of UTF-8?
fn starts_char(byte: u8) -> bool {
    byte & 0b1100_0000 != 0b1000_0000
}

impl Line {
    /// Put `c` at the cursor — over what is there, or past the end with the
    /// gap padded — the way a terminal does.
    fn put(&mut self, c: char) {
        if self.col >= self.cap {
            if self.drops || self.col != self.cells.len() {
                self.overflowed = true;
                return;
            }
            self.settle_front();
        }
        if self.col < self.cells.len() {
            self.cells[self.col] = c;
        } else {
            self.cells.resize(self.col, ' ');
            self.cells.push(c);
        }
        self.col += 1;
    }

    /// The line is as long as is held of one, written to its end: the older
    /// half of it is final. On a terminal it has long left the screen, where
    /// a `\r` goes back no further than the row the cursor is on.
    fn settle_front(&mut self) {
        let half = self.cells.len().div_ceil(2);
        self.settled.extend(self.cells.drain(..half));
        self.col -= half;
    }

    /// The line ended: it is final.
    fn end_line(&mut self) {
        self.settled.extend(self.cells.drain(..));
        self.settled.push('\n');
        self.col = 0;
    }

    /// Erase in line: 0 cursor→end, 1 start→cursor, 2 the whole line.
    fn erase_in_line(&mut self, mode: u16) {
        match mode {
            0 => self.cells.truncate(self.col),
            1 => {
                let upto = (self.col + 1).min(self.cells.len());
                self.cells[..upto].fill(' ');
            }
            _ => self.cells.clear(),
        }
    }
}

impl vte::Perform for Line {
    fn print(&mut self, c: char) {
        self.put(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' => self.end_line(),
            b'\r' => self.col = 0,
            0x08 => self.col = self.col.saturating_sub(1),
            b'\t' => self.put('\t'),
            _ => {}
        }
    }

    fn csi_dispatch(
        &mut self,
        params: &vte::Params,
        intermediates: &[u8],
        _ignore: bool,
        action: char,
    ) {
        if !intermediates.is_empty() {
            return;
        }
        let first = params
            .iter()
            .next()
            .and_then(|param| param.first().copied())
            .unwrap_or(0);
        // A count of 0 means 1, as a terminal reads it.
        let count = usize::from(first.max(1));
        match action {
            'K' => self.erase_in_line(first),
            'G' => self.col = count - 1,
            'C' => self.col += count,
            'D' => self.col = self.col.saturating_sub(count),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled(bytes: &[u8]) -> String {
        let mut fold = Fold::new();
        fold.feed(bytes);
        fold.take_settled()
    }

    #[test]
    fn a_carriage_return_redraws_the_line_in_place() {
        // curl's meter, tqdm, ffmpeg: frames over one line, reaching the
        // model once, in their final state.
        assert_eq!(settled(b"  0%\r 45%\r100%\n"), "100%\n");
    }

    #[test]
    fn the_line_in_progress_shows_its_latest_frame() {
        let mut fold = Fold::new();
        fold.feed(b"Downloading  10%");
        assert_eq!(fold.current(), "Downloading  10%");
        fold.feed(b"\rDownloading  50%");
        assert_eq!(fold.current(), "Downloading  50%");
        assert_eq!(fold.take_settled(), "", "nothing finished yet");
        fold.feed(b"\rDownloading 100%\ndone\n");
        assert_eq!(fold.take_settled(), "Downloading 100%\ndone\n");
        assert_eq!(fold.current(), "");
        assert_eq!(fold.take_settled(), "", "each line is taken once");
    }

    #[test]
    fn crlf_line_endings_read_as_plain_lines() {
        assert_eq!(settled(b"a\r\nb\r\n"), "a\nb\n");
    }

    #[test]
    fn escapes_vanish_and_erase_in_line_applies() {
        assert_eq!(settled(b"\x1b[1;31mred\x1b[0m plain\n"), "red plain\n");
        assert_eq!(settled(b"\x1b]0;a title\x07text\n"), "text\n");
        assert_eq!(settled(b"abcdef\rxy\x1b[K\n"), "xy\n");
        assert_eq!(settled(b"abcdef\x1b[2K\rz\n"), "z\n");
    }

    #[test]
    fn moving_along_the_line_by_escape_redraws_like_a_carriage_return() {
        // `CSI G` (to a column), `CSI C`/`CSI D` (forward/back): what some
        // progress drawers use instead of `\r`.
        assert_eq!(settled(b" 10%\x1b[1G 99%\n"), " 99%\n");
        assert_eq!(settled(b"ab\x1b[G\x1b[3Cz\n"), "ab z\n");
        assert_eq!(settled(b"50%\x1b[3D99%\n"), "99%\n");
        assert_eq!(settled(b"x\x1b[9Dy\n"), "y\n", "never left of the line");
    }

    #[test]
    fn a_shorter_redraw_keeps_what_it_did_not_cover() {
        // A terminal's own rule — a program that means to shorten a line
        // erases the rest of it.
        assert_eq!(settled(b"abcdef\rxy\n"), "xycdef\n");
    }

    #[test]
    fn tabs_and_trailing_spaces_are_kept() {
        // What the model copies out of `cat Makefile` must still match the
        // file byte for byte.
        assert_eq!(
            settled(b"all:\n\tcc -o a a.c  \n"),
            "all:\n\tcc -o a a.c  \n"
        );
    }

    #[test]
    fn a_backspace_steps_back_over_what_it_overwrites() {
        assert_eq!(settled(b"working |\x08/\x08-\x08\\\n"), "working \\\n");
    }

    #[test]
    fn a_character_split_across_feeds_survives() {
        let mut fold = Fold::new();
        fold.feed(b"\xe6\x97");
        fold.feed(b"\xa5\n");
        assert_eq!(fold.take_settled(), "日\n");
    }

    #[test]
    fn what_follows_a_character_split_across_feeds_survives() {
        let mut fold = Fold::new();
        fold.feed(b"\xd0");
        fold.feed("\u{438} \u{432}\n".as_bytes().split_at(1).1);
        assert_eq!(fold.take_settled(), "и в\n");
    }

    #[test]
    fn bytes_that_are_not_utf8_read_as_replacement_characters() {
        // `String::from_utf8_lossy`'s answer, which the output had before it
        // was folded.
        assert_eq!(settled(b"a\xffb\n"), "a\u{FFFD}b\n");
    }

    #[test]
    fn finishing_flushes_the_line_in_progress() {
        let mut fold = Fold::new();
        fold.feed(b"a\nb 50%\rb 99%");
        assert_eq!(fold.finish(), "a\nb 99%");
    }

    #[test]
    fn an_endless_line_stops_growing_at_its_cap() {
        let mut fold = Fold::with_line_cap(8);
        fold.feed(&[b'x'; 20]);
        assert_eq!(fold.current(), "xxxxxxxx");
        assert!(fold.overflowed());
        assert!(!Fold::new().overflowed());
    }

    #[test]
    fn a_line_longer_than_the_fold_holds_is_handed_out_in_parts() {
        // One line of JSON, a minified bundle, `base64 -w0`: past the cap the
        // line's front is out of reach of anything that would redraw it, and
        // goes ahead of its end.
        let mut fold = Fold::new();
        fold.line.cap = 8;
        fold.feed(b"one\nabcdefghijkl");
        assert_eq!(fold.take_settled(), "one\nabcd", "its front, unended");
        assert_eq!(fold.current(), "efghijkl");
        fold.feed(b"mno\rEF\ntwo\n");
        assert_eq!(
            fold.take_settled(),
            "efghEFklmno\ntwo\n",
            "a return goes back to where what is held begins"
        );
        assert!(!fold.overflowed(), "nothing of it was lost");
        // A move past the cap is not a line that long.
        fold.feed(b"\x1b[99Cx\n");
        assert_eq!(fold.take_settled(), "\n");
        assert!(fold.overflowed());
    }

    #[test]
    fn a_line_of_any_length_reads_back_as_it_was_written() {
        let mut state = 0x51DE;
        for case in 0..400 {
            let text = generated_push(&mut state).replace('\n', "|") + "\n";
            let mut fold = Fold::new();
            fold.line.cap = 2 + (next_random(&mut state) % 40) as usize;
            let mut read = String::new();
            for chunk in text
                .as_bytes()
                .chunks(1 + (next_random(&mut state) % 9) as usize)
            {
                fold.feed(chunk);
                read.push_str(&fold.take_settled());
            }
            assert_eq!(read, text, "case {case}");
            assert_eq!(fold.finish(), "");
        }
    }

    #[test]
    fn output_within_the_caps_is_kept_as_it_came() {
        let mut kept = HeadTail::with_caps(16, 16);
        kept.push("a\n\tb  \n");
        kept.push("c");
        assert_eq!(kept.render(None), "a\n\tb  \nc");
    }

    #[test]
    fn long_output_keeps_both_ends_and_marks_the_cut() {
        // A build's first error and its summary line are at opposite ends:
        // keeping one end — the head a plain call kept, the tail a terminal
        // session kept — lost the other (docs/tools/bash-tools.md).
        let mut kept = HeadTail::with_caps(6, 6);
        for n in 1..=10 {
            kept.push(&format!("{n}\n"));
        }
        assert_eq!(kept.render(None), "1\n2\n3\n[… 5 lines omitted]\n9\n10\n");
    }

    #[test]
    fn the_cut_names_the_log_that_holds_everything() {
        let mut kept = HeadTail::with_caps(2, 2);
        kept.push("a\nb\nc\n");
        assert_eq!(
            kept.render(Some(std::path::Path::new("/tmp/t/b1.output"))),
            "a\n[… 1 line omitted — the full output is in /tmp/t/b1.output]\nc\n"
        );
    }

    #[test]
    fn a_line_longer_than_the_tail_keeps_both_its_ends() {
        // One line of JSON longer than all that is kept: its middle went as
        // "1 line omitted", its start with it.
        let mut kept = HeadTail::with_caps(4, 6);
        kept.push("abcdefghijklmnop\n");
        assert_eq!(kept.render(None), "abcd\n[… 7 characters omitted]\nlmnop\n");
        assert_eq!(
            kept.render(Some(std::path::Path::new("/tmp/t/b1.output"))),
            "abcd\n[… 7 characters omitted — the full output is in /tmp/t/b1.output]\nlmnop\n"
        );
    }

    #[test]
    fn a_long_line_gives_way_by_the_character() {
        // What follows it took the whole of its end for a few bytes of room.
        let mut kept = HeadTail::with_caps(2, 8);
        kept.push("abcdefghijklmnop\n");
        kept.push("xy\n");
        assert_eq!(
            kept.render(None),
            "ab\n[… 10 characters omitted]\nmnop\nxy\n"
        );
        // Nothing left of its end: the lines after it are cut whole again.
        kept.push("1234567\n12\n");
        assert_eq!(
            kept.render(None),
            "ab\n[… 2 lines and 15 characters omitted]\n12\n"
        );
    }

    #[test]
    fn a_mark_in_a_line_is_found_and_one_between_lines_is_not() {
        let log = std::path::Path::new("/tmp/t/b1.output");
        for (lines, chars, log, found) in [
            (0, 7, None, true),
            (0, 1, Some(log), true),
            (3, 12, Some(log), true),
            (3, 0, None, false),
            (1, 0, Some(log), false),
        ] {
            let mark = cut_mark(lines, chars, log);
            let text = format!("abc\n{mark}\ndef\n");
            let cuts: Vec<_> = line_cuts(&text).collect();
            let expected = 3..text.len() - 4;
            assert_eq!(cuts, if found { vec![expected] } else { vec![] }, "{mark}");
        }
        assert_eq!(line_cuts("a [… 7 characters omitted]\n").count(), 0);
        let mark = cut_mark(0, 7, None);
        assert_eq!(line_cuts(&mark).next(), Some(0..mark.len()));
        // One under the other, as in the output of a command that prints
        // some: each its own line, and no break in both.
        let both = format!("{mark}\n{mark}\nx");
        let first = mark.len() + 1;
        assert_eq!(
            line_cuts(&both).collect::<Vec<_>>(),
            [0..first, first..2 * first]
        );
    }

    #[test]
    fn the_lines_behind_a_long_one_do_not_look_through_it_again() {
        // A minified bundle the size of the tail, then lines of a byte or
        // two: each has to push some of the bundle out.
        for line in ["y\n", "\n"] {
            let mut kept = HeadTail::new();
            LOOKED_THROUGH.with(|count| count.set(0));
            kept.push(&format!("{}\n", "x".repeat(TAIL_BYTES)));
            for _ in 0..20_000 {
                kept.push(line);
            }
            let looked = LOOKED_THROUGH.with(std::cell::Cell::get);
            assert!(looked < 4 * TAIL_BYTES, "{line:?}: {looked} bytes");
        }
    }

    #[test]
    fn a_long_line_between_the_ends_is_one_line_omitted() {
        let mut kept = HeadTail::with_caps(4, 6);
        kept.push("one\n");
        kept.push("two\nabcdefghijklmnop\n");
        assert_eq!(
            kept.render(None),
            "one\n[… 1 line and 11 characters omitted]\nlmnop\n"
        );
        kept.push("a\nbc\n");
        assert_eq!(
            kept.render(None),
            "one\n[… 2 lines omitted]\na\nbc\n",
            "with nothing of it shown, it is a line like another"
        );
    }

    #[test]
    fn a_line_that_comes_in_parts_is_one_line() {
        // As `Fold` hands out a long one — and one that does come to an end
        // the tail has room for is kept whole.
        let mut kept = HeadTail::with_caps(4, 9);
        for part in ["ab", "cd", "ef\n", "g\n"] {
            kept.push(part);
        }
        assert_eq!(kept.render(None), "abcdef\ng\n");
        kept.push("hij\n");
        assert_eq!(kept.render(None), "[… 1 line omitted]\ng\nhij\n");
        let mut kept = HeadTail::with_caps(4, 8);
        for part in ["abcdefgh", "ijklmnop", "qrst\n"] {
            kept.push(part);
        }
        assert_eq!(
            kept.render(None),
            "abcd\n[… 9 characters omitted]\nnopqrst\n"
        );
    }

    #[test]
    fn a_character_is_never_split_by_a_cut() {
        let mut kept = HeadTail::with_caps(0, 4);
        kept.push("xx日本\n");
        assert_eq!(kept.render(None), "[… 3 characters omitted]\n本\n");
        let mut kept = HeadTail::with_caps(4, 4);
        kept.push("日本語x\n");
        assert_eq!(
            kept.render(None),
            "日\n[… 2 characters omitted]\nx\n",
            "nor by the head's"
        );
    }

    /// What [`HeadTail`] keeps of `text` and says it left out, read off the
    /// whole of it: the oracle for text that comes in pushes.
    fn both_ends(text: &str, head_cap: usize, tail_cap: usize) -> String {
        // Whole lines, as many as the head has room for…
        let mut head = 0;
        for line in text.split_inclusive('\n') {
            if head + line.len() > head_cap {
                break;
            }
            head += line.len();
        }
        // …then the front of the next, if no more than its end can be kept.
        let next = text[head..].split_inclusive('\n').next().unwrap_or("");
        let front = if next.len() > tail_cap {
            next.floor_char_boundary(head_cap - head)
        } else {
            0
        };
        let from = head + front;
        if text.len() - from <= tail_cap {
            return text.to_string();
        }
        let cut = text.ceil_char_boundary(text.len() - tail_cap);
        // The line the cut falls in, or begins with. One with more left than
        // the break that ends it shows its end, if it is too long to keep.
        let start = text[..cut].rfind('\n').map_or(0, |at| at + 1);
        let end = text[start..]
            .find('\n')
            .map_or(text.len(), |at| start + at + 1);
        let whole = cut == start || end - start <= tail_cap || &text[cut..end] == "\n";
        let tail = if cut != start && whole { end } else { cut };
        // Of the split line the head shows a part, of one that is cut the
        // tail does: what is missing of those is counted in characters.
        let (mut lines, mut chars) = (0, 0);
        let mut at = from;
        for line in text[from..tail].split_inclusive('\n') {
            let partly = (front > 0 && at == from) || (!whole && at == start.max(from));
            if partly {
                chars += line.chars().count();
            } else {
                lines += 1;
            }
            at += line.len();
        }
        let mut out = text[..from].to_string();
        let left_out = match (lines, chars) {
            (0, 0) => return text.to_string(),
            (0, 1) => "1 character".to_string(),
            (0, chars) => format!("{chars} characters"),
            (1, 0) => "1 line".to_string(),
            (lines, 0) => format!("{lines} lines"),
            (1, 1) => "1 line and 1 character".to_string(),
            (1, chars) => format!("1 line and {chars} characters"),
            (lines, 1) => format!("{lines} lines and 1 character"),
            (lines, chars) => format!("{lines} lines and {chars} characters"),
        };
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out + &format!("[… {left_out} omitted]\n") + &text[tail..]
    }

    /// The next of a sequence of pseudo-random numbers (SplitMix64).
    fn next_random(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A push of a few lines as a fold hands them out — short and long, in
    /// every width UTF-8 has, the last one sometimes left unfinished.
    fn generated_push(state: &mut u64) -> String {
        const PIECES: &[&str] = &[
            "y",
            "ab",
            " ",
            "\t",
            "\u{e9}",
            "\u{65e5}",
            "\u{1F600}",
            "line of text ",
        ];
        let mut text = String::new();
        let lines = next_random(state) % 6;
        for _ in 0..lines {
            let len = match next_random(state) % 10 {
                0 => 0,
                1 => 20 + next_random(state) % 200,
                _ => next_random(state) % 6,
            };
            for _ in 0..len {
                text.push_str(PIECES[(next_random(state) % PIECES.len() as u64) as usize]);
            }
            text.push('\n');
        }
        if next_random(state).is_multiple_of(3) {
            for _ in 0..next_random(state) % 8 {
                text.push_str(PIECES[(next_random(state) % PIECES.len() as u64) as usize]);
            }
        }
        text
    }

    #[test]
    fn both_ends_are_those_of_the_whole_output() {
        let mut state = 0x7A11;
        for case in 0..3_000 {
            let (head, tail) = match next_random(&mut state) % 4 {
                0 => (HEAD_BYTES, TAIL_BYTES),
                1 => (
                    (next_random(&mut state) % 5) as usize,
                    (next_random(&mut state) % 5) as usize,
                ),
                _ => (
                    (next_random(&mut state) % 60) as usize,
                    (next_random(&mut state) % 90) as usize,
                ),
            };
            let mut kept = HeadTail::with_caps(head, tail);
            let mut whole = String::new();
            for push in 0..(next_random(&mut state) % 40) {
                let text = generated_push(&mut state);
                kept.push(&text);
                whole.push_str(&text);
                assert_eq!(
                    kept.render(None),
                    both_ends(&whole, head, tail),
                    "case {case}, push {push} ({text:?}), caps {head}/{tail}"
                );
            }
        }
    }

    #[test]
    fn a_tail_of_tiny_lines_keeps_one_buffer_the_size_of_its_text() {
        // `yes`: 24,576 two-byte lines fill a 48 KiB tail, and a `String` a
        // line cost 1.5 MiB to hold them.
        let mut kept = HeadTail::new();
        for _ in 0..100_000 {
            kept.push("y\n");
        }
        assert_eq!(kept.tail.len(), TAIL_BYTES);
        assert!(
            kept.tail.capacity() <= 2 * TAIL_BYTES,
            "{}",
            kept.tail.capacity()
        );
        let omitted = 100_000 - HEAD_BYTES / 2 - TAIL_BYTES / 2;
        assert!(
            kept.render(None)
                .contains(&format!("\n[… {omitted} lines omitted]\n"))
        );
    }

    #[test]
    fn the_two_ends_share_the_whole_output_cap() {
        assert_eq!(
            HEAD_BYTES + TAIL_BYTES,
            crate::llm::tools::TOOL_OUTPUT_MAX_BYTES
        );
        // A summary line is at the end: the tail is the larger share.
        const { assert!(TAIL_BYTES > HEAD_BYTES) };
    }
}
