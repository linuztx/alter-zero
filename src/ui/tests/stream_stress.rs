//! Stress tests for the **live-streaming render pipeline** — the surface a
//! real model's streamed reply exercises: hostile content (control characters,
//! CRLF line endings, ANSI escapes, zero-width/BiDi codepoints, emoji/CJK,
//! pathological markdown fragments), every chunk boundary, and volume.
//!
//! The differential harness mirrors `stream_render.rs`'s corpus test — the
//! committed rows must extend a stable prefix of the batch render at every
//! character prefix, and scrollback plus the strip must together show the
//! whole reply (`committed ++ preview == assistant_lines(prefix)`, the
//! one-frontier contract) — but over *generated* fragment soup, so
//! combinations no hand-written corpus thought of are still machine-checked.
//! See `docs/rendering/markdown.md` and AGENTS.md invariant 2.

use super::*;
use crate::ui::live::preview_lines;

/// xorshift64* — a deterministic, dependency-free PRNG so every failure
/// reproduces from the printed seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Fragments a hostile stream could interleave: unclosed markers, fence and
/// table shards, control characters, ANSI colour escapes, zero-width and BiDi
/// codepoints, wide glyphs, and plain prose to glue them together.
const FRAGMENTS: &[&str] = &[
    "plain words here",
    "wrapping prose that runs long enough to cross a narrow width",
    "**bold",
    "**closed bold**",
    "*ital",
    "`tick",
    "`span`",
    "``double `nested` span``",
    "~~strike",
    "[link](http://e/x)",
    "[open link](http://e/",
    "![img](u)",
    "| a | b |",
    "|---|---|",
    "| cell | 🎮 wide |",
    "|:-:|--:|",
    "```rust",
    "```",
    "~~~",
    "fn call(",
    "let s = \"unterminated",
    "# Heading",
    "####",
    "####### seven",
    "- item",
    "1. numbered",
    "12345",
    "> quote",
    "---",
    "***",
    "___",
    "-",
    "--",
    "    indented code",
    "\t tab lead",
    "🎮🚀",
    "❤️ vs16",
    "👨\u{200D}👩\u{200D}👧\u{200D}👦 family",
    "世界你好",
    "ｶ\u{FF9E} dakuten",
    "e\u{301} combining",
    "مرحبا שלום",
    "\u{200B}zero\u{200B}width",
    "\u{202E}rlo\u{202C}",
    "\x1b[31mansi red\x1b[0m",
    "bell\x07 char",
    "nul\0 char",
    "carriage\rreturn",
    "supercalifragilisticexpialidocious_a_very_long_single_word_that_hard_breaks",
    "http://example.com/a/very/long/url/that/wraps/across/rows?with=query&and=more",
    "a | b pipe prose",
    "\\| escaped pipe",
    // --- classes the first corpus never generated ---
    "===",            // setext underline (ambiguous with prose)
    "Title text",     // its setext partner
    "\\*not bold\\*", // escaped emphasis stays literal
    "<http://e.com>", // angle autolink
    "[ref][label]",   // reference-style link (no inline target)
    "> > nested quote",
    ">", // bare quote marker
    "\t\tdeep tab indent",
    "999999999. huge ordinal",
    "~~~js",              // tilde fence with an info string
    "``` `tick` in info", // backtick in a backtick info string: NOT a fence
    "| `a|b` | c |",      // a pipe inside a code span in a cell
    "aaa\u{1F3AE}aaa",    // wide glyph mid-word (wrap-boundary straddle)
    "a\u{301}\u{302}\u{303} stacked marks",
    "   ",            // whitespace-only line
    "\t",             // tab-only line
    "[a [b] c](u)",   // nested brackets in link text
    "[![alt](i)](u)", // image inside a link
    "<div>html block</div>",
    "snake_case_word_here",
    "**bold**.", // emphasis closed against punctuation
    "1) paren ordinal",
    "        - eight space bullet",
    "||||",            // pipes only
    "|---|",           // a bare delimiter row with no header
    "text\u{200D}zwj", // a lone ZWJ
    // --- the codex block layout's containers and the CommonMark inline forms ---
    "- [ ] task",
    "- [x]",
    "1. [x] done",
    "> - quoted item",
    "  - two-space child",
    "   1. three-space ordered",
    "      deep continuation",
    "  lazy continuation",
    "+",
    "1.",
    "10)",
    "- - -",
    "## closed ##",
    "***both***",
    "**x *y***",
    "\\",
    "&amp;",
    "&#x2014;",
    "&nbs",
    "<me@e.co>",
    "<http://unclosed",
    // --- blocks indented short of an item's text, and indented fences ---
    "  ```py",
    "  ```",
    "      indented code line",
    "  > short quote",
    "  ### short heading",
    "  | x | y |",
    " - one-space child",
    " 2. one-space ordered",
    "  ---|---",
    "  1 | 2",
    "\t- tab child",
    ">\t- tab in a quote",
    "-\ttab after a marker",
    "\t```",
    "\t| t | u |",
];

/// Joiners between fragments — the newline shapes decide block boundaries.
const JOINERS: &[&str] = &[" ", "\n", "\n\n", "", "\r\n", "\n\n\n"];

/// One generated hostile document.
fn hostile_doc(rng: &mut Rng) -> String {
    let parts = 4 + rng.below(10);
    let mut doc = String::new();
    for i in 0..parts {
        if i > 0 {
            doc.push_str(JOINERS[rng.below(JOINERS.len())]);
        }
        doc.push_str(FRAGMENTS[rng.below(FRAGMENTS.len())]);
    }
    doc
}

/// One rendered row, compared by **everything the terminal would show**: the
/// text, both colours, the modifiers — and `underline_color`, which is not
/// decoration here but the **OSC 8 link carrier** (`ui::inline` stamps the
/// interned id there and `term::draw_cells` brackets the marked run —
/// `docs/rendering/links.md`). A comparator blind to it would let a batch-vs-streaming
/// divergence in link interning pass unseen: the words would match while one
/// render linked them and the other did not.
type Row = (
    String,
    Option<Color>,
    Modifier,
    Option<Color>,
    Option<Color>,
);

/// Whether a styled row is visually blank — every span whitespace.
fn blank_row(row: &[Row]) -> bool {
    row.iter().all(|(t, ..)| t.trim().is_empty())
}

fn styled(l: &Line) -> Vec<Row> {
    l.spans
        .iter()
        .map(|s| {
            (
                s.content.to_string(),
                s.style.fg,
                s.style.add_modifier,
                s.style.bg,
                s.style.underline_color,
            )
        })
        .collect()
}

/// Drive [`StreamRender`] over **every char prefix** of `full` at `width`,
/// asserting the three streaming invariants against the batch render:
/// committed rows extend a stable prefix of the final render, **scrollback
/// and the strip together are the reply so far** (`committed ++ preview ==
/// assistant_lines(prefix)` — the shared-frontier contract, strictly stronger
/// than "the preview is a suffix", which a lone last row satisfies while rows
/// above it are on screen nowhere), and commits + `finish` reconstruct the
/// whole reply. Panics name the seed/doc so failures repro.
fn assert_stream_matches_batch(full: &str, width: u16, ctx: &str) {
    crate::links::with_test_interner(|| {
        let expected: Vec<Vec<Row>> = message_lines(Role::Assistant, full, width)
            .iter()
            .map(styled)
            .collect();
        let mut render = StreamRender::new();
        let mut committed: Vec<Vec<Row>> = Vec::new();
        let mut prev_preview_rows = 0usize;
        for end in 1..=full.len() {
            if !full.is_char_boundary(end) {
                continue;
            }
            let prefix = &full[..end];
            let committed_now = render.commit(prefix, width);
            let committed_now_rows = committed_now.len();
            committed.extend(committed_now.iter().map(styled));
            assert!(
                committed.len() <= expected.len() && committed[..] == expected[..committed.len()],
                "{ctx}: a committed row diverged at {prefix:?} (w={width})\nfull doc: {full:?}\n got {committed:?}\nwant a prefix of {expected:?}"
            );
            let batch_prefix: Vec<Vec<Row>> =
                reply_so_far(prefix, width).iter().map(styled).collect();
            let got_preview: Vec<Vec<Row>> = render
                .preview(prefix, width, usize::MAX)
                .iter()
                .map(styled)
                .collect();
            // Not merely a *suffix* of the batch render: the committed rows plus
            // the preview must be the batch render, exactly. A suffix check passes
            // whenever the preview holds the last row — including when rows
            // between scrollback and that row are on screen NOWHERE (the strip
            // showing one row of a source line `commit` withholds whole) or when
            // the preview repeats a row scrollback already has. Equality is what
            // pins the shared frontier (docs/rendering/markdown.md, *Scrollback and the
            // strip share one frontier*).
            let mut on_screen = committed.clone();
            on_screen.extend(got_preview.iter().cloned());
            // The one tolerance (`matches_up_to_padding`): the strip pads with
            // blank rows rather than shrink between two tokens
            // (`docs/architecture/slow-stream.md`), rows the batch render — trimming a
            // reply's trailing blanks — does not hold.
            assert!(
                matches_up_to_padding(&on_screen, &batch_prefix, |r| blank_row(r)),
                "{ctx}: scrollback + strip must be the reply so far at {prefix:?} (w={width}):\n             committed {committed:?}\npreview {got_preview:?}"
            );
            // …and the strip never SHRINKS without a commit: the region is
            // content-anchored, so rows leaving the preview must be rows that
            // moved to scrollback, or the box hops up (the bounce a slow model
            // makes visible on every fence, `docs/architecture/slow-stream.md`).
            assert!(
                got_preview.len() + committed_now_rows >= prev_preview_rows,
                "{ctx}: the strip shrank from {prev_preview_rows} to {} rows with only {committed_now_rows} row(s) committing at {prefix:?} (w={width}): the box would hop up",
                got_preview.len()
            );
            prev_preview_rows = got_preview.len();
        }
        committed.extend(render.finish(full, width).iter().map(styled));
        assert_eq!(
            committed, expected,
            "{ctx}: reconstruct {full:?} (w={width})"
        );
    });
}

#[test]
fn fuzz_stream_render_agrees_with_batch_on_hostile_soup() {
    // 300 generated documents × 4 widths, every char prefix of each: neither
    // scrollback nor the strip may diverge from the batch render, whatever
    // fragment soup a hostile stream interleaves. Deterministic (seeded), so
    // a failure names the exact document. (One-off deeper sweeps kept passing
    // as the corpus and the assertion grew: 2000 docs × 8 widths at two seeds
    // under the old suffix check, then 1500 × 8 under the whole-reply
    // equality, then 2500 × 9 with the setext/escape/autolink/reference-link/
    // nested-quote/ZWJ/stacked-mark classes added, then 2500 × 9 at two seeds
    // with the codex block layout's containers — quotes holding lists, task
    // boxes, lazy and continuation lines — and the CommonMark inline forms
    // added, then 2500 × 9 at three seeds with blocks indented short of an
    // item's text and tab-indented items and fences added. This committed
    // size keeps the suite fast.)
    let mut rng = Rng(0x5EED_CAFE_F00D_0001);
    for case in 0..300 {
        let doc = hostile_doc(&mut rng);
        for width in [2u16, 3, 11, 38] {
            assert_stream_matches_batch(&doc, width, &format!("fuzz case {case}"));
        }
    }
}

/// One line nested about as deep as a line may go, a few levels short of the
/// limit or past it, its openers closed in order for the most part.
fn deep_doc(rng: &mut Rng) -> String {
    const KINDS: &[(&str, &str)] = &[
        ("*a ", " a*"),
        ("**b ", " b**"),
        ("_c ", " c_"),
        ("~~d ", " d~~"),
        ("***e ", " e***"),
        ("*", "*"),
        ("[f ", " f](u)"),
    ];
    let mut doc = String::from("so ");
    let mut closers = Vec::new();
    for _ in 0..12 + rng.below(30) {
        let (open, close) = KINDS[rng.below(KINDS.len())];
        doc.push_str(open);
        closers.push(close);
    }
    doc.push_str("word");
    while let Some(close) = closers.pop() {
        match rng.below(12) {
            0 => {}
            1 => doc.push_str(" and"),
            _ => doc.push_str(close),
        }
    }
    doc + " and *more* of it\n\nThe end."
}

/// Lines that open about as many quotes and list items as a line may, each
/// going on from the one before it as far as their markers agree.
fn deep_blocks(rng: &mut Rng) -> String {
    const MARKERS: &[&str] = &["> ", ">", "- ", "1. ", "* ", "- [x] "];
    let markers: Vec<&str> = (0..45)
        .map(|_| MARKERS[if rng.below(4) > 0 { 0 } else { rng.below(6) }])
        .collect();
    let mut doc = String::new();
    for _ in 0..4 {
        doc.push_str(&markers[..24 + rng.below(21)].concat());
        doc.push_str(["word", "a *b", "", "```"][rng.below(4)]);
        doc.push_str(["\n", "\n\n"][rng.below(2)]);
    }
    doc + "The end."
}

#[test]
fn a_line_nested_past_the_limit_streams_as_it_renders_whole() {
    // Past `MAX_NESTING` a marker is text, and so is every one before it.
    // That is decided as a closer arrives, on a line whose rows may be going
    // to scrollback already, so nothing arriving later may decide it again.
    let mut rng = Rng(0x5EED_CAFE_F00D_0002);
    for case in 0..40 {
        let doc = deep_doc(&mut rng);
        for width in [11u16, 38] {
            assert_stream_matches_batch(&doc, width, &format!("deep case {case}"));
        }
        if case < 15 {
            let blocks = deep_blocks(&mut rng);
            assert_stream_matches_batch(&blocks, 100, &format!("deep blocks {case}"));
        }
    }
}

/// The reply so far, whole ([`StreamRender::whole`]) — what the Ctrl+O pager
/// shows of a reply still streaming — is the batch render of that prefix at
/// each of `ends`: text, colour, modifiers and carriers, every row. One
/// render across the whole document, so each call stands on the rows the
/// calls before it kept.
fn assert_whole_matches_batch(
    full: &str,
    ends: impl Iterator<Item = usize>,
    width: u16,
    ctx: &str,
) {
    let mut render = StreamRender::new();
    for end in ends {
        let prefix = &full[..end];
        assert_eq!(
            render.whole(prefix, width),
            message_lines(Role::Assistant, prefix, width),
            "{ctx}: the reply so far at {prefix:?} (w={width})"
        );
    }
}

#[test]
fn the_reply_so_far_is_the_batch_render_at_every_prefix() {
    // The pager's live reply renders a line once and keeps its rows
    // (`docs/performance/input-latency.md`): nothing it shows may differ from rendering
    // the reply whole, whatever a hostile stream interleaves — at every
    // character of the soup, and at every token of the tour of block kinds.
    let mut rng = Rng(0x5EED_CAFE_F00D_0003);
    for case in 0..60 {
        let doc = hostile_doc(&mut rng);
        let ends = doc.char_indices().skip(1).map(|(end, _)| end);
        for width in [3u16, 38] {
            assert_whole_matches_batch(
                &doc,
                ends.clone().chain([doc.len()]),
                width,
                &format!("whole case {case}"),
            );
        }
    }
    let tour = crate::stream::MARKDOWN_TOUR;
    let ends: Vec<usize> = crate::stream::tokens(tour)
        .iter()
        .scan(0, |end, token| {
            *end += token.len();
            Some(*end)
        })
        .collect();
    for width in [24u16, 100] {
        assert_whole_matches_batch(tour, ends.iter().copied(), width, "the markdown tour");
    }
}

#[test]
fn the_reply_so_far_never_ends_the_reply() {
    // `whole` reads the trailing line and an open table off a clone: the
    // commits that follow it must be the ones that would have happened
    // without it, or a pager opened mid-reply would change scrollback.
    let doc = "intro\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n```rust\nfn f() {}\n```\nend";
    for width in [12u16, 60] {
        let (mut plain, mut peeked) = (StreamRender::new(), StreamRender::new());
        for (end, _) in doc.char_indices().skip(1).chain([(doc.len(), ' ')]) {
            let prefix = &doc[..end];
            let _ = peeked.whole(prefix, width);
            assert_eq!(
                peeked.commit(prefix, width),
                plain.commit(prefix, width),
                "the commit at {prefix:?} (w={width})"
            );
        }
        assert_eq!(peeked.finish(doc, width), plain.finish(doc, width));
    }
}

#[test]
fn label_only_links_stream_exactly_as_they_render_whole() {
    // Where the terminal opens hyperlinks a link is its label alone, the
    // target behind it (`docs/rendering/links.md` *Labelled links*). Whether a target
    // is hidden is decided by the finished link — its target, its label —
    // and an unfinished one is withheld whole, so the three streaming
    // invariants hold for this presentation as they do for the other: no
    // committed row is restyled when the `)` lands, scrollback and the strip
    // are the reply so far, and the commits reconstruct the batch render,
    // carriers included.
    crate::links::with_target_display(crate::links::TargetDisplay::Hidden, || {
        let docs = [
            "Source: [FIDE](https://www.fide.com/geneva-to-host-fide-world-championship-match-2026/) today",
            "read [the official documentation](https://example.com/docs/index.html) first, \
             then [**the** `api` *notes*](https://example.com/api) and https://example.org/bare.",
            "- one [more link](https://example.org/a) here\n- [](https://x.com/empty) and \
             [the notes](docs/links.md)\n\n> quoted [source](https://x.com/q)",
            "## A [heading link](https://x.com/h) here\n\n| Name | Source |\n| --- | --- |\n\
             | chess | [FIDE](https://www.fide.com/x) |\n| notes | [the notes](AGENTS.md) |\n\ndone",
            "[https://bank.example](https://evil.example/login) and \
             [https://x.com/d](https://x.com/d) and [see https://x.com/d now](https://x.com/d)",
        ];
        for (i, doc) in docs.iter().enumerate() {
            for width in [9u16, 14, 30, 80] {
                assert_stream_matches_batch(doc, width, &format!("label-only doc {i}"));
            }
        }
        // The hostile soup holds a link, an unclosed one, nested brackets and
        // an image inside a link among its fragments: a smaller sweep of it
        // under this presentation.
        let mut rng = Rng(0x5EED_CAFE_F00D_0002);
        for case in 0..80 {
            let doc = hostile_doc(&mut rng);
            for width in [3u16, 24] {
                assert_stream_matches_batch(&doc, width, &format!("label-only soup {case}"));
            }
        }
    });
}

#[test]
fn links_written_once_stream_exactly_as_they_render_whole() {
    // A label that is its own target is written once, and a link with no
    // target is its label (`docs/rendering/links.md` *The same on every terminal*).
    // Both are decided by the finished link, so a streamed reply holding
    // them commits what the whole render shows, in either presentation.
    let docs = [
        "The rule lives in [`src/ui/inline.rs`](src/ui/inline.rs), beside \
         [AGENTS.md](AGENTS.md) — write to [me@example.com](mailto:me@example.com).",
        "an [empty target]() then [](#anchor), [#install](#install) and \
         [agents.md](AGENTS.md) in a row, [x.com/d](https://x.com/d) last",
        "| File | Mail |\n| --- | --- |\n| [docs/links.md](docs/links.md) | \
         [me@example.com](mailto:me@example.com) |\n| [none]() | [the guide](AGENTS.md) |\n\ndone",
    ];
    for display in [
        crate::links::TargetDisplay::Shown,
        crate::links::TargetDisplay::Hidden,
    ] {
        crate::links::with_target_display(display, || {
            for (i, doc) in docs.iter().enumerate() {
                for width in [7u16, 14, 30, 80] {
                    assert_stream_matches_batch(doc, width, &format!("{display:?} doc {i}"));
                }
            }
        });
    }
}

#[test]
fn a_streaming_url_never_commits_a_plain_styled_prefix() {
    // The minimal reproduction of the autolink instability the fuzz found: a
    // bare URL streams in char by char. Detection flips on only once enough
    // of the scheme+body has arrived ("ht" is prose, "http://e" is a link),
    // restyling the whole word — so at a narrow width, a wrapped prefix row
    // committed as plain prose would later repaint blue+underlined
    // (immutable-scrollback corruption). The trailing line must be withheld
    // while a URL could still be forming at its end (docs/rendering/links.md).
    let full = "see\nhttp://example.com/path more";
    for width in [3u16, 6, 24] {
        assert_stream_matches_batch(full, width, "streaming url");
    }
    // The trailing-punctuation flip: the dot is prose while it ends the line
    // ("…e." trims to "…e") but joins the URL once "…e.com" arrives.
    assert_stream_matches_batch("go to http://e.com/x now", 4, "url dot flip");
}

#[test]
fn a_prose_line_growing_a_pipe_never_becomes_a_table_header() {
    // The fuzz-caught headerless-table flip: a prose line commits rows
    // progressively, then ` | b` streams in and the NEXT line is a table
    // delimiter — under GFM's optional-leading-pipe rule the whole line
    // retroactively becomes a table header rendered as a grid, orphaning the
    // committed prose rows. ANY growing prose line could flip this way, so
    // header candidacy requires the leading `|` (what models emit anyway):
    // the pipe-carrying prose line stays prose in batch and stream alike,
    // and the differential invariants hold at every prefix.
    let doc = "prose grows a pipe | later\n|---|---|\n| 1 | 2 |\nend";
    for width in [2u16, 8, 40] {
        assert_stream_matches_batch(doc, width, "headerless flip");
    }
    // And the line renders as PROSE — never a grid — in the final render.
    let rows: Vec<String> = message_lines(Role::Assistant, doc, 40)
        .iter()
        .map(plain)
        .collect();
    assert!(
        rows.iter()
            .any(|r| r.contains("prose grows a pipe | later")),
        "the pipe-carrying prose line stays literal prose: {rows:?}"
    );
    assert!(
        !rows.iter().any(|r| r.contains('┌')),
        "no grid is fabricated from a headerless candidate: {rows:?}"
    );
    // A leading-pipe table right after keeps working (the supported form).
    let table = "data:\n| a | b |\n|---|---|\n| 1 | 2 |\ndone";
    for width in [8u16, 40] {
        assert_stream_matches_batch(table, width, "leading-pipe table");
    }
}

#[test]
fn blank_code_rows_before_a_closing_fence_never_over_commit() {
    // The fuzz-caught trailing-blank flip: blank lines stream inside an open
    // fence (content — they used to commit at once), then the CLOSING fence
    // arrives with nothing after it, making them the message's trailing
    // blanks — which the batch render trims. Scrollback then held blank rows
    // a repaint drops. The frontier blanks must stay withheld until
    // non-blank code follows (interior — both keep them) or the reply ends
    // (`finish` keeps them only when the fence is still open, matching
    // `assistant_lines`).
    for doc in [
        "```\nx\n\n\n```",            // blanks turn trailing at the close → trimmed
        "```\nx\n\n\ny\n```",         // interior blanks → kept as code rows
        "intro\n```\ncode\n\n",       // reply ends inside the fence → kept
        "a\n\n```\n世界\n**b\n\n```", // the original fuzz shape
    ] {
        for width in [2u16, 10, 40] {
            assert_stream_matches_batch(doc, width, "fence blanks");
        }
    }
}

#[test]
fn crlf_reply_renders_like_its_lf_twin() {
    // Models echoing Windows files (or providers normalising to CRLF) stream
    // `\r\n` line endings. A CRLF reply must render **identically** to its LF
    // twin — the `\r` is part of the line ending, not content: fences still
    // open/close, `---` is still a rule, and no row text carries a stray CR
    // into scrollback, the Ctrl+O transcript, or a `/copy` cell.
    let lf_docs = [
        "a\n\n---\n\nb",
        "```rust\nlet x = 1;\n```\nafter",
        "| a | b |\n|---|---|\n| 1 | 2 |\ndone",
        "# Title\n- item one\n- item two\n> quoted",
        "intro\n\n    indented code\n\nback",
        "***\nmiddle\n___",
    ];
    for lf in lf_docs {
        let crlf = lf.replace('\n', "\r\n");
        for width in [12u16, 40] {
            let want: Vec<Vec<Row>> = message_lines(Role::Assistant, lf, width)
                .iter()
                .map(styled)
                .collect();
            let got: Vec<Vec<Row>> = message_lines(Role::Assistant, &crlf, width)
                .iter()
                .map(styled)
                .collect();
            assert_eq!(
                got, want,
                "CRLF twin diverged from LF for {lf:?} (w={width})"
            );
        }
    }
}

#[test]
fn crlf_reply_streams_prefix_stable_too() {
    // The differential invariants must hold while a CRLF reply streams —
    // including the moment a line's `\r` has arrived but its `\n` hasn't.
    for lf in [
        "a\n\n---\n\nb",
        "```python\ndef f():\n    return 1\n```\ndone",
        "| a | b |\n|---|---|\n| 1 | 2 |\nend",
    ] {
        let crlf = lf.replace('\n', "\r\n");
        for width in [4u16, 24] {
            assert_stream_matches_batch(&crlf, width, "crlf stream");
        }
    }
}

#[test]
fn hostile_control_chars_never_reach_painted_cells() {
    // The committed rows are rasterised exactly as `term::write_above` does —
    // `Paragraph::render` into a `Buffer` — and no cell may carry a C0
    // control, an ESC, or a BiDi override: a raw ESC/CR reaching the terminal
    // would corrupt the screen (colour bleed, cursor jumps), and an RLO can
    // visually spoof a row. ratatui's zero-width filter is what guarantees
    // this today; the test pins the property against any future custom paint.
    let hostile = "prose \x1b[31mred\x1b[0m mid\rcr bell\x07 nul\0 \u{202E}rlo\u{202C}\n\
                   ```sh\necho \x1b[1mbold\x1b[0m\r\ndone\r\n```\n\
                   tail \u{200B}zero\u{200B}";
    for width in [10u16, 40] {
        let lines = message_lines(Role::Assistant, hostile, width);
        let height = lines.len() as u16;
        let area = Rect::new(0, 0, width, height);
        let mut buffer = Buffer::empty(area);
        Paragraph::new(lines).render(area, &mut buffer);
        for cell in &buffer.content {
            let symbol = cell.symbol();
            assert!(
                !symbol.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
                }),
                "a control/BiDi char reached a painted cell: {symbol:?}"
            );
        }
    }
}

/// Build a large fenced-code reply: `lines` lines of plausible Rust-ish code.
fn big_code_doc(lines: usize) -> String {
    let mut doc = String::from("Here is the generated module:\n```rust\n");
    for i in 0..lines {
        doc.push_str(&format!(
            "fn generated_function_{i}(arg: usize) -> usize {{ arg + {i} }} // line {i}\n"
        ));
    }
    doc.push_str("```\nAll done.\n");
    doc
}

#[test]
fn huge_code_reply_streams_in_linear_time() {
    // A ~250 KB syntax-highlighted reply streamed in small chunks must stay
    // O(reply): the per-chunk commit may only touch the newly-arrived tail.
    // The generous ceiling is not a benchmark — it catches an accidental
    // return to the O(reply²) re-render (which takes minutes at this size).
    let doc = big_code_doc(3500);
    assert!(doc.len() > 250_000, "the fixture is large: {}", doc.len());
    let width = 80u16;
    let start = std::time::Instant::now();
    let mut render = StreamRender::new();
    let mut committed = 0usize;
    let mut end = 0usize;
    while end < doc.len() {
        end = (end + 96).min(doc.len());
        while !doc.is_char_boundary(end) {
            end += 1;
        }
        committed += render.commit(&doc[..end], width).len();
    }
    committed += render.finish(&doc, width).len();
    let elapsed = start.elapsed();
    println!(
        "streamed {} bytes → {committed} rows in {elapsed:?}",
        doc.len()
    );
    assert_eq!(
        committed,
        message_lines(Role::Assistant, &doc, width).len(),
        "the streamed rows reconstruct the reply"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(20),
        "streaming a 250 KB code reply took {elapsed:?} — the incremental \
         renderer has gone quadratic"
    );
}

#[test]
fn huge_single_line_reply_stays_responsive() {
    // The pathological stream: one enormous source line (minified JSON, a
    // base64 dump) with **no newline** — nothing about it is "complete", so
    // every commit re-examines the whole trailing line. Per-chunk work must
    // stay bounded enough that the event loop keeps animating: the whole
    // ~130 KB / 4000-chunk stream must finish far under the ceiling, and no
    // single late commit may blow a frame budget wide open. This is the
    // guard against O(line) work per chunk turning a long single-line reply
    // into a frozen UI (pre-fix: ~39 s total, post-fix: ~0.2 s).
    // URLs included so the forming-URL withhold scan is part of the measured
    // per-chunk cost (it runs on every evaluated commit of the trailing line).
    let word = "{\"u\":\"http://e.com/a\",\"n\":12345}, ";
    let doc: String = word.repeat(3900); // ~130 KB, one line
    let width = 80u16;
    let mut render = StreamRender::new();
    let start = std::time::Instant::now();
    let mut worst = std::time::Duration::ZERO;
    let mut committed = 0usize;
    let mut end = 0usize;
    while end < doc.len() {
        end = (end + 32).min(doc.len());
        while !doc.is_char_boundary(end) {
            end += 1;
        }
        let t = std::time::Instant::now();
        committed += render.commit(&doc[..end], width).len();
        worst = worst.max(t.elapsed());
    }
    committed += render.finish(&doc, width).len();
    let elapsed = start.elapsed();
    println!(
        "single-line: {} bytes, {} commits → {committed} rows in {elapsed:?} (worst commit {worst:?})",
        doc.len(),
        doc.len() / 32,
    );
    assert_eq!(
        committed,
        message_lines(Role::Assistant, &doc, width).len(),
        "the streamed rows reconstruct the reply"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(10),
        "streaming a 130 KB single-line reply took {elapsed:?} — per-chunk \
         work on the trailing line has gone quadratic"
    );
}

#[test]
fn preview_of_a_growing_code_line_is_bounded() {
    // The strip preview runs every animation frame (~30/s). While a huge code
    // line streams (in-code tails are withheld from commit but still fed to
    // the preview's clone), each preview costs a syntax-highlight of the
    // trailing line — it must stay comfortably inside a frame budget even for
    // an absurd 64 KB line.
    let mut doc = String::from("```json\n");
    doc.push_str(&"{\"k\":123,\"deep\":[1,2,3]},".repeat(2500)); // ~62 KB line
    let width = 80u16;
    let mut render = StreamRender::new();
    let _ = render.commit(&doc, width);
    let start = std::time::Instant::now();
    let frames = 10;
    for _ in 0..frames {
        let rows = render.preview(&doc, width, 6);
        assert!(!rows.is_empty());
    }
    let per_frame = start.elapsed() / frames;
    println!("preview of a 62 KB code line: {per_frame:?} per frame");
    assert!(
        per_frame < std::time::Duration::from_millis(150),
        "a single preview took {per_frame:?} — the strip redraw would starve \
         the event loop"
    );
}

#[test]
fn the_commit_amortizer_never_hides_rows_from_the_screen() {
    // The interaction between the two halves of this work. `commit`
    // amortizes its evaluation once the trailing line is huge (TAIL_EVAL_MIN),
    // so on a machine-dump line it deliberately commits NOTHING for a stretch
    // — and `preview` is what keeps those rows on screen, because it returns
    // the whole uncommitted tail rather than a row of its own. Under the old
    // single-row preview the amortizer would have blanked everything but the
    // last row of a growing 4 KB+ line; under the shared frontier the strip
    // shows exactly what scrollback is missing, so the reply stays whole.
    //
    // Checked with a REAL strip cap (not usize::MAX): past the cap the strip
    // tail-follows, so the contract is "scrollback + strip lose nothing the
    // cap did not deliberately scroll off", i.e. visible == batch whenever
    // the uncommitted tail fits, and the preview is always the batch render's
    // own tail otherwise.
    let width = 60u16;
    let cap = 12usize;
    let mut doc = String::from("intro line\n");
    // One prose line far past TAIL_EVAL_MIN (4 KB), streamed in chunks.
    let sentence = "the quick brown fox jumps over the lazy dog again and again ";
    doc.push_str(&sentence.repeat(120)); // ~7 KB, no newline
    let mut render = StreamRender::new();
    let mut committed: Vec<String> = Vec::new();
    let mut saw_amortized_gap = false;
    let mut end = 0usize;
    while end < doc.len() {
        end = (end + 64).min(doc.len());
        while !doc.is_char_boundary(end) {
            end += 1;
        }
        let prefix = &doc[..end];
        let new_rows = render.commit(prefix, width);
        let committed_before = committed.len();
        committed.extend(new_rows.iter().map(plain));
        let preview: Vec<String> = render
            .preview(prefix, width, cap)
            .iter()
            .map(plain)
            .collect();
        let batch: Vec<String> = message_lines(Role::Assistant, prefix, width)
            .iter()
            .map(plain)
            .collect();
        // The amortizer is really engaging (a chunk that committed nothing
        // while the render had grown past the committed frontier).
        if committed_before == committed.len() && committed.len() < batch.len() {
            saw_amortized_gap = true;
        }
        // The preview is always the batch render's own tail — nothing shown
        // that scrollback already has, nothing invented.
        assert!(
            preview.len() <= batch.len() && preview[..] == batch[batch.len() - preview.len()..],
            "the preview must be the batch render's tail at {} bytes: got {preview:?}",
            prefix.len()
        );
        // Nothing is lost between them: scrollback + strip cover the whole
        // render, except rows the strip's own cap deliberately scrolled off.
        let visible = committed.len() + preview.len();
        assert!(
            visible == batch.len() || preview.len() == cap,
            "rows vanished at {} bytes: {} committed + {} previewed vs {} rendered",
            prefix.len(),
            committed.len(),
            preview.len(),
            batch.len()
        );
    }
    assert!(
        saw_amortized_gap,
        "the fixture must actually exercise the amortizer's commit gap"
    );
    committed.extend(render.finish(&doc, width).iter().map(plain));
    assert_eq!(
        committed,
        message_lines(Role::Assistant, &doc, width)
            .iter()
            .map(plain)
            .collect::<Vec<_>>(),
        "the reply still reconstructs exactly"
    );
}

/// The rows a purge rebuild writes to scrollback of the reply streamed so far.
fn rebuilt_reply(text: &str, render: &mut StreamRender, width: u16) -> Vec<String> {
    repaint_tail(
        &[],
        Some(text),
        render,
        width,
        usize::MAX,
        &PathDisplay::VERBATIM,
        true,
    )
    .iter()
    .map(plain)
    .collect()
}

#[test]
fn a_purge_rebuild_plus_the_strip_still_shows_the_whole_reply() {
    // The resize path, which the on-screen frontier tests do not cover.
    // A purge rebuild (`/clear`, every resize, a history rewind) drops the
    // terminal's scrollback and writes the reply's finished rows again
    // (`repaint_tail`) while the strip paints `preview` beside them. So the
    // rebuilt screen is `repaint_tail ++ preview`, and it must be the batch
    // render just as the live screen is: a mismatch here means a resize
    // mid-reply loses or doubles rows, which the live-streaming assertions
    // cannot see (they never rebuild).
    //
    // The finished rows are the tail's, all of them: the strip's preview is
    // capped to what a short terminal has room for, so a row left to it is a
    // row that can be missing from the rebuilt frame.
    let mut rng = Rng(0xABCD_0000_1234_9999);
    for case in 0..60 {
        let doc = hostile_doc(&mut rng);
        for width in [3u16, 9, 30] {
            let mut render = StreamRender::new();
            let mut written = 0;
            for end in 1..=doc.len() {
                if !doc.is_char_boundary(end) || doc[..end].trim().is_empty() {
                    continue;
                }
                let prefix = &doc[..end];
                let batch: Vec<String> = reply_so_far(prefix, width).iter().map(plain).collect();
                let had = written + render.commit(prefix, width).len();
                // The rebuild, taken at this instant, which the stream then
                // carries on from.
                let tail = rebuilt_reply(prefix, &mut render, width);
                written = tail.len();
                let beside = |rows: usize, render: &mut StreamRender| -> Vec<String> {
                    let strip = render.preview(prefix, width, rows);
                    tail.iter()
                        .cloned()
                        .chain(strip.iter().map(plain))
                        .collect()
                };
                // On a terminal with room for one row of strip, the least it
                // shows, every row the terminal had is still there…
                let short = beside(1, &mut render);
                assert!(
                    short.starts_with(&batch[..had.min(batch.len())]),
                    "case {case}: a rebuild at {prefix:?} (w={width}) drops rows \
                     the terminal had: {short:?} vs {batch:?}"
                );
                // …and with room for all of it the reply is whole.
                let screen = beside(usize::MAX, &mut render);
                assert!(
                    matches_up_to_padding(&screen, &batch, |s| blank_text(s)),
                    "case {case}: a rebuild at {prefix:?} (w={width}) does not \
                     reconstruct the reply: {screen:?} vs {batch:?}"
                );
            }
        }
    }
}

#[test]
fn a_mid_stream_width_change_reconstructs_the_reply() {
    // A real resize while the reply streams: the purge rebuild writes the
    // finished rows again at the new width and the stream carries on from
    // them (`docs/architecture/flicker.md`). Once it finishes, the rows that
    // reached scrollback are the batch render at that width — no fragment
    // rendered at the old width survives, and no row is written twice.
    let doc = "intro paragraph that wraps\n\
               ```rust\n\
               fn wide_function_name(a: u32) -> u32 { a }\n\
               ```\n\
               | a | b |\n\
               |---|---|\n\
               | 1 | 2 |\n\
               tail line here";
    for (before, after) in [(60u16, 24u16), (24, 60), (80, 7)] {
        let split = doc.len() / 2;
        let mut split = split;
        while !doc.is_char_boundary(split) {
            split += 1;
        }
        let mut render = StreamRender::new();
        // Stream the first half at the old width.
        let mut end = 0usize;
        while end < split {
            end = (end + 7).min(split);
            while !doc.is_char_boundary(end) {
                end += 1;
            }
            let _ = render.commit(&doc[..end], before);
            let _ = render.preview(&doc[..end], before, 8);
        }
        // The resize lands. Collect from here, as the terminal does.
        let mut committed = rebuilt_reply(&doc[..end], &mut render, after);
        assert!(
            !committed.is_empty(),
            "the finished rows are written in the rebuild itself ({before}→{after})"
        );
        // Stream the rest at the new width.
        while end < doc.len() {
            end = (end + 7).min(doc.len());
            while !doc.is_char_boundary(end) {
                end += 1;
            }
            committed.extend(render.commit(&doc[..end], after).iter().map(plain));
        }
        committed.extend(render.finish(doc, after).iter().map(plain));
        let batch: Vec<String> = message_lines(Role::Assistant, doc, after)
            .iter()
            .map(plain)
            .collect();
        assert_eq!(
            committed, batch,
            "the reply must reconstruct at the new width ({before}→{after})"
        );
        // The fixture must really exercise both withheld constructs at the
        // new width — a fence and a *table* (a stray indent once turned the
        // table into indented code and the case silently stopped biting).
        assert!(
            batch.iter().any(|r| r.contains('\u{2502}')),
            "the fixture renders a table grid at width {after}: {batch:?}"
        );
    }
}

#[test]
fn a_degenerate_terminal_width_is_survivable() {
    // A tiling WM mid-animation can report a 0-column screen, and `term`
    // already guards a 0-row one. The render path must not panic there (a
    // panic in a draw kills the TUI and strands the terminal), and what it
    // does commit must still agree with the batch render — so the resize back
    // to a real width rebuilds from something coherent.
    let mut rng = Rng(0x1111_2222_3333_4444);
    for case in 0..40 {
        let doc = hostile_doc(&mut rng);
        for width in [0u16, 1] {
            let mut render = StreamRender::new();
            let mut committed: Vec<String> = Vec::new();
            for end in 1..=doc.len() {
                if !doc.is_char_boundary(end) {
                    continue;
                }
                let prefix = &doc[..end];
                committed.extend(render.commit(prefix, width).iter().map(plain));
                let _ = render.preview(prefix, width, 4);
            }
            committed.extend(render.finish(&doc, width).iter().map(plain));
            assert_eq!(
                committed,
                message_lines(Role::Assistant, &doc, width)
                    .iter()
                    .map(plain)
                    .collect::<Vec<_>>(),
                "case {case}: width {width} must still reconstruct the reply"
            );
        }
    }
}

#[test]
fn a_huge_prose_line_is_rendered_once_per_new_chunk_not_per_frame() {
    use crate::ui::assistant::fed_lines;

    // A later emphasis marker can restyle an earlier row, so a new chunk
    // needs a fresh render of this unbroken tail. Animation-only frames
    // must reuse it rather than feeding the whole line again.
    let doc = "the quick brown fox jumps over the lazy dog and keeps going ".repeat(2200);
    let width = 80;
    let mut render = StreamRender::new();
    for end in (512..doc.len()).step_by(512).chain([doc.len()]) {
        let prefix = &doc[..end];
        let _ = render.commit(prefix, width);
        let before = fed_lines();
        let rows = render.preview(prefix, width, 8);
        assert_eq!(fed_lines() - before, 1, "new chunk at byte {end}");
        for _ in 0..3 {
            assert_eq!(render.preview(prefix, width, 8), rows);
        }
        assert_eq!(fed_lines() - before, 1, "idle frames at byte {end}");
    }
}

// ===== The agent session view's frontier (docs/agents/agent-view-streaming.md) =====

/// The agent-view twin of [`assert_stream_matches_batch`]: stream `full` into
/// an `AgentRun` whose session view is open, committing through the render
/// that view commits with, and assert `committed ++ strip == the reply so far`
/// at every character prefix.
///
/// The view keeps its own copy of the main strip's branches, and the copy is
/// what fell behind — a subagent's forming table lived on screen NOWHERE
/// (`docs/agents/agent-view-streaming.md`). The contract is the main one's
/// (AGENTS.md invariant 2), so it earns the same generated fragment soup, run
/// through the real `preview_lines` dispatch (which routes on
/// `App::viewed_agent`).
fn assert_agent_view_matches_batch(full: &str, width: u16, ctx: &str) {
    crate::links::with_test_interner(|| {
        let mut app = App::new();
        app.begin_stream();
        app.start_agent_group(false, &[spec("a1", "Hostile soup", false)]);
        app.open_agent_view("a1");
        let mut render = StreamRender::new();
        let mut committed: Vec<Vec<Row>> = Vec::new();
        let mut sent = 0usize;
        for end in 1..=full.len() {
            if !full.is_char_boundary(end) {
                continue;
            }
            app.apply_agent_event(
                "a1",
                &crate::stream::StreamEvent::Chunk(full[sent..end].to_string()),
            );
            sent = end;
            let prefix = &full[..end];
            committed.extend(render.commit(prefix, width).iter().map(styled));
            let preview = render.preview(prefix, width, usize::MAX);
            // The boundary injects the frontier's height each frame; the strip
            // reserves exactly that (`App::set_stream_preview_rows`).
            app.set_stream_preview_rows(u16::try_from(preview.len()).unwrap());
            let mut on_screen = committed.clone();
            on_screen.extend(
                preview_lines(&app, width, Some(&preview), preview_rows(&app, width))
                    .iter()
                    .map(styled),
            );
            // Until the first non-space the fold would record no message.
            // Even the message renderer's fallback bullet must stay hidden.
            if prefix.trim().is_empty() {
                assert!(on_screen.is_empty(), "{ctx}: phantom reply at {prefix:?}");
                continue;
            }
            let batch: Vec<Vec<Row>> = reply_so_far(prefix, width).iter().map(styled).collect();
            assert!(
                matches_up_to_padding(&on_screen, &batch, |r| blank_row(r)),
                "{ctx}: the agent view's scrollback + strip must be its reply so far at {prefix:?} (w={width}): {on_screen:?} vs {batch:?}"
            );
        }
        committed.extend(render.finish(full, width).iter().map(styled));
        let expected: Vec<Vec<Row>> = message_lines(Role::Assistant, full, width)
            .iter()
            .map(styled)
            .collect();
        assert_eq!(
            committed, expected,
            "{ctx}: reconstruct {full:?} (w={width})"
        );
    });
}

#[test]
fn a_parallel_batch_render_cannot_change_the_agent_frontier_comparison() {
    crate::links::with_test_interner(|| {
        let url = "https://qx-agent-frontier-race.test/partial";
        let prefix = format!("Read {url}");
        let mut render = StreamRender::new();
        let mut visible = render.commit(&prefix, 80);
        visible.extend(render.preview(&prefix, 80, usize::MAX));

        // A parallel test renders this exact URL as settled between our two
        // renders. In the streaming fixture it is still growing.
        std::thread::spawn(move || {
            assert_eq!(
                crate::links::style_link(&crate::links::linked(Style::default(), url)).as_deref(),
                Some(url),
            );
        })
        .join()
        .expect("parallel batch render");

        assert_eq!(visible, reply_so_far(&prefix, 80));
    });
}

#[test]
fn fuzz_the_agent_view_frontier_agrees_with_batch_on_hostile_soup() {
    let mut rng = Rng(0x5EED_A9E7_1234_5678);
    for doc in 0..40 {
        let full = hostile_doc(&mut rng);
        for &width in &[20u16, 44, 80] {
            assert_agent_view_matches_batch(&full, width, &format!("agent doc {doc}"));
        }
    }
}

#[test]
fn an_agent_views_live_tool_cell_outranks_its_streaming_frontier() {
    // The strip's branch order is the main one's: what is genuinely executing
    // is what the user waits on. A subagent that streamed text and then
    // announced a batch previews the batch — and the text it withheld is not
    // lost, it was finalised at the flush point the fold declares
    // (`AgentRun::will_flush_segment`).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Mixed round", false)]);
    app.apply_agent_event(
        "a1",
        &crate::stream::StreamEvent::Chunk("thinking out loud".to_string()),
    );
    app.apply_agent_event(
        "a1",
        &crate::stream::StreamEvent::ToolBatch(vec![crate::stream::ToolCallSummary {
            name: "Bash".to_string(),
            args: "ls".to_string(),
        }]),
    );
    app.open_agent_view("a1");
    let rows: Vec<String> = preview_lines(&app, 60, None, preview_rows(&app, 60))
        .iter()
        .map(plain)
        .collect();
    assert_eq!(rows[0], "● Bash(ls)", "{rows:?}");
    assert_eq!(rows[1], "  ⎿  Waiting…");
    let run = app.agent("a1").expect("the roster entry");
    assert!(run.streaming.is_none(), "the segment was finalised");
}

#[test]
fn the_markdown_tour_streams_prefix_stable_at_every_width() {
    // The slow-stream stress demo's document (`docs/architecture/slow-stream.md`): every
    // block kind the renderer knows, in the one long text-only reply
    // `scripts/smoke.sh` Phase 121 streams token by token. The smoke phase
    // proves the *boundary* holds up at a slow pace; this is the same
    // document under the pure differential invariant, every char prefix at
    // three widths — the eighty columns the phase streams at, where the
    // rust signature is a withheld two-row code line, and two narrower ones
    // where the table falls back to records and the bullets wrap.
    let doc = crate::stream::MARKDOWN_TOUR;
    for width in [20u16, 40, 80] {
        assert_stream_matches_batch(doc, width, "markdown tour");
    }
}

#[test]
fn the_markdown_tour_never_previews_a_committed_row_token_by_token() {
    // The boundary's own rhythm: `commit` on every streamed piece, then the
    // strip's `preview` capped to what an 80×24 terminal's live region can
    // reserve — driven over the exact token-sized pieces the dummy streams
    // (`stream::tokens`), so the boundaries land where a slow model's do. At
    // no step may a non-blank preview row already sit in scrollback (the
    // slow-stream duplicate-line shape, which at a few tokens a second stays
    // on screen long enough to read), and the capped preview must always be
    // the newest rows of the uncapped one (tail-follow, never the head).
    let doc = crate::stream::MARKDOWN_TOUR;
    let width = 80;
    let cap = 14; // an 80×24 screen less the status, gaps, box and footer
    let mut render = StreamRender::new();
    let mut committed: Vec<Vec<Row>> = Vec::new();
    let mut acc = String::new();
    let mut previewed_rows = 0usize;
    for piece in crate::stream::tokens(doc) {
        acc.push_str(&piece);
        committed.extend(render.commit(&acc, width).iter().map(styled));
        let full = render.preview(&acc, width, usize::MAX);
        let capped = render.preview(&acc, width, cap);
        assert!(capped.len() <= cap, "the cap bounds the strip");
        let tail: Vec<Vec<Row>> = full
            .iter()
            .skip(full.len().saturating_sub(cap))
            .map(styled)
            .collect();
        let capped_rows: Vec<Vec<Row>> = capped.iter().map(styled).collect();
        assert_eq!(
            capped_rows, tail,
            "the capped preview tail-follows at {acc:?}"
        );
        previewed_rows += capped.len();
        for row in &capped_rows {
            if row.iter().any(|(t, ..)| !t.trim().is_empty()) {
                assert!(
                    !committed.contains(row),
                    "preview row {row:?} is already in scrollback at {acc:?}"
                );
            }
        }
    }
    committed.extend(render.finish(&acc, width).iter().map(styled));
    let expected: Vec<Vec<Row>> = message_lines(Role::Assistant, doc, width)
        .iter()
        .map(styled)
        .collect();
    assert_eq!(
        committed, expected,
        "the token-paced stream reconstructs the tour"
    );
    assert!(
        previewed_rows > 0,
        "the strip previewed something along the way"
    );
}
