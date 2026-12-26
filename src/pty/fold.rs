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
//! JSON line — so a tab stays a tab, trailing spaces stay, and a line is kept
//! whole up to the output cap rather than to a terminal's width. Cursor
//! movement between lines means nothing on a pipe and is ignored.
//!
//! [`Transcript`]: super::transcript::Transcript

/// The longest the line in progress may grow, in characters, by default —
/// the whole output's cap, which a single line can never usefully exceed.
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
    /// `\n`.
    settled: String,
    /// The most characters the line in progress may hold.
    cap: usize,
    /// A character was dropped because the line was full.
    overflowed: bool,
}

impl Fold {
    #[must_use]
    pub fn new() -> Self {
        Self::with_line_cap(DEFAULT_LINE_CAP)
    }

    /// A fold whose line in progress stops growing at `cap` characters —
    /// what [`overflowed`](Self::overflowed) then reports.
    #[must_use]
    pub fn with_line_cap(cap: usize) -> Self {
        Self {
            parser: super::parser::Parser::default(),
            line: Line {
                cap,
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
    /// in their final state.
    pub fn take_settled(&mut self) -> String {
        std::mem::take(&mut self.line.settled)
    }

    /// The line still being drawn, as it stands now.
    #[must_use]
    pub fn current(&self) -> String {
        self.line.cells.iter().collect()
    }

    /// Has a line outgrown the cap, losing characters?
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
/// split — and a count of the lines that fell between, which
/// [`render`](Self::render) marks on a line of its own. A line longer than
/// the whole tail keeps its end, and counts as one of those left out.
///
/// The tail is one run of bytes, not a `String` a line: `yes` fills a 48 KiB
/// tail with 24,576 two-byte lines, which as strings of their own cost the
/// process some 1.8 MiB for 48 KiB of text (`docs/performance/memory.md`). A line ends
/// at its `\n`, read off the bytes as the line goes; beside them are noted
/// only the two kinds of line the bytes cannot speak for — one left
/// unfinished (a command's last, at its exit) and one cut to fit (longer
/// than the whole tail) — which are rare.
#[derive(Debug, Clone)]
pub struct HeadTail {
    head: String,
    /// The head has turned a line away: everything after goes to the tail.
    head_closed: bool,
    /// The last lines, oldest first, as their bytes — whole lines of UTF-8.
    tail: std::collections::VecDeque<u8>,
    /// Where each line in the tail that does not end in `\n` ends, counted
    /// in bytes from the first the tail ever kept.
    open_ends: std::collections::VecDeque<u64>,
    /// Where each line in the tail that was cut to fit starts — counted
    /// among the omitted when it was cut, so not again when it goes.
    cut_starts: std::collections::VecDeque<u64>,
    /// How many bytes have left the tail's front: where `tail[0]` is.
    dropped: u64,
    omitted: usize,
    head_cap: usize,
    tail_cap: usize,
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
            open_ends: std::collections::VecDeque::new(),
            cut_starts: std::collections::VecDeque::new(),
            dropped: 0,
            omitted: 0,
            head_cap: head,
            tail_cap: tail,
        }
    }

    /// Take in `text`: lines each ending in `\n`, the last possibly unfinished
    /// — what [`Fold::take_settled`] hands out, then [`Fold::finish`].
    pub fn push(&mut self, text: &str) {
        for line in text.split_inclusive('\n') {
            self.push_line(line);
        }
    }

    fn push_line(&mut self, line: &str) {
        if !self.head_closed {
            if self.head.len() + line.len() <= self.head_cap {
                self.head.push_str(line);
                return;
            }
            self.head_closed = true;
        }
        let (line, cut) = if line.len() > self.tail_cap {
            let mut start = line.len() - self.tail_cap;
            while !line.is_char_boundary(start) {
                start += 1;
            }
            self.omitted += 1;
            (&line[start..], true)
        } else {
            (line, false)
        };
        // A cut can leave nothing of a line (a tail of a few bytes and a wide
        // character): it is counted, and there is nothing to keep.
        if line.is_empty() {
            return;
        }
        // Room first: the oldest lines go until the new one fits, or none are
        // left — the new line itself always stays.
        while !self.tail.is_empty() && self.tail.len() + line.len() > self.tail_cap {
            self.drop_oldest();
        }
        let at = self.dropped + self.tail.len() as u64;
        if cut {
            self.cut_starts.push_back(at);
        }
        if !line.ends_with('\n') {
            self.open_ends.push_back(at + line.len() as u64);
        }
        self.tail.extend(line.as_bytes());
    }

    /// Let the tail's oldest line go, counted among the omitted unless its
    /// cut already counted it.
    fn drop_oldest(&mut self) {
        let start = self.dropped;
        let newline = self
            .tail
            .iter()
            .position(|&byte| byte == b'\n')
            .map(|at| start + at as u64 + 1);
        let end = match (newline, self.open_ends.front().copied()) {
            (Some(newline), Some(open)) if open > newline => newline,
            (Some(newline), None) => newline,
            (_, Some(open)) => {
                self.open_ends.pop_front();
                open
            }
            // Every line kept ends at a `\n` or is noted open; were one not,
            // the whole tail would be that one line.
            (None, None) => start + self.tail.len() as u64,
        };
        if self.cut_starts.front() == Some(&start) {
            self.cut_starts.pop_front();
        } else {
            self.omitted += 1;
        }
        let len =
            usize::try_from(end - start).map_or(self.tail.len(), |len| len.min(self.tail.len()));
        self.tail.drain(..len);
        self.dropped = start + len as u64;
    }

    /// How many lines fell between the two ends so far.
    #[must_use]
    pub fn omitted(&self) -> usize {
        self.omitted
    }

    /// The kept output: the head, the cut on a line of its own — naming
    /// `log`, the file that holds all of it, when there is one — then the
    /// tail.
    #[must_use]
    pub fn render(&self, log: Option<&std::path::Path>) -> String {
        let marker = if self.omitted > 0 {
            let lines = if self.omitted == 1 { "line" } else { "lines" };
            match log {
                Some(path) => format!(
                    "[… {} {lines} omitted — the full output is in {}]\n",
                    self.omitted,
                    path.display()
                ),
                None => format!("[… {} {lines} omitted]\n", self.omitted),
            }
        } else {
            String::new()
        };
        let (front, back) = self.tail.as_slices();
        let mut out = Vec::with_capacity(self.head.len() + marker.len() + self.tail.len());
        out.extend_from_slice(self.head.as_bytes());
        out.extend_from_slice(marker.as_bytes());
        out.extend_from_slice(front);
        out.extend_from_slice(back);
        // Whole lines of UTF-8 make whole UTF-8.
        String::from_utf8(out)
            .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
    }
}

impl Line {
    /// Put `c` at the cursor — over what is there, or past the end with the
    /// gap padded — the way a terminal does.
    fn put(&mut self, c: char) {
        if self.col >= self.cap {
            self.overflowed = true;
            return;
        }
        if self.col < self.cells.len() {
            self.cells[self.col] = c;
        } else {
            self.cells.resize(self.col, ' ');
            self.cells.push(c);
        }
        self.col += 1;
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
    fn output_within_the_caps_is_kept_as_it_came() {
        let mut kept = HeadTail::with_caps(16, 16);
        kept.push("a\n\tb  \n");
        kept.push("c");
        assert_eq!(kept.render(None), "a\n\tb  \nc");
        assert_eq!(kept.omitted(), 0);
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
        assert_eq!(kept.omitted(), 5);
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
    fn a_line_longer_than_the_tail_keeps_its_end() {
        let mut kept = HeadTail::with_caps(0, 4);
        kept.push("abcdefgh\n");
        assert_eq!(kept.render(None), "[… 1 line omitted]\nfgh\n");
    }

    #[test]
    fn a_character_is_never_split_by_a_cut() {
        let mut kept = HeadTail::with_caps(0, 4);
        kept.push("xx日本\n");
        assert_eq!(kept.render(None), "[… 1 line omitted]\n本\n");
    }

    /// [`HeadTail`] as it was, a `String` a tail line — the oracle the one
    /// buffer is held to, byte for byte.
    struct LinesHeadTail {
        head: String,
        head_closed: bool,
        tail: std::collections::VecDeque<(String, bool)>,
        tail_bytes: usize,
        omitted: usize,
        head_cap: usize,
        tail_cap: usize,
    }

    impl LinesHeadTail {
        fn with_caps(head: usize, tail: usize) -> Self {
            Self {
                head: String::new(),
                head_closed: false,
                tail: std::collections::VecDeque::new(),
                tail_bytes: 0,
                omitted: 0,
                head_cap: head,
                tail_cap: tail,
            }
        }

        fn push(&mut self, text: &str) {
            for line in text.split_inclusive('\n') {
                if !self.head_closed {
                    if self.head.len() + line.len() <= self.head_cap {
                        self.head.push_str(line);
                        continue;
                    }
                    self.head_closed = true;
                }
                let (line, cut) = if line.len() > self.tail_cap {
                    let mut start = line.len() - self.tail_cap;
                    while !line.is_char_boundary(start) {
                        start += 1;
                    }
                    self.omitted += 1;
                    (&line[start..], true)
                } else {
                    (line, false)
                };
                self.tail_bytes += line.len();
                self.tail.push_back((line.to_string(), cut));
                while self.tail_bytes > self.tail_cap && self.tail.len() > 1 {
                    let Some((old, cut)) = self.tail.pop_front() else {
                        break;
                    };
                    self.tail_bytes -= old.len();
                    if !cut {
                        self.omitted += 1;
                    }
                }
            }
        }

        fn render(&self, log: Option<&std::path::Path>) -> String {
            let mut out = self.head.clone();
            if self.omitted > 0 {
                let lines = if self.omitted == 1 { "line" } else { "lines" };
                let marker = match log {
                    Some(path) => format!(
                        "[… {} {lines} omitted — the full output is in {}]\n",
                        self.omitted,
                        path.display()
                    ),
                    None => format!("[… {} {lines} omitted]\n", self.omitted),
                };
                out.push_str(&marker);
            }
            for (line, _) in &self.tail {
                out.push_str(line);
            }
            out
        }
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
    fn the_tail_in_one_buffer_keeps_what_a_string_a_line_kept() {
        let log = std::path::Path::new("/tmp/t/b1.output");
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
            let mut oracle = LinesHeadTail::with_caps(head, tail);
            for push in 0..(next_random(&mut state) % 40) {
                let text = generated_push(&mut state);
                kept.push(&text);
                oracle.push(&text);
                assert_eq!(
                    (kept.render(None), kept.omitted()),
                    (oracle.render(None), oracle.omitted),
                    "case {case}, push {push} ({text:?}), caps {head}/{tail}"
                );
            }
            assert_eq!(
                kept.render(Some(log)),
                oracle.render(Some(log)),
                "case {case}"
            );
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
        assert!(kept.open_ends.is_empty() && kept.cut_starts.is_empty());
        assert_eq!(kept.omitted(), 100_000 - HEAD_BYTES / 2 - TAIL_BYTES / 2);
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
