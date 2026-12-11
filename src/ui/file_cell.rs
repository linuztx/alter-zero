//! The `read`/`write`/`edit` file cell: codex's `diff_render` look in the `⎿`
//! gutter — dim line numbers, green/red signs, syntax-highlighted content, and
//! added/removed rows on background tints. See `docs/tools/tools.md`.

use super::assistant::{code_content_head_rows, code_content_rows, code_content_tail_rows};
use super::inline::wrap_inline_hanging;
use super::inline_diff::{RefineRow, refine_rows};
use super::theme::*;
use super::tool::{
    more_hint_line, pending_header_line, result_row, tool_header_lines, tool_output_lines,
};
use super::wrap::{cols, legible_on, truncate_cols};
use super::*;

/// A `⎿` gutter row with an explicit content colour (`None` → dim): the
/// **first** row (index 0) opens with the [`TOOL_RESULT_PREFIX`] corner,
/// continuation rows indent by its display width so the text aligns under it
/// (Claude-Code's exec-cell output style). The shared basis for the dim
/// [`result_row`] and the diff-coloured rows.
pub(super) fn gutter_row(index: usize, text: String, color: Option<Color>) -> Line<'static> {
    let dim = Style::new().fg(tool_dim_color());
    gutter_row_styled(index, text, color.map_or(dim, |c| Style::new().fg(c)))
}

/// [`gutter_row`] with the content's whole [`Style`], not just its colour — for
/// a body that also carries a modifier, like the thinking stream's italic
/// chain-of-thought (`docs/rendering/thinking-stream.md`). The corner/indent stays dim
/// either way; this is the one place that geometry lives.
pub(super) fn gutter_row_styled(index: usize, text: String, style: Style) -> Line<'static> {
    gutter_row_spans(index, vec![Span::styled(text, style)])
}

/// [`gutter_row_styled`] over content already cut into styled spans — a row
/// that mixes inks, like the Ctrl+D view's `→ name(arguments)` call rows
/// (`docs/context/context.md`).
pub(super) fn gutter_row_spans(index: usize, content: Vec<Span<'static>>) -> Line<'static> {
    let prefix = if index == 0 {
        TOOL_RESULT_PREFIX.to_string()
    } else {
        " ".repeat(cols(TOOL_RESULT_PREFIX))
    };
    let mut spans = Vec::with_capacity(content.len() + 1);
    spans.push(Span::styled(prefix, Style::new().fg(tool_dim_color())));
    spans.extend(content);
    Line::from(spans)
}

/// Is this a model tool whose output is a diff — so its `⎿` rows get `+`/`-`
/// diff colouring ([`diff_result_row`])? See [`DIFF_TOOL_NAMES`].
pub(super) fn is_diff_tool(tool: &ToolCall) -> bool {
    !tool.shell && DIFF_TOOL_NAMES.contains(&tool.name.as_str())
}

/// The diff colour for a source line by its leading marker — `+` green, `-`
/// red, everything else (context, the summary header) dim (`None`).
pub(super) fn diff_line_color(line: &str) -> Option<Color> {
    match line.chars().next() {
        Some('+') => Some(tool_diff_add_color()),
        Some('-') => Some(tool_diff_del_color()),
        _ => None,
    }
}

/// One parsed row of a numbered `Wrote …`/`Updated …` body — the
/// `llm::tools` gutter format (`{n:>W} {text}` / `{n:>W} {sign}{text}`) a
/// `write`/`edit` cell restyles ([`file_cell_lines`]).
enum FileRow {
    /// A numbered content line: the raw right-aligned number `gutter`, the
    /// diff `sign` (`None` in a `Wrote` body, which has no sign column),
    /// and the content `text`.
    Numbered {
        gutter: String,
        sign: Option<char>,
        text: String,
    },
    /// The `⋮` gap row between diff hunks (kept raw for display).
    Gap(String),
    /// A note row (the `… N more lines` cap tail) — rendered dim.
    Note(String),
}

/// Parse one body row of a numbered file cell; `signed` follows the head line
/// (`Updated` bodies carry a `+`/`-`/space sign column, `Wrote`/`Created`
/// bodies don't). `None` means the row isn't in the format — the whole cell
/// then keeps the legacy first-char diff colouring (old sessions, error
/// bodies).
fn parse_file_row(line: &str, signed: bool) -> Option<FileRow> {
    let trimmed = line.trim_start_matches(' ');
    if trimmed.starts_with('…') {
        return Some(FileRow::Note(line.to_string()));
    }
    if trimmed == "⋮" {
        return Some(FileRow::Gap(line.to_string()));
    }
    let indent = line.len() - trimmed.len();
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let gutter = line[..indent + digits].to_string();
    let rest = &line[indent + digits..];
    if rest.is_empty() {
        // An empty content row whose trailing spaces something stripped.
        return Some(FileRow::Numbered {
            gutter,
            sign: signed.then_some(' '),
            text: String::new(),
        });
    }
    let rest = rest.strip_prefix(' ')?;
    if signed {
        let sign = rest.chars().next().unwrap_or(' ');
        if !matches!(sign, '+' | '-' | ' ') {
            return None;
        }
        Some(FileRow::Numbered {
            gutter,
            sign: Some(sign),
            text: rest.get(1..).unwrap_or("").to_string(),
        })
    } else {
        Some(FileRow::Numbered {
            gutter,
            sign: None,
            text: rest.to_string(),
        })
    }
}

/// Parse a `read`/`write`/`edit` cell's output as a numbered file change: the
/// summary head line for the `⎿` corner and the parsed body rows. A
/// `write`/`edit` cell carries its head in the output (`Wrote …`/`Updated …`,
/// plus the legacy `Created …` old rollouts still hold) over a signed (diff)
/// or unsigned (new-content) body; a `read` cell has **no** head — its whole
/// output is unsigned numbered content, so the `Read N lines` summary is
/// synthesized here. `None` when the cell isn't a finished file tool or the
/// output isn't in the `llm::tools` gutter format (a placeholder like `(file
/// is empty)`, an old rollout, an error body) — the caller keeps the legacy
/// rendering.
fn parse_file_cell(tool: &ToolCall) -> Option<(String, Vec<FileRow>)> {
    if tool.shell || tool.status == ToolStatus::Running {
        return None;
    }
    let lines = tool_output_lines(tool);
    match tool.name.as_str() {
        "Read" => {
            if lines.is_empty() {
                return None;
            }
            // Every line must parse as a numbered content row; a placeholder
            // (`(file is empty)`, offset-past-end) doesn't, and falls back.
            let rows: Vec<FileRow> = lines
                .iter()
                .map(|l| parse_file_row(l, false))
                .collect::<Option<_>>()?;
            if !rows.iter().all(|r| matches!(r, FileRow::Numbered { .. })) {
                return None;
            }
            let n = lines.len();
            let head = format!("Read {n} line{}", if n == 1 { "" } else { "s" });
            Some((head, rows))
        }
        "Write" | "Edit" => {
            let (head, body) = lines.split_first()?;
            let signed = if head.starts_with("Updated ") {
                true
            } else if head.starts_with("Wrote ") || head.starts_with("Created ") {
                // `Wrote {N} lines to {path}` is the live head
                // (`llm::tools::write_report`); `Created {path} ({N} lines)`
                // is the pre-rename spelling old rollouts still carry.
                false
            } else {
                return None;
            };
            let rows: Vec<FileRow> = body
                .iter()
                .map(|l| parse_file_row(l, signed))
                .collect::<Option<_>>()?;
            Some((head.clone(), rows))
        }
        _ => None,
    }
}

/// The highlight language for a file cell — the extension of the path in the
/// cell's args (`index.html` → `html`); `None` (plain text) without one.
fn file_cell_lang(args: &str) -> Option<&str> {
    let name = args.rsplit(['/', '\\']).next().unwrap_or(args);
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty() && !ext.contains(' ')).then_some(ext)
}

/// The summary head of a file cell (`Wrote …`/`Updated …`/`Read N lines`) in
/// the white output colour ([`tool_output_color`]) so it's as noticeable as the
/// output, with its `(+A -D)` counts coloured green/red (codex's header counts);
/// all-white when there are no counts.
fn file_summary_spans(head: &str) -> Vec<Span<'static>> {
    let text = Style::new().fg(tool_output_color());
    if let Some(open) = head.rfind("(+") {
        let counts = head[open..]
            .strip_prefix("(+")
            .and_then(|t| t.strip_suffix(')'))
            .and_then(|t| t.split_once(" -"));
        if let Some((a, d)) = counts
            && !a.is_empty()
            && !d.is_empty()
            && a.chars().all(|c| c.is_ascii_digit())
            && d.chars().all(|c| c.is_ascii_digit())
        {
            return vec![
                Span::styled(format!("{}(", &head[..open]), text),
                Span::styled(format!("+{a}"), Style::new().fg(tool_diff_add_color())),
                Span::styled(" ".to_string(), text),
                Span::styled(format!("-{d}"), Style::new().fg(tool_diff_del_color())),
                Span::styled(")".to_string(), text),
            ];
        }
    }
    vec![Span::styled(head.to_string(), text)]
}

/// The `⎿` corner row(s) for a file cell's summary head — the
/// [`file_summary_spans`] dress, **word-wrapped** to the width
/// ([`wrap_inline_hanging`], the tool header's wrapper — a path is one word,
/// so an over-long one hard-breaks) with continuation rows indented under the
/// corner, instead of the clipped single row a long
/// `Wrote {N} lines to {path}` head used to lose its tail to. The `(+A -D)`
/// count colouring survives the wrap (the spans ride through as styled
/// segments).
fn summary_head_lines(head: &str, width: u16) -> Vec<Line<'static>> {
    let dim = Style::new().fg(tool_dim_color());
    let head_room = (width as usize)
        .saturating_sub(cols(TOOL_RESULT_PREFIX))
        .max(1);
    let head_width = u16::try_from(head_room).unwrap_or(u16::MAX);
    let segments: Vec<(String, Style)> = file_summary_spans(head)
        .into_iter()
        .map(|span| (span.content.into_owned(), span.style))
        .collect();
    wrap_inline_hanging(&segments, head_width, head_width)
        .into_iter()
        .enumerate()
        .map(|(i, mut spans)| {
            let prefix = if i == 0 {
                TOOL_RESULT_PREFIX.to_string()
            } else {
                " ".repeat(cols(TOOL_RESULT_PREFIX))
            };
            let mut row = vec![Span::styled(prefix, dim)];
            row.append(&mut spans);
            Line::from(row)
        })
        .collect()
}

/// The left indent (display columns) of a numbered file cell's body — the
/// line-number gutter sits **one column past** the `⎿` corner content
/// ([`TOOL_RESULT_PREFIX`]), matching Claude-Code's file-change look (the
/// numbers land just inside the corner). The `⋮` hunk gaps and `…` notes align
/// here too. See `docs/tools/tools.md`.
fn file_body_indent() -> usize {
    cols(TOOL_RESULT_PREFIX) + 1
}

/// The largest index `<= at` that is a char boundary of `s`. Defensive: the
/// changed ranges are token boundaries of the very line these segments came
/// from, so this is a no-op in practice — but slicing a `&str` off one would
/// panic, and a syntax highlighter is not something to bet a redraw on.
fn floor_boundary(s: &str, at: usize) -> usize {
    let mut i = at.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Style one numbered row's syntax segments for display, splitting them at the
/// `changed` byte ranges — the character-level refinement
/// (`docs/rendering/inline-diff.md`).
///
/// The row's own `bg` tint sits under everything; the changed runs are lifted
/// onto the brighter `mark_bg` and bolded, so the muted row tint answers *this
/// line changed* while the bright one answers *here* — and only ever over
/// characters that genuinely differ, never over text the edit left alone.
/// On a removed row the
/// unchanged text dims (codex's look) and the changed text deliberately does
/// **not**: dimming the one run the eye is meant to find would defeat marking
/// it at all.
///
/// A changed run keeps its syntax colour wherever that colour reads on the
/// mark. Where it doesn't, it is lifted toward the theme's text until it
/// reads at [`INLINE_DIFF_MARK_MIN_CONTRAST`] ([`legible_on`]), so a comment
/// whose grey matches the mark's brightness no longer vanishes into it. The
/// unchanged text is never touched.
///
/// With no `changed` ranges this is exactly the old uniform styling, which is
/// what keeps an unrefined pair — and every `read`/`write` body — rendering
/// byte-for-byte as it did before.
fn row_segments(
    segs: &[highlight::Seg],
    changed: &[Range<usize>],
    bg: Option<Color>,
    mark_bg: Option<Color>,
    dim_content: bool,
) -> Vec<(String, Style)> {
    let plain = |style: Style| {
        let style = bg.map_or(style, |b| style.bg(b));
        if dim_content {
            style.add_modifier(Modifier::DIM)
        } else {
            style
        }
    };
    if changed.is_empty() {
        return segs
            .iter()
            .map(|seg| (seg.text.clone(), plain(seg.style)))
            .collect();
    }
    let marked = |style: Style| {
        let style = style.add_modifier(Modifier::BOLD);
        let Some(b) = mark_bg else {
            return style;
        };
        let style = match style.fg {
            Some(fg) => style.fg(legible_on(
                fg,
                b,
                tool_diff_mark_ink(),
                INLINE_DIFF_MARK_MIN_CONTRAST,
            )),
            None => style,
        };
        style.bg(b)
    };
    let mut out: Vec<(String, Style)> = Vec::new();
    let mut at = 0usize;
    for seg in segs {
        let end = at + seg.text.len();
        let mut cur = at;
        while cur < end {
            // The run from `cur` is either inside a changed range (up to its
            // end) or outside one (up to the next range's start).
            let hit = changed.iter().find(|r| r.start <= cur && cur < r.end);
            let stop = hit.map_or_else(
                || {
                    changed
                        .iter()
                        .map(|r| r.start)
                        .filter(|&start| start > cur)
                        .min()
                        .unwrap_or(end)
                },
                |r| r.end,
            );
            let stop = stop.min(end);
            let (lo, hi) = (
                floor_boundary(&seg.text, cur - at),
                floor_boundary(&seg.text, stop - at),
            );
            if hi > lo {
                let style = if hit.is_some() {
                    marked(seg.style)
                } else {
                    plain(seg.style)
                };
                out.push((seg.text[lo..hi].to_string(), style));
            }
            cur = stop;
        }
        at = end;
    }
    out
}

/// Which display rows of one numbered line [`numbered_row_lines`] builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineRows {
    /// Every row: the Ctrl+O expansion and the permission prompt's preview,
    /// where the whole line lives.
    All,
    /// At most the first `n`: the room the inline peek has left for the line
    /// it starts. A line that needs more is cut on the last of them, closed
    /// by [`FILE_PEEK_CUT_MARKER`] (`docs/rendering/long-lines.md` §8).
    Head(usize),
    /// Only the last `n`: the streaming tail's window, which cuts nothing —
    /// the rows above it have scrolled off its top.
    Tail(usize),
}

/// Build the display rows for one numbered source row: a dim right-aligned
/// line number, the `+`/`-` sign in the diff colour, and the content
/// syntax-highlighted — added rows on the dark-green tint, removed rows
/// (their text dimmed) on the dark-red one, both padded to the full width.
/// Long content wraps ([`code_content_rows`]); continuations indent under
/// the content column and keep the tint. `changed` are the row's
/// character-level refinement ranges ([`row_segments`],
/// `docs/rendering/inline-diff.md`) — empty for an unrefined row, which renders
/// exactly as it always did.
///
/// `window` picks the rows ([`LineRows`]): every one; only the first `n`,
/// found without wrapping the rest of the line ([`code_content_head_rows`])
/// and closed by the cut marker when the line goes on ([`close_cut_row`]);
/// or only the last `n`, found without wrapping the rows before them where
/// the text allows ([`code_content_tail_rows`]). The line number goes with
/// the line's first row. Also returns whether the line was cut.
fn numbered_row_lines(
    gutter: &str,
    sign: Option<char>,
    segs: &[highlight::Seg],
    changed: &[Range<usize>],
    indent_cols: usize,
    width: u16,
    window: LineRows,
) -> (Vec<Line<'static>>, bool) {
    let dim = Style::new().fg(tool_dim_color());
    let indent = " ".repeat(indent_cols);
    let (bg, mark_bg, dim_content) = match sign {
        Some('+') => (
            Some(tool_diff_add_bg()),
            Some(tool_diff_add_mark_bg()),
            false,
        ),
        Some('-') => (
            Some(tool_diff_del_bg()),
            Some(tool_diff_del_mark_bg()),
            true,
        ),
        _ => (None, None, false),
    };
    let sign_style = match sign {
        Some('+') => Style::new().fg(tool_diff_add_color()),
        Some('-') => Style::new().fg(tool_diff_del_color()),
        _ => dim,
    };
    let with_bg = |style: Style| bg.map_or(style, |b| style.bg(b));

    let number = format!("{gutter} ");
    let gutter_cols = cols(&number) + usize::from(sign.is_some());
    let content_width = (width as usize)
        .saturating_sub(indent_cols + gutter_cols)
        .max(1);

    // The content spans arrive fully styled — tint, dim and word highlight
    // baked in before the wrap, so a changed word split across two display
    // rows keeps its mark on both.
    let segments = row_segments(segs, changed, bg, mark_bg, dim_content);
    let (mut rows, dropped, cut) = match window {
        LineRows::All => (code_content_rows(&segments, content_width as u16), 0, false),
        LineRows::Head(keep) => {
            let (rows, cut) = code_content_head_rows(&segments, content_width as u16, keep);
            (rows, 0, cut)
        }
        LineRows::Tail(keep) => {
            let (rows, dropped) = code_content_tail_rows(&segments, content_width as u16, keep);
            (rows, dropped, false)
        }
    };
    if cut && let Some(last) = rows.last_mut() {
        close_cut_row(last, content_width, bg);
    }
    let lines = rows
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let mut spans = vec![Span::raw(indent.clone())];
            if i == 0 && dropped == 0 {
                spans.push(Span::styled(number.clone(), with_bg(dim)));
                if let Some(s) = sign {
                    spans.push(Span::styled(s.to_string(), with_bg(sign_style)));
                }
            } else {
                spans.push(Span::styled(" ".repeat(gutter_cols), with_bg(Style::new())));
            }
            let mut row_cols = 0usize;
            for span in row {
                row_cols += cols(&span.content);
                spans.push(span);
            }
            // The pad takes the plain row tint, never the word one, so the
            // bright block ends where the changed text ends instead of
            // bleeding to the terminal's edge.
            let pad = content_width.saturating_sub(row_cols);
            if bg.is_some() && pad > 0 {
                spans.push(Span::styled(" ".repeat(pad), with_bg(Style::new())));
            }
            Line::from(spans)
        })
        .collect();
    (lines, cut)
}

/// Close the last row the peek keeps of a line it cuts: the row's content
/// gives up the columns [`FILE_PEEK_CUT_MARKER`] needs from its end,
/// measured grapheme by grapheme as the wrap measured it, and the dim marker
/// takes them on the row's own tint — so the cut never reads as the line's
/// end, and an added line's band runs unbroken to it (`docs/rendering/long-lines.md`
/// §8).
fn close_cut_row(row: &mut Vec<Span<'static>>, width: usize, bg: Option<Color>) {
    let mut room = width.saturating_sub(cols(FILE_PEEK_CUT_MARKER));
    let mut kept: Vec<Span<'static>> = Vec::with_capacity(row.len() + 1);
    for span in row.drain(..) {
        let text = truncate_cols(&span.content, room);
        let cut_here = text.len() < span.content.len();
        room -= text.graphemes(true).map(cols).sum::<usize>();
        if !text.is_empty() {
            kept.push(Span::styled(text, span.style));
        }
        if cut_here {
            break;
        }
    }
    let mark = Style::new().fg(tool_dim_color());
    kept.push(Span::styled(
        FILE_PEEK_CUT_MARKER.to_string(),
        bg.map_or(mark, |b| mark.bg(b)),
    ));
    *row = kept;
}

/// The row under a capped file peek: the `… +N lines (ctrl+o to expand)`
/// hint counting the file lines the peek never started, or — when the line
/// it cut is the last, so no whole line is hidden — the count-less
/// `… (ctrl+o to expand)`, since the rest of that line is still behind
/// Ctrl+O (`docs/rendering/long-lines.md` §8). `None` when the peek showed everything.
/// Shared by the committed cell and a streaming `write`'s head, which must
/// agree row for row.
fn peek_hint_line(hidden: usize, cut: bool) -> Option<Line<'static>> {
    if hidden > 0 {
        return Some(more_hint_line(hidden));
    }
    cut.then(|| {
        let dim = Style::new().fg(tool_dim_color());
        Line::from(vec![
            Span::styled(TOOL_MORE_PREFIX.to_string(), dim),
            Span::styled(EXPAND_HINT.trim_start().to_string(), dim),
        ])
    })
}

/// One parsed row as the character-level refinement sees it: a numbered row is its
/// sign plus its content, everything else breaks the run (`docs/rendering/inline-diff.md`).
fn refine_row(row: &FileRow) -> RefineRow<'_> {
    match row {
        FileRow::Numbered { sign, text, .. } => RefineRow::Line(sign.unwrap_or(' '), text),
        FileRow::Gap(_) | FileRow::Note(_) => RefineRow::Break,
    }
}

/// [`refine_row`] over a body whose rows all parsed ([`parse_file_cell`]).
fn refine_input_rows(rows: &[FileRow]) -> Vec<RefineRow<'_>> {
    rows.iter().map(refine_row).collect()
}

/// [`refine_row`] over a body parsed row by row ([`numbered_body_lines`]),
/// where a line that didn't parse renders verbatim and breaks the run.
fn refine_input(rows: &[Option<FileRow>]) -> Vec<RefineRow<'_>> {
    rows.iter()
        .map(|row| row.as_ref().map_or(RefineRow::Break, refine_row))
        .collect()
}

/// Render a raw numbered body — the `{n:>W} {text}` /
/// `{n:>W} {sign}{text}` gutter format
/// ([`crate::llm::tools::render_numbered_content`] /
/// [`crate::llm::tools::render_numbered_diff`]) — as styled rows at
/// `indent_cols`, capped at `budget` **display** rows (whole source rows only).
/// Returns the rows plus how many source rows were left out, so the caller can
/// append whichever "more" tail it uses.
///
/// The shared core of the finished `write`/`edit` cell ([`file_cell_lines`],
/// which caps at a peek and hints Ctrl+O) and the tool-permission prompt's
/// preview (`ui::permission_view`, which shows the whole change and caps only
/// to fit the terminal — `docs/tools/permissions.md`). `signed` follows the body's
/// shape: a diff carries a `+`/`-`/space sign column, brand-new content does
/// not. A row that isn't in the format renders dim and verbatim, so an odd
/// line never swallows the rest.
pub(super) fn numbered_body_lines(
    body: &str,
    lang: Option<&str>,
    signed: bool,
    indent_cols: usize,
    width: u16,
    budget: usize,
) -> (Vec<Line<'static>>, usize) {
    let dim = Style::new().fg(tool_dim_color());
    let indent = " ".repeat(indent_cols);
    let note_width = (width as usize).saturating_sub(indent_cols).max(1);
    let source: Vec<&str> = body.lines().collect();
    // Parse the whole body first: the refinement pairs a `-` run with the `+`
    // run following it, which no per-row pass can see.
    let parsed: Vec<Option<FileRow>> = source
        .iter()
        .map(|raw| parse_file_row(raw, signed))
        .collect();
    let changed = refine_rows(&refine_input(&parsed));
    let mut hl = highlight::Highlighter::new(lang, super::palette::palette().code);
    let mut out = Vec::new();
    let mut used = 0usize;
    for (i, raw) in source.iter().enumerate() {
        let display = match &parsed[i] {
            Some(FileRow::Numbered { gutter, sign, text }) => {
                let segs = hl.line(text);
                numbered_row_lines(
                    gutter,
                    *sign,
                    &segs,
                    &changed[i],
                    indent_cols,
                    width,
                    LineRows::All,
                )
                .0
            }
            Some(FileRow::Gap(raw) | FileRow::Note(raw)) => {
                // Hunks re-synchronize at the gap; the lexer state resets too.
                hl = highlight::Highlighter::new(lang, super::palette::palette().code);
                vec![Line::from(vec![
                    Span::raw(indent.clone()),
                    Span::styled(truncate_cols(raw, note_width), dim),
                ])]
            }
            None => vec![Line::from(vec![
                Span::raw(indent.clone()),
                Span::styled(truncate_cols(raw, note_width), dim),
            ])],
        };
        if used + display.len() > budget && used > 0 {
            return (out, source.len() - i);
        }
        used += display.len();
        out.extend(display);
    }
    (out, 0)
}

/// Build the styled `⎿` block for a `read`/`write`/`edit` cell whose output is
/// the numbered `llm::tools` format — codex's file look in the existing gutter:
/// the white summary head (its `(+A -D)` counts coloured) on the corner row,
/// word-wrapped under it when long ([`summary_head_lines`]),
/// then every body row via [`numbered_row_lines`], the `⋮` hunk gaps and `…`
/// notes dim. `peek` caps the body at [`FILE_PEEK_LINES`] display rows: it
/// starts source rows while the budget has room, shows each one whole when
/// the rows left hold it, and cuts the one that needs more on the last of
/// them (`docs/rendering/long-lines.md` §8), then appends the [`peek_hint_line`]
/// counting the file lines it never started. Without `peek` — the Ctrl+O
/// expansion — every line shows whole.
/// `None` when the output isn't in the format — the caller falls back to the
/// legacy rendering. See `docs/tools/tools.md`.
pub(super) fn file_cell_lines(
    tool: &ToolCall,
    width: u16,
    peek: bool,
) -> Option<Vec<Line<'static>>> {
    let (head, rows) = parse_file_cell(tool)?;
    let lang = file_cell_lang(&tool.args);
    let dim = Style::new().fg(tool_dim_color());
    let indent = " ".repeat(file_body_indent());
    let note_width = (width as usize).saturating_sub(indent.len()).max(1);
    let mut out = summary_head_lines(&head, width);

    let budget = if peek { FILE_PEEK_LINES } else { usize::MAX };
    let changed = refine_rows(&refine_input_rows(&rows));
    let mut used = 0usize;
    let mut hidden = 0usize;
    let mut cut = false;
    let mut hl = highlight::Highlighter::new(lang, super::palette::palette().code);
    for (i, row) in rows.iter().enumerate() {
        // A spent budget starts no further row; one it starts gets the rows
        // left, and only the rows left.
        if used >= budget {
            hidden = rows[i..]
                .iter()
                .filter(|r| matches!(r, FileRow::Numbered { .. }))
                .count();
            break;
        }
        let window = if peek {
            LineRows::Head(budget - used)
        } else {
            LineRows::All
        };
        let display = match row {
            FileRow::Gap(raw) => {
                // Hunks re-synchronize at the gap; the lexer state resets too.
                hl = highlight::Highlighter::new(lang, super::palette::palette().code);
                vec![Line::from(vec![
                    Span::raw(indent.clone()),
                    Span::styled(truncate_cols(raw, note_width), dim),
                ])]
            }
            FileRow::Note(raw) => vec![Line::from(vec![
                Span::raw(indent.clone()),
                Span::styled(truncate_cols(raw, note_width), dim),
            ])],
            FileRow::Numbered { gutter, sign, text } => {
                let segs = hl.line(text);
                let (display, was_cut) = numbered_row_lines(
                    gutter,
                    *sign,
                    &segs,
                    &changed[i],
                    file_body_indent(),
                    width,
                    window,
                );
                cut |= was_cut;
                display
            }
        };
        used += display.len();
        out.extend(display);
    }
    out.extend(peek_hint_line(hidden, cut));
    Some(out)
}

/// Which rows of a previewed call's content its cell shows
/// (`docs/tools/write-streaming.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DraftWindow {
    /// While the content streams: the newest rows, so the line still
    /// arriving is always the bottom one — rows, not lines, so a long line
    /// keeps the text that just arrived on screen.
    Tail,
    /// Once it has all arrived: the committed cell's own peek over the
    /// `… +N lines` hint.
    Head,
    /// The Ctrl+O transcript: every row.
    Whole,
}

/// The cell for a **previewed** call — a `write` streaming into its cell
/// while the model writes it (`docs/tools/write-streaming.md`): the ordinary
/// `● Write({path})` header, a corner row saying where the call stands, and
/// the content in the committed `Wrote …` cell's numbered, highlighted
/// gutter.
///
/// `queued` is the cell the call became once its batch was announced — its
/// header and status then come from it, and the corner reads its
/// `Waiting…`/`Running…` — or `None` while the call is still being
/// generated, when the corner counts the lines as they arrive and the bullet
/// blinks in the running grey. `pulse` is the strip's frame clock (`None`
/// renders the bullet at rest, `docs/rendering/tool-pulse.md`); `whole` is the Ctrl+O
/// transcript, which shows every line and the whole header.
///
/// The window is the committed peek's [`FILE_PEEK_LINES`] **display rows**.
/// While a generated call's content streams it is the newest rows, the line
/// still arriving at the bottom and the top row possibly the end of a line
/// that began above the window — nothing in it cut (`docs/rendering/long-lines.md`
/// §7); once the content has arrived or the call is queued it is the
/// committed peek — lines from the top while the budget has room, each one
/// whole when the rows left hold it and the one that needs more cut on the
/// last (§8) — over the hint. So the head is the committed cell's body row
/// for row, and resolving the call changes only its corner row and its
/// bullet's colour.
pub(super) fn draft_cell_lines(
    draft: &crate::app::ToolDraft,
    queued: Option<&ToolCall>,
    pulse: Option<Duration>,
    width: u16,
    paths: &PathDisplay,
    whole: bool,
) -> Vec<Line<'static>> {
    draft_cell(draft, queued, pulse, width, paths, whole).0
}

/// [`draft_cell_lines`] with how many of its rows are the `● Write({path})`
/// header — what the transcript pins over a window opening inside the file
/// it streams (`docs/rendering/transcript-navigation.md`).
pub(super) fn draft_cell(
    draft: &crate::app::ToolDraft,
    queued: Option<&ToolCall>,
    pulse: Option<Duration>,
    width: u16,
    paths: &PathDisplay,
    whole: bool,
) -> (Vec<Line<'static>>, usize) {
    let generating;
    let tool = match queued {
        Some(tool) => tool,
        None => {
            generating = ToolCall {
                name: crate::llm::tools::display_name(draft.name()),
                args: draft.path().unwrap_or_default().to_string(),
                status: ToolStatus::Running,
                output: String::new(),
                timestamp: String::new(),
                shell: false,
                truncated: false,
                context_output: None,
                arguments: None,
                approval_note: None,
                batch: None,
                call_id: None,
                position: None,
                run: crate::stream::ToolRun::default(),
                via_toolcall: false,
            };
            &generating
        }
    };
    let window = if whole {
        DraftWindow::Whole
    } else if queued.is_some() || draft.finished() {
        DraftWindow::Head
    } else {
        DraftWindow::Tail
    };
    // A call still being generated whose path has not arrived — the model
    // may write the content first — keeps its parentheses, the note in them
    // saying what they wait for; once queued the header is the batch's.
    let mut lines = if queued.is_none() && draft.path_pending() {
        vec![pending_header_line(tool, TOOL_PATH_PENDING, width, pulse)]
    } else {
        tool_header_lines(tool, width, !whole, pulse, paths)
    };
    let header = lines.len();
    let lang = draft.path().and_then(file_cell_lang);
    let code = super::palette::palette().code;
    // The peek walks below take at most FILE_PEEK_LINES source lines from
    // either end — every line is at least one row — so its cache keeps
    // just those; only the whole view colours every line (docs/performance/memory.md).
    let cache = if window == DraftWindow::Whole {
        draft.highlighted_whole(lang, code, CODE_TAB_WIDTH)
    } else {
        draft.highlighted_peek(lang, code, CODE_TAB_WIDTH, FILE_PEEK_LINES)
    };
    let total = cache.line_count();
    let corner = match (queued.map(|tool| tool.status), total) {
        (Some(ToolStatus::Waiting), _) => TOOL_WAITING.to_string(),
        (Some(_), _) => TOOL_RUNNING.to_string(),
        (None, 0) => TOOL_WRITING.to_string(),
        (None, 1) => format!("{TOOL_WRITING_PREFIX}1 line{TOOL_WRITING_SUFFIX}"),
        (None, n) => format!("{TOOL_WRITING_PREFIX}{n} lines{TOOL_WRITING_SUFFIX}"),
    };
    lines.push(result_row(0, corner));
    let digits = total.to_string().len();
    // One source line's display rows, through `numbered_row_lines`' window —
    // the complete lines from the cache, the one still arriving from its peek
    // on a clone of the highlighter — and whether the window cut it.
    let rows_of = |at: usize, part: LineRows| -> (Vec<Line<'static>>, bool) {
        let segs = cache.line(at);
        debug_assert!(segs.is_some(), "line {at} of {total} is not kept");
        let segs = segs.unwrap_or_default();
        let gutter = format!("{:>digits$}", at + 1);
        numbered_row_lines(&gutter, None, segs, &[], file_body_indent(), width, part)
    };
    match window {
        DraftWindow::Whole => {
            for at in 0..total {
                lines.extend(rows_of(at, LineRows::All).0);
            }
        }
        DraftWindow::Head => {
            // The committed peek's walk (`file_cell_lines`): source lines
            // while the budget has room, each one it starts given the rows
            // left and cut on the last of them when it needs more. A full
            // budget starts no further line, so it never reads one the peek's
            // cache does not keep.
            let mut used = 0usize;
            let mut shown = 0usize;
            let mut cut = false;
            for at in 0..total {
                if used >= FILE_PEEK_LINES {
                    break;
                }
                let (rows, was_cut) = rows_of(at, LineRows::Head(FILE_PEEK_LINES - used));
                used += rows.len();
                shown += 1;
                cut |= was_cut;
                lines.extend(rows);
            }
            lines.extend(peek_hint_line(total - shown, cut));
        }
        DraftWindow::Tail => {
            // The newest FILE_PEEK_LINES rows, put back in file order: lines
            // from the end, each giving only the rows still left of the budget
            // — so a long line keeps its newest rows, the window never grows
            // past the budget, and no line is read that the peek's cache does
            // not keep.
            let mut used = 0usize;
            let mut window: Vec<Vec<Line<'static>>> = Vec::new();
            for at in (0..total).rev() {
                if used >= FILE_PEEK_LINES {
                    break;
                }
                let (rows, _) = rows_of(at, LineRows::Tail(FILE_PEEK_LINES - used));
                used += rows.len();
                window.push(rows);
            }
            lines.extend(window.into_iter().rev().flatten());
        }
    }
    (lines, header)
}
