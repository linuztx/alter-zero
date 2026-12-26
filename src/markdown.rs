//! Pure markdown structure for assistant replies (`docs/rendering/markdown.md`).
//!
//! The model streams markdown; the picker/scrollback renderer ([`crate::ui`])
//! needs to treat **fenced code blocks** differently from prose — code must keep
//! its indentation verbatim (no word-wrap, no whitespace collapse) while prose
//! word-wraps. This module is the pure, unit-tested split: [`parse_blocks`]
//! walks the text once into [`Block`]s (prose runs vs code blocks), and
//! [`heading_level`] classifies a single prose line as an ATX heading.
//!
//! **Prefix-stable by construction.** A line's block membership is a pure
//! function of the lines *before* it (a left-to-right scan of fence state, no
//! lookahead). Appending text never reclassifies an earlier line — which is what
//! lets [`crate::ui::StreamRender::commit`] keep flushing completed lines to
//! scrollback as a reply streams (AGENTS.md invariant 2). An **unterminated**
//! fence still renders as code, identically to a closed one, so nothing changes
//! when the closing fence finally arrives.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

/// One structural block of an assistant reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A run of consecutive non-code source lines (may contain `'\n'`), wrapped
    /// as prose by the renderer.
    Prose(String),
    /// A fenced code block: the info-string language (first token, if any) and
    /// the verbatim source lines between the fences (the fences themselves are
    /// dropped).
    Code {
        /// The fence language (`` ```rust `` → `Some("rust")`, bare `` ``` `` →
        /// `None`).
        lang: Option<String>,
        /// The code's source lines, kept byte-for-byte (indentation intact).
        lines: Vec<String>,
    },
}

/// Split assistant `text` into prose, fenced-code, and **indented-code**
/// [`Block`]s.
///
/// A line opens/closes a fence when — after ≤3 leading spaces — it begins with
/// 3+ `` ` `` or `~`. The closing fence must match the opening char, be at least
/// as long, and carry no info string. An unterminated fence at end-of-text still
/// yields a trailing [`Block::Code`] (see the module docs on prefix-stability).
///
/// A run of lines each indented ≥4 spaces (or a leading tab) is a CommonMark
/// **indented code block** (`lang: None`), but only when it does *not* interrupt
/// a paragraph — it must be preceded by a blank line or start-of-text
/// (`prev_blank`). Blank lines inside the run stay part of it; the first
/// non-blank, non-indented line ends it. This mirrors codex's
/// `CodeBlockKind::Indented` (which strips the 4-space marker then re-adds a
/// 4-space prefix — net: the source indentation, which we keep verbatim).
#[must_use]
pub fn parse_blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut prose: Vec<&str> = Vec::new();
    let mut code: Vec<String> = Vec::new();
    let mut lang: Option<String> = None;
    let mut open: Option<(char, usize)> = None; // fenced: (fence char, fence length)
    let mut in_indented = false; // inside an indented (4-space) code block
    let mut prev_blank = true; // start-of-text is a blank boundary

    let flush_prose = |prose: &mut Vec<&str>, blocks: &mut Vec<Block>| {
        if !prose.is_empty() {
            blocks.push(Block::Prose(prose.join("\n")));
            prose.clear();
        }
    };

    for line in text.split('\n') {
        // Inside a fenced block: everything is code until the matching close.
        if let Some((ch, len)) = open {
            if is_closing_fence(line, ch, len) {
                blocks.push(Block::Code {
                    lang: lang.take(),
                    lines: std::mem::take(&mut code),
                });
                open = None;
            } else {
                code.push(line.to_string());
            }
            prev_blank = false;
            continue;
        }
        let blank = line.trim().is_empty();
        // Inside an indented block: blank + still-indented lines stay code; the
        // first non-blank, non-indented line ends it (and is reclassified below).
        if in_indented {
            if blank || is_indented_code_line(line) {
                code.push(line.to_string());
                prev_blank = blank;
                continue;
            }
            blocks.push(Block::Code {
                lang: None,
                lines: std::mem::take(&mut code),
            });
            in_indented = false;
        }
        if let Some((ch, len, info)) = fence_marker(line) {
            flush_prose(&mut prose, &mut blocks);
            open = Some((ch, len));
            lang = fence_lang(info);
            prev_blank = false;
        } else if !blank && prev_blank && is_indented_code_line(line) && list_item(line).is_none() {
            // An indented code block starts only after a blank/at start-of-text
            // (it cannot interrupt a paragraph) — and never on a list-marker
            // line: a 4-space `- x` after a blank is a loose list's *nested
            // item*, which the top-level indent rule would otherwise swallow
            // (see [`list_item`]). A marker line inside an already-open block
            // still continues it above.
            flush_prose(&mut prose, &mut blocks);
            in_indented = true;
            code.push(line.to_string());
            prev_blank = false;
        } else {
            prose.push(line);
            prev_blank = blank;
        }
    }
    // End of text: flush whatever is open. An unterminated fence — or a trailing
    // indented block — still renders as code (prefix-stable, see the module docs).
    if open.is_some() {
        blocks.push(Block::Code {
            lang: lang.take(),
            lines: code,
        });
    } else if in_indented {
        blocks.push(Block::Code {
            lang: None,
            lines: code,
        });
    } else {
        flush_prose(&mut prose, &mut blocks);
    }
    blocks
}

/// How the [`BlockScanner`] classifies one source line as a reply streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineKind {
    /// A non-code line (prose or heading — the renderer decides which).
    Prose,
    /// An opening fence: the block's info-string language (first token, used
    /// only to prime syntax highlighting). The renderer emits no row — the fence
    /// line and its language label are hidden.
    CodeStart(Option<String>),
    /// A verbatim code line — inside an open fence, or inside an **indented**
    /// (4-space) code block (the renderer highlights fenced code by language and
    /// indented code as plain text).
    Code,
    /// A closing fence — rendered as nothing (the fence is hidden).
    CodeEnd,
}

/// The **incremental** counterpart of [`parse_blocks`]: a left-to-right fence
/// state machine that classifies one source line at a time. Feeding the same
/// lines in order yields exactly the prose/code split [`parse_blocks`] produces,
/// but without re-scanning the whole reply — which is what lets the streaming
/// renderer stay O(new line) per chunk (`docs/rendering/markdown.md`).
///
/// Prefix-stable: a line's [`LineKind`] depends only on the lines before it, so a
/// classification, once made, never changes.
///
/// `Clone` lets the streaming renderer peek the classification of an in-progress
/// line without advancing the fence state it will resume from.
#[derive(Debug, Clone)]
pub struct BlockScanner {
    /// The open fence's `(marker char, run length)`, or `None` outside a block.
    open: Option<(char, usize)>,
    /// Whether the scanner is inside an **indented** (4-space) code block.
    in_indented: bool,
    /// Whether the previous line was blank (or this is start-of-text) — the gate
    /// that lets an indented line *start* a code block without interrupting a
    /// paragraph. Mirrors [`parse_blocks`].
    prev_blank: bool,
}

impl Default for BlockScanner {
    fn default() -> Self {
        // `prev_blank` starts true: before the first line the scanner sits at a
        // block boundary, so a leading indented line opens an indented code block.
        Self {
            open: None,
            in_indented: false,
            prev_blank: true,
        }
    }
}

impl BlockScanner {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Advance past a line the caller already knows is paragraph text — a task
    /// item's text, which no fence or indent can turn into code.
    pub fn note_prose(&mut self, line: &str) {
        self.in_indented = false;
        self.prev_blank = line.trim().is_empty();
    }

    /// Whether the scanner is inside an **indented** (4-space) code block — the
    /// state in which a blank or still-indented next line is code too.
    #[must_use]
    pub fn in_indented(&self) -> bool {
        self.in_indented
    }

    /// Whether `line`, still streaming, may be the open block's closing fence
    /// arriving: its marker and nothing else, short of the fence's length.
    #[must_use]
    pub fn may_be_closing(&self, line: &str) -> bool {
        let run = line.trim_start_matches(' ');
        self.open.is_some_and(|(ch, len)| {
            line.len() - run.len() <= 3
                && (1..len).contains(&run.len())
                && run.chars().all(|c| c == ch)
        })
    }

    /// Classify the next source `line`, advancing the fence/indent state. The
    /// verdict for a line depends only on the lines before it (a left-to-right
    /// scan), so it never changes once made — the property scrollback commits
    /// rely on. Agrees with [`parse_blocks`] line for line.
    pub fn classify(&mut self, line: &str) -> LineKind {
        // Inside a fenced block: code until the matching close.
        if let Some((ch, len)) = self.open {
            self.prev_blank = false;
            return if is_closing_fence(line, ch, len) {
                self.open = None;
                LineKind::CodeEnd
            } else {
                LineKind::Code
            };
        }
        let blank = line.trim().is_empty();
        // Inside an indented block: blank + still-indented lines stay code.
        if self.in_indented {
            if blank || is_indented_code_line(line) {
                self.prev_blank = blank;
                return LineKind::Code;
            }
            self.in_indented = false; // ended — reclassify this line below
        }
        if let Some((ch, len, info)) = fence_marker(line) {
            self.open = Some((ch, len));
            self.prev_blank = false;
            LineKind::CodeStart(fence_lang(info))
        } else if !blank
            && self.prev_blank
            && is_indented_code_line(line)
            && list_item(line).is_none()
        {
            // Start an indented code block (its first line is code content, so
            // there is no separate `CodeStart` — the renderer highlights it plain).
            // Never on a list-marker line — that is a loose list's nested item
            // (see [`list_item`]); a marker line inside an already-open block
            // still continues it above. Mirrors [`parse_blocks`].
            self.in_indented = true;
            self.prev_blank = false;
            LineKind::Code
        } else {
            self.prev_blank = blank;
            LineKind::Prose
        }
    }
}

/// Whether `line` closes an open fence of char `ch` and length `len` — the same
/// family, at least as long, and no info string.
fn is_closing_fence(line: &str, ch: char, len: usize) -> bool {
    matches!(
        fence_marker(line),
        Some((c, l, info)) if c == ch && l >= len && info.trim().is_empty()
    )
}

/// Whether `line` is deep enough to be a CommonMark **indented code** line — it
/// begins with 4 spaces or a leading tab (a tab counts as ≥4 columns). Whether it
/// actually *is* code also depends on context (not interrupting a paragraph); the
/// caller ([`parse_blocks`] / [`BlockScanner`]) applies that `prev_blank` gate.
#[must_use]
pub fn is_indented_code_line(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t')
}

/// If `line` is a CommonMark **thematic break** (horizontal rule) — after ≤3
/// leading spaces, a run of ≥3 of the *same* marker among `-`, `*`, `_`,
/// optionally separated by spaces/tabs, and nothing else — return the marker
/// char. The marker matters to the caller: a `-` rule is ambiguous with a setext
/// `H2` underline, so the renderer only honours it after a blank line, whereas
/// `*`/`_` are unambiguous. Codex renders any of these as a `———` em-dash rule
/// (`markdown_render.rs`'s `Event::Rule`).
#[must_use]
pub fn thematic_break(line: &str) -> Option<char> {
    thematic_marker_run(line).and_then(|(marker, count)| (count >= 3).then_some(marker))
}

/// The single-family marker run of a would-be thematic break: after ≤3 leading
/// spaces (a leading tab is ≥4 columns — indented code, never a rule), a line
/// holding only one of `-`/`*`/`_` plus spaces/tabs — returned as
/// `(marker, count)`. `None` when any other char, a mixed family, or nothing
/// but whitespace appears. The one scan [`thematic_break`] (≥3 markers) and
/// [`is_partial_thematic_break`] (1–2 so far) both read.
fn thematic_marker_run(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 || trimmed.starts_with('\t') {
        return None;
    }
    let marker = trimmed.chars().find(|c| !matches!(c, ' ' | '\t'))?;
    if !matches!(marker, '-' | '*' | '_') {
        return None;
    }
    let mut count = 0usize;
    for c in trimmed.chars() {
        if c == marker {
            count += 1;
        } else if c != ' ' && c != '\t' {
            return None;
        }
    }
    Some((marker, count))
}

/// Whether `line` is a *partial* thematic-break run — after ≤3 leading spaces,
/// only marker chars of a single family (`-`/`*`/`_`) and spaces/tabs, with
/// **1–2** markers so far, so appending another marker could flip it to a `———`
/// rule. The streaming renderer withholds such a trailing line whole — exactly
/// like [`is_partial_fence`] — so a narrow-width wrap can't commit a prose row
/// the completed rule then rewrites (the differential test covers width 3 up).
/// Deliberately conservative: it also covers list-marker starts like `- ` (which
/// settle to prose the instant a non-marker char arrives), whose brief withholding
/// is harmless — [`crate::ui::StreamRender::finish`] flushes them.
#[must_use]
pub fn is_partial_thematic_break(line: &str) -> bool {
    // 1–2 markers and nothing else → a third marker would open a rule.
    thematic_marker_run(line).is_some_and(|(_, count)| (1..3).contains(&count))
}

/// Whether `line` is a *partial* ATX heading — after ≤3 leading spaces, a bare
/// run of 1–6 `#` and nothing else. Such a line is already a (level-N, empty)
/// heading, but its **style is not settled**: another `#` deepens the level (a
/// different modifier set) and a 7th flips it to prose — so at a width
/// narrower than the run, its wrapped rows must not reach scrollback yet
/// (exactly the [`is_partial_fence`] situation). A space or text after the
/// `#`s settles the level; any other leading char was never a heading.
#[must_use]
pub fn is_partial_heading(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false; // 4+ spaces of indent is indented code, never a heading
    }
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    (1..=6).contains(&hashes) && hashes == trimmed.len()
}

/// Whether `line` opens a fenced code block (a fence delimiter whose info
/// string a backtick fence allows) — the test a lazy paragraph continuation
/// must fail, since a fence interrupts a paragraph.
#[must_use]
pub fn is_fence_opener(line: &str) -> bool {
    fence_marker(line).is_some()
}

/// If `line` is a fence delimiter — after ≤3 leading spaces, 3+ of `` ` `` or
/// `~` — return `(marker char, run length, info string)`. CommonMark: the info
/// string of a *backtick* fence may not contain a backtick (such a line is
/// inline code, not a fence — treating it as an opener would swallow the rest
/// of the reply as an unterminated block); a tilde fence's info string may.
fn fence_marker(line: &str) -> Option<(char, usize, &str)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None; // 4+ spaces of indent is indented code, not a fence
    }
    for marker in ['`', '~'] {
        let len = trimmed.chars().take_while(|&c| c == marker).count();
        if len >= 3 {
            let info = &trimmed[len..];
            if marker == '`' && info.contains('`') {
                return None;
            }
            return Some((marker, len, info));
        }
    }
    None
}

/// Whether `line` is a *partial* fence opener — after ≤3 leading spaces, a bare
/// run of **one or two** `` ` `` or `~` and nothing else — so streaming a third
/// marker would flip it from prose to a [`LineKind::CodeStart`], collapsing its
/// wrapped prose row(s) into a single dim label row.
///
/// This is the one non-code line whose block classification is *not yet settled*:
/// the streaming renderer must withhold such a trailing line whole (like an
/// in-code line), or at a narrow width — where the 1–2 marker chars wrap into ≥2
/// rows — it could commit a prose row that the third marker then rewrites,
/// breaking the immutable-scrollback invariant.
#[must_use]
pub fn is_partial_fence(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false; // 4+ spaces of indent is indented code, never a fence
    }
    for marker in ['`', '~'] {
        let run = trimmed.chars().take_while(|&c| c == marker).count();
        // 1–2 markers *and* nothing after them: a third marker would open a fence.
        if (1..3).contains(&run) && run == trimmed.chars().count() {
            return true;
        }
    }
    false
}

/// The language of a fence info string: the first token before a comma/space/tab
/// (`"rust,no_run"` → `"rust"`, `"rust title=x"` → `"rust"`), or `None` when
/// empty.
#[must_use]
pub fn fence_lang(info: &str) -> Option<String> {
    info.trim()
        .split([',', ' ', '\t'])
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Classify a single (prose) line as an ATX heading: `Some((level, text))` where
/// `text` is the content with the leading `#`s and following spaces stripped, or
/// `None` when the line isn't a heading (no `#`, no space after the `#`s, >6
/// `#`s, or >3 leading spaces of indent).
#[must_use]
pub fn heading_level(line: &str) -> Option<(u8, &str)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None; // 4+ spaces of indent is indented code
    }
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let after = &trimmed[hashes..];
    // ATX headings need a space after the `#`s (a bare `###` is an empty heading).
    if after.is_empty() {
        return Some((hashes as u8, ""));
    }
    if !after.starts_with(' ') {
        return None;
    }
    // CommonMark's optional closing sequence: a run of `#`s that is the whole
    // content or follows a space is not content (`## Title ##` → `Title`).
    let content = after.trim_start_matches(' ').trim_end();
    let unclosed = content.trim_end_matches('#');
    let content = if unclosed.is_empty() {
        ""
    } else if unclosed.ends_with(' ') {
        unclosed.trim_end()
    } else {
        content
    };
    Some((hashes as u8, content))
}

// --- GFM pipe tables (`docs/rendering/markdown.md`). A table is a header row, a
// **delimiter row** (`|---|:-:|`), and zero+ data rows — all pipe-delimited.
// Detection needs one line of lookahead (a header is only a header if the next
// line is a delimiter), and a new row can widen an already-emitted column, so
// tables are **not** prefix-stable: the renderer buffers a table block whole and
// commits it only once it closes ([`crate::ui::AssistantRenderer`]). These pure
// helpers do the row/delimiter parsing. ---

/// Per-column text alignment a table's delimiter row declares (GFM): `:--` left,
/// `:-:` center, `--:` right, `---` unspecified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    /// No colon — the renderer left-aligns.
    None,
    /// `:---` — explicitly left.
    Left,
    /// `:--:` — centered.
    Center,
    /// `---:` — right-aligned.
    Right,
}

/// The line with its ≤3 leading spaces stripped, or `None` when it is indented
/// ≥4 columns (a leading tab or 4 spaces is indented code, never a table) — the
/// shared indent gate for every table helper here, mirroring [`fence_marker`].
fn table_indent(line: &str) -> Option<&str> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 || trimmed.starts_with('\t') {
        return None;
    }
    Some(trimmed.trim_end())
}

/// Whether `s` holds a `|` that is **not** backslash-escaped — the cell separator
/// that marks a candidate table row.
fn has_unescaped_pipe(s: &str) -> bool {
    let mut esc = false;
    for ch in s.chars() {
        if esc {
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '|' {
            return true;
        }
    }
    false
}

/// Whether `line` is a *candidate* table row — after ≤3 leading spaces, it holds
/// an unescaped `|`. This is only a candidate: a header row becomes a real table
/// only when the **next** line is a [`table_delimiter`] (the one-line lookahead
/// the renderer resolves by buffering — see `docs/rendering/markdown.md`).
#[must_use]
pub fn is_table_row(line: &str) -> bool {
    table_indent(line).is_some_and(has_unescaped_pipe)
}

/// Whether `line` could **open** a table block — a candidate header row: a
/// table row that additionally carries the **leading pipe** (after the ≤3
/// spaces of indent). GFM makes the leading pipe optional, but honouring the
/// headerless form is incompatible with streaming to immutable scrollback:
/// ANY growing prose line could turn into a table header the moment a later
/// `|` streamed in (`` `span`a `` → `` `span`a | b ``), retroactively
/// re-drawing rows already committed as a grid. A leading `|` decides
/// candidacy at the line's **first** character instead, so ordinary prose
/// commits progressively and can never be re-shaped — and it is the form
/// models actually emit. Data rows *inside* a confirmed table keep the loose
/// [`is_table_row`], including the hard-wrapped-tail re-join
/// (docs/rendering/table-streaming.md).
#[must_use]
pub fn is_table_header_candidate(line: &str) -> bool {
    table_indent(line).is_some_and(|t| t.starts_with('|'))
}

/// Split a table row into its **trimmed, unescaped** cell texts. Optional leading
/// and trailing pipes are dropped; interior empty cells (`a || b`) are kept; a
/// `\|` is an escaped literal pipe inside a cell, not a separator. Returns empty
/// for an indented-code line (never a table row).
#[must_use]
pub fn table_cells(line: &str) -> Vec<String> {
    match table_indent(line) {
        Some(body) => split_cells(body),
        None => Vec::new(),
    }
}

/// Split an already-indent-stripped table row body into trimmed, unescaped cells.
fn split_cells(body: &str) -> Vec<String> {
    let body = body.strip_prefix('|').unwrap_or(body);
    let mut cells: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut esc = false;
    for ch in body.chars() {
        if esc {
            // Only the pipe escape is the table's own (GFM): it keeps a pipe
            // inside its cell. Every other escape belongs to the inline parser
            // the cell meets next, so the pair passes through untouched —
            // `\*x\*` stays literal `*x*`, never italic.
            if ch != '|' {
                cur.push('\\');
            }
            cur.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '|' {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    if esc {
        cur.push('\\'); // a lone trailing backslash is literal
    }
    // Push the final cell unless it is the empty remainder left by a trailing
    // pipe (the optional closing delimiter). A pipe-free single cell still counts.
    if !cur.trim().is_empty() || cells.is_empty() {
        cells.push(cur.trim().to_string());
    }
    cells
}

/// A table row split before its **last cell**, the one no `|` has closed
/// yet: everything up to and including its last unescaped `|` — the
/// boundary `split_cells` splits at — and the source after it. A row with no
/// pipe is all last cell. On a row still streaming only that cell can hold a
/// destination still arriving ([`forming_link`]): every cell before it is
/// complete, and a `[label](https://x` there is the literal text its `|`
/// made it.
#[must_use]
pub fn split_last_cell(row: &str) -> (&str, &str) {
    let bytes = row.as_bytes();
    let mut start = 0;
    let mut j = 0;
    while j < bytes.len() {
        match bytes[j] {
            // The escaped byte is skipped; `|` and `\` are ASCII, so a
            // multibyte character's own bytes are never taken for either.
            b'\\' => j += 2,
            b'|' => {
                j += 1;
                start = j;
            }
            _ => j += 1,
        }
    }
    row.split_at(start)
}

/// If `line` is a table **delimiter row** — after ≤3 leading spaces, an unescaped
/// pipe plus cells each matching `:?-+:?` (dashes with optional alignment colons)
/// — return the per-column [`Alignment`]s, else `None`. Requiring a pipe keeps a
/// bare `---` a [`thematic_break`], not a one-column delimiter (the renderer only
/// consults this after a candidate header, so the header supplies the column
/// count it must match).
#[must_use]
pub fn table_delimiter(line: &str) -> Option<Vec<Alignment>> {
    let body = table_indent(line)?;
    if !has_unescaped_pipe(body) {
        return None;
    }
    let cells = split_cells(body);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for cell in &cells {
        let left = cell.starts_with(':');
        let right = cell.ends_with(':');
        let dashes = cell.strip_prefix(':').unwrap_or(cell);
        let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
        if dashes.is_empty() || !dashes.bytes().all(|b| b == b'-') {
            return None;
        }
        aligns.push(match (left, right) {
            (true, true) => Alignment::Center,
            (true, false) => Alignment::Left,
            (false, true) => Alignment::Right,
            (false, false) => Alignment::None,
        });
    }
    Some(aligns)
}

// --- Inline markdown (`docs/rendering/markdown.md`). A prose line's emphasis (`*`/`_`,
// `**`/`__`, and both at once), `~~strike~~`, `` `code` ``, `[text](url)` /
// `![alt](url)`, `<url>` autolinks, backslash escapes and HTML entities parse
// into a tree of styled spans; [`crate::ui`] maps each node to a `Style`.
// Emphasis follows CommonMark's **delimiter-run algorithm** — the flanking
// rules, the rule of three, a closing `***` split between the two openers it
// closes — the parse codex's pulldown-cmark pass makes, with one relaxation
// for CJK text ([`DelimRun::new`]). It is **line-local**: an unclosed marker
// stays literal, so a *complete* source line's styling is final (its frozen
// rows never restyle). A *trailing partial* line with an unsettled construct
// is withheld from scrollback ([`has_open_inline`], wired into
// [`crate::ui::StreamRender::commit`]) until it settles. ---

/// One inline node of a prose line. `Bold`/`Italic`/`Strike`/`Link` nest (their
/// content is itself parsed), so `**bold _and italic_**` is a `Bold` holding an
/// `Italic`; `Code`, `Image` alt text and `Url` text are literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    /// Literal text (escapes and entities already resolved).
    Text(String),
    /// `**bold**` / `__bold__`.
    Bold(Vec<Inline>),
    /// `*italic*` / `_italic_`.
    Italic(Vec<Inline>),
    /// `~~strikethrough~~`.
    Strike(Vec<Inline>),
    /// `` `inline code` `` — rendered literally, in the code colour.
    Code(String),
    /// `[text](url)` — the text nests; the target goes behind it as a
    /// hyperlink or after it in parentheses, the renderer's choice
    /// (`docs/rendering/links.md` *Labelled links*).
    Link {
        /// The link's display text (parsed for nested emphasis).
        text: Vec<Inline>,
        /// The link target: what a click opens, shown as ` (url)` after the
        /// text wherever it is not hidden behind it.
        url: String,
    },
    /// `![alt](url)` — rendered as its alt text (the URL is dropped).
    Image {
        /// The image's alt text.
        alt: String,
    },
    /// An autolink — `<https://…>` or `<me@example.com>` — shown as its bare
    /// text, the angle brackets dropped, and linked to `target` (the address
    /// gains `mailto:`).
    Url {
        /// What the reader sees: the URL or address as written.
        text: String,
        /// What a click opens.
        target: String,
    },
}

/// How deep a line may nest: the quotes and list items its text is in, and
/// the nodes of that text one inside the other. A marker or a link that would
/// go deeper is text. Prose nests two or three, but a model stuck on one
/// character can write a hundred thousand of it, and each would be one more
/// bar on every row, or one more level for whatever walks the tree to recurse
/// into, dropping it included. Such a line used to run the app out of memory
/// or out of stack.
pub(crate) const MAX_NESTING: usize = 32;

/// Parse a prose `line` into inline nodes (`docs/rendering/markdown.md`). Left-to-right,
/// line-local: an unclosed or non-flanking marker stays literal, so the result
/// of a **complete** line is final (prefix-stable once the line ends). It
/// nests `MAX_NESTING` deep at most.
#[must_use]
pub fn parse_inline(text: &str) -> Vec<Inline> {
    InlineScan::scan(text).into_inlines()
}

/// Whether `text` (a still-growing trailing line) holds an **unsettled** inline
/// construct a later character could still resolve — and so restyle text
/// already emitted: an emphasis/strike opener with no closer yet, a code span
/// with no closing run, a link or image whose brackets or parens are open, an
/// autolink or entity still forming. The streaming committer withholds such a
/// line whole (like an in-code line) until it settles, keeping scrollback
/// immutable. A non-flanking `*` (`2 * 3`), an intraword `_` (`foo_bar`), an
/// escaped marker or a settled literal `[a]` is **not** open.
#[must_use]
pub fn has_open_inline(text: &str) -> bool {
    // A marker at the very END of the growing line is *undecided*, not
    // settled: an emphasis run's flanking — whether it opens at all — is
    // determined by the character that hasn't streamed in yet ("~~" + "s"
    // hides the tildes and strikes what follows; "~~" + " " keeps them
    // literal); a `!` becomes an image opener if a `[` lands next; a trailing
    // backtick may be a closing run the next char EXTENDS (`` `x` `` + `` ` ``
    // → `` `x`` `` — the exact-run match breaks and the settled-looking span
    // reverts to literal); a `\` escapes the next character, a `<` may open an
    // autolink and an `&` an entity. Either way the already-wrapped text would
    // restyle, so the committer must withhold the line. A complete line
    // settles these on its own (end-of-line means no follower), which is why
    // the check lives here and not in [`parse_inline`].
    if text
        .chars()
        .next_back()
        .is_some_and(|c| matches!(c, '*' | '_' | '~' | '!' | '`' | '\\' | '<' | '&'))
    {
        return true;
    }
    InlineScan::scan(text).open
}

/// A link or image whose **destination is still arriving**, on a line still
/// streaming ([`forming_link`]): its label closed, its `(` opened, and no
/// `)` matching it yet, so the destination runs to the end of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormingLink<'a> {
    /// The line up to and including the destination's `(`: the text before
    /// the link, then its `[label](` or `![alt](`.
    pub head: &'a str,
    /// The source between the label's brackets, as written.
    pub label: &'a str,
    /// Whether it is an image (`![alt](`), which shows only its alt text.
    pub image: bool,
    /// The source after the `(` so far: the rest of the line.
    pub target: &'a str,
}

impl FormingLink<'_> {
    /// The destination so far as the finished link will read it: the part
    /// of [`Self::target`] that is its address — a `<…>`-bracketed one's
    /// inside (all of it, before its `>` arrives), else everything up to
    /// the first space, an optional `"title"` after it dropped — with
    /// escapes resolved, as `link_destination` reads a closed one.
    #[must_use]
    pub fn destination(&self) -> String {
        let target = self.target.trim_start();
        match target.strip_prefix('<') {
            Some(inside) if !inside.contains('>') => unescape_punct(inside),
            _ => link_destination(target),
        }
    }
}

/// The last link or image in `text` — the inline content of a line still
/// streaming — whose **destination is still arriving**: its `(` follows a
/// closed label and no `)` matches it, so it runs to the end of the text.
/// Where several are open, the last is the one the next `)` closes.
///
/// The strip previews such a line with the link as it is so far rather
/// than as its raw source (`ui::inline::preview_forming_link`;
/// `docs/rendering/links.md` *A link still forming*). A line that has ended
/// is never passed here, so an unclosed link stays the literal text
/// CommonMark makes it. `None` for anything else: a complete link, a label
/// still open (`[the do`), a `[label]` no `(` has followed yet, brackets
/// inside a code span or escaped.
#[must_use]
pub fn forming_link(text: &str) -> Option<FormingLink<'_>> {
    // Nearly every line has no `](` at all, and is told apart without a parse.
    if !text.contains("](") {
        return None;
    }
    let Forming {
        bracket,
        paren,
        image,
    } = InlineScan::scan(text).forming?;
    Some(FormingLink {
        head: &text[..=paren],
        // The `]` sits right before the `(`.
        label: &text[bracket + 1..paren - 1],
        image,
        target: &text[paren + 1..],
    })
}

/// The characters that open and close emphasis, strikethrough and code spans.
const MARKERS: [char; 4] = ['*', '_', '~', '`'];

/// `text` — the inline source of a line still streaming — closed where it
/// stands, so it reads as it will once the markers it has open are closed
/// (`docs/rendering/markdown.md` *A marker still open*):
///
/// - a code span or emphasis still open is closed after its last character:
///   ``Run `cargo te`` previews as ``Run `cargo te` ``;
/// - a marker the text ends on, which the next character makes an opener, a
///   closer or plain text, is left out until that character arrives;
/// - an opener that isn't at the start of a word — a product's `5*3`, a
///   glob's `src/*.rs` — or that is longer than any emphasis (`****1234`) is
///   taken for the text it nearly always turns out to be, and stays;
/// - so does one with no room left to nest in (`MAX_NESTING`).
///
/// Only the strip previews with this: a line that has ended keeps an unclosed
/// marker as the literal text CommonMark makes it, and no row of an open
/// line reaches scrollback ([`has_open_inline`]). The finished line is never
/// narrower than its preview, so what the strip shows only grows. Text with
/// nothing open comes back untouched.
#[must_use]
pub fn close_open_markers(text: &str) -> Cow<'_, str> {
    // Nearly every line has no marker at all, and is told apart without a
    // parse.
    if !text.contains(MARKERS) {
        return Cow::Borrowed(text);
    }
    let undecided = trailing_markers(text);
    let scan = InlineScan::scan(text);
    if scan.open_code.is_none() && scan.open_words(text).next().is_none() {
        // Whatever the text ends on either closed what was open, and stays,
        // or matched nothing yet.
        return Cow::Borrowed(if undecided < text.len() && !scan.ends_on_a_node() {
            &text[..undecided]
        } else {
            text
        });
    }
    // The markers it ends on go, and what they had closed is open again: the
    // closers below put it back.
    let text = &text[..undecided];
    let mut closed = String::with_capacity(text.len() + 8);
    match InlineScan::scan(text).open_code {
        // A run with nothing but spaces after it is the marker the text
        // ends on, a space later.
        Some((at, run)) if text[at + run..].trim().is_empty() => {
            return close_open_markers(&text[..at]);
        }
        Some((_, run)) => {
            // Backticks it ends on are the closing run, still arriving: no
            // backslash escapes one inside a code span.
            closed.push_str(text.trim_end_matches('`'));
            closed.extend(std::iter::repeat_n('`', run));
        }
        None => closed.push_str(text),
    }
    let scan = InlineScan::scan(&closed);
    let open = scan.words_with_room(&closed);
    let Some(outermost) = open.last() else {
        return if closed == text {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(closed)
        };
    };
    // An opener that is staying text is escaped, or a closer appended below
    // would pair with it; the ones outside the outermost it closes can't be
    // reached.
    let mut out = String::with_capacity(closed.len() + 16);
    let mut from = 0;
    for run in scan
        .open_runs()
        .filter(|run| run.at > outermost.at && !run.opens_a_word(&closed))
    {
        out.push_str(&closed[from..run.at]);
        for _ in 0..run.len {
            out.push('\\');
            out.push(run.ch);
        }
        from = run.at + run.len;
    }
    out.push_str(&closed[from..]);
    // A closer after a space, or after a backslash, would close nothing.
    out.truncate(out.trim_end().len());
    if ends_escaping(&out) {
        out.pop();
    }
    for run in open {
        out.extend(std::iter::repeat_n(run.ch, run.len));
    }
    Cow::Owned(out)
}

/// `line`, still streaming, without what it opens on while the next character
/// decides what that is and it holds nothing else past its quote and list
/// markers (`docs/rendering/markdown.md` *A marker still open*): a `*` may
/// become a list item, bold text or a rule across the page, a backtick a code
/// span or a fence, and an item's `[x]` its task box. The strip draws none of
/// them until it knows.
#[must_use]
pub fn without_undecided_opening(line: &str) -> &str {
    let head = &line[..trailing_markers(line)];
    if block_prefix_len(head) == head.len() {
        return head;
    }
    let (prefix, content) = line.split_at(block_prefix_len(line));
    let in_item = prefix.trim_end().ends_with(|c: char| "-*+.)".contains(c));
    let forming_box = matches!(content, "[" | "[ " | "[x" | "[X" | "[ ]" | "[x]" | "[X]");
    if in_item && forming_box { prefix } else { line }
}

/// Where the markers `text` ends on begin: its length when it ends on none.
/// One a backslash escapes is text, not a marker.
fn trailing_markers(text: &str) -> usize {
    let head = text.trim_end_matches(MARKERS).len();
    // The markers are ASCII, one byte each.
    if head < text.len() && ends_escaping(&text[..head]) {
        head + 1
    } else {
        head
    }
}

/// Whether `text` ends on a backslash that would escape the next character:
/// an odd run of them.
fn ends_escaping(text: &str) -> bool {
    text.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1
}

/// One delimiter run (`*`, `_`, or a `~~` pair) and what CommonMark's flanking
/// rules let it do.
#[derive(Debug, Clone, Copy)]
struct DelimRun {
    /// The marker character.
    ch: char,
    /// The byte offset of its first marker.
    at: usize,
    /// Markers not yet consumed by a match.
    len: usize,
    /// The run's original length (the rule of three reads it).
    orig: usize,
    /// Whether the run may open emphasis.
    can_open: bool,
    /// Whether the run may close emphasis.
    can_close: bool,
}

impl DelimRun {
    /// The run of `ch` spanning `text[start..end]`, its abilities read off the
    /// characters around it (CommonMark's left/right-flanking rules; the line's
    /// ends count as whitespace). `_` additionally refuses to open or close
    /// inside a word, so `snake_case` stays literal.
    ///
    /// One relaxation: CJK text puts no spaces between words, so a run whose
    /// outer neighbour is a CJK character is not held to the punctuation clause
    /// on that side — `**标题：**内容` (a closer after fullwidth punctuation,
    /// before a CJK letter) and `这是**“引用”**` both still emphasize, where
    /// strict CommonMark leaves the markers showing.
    fn new(text: &str, start: usize, end: usize, ch: char) -> Self {
        let prev = text[..start].chars().next_back();
        let next = text[end..].chars().next();
        let prev_ws = prev.is_none_or(char::is_whitespace);
        let next_ws = next.is_none_or(char::is_whitespace);
        let prev_punct = prev.is_some_and(is_inline_punct);
        let next_punct = next.is_some_and(is_inline_punct);
        let prev_cjk = prev.is_some_and(is_cjk);
        let next_cjk = next.is_some_and(is_cjk);
        let left = !next_ws && (!next_punct || prev_ws || prev_punct || prev_cjk);
        let right = !prev_ws && (!prev_punct || next_ws || next_punct || next_cjk);
        let (can_open, can_close) = if ch == '_' {
            (
                left && (!right || prev_punct),
                right && (!left || next_punct),
            )
        } else {
            (left, right)
        };
        let len = end - start; // the markers are ASCII: bytes == chars
        Self {
            ch,
            at: start,
            len,
            orig: len,
            can_open,
            can_close,
        }
    }
}

impl DelimRun {
    /// Whether the run, at its place in `text`, stands at the start of a word
    /// — where emphasis opens in prose. The flanking rules let a run open in
    /// the middle of one too, which is a product or a power (`5*3`, `2**3`)
    /// far more often, and before a path's next part, which is a glob
    /// (`src/*.rs`, `**/*.rs`). A run longer than bold italic's three is a
    /// masked number (`****1234`), or a blank to fill in.
    /// [`close_open_markers`] leaves those as text.
    fn opens_a_word(&self, text: &str) -> bool {
        if self.orig > 3 {
            return false;
        }
        let after = self.at + self.orig;
        let starts = match text[..self.at].chars().next_back() {
            None => true,
            Some(c) if c.is_ascii() => c.is_ascii_whitespace() || "([{<\"'-:,;|!?>*_~".contains(c),
            // CJK puts no space between words; any other letter is one.
            Some(c) => !c.is_alphanumeric() || is_cjk(c),
        };
        let leads = match text[after..].chars().next() {
            None => false,
            Some(c) if self.orig > 1 => c != '/',
            Some(c) => {
                !c.is_ascii() || c.is_ascii_alphanumeric() || "`\"'([{<$@#\\*_~!".contains(c)
            }
        };
        starts && leads
    }
}

/// CommonMark's punctuation class for flanking: ASCII punctuation, or any other
/// character that is neither alphanumeric nor whitespace (Unicode punctuation
/// and symbols — `“`, `：`, an emoji).
fn is_inline_punct(c: char) -> bool {
    c.is_ascii_punctuation() || (!c.is_ascii() && !c.is_alphanumeric() && !c.is_whitespace())
}

/// Whether `c` is a CJK character — ideographs, kana, hangul, and the CJK and
/// fullwidth punctuation blocks — for [`DelimRun::new`]'s relaxation.
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF
            | 0x2E80..=0x2FDF
            | 0x2FF0..=0x31FF
            | 0x3200..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA960..=0xA97F
            | 0xAC00..=0xD7FF
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFFEF
            | 0x20000..=0x2FA1F
            | 0x30000..=0x3134F)
}

/// One piece of a line being parsed: text, a finished node, a delimiter run
/// still waiting for its match, or a slot emptied by one.
#[derive(Debug)]
enum Piece {
    Text(String),
    Node(Inline),
    Delim(DelimRun),
    Gone,
}

/// The inline parse of one line: its pieces as a linked list over an arena
/// (so wrapping a matched span never shifts indices), the delimiter stack of
/// CommonMark's algorithm, and whether anything is still unsettled.
struct InlineScan {
    pieces: Vec<Piece>,
    prev: Vec<Option<usize>>,
    next: Vec<Option<usize>>,
    head: Option<usize>,
    tail: Option<usize>,
    /// Arena ids of delimiter pieces in line order; `None` once removed.
    stack: Vec<Option<usize>>,
    /// An unsettled construct was seen (see [`has_open_inline`]).
    open: bool,
    /// The first backtick run nothing closes — its byte offset and length:
    /// the code span the next run of that length would make
    /// ([`close_open_markers`]).
    open_code: Option<(usize, usize)>,
    /// The last link or image whose destination no `)` closes — one still
    /// arriving ([`forming_link`]).
    forming: Option<Forming>,
    /// How deep the nodes here may nest: [`MAX_NESTING`], less the links the
    /// text is the label of.
    room: usize,
}

/// Where a link or image with a destination still arriving sits in its line
/// ([`InlineScan::forming`]).
#[derive(Debug, Clone, Copy)]
struct Forming {
    /// The byte offset of its label's `[`.
    bracket: usize,
    /// The byte offset of its destination's `(`.
    paren: usize,
    /// Whether a `!` before the `[` makes it an image.
    image: bool,
}

#[cfg(test)]
thread_local! {
    /// How many bytes [`InlineScan::scan`] has been given on this thread —
    /// what a test reads to pin a cost by counting it.
    static SCANNED_BYTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };

    /// How many steps [`InlineScan::clear`] and [`backtick_runs`] have taken
    /// on this thread: slots cleared, and bytes looked through.
    static STEPS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many bytes [`InlineScan::scan`] has been given on this thread so far.
#[cfg(test)]
fn scanned_bytes() -> u64 {
    SCANNED_BYTES.with(std::cell::Cell::get)
}

/// How many [`STEPS`] parsing `line` takes.
#[cfg(test)]
fn steps_to_parse(line: &str) -> u64 {
    let before = STEPS.with(std::cell::Cell::get);
    let _ = parse_inline(line);
    STEPS.with(std::cell::Cell::get) - before
}

impl InlineScan {
    /// Tokenize `text` and resolve its emphasis.
    fn scan(text: &str) -> Self {
        Self::scan_to(text, MAX_NESTING)
    }

    /// [`Self::scan`], its nodes nesting `room` deep at most.
    fn scan_to(text: &str, room: usize) -> Self {
        #[cfg(test)]
        SCANNED_BYTES.with(|n| n.set(n.get() + text.len() as u64));
        let mut scan = Self {
            pieces: Vec::new(),
            prev: Vec::new(),
            next: Vec::new(),
            head: None,
            tail: None,
            stack: Vec::new(),
            open: false,
            open_code: None,
            forming: None,
            room,
        };
        let brackets = Brackets::new(text);
        // Where the last run of backticks of each length starts, read off the
        // line when the first is met.
        let mut last_runs = None;
        let mut plain = String::new();
        // The `!` of the last `![` no image was made from: its `[` is next.
        let mut bang = None;
        let mut i = 0;
        while i < text.len() {
            let rest = &text[i..];
            let c = rest.chars().next().expect("i is a char boundary < len");
            match c {
                '\\' => {
                    // A backslash escapes ASCII punctuation: the char is literal
                    // and never a delimiter. Anything else keeps the backslash.
                    match rest[1..].chars().next() {
                        Some(n) if n.is_ascii_punctuation() => {
                            plain.push(n);
                            i += 1 + n.len_utf8();
                        }
                        _ => {
                            plain.push('\\');
                            i += 1;
                        }
                    }
                }
                '`' => {
                    let last_runs = last_runs.get_or_insert_with(|| {
                        backtick_runs(text, i)
                            .map(|(start, len)| (len, start))
                            .collect::<HashMap<_, _>>()
                    });
                    if let Some((node, next)) = code_at(text, i, last_runs) {
                        scan.push_text(&mut plain);
                        scan.push(Piece::Node(node));
                        i = next;
                    } else {
                        // No closing run of the same length: the run is literal
                        // for now, but one could still arrive.
                        let run = rest.bytes().take_while(|&b| b == b'`').count();
                        plain.push_str(&rest[..run]);
                        scan.open = true;
                        scan.open_code.get_or_insert((i, run));
                        i += run;
                    }
                }
                '!' if rest.starts_with("![") => {
                    if let Some((node, next)) = image_at(text, i, &brackets) {
                        scan.push_text(&mut plain);
                        scan.push(Piece::Node(node));
                        i = next;
                    } else {
                        scan.open |= link_openable(text, i, &brackets);
                        plain.push('!');
                        bang = Some(i);
                        i += 1;
                    }
                }
                '[' => {
                    if let Some((node, next)) = link_at(text, i, &brackets, room) {
                        scan.push_text(&mut plain);
                        scan.push(Piece::Node(node));
                        i = next;
                    } else {
                        // An image's `[` lands here too, right past its `!`.
                        if let Some(paren) = open_destination(text, i, &brackets) {
                            scan.forming = Some(Forming {
                                bracket: i,
                                paren,
                                image: bang.is_some_and(|bang| bang + 1 == i),
                            });
                        }
                        scan.open |= link_openable(text, i, &brackets);
                        plain.push('[');
                        i += 1;
                    }
                }
                '<' => {
                    if let Some((node, next)) = autolink_at(text, i) {
                        scan.push_text(&mut plain);
                        scan.push(Piece::Node(node));
                        i = next;
                    } else {
                        scan.open |= autolink_forming(&rest[1..]);
                        plain.push('<');
                        i += 1;
                    }
                }
                '&' => {
                    if let Some((decoded, len)) = entity_at(rest) {
                        plain.push_str(&decoded);
                        i += len;
                    } else {
                        scan.open |= entity_forming(&rest[1..]);
                        plain.push('&');
                        i += 1;
                    }
                }
                '*' | '_' | '~' => {
                    let run = rest.bytes().take_while(|&b| b == c as u8).count();
                    // Strikethrough is a `~~` pair; any other tilde run is text.
                    let delim = (c != '~' || run == 2)
                        .then(|| DelimRun::new(text, i, i + run, c))
                        .filter(|d| d.can_open || d.can_close);
                    match delim {
                        Some(d) => {
                            scan.push_text(&mut plain);
                            let id = scan.push(Piece::Delim(d));
                            scan.stack.push(Some(id));
                        }
                        None => plain.push_str(&rest[..run]),
                    }
                    i += run;
                }
                _ => {
                    plain.push(c);
                    i += c.len_utf8();
                }
            }
        }
        scan.push_text(&mut plain);
        scan.process_emphasis();
        // A run that can still open, unmatched, waits on a closer that may
        // stream in later.
        if scan.open_runs().next().is_some() {
            scan.open = true;
        }
        scan
    }

    /// The runs that can still open emphasis and that nothing has closed, in
    /// line order, each with the markers it has left.
    fn open_runs(&self) -> impl Iterator<Item = DelimRun> + '_ {
        self.stack
            .iter()
            .flatten()
            .filter_map(|&id| match self.pieces[id] {
                Piece::Delim(d) if d.can_open && d.len > 0 => Some(d),
                _ => None,
            })
    }

    /// The [`Self::open_runs`] of `text`, the line scanned, that stand where
    /// emphasis opens in prose ([`DelimRun::opens_a_word`]).
    fn open_words<'a>(&'a self, text: &'a str) -> impl Iterator<Item = DelimRun> + 'a {
        self.open_runs().filter(|run| run.opens_a_word(text))
    }

    /// The [`Self::open_words`] of `text` that a closer each can still follow,
    /// innermost first: as many as nest, one around the other and around the
    /// nodes already inside them, within the room there is.
    fn words_with_room(&self, text: &str) -> Vec<DelimRun> {
        let mut open = self.open_words(text).collect::<Vec<_>>();
        let mut words = Vec::new();
        let mut nested = 0;
        for id in std::iter::successors(self.tail, |&id| self.prev[id]) {
            match &self.pieces[id] {
                Piece::Node(node) => nested = nested.max(nesting(node)),
                Piece::Delim(run) if open.last().is_some_and(|last| last.at == run.at) => {
                    // One node for each pair of its markers, one for an odd one.
                    nested += run.len.div_ceil(2);
                    if nested > self.room {
                        break;
                    }
                    words.extend(open.pop());
                }
                _ => {}
            }
        }
        words
    }

    /// Whether the line ends on a finished node: every marker it ends on
    /// closed something.
    fn ends_on_a_node(&self) -> bool {
        std::iter::successors(self.tail, |&id| self.prev[id])
            // A run every marker of which was matched is no text.
            .find(|&id| !matches!(self.pieces[id], Piece::Delim(d) if d.len == 0))
            .is_some_and(|id| matches!(self.pieces[id], Piece::Node(_)))
    }

    /// Append a piece at the end of the list, returning its arena id.
    fn push(&mut self, piece: Piece) -> usize {
        let id = self.pieces.len();
        self.pieces.push(piece);
        self.prev.push(self.tail);
        self.next.push(None);
        match self.tail {
            Some(t) => self.next[t] = Some(id),
            None => self.head = Some(id),
        }
        self.tail = Some(id);
        id
    }

    /// Flush the accumulated plain text as a piece (nothing when empty).
    fn push_text(&mut self, plain: &mut String) {
        if !plain.is_empty() {
            self.push(Piece::Text(std::mem::take(plain)));
        }
    }

    /// The delimiter run behind arena id `id`.
    fn delim(&self, id: usize) -> DelimRun {
        match self.pieces[id] {
            Piece::Delim(d) => d,
            _ => unreachable!("the stack holds only delimiter pieces"),
        }
    }

    /// CommonMark's `process_emphasis` over the whole delimiter stack: each
    /// closer, left to right, takes the nearest compatible opener; the pieces
    /// between them become one `Bold`/`Italic`/`Strike` node. `openers_bottom`
    /// remembers, per kind of closer, how far back a search already came up
    /// empty, which keeps a line full of unmatched markers linear.
    fn process_emphasis(&mut self) {
        let mut openers_bottom: Vec<((char, bool, usize), usize)> = Vec::new();
        // Every slot before this one is cleared: an opener there had no room.
        let mut floor = 0;
        let mut pos = 0;
        while pos < self.stack.len() {
            let Some(cid) = self.stack[pos] else {
                pos += 1;
                continue;
            };
            let closer = self.delim(cid);
            if !closer.can_close || closer.len == 0 {
                pos += 1;
                continue;
            }
            let key = (closer.ch, closer.can_open, closer.orig % 3);
            let bottom = openers_bottom
                .iter()
                .find(|(k, _)| *k == key)
                .map_or(0, |&(_, b)| b);
            let found = (bottom..pos).rev().find(|&p| {
                self.stack[p].is_some_and(|oid| {
                    let opener = self.delim(oid);
                    opener.ch == closer.ch
                        && opener.can_open
                        && opener.len > 0
                        && !((opener.can_close || closer.can_open)
                            && (opener.orig + closer.orig).is_multiple_of(3)
                            && !(opener.orig.is_multiple_of(3) && closer.orig.is_multiple_of(3)))
                })
            });
            let found = found.filter(|&op| {
                let fits = self.has_room_between(op, cid);
                if !fits {
                    // The opener is text, and so is every one before it:
                    // whatever closes those closes around this too.
                    self.clear(floor..op + 1);
                    floor = op + 1;
                }
                fits
            });
            let Some(op) = found else {
                match openers_bottom.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, b)) => *b = pos,
                    None => openers_bottom.push((key, pos)),
                }
                if !closer.can_open {
                    self.stack[pos] = None;
                }
                pos += 1;
                continue;
            };
            let oid = self.stack[op].expect("found on the stack");
            let opener = self.delim(oid);
            let used = if closer.ch == '~' || (opener.len >= 2 && closer.len >= 2) {
                2
            } else {
                1
            };
            let children = self.take_between(oid, cid);
            let node = match (closer.ch, used) {
                ('~', _) => Inline::Strike(children),
                (_, 2) => Inline::Bold(children),
                _ => Inline::Italic(children),
            };
            self.insert_between(oid, cid, Piece::Node(node));
            self.clear(op + 1..pos);
            if let Piece::Delim(d) = &mut self.pieces[oid] {
                d.len -= used;
                if d.len == 0 {
                    self.stack[op] = None;
                }
            }
            if let Piece::Delim(d) = &mut self.pieces[cid] {
                d.len -= used;
                if d.len == 0 {
                    self.stack[pos] = None;
                    pos += 1;
                }
            }
        }
    }

    /// Whether one more node, around everything between the opener at `op` on
    /// the stack and the closer behind arena id `closer`, still nests no
    /// deeper than `room`.
    fn has_room_between(&self, op: usize, closer: usize) -> bool {
        let nested = std::iter::successors(self.stack[op], |&id| self.next[id])
            .take_while(|&id| id != closer)
            .map(|id| match &self.pieces[id] {
                Piece::Node(node) => nesting(node),
                _ => 0,
            })
            .max()
            .unwrap_or(0);
        nested < self.room
    }

    /// Take the runs in `slots` off the stack: what is left of them is text.
    fn clear(&mut self, slots: Range<usize>) {
        #[cfg(test)]
        STEPS.with(|n| n.set(n.get() + slots.len() as u64));
        self.stack[slots].fill(None);
    }

    /// Detach every piece strictly between arena ids `from` and `to`,
    /// returning them as inline nodes (an unmatched run between them is
    /// literal text now).
    fn take_between(&mut self, from: usize, to: usize) -> Vec<Inline> {
        let mut out = Vec::new();
        let mut cur = self.next[from];
        while let Some(id) = cur {
            if id == to {
                break;
            }
            cur = self.next[id];
            let piece = std::mem::replace(&mut self.pieces[id], Piece::Gone);
            push_piece_inline(&mut out, piece);
        }
        self.next[from] = Some(to);
        self.prev[to] = Some(from);
        out
    }

    /// Link a new piece between adjacent arena ids `from` and `to`.
    fn insert_between(&mut self, from: usize, to: usize, piece: Piece) {
        let id = self.pieces.len();
        self.pieces.push(piece);
        self.prev.push(Some(from));
        self.next.push(Some(to));
        self.next[from] = Some(id);
        self.prev[to] = Some(id);
    }

    /// The finished nodes in line order, adjacent text merged.
    fn into_inlines(mut self) -> Vec<Inline> {
        let mut out = Vec::new();
        let mut cur = self.head;
        while let Some(id) = cur {
            cur = self.next[id];
            let piece = std::mem::replace(&mut self.pieces[id], Piece::Gone);
            push_piece_inline(&mut out, piece);
        }
        out
    }
}

/// How many nodes stand one inside the other in `node`, itself included; none
/// in one that holds no others.
fn nesting(node: &Inline) -> usize {
    match node {
        Inline::Bold(inner)
        | Inline::Italic(inner)
        | Inline::Strike(inner)
        | Inline::Link { text: inner, .. } => 1 + inner.iter().map(nesting).max().unwrap_or(0),
        Inline::Text(_) | Inline::Code(_) | Inline::Image { .. } | Inline::Url { .. } => 0,
    }
}

/// Append `piece` to `out` as inline nodes, merging text into a preceding text
/// node: a delimiter run's unconsumed markers are literal text by now.
fn push_piece_inline(out: &mut Vec<Inline>, piece: Piece) {
    let text = match piece {
        Piece::Text(t) => t,
        Piece::Delim(d) if d.len > 0 => d.ch.to_string().repeat(d.len),
        Piece::Delim(_) | Piece::Gone => return,
        Piece::Node(node) => {
            out.push(node);
            return;
        }
    };
    if let Some(Inline::Text(last)) = out.last_mut() {
        last.push_str(&text);
    } else {
        out.push(Inline::Text(text));
    }
}

/// Parse a `` ` ``-delimited code span at byte `i`: a run of N backticks closed by
/// the next run of **exactly** N. One leading/trailing space is stripped (unless
/// the content is all spaces), per CommonMark. `last_runs` is where the last run
/// of each length starts, so a run nothing closes is known for one at once: each
/// used to read the rest of the line to find out.
fn code_at(text: &str, i: usize, last_runs: &HashMap<usize, usize>) -> Option<(Inline, usize)> {
    let mut runs = backtick_runs(text, i);
    let (_, run) = runs.next()?;
    last_runs.get(&run).filter(|&&last| last > i)?;
    let (close, _) = runs.find(|&(_, len)| len == run)?;
    let code = strip_code_span(&text[i + run..close]);
    Some((Inline::Code(code), close + run))
}

/// Every run of backticks from byte `from` of `text` on: where it starts, and how
/// long it is.
fn backtick_runs(text: &str, from: usize) -> impl Iterator<Item = (usize, usize)> {
    let bytes = text.as_bytes();
    let mut at = from;
    std::iter::from_fn(move || {
        let before = bytes[at..].iter().take_while(|&&b| b != b'`').count();
        let start = at + before;
        let len = bytes[start..].iter().take_while(|&&b| b == b'`').count();
        at = start + len;
        #[cfg(test)]
        STEPS.with(|n| n.set(n.get() + (before + len) as u64));
        (len > 0).then_some((start, len))
    })
}

/// Strip one leading and trailing space from a code span's content unless it is
/// entirely spaces (CommonMark), so `` ` x ` `` → `x`.
fn strip_code_span(content: &str) -> String {
    if content.len() >= 2
        && content.starts_with(' ')
        && content.ends_with(' ')
        && !content.trim().is_empty()
    {
        content[1..content.len() - 1].to_string()
    } else {
        content.to_string()
    }
}

/// Every `[`…`]` and `(`…`)` pair of a line, matched in one pass — depth
/// tracked per kind, a backslash skipping the byte after it — which is the
/// pairing a forward scan from each opener would find. A line of unclosed
/// brackets used to rescan its rest for every `[` (twice: once to try the
/// link, once to ask whether it could still form), which made a 25 KB line
/// of `![` cost over a second per render.
struct Brackets {
    /// `(open, close)` byte offsets of matched `[`/`]` pairs, sorted by open.
    square: Vec<(usize, usize)>,
    /// The same for `(`/`)`.
    round: Vec<(usize, usize)>,
}

impl Brackets {
    fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        let (mut square, mut round) = (Vec::new(), Vec::new());
        let (mut open_square, mut open_round) = (Vec::new(), Vec::new());
        let mut j = 0;
        while j < bytes.len() {
            match bytes[j] {
                b'\\' => {
                    j += 2; // skip the escaped byte
                    continue;
                }
                b'[' => open_square.push(j),
                b']' => {
                    if let Some(open) = open_square.pop() {
                        square.push((open, j));
                    }
                }
                b'(' => open_round.push(j),
                b')' => {
                    if let Some(open) = open_round.pop() {
                        round.push((open, j));
                    }
                }
                _ => {}
            }
            j += 1;
        }
        square.sort_unstable();
        round.sort_unstable();
        Self { square, round }
    }

    /// The content between a `[` at byte `i` and its matching `]`, plus the
    /// byte index just past the `]`.
    fn square<'a>(&self, text: &'a str, i: usize) -> Option<(&'a str, usize)> {
        Self::content(&self.square, text, i)
    }

    /// The content between a `(` at byte `i` and its matching `)`, plus the
    /// byte index just past the `)`.
    fn round<'a>(&self, text: &'a str, i: usize) -> Option<(&'a str, usize)> {
        Self::content(&self.round, text, i)
    }

    fn content<'a>(pairs: &[(usize, usize)], text: &'a str, i: usize) -> Option<(&'a str, usize)> {
        let k = pairs.binary_search_by_key(&i, |&(open, _)| open).ok()?;
        let close = pairs[k].1;
        Some((&text[i + 1..close], close + 1))
    }
}

/// Parse a `[text](url)` link at byte `i` (`text[i] == '['`), nesting `room`
/// deep at most, itself included. `None` where there is no room for it.
fn link_at(text: &str, i: usize, brackets: &Brackets, room: usize) -> Option<(Inline, usize)> {
    let room = room.checked_sub(1)?;
    let (label, after_label) = brackets.square(text, i)?;
    let (url, next) = brackets.round(text, after_label)?;
    Some((
        Inline::Link {
            text: InlineScan::scan_to(label, room).into_inlines(),
            url: link_destination(url),
        },
        next,
    ))
}

/// Parse an `![alt](url)` image at byte `i` (`text[i..]` starts `![`).
fn image_at(text: &str, i: usize, brackets: &Brackets) -> Option<(Inline, usize)> {
    let (alt, after_alt) = brackets.square(text, i + 1)?;
    let (_url, next) = brackets.round(text, after_alt)?;
    Some((
        Inline::Image {
            alt: unescape_punct(alt),
        },
        next,
    ))
}

/// The destination inside a link's parens: a `<…>`-bracketed target, else
/// everything up to the first space — an optional `"title"` after it is
/// dropped, as codex's parser drops it — with escapes resolved.
fn link_destination(paren: &str) -> String {
    let paren = paren.trim();
    let dest = match paren.strip_prefix('<').and_then(|p| p.split_once('>')) {
        Some((inner, _)) => inner,
        None => paren.split_whitespace().next().unwrap_or(""),
    };
    unescape_punct(dest)
}

/// `s` with each backslash-escaped ASCII punctuation character unescaped — a
/// link target or alt text keeps none of the escapes its source needed.
fn unescape_punct(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(&n) = chars.peek()
            && n.is_ascii_punctuation()
        {
            out.push(n);
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether a `[`/`![` at byte `i` could still grow into a link — its bracket is
/// unclosed, or closed but the `(url)` part is still incomplete (or could yet
/// begin). A `[a]` followed by a non-`(` char is settled literal, not openable.
fn link_openable(text: &str, i: usize, brackets: &Brackets) -> bool {
    let open = if text[i..].starts_with('!') { i + 1 } else { i };
    let Some((_, after_label)) = brackets.square(text, open) else {
        return true; // bracket still open
    };
    match text[after_label..].chars().next() {
        None => true, // `[label]` at end — `(` could still follow
        Some('(') => brackets.round(text, after_label).is_none(), // `(url` unclosed
        Some(_) => false, // `[label]x` — settled, not a link
    }
}

/// The byte offset of the `(` after the label opening at byte `i`
/// (`text[i] == '['`) when no `)` matches it — a destination still arriving,
/// which then runs to the end of `text` ([`forming_link`]).
fn open_destination(text: &str, i: usize, brackets: &Brackets) -> Option<usize> {
    let (_, after_label) = brackets.square(text, i)?;
    (text[after_label..].starts_with('(') && brackets.round(text, after_label).is_none())
        .then_some(after_label)
}

/// Parse an autolink at byte `i` (`text[i] == '<'`): a URL — a 2–32 character
/// scheme, a `:`, then no space, `<` or `>` — or an email address, closed by
/// `>`. Anything else (`<div>`, `a < b`) is not one.
fn autolink_at(text: &str, i: usize) -> Option<(Inline, usize)> {
    let rest = &text[i + 1..];
    // The body ends at the first character an autolink cannot hold, which
    // must be the closing `>` — a scan bounded by one word.
    let end = rest.find(|c: char| c == '>' || c == '<' || c.is_whitespace() || c.is_control())?;
    let body = &rest[..end];
    if !rest[end..].starts_with('>') || body.is_empty() {
        return None;
    }
    let node = if is_uri_autolink(body) {
        Inline::Url {
            text: body.to_string(),
            target: body.to_string(),
        }
    } else if is_email_autolink(body) {
        Inline::Url {
            text: body.to_string(),
            target: format!("mailto:{body}"),
        }
    } else {
        return None;
    };
    Some((node, i + 1 + end + 1))
}

/// Whether `body` is a CommonMark absolute URI: a scheme of 2–32 characters
/// (a letter, then letters, digits, `+`, `.` or `-`), a `:`, then the rest.
fn is_uri_autolink(body: &str) -> bool {
    let Some(colon) = body.find(':') else {
        return false;
    };
    let scheme = &body[..colon];
    (2..=32).contains(&scheme.len())
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

/// Whether `c` may appear in an email autolink's local part.
fn is_email_local_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || ".!#$%&'*+/=?^_`{|}~-".contains(c)
}

/// Whether `body` is a CommonMark email autolink: a local part, `@`, then
/// dot-separated labels of letters, digits and inner hyphens.
fn is_email_autolink(body: &str) -> bool {
    let Some((local, domain)) = body.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.chars().all(is_email_local_char)
        && !domain.is_empty()
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

/// Whether `rest` — everything after a `<` up to the line's end — could still
/// grow into an autolink: no `>` yet, nothing an autolink can't hold, and
/// still on the way to a scheme or an address.
fn autolink_forming(rest: &str) -> bool {
    if rest
        .chars()
        .any(|c| c == '>' || c == '<' || c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let scheme_prefix = match rest.find(':') {
        Some(colon) => {
            let scheme = &rest[..colon];
            (2..=32).contains(&scheme.len())
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        }
        None => {
            rest.len() <= 32
                && rest.chars().next().is_none_or(|c| c.is_ascii_alphabetic())
                && rest
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        }
    };
    let email_prefix = match rest.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && local.chars().all(is_email_local_char)
                && domain
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
        }
        None => rest.chars().all(is_email_local_char),
    };
    scheme_prefix || email_prefix
}

/// The named HTML entities decoded in prose — the ones a model actually emits.
/// Anything else stays literal, as an unknown `&name;` does in CommonMark.
const ENTITIES: &[(&str, &str)] = &[
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", "\u{a0}"),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("hellip", "…"),
    ("mdash", "—"),
    ("ndash", "–"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("bull", "•"),
    ("middot", "·"),
    ("times", "×"),
    ("divide", "÷"),
    ("plusmn", "±"),
    ("minus", "−"),
    ("deg", "°"),
    ("micro", "µ"),
    ("para", "¶"),
    ("sect", "§"),
    ("cent", "¢"),
    ("pound", "£"),
    ("euro", "€"),
    ("yen", "¥"),
    ("larr", "←"),
    ("rarr", "→"),
    ("uarr", "↑"),
    ("darr", "↓"),
    ("harr", "↔"),
    ("lArr", "⇐"),
    ("rArr", "⇒"),
    ("hArr", "⇔"),
    ("le", "≤"),
    ("ge", "≥"),
    ("ne", "≠"),
    ("asymp", "≈"),
    ("infin", "∞"),
    ("check", "✓"),
    ("cross", "✗"),
    ("star", "☆"),
    ("hearts", "♥"),
    ("zwj", "\u{200d}"),
    ("zwnj", "\u{200c}"),
    ("ensp", "\u{2002}"),
    ("emsp", "\u{2003}"),
    ("thinsp", "\u{2009}"),
];

/// Decode an entity at the start of `rest` (`rest` starts with `&`): a named
/// one from [`ENTITIES`], or a decimal (`&#169;`) / hex (`&#x2014;`) character
/// reference — an invalid or zero code point becomes U+FFFD, as CommonMark
/// says. Returns the text and the entity's byte length.
fn entity_at(rest: &str) -> Option<(String, usize)> {
    // An entity name or number is short and ASCII: bound the look-ahead so a
    // line of `&`s stays linear.
    let body_len = rest[1..]
        .bytes()
        .take(33)
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'#')
        .count();
    if rest.as_bytes().get(1 + body_len) != Some(&b';') {
        return None;
    }
    let body = &rest[1..1 + body_len];
    let decoded = if let Some(num) = body.strip_prefix('#') {
        let (digits, radix) = match num.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16),
            None => (num, 10),
        };
        let max = if radix == 16 { 6 } else { 7 };
        if digits.is_empty() || digits.len() > max || !digits.chars().all(|c| c.is_digit(radix)) {
            return None;
        }
        let code = u32::from_str_radix(digits, radix).ok()?;
        let c = char::from_u32(code)
            .filter(|&c| c != '\0')
            .unwrap_or('\u{fffd}');
        c.to_string()
    } else {
        ENTITIES
            .iter()
            .find(|(name, _)| *name == body)
            .map(|(_, value)| (*value).to_string())?
    };
    Some((decoded, body_len + 2))
}

/// Whether `rest` — everything after an `&` up to the line's end — could still
/// become an entity once its `;` arrives.
fn entity_forming(rest: &str) -> bool {
    let body = rest
        .strip_prefix('#')
        .map_or(rest, |n| n.strip_prefix(['x', 'X']).unwrap_or(n));
    rest.len() <= 32 && body.chars().all(|c| c.is_ascii_alphanumeric())
}

// --- List items and blockquotes (`docs/rendering/markdown.md`). Both are **line-local**
// (classified by the line's own prefix), so a complete line's rendering is final
// — prefix-stable while streaming, no holdback needed. [`crate::ui`] styles the
// marker and hangs the wrapped continuation under the text. ---

/// A list item's marker: a `-`/`*`/`+` bullet, or an ordered `N.`/`N)` number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListMarker {
    /// `-`, `*`, or `+` — all rendered as one bullet glyph, but the char is
    /// kept: CommonMark starts a new list when it changes.
    Bullet(char),
    /// `N.` or `N)` — the number and its `.`/`)` delimiter.
    Ordered(u64, char),
}

/// A parsed list item: its leading indent (nesting), marker, and the text after
/// the marker (leading spaces trimmed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem<'a> {
    /// Leading spaces before the marker — the nesting indent, kept on render.
    pub indent: usize,
    /// The bullet or ordered marker.
    pub marker: ListMarker,
    /// The item's content (inline-parsed and hang-wrapped by the renderer).
    pub content: &'a str,
}

/// If `line` is a list item — any run of leading spaces, then a `-`/`*`/`+`
/// bullet or an `N.`/`N)` ordered marker **followed by a space** (or nothing) —
/// return its parts. A marker with no following space (`-x`, `1.x`) is prose; a
/// bare `---` is a thematic break (its marker isn't space-separated); a **tab**
/// indent is code, never a list. The caller checks [`thematic_break`] first, so
/// `- - -` / `* * *` stay rules.
///
/// The indent is deliberately uncapped: CommonMark's "4+ spaces is indented
/// code" rule is a *top-level* rule — inside a list, a 4-space-indented marker
/// is a **nested item**, and a line-local parser can't see the enclosing list.
/// Models nest 2 or 4 spaces per level, so capping at 3 collapsed every third
/// level to column 0 (prose wrap swallowed the indent — a child bullet rendered
/// *outdented* below its own parent). The scanners keep genuine indented code
/// working by exempting only marker lines ([`parse_blocks`]/[`BlockScanner`]).
#[must_use]
pub fn list_item(line: &str) -> Option<ListItem<'_>> {
    let trimmed = line.trim_start_matches(' ');
    let indent = line.len() - trimmed.len();
    let first = trimmed.chars().next()?;
    if matches!(first, '-' | '*' | '+') {
        return list_content(&trimmed[1..]).map(|content| ListItem {
            indent,
            marker: ListMarker::Bullet(first),
            content,
        });
    }
    let digits: usize = trimmed.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits) {
        let after = &trimmed[digits..];
        let delim = after.chars().next()?;
        if matches!(delim, '.' | ')') {
            let num = trimmed[..digits].parse().ok()?;
            return list_content(&after[1..]).map(|content| ListItem {
                indent,
                marker: ListMarker::Ordered(num, delim),
                content,
            });
        }
    }
    None
}

/// The content after a list marker: `Some(text)` when what follows is empty or
/// begins with a space (a real marker), `None` otherwise (`-x` is prose). Leading
/// spaces are trimmed off the content.
fn list_content(after_marker: &str) -> Option<&str> {
    if after_marker.is_empty() {
        return Some("");
    }
    after_marker
        .strip_prefix(' ')
        .map(|rest| rest.trim_start_matches(' '))
}

/// Whether `line` is a *partial* list marker — leading spaces, then a marker
/// with nothing after it yet: a bare run of 1–9 ASCII digits, the same run
/// closed by `.`/`)`, or a lone `-`/`*`/`+`. Whatever streams in next decides
/// what the line is: a space makes it a list item — a container that styles
/// the marker, sets the item apart from a multi-line sibling and indents the
/// lines after it — while anything else leaves it prose (`1.5`, `+x`), so
/// the streaming committer withholds it, exactly like [`is_partial_heading`].
/// The indent is uncapped to match [`list_item`]: a `    5` can settle into a
/// *nested* `    5. …`.
#[must_use]
pub fn is_partial_list_marker(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if matches!(trimmed, "-" | "*" | "+") {
        return true;
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    (1..=9).contains(&digits) && matches!(&trimmed[digits..], "" | "." | ")")
}

/// `line` with the tabs in its **block prefix** — the indentation, quote
/// markers and list markers its containers are read from — expanded to
/// spaces at CommonMark's four-column tab stops, which codex's parser reads
/// too: `\t- child` under `- parent` nests like `    - child` instead of
/// staying text that shows its `-`. A tab past the prefix is content and
/// stays (code expands its own). Borrowed when the prefix holds no tab.
#[must_use]
pub fn expand_prefix_tabs(line: &str) -> Cow<'_, str> {
    let end = block_prefix_len(line);
    if !line.as_bytes()[..end].contains(&b'\t') {
        return Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut col = 0;
    // The prefix is ASCII (spaces, tabs, `>`, markers), so a byte is a column.
    for b in line[..end].bytes() {
        if b == b'\t' {
            let stop = 4 - col % 4;
            out.extend(std::iter::repeat_n(' ', stop));
            col += stop;
        } else {
            out.push(char::from(b));
            col += 1;
        }
    }
    out.push_str(&line[end..]);
    Cow::Owned(out)
}

/// The byte length of `line`'s block prefix: runs of spaces and tabs, `>`
/// quote markers, and list markers (`-`, `*`, `+`, `N.`, `N)`) followed by a
/// space, a tab or the line's end.
fn block_prefix_len(line: &str) -> usize {
    let bytes = line.as_bytes();
    let mut i = 0;
    loop {
        while bytes.get(i).is_some_and(|b| matches!(b, b' ' | b'\t')) {
            i += 1;
        }
        let marker_end = match bytes.get(i) {
            Some(b'>') => {
                i += 1;
                continue;
            }
            Some(b'-' | b'*' | b'+') => i + 1,
            Some(_) => {
                let digits = bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count();
                if !(1..=9).contains(&digits) || !matches!(bytes.get(i + digits), Some(b'.' | b')'))
                {
                    return i;
                }
                i + digits + 1
            }
            None => return i,
        };
        if !matches!(bytes.get(marker_end), None | Some(b' ' | b'\t')) {
            return i;
        }
        i = marker_end;
    }
}

/// Whether the still-growing trailing `line` has a **block prefix** the next
/// character could still change — a partial list marker, fence, heading run or
/// thematic run — at the top level *or behind the quote markers and list
/// markers the line already holds* (`> -`, `- 1`, `> > ##`). The renderer
/// gives a line's container prefixes structure (a quote, an item it indents
/// under, the blank row that sets a block apart), so until the prefix
/// settles none of the line's rows may reach scrollback. Conservative by
/// design: a complete thematic run (`---`) is still unsettled while it trails,
/// since `--- x` would be prose, and over-withholding only delays a commit.
#[must_use]
pub fn has_unsettled_block_prefix(line: &str) -> bool {
    let line = expand_prefix_tabs(line);
    let mut rest: &str = &line;
    loop {
        let t = rest.trim_start_matches(' ');
        if is_partial_list_marker(t)
            || is_partial_fence(t)
            || is_partial_heading(t)
            || thematic_marker_run(t).is_some()
        {
            return true;
        }
        if let Some(inner) = t.strip_prefix('>') {
            rest = inner;
            continue;
        }
        match list_item(t) {
            // After a task box the line is paragraph text, whatever it says.
            Some(item) if !item.content.is_empty() && task_box(item.content).0.is_none() => {
                rest = item.content;
            }
            _ => return false,
        }
    }
}

/// Split a GFM task box off a list item's content: `[ ]`, `[x]` or `[X]`
/// followed by whitespace — returns whether it is ticked and the text after
/// it. A bare `[x]` with nothing after it is not a box (codex leaves it
/// literal). What follows a box is the item's paragraph text, never another
/// block marker.
#[must_use]
pub fn task_box(content: &str) -> (Option<bool>, &str) {
    let done = match content.get(..3) {
        Some("[ ]") => false,
        Some("[x]" | "[X]") => true,
        _ => return (None, content),
    };
    match content[3..].strip_prefix([' ', '\t']) {
        Some(rest) => (Some(done), rest.trim_start_matches([' ', '\t'])),
        None => (None, content),
    }
}

/// If `line` is a blockquote — after ≤3 leading spaces, a `>` — return its inner
/// text (one optional space after the `>` stripped). A nested `> >` yields the
/// inner `> …`, which the renderer shows as quoted text.
#[must_use]
pub fn block_quote(line: &str) -> Option<&str> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let rest = trimmed.strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_item_detects_bullets_and_ordered() {
        let b = list_item("- hello").unwrap();
        assert_eq!(b.indent, 0);
        assert_eq!(b.marker, ListMarker::Bullet('-'));
        assert_eq!(b.content, "hello");
        let n = list_item("  2) world").unwrap();
        assert_eq!(n.indent, 2);
        assert_eq!(n.marker, ListMarker::Ordered(2, ')'));
        assert_eq!(n.content, "world");
        assert_eq!(
            list_item("* star").unwrap().marker,
            ListMarker::Bullet('*'),
            "the bullet's char is kept: CommonMark starts a new list when it changes"
        );
        assert_eq!(
            list_item("10. ten").unwrap().marker,
            ListMarker::Ordered(10, '.')
        );
        // Task-list items are ordinary bullets whose `[x]` stays literal text.
        assert_eq!(list_item("- [x] done").unwrap().content, "[x] done");
    }

    #[test]
    fn list_item_rejects_non_lists() {
        assert!(list_item("---").is_none(), "thematic break, not a list");
        assert!(list_item("1.no space").is_none());
        assert!(list_item("-nospace").is_none());
        assert!(list_item("plain").is_none());
        assert!(
            list_item("\t- tab indented").is_none(),
            "tab indent is code"
        );
    }

    #[test]
    fn list_item_accepts_deep_nesting_indents() {
        // A third-level bullet indents 4+ spaces — a NESTED item, not indented
        // code (models nest 2 or 4 spaces per level; the old ≤3 cap collapsed
        // level three to column 0, outdented below its own parent).
        let deep = list_item("    - deep").expect("a 4-space bullet is a nested item");
        assert_eq!(deep.indent, 4);
        assert_eq!(deep.marker, ListMarker::Bullet('-'));
        assert_eq!(deep.content, "deep");
        let deeper = list_item("      3) deeper").expect("a 6-space ordered item");
        assert_eq!(deeper.indent, 6);
        assert_eq!(deeper.marker, ListMarker::Ordered(3, ')'));
        assert_eq!(deeper.content, "deeper");
    }

    #[test]
    fn is_partial_list_marker_flags_bare_digit_runs() {
        assert!(is_partial_list_marker("1"));
        assert!(is_partial_list_marker("10"));
        assert!(is_partial_list_marker("  3"));
        // A marker with nothing after it is undecided too: a space makes it an
        // item (a container the next lines indent under), anything else
        // prose (`1.5`, `+x`) — so the line can't commit yet.
        assert!(is_partial_list_marker("1."));
        assert!(is_partial_list_marker("12)"));
        assert!(is_partial_list_marker("+"));
        assert!(is_partial_list_marker("-"));
        assert!(is_partial_list_marker("      *"), "at any nesting depth");
        assert!(!is_partial_list_marker("1. x"), "a settled item");
        assert!(!is_partial_list_marker("1.5"), "prose");
        assert!(
            !is_partial_list_marker("--"),
            "a thematic run, not a marker"
        );
        assert!(!is_partial_list_marker("1 x"), "prose");
        assert!(!is_partial_list_marker(""));
        assert!(
            is_partial_list_marker("    5"),
            "a nested ordered marker forms at 4+ spaces too (list_item accepts them)"
        );
        assert!(!is_partial_list_marker("abc"));
    }

    #[test]
    fn a_nested_list_item_after_a_blank_is_not_indented_code() {
        // The indented-code rule (≥4 spaces after a blank) must not swallow a
        // nested list item in a loose list — the line-local list_item wins.
        let mut sc = BlockScanner::new();
        assert_eq!(sc.classify("- top"), LineKind::Prose);
        assert_eq!(sc.classify(""), LineKind::Prose);
        assert_eq!(
            sc.classify("    - nested"),
            LineKind::Prose,
            "a nested bullet, not code"
        );
        assert_eq!(
            sc.classify("      1. deeper"),
            LineKind::Prose,
            "a nested ordered item, not code"
        );
        // parse_blocks agrees: the whole thing is one prose block.
        let blocks = parse_blocks("- top\n\n    - nested\n      1. deeper");
        assert_eq!(blocks.len(), 1, "{blocks:?}");
        assert!(matches!(&blocks[0], Block::Prose(_)), "{blocks:?}");
        // A genuine code line after a blank still opens the indented block.
        let mut sc = BlockScanner::new();
        assert_eq!(sc.classify("text"), LineKind::Prose);
        assert_eq!(sc.classify(""), LineKind::Prose);
        assert_eq!(sc.classify("    let x = 1;"), LineKind::Code);
        assert_eq!(
            sc.classify("    - inside the open block"),
            LineKind::Code,
            "a bullet-looking line CONTINUES an open indented block"
        );
    }

    #[test]
    fn block_quote_strips_the_marker() {
        assert_eq!(block_quote("> quoted"), Some("quoted"));
        assert_eq!(block_quote(">no space"), Some("no space"));
        assert_eq!(block_quote(">"), Some(""));
        assert_eq!(block_quote("  > indented"), Some("indented"));
        assert_eq!(block_quote("not a quote"), None);
        assert_eq!(block_quote("    > code"), None, "4-space is code");
    }

    #[test]
    fn parse_inline_keeps_plain_text_as_one_node() {
        assert_eq!(
            parse_inline("just plain text"),
            vec![Inline::Text("just plain text".into())]
        );
        assert_eq!(parse_inline(""), vec![]);
    }

    #[test]
    fn parse_inline_splits_bold_italic_strike() {
        use Inline::{Bold, Italic, Strike, Text};
        assert_eq!(
            parse_inline("a **b** c"),
            vec![
                Text("a ".into()),
                Bold(vec![Text("b".into())]),
                Text(" c".into())
            ]
        );
        assert_eq!(
            parse_inline("*i* x"),
            vec![Italic(vec![Text("i".into())]), Text(" x".into())]
        );
        assert_eq!(parse_inline("~~s~~"), vec![Strike(vec![Text("s".into())])]);
        // Bold wins over italic on `**`.
        assert_eq!(parse_inline("__b__"), vec![Bold(vec![Text("b".into())])]);
    }

    #[test]
    fn parse_inline_handles_code_links_images() {
        use Inline::{Code, Image, Link, Text};
        assert_eq!(
            parse_inline("run `x = 1` now"),
            vec![
                Text("run ".into()),
                Code("x = 1".into()),
                Text(" now".into())
            ]
        );
        assert_eq!(
            parse_inline("[docs](https://x.com)"),
            vec![Link {
                text: vec![Text("docs".into())],
                url: "https://x.com".into()
            }]
        );
        assert_eq!(
            parse_inline("![alt text](https://img.png)"),
            vec![Image {
                alt: "alt text".into()
            }]
        );
    }

    #[test]
    fn parse_inline_leaves_unclosed_or_literal_markers_as_text() {
        // Unclosed markers stay literal.
        assert_eq!(parse_inline("a **b"), vec![Inline::Text("a **b".into())]);
        assert_eq!(parse_inline("`open"), vec![Inline::Text("`open".into())]);
        // Intraword underscores (snake_case) are not emphasis.
        assert_eq!(
            parse_inline("call foo_bar_baz()"),
            vec![Inline::Text("call foo_bar_baz()".into())]
        );
        // A `*` flanked by spaces (multiplication) is not emphasis.
        assert_eq!(
            parse_inline("2 * 3 = 6"),
            vec![Inline::Text("2 * 3 = 6".into())]
        );
    }

    #[test]
    fn parse_inline_nests_emphasis() {
        use Inline::{Bold, Italic, Text};
        assert_eq!(
            parse_inline("**bold _and italic_**"),
            vec![Bold(vec![
                Text("bold ".into()),
                Italic(vec![Text("and italic".into())]),
            ])]
        );
    }

    #[test]
    fn parse_inline_resolves_triple_and_nested_runs_like_commonmark() {
        use Inline::{Bold, Italic, Text};
        // `***x***` is emphasis wrapping strong (CommonMark / pulldown-cmark),
        // where the old longest-marker-first matcher showed `*x*` in bold.
        let bold_italic = vec![Italic(vec![Bold(vec![Text("x".into())])])];
        assert_eq!(parse_inline("***x***"), bold_italic);
        assert_eq!(parse_inline("___x___"), bold_italic);
        // A closing `***` run splits between the two openers it closes.
        assert_eq!(
            parse_inline("**x *y***"),
            vec![Bold(vec![
                Text("x ".into()),
                Italic(vec![Text("y".into())])
            ])]
        );
        assert_eq!(
            parse_inline("*x **y***"),
            vec![Italic(vec![
                Text("x ".into()),
                Bold(vec![Text("y".into())])
            ])]
        );
        // A leftover marker of a longer run stays literal.
        assert_eq!(
            parse_inline("**x*"),
            vec![Text("*".into()), Italic(vec![Text("x".into())])]
        );
    }

    #[test]
    fn parse_inline_follows_commonmark_flanking() {
        use Inline::{Bold, Text};
        assert_eq!(
            parse_inline("**Status:** Most popular"),
            vec![
                Bold(vec![Text("Status:".into())]),
                Text(" Most popular".into())
            ]
        );
        assert_eq!(
            parse_inline("a**b**c"),
            vec![
                Text("a".into()),
                Bold(vec![Text("b".into())]),
                Text("c".into())
            ],
            "intraword `*` emphasis"
        );
        assert_eq!(
            parse_inline("snake_case_name_"),
            vec![Text("snake_case_name_".into())],
            "intraword `_` is never emphasis"
        );
        assert_eq!(
            parse_inline("**foo:**bar"),
            vec![Text("**foo:**bar".into())],
            "a closer after punctuation needs a space or punctuation after it"
        );
        // CJK text has no spaces between words, so a closer after fullwidth
        // punctuation (or an opener before it) next to a CJK letter still
        // counts — the common `**标题：**内容` shape.
        assert_eq!(
            parse_inline("**注意：**这是"),
            vec![Bold(vec![Text("注意：".into())]), Text("这是".into())]
        );
        assert_eq!(
            parse_inline("这是**“引用”**吧"),
            vec![
                Text("这是".into()),
                Bold(vec![Text("“引用”".into())]),
                Text("吧".into())
            ]
        );
    }

    #[test]
    fn parse_inline_backslash_escapes_drop_the_backslash() {
        use Inline::{Code, Text};
        assert_eq!(
            parse_inline(r"\*not italic\*"),
            vec![Text("*not italic*".into())]
        );
        assert_eq!(parse_inline(r"1\. item"), vec![Text("1. item".into())]);
        assert_eq!(parse_inline(r"a\_b\_c"), vec![Text("a_b_c".into())]);
        assert_eq!(parse_inline(r"\\"), vec![Text(r"\".into())]);
        assert_eq!(
            parse_inline(r"C:\path\to"),
            vec![Text(r"C:\path\to".into())],
            "a backslash before a non-punctuation char is literal"
        );
        assert_eq!(
            parse_inline(r"\`not code\`"),
            vec![Text("`not code`".into())]
        );
        assert_eq!(
            parse_inline(r"`a\*b`"),
            vec![Code(r"a\*b".into())],
            "escapes are literal inside code"
        );
    }

    #[test]
    fn parse_inline_angle_autolinks_drop_the_brackets() {
        use Inline::{Text, Url};
        assert_eq!(
            parse_inline("see <https://x.com/a>."),
            vec![
                Text("see ".into()),
                Url {
                    text: "https://x.com/a".into(),
                    target: "https://x.com/a".into()
                },
                Text(".".into())
            ]
        );
        assert_eq!(
            parse_inline("<me@example.com>"),
            vec![Url {
                text: "me@example.com".into(),
                target: "mailto:me@example.com".into()
            }]
        );
        assert_eq!(parse_inline("<div>"), vec![Text("<div>".into())]);
        assert_eq!(parse_inline("a < b > c"), vec![Text("a < b > c".into())]);
        assert_eq!(
            parse_inline("<https://x.com/a b>"),
            vec![Text("<https://x.com/a b>".into())],
            "an autolink holds no space"
        );
    }

    #[test]
    fn parse_inline_decodes_html_entities() {
        use Inline::Text;
        assert_eq!(
            parse_inline("Tom &amp; Jerry"),
            vec![Text("Tom & Jerry".into())]
        );
        assert_eq!(parse_inline("&lt;tag&gt;"), vec![Text("<tag>".into())]);
        assert_eq!(parse_inline("&#169; &#x2014;"), vec![Text("© —".into())]);
        assert_eq!(parse_inline("a&nbsp;b"), vec![Text("a\u{a0}b".into())]);
        assert_eq!(
            parse_inline("&bogus; AT&T"),
            vec![Text("&bogus; AT&T".into())]
        );
        assert_eq!(parse_inline("&#0;"), vec![Text("\u{fffd}".into())]);
    }

    #[test]
    fn parse_inline_stays_linear_on_a_line_of_unmatched_markers() {
        // Every closer that finds no opener raises `openers_bottom`, so a huge
        // line of markers that never pair (a minified blob, a glob list) costs
        // one pass instead of a look-back per marker.
        let closers = "a* ".repeat(60_000);
        let mixed = "a*a ".repeat(60_000);
        let started = std::time::Instant::now();
        assert_eq!(parse_inline(&closers), vec![Inline::Text(closers.clone())]);
        assert_eq!(parse_inline(&mixed).len(), 60_000 + 1);
        assert!(!has_open_inline(&closers));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_run_of_backticks_nothing_closes_is_looked_for_once() {
        // A run of N backticks opens code only if another N long follows. Each
        // that had none read the rest of the line to find out, so a long line
        // of them took over half a second to draw a frame of.
        let every_length: String = (1..200).map(|n| "`".repeat(n) + " ").collect();
        for line in ["```\\".repeat(1_000), "\\```".repeat(1_000), every_length] {
            let steps = steps_to_parse(&line);
            assert!(
                steps <= 2 * line.len() as u64,
                "{:?} took {steps}",
                &line[..8]
            );
        }
    }

    #[test]
    fn parse_inline_stays_linear_on_a_line_of_unclosed_brackets() {
        // Every `[` that fails to open a link used to rescan the rest of the
        // line, twice (once to try the link, once to ask whether it could
        // still form) — a 25 KB line of `![` took over a second per render,
        // which the strip pays on every chunk of a streaming reply. The
        // brackets and parens are matched once per line now — and the
        // strip's search for a destination still arriving is one more scan.
        let lines = [
            ("![a ".repeat(6_000), true),
            ("[a ".repeat(8_000), true),
            ("[a](b ".repeat(4_000), true),
            ("(a [b] ".repeat(4_000), false),
        ];
        let started = std::time::Instant::now();
        for (line, open) in &lines {
            assert_eq!(parse_inline(line), vec![Inline::Text(line.clone())]);
            assert_eq!(has_open_inline(line), *open, "{}", &line[..12]);
            assert_eq!(
                forming_link(line).is_some(),
                line.starts_with("[a](b"),
                "{}",
                &line[..12]
            );
        }
        assert!(
            started.elapsed() < std::time::Duration::from_millis(500),
            "took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn forming_link_finds_the_destination_still_arriving() {
        // A link or image whose `(` no `)` matches yet, split into the parts
        // the strip previews it from (`docs/rendering/links.md` *A link still
        // forming*): the line up to its `(`, its label, whether it is an
        // image, and the target so far.
        for (growing, head, label, image, target) in [
            (
                "see [the docs](https://exa",
                "see [the docs](",
                "the docs",
                false,
                "https://exa",
            ),
            ("[the docs](", "[the docs](", "the docs", false, ""),
            (
                "![chart](https://img.example/c",
                "![chart](",
                "chart",
                true,
                "https://img.example/c",
            ),
            (
                "[a](https://x.com \"A ti",
                "[a](",
                "a",
                false,
                "https://x.com \"A ti",
            ),
            ("[a(b](https://x", "[a(b](", "a(b", false, "https://x"),
            (
                "[`code`](https://x",
                "[`code`](",
                "`code`",
                false,
                "https://x",
            ),
            ("[](https://x", "[](", "", false, "https://x"),
            // An escaped `!` is text before a link, not an image's.
            (r"\![a](https://x", r"\![a](", "a", false, "https://x"),
            // The destination the next `)` would close is the last one open.
            ("[a](b [c](d", "[a](b [c](", "c", false, "d"),
            // A badge: an image inside a link whose own target is arriving.
            (
                "[![build](https://img.example/b.svg)](https://ci.exa",
                "[![build](https://img.example/b.svg)](",
                "![build](https://img.example/b.svg)",
                false,
                "https://ci.exa",
            ),
            // An image after a complete one is an image too.
            (
                "![a](https://x) ![b](https://y",
                "![a](https://x) ![b](",
                "b",
                true,
                "https://y",
            ),
        ] {
            assert_eq!(
                forming_link(growing),
                Some(FormingLink {
                    head,
                    label,
                    image,
                    target
                }),
                "{growing:?}"
            );
        }
    }

    #[test]
    fn a_forming_destination_reads_as_the_finished_link_will() {
        // The address so far, as `link_destination` reads a closed one: a
        // title dropped, escapes resolved, a `<…>` target's inside — all of
        // it while its `>` has not arrived.
        for (growing, destination) in [
            ("[a](https://exa", "https://exa"),
            ("[a](  https://exa", "https://exa"),
            ("[a](https://x.com \"A ti", "https://x.com"),
            (r"[a](https://x.com/a\_b", "https://x.com/a_b"),
            ("[a](<https://x.com/a b", "https://x.com/a b"),
            ("[a](<https://x.com/a b> \"t", "https://x.com/a b"),
            ("[a](", ""),
        ] {
            let link = forming_link(growing).expect(growing);
            assert_eq!(link.destination(), destination, "{growing:?}");
        }
    }

    #[test]
    fn forming_link_is_none_on_a_settled_or_undecided_line() {
        for text in [
            "plain words",
            "[the docs](https://example.com) and more",
            "[the docs](https://example.com)",
            "[the do",
            "[the docs]",
            "[the docs] (https://x",
            "`[a](b` is code",
            r"\[a](https://x",
            "(see https://x",
        ] {
            assert_eq!(forming_link(text), None, "{text:?}");
        }
    }

    #[test]
    fn split_last_cell_splits_after_the_last_unescaped_pipe() {
        // Only the last cell of a row still streaming — the one no `|` has
        // closed yet — can hold a destination still arriving.
        for (row, before, last) in [
            (
                "| Docs | [Read](https://exa",
                "| Docs |",
                " [Read](https://exa",
            ),
            ("a | [b](https://x", "a |", " [b](https://x"),
            ("| a | b |", "| a | b |", ""),
            ("no pipe at all", "", "no pipe at all"),
            // An escaped pipe is cell text, not a boundary.
            (
                r"| a | [b](https://x.com/a\|b",
                "| a |",
                r" [b](https://x.com/a\|b",
            ),
            ("| é | ü", "| é |", " ü"),
        ] {
            assert_eq!(split_last_cell(row), (before, last), "{row:?}");
        }
    }

    #[test]
    fn open_markers_close_where_the_line_stands() {
        // The line still streaming, as the strip previews it
        // (`docs/rendering/markdown.md` *A marker still open*): what is open
        // is closed, innermost first, and a marker with nothing after it yet
        // is left out, so the source on the left reads as the one on the
        // right.
        for (growing, preview) in [
            ("Run `cargo te", "Run `cargo te`"),
            ("Run `cargo test` th", "Run `cargo test` th"),
            ("a **bold wor", "a **bold wor**"),
            ("a __bold wor", "a __bold wor__"),
            ("an *it", "an *it*"),
            ("an _it", "an _it_"),
            ("a ~~stri", "a ~~stri~~"),
            ("***both", "***both***"),
            ("**bold and *both", "**bold and *both***"),
            ("**bold `co", "**bold `co`**"),
            // Code is read before emphasis: a marker inside it is its text.
            ("Run `ls *a **b", "Run `ls *a **b`"),
            ("(**Note", "(**Note**"),
            ("\u{201c}*so", "\u{201c}*so*"),
            ("\u{8fd9}\u{662f}**\u{91cd}", "\u{8fd9}\u{662f}**\u{91cd}**"),
            // A space no word has followed yet would keep the closer from
            // closing, and shows nothing at the end of a row.
            ("**bold ", "**bold**"),
            ("**bold `co` ", "**bold `co`**"),
            // A marker that just arrived opens, closes or means nothing:
            // the next character says which.
            ("Run `", "Run "),
            ("Run ``", "Run "),
            ("a **", "a "),
            ("a *", "a "),
            ("a ~~", "a "),
            ("**`", ""),
            ("*", ""),
            ("snake_", "snake"),
            ("5 *", "5 "),
            // Half of a closer that arrives in two parts.
            ("**bold*", "**bold**"),
            ("``a `b` c`", "``a `b` c``"),
        ] {
            assert_eq!(close_open_markers(growing), preview, "{growing:?}");
        }
    }

    #[test]
    fn a_line_with_nothing_open_is_previewed_as_it_is() {
        for settled in [
            "",
            "plain words",
            "**bold** and `code`",
            "**bold**",
            "`code`",
            "*it*",
            "a*b*",
            "2 * 3",
            "a ** b",
            "snake_case_name",
            r"\*not open",
            "Done!",
            "[the do",
            // Never an opener at a word's start, so never taken for one: a
            // product, a power, a glob, intraword underscores.
            "5*3 boxes",
            "2**3 is",
            "src/*.rs files",
            "**/*.rs files",
            "a *.rs file",
            "`code`*2 is",
            // Longer than any emphasis: a masked number, a blank to fill in.
            "ending ****1234 is",
            "Name:________Date is",
        ] {
            assert!(
                matches!(close_open_markers(settled), Cow::Borrowed(same) if same == settled),
                "{settled:?} -> {:?}",
                close_open_markers(settled)
            );
        }
    }

    #[test]
    fn a_marker_that_opens_nothing_stays_put_inside_what_is_closed() {
        // It is written out as text, or the closer appended for the run
        // around it would pair with it instead.
        for (growing, reads) in [
            (
                "**every *.rs",
                vec![Inline::Bold(vec![Inline::Text("every *.rs".into())])],
            ),
            (
                "**is 2*3 and a",
                vec![Inline::Bold(vec![Inline::Text("is 2*3 and a".into())])],
            ),
            (
                "*a **/x",
                vec![Inline::Italic(vec![Inline::Text("a **/x".into())])],
            ),
            (
                "**card ****1234",
                vec![Inline::Bold(vec![Inline::Text("card ****1234".into())])],
            ),
        ] {
            assert_eq!(
                parse_inline(&close_open_markers(growing)),
                reads,
                "{growing:?}"
            );
        }
    }

    #[test]
    fn closing_a_long_line_of_openers_scans_it_a_few_times_at_most() {
        // The strip renders the growing line again on every chunk, so a line
        // of nothing but openers must not cost a scan for each of them, nor
        // leave a node inside a node for each.
        for unit in [
            "**a ", "`a ", "*a _b ", "``a `b", "~~a **", "a_ ", "` ", "`` ` ",
        ] {
            let line = unit.repeat(20_000 / unit.len());
            let before = scanned_bytes();
            let closed = close_open_markers(&line).into_owned();
            let scans = (scanned_bytes() - before) / line.len() as u64;
            assert!(scans <= 5, "{unit:?} was scanned {scans} times over");
            let nested = depth(&parse_inline(&closed));
            assert!(nested <= MAX_NESTING, "{unit:?} nests {nested} deep");
        }
    }

    /// How many of `nodes` stand one inside the other, at their deepest.
    fn depth(nodes: &[Inline]) -> usize {
        let inside = |node: &Inline| match node {
            Inline::Bold(nodes)
            | Inline::Italic(nodes)
            | Inline::Strike(nodes)
            | Inline::Link { text: nodes, .. } => 1 + depth(nodes),
            _ => 0,
        };
        nodes.iter().map(inside).max().unwrap_or(0)
    }

    #[test]
    fn one_long_run_of_markers_is_text_and_not_a_nest_of_its_own() {
        // Each pair in a run opens a node inside the last one's, so a model
        // stuck on one character had the strip close thousands of them for a
        // single opener. Drawing that tree recurses into every node, and ran
        // out of stack.
        for marker in ["*", "_"] {
            for len in [100, 101, 2_000] {
                let line = format!("a line {}word", marker.repeat(len));
                assert_eq!(close_open_markers(&line), line, "{len} of {marker:?}");
                // Nor does it stand in the way of what is open inside it.
                let inside = format!("{line} and **bold");
                assert_eq!(close_open_markers(&inside), format!("{inside}**"));
            }
        }
    }

    #[test]
    fn nothing_a_line_holds_nests_without_end() {
        // Whoever walks the tree recurses into it, dropping it included, so
        // a line that nested as deep as it was long could close the app.
        for (open, close) in [
            ("*", "*"),
            ("_", "_"),
            ("*a ", " a*"),
            ("**a ", " a**"),
            ("*a _b ", " b_ a*"),
            ("~~a *b ", " b* a~~"),
            ("[", "](u)"),
            ("[*", "*](u)"),
            ("**[a ", " a](u)**"),
        ] {
            let line = format!("{}word{}", open.repeat(1_000), close.repeat(1_000));
            let nested = depth(&parse_inline(&line));
            assert!(nested <= MAX_NESTING, "{open:?} nests {nested} deep");
            let shown = depth(&parse_inline(&close_open_markers(&line)));
            assert!(shown <= MAX_NESTING, "{open:?} previews {shown} deep");
        }
        // What people write is far from the limit.
        assert_eq!(
            parse_inline("***~~[deep](u)~~***"),
            vec![Inline::Italic(vec![Inline::Bold(vec![Inline::Strike(
                vec![Inline::Link {
                    text: vec![Inline::Text("deep".into())],
                    url: "u".into(),
                }]
            )])])]
        );
    }

    #[test]
    fn a_pair_with_no_room_to_nest_is_turned_down_once() {
        // Inside as many links as may nest, no pair of markers has room. Each
        // that was turned down cleared the stack from its start, over all that
        // the ones before it had cleared, so a long label of them took
        // seconds to read.
        for pairs in ["*a* ", "a*b", "**a**_b_", "*_a_* "] {
            let label = pairs.repeat(1_000);
            let line = "[".repeat(MAX_NESTING) + &label + &"](u)".repeat(MAX_NESTING);
            assert_eq!(depth(&parse_inline(&line)), MAX_NESTING, "{pairs:?}");
            let steps = steps_to_parse(&line);
            assert!(steps <= label.len() as u64, "{pairs:?} took {steps}");
        }
    }

    #[test]
    fn a_preview_closes_only_what_still_fits_around_what_is_closed() {
        // Forty deep and closing again, a level at a time: what the closed
        // ones hold already takes from the room there is, and a closer that
        // finds none would show as a star after the text.
        fn read(nodes: &[Inline]) -> String {
            let one = |node: &Inline| match node {
                Inline::Text(text) => text.clone(),
                Inline::Bold(nodes) | Inline::Italic(nodes) => read(nodes),
                other => panic!("no {other:?} in these lines"),
            };
            nodes.iter().map(one).collect()
        }
        for (open, close) in [("*a ", " a*"), ("**a ", " a**"), ("*a **b ", " b** a*")] {
            for closed in 0..=40 {
                let line = format!("{}word{} and", open.repeat(40), close.repeat(closed));
                let shown = read(&parse_inline(&close_open_markers(&line)));
                assert!(shown.ends_with(" and"), "{closed} of {open:?}: {shown:?}");
            }
        }
    }

    #[test]
    fn has_open_inline_tracks_the_new_inline_forms() {
        assert!(has_open_inline("a ***b"), "an unmatched triple opener");
        assert!(
            has_open_inline(r"trailing \"),
            "the next char may be escaped"
        );
        assert!(
            !has_open_inline(r"\*not open"),
            "an escaped marker opens nothing"
        );
        assert!(
            has_open_inline("see <https://x"),
            "an autolink still forming"
        );
        assert!(
            has_open_inline("mail <me@exa"),
            "an email autolink still forming"
        );
        assert!(!has_open_inline("a < b"), "a spaced `<` is settled");
        assert!(has_open_inline("Tom &amp"), "an entity still forming");
        assert!(has_open_inline("Tom &"), "a trailing `&` may start one");
        assert!(!has_open_inline("Tom & Jerry"));
        assert!(!has_open_inline("**Status:** done"));
    }

    #[test]
    fn has_open_inline_flags_unsettled_trailing_lines() {
        // An unclosed delimiter could still restyle earlier text → withhold.
        assert!(has_open_inline("a **b"));
        assert!(has_open_inline("run `code"));
        assert!(has_open_inline("see ~~strike"));
        assert!(has_open_inline("a [link"));
        assert!(has_open_inline("a [link](htt"));
        assert!(has_open_inline("start *em"));
        // A trailing marker run is UNDECIDED, not settled: its flanking —
        // whether it opens at all — is the next character's call ("a ~~" +
        // "strike~~" hides the tildes; "a ~~ b" keeps them literal), so the
        // still-growing line must be withheld while it ends on one. Same for
        // a trailing `!`, which a following `[` turns into an image opener.
        assert!(has_open_inline("a ~~"));
        assert!(has_open_inline("a ~"));
        assert!(has_open_inline("emoji🎮~~"));
        assert!(has_open_inline("a **"));
        assert!(has_open_inline("a *"));
        assert!(has_open_inline("word_"));
        assert!(has_open_inline("wow!"));
        // A trailing backtick can be a closing run the next char extends
        // (`` `x` `` + `` ` `` breaks the exact-run match → literal again).
        assert!(has_open_inline("run `x`"));
        assert!(has_open_inline("`tick *ital `"));
        // Settled lines (closed, or no real openers) are safe to stream per row.
        assert!(!has_open_inline("a **b** c"));
        assert!(!has_open_inline("plain prose here"));
        assert!(!has_open_inline("2 * 3 = 6"));
        assert!(!has_open_inline("foo_bar_baz"));
        assert!(!has_open_inline("[link](url) done"));
        assert!(!has_open_inline(""));
    }

    #[test]
    fn table_delimiter_parses_per_column_alignment() {
        use Alignment::{Center, Left, None as NoAlign, Right};
        assert_eq!(table_delimiter("|---|---|"), Some(vec![NoAlign, NoAlign]));
        assert_eq!(
            table_delimiter("|:--|:-:|--:|"),
            Some(vec![Left, Center, Right])
        );
        // Surrounding pipes are optional.
        assert_eq!(table_delimiter("--- | ---"), Some(vec![NoAlign, NoAlign]));
        assert_eq!(table_delimiter(" | :---: | "), Some(vec![Center]));
        // Up to three leading spaces still count (block indent rule).
        assert_eq!(table_delimiter("   |---|"), Some(vec![NoAlign]));
    }

    #[test]
    fn table_delimiter_rejects_non_delimiter_rows() {
        assert_eq!(table_delimiter("| a | b |"), None, "has text");
        assert_eq!(table_delimiter("plain"), None, "no pipes");
        assert_eq!(table_delimiter("| -x- |"), None, "non-dash content");
        assert_eq!(table_delimiter("|::|"), None, "no dashes");
        assert_eq!(table_delimiter(""), None);
        assert_eq!(table_delimiter("    |---|"), None, "4-space indent is code");
    }

    #[test]
    fn table_cells_splits_trims_and_unescapes() {
        assert_eq!(table_cells("| a | b | c |"), vec!["a", "b", "c"]);
        assert_eq!(table_cells("a | b"), vec!["a", "b"], "no surrounding pipes");
        assert_eq!(table_cells("|  x  |"), vec!["x"], "cells are trimmed");
        assert_eq!(
            table_cells(r"| a \| b | c |"),
            vec!["a | b", "c"],
            "an escaped pipe stays inside its cell, unescaped"
        );
        assert_eq!(
            table_cells(r"| \*x\* | \\| c |"),
            vec![r"\*x\*", r"\\", "c"],
            "other escapes are left whole for the inline parser"
        );
    }

    #[test]
    fn is_table_row_detects_pipe_lines() {
        assert!(is_table_row("| a | b |"));
        assert!(is_table_row("a | b"));
        assert!(!is_table_row("no pipes here"));
        assert!(!is_table_row(""));
        // Header candidacy is stricter: the leading pipe is required, so a
        // prose line can never retroactively become a table header while it
        // streams (see is_table_header_candidate).
        assert!(is_table_header_candidate("| a | b |"));
        assert!(is_table_header_candidate("  | indented |"));
        assert!(!is_table_header_candidate("a | b"));
        assert!(!is_table_header_candidate("prose grows a pipe | later"));
        assert!(!is_table_header_candidate("    | deep indent |"));
        assert!(
            !is_table_row(r"escaped \| only"),
            "a lone escaped pipe is prose"
        );
        assert!(
            !is_table_row("    | a |"),
            "4-space indent is code, not a table"
        );
    }

    fn code(lang: Option<&str>, lines: &[&str]) -> Block {
        Block::Code {
            lang: lang.map(str::to_string),
            lines: lines.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn block_scanner_classifies_lines_like_parse_blocks() {
        use LineKind::{Code, CodeEnd, CodeStart, Prose};
        let text = "before\n```rust\nfn main() {}\n```\nafter";
        let mut sc = BlockScanner::new();
        let kinds: Vec<LineKind> = text.split('\n').map(|l| sc.classify(l)).collect();
        assert_eq!(
            kinds,
            vec![Prose, CodeStart(Some("rust".into())), Code, CodeEnd, Prose,]
        );
    }

    #[test]
    fn block_scanner_agrees_with_parse_blocks_on_code_membership() {
        // For every sample, the scanner's per-line verdict (is this line code
        // content?) must match what `parse_blocks` puts in a `Code` block — the
        // two fence state machines cannot disagree, or the renderer would commit
        // rows `parse_blocks`-based tests never expect.
        for text in [
            "plain only",
            "a\n```\ncode\n```\nb",
            "```python\nx = 1\ny = 2\n```",
            "~~~\n```\nnested\n~~~\ntail",
            "intro\n```py\nunterminated",
            "   ```\nindented fence\n   ```",
            // Indented (4-space) code blocks — the scanner and parse_blocks must
            // agree on their membership too (start-after-blank, blank-line
            // continuation, paragraph-interruption gate, trailing block).
            "intro\n\n    indented\n    code\nback",
            "    leading code\ndone",
            "para\n    lazy continuation not code",
            "    a\n\n    b\nx",
            "\ttab code after start\nprose",
        ] {
            // parse_blocks: flatten to (is_code, line) per source line.
            let expected: Vec<bool> = parse_blocks(text)
                .into_iter()
                .flat_map(|b| match b {
                    Block::Prose(s) => s.split('\n').map(|_| false).collect::<Vec<_>>(),
                    Block::Code { lines, .. } => lines.iter().map(|_| true).collect(),
                })
                .collect();
            // scanner: a line is "code content" iff it is Code (fence delimiters
            // are dropped by parse_blocks, so they have no flattened row).
            let mut sc = BlockScanner::new();
            let got: Vec<bool> = text
                .split('\n')
                .filter_map(|l| match sc.classify(l) {
                    LineKind::Code => Some(true),
                    LineKind::Prose => Some(false),
                    LineKind::CodeStart(_) | LineKind::CodeEnd => None,
                })
                .collect();
            assert_eq!(got, expected, "text={text:?}");
        }
    }

    #[test]
    fn fence_free_text_is_one_prose_block() {
        assert_eq!(
            parse_blocks("hello world\nsecond line"),
            vec![Block::Prose("hello world\nsecond line".into())]
        );
    }

    #[test]
    fn a_fenced_block_splits_prose_around_it() {
        let text = "before\n```rust\nfn main() {}\n```\nafter";
        assert_eq!(
            parse_blocks(text),
            vec![
                Block::Prose("before".into()),
                code(Some("rust"), &["fn main() {}"]),
                Block::Prose("after".into()),
            ]
        );
    }

    #[test]
    fn code_indentation_is_preserved_byte_for_byte() {
        let text = "```py\ndef f():\n    return 1\n```";
        assert_eq!(
            parse_blocks(text),
            vec![code(Some("py"), &["def f():", "    return 1"])]
        );
    }

    #[test]
    fn blank_lines_inside_code_are_kept() {
        let text = "```\na\n\nb\n```";
        assert_eq!(parse_blocks(text), vec![code(None, &["a", "", "b"])]);
    }

    #[test]
    fn an_unterminated_fence_still_yields_a_code_block() {
        let text = "intro\n```python\nx = 1";
        assert_eq!(
            parse_blocks(text),
            vec![
                Block::Prose("intro".into()),
                code(Some("python"), &["x = 1"]),
            ]
        );
    }

    #[test]
    fn tilde_fences_and_indented_fences_are_recognized() {
        assert_eq!(parse_blocks("~~~\na\n~~~"), vec![code(None, &["a"])]);
        // Up to three leading spaces still open a fence.
        assert_eq!(parse_blocks("   ```\na\n   ```"), vec![code(None, &["a"])]);
    }

    #[test]
    fn a_backtick_line_inside_a_tilde_block_is_not_a_close() {
        // The closing fence must match the opening marker family.
        let text = "~~~\n```\ncode\n~~~";
        assert_eq!(parse_blocks(text), vec![code(None, &["```", "code"])]);
    }

    #[test]
    fn empty_prose_runs_are_omitted() {
        // Text that is exactly a code block yields only the Code block.
        assert_eq!(parse_blocks("```\na\n```"), vec![code(None, &["a"])]);
    }

    #[test]
    fn a_four_space_indent_after_a_blank_is_an_indented_code_block() {
        // Preceded by a blank line, a ≥4-space run is a code block (lang None),
        // kept verbatim; the first non-indented line ends it.
        let text = "intro\n\n    let x = 1;\n    let y = 2;\nback to prose";
        assert_eq!(
            parse_blocks(text),
            vec![
                Block::Prose("intro\n".into()),
                code(None, &["    let x = 1;", "    let y = 2;"]),
                Block::Prose("back to prose".into()),
            ]
        );
    }

    #[test]
    fn a_leading_indented_line_is_code_at_start_of_text() {
        // Start-of-text counts as a blank boundary, so a leading indented run
        // opens an indented code block.
        assert_eq!(
            parse_blocks("    code here\ntail"),
            vec![code(None, &["    code here"]), Block::Prose("tail".into()),]
        );
    }

    #[test]
    fn an_indented_line_continuing_a_paragraph_is_not_code() {
        // No blank before the indented line → a lazy paragraph continuation, so
        // it stays prose (an indented code block cannot interrupt a paragraph).
        let text = "a paragraph\n    still the paragraph";
        assert_eq!(
            parse_blocks(text),
            vec![Block::Prose("a paragraph\n    still the paragraph".into())]
        );
    }

    #[test]
    fn a_tab_indent_after_a_blank_is_an_indented_code_block() {
        assert_eq!(
            parse_blocks("x\n\n\ttab_code()"),
            vec![Block::Prose("x\n".into()), code(None, &["\ttab_code()"]),]
        );
    }

    #[test]
    fn blank_lines_inside_an_indented_block_stay_code() {
        let text = "    a\n\n    b\nx";
        assert_eq!(
            parse_blocks(text),
            vec![
                code(None, &["    a", "", "    b"]),
                Block::Prose("x".into())
            ]
        );
    }

    #[test]
    fn thematic_break_detects_rules_and_rejects_non_rules() {
        assert_eq!(thematic_break("---"), Some('-'));
        assert_eq!(thematic_break("***"), Some('*'));
        assert_eq!(thematic_break("___"), Some('_'));
        assert_eq!(thematic_break("- - -"), Some('-'));
        assert_eq!(thematic_break("  ***  "), Some('*'));
        assert_eq!(thematic_break("-----"), Some('-'));
        // Not rules:
        assert_eq!(thematic_break("--"), None, "only two markers");
        assert_eq!(thematic_break("- item"), None, "list item, not a rule");
        assert_eq!(thematic_break("---x"), None, "trailing non-marker");
        assert_eq!(thematic_break("    ---"), None, "4-space indent is code");
        assert_eq!(thematic_break("| a | b |"), None, "table row");
        assert_eq!(thematic_break(""), None);
        assert_eq!(
            thematic_break("=="),
            None,
            "'=' is not a thematic-break marker"
        );
    }

    #[test]
    fn is_partial_thematic_break_detects_unsettled_rule_runs() {
        // 1–2 markers (optionally with spaces) can still grow into a ≥3 rule.
        assert!(is_partial_thematic_break("-"));
        assert!(is_partial_thematic_break("--"));
        assert!(is_partial_thematic_break("**"));
        assert!(is_partial_thematic_break("__"));
        assert!(is_partial_thematic_break("- "));
        assert!(is_partial_thematic_break("- -"));
        assert!(is_partial_thematic_break("  --"));
        // 3+ markers is already a settled rule, not a partial.
        assert!(!is_partial_thematic_break("---"));
        assert!(!is_partial_thematic_break("***"));
        // A non-marker char settles it as prose (e.g. a list item).
        assert!(!is_partial_thematic_break("- x"));
        assert!(!is_partial_thematic_break("-x"));
        assert!(!is_partial_thematic_break("hello"));
        assert!(!is_partial_thematic_break(""));
        // 4+ spaces of indent is indented code, never a rule.
        assert!(!is_partial_thematic_break("    --"));
    }

    #[test]
    fn is_partial_fence_detects_unsettled_marker_runs() {
        // 1–2 bare markers (optionally ≤3-space indented) can still become a fence.
        assert!(is_partial_fence("`"));
        assert!(is_partial_fence("``"));
        assert!(is_partial_fence("~"));
        assert!(is_partial_fence("~~"));
        assert!(is_partial_fence("  ``"));
        // 3+ markers is already a full fence opener (a settled CodeStart).
        assert!(!is_partial_fence("```"));
        assert!(!is_partial_fence("~~~"));
        // Anything after the markers freezes the run below 3 → settled prose.
        assert!(!is_partial_fence("``x"));
        assert!(!is_partial_fence("`` "));
        assert!(!is_partial_fence("x`"));
        // Plain prose and blank lines are settled.
        assert!(!is_partial_fence("hello"));
        assert!(!is_partial_fence(""));
        // 4+ spaces of indent is indented code, never a fence.
        assert!(!is_partial_fence("    ``"));
    }

    #[test]
    fn fence_lang_takes_the_first_token() {
        assert_eq!(fence_lang("rust"), Some("rust".into()));
        assert_eq!(fence_lang("rust,no_run"), Some("rust".into()));
        assert_eq!(fence_lang("rust title=demo"), Some("rust".into()));
        assert_eq!(fence_lang("python3"), Some("python3".into()));
        assert_eq!(fence_lang(""), None);
        assert_eq!(fence_lang("   "), None);
    }

    #[test]
    fn heading_levels_strip_the_markers() {
        assert_eq!(heading_level("# Title"), Some((1, "Title")));
        assert_eq!(heading_level("### The Code"), Some((3, "The Code")));
        assert_eq!(heading_level("###### Deep"), Some((6, "Deep")));
    }

    #[test]
    fn heading_level_drops_a_closing_hash_sequence() {
        // CommonMark's optional closing `#`s (after a space) are not content.
        assert_eq!(heading_level("## Title ##"), Some((2, "Title")));
        assert_eq!(heading_level("# Title #####  "), Some((1, "Title")));
        assert_eq!(heading_level("### ###"), Some((3, "")));
        assert_eq!(heading_level("## C#"), Some((2, "C#")), "no space, content");
        assert_eq!(heading_level("## Issue #5"), Some((2, "Issue #5")));
    }

    #[test]
    fn task_box_needs_whitespace_after_it() {
        assert_eq!(task_box("[ ] todo"), (Some(false), "todo"));
        assert_eq!(task_box("[x] done"), (Some(true), "done"));
        assert_eq!(task_box("[X]  caps"), (Some(true), "caps"));
        assert_eq!(task_box("[x] "), (Some(true), ""));
        assert_eq!(task_box("[x]"), (None, "[x]"), "nothing after: literal");
        assert_eq!(task_box("[x](u)"), (None, "[x](u)"), "a link");
        assert_eq!(task_box("[y] no"), (None, "[y] no"));
        assert_eq!(task_box("世界"), (None, "世界"));
    }

    #[test]
    fn has_unsettled_block_prefix_looks_inside_quotes_and_items() {
        // A trailing line whose block structure the next character could
        // still change — at the top level, or behind the `>`s and list
        // markers it already holds.
        for line in [
            "-", "1.", "+", "  2)", "> -", "> > 1.", "- 1", "> ##", "  ##", "- **", "> ``", "---",
            "- ---", "* * *",
        ] {
            assert!(has_unsettled_block_prefix(line), "{line:?}");
        }
        for line in [
            "- x",
            "> text",
            "1. item",
            "> - item",
            "plain",
            "",
            "- [x] done",
            "- [x] 10",
        ] {
            assert!(!has_unsettled_block_prefix(line), "{line:?}");
        }
    }

    #[test]
    fn expand_prefix_tabs_counts_to_four_column_stops() {
        // A tab in the indentation, after a `>` or after a list marker
        // advances to the next multiple of four columns (CommonMark).
        for (line, expanded) in [
            ("\t- a", "    - a"),
            ("  \t- a", "    - a"),
            ("\t\t1. a", "        1. a"),
            (">\t- b", ">   - b"),
            ("> \t- b", ">   - b"),
            ("-\tfoo", "-   foo"),
            ("1.\tfoo", "1.  foo"),
            ("\tcode\twith a tab", "    code\twith a tab"),
        ] {
            assert_eq!(expand_prefix_tabs(line), expanded, "{line:?}");
        }
        // Past the prefix a tab is content, and a line with no tab in its
        // prefix comes back as it was.
        for line in ["a\tb", "plain", "- x\ty", "1.5\tx", ""] {
            assert!(
                matches!(expand_prefix_tabs(line), Cow::Borrowed(same) if same == line),
                "{line:?}"
            );
        }
    }

    #[test]
    fn has_unsettled_block_prefix_reads_tabs_as_indentation() {
        for line in ["\t-", "\t1.", ">\t-", "-\t1", "\t##"] {
            assert!(has_unsettled_block_prefix(line), "{line:?}");
        }
        assert!(!has_unsettled_block_prefix("\t- item"));
    }

    #[test]
    fn not_a_heading_without_a_space_or_too_many_hashes() {
        assert_eq!(heading_level("###no space"), None);
        assert_eq!(heading_level("####### too deep"), None);
        assert_eq!(heading_level("plain text"), None);
        assert_eq!(heading_level("`# in code`"), None);
    }

    #[test]
    fn heading_allows_up_to_three_leading_spaces() {
        assert_eq!(heading_level("  ## Indented"), Some((2, "Indented")));
        // Four leading spaces is indented code, not a heading.
        assert_eq!(heading_level("    # Not a heading"), None);
    }

    #[test]
    fn backtick_fence_info_string_may_not_contain_backticks() {
        // CommonMark: the info string of a *backtick* fence cannot contain a
        // backtick (such a line is inline code, not a fence). Treating it as
        // an opener swallowed the rest of the reply as an unterminated block.
        let blocks = parse_blocks("```rust`inline`\nstill prose");
        assert!(
            blocks.iter().all(|b| matches!(b, Block::Prose(_))),
            "a backtick run with a backtick in its info string is prose: {blocks:?}"
        );
        // Tilde fences may carry backticks in the info string (spec).
        let blocks = parse_blocks("~~~py`x\ncode\n~~~");
        assert!(
            blocks.iter().any(|b| matches!(b, Block::Code { .. })),
            "a tilde fence still opens: {blocks:?}"
        );
    }

    #[test]
    fn a_leading_tab_is_never_a_thematic_break() {
        // A leading tab is ≥4 columns of indent — indented code, not a rule.
        assert_eq!(thematic_break("\t---"), None);
        assert_eq!(thematic_break(" \t***"), None);
        assert!(!is_partial_thematic_break("\t--"));
        // Interior tabs between markers are still fine (spec).
        assert_eq!(thematic_break("- \t- \t-"), Some('-'));
    }

    #[test]
    fn is_partial_heading_holds_only_while_a_bare_hash_run() {
        // A trailing all-# line is a heading whose LEVEL is unsettled: another
        // '#' deepens it (different style), a 7th flips it to prose — the
        // renderer must withhold it like a partial fence.
        for run in ["#", "##", "######", "  ###"] {
            assert!(is_partial_heading(run), "{run:?} could still deepen");
        }
        // Settled: too deep for a heading, a space/text after the run, prose,
        // or 4+ spaces of indent (indented code, never a heading).
        for done in ["#######", "# title", "## ", "##x", "plain", "", "    #"] {
            assert!(!is_partial_heading(done), "{done:?} is settled");
        }
    }

    #[test]
    fn prefix_stability_no_committed_line_ever_changes() {
        // Faithfully model `ui::stable_commit`: as the reply streams, each render
        // commits all-but-the-last flattened line, tracking a monotonic
        // high-water `committed` count. This test proves a line, once committed
        // to scrollback, is NEVER rewritten — even as the opening fence, code
        // lines, and closing fence stream in one char at a time.
        let full = "intro\n```python\ndef f():\n    return 1\n```\ndone";
        // A block-flattened view of the reply — (is_code, line) — the proxy for
        // one output line each (headings/wrapping don't change the argument).
        let flatten = |t: &str| -> Vec<(bool, String)> {
            parse_blocks(t)
                .into_iter()
                .flat_map(|b| match b {
                    Block::Prose(s) => s
                        .split('\n')
                        .map(|l| (false, l.to_string()))
                        .collect::<Vec<_>>(),
                    Block::Code { lines, .. } => lines.into_iter().map(|l| (true, l)).collect(),
                })
                .collect()
        };
        let mut committed: Vec<(bool, String)> = Vec::new();
        for end in 1..=full.len() {
            if !full.is_char_boundary(end) {
                continue;
            }
            let lines = flatten(&full[..end]);
            let stable = lines.len().saturating_sub(1); // withhold the last line
            for (i, line) in lines.iter().enumerate().take(stable) {
                match committed.get(i) {
                    Some(frozen) => assert_eq!(frozen, line, "committed line {i} changed"),
                    None => committed.push(line.clone()),
                }
            }
        }
    }
}
