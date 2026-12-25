//! Width math and the wrapping primitives (`docs/architecture/design.md`,
//! invariant 2).

use super::*;
use crate::ui::theme::{
    AI_BULLET, BULLET_WIDTH, ERROR_BULLET, INDENT, PROMPT, TOOL_HEADER_ELLIPSIS,
    TOOL_HEADER_MAX_COLS, USER_BULLET, shell_mode_color, tool_args_color, tool_diff_add_bg,
    tool_diff_add_color, tool_diff_del_color, user_bg_color,
};
use crate::ui::tool::{running_command_lines, tool_full_lines};
use crate::ui::wrap::{
    WrapMode, clamp_spans, cols, ellipsize, ellipsize_middle, ellipsize_path, ellipsize_start,
    truncate_cols, wrap_output, wrap_verbatim,
};

/// The columns ratatui paints `text` into: a cluster at a time, each as wide
/// as its cell, a control character in none at all.
fn painted_cols(text: &str) -> usize {
    let mut buf = Buffer::empty(Rect::new(0, 0, 200, 1));
    let (end, _) = buf.set_stringn(0, 0, text, usize::MAX, Style::default());
    usize::from(end)
}

/// Text whose width is not the sum a reader of `str::width` expects: ligatures
/// that span two cells (every Arabic lam-alef), marks a terminal gives a cell
/// of their own, sequences that are one glyph.
const SCRIPTS: [&str; 16] = [
    "plain ascii text",
    "السلام عليكم ولا إله إلا الله",
    "אל א\u{200d}ל שלום",
    "ភាសាខ្មែរ ក្រុមប្រឹក្សា",
    "ⵜⴰⵎⴰⵣⵉⵖⵜ ⵏ\u{2d7f}ⴾ",
    "ꓹꓼ ꓡꓲ-ꓢꓴ",
    "ᨕᨗ\u{200d}ᨐ ᨅᨔ",
    "हिन्दी क्षेत्र श्री",
    "ภาษาไทย น้ำ",
    "한국어 각 \u{1112}\u{1161}\u{11ab}",
    "日本語、ｶ\u{ff9e}ｷ\u{ff9e} ﾊ\u{ff9f}ﾝ",
    "中文字符，全角",
    "👩\u{200d}👩\u{200d}👧 👍🏽 🇫🇷 ❤\u{fe0f} 1\u{fe0f}\u{20e3} ⌚\u{fe0e}",
    "e\u{301}a\u{308} \u{200b}zero\u{200b}width\u{feff}",
    "a\tb\u{1b}[31mred\u{1b}[0m\u{7f}\u{85}",
    "‘quotes’ “and” … — ·",
];

#[test]
fn a_width_is_the_columns_the_text_is_painted_into() {
    // Every break, pad and cut is decided by `cols` and drawn by ratatui, a
    // cluster at a time. Where the two disagreed the row ran past the edge and
    // lost its last letters, or fell short of it.
    for text in SCRIPTS {
        assert_eq!(cols(text), painted_cols(text), "{text:?}");
    }
    for c in (0..0x2_0000).chain(0xE_0000..0xE_0200) {
        if let Some(c) = char::from_u32(c) {
            let text = c.to_string();
            assert_eq!(
                cols(&text),
                painted_cols(&text),
                "{c:?} (U+{:04X})",
                c as u32
            );
        }
    }
}

#[test]
fn no_script_loses_a_letter_at_the_edge() {
    for text in SCRIPTS {
        // A tab is expanded before it is wrapped, and no other control
        // character is drawn.
        if text.contains(char::is_control) {
            continue;
        }
        for width in 4..=40u16 {
            for wrapped in [wrap_text(text, width), wrap_output(text, width)] {
                for line in wrapped {
                    let mut buf = Buffer::empty(Rect::new(0, 0, width, 1));
                    buf.set_string(0, 0, &line, Style::default());
                    let painted: String = (0..width)
                        .map(|x| buf[(x, 0)].symbol())
                        .collect::<String>()
                        .split_whitespace()
                        .collect();
                    let expected: String = line
                        .replace(['\u{200b}', '\u{feff}'], "")
                        .split_whitespace()
                        .collect();
                    assert_eq!(painted, expected, "{line:?} at {width} columns");
                }
            }
        }
    }
}

#[test]
fn ellipsize_marks_a_cut_and_keeps_fitting_text_whole() {
    // The honest truncate: text that fits is untouched, text that doesn't
    // ends in a `…` occupying the last column — the marker every silent
    // truncate_cols call site upgrades to, so a user always knows a row was
    // cut (docs/architecture/design.md).
    assert_eq!(ellipsize("fits", 10), "fits");
    assert_eq!(ellipsize("exactly ten", 11), "exactly ten");
    assert_eq!(ellipsize("this is too long", 7), "this i…");
    assert_eq!(
        cols(&ellipsize("this is too long", 7)),
        7,
        "never overflows"
    );
    // Wide glyphs: the budget is columns, so the … replaces a whole CJK cell.
    assert_eq!(ellipsize("你好世界", 5), "你好…");
    // Degenerate budgets never panic and never overflow.
    assert_eq!(ellipsize("text", 0), "");
    assert_eq!(ellipsize("text", 1), "…");
}

#[test]
fn a_cut_between_two_words_ends_against_the_first() {
    // `too …` reads as a word gone missing, not as a row cut short.
    assert_eq!(ellipsize("this is too long", 13), "this is too…");
    assert_eq!(ellipsize("this is too long", 9), "this is…");
    assert_eq!(ellipsize("a  b", 3), "a…");
    assert_eq!(ellipsize("   indented", 3), "  …", "the indent stays put");
    // A row of spans is cut the same, whichever span the space is in.
    let cut = |spans: &[&str], width| {
        let spans = spans.iter().map(|text| Span::raw(text.to_string()));
        plain(&clamp_spans(spans.collect(), width))
    };
    assert_eq!(cut(&["two ", "words here"], 5), "two…");
    assert_eq!(cut(&["two", " ", "words here"], 5), "two…");
    assert_eq!(cut(&["two ", "words here"], 11), "two words…");
    assert_eq!(cut(&["two ", "words here"], 14), "two words here");
    assert_eq!(cut(&["  ", "indented"], 3), "  …");
}

#[test]
fn ellipsize_start_keeps_the_tail_and_marks_the_cut_at_the_front() {
    // A path's last components say the most about it, so a cut one keeps
    // its tail behind a leading `…`.
    assert_eq!(ellipsize_start("fits", 10), "fits");
    assert_eq!(ellipsize_start("~/src/alter-zero", 12), "…/alter-zero");
    assert_eq!(cols(&ellipsize_start("~/src/alter-zero", 12)), 12);
    // Columns, not characters: the `…` takes the place of a whole wide cell.
    assert_eq!(ellipsize_start("世界你好", 5), "…你好");
    assert_eq!(ellipsize_start("text", 0), "");
    assert_eq!(ellipsize_start("text", 1), "…");
}

#[test]
fn ellipsize_middle_keeps_both_ends_and_marks_the_cut_between_them() {
    // A branch's head says what kind of work it is (`feat/`) and its tail
    // what sets it apart from its siblings (an issue number, a suffix), so a
    // cut one loses its middle; the tail takes the odd column.
    assert_eq!(ellipsize_middle("fits", 10), "fits");
    assert_eq!(ellipsize_middle("feat/two-row-footer", 12), "feat/…footer");
    assert_eq!(
        ellipsize_middle("feat/two-row-footer", 15),
        "feat/tw…-footer"
    );
    assert_eq!(cols(&ellipsize_middle("feat/two-row-footer", 12)), 12);
    // Columns, not characters: a wide cell is kept or dropped whole, never
    // split, and the row never overflows.
    assert_eq!(ellipsize_middle("你好世界", 5), "你…界");
    assert!(cols(&ellipsize_middle("你好世界", 4)) <= 4);
    assert_eq!(ellipsize_middle("text", 0), "");
    assert_eq!(ellipsize_middle("text", 1), "…");
}

#[test]
fn ellipsize_path_keeps_the_root_and_the_name_and_cuts_the_folders_between() {
    // A path's root says where it lives (`~`, `/tmp`, `/mnt/c`) and its
    // name which directory it is: a cut path keeps the name whole behind
    // the `…` and gives the rest of the room to its start.
    let path = "~/Codes/rust/alter-zero";
    assert_eq!(ellipsize_path(path, 40), path);
    assert_eq!(ellipsize_path(path, 20), "~/Codes/…/alter-zero");
    assert_eq!(ellipsize_path(path, 15), "~/C…/alter-zero");
    assert_eq!(ellipsize_path(path, 13), "~…/alter-zero");
    assert_eq!(cols(&ellipsize_path(path, 15)), 15);
    // No room for a column of the root beside the name and its `…`: the
    // path gives way from its start, keeping as much of the name as fits.
    assert_eq!(ellipsize_path(path, 12), "…/alter-zero");
    assert_eq!(ellipsize_path(path, 8), "…er-zero");
    assert_eq!(ellipsize_path("~/世界/你好", 7), "~…/你好");
    assert_eq!(ellipsize_path(path, 0), "");
    assert_eq!(ellipsize_path(path, 1), "…");
}

#[test]
fn inline_emphasis_survives_a_wrap_boundary() {
    // A bold run that wraps keeps its style on every wrapped word.
    let lines = message_lines(Role::Assistant, "**alpha beta gamma delta**", 12);
    assert!(lines.len() >= 2, "wrapped into multiple rows");
    for line in &lines {
        for s in &line.spans {
            let t = s.content.as_ref();
            if t.trim().is_empty() || t == "● " {
                continue;
            }
            assert!(
                s.style.add_modifier.contains(Modifier::BOLD),
                "{t:?} should stay bold across the wrap"
            );
        }
    }
}

#[test]
fn list_item_wraps_with_a_hanging_indent() {
    // A long bullet wraps under the text, not back to the marker column.
    let rows: Vec<String> = message_lines(Role::Assistant, "- alpha beta gamma delta", 12)
        .iter()
        .map(plain)
        .collect();
    // content width 10: the "• " marker leaves 8 for text.
    assert_eq!(
        rows,
        vec!["● • alpha", "    beta", "    gamma", "    delta"]
    );
}

#[test]
fn cols_measures_emoji_clusters_as_two_columns() {
    // The Claude-Code / string-width policy, delivered by unicode-width 0.2:
    // every emoji cluster — a VS16 presentation pair, a ZWJ sequence, a
    // skin-tone modifier, a flag, a keycap — is TWO columns, matching how
    // modern terminals draw them. All the table column math (natural widths,
    // allocation, cell padding) rests on this, so a dependency regression
    // here would shatter emoji grids again.
    for (cluster, what) in [
        ("✅", "EAW-wide check mark"),
        ("⚠\u{FE0F}", "VS16 emoji-presentation pair"),
        ("👍🏽", "skin-tone modifier sequence"),
        ("👨\u{200D}👩\u{200D}👧\u{200D}👦", "family ZWJ sequence"),
        ("🇵🇭", "regional-indicator flag pair"),
        ("1\u{FE0F}\u{20E3}", "keycap sequence"),
        ("❤\u{FE0F}\u{200D}🔥", "ZWJ sequence over a VS16 base"),
    ] {
        assert_eq!(cols(cluster), 2, "{what}: {cluster:?}");
    }
}

// --- wrap_text ---

#[test]
fn wrap_text_breaks_on_word_boundaries() {
    assert_eq!(wrap_text("hello world", 5), vec!["hello", "world"]);
}

#[test]
fn wrap_text_keeps_text_that_fits_on_one_line() {
    assert_eq!(wrap_text("hello world", 11), vec!["hello world"]);
}

#[test]
fn wrap_text_hard_breaks_words_longer_than_width() {
    assert_eq!(wrap_text("aaaaaa", 3), vec!["aaa", "aaa"]);
    assert_eq!(wrap_text("abcdefg", 3), vec!["abc", "def", "g"]);
}

#[test]
fn wrap_text_preserves_blank_lines() {
    assert_eq!(wrap_text("a\n\nb", 10), vec!["a", "", "b"]);
}

#[test]
fn wrap_text_of_empty_string_is_a_single_blank_line() {
    assert_eq!(wrap_text("", 10), vec![""]);
}

#[test]
fn wrap_text_with_zero_width_does_not_wrap() {
    assert_eq!(wrap_text("a b", 0), vec!["a b"]);
}

#[test]
fn wrap_text_hard_breaks_a_word_that_is_an_exact_multiple_of_width() {
    // A word whose length is an exact multiple of the width must not leave a
    // phantom trailing blank line or drop the final full chunk.
    assert_eq!(wrap_text("aaaaaaaaa", 3), vec!["aaa", "aaa", "aaa"]);
}

#[test]
fn wrap_text_packs_a_following_word_onto_a_hard_break_remainder() {
    // "abcdefg" (7) hard-breaks at width 5 into "abcde" + the remainder "fg".
    // The next token "h" was whitespace-separated in the input, so the space
    // in "fg h" is real — this is ordinary greedy packing (like `fold`), not
    // an invented word boundary. Locks the behaviour against regression.
    assert_eq!(wrap_text("abcdefg h", 5), vec!["abcde", "fg h"]);
}

#[test]
fn wrap_text_exact_multiple_remainder_does_not_absorb_the_next_word() {
    // "aaaaaa" is an exact multiple of 3 → two full lines, nothing buffered,
    // so the following word "bb" correctly starts its own line.
    assert_eq!(wrap_text("aaaaaa bb", 3), vec!["aaa", "aaa", "bb"]);
}

#[test]
fn wrap_text_measures_wide_chars_as_two_columns() {
    // CJK glyphs occupy 2 terminal columns each, so only two fit in width 4
    // — not four, as a naive char count would allow.
    assert_eq!(wrap_text("你好世界", 4), vec!["你好", "世界"]);
}

#[test]
fn wrap_text_treats_a_zero_width_combining_mark_as_zero_columns() {
    // "e" + combining acute is one column wide, so it fits a width-1 line
    // instead of being hard-broken onto two lines like a 2-char count implies.
    assert_eq!(wrap_text("e\u{0301}", 1), vec!["e\u{0301}"]);
}

#[test]
fn wrap_text_hard_break_keeps_zwj_emoji_clusters_whole() {
    // A family emoji is one grapheme cluster (four emoji joined by U+200D
    // zero-width joiners). The hard-break must split the over-long "word"
    // only on grapheme boundaries — never inside a cluster, which would
    // leave a bare ZWJ at a line end and render broken glyphs.
    const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
    let text = FAMILY.repeat(50);
    let lines = wrap_text(&text, 78);
    assert!(lines.len() > 1, "the run is hard-broken across lines");
    for line in &lines {
        assert!(
            !line.ends_with('\u{200D}'),
            "no line ends mid-cluster on a joiner: {line:?}"
        );
        assert!(
            line.len() % FAMILY.len() == 0
                && line.matches(FAMILY).count() * FAMILY.len() == line.len(),
            "every line is whole clusters only: {line:?}"
        );
    }
    assert_eq!(lines.concat(), text, "no text lost by the break");
}

// --- wrap_output (word-boundary + whitespace-preserving, for tool output) ---

#[test]
fn wrap_output_breaks_at_word_boundaries_keeping_the_space() {
    let rows = wrap_output("sudo: a terminal is required", 12);
    assert!(rows.len() > 1, "the line wraps: {rows:?}");
    for r in &rows {
        assert!(cols(r) <= 12, "no row overflows: {rows:?}");
    }
    for r in &rows[1..] {
        assert!(
            !r.starts_with(' '),
            "continuations start at a word: {rows:?}"
        );
    }
    // The boundary space stays at the end of the current row, so
    // concatenating the rows reconstructs the line byte-exactly.
    assert_eq!(rows.concat(), "sudo: a terminal is required");
    for r in &rows[..rows.len() - 1] {
        assert!(
            r.ends_with(' '),
            "each break lands just past a space: {rows:?}"
        );
    }
}

#[test]
fn wrap_output_preserves_internal_space_runs_that_fit() {
    // Column-aligned output that fits is untouched — byte-exact.
    assert_eq!(
        wrap_output("-rw-r--r--  1 user   42 a.txt", 60),
        vec!["-rw-r--r--  1 user   42 a.txt"]
    );
}

#[test]
fn wrap_output_hard_breaks_an_overlong_word() {
    // A single word wider than the width can't break at a space — it
    // hard-breaks on grapheme boundaries like wrap_verbatim.
    let rows = wrap_output(&"x".repeat(25), 10);
    assert_eq!(rows, vec!["x".repeat(10), "x".repeat(10), "x".repeat(5)]);
}

#[test]
fn wrap_output_keeps_leading_indentation() {
    assert_eq!(
        wrap_output("    indented text", 40),
        vec!["    indented text"]
    );
}

#[test]
fn wrap_output_preserves_empty_lines() {
    assert_eq!(wrap_output("a\n\nb", 10), vec!["a", "", "b"]);
}

#[test]
fn wrap_output_zero_width_disables_wrapping() {
    assert_eq!(wrap_output("a b c", 0), vec!["a b c"]);
}

// --- wrap_verbatim (the whitespace-preserving wrap for tool output) ---

#[test]
fn wrap_verbatim_preserves_leading_indentation() {
    assert_eq!(
        wrap_verbatim("    fn main() {", 40),
        vec!["    fn main() {"]
    );
}

#[test]
fn wrap_verbatim_preserves_internal_space_runs() {
    // `ls -l` / `tree` output is column-aligned by space runs; every byte
    // of a line that fits must survive verbatim.
    assert_eq!(
        wrap_verbatim("-rw-r--r--  1 user   42 a.txt\n│   ├── b", 60),
        vec!["-rw-r--r--  1 user   42 a.txt", "│   ├── b"]
    );
}

#[test]
fn wrap_verbatim_preserves_empty_lines() {
    assert_eq!(wrap_verbatim("a\n\nb", 10), vec!["a", "", "b"]);
}

#[test]
fn wrap_verbatim_hard_breaks_wide_chars_on_column_boundaries() {
    // CJK glyphs are two columns each, so only two fit in width 4 — the
    // break is display-width-aware like wrap_text's.
    assert_eq!(wrap_verbatim("你好世界", 4), vec!["你好", "世界"]);
}

#[test]
fn wrap_verbatim_hard_breaks_on_grapheme_boundaries() {
    // A ZWJ family-emoji cluster is never severed mid-joiner.
    const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
    let text = FAMILY.repeat(10);
    let lines = wrap_verbatim(&text, 8);
    assert!(lines.len() > 1, "hard-broken across lines");
    for line in &lines {
        assert!(
            !line.ends_with('\u{200D}'),
            "no line ends mid-cluster: {line:?}"
        );
    }
    assert_eq!(lines.concat(), text, "no text lost by the break");
}

#[test]
fn wrap_verbatim_keeps_spaces_at_a_hard_break() {
    // Unlike wrap_text, the break invents no word boundaries and drops no
    // whitespace: the wrapped pieces re-concatenate to the original line.
    let line = "  indented   with  runs  and  more  padding  ";
    let lines = wrap_verbatim(line, 10);
    assert!(lines.len() > 1);
    assert_eq!(lines.concat(), line);
}

#[test]
fn wrap_verbatim_with_zero_width_does_not_wrap() {
    assert_eq!(wrap_verbatim("a  b", 0), vec!["a  b"]);
}

#[test]
fn assistant_over_width_code_hard_breaks_keeping_whitespace() {
    // A code line wider than the code area hard-breaks (no word-collapse); the
    // first row keeps the leading indentation. There is no language label and
    // no gutter, so the rendered rows are the wrapped code alone (under the
    // bullet/indent).
    let src = "```\n        eight_spaces_then_a_very_long_token_here\n```";
    let lines = message_lines(Role::Assistant, src, 22);
    let code: Vec<String> = lines.iter().map(plain).collect();
    // At least two wrapped code rows (no label row now).
    assert!(code.len() >= 2, "hard-broke into rows: {code:?}");
    assert!(
        code.iter().any(|l| l.contains("        eight")),
        "leading spaces survive on the first code row: {code:?}"
    );
}

#[test]
fn tool_lines_wraps_a_long_command_output_line_instead_of_clipping() {
    // The FINISHED (committed) bash cell must wrap a long output line like
    // the Ctrl+O view does, not clip it at the width — the text used to
    // disappear past the terminal edge (the reported bug;
    // docs/tools/tool-streaming.md).
    let long = "0123456789".repeat(6); // 60 cols
    let lines = tool_lines(
        &tool("Bash", "cat log", ToolStatus::Ok, &long),
        40,
        &PathDisplay::VERBATIM,
    );
    // width 40 − the 5-col `  ⎿  ` gutter = 35 content cols → 2 rows, and a
    // single source line → no hint.
    let body: Vec<String> = lines[1..].iter().map(plain).collect();
    assert_eq!(body.len(), 2, "the 60-col line wraps to two rows: {body:?}");
    let joined: String = body
        .iter()
        .map(|l| l.chars().skip(5).collect::<String>()) // drop the 5-col gutter
        .collect::<Vec<_>>()
        .concat();
    assert_eq!(joined, long, "every column is preserved, not clipped");
    for l in &lines {
        assert!(cols(&plain(l)) <= 40, "no row overflows the width: {l:?}");
    }
}

#[test]
fn a_finished_shell_output_wraps_a_long_line_showing_every_line() {
    // The reported bug, mechanism for mechanism: a `! sudo …` cell whose
    // first output line is longer than the terminal used to lose the text
    // past the edge. Both lines must show in full, wrapped, with no expand
    // hint (they fit the row budget).
    let out = "sudo: a terminal is required to read the password; either use the -S option\n\
               sudo: a password is required";
    let mut t = tool("sudo pacman -Rns steam", "", ToolStatus::Ok, out);
    t.shell = true;
    let lines: Vec<String> = tool_lines(&t, 50, &PathDisplay::VERBATIM)
        .iter()
        .map(plain)
        .collect();
    let joined = lines.join("\n");
    assert!(
        joined.contains("either use the -S option"),
        "the full first line survives the wrap: {joined:?}"
    );
    assert!(
        joined.contains("a password is required"),
        "the second line still shows: {joined:?}"
    );
    assert!(
        !joined.contains("ctrl+o to expand"),
        "both lines fit the budget — no hint: {joined:?}"
    );
    for l in &lines {
        assert!(cols(l) <= 50, "no row overflows the width: {l:?}");
    }
}

#[test]
fn running_command_lines_wraps_a_long_tail_line_instead_of_clipping() {
    // The inline streaming tail must wrap like the Ctrl+O view does
    // (wrap_verbatim — docs/tools/tool-streaming.md), not silently clip at the
    // width: every streamed column stays visible in the live cell.
    let long = "0123456789".repeat(6); // 60 cols
    let t = tool("Bash", "cat log", ToolStatus::Running, &long);
    let lines = running_command_lines(
        &t,
        &crate::app::LiveTail::default(),
        Duration::from_secs(1),
        Duration::ZERO,
        40,
        &PathDisplay::VERBATIM,
    );
    // width 40 − the 5-col `  ⎿  ` gutter = 35 content cols → 2 rows, then
    // the clock row (docs/tools/tool-streaming.md).
    let body: Vec<String> = lines[1..].iter().map(plain).collect();
    assert_eq!(
        body.len(),
        3,
        "the 60-col line wraps to two rows over the clock row: {body:?}"
    );
    // Strip the 5-char `  ⎿  ` gutter / continuation indent off each row.
    let joined: String = body[..2]
        .iter()
        .map(|l| l.chars().skip(5).collect::<String>())
        .collect::<Vec<_>>()
        .concat();
    assert_eq!(joined, long, "no column is dropped: {body:?}");
}

#[test]
fn preview_rows_counts_a_wrapped_running_tail() {
    // Strip sizing and paint agree when the tail wraps: preview_rows
    // counts the wrapped rows (header + windowed tail + the clock row), not
    // one row per source line. The Ctrl+B hint never adds a row.
    let mut app = App::new();
    // The per-call cell: a reading command collapses into the read/search
    // group's cell otherwise (docs/tools/tool-groups.md).
    app.settings_mut().verbose = true;
    app.begin_stream();
    app.start_tool("Bash", "cat log", None);
    app.set_command_elapsed(Some(Duration::from_secs(3)));
    app.push_tool_output(&"y".repeat(70)); // 35 content cols → 2 rows
    assert_eq!(
        preview_rows(&app, 40),
        4,
        "header + 2 wrapped tail rows + the clock row"
    );
}

#[test]
fn tool_lines_wraps_a_long_header_aligned_under_the_open_paren() {
    // A long `Bash(…)` command must not run off the terminal edge: the args
    // word-wrap across continuation rows, each indented to align **under the
    // opening `(`** (Claude-Code's wrapped header) so the wrap reads clean and
    // no part of the command is lost.
    let cmd = "curl -s \"wttr.in/Warsaw?format=%C+%t+%w+%h\" 2>/dev/null \
               || echo \"wttr.in unavailable, trying alternative...\"";
    let lines = tool_lines(
        &tool("Bash", cmd, ToolStatus::Ok, "out"),
        80,
        &PathDisplay::VERBATIM,
    );
    let header: Vec<String> = lines
        .iter()
        .take_while(|l| !plain(l).contains('⎿'))
        .map(plain)
        .collect();
    // The header spans more than one row.
    assert!(header.len() >= 2, "long header wraps: {header:?}");
    // No row exceeds the width — nothing is clipped.
    for l in &lines {
        assert!(
            cols(&plain(l)) <= 80,
            "row stays within the width: {:?}",
            plain(l)
        );
    }
    // Row 0 opens the header; the `(` sits at `cols("● Bash")`.
    assert!(header[0].starts_with("● Bash("), "row 0 opens the header");
    let paren_col = cols("● Bash");
    assert_eq!(
        header[0].chars().nth(paren_col),
        Some('('),
        "the open paren sits at cols(\"● Bash\")"
    );
    // The continuation is indented by exactly that many spaces, so its first
    // character lands directly under the `(` — not one column past it.
    assert!(
        header[1].starts_with(&" ".repeat(paren_col)),
        "continuation is indented to the open paren: {:?}",
        header[1]
    );
    assert_ne!(
        header[1].chars().nth(paren_col),
        Some(' '),
        "the continuation's content begins right under the (: {:?}",
        header[1]
    );
    // Nothing is lost — the command's start and end both survive.
    let joined: String = header
        .iter()
        .map(|r| r.trim())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        joined.contains("curl -s"),
        "keeps the command head: {joined:?}"
    );
    assert!(
        joined.contains("alternative...\")"),
        "keeps the command tail and closing paren: {joined:?}"
    );
}

#[test]
fn tool_lines_truncates_a_very_long_header_with_an_ellipsis() {
    // A very long command is cut inline at TOOL_HEADER_MAX_COLS columns, the
    // remainder replaced by `…)` (Claude-Code's truncated command), at a
    // width whose two header rows hold that many; the whole thing is still
    // shown in the Ctrl+O view.
    let cmd = "for i in {1..5}; do echo \"=== Iteration $i ===\" \
               && echo \"Current time: $(date)\" \
               && echo \"System uptime: $(uptime)\" \
               && echo \"Memory usage: $(free -h | grep Mem)\"; done";
    assert!(
        cols(cmd) > TOOL_HEADER_MAX_COLS,
        "the fixture is over budget"
    );
    let lines = tool_lines(
        &tool("Bash", cmd, ToolStatus::Ok, "out"),
        100,
        &PathDisplay::VERBATIM,
    );
    let header: Vec<String> = lines
        .iter()
        .take_while(|l| !plain(l).contains('⎿'))
        .map(plain)
        .collect();
    let shown: String = header
        .iter()
        .map(|row| row.trim_start())
        .collect::<Vec<_>>()
        .concat();
    // Rows drop the space a break fell on, so compare with spaces removed.
    assert_eq!(
        shown.replace(' ', ""),
        format!(
            "●Bash({}{TOOL_HEADER_ELLIPSIS})",
            truncate_cols(cmd, TOOL_HEADER_MAX_COLS).replace(' ', "")
        ),
        "the first {TOOL_HEADER_MAX_COLS} columns, then the marker: {header:?}"
    );
    // The truncation `…` is the same bold white as the args, not dim grey.
    let ell_line = lines
        .iter()
        .find(|l| plain(l).contains(TOOL_HEADER_ELLIPSIS))
        .unwrap();
    let ell = ell_line
        .spans
        .iter()
        .find(|s| s.content.contains(TOOL_HEADER_ELLIPSIS))
        .unwrap();
    assert_eq!(
        ell.style.fg,
        Some(tool_args_color()),
        "the truncation … matches the args colour, not grey"
    );
    // Still no clipping past the width.
    for l in &lines {
        assert!(
            cols(&plain(l)) <= 100,
            "row stays within the width: {:?}",
            plain(l)
        );
    }
    // The continuations still align under the `(`.
    let paren_col = cols("● Bash");
    assert!(header[1].starts_with(&" ".repeat(paren_col)));
}

#[test]
fn edit_full_view_colours_wrapped_continuation_rows_by_their_source_line() {
    // A `+` line longer than the width wraps into several rows in the Ctrl+O
    // view. Every wrapped row of an added line must stay green (and a removed
    // line red) — colouring each display row by ITS OWN first char would
    // leave the marker-less continuation rows dim (or mis-colour them).
    let added = format!("+{}", "x".repeat(60));
    let removed = format!("-{}", "y".repeat(60));
    let output = format!("Updated a.rs (+1 -1)\n{added}\n{removed}");
    let width = 24; // body width ~20 → the 61-char lines wrap into several rows
    let lines = tool_full_lines(
        &tool("Edit", "a.rs", ToolStatus::Ok, &output),
        width,
        &PathDisplay::VERBATIM,
    );
    let content_fg = |l: &Line| l.spans.last().unwrap().style.fg;
    let add_rows: Vec<_> = lines.iter().filter(|l| plain(l).contains('x')).collect();
    let del_rows: Vec<_> = lines.iter().filter(|l| plain(l).contains('y')).collect();
    assert!(
        add_rows.len() > 1,
        "the added line wrapped into multiple rows"
    );
    assert!(
        del_rows.len() > 1,
        "the removed line wrapped into multiple rows"
    );
    for row in add_rows {
        assert_eq!(
            content_fg(row),
            Some(tool_diff_add_color()),
            "every wrapped +row is green"
        );
    }
    for row in del_rows {
        assert_eq!(
            content_fg(row),
            Some(tool_diff_del_color()),
            "every wrapped -row is red"
        );
    }
}

#[test]
fn file_cell_wraps_long_rows_under_the_content_column() {
    // A long numbered row wraps (not truncates); continuations align under
    // the content column and keep the row's tint, and no row overflows.
    let output = format!("Updated a.rs (+1 -0)\n1 +{}", "x".repeat(60));
    let width = 30u16;
    let lines = tool_full_lines(
        &tool("Edit", "a.rs", ToolStatus::Ok, &output),
        width,
        &PathDisplay::VERBATIM,
    );
    let rows: Vec<_> = lines.iter().filter(|l| plain(l).contains('x')).collect();
    assert!(rows.len() > 1, "the 60-char row wrapped");
    let cont = plain(rows[1]);
    // 6 (numbered indent) + cols("1 +") = 9 blank columns, then the content.
    assert!(cont.starts_with("         x"), "got {cont:?}");
    for r in &rows {
        assert!(
            r.spans
                .iter()
                .skip(1)
                .all(|s| s.style.bg == Some(tool_diff_add_bg())),
            "every wrapped row keeps the add tint"
        );
        assert!(cols(&plain(r)) <= width as usize);
    }
}

#[test]
fn tool_lines_wraps_a_peek_line_within_the_width_preserving_content() {
    // A peek line never overflows the terminal width (column-aware) — and,
    // when it's longer than the width, it **wraps** rather than clipping,
    // so no content is lost. A 50-col line at width 30 (25 content cols)
    // fits the row budget → two wrapped rows, no hint, every column kept.
    let long = "abcdefghij".repeat(5); // 50 cols
    let lines = tool_lines(
        &tool("Bash", "y", ToolStatus::Ok, &long),
        30,
        &PathDisplay::VERBATIM,
    );
    for line in &lines {
        assert!(cols(&plain(line)) <= 30, "no line exceeds the width");
    }
    let body: Vec<String> = lines[1..].iter().map(plain).collect();
    assert_eq!(body.len(), 2, "the 50-col line wraps to two rows: {body:?}");
    let joined: String = body
        .iter()
        .map(|l| l.chars().skip(5).collect::<String>()) // drop the 5-col gutter
        .collect::<Vec<_>>()
        .concat();
    assert_eq!(joined, long, "every column is preserved by the wrap");
}

#[test]
fn a_shell_tools_full_output_keeps_its_whitespace_verbatim() {
    // `ls -l` columns / `tree` guides / indented code must survive the
    // expanded (Ctrl+O) view byte-for-byte: the collapsed inline peek shows
    // these lines verbatim (`truncate_cols`), so the "full output" view
    // must never be *less* faithful by collapsing the space runs.
    let mut t = tool(
        "tree",
        "",
        ToolStatus::Ok,
        "/home/me\n│   ├── a\n    indented   run",
    );
    t.shell = true;
    let lines: Vec<String> = tool_full_lines(&t, 80, &PathDisplay::VERBATIM)
        .iter()
        .map(plain)
        .collect();
    assert_eq!(
        lines,
        vec!["  ⎿  /home/me", "     │   ├── a", "         indented   run",],
        "every output line verbatim under the corner"
    );
}

#[test]
fn cursor_sits_on_the_last_wrapped_input_row() {
    // "ab\ncd" → two rows; the cursor follows the end onto the second text
    // row (y = 2) just after the indented "cd" (x = 2 + 2).
    let mut app = App::new();
    app.input = TextArea::from_text("ab\ncd");
    let area = Rect::new(
        0,
        0,
        20,
        live_height(&app.input, 20, 24, false, 0, 0, 0, 0, 0, 0, 0),
    );
    assert_eq!(cursor_position(area, &app), (4, 2));
}

#[test]
fn bullet_prefixes_all_occupy_bullet_width_columns() {
    let bw = BULLET_WIDTH as usize;
    assert_eq!(cols(PROMPT), bw, "prompt width matches BULLET_WIDTH");
    assert_eq!(cols(USER_BULLET), bw, "user bullet matches BULLET_WIDTH");
    assert_eq!(cols(AI_BULLET), bw, "assistant bullet matches BULLET_WIDTH");
    assert_eq!(cols(ERROR_BULLET), bw, "error bullet matches BULLET_WIDTH");
    assert_eq!(cols(INDENT), bw, "continuation indent matches BULLET_WIDTH");
}

#[test]
fn header_keeps_the_mascot_at_mid_width() {
    // 50 columns is the smoke suite's resize target (Phase 45): the mascot
    // tier still fits there — art + gap + a clamped metadata column.
    let width = 50;
    let lines = header_lines(&with_session(), width);
    let text = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
    assert!(text.contains('█'), "mascot art kept: {text:?}");
    assert!(
        text.contains(env!("CARGO_PKG_VERSION")),
        "version kept: {text:?}"
    );
    assert!(text.contains("~/alter-zero"), "cwd kept: {text:?}");
    for line in &lines {
        assert!(
            cols(&plain(line)) <= width as usize,
            "fits {width}: {line:?}"
        );
    }
}

#[test]
fn header_never_exceeds_the_width() {
    let app = with_session();
    for width in [16u16, 20, 24, 39, 40, 50, 73, 75, 80, 120] {
        for line in header_lines(&app, width) {
            assert!(
                cols(&plain(&line)) <= width as usize,
                "width {width}: row {:?} overflows",
                plain(&line)
            );
        }
    }
}

#[test]
fn a_shell_header_message_renders_like_a_user_line_with_a_bang() {
    let lines = message_lines(Role::Shell, "pwd", 40);
    assert_eq!(plain(&lines[0]).trim_end(), "! pwd");
    // The bang is the shell accent; the row carries the dark user block,
    // padded to the full content width (the mock's "dark line wrap").
    assert_eq!(lines[0].spans[0].style.fg, Some(shell_mode_color()));
    assert_eq!(lines[0].style.bg, Some(user_bg_color()));
    assert_eq!(cols(&plain(&lines[0])), 40, "padded to the full width");
}

#[test]
fn a_truncated_shell_output_appends_an_ellipsis_marker_in_the_full_view() {
    // Over-cap output is cut to its head; the expanded (Ctrl+O) view appends
    // a dim `…` line after the last retained line so the user sees more was
    // dropped (it is not recoverable — nothing to expand to).
    let mut t = tool("tree ~/", "", ToolStatus::Ok, "/home/me\n├── a\n├── b");
    t.shell = true;
    t.truncated = true;
    let lines: Vec<String> = tool_full_lines(&t, 70, &PathDisplay::VERBATIM)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert_eq!(lines[0], "  ⎿  /home/me");
    assert_eq!(lines[1], "     ├── a");
    assert_eq!(lines[2], "     ├── b");
    assert_eq!(
        lines[3], "     …",
        "the truncation marker, aligned under the corner: {lines:?}"
    );
}

#[test]
fn a_complete_shell_output_has_no_truncation_marker() {
    // When the output was kept in full, no `…` marker is appended.
    let mut t = tool("ls", "", ToolStatus::Ok, "a\nb");
    t.shell = true;
    let lines: Vec<String> = tool_full_lines(&t, 70, &PathDisplay::VERBATIM)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert_eq!(
        lines,
        vec!["  ⎿  a", "     b"],
        "no trailing marker: {lines:?}"
    );
}

// ===== audited-defect regressions (2026-07 review) =====

#[test]
fn truncate_cols_measures_graphemes_not_chars() {
    // ❤️ (U+2764 U+FE0F) paints 2 columns (str-level width, what ratatui
    // uses); summing per-char widths counted 1 and let truncations
    // overflow their budget 2x.
    let hearts = "❤️".repeat(4); // 8 display columns
    assert_eq!(cols(&hearts), 8);
    let kept = truncate_cols(&hearts, 4);
    assert_eq!(cols(&kept), 4, "the kept prefix fits the budget as painted");
    assert_eq!(kept, "❤️".repeat(2));
}

#[test]
fn truncate_cols_never_splits_a_zwj_cluster() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"; // 👨‍👩‍👧, 2 cols
    let s = format!("{family} ok");
    assert_eq!(
        truncate_cols(&s, 3),
        format!("{family} "),
        "the whole cluster (2 cols) fits a 3-col budget"
    );
    assert_eq!(
        truncate_cols(&s, 1),
        "",
        "a cluster wider than the budget is dropped whole, never split"
    );
}

// --- WrapMode: the wrap / count / clip triple (docs/rendering/long-lines.md) ---

#[test]
fn wrap_mode_rows_counts_exactly_what_it_would_build() {
    // The counter and the wrapper are two views of one scan, so a `+N lines`
    // hint can never count rows a different wrapper would have produced.
    // Property: for every mode, text and width, `rows` == `wrap(...).len()`.
    let corpus = [
        "",
        "short",
        "a  b   c",
        "the quick brown fox jumps over the lazy dog",
        "sudo: a terminal is required to read the password; either use the -S \
         option or configure an askpass helper",
        &"x".repeat(600),
        &"0123456789 ".repeat(20),
        "  indented   columns   stay   put  ",
        "你好世界 CJK is two columns wide 你好世界",
        "line one\nline two\n\nline four",
        "trailing space at the break ",
        &format!("{}\n{}", "y".repeat(120), "z"),
    ];
    for mode in [WrapMode::Output, WrapMode::Verbatim] {
        for text in corpus {
            for width in [0u16, 1, 2, 5, 13, 35, 80] {
                assert_eq!(
                    mode.rows(text, width),
                    mode.wrap(text, width).len(),
                    "{mode:?} at width {width} on {text:?}"
                );
            }
        }
    }
}

#[test]
fn wrap_mode_rows_agrees_with_the_free_wrappers() {
    // The free functions every other renderer calls ARE the modes, so the
    // Ctrl+O view's row count and a peek's hint measure the same thing.
    let text = "a long enough line to wrap a few times at a narrow width";
    assert_eq!(WrapMode::Output.wrap(text, 13), wrap_output(text, 13));
    assert_eq!(WrapMode::Verbatim.wrap(text, 13), wrap_verbatim(text, 13));
}

#[test]
fn wrap_output_never_emits_a_whitespace_only_row_at_an_exact_fit() {
    // A word that ends exactly at the width, followed by a space and another
    // full-width word, used to leave the boundary space as a row of its own —
    // a phantom blank row inside `ls`/`cat` output (and a `+1 lines` the hint
    // then counted). The break consumes the boundary whitespace instead.
    assert_eq!(wrap_output("hello world", 5), vec!["hello", "world"]);
    // A longer run at the break is consumed whole, never carried over.
    assert_eq!(wrap_output("abcd   ef", 4), vec!["abcd", "ef"]);
}

#[test]
fn wrap_output_continuations_never_start_with_the_break_space() {
    // The same exact fit with a short word after it: the space used to land
    // at the head of the next row, indenting `ef` by one column.
    assert_eq!(wrap_output("abcd ef", 4), vec!["abcd", "ef"]);
    assert_eq!(wrap_output("total 12", 5), vec!["total", "12"]);
}

#[test]
fn wrap_output_keeps_the_break_space_when_it_fits() {
    // Unchanged: a space that fits on the row stays at its end, so a row
    // that broke at a word boundary still ends in the space the source had.
    assert_eq!(wrap_output("abc def", 4), vec!["abc ", "def"]);
    assert_eq!(wrap_output("ab   cd", 4), vec!["ab  ", "cd"]);
}

#[test]
fn wrap_output_drops_trailing_whitespace_that_overflows_an_exact_fit() {
    // Trailing spaces past an exactly-full row have no row to live on: the
    // line ends with the full row, not an extra blank one.
    assert_eq!(wrap_output("abcd  ", 4), vec!["abcd"]);
}

#[test]
fn wrap_mode_rows_agrees_with_wrap_at_an_exact_fit() {
    for (text, width) in [
        ("hello world", 5u16),
        ("abcd ef", 4),
        ("abcd   ef", 4),
        ("abcd  ", 4),
    ] {
        assert_eq!(
            WrapMode::Output.rows(text, width),
            wrap_output(text, width).len(),
            "{text:?} @ {width}"
        );
    }
}

// --- wrap_output fills a row before a token wider than any row (docs/tools/tools.md) ---

#[test]
fn wrap_output_fills_the_row_before_a_token_wider_than_any_row() {
    // Ink's wrap (wrap-ansi's hard mode): a token that fits on no row is
    // broken from where it stands when moving it down would cost a row.
    // `ab ` + 17 x's at 10 columns: 7 on this row + 10 = two rows, where
    // moving the token down would take three.
    assert_eq!(
        wrap_output(&format!("ab {}", "x".repeat(17)), 10),
        vec![format!("ab {}", "x".repeat(7)), "x".repeat(10)]
    );
}

#[test]
fn wrap_output_moves_an_over_wide_token_down_when_that_costs_nothing() {
    // The tie: `ab ` + 20 x's is three rows either way, so the token starts
    // a row of its own — cleaner, and what wrap-ansi does.
    assert_eq!(
        wrap_output(&format!("ab {}", "x".repeat(20)), 10),
        vec!["ab ".to_string(), "x".repeat(10), "x".repeat(10)]
    );
}

#[test]
fn wrap_output_still_moves_a_word_that_fits_a_row_down_whole() {
    // Unchanged for every word that *can* fit a row: it moves down whole.
    assert_eq!(wrap_output("abcdef ghijkl", 10), vec!["abcdef ", "ghijkl"]);
}

#[test]
fn wrap_mode_rows_agrees_with_wrap_when_a_token_fills_the_row() {
    for (text, width) in [
        (format!("ab {}", "x".repeat(17)), 10u16),
        (format!("ab {}", "x".repeat(20)), 10),
        (format!("curl -s \"{}\" | head", "y".repeat(140)), 66),
        (format!("a b c {} d", "z".repeat(31)), 12),
    ] {
        assert_eq!(
            WrapMode::Output.rows(&text, width),
            wrap_output(&text, width).len(),
            "{text:?} @ {width}"
        );
        assert_eq!(
            wrap_output(&text, width).concat().replace(' ', ""),
            text.replace(' ', ""),
            "no character lost: {text:?} @ {width}"
        );
    }
}

// --- The short-line rule (docs/performance/input-latency.md) ---

#[test]
fn no_character_is_wider_than_its_bytes() {
    // What the short-line rule rests on: a line's display width never
    // exceeds its length in bytes, so a line no longer than its row in bytes
    // fits it. One byte is at most one column, and a two-column character is
    // at least three bytes.
    for c in (0..=0x0010_FFFFu32).filter_map(char::from_u32) {
        let mut buf = [0u8; 4];
        let s = c.encode_utf8(&mut buf);
        assert!(
            cols(s) <= s.len(),
            "U+{:04X} is {} columns in {} bytes",
            c as u32,
            cols(s),
            s.len()
        );
    }
}

#[test]
fn a_line_no_longer_than_its_row_is_counted_without_a_scan() {
    // A command's output is mostly lines shorter than the terminal, and the
    // running cell counts every one of them on every build to say how many
    // rows its window hides. Walking each a grapheme at a time to learn it is
    // one row was most of what a noisy command cost a frame.
    let text = (0..500)
        .map(|i| format!("line {i} of the command's output"))
        .collect::<Vec<_>>()
        .join("\n");
    let before = crate::ui::wrap::scanned_lines();
    assert_eq!(WrapMode::Output.rows(&text, 80), 500);
    assert_eq!(WrapMode::Verbatim.rows(&text, 80), 500);
    assert_eq!(WrapMode::Output.wrap(&text, 80).len(), 500);
    assert_eq!(
        crate::ui::wrap::scanned_lines() - before,
        0,
        "a line no longer than its row is one row: there is nothing to walk"
    );
}

#[test]
fn the_short_line_rule_wraps_exactly_as_the_scan_does() {
    // The rule is a shortcut, never a second opinion: wherever it applies,
    // the grapheme scan gives the same rows.
    let corpus = [
        "",
        "short",
        "a  b   c",
        "   leading",
        "trailing   ",
        "    ",
        "你好世界",
        "e\u{301}x combining",
        "👩\u{200D}💻 dev",
        "❤\u{FE0F} vs16",
        "ｶ\u{FF9E} dakuten",
        "\u{7}bell and \u{1b}[31m escape",
        "zero\u{200B}width",
        "tab\there",
    ];
    for mode in [WrapMode::Output, WrapMode::Verbatim] {
        for line in corpus {
            for width in line.len().max(1)..line.len() + 4 {
                let mut ruled = Vec::new();
                mode.scan(line, width, &mut |row| ruled.push(row));
                let mut scanned = Vec::new();
                mode.scan_graphemes(line, width, width, &mut |row| scanned.push(row));
                assert_eq!(ruled, scanned, "{mode:?} at width {width} on {line:?}");
            }
        }
    }
}
