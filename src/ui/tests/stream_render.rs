//! Incremental streaming to scrollback (`docs/rendering/markdown.md`, `docs/architecture/flicker.md`).

use super::*;

#[test]
fn the_render_says_whether_any_of_the_reply_reached_scrollback() {
    // What a withdrawn reply attempt needs to know (docs/llm/offline.md *A
    // connection lost mid-reply*): rows already committed must be rebuilt
    // away; a reply still on its first line lives only in the strip.
    let mut render = StreamRender::new();
    assert!(!render.has_committed());
    assert!(render.commit("Half a li", 80).is_empty());
    assert!(
        !render.has_committed(),
        "the line still growing is withheld"
    );
    assert!(!render.commit("Half a line.\nAnd mo", 80).is_empty());
    assert!(
        render.has_committed(),
        "the finished line went to scrollback"
    );
    render.reset();
    assert!(
        !render.has_committed(),
        "a reset starts the next reply clean"
    );
}

/// Stream `reply` a character at a time through what the loop runs per
/// chunk — the commit, then the strip's preview — and finish it, returning
/// every row that reached scrollback.
fn stream_char_by_char(reply: &str, width: u16) -> Vec<Line<'static>> {
    let mut render = StreamRender::new();
    let mut committed = Vec::new();
    for end in (1..=reply.len()).filter(|&end| reply.is_char_boundary(end)) {
        let prefix = &reply[..end];
        committed.extend(render.commit(prefix, width));
        let _ = render.preview(prefix, width, 8);
    }
    committed.extend(render.finish(reply, width));
    committed
}

/// Whether some span of `rows` carries `url` as its link target.
fn links_to(rows: &[Line<'_>], url: &str) -> bool {
    rows.iter()
        .flat_map(|line| &line.spans)
        .any(|span| crate::links::style_link(&span.style).as_deref() == Some(url))
}

#[test]
fn a_streamed_url_is_interned_once_not_once_per_prefix() {
    // The interner is append-only for the process, and the strip's preview
    // renders the line still growing on every chunk: each prefix a URL
    // passed through — `https://q`, `https://qx`, … — used to be interned
    // and kept for good (`docs/rendering/links.md`). Only the URL itself may be.
    let url = "https://qx-streamed-once.test/guide/page?q=1";
    let committed = stream_char_by_char(&format!("Read {url} first.\n\nThen ask."), 80);
    assert_eq!(crate::links::interned_prefixes_of(url), [url]);
    assert!(links_to(&committed, url), "scrollback links the whole URL");
}

#[test]
fn a_url_still_forming_in_the_preview_looks_like_a_link_and_opens_nothing_yet() {
    // What not interning it costs, and all it costs: while a bare URL is
    // the last thing on the line still streaming, the strip shows it in the
    // link dress with no target behind it — clicking it would have opened a
    // truncated address — and links it the moment a character ends it.
    let url = "https://qx-preview-forming.test/path";
    let mut render = StreamRender::new();
    let forming = render.preview(&format!("Read {url}"), 80, 8);
    let span = forming
        .iter()
        .flat_map(|line| &line.spans)
        .find(|span| span.content.contains("qx-preview-forming"))
        .expect("the URL is previewed");
    assert_eq!(span.style.fg, Some(crate::ui::theme::link_url_color()));
    assert!(span.style.add_modifier.contains(Modifier::UNDERLINED));
    assert_eq!(crate::links::style_link(&span.style), None);
    let settled = render.preview(&format!("Read {url} now"), 80, 8);
    assert!(links_to(&settled, url), "linked once a space ends it");
}

#[test]
fn a_link_still_forming_in_the_preview_reads_as_its_label_in_every_block() {
    // While a labelled link's target streams, the strip shows the rows a
    // link with no target renders as — its label alone, whatever block
    // holds it, with nothing behind it and nothing interned — and the `)`
    // links it (`docs/rendering/links.md` *A link still forming*).
    let target = "https://qx-forming-label.test/docs/getting-started";
    let forming = &target[..target.len() - 8];
    crate::links::with_target_display(crate::links::TargetDisplay::Hidden, || {
        for block in [
            "Read ",
            "- Read ",
            "> Read ",
            "## Read ",
            "| Doc | Link |\n|---|---|\n| Guide | ",
        ] {
            let mut render = StreamRender::new();
            let reply = format!("{block}[the guide]({forming}");
            let _ = render.commit(&reply, 80);
            let strip = render.preview(&reply, 80, usize::MAX);
            let label_alone = message_lines(Role::Assistant, &format!("{block}[the guide]()"), 80);
            assert_eq!(
                strip.iter().map(plain).collect::<Vec<_>>(),
                label_alone.iter().map(plain).collect::<Vec<_>>(),
                "{reply:?}"
            );
            assert!(
                !strip
                    .iter()
                    .flat_map(|line| &line.spans)
                    .any(|span| crate::links::style_link(&span.style).is_some()),
                "nothing opens before the target is whole: {reply:?}"
            );
            let whole = format!("{block}[the guide]({target})");
            let _ = render.commit(&whole, 80);
            let linked = render.preview(&whole, 80, usize::MAX);
            assert!(links_to(&linked, target), "{whole:?}");
        }
    });
    assert_eq!(crate::links::interned_prefixes_of(target), [target]);
    // A line that ended on an unclosed link is the literal text CommonMark
    // makes it, in the strip as in scrollback.
    let ended = "Read [the guide](https://qx-forming-ended.test/do\nnext";
    let mut render = StreamRender::new();
    let mut screen: Vec<String> = render.commit(ended, 80).iter().map(plain).collect();
    screen.extend(render.preview(ended, 80, usize::MAX).iter().map(plain));
    assert!(
        screen
            .iter()
            .any(|row| row.contains("[the guide](https://qx-forming-ended.test/do")),
        "{screen:?}"
    );
}

#[test]
fn a_link_with_no_label_previews_its_address_as_it_arrives() {
    // A link whose label shows nothing finishes as its target, so while the
    // target streams the strip shows the address so far, the way a bare URL
    // still forming reads — in the link dress, with nothing behind it and
    // nothing interned — rather than an empty cell the `)` fills
    // (`docs/rendering/links.md` *A link still forming*). A badge whose
    // image has no alt text is such a link.
    let target = "https://qx-label-less.test/docs/getting-started";
    let forming = &target[..target.len() - 8];
    crate::links::with_target_display(crate::links::TargetDisplay::Hidden, || {
        for (block, label) in [
            ("Read ", ""),
            ("Read ", " "),
            ("| Doc | Link |\n|---|---|\n| Guide | ", ""),
            ("Build ", "![](https://img.test/badge.svg)"),
        ] {
            let mut render = StreamRender::new();
            let reply = format!("{block}[{label}]({forming}");
            let _ = render.commit(&reply, 80);
            let strip = render.preview(&reply, 80, usize::MAX);
            let rows: Vec<String> = strip.iter().map(plain).collect();
            let address = strip
                .iter()
                .flat_map(|line| &line.spans)
                .find(|span| span.content.contains(forming))
                .unwrap_or_else(|| panic!("{reply:?} previews its address so far: {rows:?}"));
            assert_eq!(address.style.fg, Some(crate::ui::theme::link_url_color()));
            assert!(address.style.add_modifier.contains(Modifier::UNDERLINED));
            assert_eq!(crate::links::style_link(&address.style), None, "{reply:?}");
            let whole = format!("{block}[{label}]({target})");
            let _ = render.commit(&whole, 80);
            let linked = render.preview(&whole, 80, usize::MAX);
            assert!(links_to(&linked, target), "{whole:?}");
        }
    });
    assert_eq!(crate::links::interned_prefixes_of(target), [target]);
    // An image shows its alt text and never its target, so one with no alt
    // text previews as nothing while its source streams, as it ends.
    let mut render = StreamRender::new();
    let image = "Look ![](https://qx-label-less-image.test/chart.png";
    let _ = render.commit(image, 80);
    let strip: Vec<String> = render
        .preview(image, 80, usize::MAX)
        .iter()
        .map(plain)
        .collect();
    assert_eq!(strip, ["● Look"]);
}

#[test]
fn a_streamed_url_in_a_code_block_is_interned_once() {
    // A code line is withheld whole until its newline, and previewed on
    // every chunk meanwhile — the same rule holds for a URL in it.
    let url = "https://qx-code-once.test/x/y?z=1";
    let committed = stream_char_by_char(&format!("```sh\ncurl {url}\n```\nDone."), 80);
    assert_eq!(crate::links::interned_prefixes_of(url), [url]);
    assert!(links_to(&committed, url), "scrollback links the whole URL");
}

#[test]
fn wrapped_code_and_heading_links_never_commit_partial_targets() {
    crate::links::with_test_interner(|| {
        let url = format!(
            "https://example.test/?token={}",
            "0123456789abcdef".repeat(4)
        );
        for full in [
            format!("Dashboard:\n`{url}`\nDone."),
            format!("```rust\nlet url = \"{url}\";\n```\nDone."),
            format!("```python\nrequests.get('{url}').json()\n```\nDone."),
            format!("    {url}\nDone."),
            format!("## Dashboard {url}\nDone."),
        ] {
            for width in [8, 26, 80] {
                let mut render = StreamRender::new();
                let mut committed = Vec::new();
                let expected = message_lines(Role::Assistant, &full, width);
                for end in 1..=full.len() {
                    let prefix = &full[..end];
                    committed.extend(render.commit(prefix, width));
                    assert_eq!(
                        committed,
                        expected[..committed.len()],
                        "committed targets cannot change (w={width}): {prefix:?}"
                    );
                    let mut visible = committed.clone();
                    visible.extend(render.preview(prefix, width, usize::MAX));
                    assert!(
                        matches_up_to_padding(
                            &visible,
                            &reply_so_far(prefix, width),
                            crate::ui::assistant::row_is_blank,
                        ),
                        "live preview matches batch including link carriers: {prefix:?}"
                    );
                }
                committed.extend(render.finish(&full, width));
                assert_eq!(committed, expected);
                let linked: String = committed
                    .iter()
                    .flat_map(|row| &row.spans)
                    .filter_map(|span| {
                        crate::links::style_link(&span.style).map(|target| {
                            assert_eq!(target.as_ref(), url);
                            span.content.as_ref()
                        })
                    })
                    .collect();
                assert_eq!(linked, url, "all URL characters retain the final target");
            }
        }
    });
}

#[test]
fn an_indented_code_url_target_stays_stable_when_more_code_follows() {
    let full = format!("    https://example.test/?token={}! next", "a".repeat(40));
    let width = 26;
    let expected = message_lines(Role::Assistant, &full, width);
    let mut render = StreamRender::new();
    let mut committed = Vec::new();
    for end in 1..=full.len() {
        committed.extend(render.commit(&full[..end], width));
        assert_eq!(
            committed,
            expected[..committed.len()],
            "at {:?}",
            &full[..end]
        );
    }
    committed.extend(render.finish(&full, width));
    assert_eq!(committed, expected);
}

#[test]
fn a_growing_url_repaints_unchanged_prefix_cells_with_the_new_target() {
    use ratatui::widgets::{Paragraph, Widget};

    // The prefix row's text no longer changes after it wraps. Its hyperlink
    // still must change as more of the target arrives, even on a diff paint.
    let short = format!("https://example.test/?token={}", "a".repeat(40));
    let full = format!("{short}{}", "b".repeat(40));
    let width = 26;
    let paint = |url: &str| {
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, 8));
        let lines = message_lines(Role::Assistant, &format!("`{url}`"), width);
        Paragraph::new(lines).render(buffer.area, &mut buffer);
        buffer
    };
    let previous = paint(&short);
    let next = paint(&full);
    let updates = previous.diff(&next);
    for x in 2..width {
        let old_cell = &previous[(x, 0)];
        let new_cell = &next[(x, 0)];
        assert_eq!(old_cell.symbol(), new_cell.symbol(), "unchanged URL prefix");
        assert_ne!(old_cell.underline_color, new_cell.underline_color);
        assert!(
            updates
                .iter()
                .any(|&(col, row, cell)| col == x && row == 0 && cell == new_cell),
            "carrier-only changes must reach the terminal on the first row"
        );
        let id = crate::links::carrier_id(new_cell.underline_color).expect("link carrier");
        assert_eq!(crate::links::link_url(id).as_deref(), Some(full.as_str()));
    }
}

#[test]
fn table_commits_whole_and_previews_while_forming() {
    // The core behavior (docs/rendering/table-streaming.md): nothing of an open table
    // reaches scrollback (its widths need every row), while the strip
    // previews the ENTIRE forming grid — so `committed ++ preview` equals
    // the batch render of every prefix (the reply is always fully visible,
    // split between scrollback and the strip), and the whole grid commits
    // at the close sized to all rows.
    let full = "here:\n| A | B |\n|---|---|\n| 1 | 2 |\n| 3 | a wider cell |\n| 5 | 6 |\ndone";
    let width = 40;
    let batch: Vec<String> = message_lines(Role::Assistant, full, width)
        .iter()
        .map(plain)
        .collect();
    let mut render = StreamRender::new();
    let mut committed: Vec<String> = Vec::new();
    let mut previewed_forming_grid = false;
    for end in 1..=full.len() {
        if !full.is_char_boundary(end) {
            continue;
        }
        let prefix = &full[..end];
        committed.extend(render.commit(prefix, width).iter().map(plain));
        let preview: Vec<String> = render
            .preview(prefix, width, usize::MAX)
            .iter()
            .map(plain)
            .collect();
        // Scrollback never holds a fragment of the open table.
        if !prefix.contains("done") {
            assert!(
                !committed.iter().any(|r| r.contains('│')),
                "no table row commits before the close: {committed:?}"
            );
        }
        // Mid-table the strip shows the whole forming grid — borders,
        // header, and the rows seen so far (the just-arrived one included).
        if prefix.ends_with("| 3 | a wider cell |") {
            assert!(
                preview.iter().any(|r| r.contains('┌'))
                    && preview.iter().any(|r| r.contains("a wider cell")),
                "the forming grid previews whole: {preview:?}"
            );
            previewed_forming_grid = true;
        }
        // The full-visibility property: while the table is open, scrollback
        // plus the strip reconstruct the batch render of this prefix.
        if ends_in_open_table(prefix) {
            let batch_prefix: Vec<String> = message_lines(Role::Assistant, prefix, width)
                .iter()
                .map(plain)
                .collect();
            let mut visible = committed.clone();
            visible.extend(preview);
            assert_eq!(
                visible, batch_prefix,
                "scrollback + strip show the whole render at {prefix:?}"
            );
        }
    }
    committed.extend(render.finish(full, width).iter().map(plain));
    assert_eq!(committed, batch, "the whole grid commits at the close");
    assert!(previewed_forming_grid);
    // And the close sized the columns to the WIDEST row, not the first.
    assert!(
        committed.iter().any(|r| r.contains("│ a wider cell │")),
        "columns fit the widest row: {committed:?}"
    );
}

#[test]
fn stream_render_withholds_a_table_until_it_closes() {
    // A table is not prefix-stable, so nothing is committed while it is open;
    // `finish` flushes the whole block, matching the batch render exactly.
    let width = 40;
    let open = "| a | b |\n|---|---|\n| 1 | 2 |"; // header + delim + a row, unclosed
    let mut render = StreamRender::new();
    assert!(
        render.commit(open, width).is_empty(),
        "an open table commits nothing to scrollback"
    );
    let flushed = render.finish(open, width);
    assert_eq!(
        flushed,
        message_lines(Role::Assistant, open, width),
        "finish flushes the buffered table, matching the batch render"
    );
}

#[test]
fn streamed_code_never_recolours_a_committed_row() {
    // A code line LONGER than the code width wraps into several rows; the
    // highlighter's one-char lookahead (a call's `(`) must not recolour an
    // already-committed row when it finally streams in. Compare the streamed
    // commits' SPAN COLOURS (not just text) to the final render.
    let full = "```py\nsome_really_long_function_name_here()\n```";
    let width = 22; // content_width 20 → the long name wraps
    let styled = |l: &Line| -> Vec<(String, Option<Color>)> {
        l.spans
            .iter()
            .map(|s| (s.content.to_string(), s.style.fg))
            .collect()
    };
    let expected: Vec<Vec<(String, Option<Color>)>> = message_lines(Role::Assistant, full, width)
        .iter()
        .map(styled)
        .collect();

    // Stream char-by-char so a commit boundary lands mid-identifier.
    let mut render = StreamRender::new();
    let mut got: Vec<Vec<(String, Option<Color>)>> = Vec::new();
    for end in 1..=full.len() {
        if !full.is_char_boundary(end) {
            continue;
        }
        got.extend(render.commit(&full[..end], width).iter().map(styled));
    }
    got.extend(render.finish(full, width).iter().map(styled));

    assert_eq!(got, expected, "a committed code row must never recolour");
}

#[test]
fn incremental_commits_reconstruct_a_fenced_code_reply() {
    // The critical prefix-stability integration test: stream a reply that
    // contains a fenced code block chunk-by-chunk; the committed lines plus
    // the final flush must exactly equal the fully-rendered message, so
    // scrollback never disagrees with a resize/Ctrl+O repaint.
    let full = "Here is code:\n```python\ndef f():\n    return 1\n\n    x = 2\n```\nDone.";
    let width = 24;
    let expected: Vec<String> = message_lines(Role::Assistant, full, width)
        .iter()
        .map(plain)
        .collect();

    let mut render = StreamRender::new();
    let mut got: Vec<String> = Vec::new();
    let mut acc = String::new();
    for chunk in crate::stream::chunks(full) {
        acc.push_str(&chunk);
        got.extend(render.commit(&acc, width).iter().map(plain));
    }
    got.extend(render.finish(&acc, width).iter().map(plain));

    assert_eq!(got, expected, "streamed commits reconstruct the code reply");
}

// --- streaming commit bookkeeping ---

/// Adversarial differential test: for a corpus of tricky replies at several
/// widths, drive [`StreamRender`] over **every character-prefix** and assert
/// that (a) the streamed commits + `finish` reconstruct the batch
/// [`message_lines`] render exactly (text, colour, **and modifiers** —
/// heading levels differ only by bold/italic, so an fg-only comparison is
/// blind to a level flip), (b) no committed row ever changes, and (c)
/// `preview(prefix)` equals the last row of the batch render of that
/// prefix. This is the guard against immutable-scrollback corruption — the
/// incremental renderer must never diverge from the batch one.
#[test]
fn stream_render_matches_batch_render_on_every_prefix() {
    let styled = |l: &Line| -> Vec<(String, Option<Color>, Modifier)> {
        l.spans
            .iter()
            .map(|s| (s.content.to_string(), s.style.fg, s.style.add_modifier))
            .collect()
    };
    let corpus = [
        // Prose that wraps several times.
        "the quick brown fox jumps over the lazy dog and keeps on running along",
        // Prose, a fenced code block, then prose.
        "Intro line here.\n```python\ndef f(x):\n    return x + 1\n```\nOutro line.",
        // A long code line whose call `(` lands past a wrap boundary — the
        // recolour trap (identifier turns blue only when the `(` arrives).
        "```rust\nfn some_really_long_function_name_that_wraps(argument: i32) -> i32 {\n    argument\n}\n```",
        // Python triple-quoted multi-line string (highlight carry across lines).
        "```python\ndoc = \"\"\"first\nsecond line\nthird\"\"\"\nx = f(1)\n```",
        // C block comment carried across lines.
        "```c\nint a; /* open\nstill comment\nclose */ int b;\n```",
        // Rust lifetimes (a `'a` must not open a string) + a char literal.
        "```rust\nimpl<'a> Foo<'a> {\n    let c = 'x';\n}\n```",
        // Tilde fence, indented fence, blank lines inside code.
        "~~~\nplain code\n\nmore\n~~~",
        "   ```\nindented fence body\n   ```",
        // ATX headings interleaved with prose and a bare code block.
        "# Title\nsome text under it\n## Sub heading here that is quite long and wraps\n```\ncode\n```",
        // Reply that is exactly a code block; unterminated fence at the end.
        "```go\npackage main\nfunc main() {}",
        // TAB-indented code (Go): tabs expand to spaces on the render path, so
        // the streamed commits must still match the batch render at every
        // prefix (the expansion is a pure per-line transform, prefix-stable).
        "```go\nfunc main() {\n\tif x {\n\t\tfmt.Println(\"hi\")\n\t}\n}\n```",
        // Consecutive fences (open immediately closed) and empty prose lines.
        "a\n\n```\n```\n\nb",
        // Multi-byte UTF-8: emoji + CJK in prose and inside a string, so the
        // per-prefix char-boundary handling is exercised.
        "greeting 🎮 hello 世界 more text to wrap around\n```python\nprint(\"🎮 世界!\")\n```\ndone 🚀",
        // Indented (4-space) code block: after a blank it renders verbatim
        // plain; the committed rows must stay stable as it streams in.
        "intro line\n\n    def f(x):\n        return x + 1\nback to prose",
        // A long indented-code line that hard-breaks at narrow widths, plus a
        // blank line inside the block (kept as code), then prose ends it.
        "note\n\n    a_really_long_indented_code_line_that_wraps_several_times = 42\n\n    tail\ndone",
        // Thematic breaks (`---` after a blank, and `***`) render as `———`.
        "one\n\n---\n\ntwo",
        "a\n\n***\nb",
        // Indented code followed by a thematic break and more prose.
        "lead\n\n    code_here()\n\n---\n\ntrailer",
        // A deep heading: while the trailing line is a bare `#` run its
        // LEVEL (→ style) is unsettled — another `#` deepens it, a 7th
        // flips it to prose — so at content-width 1 its wrapped rows must
        // be withheld (`markdown::is_partial_heading`), like a fence's.
        "lead\n###### deep heading level six",
        // The 7-hash flip: `#######` is prose, not a heading.
        "a\n####### not a heading",
        // Trailing paragraph break (a model's `…\n\n` before a tool call):
        // the trailing blank rows must be trimmed at every prefix, and a
        // committed row must never regress when they are.
        "building the thing now.\n\n",
        "first paragraph.\n\nsecond paragraph.\n\n",
        // A blank line *inside* a still-open fence at the end is content, not
        // a trailing blank — it must survive (the `!in_code` trim gate).
        "intro\n```\ncode\n\n",
        // --- GFM tables (docs/rendering/markdown.md): a table is buffered whole and
        // committed only when the block closes, so the streamed commits must
        // still match the batch render at every prefix and width (incl. the
        // column shrink at tiny widths). ---
        // A basic table between prose.
        "intro\n\n| Name | Type | Notes |\n|------|------|-------|\n| Alpha | String | Example row |\n| Beta | Number | Another row |\n\nafter",
        // A table the reply ends on (no closing line) — `finish` flushes it.
        "here is data:\n| a | b |\n|:--|--:|\n| 1 | 2 |",
        // Per-column alignment (left/center/right), then prose closes it.
        "| L | C | R |\n| :-- | :-: | --: |\n| x | yy | zzz |\ntail",
        // A pipe-carrying prose line that is NOT a table (no delimiter follows):
        // rendered as plain prose, buffered one line then flushed.
        "use a | b pipe here\nnext line of prose",
        // A candidate header whose delimiter column count mismatches → all prose.
        "| a | b | c |\n|---|---|\nnot a table",
        // A table immediately followed by a code fence (flush on CodeStart).
        "| a | b |\n|---|---|\n| 1 | 2 |\n```\ncode\n```",
        // A single-column table, then prose.
        "| Item |\n|------|\n| one |\n| two |\ndone",
        // A table with long cells that must WRAP into taller rows at the
        // narrow widths (img2): the progressive streamed commits + the final
        // flush must still equal the batch render at every prefix/width, so
        // the row-by-row streaming and the cell wrapping stay prefix-stable.
        "data:\n\n| Name | Email | Role |\n|------|-------|------|\n| John Doe | john.doe@example.com | Developer |\n| Jane Smith | jane@corp.io | Manager |\n\nend",
        // A table whose cells carry inline markdown (`` `code` ``, **bold**):
        // cells are inline-parsed like prose and the column sizes to the
        // rendered width, so the withheld-whole grid's streamed commits must
        // still match batch at every prefix/width (incl. the narrow shrink).
        "files:\n\n| Database | Modified |\n|----------|----------|\n| `core.db` | **Jul 13** |\n| plain.db | today |\n\nend",
        // A table whose cells are long enough that at the narrower sweep widths
        // the grid is too cramped to scan and flips to codex-style key/value
        // RECORDS (docs/rendering/table-streaming.md): the block (a `─` rule before each
        // non-first record) is buffered and rendered whole like the grid, so
        // the streamed commits + the final flush must still equal the batch
        // render at every prefix/width.
        "summary:\n\n| Component | Description of the thing |\n|-----------|--------------------------|\n| Parser | Reads and validates the input tokens |\n| Renderer | Draws styled cells into the terminal |\n\ndone",
        // HARD-WRAPPED rows (the model echoing terminal-wrapped source): the
        // pipe-carrying fragments (`96.4 ms |`, `15.0 ms |`) don't start
        // with `|` and re-join their rows (docs/rendering/table-streaming.md) — the
        // streamed commits + preview must match the batch render at every
        // prefix while the join forms (incl. mid-fragment prefixes, where
        // the pipe hasn't arrived yet and the tail still reads as prose).
        "pings:\n\n| Host | Loss | RTT |\n|------|------|-----|\n| google | 0% | 86.8 /\n96.4 ms |\n| fb | 0% |\n15.0 ms |\n\ndone",
        // --- Inline emphasis (docs/rendering/markdown.md): line-local, so a complete
        // line's styling is final (its frozen rows never restyle) while a
        // trailing line with an open marker is withheld (has_open_inline). The
        // streamed commits must match the batch render at every prefix/width,
        // including the marker-reveal flip and mid-word style changes. ---
        "first line **bold** here\nsecond *italic* line\nthird `code` end",
        // Emphasis closes early, then a long plain tail streams per row.
        "this **bold** part settles then a long plain tail that wraps across several rows here",
        // A bold phrase that itself wraps across rows (narrow widths hard-break it).
        "**wide bold phrase that wraps across multiple rows** then plain tail here",
        // Nested emphasis, a code span, a link and an image across a wrap.
        "nested **bold with _italic_ inside** and a `code span`\nsee [the docs](https://example.com/x) or ![pic](https://img/y.png) inline",
        // Non-emphasis markers stay literal: spaced `*`, snake_case `_`.
        "compute 2 * 3 and read foo_bar_baz then stop\ndone",
        // A strikethrough and inline code together, then a closing paragraph.
        "~~removed~~ and `kept` values differ\n\nsummary paragraph after a blank",
        // --- Lists & blockquotes (docs/rendering/markdown.md): line-local, so frozen
        // rows never restyle; the streamed commits must match batch at every
        // prefix/width, incl. the `-`-vs-partial-thematic-break handoff, the
        // hanging-indent wraps, and list text with inline emphasis. ---
        "- first item\n- second item\n  - nested item\ndone",
        "1. one\n2. two\n10. ten\ntail",
        // Deep nesting: a 4-space third level (and 6-space fourth) is a NESTED
        // item, not indented code — tight lists keep every level's indent.
        "- top\n  - mid\n    - deep\n      - deeper\nend",
        // A LOOSE nested list: the blank line used to hand the 4-space items
        // to the indented-code rule; list-marker lines are exempt from opening
        // an indented block, so they stay (styled) list items at every prefix.
        "- a\n\n    - loose nested\n\n      2. deep ordered\nend",
        // A nested ordered marker forming mid-stream: the prefix `    5` (a
        // bare digit run at 4+ spaces) must be withheld until the `.` settles
        // it — committing it as prose/code would diverge from the final list
        // render (is_partial_list_marker covers deep indents too).
        "quiz\n\n    5. five\n    6. six\nend",
        // The bullet/indented-code cliff: `    -` previews as an empty nested
        // bullet, but the completed `    --…` line is NOT a list item — after
        // a blank it opens an indented code block instead. Every prefix must
        // still match the batch render of that prefix.
        "x\n\n    -- weird\nend",
        "> a quoted line\n> continued quote\n\nafter the quote",
        "- a bullet with **bold** and `code` that wraps over rows\n- next item",
        "intro\n\n- [x] done task\n- [ ] pending task\n\nafter",
        "* star bullet\n+ plus bullet\ndone",
        // --- Codex block layout (docs/rendering/markdown.md *Block layout*): the
        // container stack, each scope's last block and the pending blank all
        // thread line to line, so the separators they emit — before a block,
        // between a multi-row item and its sibling — must commit exactly
        // where the batch render puts them, at every prefix and width. ---
        // Renumbering and AfterMultiline: an item that wraps is set apart.
        "1. an item long enough to wrap at the narrow widths here\n1. next\n1. last\n\nafter",
        // A loose list compacts; a second paragraph stays in its item.
        "- a\n\n  second paragraph of a\n- b\n\n- c\nend",
        // A lazy line continues the item's paragraph, unindented.
        "- item\nlazy line continues\n- next",
        // A quote holds a heading, a list, a blank `>` and a lazy line.
        "> ## Note\n> - one\n> - two\n>\n> body\nlazy\n\nafter",
        // A fence under a nested item (4+ spaces) stays a fence.
        "- a\n  - b\n\n    ```sh\n    ls -la\n    ```\n- c",
        // An under-indented fenced block inside an item is still code.
        "1. Install:\n   ```bash\nnpm install\n   ```\n2. Run",
        // Block spacing: headings, a list after a paragraph, a rule right
        // after a paragraph line, a lazy-then-ended list.
        "## Title\nText\n### Sub\n- a\nPara after list\n---\nMore",
        // Task boxes in ordered lists and quotes.
        "1. [x] done\n2. [ ] todo\n> - [x] quoted task",
        // CommonMark inline: triple runs, a split closer, escapes, entities,
        // an autolink.
        "***bold italic*** and **x *y*** with \\*escaped\\* &amp; <https://e.com/x> &#169; end",
        // Empty items and every marker shape, then a nested list switching type.
        "-\n- \n1.\n+ plus\n2) paren\n- a\n  1. x\n  - y\n- b",
        // A task box's text is paragraph text: `10)` after it is no nested
        // list (a fuzz find — the box once let the marker loop run on).
        "- [x] 10)\n- [ ] # not a heading\nend",
        // A fence strips its own indent from its code lines, at the top
        // level and inside an item.
        "  ```python\n  def f():\n      return 1\n  ```\nafter",
        // A tight item keeps a quote, heading or table against its text; a
        // blank line makes it loose again.
        "- item\n  > quoted\n- next\n  ### Sub\n- table\n  | a | b |\n  |---|---|\n  | 1 | 2 |\n- loose\n\n  > apart",
        // A sub-list, fence or quote indented short of its item's text (past
        // its marker) stays in the item, the fence's code keeping its own
        // indentation; a paragraph line there is a lazy continuation.
        "1. **Step one**\n  - detail a\n  - detail b\n2. Install:\n  ```py\n  def f():\n      return 1\n  ```\n3. Note\n  > careful\n  lazy text\n10. Ten\n   - sub of ten",
        // An open table continues at its indent with pipe-less lines, and a
        // one-column indent is a sibling, keeping the numbering.
        "1. Compare:\n  | A | B |\n  ---|---\n  1 | 2\n 2. Second\n3. Third",
        // Tabs in a line's block prefix count to four-column stops: a
        // tab-nested item, a quoted one, a tab after a marker, and a
        // tab-indented fence whose code keeps its own tabs.
        "- parent\n\t- tab child\n\t\t- deeper\n- next\n> - a\n>\t- b\n\n-\tafter marker\n\t```sh\n\tls\n\t\tindented\n\t```\ndone",
    ];

    for full in corpus {
        // Include pathologically narrow widths (content_width 1–2) where a
        // partial fence marker wraps into ≥2 rows — the invariant must hold
        // there too (`markdown::is_partial_fence`), not just at usable widths.
        for width in [3u16, 4, 5, 10, 16, 24, 40] {
            let expected: Vec<Vec<(String, Option<Color>, Modifier)>> =
                message_lines(Role::Assistant, full, width)
                    .iter()
                    .map(styled)
                    .collect();

            let mut render = StreamRender::new();
            let mut committed: Vec<Vec<(String, Option<Color>, Modifier)>> = Vec::new();
            for end in 1..=full.len() {
                if !full.is_char_boundary(end) {
                    continue;
                }
                let prefix = &full[..end];
                // Real streaming order: `commit` runs on the chunk's arrival,
                // the draw's `preview` after it.
                // (a)/(b) commit rows extend a stable prefix of the final render.
                committed.extend(render.commit(prefix, width).iter().map(styled));
                assert_eq!(
                    committed[..],
                    expected[..committed.len()],
                    "a committed row diverged while streaming {full:?} (w={width})"
                );
                // (c) the preview is a SUFFIX of the batch render of this
                // prefix — its last row outside a table, the whole
                // uncommitted tail (the forming block) while one is open
                // (docs/rendering/table-streaming.md).
                let batch_prefix: Vec<Vec<(String, Option<Color>, Modifier)>> =
                    reply_so_far(prefix, width).iter().map(styled).collect();
                let got_preview: Vec<Vec<(String, Option<Color>, Modifier)>> = render
                    .preview(prefix, width, usize::MAX)
                    .iter()
                    .map(styled)
                    .collect();
                // …allowing the strip's blank padding rows past the batch
                // render's end (`docs/architecture/slow-stream.md`).
                let content = got_preview
                    .iter()
                    .rposition(|row| row.iter().any(|(t, ..)| !t.trim().is_empty()))
                    .map_or(0, |i| i + 1);
                let is_suffix = |got: &[Vec<(String, Option<Color>, Modifier)>]| {
                    got.len() <= batch_prefix.len()
                        && got[..] == batch_prefix[batch_prefix.len() - got.len()..]
                };
                assert!(
                    is_suffix(&got_preview) || is_suffix(&got_preview[..content]),
                    "preview must be a suffix of the batch render at {prefix:?} (w={width}):\n got {got_preview:?}\nwant a tail of {batch_prefix:?}"
                );
                // (d) while a table is open, scrollback + strip together show
                // the WHOLE render — the table streams visibly even though
                // none of it has committed to scrollback yet. The strip's
                // blank padding rows past the block (docs/architecture/slow-stream.md)
                // are not content, so they are not counted.
                if ends_in_open_table(prefix) {
                    assert_eq!(
                        committed.len() + content,
                        batch_prefix.len(),
                        "open table: committed + preview must span the whole render at {prefix:?} (w={width})"
                    );
                }
            }
            committed.extend(render.finish(full, width).iter().map(styled));
            assert_eq!(committed, expected, "reconstruct {full:?} (w={width})");
        }
    }
}

#[test]
fn incremental_commits_reconstruct_the_whole_reply() {
    // Stream a reply word-by-word, committing stable lines as we go, and
    // confirm the committed lines (plus the final flush) exactly equal the
    // fully-rendered message — no gaps, no duplicates, no reordering.
    let full = "the quick brown fox jumps over the lazy dog and then \
                some extra words to force several wrapped lines here";
    let width = 20;
    let expected: Vec<String> = message_lines(Role::Assistant, full, width)
        .iter()
        .map(plain)
        .collect();

    let mut render = StreamRender::new();
    let mut got: Vec<String> = Vec::new();
    let mut acc = String::new();
    for chunk in crate::stream::chunks(full) {
        acc.push_str(&chunk);
        got.extend(render.commit(&acc, width).iter().map(plain));
    }
    got.extend(render.finish(&acc, width).iter().map(plain));

    assert_eq!(got, expected);
}

/// Exhaustively drive [`StreamRender`] over **every prefix** of a reply
/// (char-by-char) and prove two invariants that keep immutable scrollback
/// sound (AGENTS.md invariant 2): a row, once committed, is **never**
/// re-emitted or changed, and committed rows + the final flush reconstruct
/// the whole rendered reply exactly. Runs a prose reply and a fenced-code
/// reply (the highlight-carry case).
#[test]
fn stream_render_is_prefix_stable_over_every_prefix() {
    // Compare full styled rows (text + fg colour of each span), so the scan
    // catches a recolour — e.g. a code identifier turning blue at its call
    // `(` after an earlier wrapped row was committed — not just a text change.
    let styled = |l: &Line| -> Vec<(String, Option<Color>)> {
        l.spans
            .iter()
            .map(|s| (s.content.to_string(), s.style.fg))
            .collect()
    };
    for full in [
        "a short prose reply that wraps a few times across the width here",
        "intro line\n```python\ndef long_function_name_here(x):\n    s = \"\"\"multi\n    line\"\"\"\n    return s\n```\nend",
    ] {
        let width = 18;
        let expected: Vec<Vec<(String, Option<Color>)>> =
            message_lines(Role::Assistant, full, width)
                .iter()
                .map(styled)
                .collect();

        let mut render = StreamRender::new();
        let mut committed: Vec<Vec<(String, Option<Color>)>> = Vec::new();
        for end in 1..full.len() {
            if !full.is_char_boundary(end) {
                continue;
            }
            committed.extend(render.commit(&full[..end], width).iter().map(styled));
            // Everything committed so far must be a stable prefix of the
            // final render — never a row that later changes text or colour.
            assert_eq!(
                committed[..],
                expected[..committed.len()],
                "a committed row changed while streaming {full:?}"
            );
        }
        committed.extend(render.finish(full, width).iter().map(styled));
        assert_eq!(committed, expected, "reconstruct {full:?}");
    }
}

#[test]
fn stream_render_withholds_the_last_line() {
    // "hi there" fits one line → nothing is stable yet.
    let mut render = StreamRender::new();
    assert!(render.commit("hi there", 80).is_empty());
}

#[test]
fn preview_never_shows_a_committed_row_while_streaming() {
    // Regression for the slow-stream duplicate-line bug: a chunk ending in a
    // newline completes a line, which `commit` must not flush to scrollback
    // while the strip still previews it — otherwise the line shows twice (once
    // committed, once previewed) until the next chunk arrives. Drive real
    // streaming order (commit before the draw's preview) over every prefix and
    // assert the preview is never a row already committed.
    let styled = |l: &Line| -> Vec<(String, Option<Color>)> {
        l.spans
            .iter()
            .map(|s| (s.content.to_string(), s.style.fg))
            .collect()
    };
    let width = 24;
    for full in [
        "first line here\nsecond line here\n\nthird paragraph line",
        "- bullet one\n- bullet two\n- bullet three\n",
        "some words that wrap a little here\n\nnext paragraph body\n",
        "## Heading Row\n\nbody text below it\n",
        // A streaming table: its rows commit progressively, so the preview
        // (the last streamed content row) must never duplicate a committed
        // one (docs/rendering/table-streaming.md).
        "here:\n| A | B |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\ndone\n",
    ] {
        let mut render = StreamRender::new();
        let mut committed: Vec<Vec<(String, Option<Color>)>> = Vec::new();
        for end in 1..=full.len() {
            if !full.is_char_boundary(end) {
                continue;
            }
            let prefix = &full[..end];
            committed.extend(render.commit(prefix, width).iter().map(styled));
            for p in render.preview(prefix, width, usize::MAX) {
                let p = styled(&p);
                // A non-blank preview row must not already sit in scrollback.
                if p.iter().any(|(t, _)| !t.trim().is_empty()) {
                    assert!(
                        !committed.contains(&p),
                        "preview {p:?} duplicates a committed row streaming {full:?} at {prefix:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn stream_render_preview_is_the_uncommitted_tail_of_the_render() {
    // The strip preview is the batch render MINUS what scrollback already
    // holds — computed cheaply. It used to be "the last rendered row", chosen
    // independently of the commit frontier, which is what let a withheld
    // multi-row line lose rows off the screen and a closing ``` re-show a
    // committed one (see `preview_and_scrollback_together_show_the_whole_reply`).
    // Checked across a growing code reply, the case where the two disagree.
    let full = "Here:\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```";
    let width = 30;
    let mut render = StreamRender::new();
    let mut committed: Vec<String> = Vec::new();
    for end in 1..=full.len() {
        if !full.is_char_boundary(end) {
            continue;
        }
        let acc = &full[..end];
        committed.extend(render.commit(acc, width).iter().map(plain));
        let got: Vec<String> = render
            .preview(acc, width, usize::MAX)
            .iter()
            .map(plain)
            .collect();

        let mut expected: Vec<String> = reply_so_far(acc, width).iter().map(plain).collect();
        // No trimming here: the batch render already drops a reply-trailing
        // blank run outside a fence, and keeps it inside one — exactly the
        // rule the preview follows. The one allowance is the strip's blank
        // padding, kept so it never shrinks between two tokens
        // (`docs/architecture/slow-stream.md`).
        expected.drain(..committed.len().min(expected.len()));
        assert!(
            matches_up_to_padding(&got, &expected, |s| blank_text(s)),
            "preview mismatch at {acc:?}: {got:?} vs {expected:?}"
        );
    }
    // Advancing the preview never disturbs the commits: the two together still
    // reconstruct the whole reply exactly.
    committed.extend(render.finish(full, width).iter().map(plain));
    assert_eq!(
        committed,
        message_lines(Role::Assistant, full, width)
            .iter()
            .map(plain)
            .collect::<Vec<_>>()
    );
}

#[test]
fn stream_render_rebuilds_on_a_width_change() {
    // A mid-stream width change (resize) must rebuild the cache from scratch
    // — no stale rows, no panic — matching the boundary's `reset` + re-commit.
    let text = "the quick brown fox jumps over the lazy dog";
    let mut render = StreamRender::new();
    let narrow = render.commit(text, 6);
    assert!(!narrow.is_empty(), "a narrow wrap commits several lines");

    // Re-wrapped wider: the cache rebuilds; committed + finish still equals
    // the whole reply rendered at the new width.
    let wide_commit = render.commit(text, 80);
    let wide_finish = render.finish(text, 80);
    let got: Vec<String> = wide_commit
        .iter()
        .chain(wide_finish.iter())
        .map(plain)
        .collect();
    let expected: Vec<String> = message_lines(Role::Assistant, text, 80)
        .iter()
        .map(plain)
        .collect();
    assert_eq!(got, expected, "rebuilt at the new width");
}

#[test]
fn stream_render_trims_a_trailing_paragraph_break() {
    // Streaming "text.\n\n" char-by-char (as a real model emits before a tool
    // call) then finishing must commit no trailing blank rows — otherwise the
    // boundary's single spacer stacks into three (the reported bug).
    let full = "Building it.\n\n";
    let width = 80;
    let mut render = StreamRender::new();
    let mut got: Vec<String> = Vec::new();
    for end in 1..=full.len() {
        if !full.is_char_boundary(end) {
            continue;
        }
        got.extend(render.commit(&full[..end], width).iter().map(plain));
    }
    got.extend(render.finish(full, width).iter().map(plain));
    assert_eq!(
        got,
        vec!["● Building it.".to_string()],
        "no trailing blanks"
    );
}

#[test]
fn repaint_tail_keeps_the_rows_a_line_had_before_its_end_unsettled() {
    // A paragraph is one source line, and one that ends inside a marker or a
    // word that may become a URL is withheld whole. The stream had written
    // its first rows before that came, so a rebuild landing there writes them
    // too: left to the strip, they were gone wherever it had no room.
    let start = "a long prose line that wraps into a good number of rows, and then";
    for end in [" **a bold wo", " `cargo te", " [a li", " see ht"] {
        let text = format!("{start}{end}");
        let mut render = StreamRender::new();
        let mut live: Vec<String> = Vec::new();
        for (at, _) in text.char_indices().chain([(text.len(), ' ')]) {
            live.extend(render.commit(&text[..at], 18).iter().map(plain));
        }
        assert!(live.len() > 2, "{end:?}: {live:?}");
        assert!(
            StreamRender::new().commit(&text, 18).is_empty(),
            "{end:?}: seen for the first time, the line is withheld"
        );
        let mut rebuilt = |width| -> Vec<String> {
            repaint_tail(
                &[],
                Some(&text),
                &mut render,
                width,
                100,
                &PathDisplay::VERBATIM,
                true,
            )
            .iter()
            .map(plain)
            .collect()
        };
        assert_eq!(rebuilt(18), live, "{end:?}");
        assert!(!rebuilt(30).is_empty(), "{end:?}: nor at another width");
        assert_eq!(rebuilt(18), live, "{end:?}: nor on the resize after that");
    }
}

#[test]
fn repaint_tail_carries_the_finished_rows_of_a_still_open_line() {
    // A line with no newline yet has rows that won't change any more, its
    // wrapped ones: they were in scrollback, so the rebuild writes them too
    // and the strip keeps the last.
    let width = 18;
    let text = "a long prose line that wraps into a good number of rows here";
    let mut live = StreamRender::new();
    let committed: Vec<String> = live.commit(text, width).iter().map(plain).collect();
    assert!(
        committed.len() > 1,
        "several wrapped rows are stable: {committed:?}"
    );
    let mut render = StreamRender::new();
    let tail: Vec<String> = repaint_tail(
        &[],
        Some(text),
        &mut render,
        width,
        100,
        &PathDisplay::VERBATIM,
        true,
    )
    .iter()
    .map(plain)
    .collect();
    assert_eq!(tail, committed);
    assert_eq!(
        render.preview(text, width, 8),
        live.preview(text, width, 8),
        "beside the strip a live frame shows"
    );
}

/// Whether `prefix` ends inside an OPEN GFM table — its last non-blank source
/// line is still a table row/delimiter/header, so no non-table line has
/// closed the block — and the block actually opened: the trailing run of
/// table rows must START with a header candidate (a leading `|`,
/// `markdown::is_table_header_candidate`), since a pipe-carrying prose line
/// alone never opens a table any more (the streaming-stability grammar).
/// Used by the differential test to skip the preview equality check exactly
/// where the streaming preview intentionally shows the last content row
/// rather than the batch's flushed bottom border.
fn ends_in_open_table(prefix: &str) -> bool {
    let lines: Vec<&str> = prefix
        .split('\n')
        .filter(|l| !l.trim().is_empty())
        .collect();
    let run_start = lines
        .iter()
        .rposition(|l| !markdown::is_table_row(l))
        .map_or(0, |i| i + 1);
    run_start < lines.len() && markdown::is_table_header_candidate(lines[run_start])
}

/// Drop trailing all-whitespace rows, so a comparison between the screen
/// (scrollback + strip) and the batch render is not thrown by the paragraph
/// break either side may still be holding back.
fn trim_trailing_blank_rows(rows: &mut Vec<String>) {
    while rows.last().is_some_and(|r| r.trim().is_empty()) {
        rows.pop();
    }
}

/// Every reply the differential invariant below is driven over. Each one ends
/// its trailing source line in a state [`StreamRender::commit`] withholds —
/// an open fence, an unclosed inline marker, a forming table — which is
/// exactly where scrollback and the strip can disagree.
const SPLIT_CORPUS: &[(&str, &str)] = &[
    (
        "prose",
        "the quick brown fox jumps over the lazy dog repeatedly today ok",
    ),
    (
        "paragraphs",
        "first paragraph here that wraps a bit\n\nsecond paragraph follows along",
    ),
    (
        "bold",
        "some **bold text here** and more prose following along after it",
    ),
    (
        "code span",
        "you can call the `calculate_the_thing` helper to do that now",
    ),
    (
        "link",
        "please read [the official documentation](https://example.com/docs) first",
    ),
    (
        "heading",
        "## A rather long heading that wraps across several rows\nbody",
    ),
    (
        "list",
        "- first item here\n- second item that wraps a little\n- third",
    ),
    (
        "fence",
        "text\n```python\ndef calculate(a, b):\n    return a + b\n```\nafter",
    ),
    (
        "long code line",
        "```rust\nfn very_long_function_name_with_a_really_long_signature(input: &str) -> String {\n    todo!()\n}\n```",
    ),
    (
        "table",
        "intro\n\n| col | val |\n|-----|-----|\n| x | y |\n\noutro",
    ),
    ("rule", "para one here\n\n---\n\npara two here"),
    ("quote", "> quoted line one here\n> quoted line two\nnormal"),
    ("cjk", "中文测试内容这是一个很长的句子用来测试换行行为"),
    (
        "emoji",
        "hello 👋 world 🌍 test 🎉 of emoji wrapping here now",
    ),
];

#[test]
fn preview_and_scrollback_together_show_the_whole_reply() {
    // The invariant `table_commits_whole_and_previews_while_forming` states
    // for a forming table, generalised to EVERY reply: at every instant the
    // committed rows plus the strip's preview are exactly the batch render of
    // the reply so far — nothing on screen twice, nothing missing.
    //
    // Both halves were reachable before this held. `commit` withholds by
    // SOURCE LINE (a whole fenced code line, a line with an open `**`/`[`),
    // while `preview` picked a single ROW on its own: a withheld line wrapping
    // to N rows showed only its last (N-1 rows of the reply simply absent from
    // the screen until the line settled), and a withheld line rendering to NO
    // rows — a closing ``` — fell back to the last frozen row, which was
    // already in scrollback (the last code line of every fenced block drawn
    // twice at the moment the block closed).
    for (name, full) in SPLIT_CORPUS {
        for width in [20u16, 40, 80] {
            let mut render = StreamRender::new();
            let mut committed: Vec<String> = Vec::new();
            for end in 1..=full.len() {
                if !full.is_char_boundary(end) {
                    continue;
                }
                let prefix = &full[..end];
                committed.extend(render.commit(prefix, width).iter().map(plain));
                let preview: Vec<String> = render
                    .preview(prefix, width, usize::MAX)
                    .iter()
                    .map(plain)
                    .collect();

                let mut want: Vec<String> = reply_so_far(prefix, width).iter().map(plain).collect();
                trim_trailing_blank_rows(&mut want);
                let mut have = committed.clone();
                have.extend(preview.iter().cloned());
                trim_trailing_blank_rows(&mut have);

                assert_eq!(
                    have, want,
                    "[{name}] width {width}: screen != reply after {prefix:?}\n\
                     committed: {committed:?}\npreview: {preview:?}"
                );
            }
        }
    }
}

#[test]
fn a_wrapped_code_line_previews_every_row_not_just_its_last() {
    // A long code line inside a fence is withheld from scrollback whole (its
    // colour isn't final until the line ends), so the strip is the ONLY place
    // its rows can appear. Previewing just the last one hid the rest until the
    // line settled — 28 rows of a wide `vec![…]` literal missing from screen
    // at width 40, then landing at once.
    let full =
        "```rust\nfn very_long_function_name_with_a_really_long_signature(x: &str) -> String {";
    let width = 40;
    let mut render = StreamRender::new();
    let committed = render.commit(full, width);
    assert!(
        committed.is_empty(),
        "the open code line is withheld from scrollback: {committed:?}"
    );
    let preview: Vec<String> = render
        .preview(full, width, usize::MAX)
        .iter()
        .map(plain)
        .collect();
    assert!(
        preview.len() > 1,
        "every wrapped row of the withheld line previews, not just its last: {preview:?}"
    );
    assert_eq!(
        preview,
        message_lines(Role::Assistant, full, width)
            .iter()
            .map(plain)
            .collect::<Vec<_>>(),
        "the strip shows the whole reply while nothing has committed"
    );
}

#[test]
fn a_closing_fence_never_previews_an_already_committed_row() {
    // The mirror case: the trailing line is a closing ``` , which renders to
    // NO rows. The old fallback reached back to the last frozen row — already
    // in scrollback — so the block's last code line was drawn twice, once
    // committed and once in the strip, on every fenced code block.
    let full = "```py\nx = 1\n```";
    let width = 40;
    let mut render = StreamRender::new();
    let committed: Vec<String> = render.commit(full, width).iter().map(plain).collect();
    assert_eq!(committed, vec!["● x = 1".to_string()]);
    let preview: Vec<String> = render
        .preview(full, width, usize::MAX)
        .iter()
        .map(plain)
        .collect();
    assert!(
        preview.iter().all(|row| row.trim().is_empty()),
        "nothing is left uncommitted, so the strip previews no content: {preview:?}"
    );
}

#[test]
fn the_strip_never_shrinks_between_two_tokens_without_a_commit() {
    // The region is content-anchored, so rows leaving the strip must be rows
    // that moved to scrollback — otherwise the box hops UP and drops back a
    // token later, a bounce a slow model makes visible (`docs/architecture/slow-stream.md`).
    // Two shapes did exactly that, both at a code fence streamed one
    // backtick at a time: the closing ``` left nothing to preview (the slot
    // and its gap vanished — two rows), and the opening ``` after a paragraph
    // break rendered no row where `` `` `` had rendered one (one row). Drive
    // the boundary's rhythm — commit, then preview, per character — and hold
    // that the preview never loses more rows than that step committed.
    // The table is the third shape: at a narrow width its header, wrapped
    // as prose while the delimiter streams, collapses into a shorter grid
    // when the delimiter confirms, and the grid into key/value records when
    // the first row arrives.
    for full in [
        "Intro line.\n\n```py\nx = 1\n```\n\n```rs\nlet y = 2;\n```\n\nOutro.",
        "## A table\n\n| Element | Rendered as | Streams as |\n|---------|-------------|------------|\n| Heading | bold text | one line |\n| Fence | code | held whole |\n\ndone",
    ] {
        for width in [20u16, 40, 80] {
            let mut render = StreamRender::new();
            let mut prev_rows = 0usize;
            for end in 1..=full.len() {
                let prefix = &full[..end];
                let committed_now = render.commit(prefix, width).len();
                let rows = render.preview(prefix, width, usize::MAX).len();
                assert!(
                    rows + committed_now >= prev_rows,
                    "w={width}: the strip shrank from {prev_rows} to {rows} rows with \
                     {committed_now} row(s) committing at {prefix:?} — the box would hop up"
                );
                prev_rows = rows;
            }
        }
    }
}

#[test]
fn a_fence_line_previews_one_blank_placeholder_row() {
    // The two fence states behind the bounce, pinned by shape. A closing ```
    // that committed every code row previews one blank row — the row the
    // next line will land on — instead of nothing; an opening ``` after a
    // paragraph break keeps the one row the strip had, since no backtick of
    // it was ever drawn as prose and claimed another.
    // Streamed by prefix in the boundary's rhythm — a commit, then the
    // frame's preview, per piece (a one-shot commit of the whole text
    // withholds the last code row for the preview instead, since it never
    // saw the fence open; and the floor the padding rests on is the height
    // of the *previous* preview, so the strip has to be drawn between the
    // pieces here as it is between tokens).
    let width = 40;
    let stream = |render: &mut StreamRender, text: &str| {
        let mut rows = Vec::new();
        for end in 1..=text.len() {
            let _ = render.commit(&text[..end], width);
            rows = render.preview(&text[..end], width, usize::MAX);
        }
        rows.iter().map(plain).collect::<Vec<_>>()
    };
    let mut render = StreamRender::new();
    let closed = stream(&mut render, "```py\nx = 1\n```\n");
    assert_eq!(
        closed,
        vec!["  ".to_string()],
        "the closing fence: one blank row"
    );
    let mut render = StreamRender::new();
    let opener = stream(&mut render, "Intro.\n\n```");
    assert_eq!(
        opener,
        vec!["  ".to_string()],
        "the opener after a paragraph break: the row the strip already had"
    );
    // …and the placeholder is geometry, not content: the next line takes
    // its place rather than stacking under it.
    let mut render = StreamRender::new();
    let next = stream(&mut render, "```py\nx = 1\n```\nnext");
    assert_eq!(next, vec!["  next".to_string()]);
    // The bullet-home case is untouched: a reply that has committed nothing
    // yet previews its bullet, never a bare blank.
    let mut render = StreamRender::new();
    let first = stream(&mut render, "```py");
    assert_eq!(first, vec!["● ".to_string()]);
}

/// Stream `reply` in the boundary's rhythm — a commit, then the frame's
/// preview, per character — and return the first strip that ends on a blank
/// padding row (`docs/architecture/slow-stream.md`), with the prefix that drew it.
fn first_padded_strip(reply: &str, width: u16) -> Option<(String, Vec<String>)> {
    let mut render = StreamRender::new();
    for end in (1..=reply.len()).filter(|&end| reply.is_char_boundary(end)) {
        let prefix = &reply[..end];
        let _ = render.commit(prefix, width);
        let strip = render.preview(prefix, width, usize::MAX);
        if strip.last().is_some_and(crate::ui::assistant::row_is_blank) {
            return Some((prefix.to_string(), strip.iter().map(plain).collect()));
        }
    }
    None
}

#[test]
fn a_forming_table_of_labelled_links_never_pads_the_strip() {
    // The reported bug (`docs/rendering/links.md` *A link still forming*):
    // where the terminal opens hyperlinks a `[See FAQs](https://…)` cell
    // shows its label alone, but while its target streamed the strip drew
    // the raw `[See FAQs](https://example.com/…` — a hundred columns the
    // finished cell never takes. The forming grid re-fit around it and its
    // rows wrapped taller; when the `)` landed the grid snapped back to its
    // compact width, and the strip's no-shrink floor held the tall height:
    // a band of blank rows between the table and the status line until the
    // block closed. Both widths fit the finished grid on one row a record.
    let reply = "| Title | Description | Link |\n|---|---|---|\n\
        | Example resource | A detailed reference page | [View](https://example.com/resources/a-very-long-and-descriptive-example-link/with-multiple-sections) |\n\
        | Getting started | An introductory guide for new users | [Read](https://example.com/guides/getting-started/an-introductory-guide-for-new-users-with-steps) |\n\
        | Frequently asked questions | Answers to common questions | [See FAQs](https://example.com/support/frequently-asked-questions/answers-to-the-most-common-ones) |\n\
        | Community guidelines | Rules for respectful participation | [Read guidelines](https://example.com/community/guidelines/rules-and-expectations-for-participation) |\n\
        \nThat is the list.";
    crate::links::with_target_display(crate::links::TargetDisplay::Hidden, || {
        for width in [100u16, 135] {
            assert_eq!(first_padded_strip(reply, width), None, "w={width}");
        }
    });
}

#[test]
fn a_forming_table_of_links_keeps_one_blank_row_above_the_status() {
    // The reported screen, held on the live region the app draws: the
    // forming grid, one blank row, then the status line, on every chunk —
    // as a long target streams into a link's cell and when its `)` lands,
    // in both display modes. The grid used to shrink there, and the floor
    // kept the rows it gave back between the grid and the status line.
    let width = 135;
    let url = format!("https://example.com/{}", "long-section/".repeat(40));
    for display in [
        crate::links::TargetDisplay::Hidden,
        crate::links::TargetDisplay::Shown,
    ] {
        crate::links::with_target_display(display, || {
            let mut render = StreamRender::new();
            let mut app = App::new();
            app.begin_stream();
            for chunk in [
                "| Title | Description | Link |\n|---|---|---|\n",
                "| Example resource | A detailed reference page | [View](",
                &url,
                ") |\n| Getting started",
            ] {
                app.push_chunk(chunk);
                let text = app.streaming_text().unwrap();
                assert!(render.commit(text, width).is_empty());
                let preview = render.preview(text, width, stream_preview_max_rows(&app, width, 36));
                app.set_stream_preview_rows(u16::try_from(preview.len()).unwrap());
                let strip = crate::ui::live::strip_lines(
                    &app,
                    width,
                    Some(&preview),
                    preview_rows(&app, width),
                );
                let rows: Vec<String> = strip.iter().map(plain).collect();
                let screen = rows.join("\n");
                let bottom = rows
                    .iter()
                    .position(|row| row.contains('└'))
                    .unwrap_or_else(|| panic!("{display:?}, {chunk:?}: no grid\n{screen}"));
                let status = rows
                    .iter()
                    .position(|row| row.contains(crate::ui::theme::STATUS_INTERRUPT_HINT))
                    .unwrap_or_else(|| panic!("{display:?}, {chunk:?}: no status\n{screen}"));
                assert_eq!(status - bottom, 2, "{display:?}, {chunk:?}\n{screen}");
                assert!(rows[bottom + 1].trim().is_empty(), "{screen}");
            }
            let text = app.streaming_text().unwrap();
            let committed = render.finish(text, width);
            assert!(links_to(&committed, &url), "{display:?}");
            assert_eq!(committed, message_lines(Role::Assistant, text, width));
        });
    }
}

#[test]
fn a_labelled_link_still_forming_never_pads_the_strip() {
    // The same shape in prose: the raw `[installation guide](https://…`
    // wrapped across rows the finished link never needs, and the floor kept
    // them as blank rows once the `)` landed — under the label alone, and
    // under `label (url)`, whose target breaks at other places than the raw
    // source's. Not at 30 columns: there `Read the [installation guide]`
    // takes two rows and the label alone one, so the two brackets the `(`
    // drops cost a row the next words fill — the residual that page names.
    let reply = "Read the [installation guide](https://example.com/docs/getting-started/installation/linux/from-source-with-cargo) before you start.\n\nThen run it.";
    for display in [
        crate::links::TargetDisplay::Hidden,
        crate::links::TargetDisplay::Shown,
    ] {
        crate::links::with_target_display(display, || {
            for width in [40u16, 60, 80] {
                assert_eq!(
                    first_padded_strip(reply, width),
                    None,
                    "{display:?}, w={width}"
                );
            }
        });
    }
}

/// Every character of `rows` beside the colour and modifiers it wears.
fn dressed(rows: &[Line<'_>]) -> Vec<(char, Option<Color>, Modifier)> {
    rows.iter()
        .flat_map(|line| &line.spans)
        .flat_map(|span| {
            span.content
                .chars()
                .map(|c| (c, span.style.fg, span.style.add_modifier))
        })
        .collect()
}

#[test]
fn a_growing_line_only_ever_gains_text_as_its_markers_close() {
    // `docs/rendering/markdown.md` *A marker still open*. A model's short
    // updates between tool calls are full of code spans and bold, and the
    // strip used to draw the line still streaming from its raw source: a
    // `` `cargo te `` showed its backtick in the reply's own colour, then
    // the closer landed and the word jumped a column left and changed
    // colour, on every span of every update. The line now reads as it will
    // once its markers close, so each character arrives where it stays and
    // in the dress it keeps.
    for reply in [
        "Run `cargo test --lib` and read **the first failure** before *anything* else.",
        "**Updated** the `StreamRender` preview, ~~not~~ the `commit` path.",
        "***Both*** open the line, and `code` ends *it*",
        "`cargo fmt` first",
        "- **Fixed:** `src/ui/live.rs` pads *below* the preview",
        "1. Read `a.rs`, then ***both*** of the _others_",
        "> **Note:** the `footer` never moves",
        "## Fixing `live_height` for **short** screens",
        "``a `tick` inside`` a **`bold code`** span (**nested**)",
        "\u{8fd9}\u{662f}**\u{91cd}\u{70b9}**\u{5185}\u{5bb9}\u{ff0c}\u{8bf7}\u{770b} `main.rs`\u{3002}",
    ] {
        let whole = dressed(&message_lines(Role::Assistant, reply, 200));
        let mut render = StreamRender::new();
        for end in (1..=reply.len()).filter(|&end| reply.is_char_boundary(end)) {
            let prefix = &reply[..end];
            assert!(render.commit(prefix, 200).is_empty());
            let strip = dressed(&render.preview(prefix, 200, usize::MAX));
            // A heading's level and a numbered item are known a character
            // later: the same text in the same place, in another dress.
            if prefix.bytes().all(|b| b == b'#' || b.is_ascii_digit()) {
                continue;
            }
            assert!(
                whole.starts_with(&strip),
                "{prefix:?} shows {:?}\nof {:?}",
                strip.iter().map(|(c, ..)| c).collect::<String>(),
                whole.iter().map(|(c, ..)| c).collect::<String>(),
            );
        }
    }
}

#[test]
fn a_forming_table_never_shows_a_cell_s_raw_markers() {
    // The same in the one cell no `|` has closed yet, whose raw markers a
    // grid would have fit its column to.
    let reply = "| File | What |\n|---|---|\n| `live.rs` | **pads** the *preview* |\n\
        | `strip.rs` | ~~drops~~ keeps `rows` |\n\nDone.";
    for width in [24u16, 40, 100] {
        let mut render = StreamRender::new();
        for end in (1..=reply.len()).filter(|&end| reply.is_char_boundary(end)) {
            let prefix = &reply[..end];
            let mut screen = render.commit(prefix, width);
            screen.extend(render.preview(prefix, width, usize::MAX));
            let screen: Vec<String> = screen.iter().map(plain).collect();
            assert!(
                !screen.iter().any(|row| row.contains(['*', '`', '~'])),
                "w={width} {prefix:?}\n{}",
                screen.join("\n")
            );
        }
        // At 24 columns the grid itself re-fits as its cells grow, into
        // records and back, whatever they hold.
        if width > 24 {
            assert_eq!(first_padded_strip(reply, width), None, "w={width}");
        }
    }
}

#[test]
fn a_fence_s_own_marker_never_shows() {
    // A ``` opens or closes a block and shows as nothing. Streamed a
    // character at a time its first two backticks used to be drawn, as
    // prose before a block and as a line of code at its end, and vanished
    // when the third arrived.
    let reply = "Intro.\n\n```py\nx = 1\n```\n\n1. Then:\n   ~~~~\n   y = 2\n   ~~~~\nDone.";
    let mut render = StreamRender::new();
    for end in 1..=reply.len() {
        let prefix = &reply[..end];
        let mut screen = render.commit(prefix, 80);
        screen.extend(render.preview(prefix, 80, usize::MAX));
        assert!(
            !screen.iter().any(|row| plain(row).contains(['`', '~'])),
            "{prefix:?} shows {:?}",
            screen.iter().map(plain).collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_backtick_that_starts_a_line_of_code_shows_with_the_next_character() {
    // Inside a block the same run may be code: a template literal's. The
    // row it will take is already the strip's.
    let mut render = StreamRender::new();
    let mut strip = |text: &str| {
        let _ = render.commit(text, 80);
        let rows = render.preview(text, 80, usize::MAX);
        rows.iter().map(plain).collect::<Vec<_>>()
    };
    assert_eq!(strip("```js\nlet a =\n`"), ["  "]);
    assert_eq!(strip("```js\nlet a =\n`h"), ["  `h"]);
}

#[test]
fn a_task_box_takes_the_bullet_s_place_and_moves_nothing() {
    // `- [x] ` used to be spelled out behind the item's bullet, then fold
    // into one glyph and pull the row back three columns.
    for reply in [
        "- [x] **Done** with `it`",
        "2. > 3. [ ] later",
        "* [X] done",
    ] {
        let whole = plain(&message_lines(Role::Assistant, reply, 80)[0]);
        let boxed = whole
            .chars()
            .position(|c| "\u{2610}\u{2611}".contains(c))
            .unwrap();
        let mut render = StreamRender::new();
        for end in 1..=reply.len() {
            let prefix = &reply[..end];
            let _ = render.commit(prefix, 80);
            let strip = plain(&render.preview(prefix, 80, usize::MAX)[0]);
            assert!(!strip.contains(['[', ']']), "{prefix:?} shows {strip:?}");
            for (i, (c, whole)) in strip.chars().zip(whole.chars()).enumerate() {
                assert!(
                    c == whole || i == boxed || (whole == ' ' && i < boxed),
                    "{prefix:?} shows {strip:?} of {whole:?}"
                );
            }
        }
    }
    // A bracket that is no box shows as soon as that is known.
    let mut render = StreamRender::new();
    assert_eq!(
        plain(&render.preview("- [the docs", 80, usize::MAX)[0]),
        "\u{25cf} \u{2022} [the docs"
    );
}

#[test]
fn a_marker_that_never_closes_is_the_text_it_is_once_its_line_ends() {
    // Only the line still streaming is read ahead: CommonMark leaves an
    // unclosed marker literal, and so do the strip and scrollback as soon as
    // the line has ended.
    for (line, shown) in [
        ("Pass *args to it", "Pass *args to it"),
        ("An odd ` tick", "An odd ` tick"),
        ("A **bold start", "A **bold start"),
    ] {
        let ended = format!("{line}\nnext");
        let mut render = StreamRender::new();
        let mut screen: Vec<String> = render.commit(&ended, 80).iter().map(plain).collect();
        screen.extend(render.preview(&ended, 80, usize::MAX).iter().map(plain));
        assert_eq!(screen, [format!("\u{25cf} {shown}"), "  next".to_string()]);
        let mut render = StreamRender::new();
        let finished: Vec<String> = render.finish(line, 80).iter().map(plain).collect();
        assert_eq!(finished, [format!("\u{25cf} {shown}")]);
    }
}

#[test]
fn a_hidden_preview_respects_a_zero_row_budget_and_resumes_at_the_frontier() {
    let mut render = StreamRender::new();
    let text = "First line\nSecond line";
    let committed = render.commit(text, 40);
    assert_eq!(committed.len(), 1);
    assert!(render.preview(text, 40, 0).is_empty());
    let visible = render.preview(text, 40, 1);
    assert_eq!(visible.len(), 1);
    assert_eq!(plain(&visible[0]).trim(), "Second line");
    assert_eq!(render.finish(text, 40), visible);
}

#[test]
fn a_tall_uncommitted_tail_tail_follows_the_row_cap() {
    // `max_rows` used to bound only the forming-table preview, the one case
    // that could outgrow the strip. Now any withheld source line can — a very
    // long code line at a narrow width, or the whole partial reply right after
    // a purge rebuild resets the frontier (`repaint_conversation`). The cap
    // must bound those too, or `preview_rows` would reserve more rows than the
    // terminal has and push the box off screen; `ui::stream_preview_max_rows`
    // is what the boundary passes.
    let full = format!("```py\nx = [{}]", "1234567890, ".repeat(60));
    let width = 30;
    let mut render = StreamRender::new();
    let committed = render.commit(&full, width);
    assert!(committed.is_empty(), "the open code line is withheld whole");
    let uncapped = render.preview(&full, width, usize::MAX);
    assert!(
        uncapped.len() > 6,
        "the withheld line really does wrap tall: {}",
        uncapped.len()
    );
    let capped: Vec<String> = render.preview(&full, width, 6).iter().map(plain).collect();
    assert_eq!(capped.len(), 6, "the cap bounds the strip");
    assert_eq!(
        capped,
        uncapped
            .iter()
            .skip(uncapped.len() - 6)
            .map(plain)
            .collect::<Vec<_>>(),
        "it tail-follows — the NEWEST rows survive, the top scrolls out"
    );
}

#[test]
fn a_long_streaming_reply_keeps_its_rows_compact() {
    // Every complete line's rows stay cached until the reply ends, so a long
    // code reply held each of them as an owned `Line` — a `String` and a
    // `Style` per highlighted token, ten times the text (docs/performance/memory.md).
    let mut text = String::from("Here is the module.\n\n```rust\n");
    for i in 0..1_500 {
        text.push_str(&format!(
            "    let value_{i} = table.get({i}).copied().unwrap_or_default() + offset; // step {i}\n"
        ));
    }
    text.push_str("```\n\nThat is all.\n");
    let mut render = StreamRender::new();
    let mut streamed = 0;
    while streamed < text.len() {
        streamed = (streamed + 97).min(text.len());
        while !text.is_char_boundary(streamed) {
            streamed += 1;
        }
        let _ = render.commit(&text[..streamed], 100);
    }
    let held = render.retained_bytes();
    eprintln!("a {}-byte reply holds {held} bytes of rows", text.len());
    assert!(
        held < 3 * text.len(),
        "a {}-byte reply holds {held} bytes of rows mid-stream",
        text.len()
    );
}
