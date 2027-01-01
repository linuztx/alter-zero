//! The Ctrl+O transcript overlay and its cache
//! (`docs/rendering/tool-view-performance.md`, `docs/input/backtrack.md`).

use ratatui::crossterm::event::KeyCode;

use super::*;
use crate::app::Theme;
use crate::ui::theme::{
    QUEUED_INDENT, TOOL_VIEW_FOOTER_ROWS, TOOL_VIEW_TITLE, TOOL_VIEW_TITLE_ROWS, timestamp_color,
};
use crate::ui::transcript::scroll_into_view;
use crate::ui::wrap::cols;

#[test]
fn transcript_lines_interleaves_messages_and_full_tool_output_in_order() {
    let app = transcript_fixture();
    let texts: Vec<String> = transcript_lines(&app, 80)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    // User + both assistant segments are present (the new behaviour).
    assert!(texts.iter().any(|t| t == "❯ hello"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "● let me check"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "● all done"), "{texts:?}");
    // The tool's FULL output is present — every line, not collapsed.
    assert!(texts.iter().any(|t| t == "● Read(f)"));
    for needle in ["L1", "L2", "L3"] {
        assert!(texts.iter().any(|t| t.contains(needle)), "missing {needle}");
    }
    // …in the exact order they happened: user, text, tool+output, text.
    let pos = |needle: &str| texts.iter().position(|t| t.contains(needle)).unwrap();
    assert!(pos("hello") < pos("let me check"));
    assert!(pos("let me check") < pos("Read(f)"));
    assert!(pos("L3") < pos("all done"));
}

#[test]
fn whitespace_only_chunks_do_not_add_a_pager_entry() {
    let mut app = App::new();
    app.record_user_message("q");
    app.begin_stream();
    let mut cache = TranscriptCache::new();
    let before = cache.line_count(&app, 60);
    app.push_chunk("\n  ");
    assert_eq!(cache.line_count(&app, 60), before);
    assert_eq!(cache.entries(&app, 60).len(), 1);
    app.push_chunk("Hello");
    assert_eq!(cache.entries(&app, 60).len(), 2);
    assert_eq!(app.finish_stream().as_deref(), Some("\n  Hello"));
}

#[test]
fn transcript_lines_shows_the_in_progress_reply_and_running_tool() {
    // The live tail (not yet in history) is included so the view updates live.
    let mut app = App::new();
    app.record_user_message("q");
    app.begin_stream();
    app.push_chunk("partial answer");
    let texts: Vec<String> = transcript_lines(&app, 80)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert!(texts.iter().any(|t| t.contains("partial answer")));

    // Now a tool starts running (text flushed); it shows as running.
    app.flush_streaming_segment();
    app.start_tool("Bash", "ls", None);
    let texts: Vec<String> = transcript_lines(&app, 80)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert!(texts.iter().any(|t| t == "● Bash(ls)"));
    assert!(texts.iter().any(|t| t.to_lowercase().contains("running")));
}

#[test]
fn transcript_lines_list_the_queued_backlog_after_the_live_tail() {
    // The overlay shows the full live picture: entries still waiting in
    // the queue render after the live tail, styled exactly like the inline
    // strip's queued rows (two-space inset, ❯ user / red ! shell, a blank
    // dividing entries), so Ctrl+O never hides a queued message
    // (docs/input/queue.md).
    let mut app = App::new();
    app.record_user_message("q");
    app.begin_stream();
    app.push_chunk("partial");
    app.queued.push_back(batch(&["world"]));
    app.queued.push_back(QueuedTurn::Shell("ls".into()));
    let texts: Vec<String> = transcript_lines(&app, 80)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let pos = |needle: &str| {
        texts
            .iter()
            .position(|t| t.contains(needle))
            .unwrap_or_else(|| panic!("missing {needle}: {texts:?}"))
    };
    assert!(
        pos("partial") < pos("❯ world"),
        "queued after the live tail"
    );
    assert!(pos("❯ world") < pos("! ls"), "entries in queue order");
    assert_eq!(
        texts[pos("❯ world")],
        format!("{QUEUED_INDENT}❯ world"),
        "the inline strip's two-space inset user style"
    );
    assert_eq!(
        texts[pos("❯ world") + 1].trim(),
        "",
        "a blank divides the entries"
    );
}

#[test]
fn transcript_lines_when_empty_is_a_placeholder() {
    // Even an empty transcript opens with the header banner (the overlay
    // mirrors the inline conversation — docs/screen/header.md); the placeholder
    // sits under it, not lost.
    let app = App::new();
    let lines = transcript_lines(&app, 80);
    let chrome = header_lines(&app, 80).len() + 1; // banner + spacer
    assert!(
        plain(&lines[chrome]).to_lowercase().contains("nothing"),
        "{:?}",
        plain(&lines[chrome])
    );
}

#[test]
fn transcript_cache_reuses_the_build_while_scrolling_but_refreshes_on_change() {
    // The Ctrl+O scroll-perf fix: repeated draws with the same content (a
    // scroll only moves the viewport) must reuse the cached build, while any
    // real change — new history, a width change — rebuilds. Correctness is
    // that the cache always equals a fresh `transcript_lines`.
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();

    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    assert_eq!(cache.builds, 1, "first access builds");

    // Repeated accesses with unchanged state (scrolling) are cache hits.
    cache.line_count(&app, 80);
    cache.lines(&app, 80);
    cache.selection(&app, 80);
    assert_eq!(cache.builds, 1, "scrolling is a cache hit, not a rebuild");

    // A new message changes the content → one rebuild, still correct.
    app.record_user_message("a brand new question");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    assert_eq!(cache.builds, 2, "a history change rebuilds");

    // A width change (resize) also refreshes.
    assert_eq!(cache.lines(&app, 40), transcript_lines(&app, 40).as_slice());
    assert_eq!(cache.builds, 3, "a width change rebuilds");

    // clear() drops the cache so the next access rebuilds.
    cache.clear();
    cache.lines(&app, 40);
    assert_eq!(cache.builds, 1, "clear resets the build state");
}

#[test]
fn transcript_cache_rebuilds_as_a_running_bash_streams_output() {
    // The Ctrl+O overlay must show a running `bash` tool's output LIVE, not a
    // frozen snapshot: as the tool streams (`App::push_tool_output`), the
    // cache signature has to notice the front call's output growing so the
    // overlay rebuilds — and, since it tail-follows, scrolls the new output
    // into view (docs/tools/tool-streaming.md). Without the output length in the
    // signature the overlay would stay static: a single running call's queue
    // length and status don't change while it streams.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "make", None);
    let mut cache = TranscriptCache::new();
    let _ = cache.lines(&app, 80); // first build — the running cell, no output yet
    let builds = cache.builds;
    app.push_tool_output("compiling module_a\n");
    let lines = cache.lines(&app, 80).to_vec();
    assert!(
        cache.builds > builds,
        "the cache rebuilds when the running tool streams output"
    );
    assert!(
        lines
            .iter()
            .any(|l| plain(l).contains("compiling module_a")),
        "the overlay shows the newly streamed output: {:?}",
        lines.iter().map(plain).collect::<Vec<_>>()
    );
    // Each further chunk keeps it live and matches a fresh build.
    let builds = cache.builds;
    app.push_tool_output("compiling module_b\n");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    assert!(
        cache.builds > builds,
        "each streamed chunk refreshes the overlay"
    );
}

#[test]
fn transcript_cache_rebuilds_on_a_same_length_screen_redraw() {
    // A terminal session's progress bar redraws in place (45% → 46%): the
    // output's length does not move, so the call's revision must — or Ctrl+O
    // freezes on the first frame (docs/tools/interactive-shell.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "sudo pacman -Syy", None);
    app.push_tool_screen("", " extra  45%");
    let mut cache = TranscriptCache::new();
    let _ = cache.lines(&app, 80);
    app.push_tool_screen("", " extra  46%");
    let lines = cache.lines(&app, 80).to_vec();
    let texts: Vec<String> = lines.iter().map(plain).collect();
    assert!(
        texts.iter().any(|l| l.contains("46%")) && !texts.iter().any(|l| l.contains("45%")),
        "the overlay shows the redrawn row, once: {texts:?}"
    );
}

#[test]
fn transcript_cache_appends_new_items_without_rerendering_frozen_ones() {
    // The slow-Ctrl+O fix: the transcript build is O(history) with real
    // grammar highlighting (~hundreds of ms on a resumed session), so the
    // cache must render each committed item ONCE and only append — a new
    // item, a streamed chunk, or a reopen must never re-render the frozen
    // prefix. Correctness stays "equals a fresh full build".
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    let _ = cache.lines(&app, 80);
    let rendered = cache.item_renders;
    assert_eq!(
        rendered,
        app.history.len(),
        "the first build renders every item exactly once"
    );

    app.record_user_message("appended later");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    assert_eq!(
        cache.item_renders,
        rendered + 1,
        "a committed item renders once; the frozen prefix is reused"
    );

    let _ = cache.lines(&app, 80);
    assert_eq!(cache.item_renders, rendered + 1, "a scroll renders nothing");
}

#[test]
fn transcript_cache_streams_a_reply_without_rerendering_history() {
    // While a reply streams under the open overlay the signature changes
    // every chunk — the live tail must rebuild (the overlay follows the
    // stream) without paying the frozen prefix again.
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    let _ = cache.lines(&app, 80);
    let rendered = cache.item_renders;
    app.begin_stream();
    for chunk in ["stream", "ing 1", " and 2"] {
        app.push_chunk(chunk);
        assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    }
    assert_eq!(
        cache.item_renders, rendered,
        "streamed chunks re-render only the live tail, never the history"
    );
}

#[test]
fn transcript_cache_backtrack_selection_restyles_without_rerendering() {
    // The Esc-Esc preview reverses the highlighted user message's rows —
    // rows in the *frozen* prefix. Stepping the selection must restyle in
    // place (and un-restyle exactly, byte-for-byte) without re-rendering.
    let mut app = transcript_fixture();
    app.record_user_message("second question");
    let mut cache = TranscriptCache::new();
    let _ = cache.lines(&app, 80);
    let rendered = cache.item_renders;

    for selected in [Some(1), Some(0), None, Some(1)] {
        app.backtrack.selected = selected;
        assert_eq!(
            cache.lines(&app, 80),
            transcript_lines(&app, 80).as_slice(),
            "selection {selected:?} matches a fresh build"
        );
        assert_eq!(
            cache.selection(&app, 80),
            transcript_selection(&app, 80),
            "selection range {selected:?} matches a fresh build"
        );
    }
    assert_eq!(
        cache.item_renders, rendered,
        "restyling the selection never re-renders items"
    );
}

#[test]
fn transcript_cache_rebuilds_when_history_is_replaced_at_the_same_length() {
    // A pop + re-push (the interrupt-undo, then a new submission) can land
    // history back on the SAME length with different content — the length
    // signature alone would serve the stale build; the generation catches it.
    let mut app = App::new();
    app.record_user_message("first try");
    let mut cache = TranscriptCache::new();
    let _ = cache.lines(&app, 80);

    app.begin_stream();
    assert_eq!(
        app.interrupt_turn(0),
        Some(crate::app::InterruptedTurn::Undone),
        "the no-output interrupt undoes the submission"
    );
    app.record_user_message("second try");
    let lines = cache.lines(&app, 80).to_vec();
    assert_eq!(lines, transcript_lines(&app, 80), "no stale frozen rows");
    let all: String = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
    assert!(all.contains("second try"), "{all:?}");
    assert!(!all.contains("first try"), "{all:?}");
}

fn press(app: &mut App, code: KeyCode) {
    use ratatui::crossterm::event::{KeyEvent, KeyModifiers};
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// Open the Esc-Esc preview on the `ordinal`th user message (oldest = 0).
fn preview_message(app: &mut App, ordinal: usize) {
    press(app, KeyCode::Esc); // arm
    press(app, KeyCode::Esc); // preview at the newest
    assert!(app.backtrack.selected.is_some(), "the preview opened");
    app.backtrack.selected = Some(ordinal);
}

/// [`job_fixture`] between turns, where a rewind starts, and how many
/// messages it can go back to.
fn rewindable_fixture() -> (App, usize) {
    let mut app = job_fixture();
    app.end_turn(3);
    let users = app
        .history
        .iter()
        .filter(|item| matches!(item, HistoryItem::Message(m) if m.role.is_user()))
        .count();
    (app, users)
}

#[test]
fn a_rewind_keeps_the_rows_of_the_items_above_the_cut() {
    // A rewind threw away every rendered item, so the next preview (Esc Esc
    // again, to go one message further back) rendered the conversation from
    // its first item on the loop thread, 0.8 s for 200 turns. The items above
    // the cut are the ones that were rendered.
    let (_, users) = rewindable_fixture();
    for ordinal in 0..users {
        let (mut app, _) = rewindable_fixture();
        let mut cache = TranscriptCache::new();
        preview_message(&mut app, ordinal);
        let _ = cache.lines(&app, 80);
        let rendered = cache.item_renders;

        press(&mut app, KeyCode::Enter);
        assert!(
            cache.warm_jobs(&app, 80).is_empty(),
            "cut at message {ordinal}: every item left is rendered"
        );
        assert_eq!(
            cache.lines(&app, 80),
            transcript_lines(&app, 80).as_slice(),
            "cut at message {ordinal}: the page of the conversation as it is"
        );
        assert_eq!(
            cache.entries(&app, 80),
            transcript_page(&app, 80).entries.as_slice(),
            "cut at message {ordinal}: its entries"
        );
        assert_eq!(cache.selection(&app, 80), None);

        // The conversation goes on another way, and the preview with it.
        app.record_user_message("asked another way");
        if ordinal > 0 {
            app.input = TextArea::default();
            preview_message(&mut app, ordinal - 1);
        }
        assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
        assert_eq!(cache.selection(&app, 80), transcript_selection(&app, 80));
        assert_eq!(
            cache.item_renders,
            rendered + 1,
            "cut at message {ordinal}: only what was said since is rendered"
        );
    }
}

#[test]
fn a_rewind_drops_the_rows_of_the_note_its_message_came_with() {
    // The instructions a mode opens a turn on go with its message
    // (docs/llm/persistent-mode.md), so the cut is above that note, and what
    // is said next stands where it stood.
    let (mut app, users) = rewindable_fixture();
    let support = crate::llm::ReasoningSupport {
        can_persist: Some(true),
        ..crate::llm::ReasoningSupport::default()
    };
    app.set_thinking(Some((support, crate::llm::ThinkingMode::Off)));
    app.set_persistent(true);
    app.sync_mode_notes();
    app.record_user_message("watch the deploy");
    let mut cache = TranscriptCache::new();
    preview_message(&mut app, users);
    let _ = cache.lines(&app, 80);

    press(&mut app, KeyCode::Enter);
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    app.input = TextArea::default();
    app.record_user_message("watch the tests instead");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}

#[test]
fn a_rewind_hands_its_rebuild_the_replies_it_kept() {
    // The rebuild is the first to ask after the cut. What it kept is still
    // on the page, and so are the rows the next preview opens on.
    let (mut app, users) = rewindable_fixture();
    let mut cache = TranscriptCache::new();
    warm_through_jobs(&mut cache, &app, 80);
    preview_message(&mut app, users - 2);
    let _ = cache.lines(&app, 80);
    press(&mut app, KeyCode::Enter);

    let before = crate::ui::assistant::fed_lines();
    let replies = cache.reply_rows(&app, 80);
    let plain = Rebuild {
        history: &app.history,
        streaming: None,
        width: 80,
        max_rows: 10_000,
        paths: app.path_display(),
        verbose: true,
        replies: None,
    };
    let asked = Rebuild {
        replies: replies.as_ref(),
        ..plain
    };
    let (rows, _) = repaint_screen(&asked, &mut StreamRender::new(), 10_000);
    let fed = crate::ui::assistant::fed_lines() - before;
    assert_eq!(fed, 0, "lines of the replies above the cut rendered again");
    let (rendered, _) = repaint_screen(&plain, &mut StreamRender::new(), 10_000);
    assert_eq!(rows, rendered);
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    assert_eq!(cache.item_renders, 0);
}

#[test]
fn the_page_can_be_cut_back_to_any_item() {
    // Wherever the cut falls — between a `!` command and its output too,
    // where the walk holds the header back for the output that follows — the
    // page left is the one a build of those items alone gives.
    let whole = job_fixture();
    let split = whole
        .history
        .iter()
        .position(|item| matches!(item, HistoryItem::Tool(tool) if tool.shell))
        .expect("the fixture runs a ! command");
    for kept in 0..=whole.history.len() {
        let mut cache = TranscriptCache::new();
        let _ = cache.lines(&whole, 80);
        let rendered = cache.item_renders;
        let mut cut = job_fixture();
        cut.history.truncate(kept);
        cache.keep_items(&cut.history, kept);
        assert_eq!(
            cache.lines(&cut, 80),
            transcript_lines(&cut, 80).as_slice(),
            "cut back to {kept} items"
        );
        assert_eq!(
            cache.entries(&cut, 80),
            transcript_page(&cut, 80).entries.as_slice(),
            "cut back to {kept} items"
        );
        assert_eq!(cache.item_renders, rendered, "nothing rendered again");
        if kept == split {
            // The output comes back under the header it was cut from.
            assert_eq!(cache.lines(&whole, 80), transcript_lines(&whole, 80));
            assert_eq!(
                cache.entries(&whole, 80),
                transcript_page(&whole, 80).entries.as_slice()
            );
        }
    }
}

#[test]
fn transcript_cache_warm_prebuilds_so_the_open_renders_nothing() {
    // The loop warms the cache at the boundary (after a /resume load, after
    // each commit) so pressing Ctrl+O finds every item already rendered —
    // the open then only assembles the live tail.
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    cache.warm(&app, 80);
    let rendered = cache.item_renders;
    assert_eq!(rendered, app.history.len(), "warm renders every item");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    assert_eq!(cache.item_renders, rendered, "the open renders no items");

    // A /resume swaps the whole history: the next warm rebuilds it.
    let loaded: Vec<HistoryItem> = transcript_fixture().history.clone();
    app.load_session(loaded);
    cache.warm(&app, 80);
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());

    // A width-only mismatch (a resize while the overlay is closed) defers:
    // warm must NOT burn a full rebuild per resize event…
    let rendered = cache.item_renders;
    cache.warm(&app, 40);
    assert_eq!(cache.item_renders, rendered, "warm skips a width change");
    // …the next real access (the overlay opening at the new width) pays it.
    assert_eq!(cache.lines(&app, 40), transcript_lines(&app, 40).as_slice());
}

#[test]
fn compact_transcript_paints_every_viewport_without_expanding_history() {
    let mut app = transcript_fixture();
    app.begin_stream();
    app.start_tool("Write", "tasks.tsx", None);
    let code = "const task = <button title=\"你好 👩‍💻\">Done</button>;\n".repeat(80);
    app.end_tool(&crate::llm::tools::write_report("tasks.tsx", &code), true);
    app.push_chunk("A [link](https://example.com) and **a live reply**.");
    let mut cache = TranscriptCache::new();
    for theme in [Theme::default(), Theme::Ansi, Theme::Dracula] {
        with_theme(theme, || {
            for width in [1, 17, 80, 120] {
                cache.warm(&app, width);
                let page = transcript_page(&app, width);
                for height in [1, 3, 4, 12, 40] {
                    for scroll in [0, 5, page.lines.len() / 2, usize::MAX] {
                        app.tool_scroll = scroll;
                        let mut expected = buffer(width, height);
                        render_tool_view(expected.area, &mut expected, &app, &page);
                        let mut actual = buffer(width, height);
                        cache.render(actual.area, &mut actual, &app);
                        assert_eq!(actual, expected, "{width}x{height}, scroll {scroll}");
                        assert!(cache.expanded.is_none(), "paging keeps only compact rows");
                    }
                }
            }
        });
    }
    cache.warm(&app, 120);
    let rendered = cache.item_renders;
    let mut actual = buffer(120, 40);
    cache.render(actual.area, &mut actual, &app);
    assert_eq!(
        cache.item_renders, rendered,
        "scrolling keeps the warm prefix"
    );
}

#[test]
fn compact_transcript_backtrack_and_owned_access_keep_the_same_rows() {
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    // A compatibility caller can still request every independently owned row.
    cache.lines(&app, 80);
    assert!(cache.expanded.is_some());
    for selected in [Some(0), None] {
        app.backtrack.selected = selected;
        let mut expected = buffer(80, 24);
        render_tool_view(
            expected.area,
            &mut expected,
            &app,
            &transcript_page(&app, 80),
        );
        let mut actual = buffer(80, 24);
        cache.render(actual.area, &mut actual, &app);
        assert_eq!(actual, expected);
        assert!(cache.expanded.is_none(), "the pager releases owned rows");
    }
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80));
    app.record_user_message("appended after owned access");
    cache.warm(&app, 80);
    assert!(cache.expanded.is_none(), "a commit invalidates owned rows");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80));
}

#[test]
fn render_tool_view_shows_the_title_messages_and_full_output() {
    let app = transcript_fixture();
    let mut buf = buffer(40, 24);
    let page = transcript_page(&app, buf.area.width);
    render_tool_view(buf.area, &mut buf, &app, &page);
    let all: String = (0..24)
        .map(|y| row(&buf, y, 40))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains(TOOL_VIEW_TITLE), "title present: {all:?}");
    assert!(
        all.contains(env!("CARGO_PKG_VERSION")),
        "the header banner opens the transcript: {all:?}"
    );
    assert!(all.contains("hello"), "user message shown: {all:?}");
    assert!(
        all.contains("let me check") && all.contains("all done"),
        "{all:?}"
    );
    assert!(all.contains("Read(f)"), "{all:?}");
    assert!(
        all.contains("L1") && all.contains("L2"),
        "full output: {all:?}"
    );
}

#[test]
fn render_tool_view_paints_the_codex_pager_chrome() {
    // The overlay is codex's Ctrl+T transcript pager: a slash-tiled dim
    // title row, the scrolling body, a `─` separator carrying the scroll
    // percentage right-aligned one dash in from the edge, two dim key-hint
    // rows, and a final blank row.
    let app = transcript_fixture();
    let mut buf = buffer(40, 24);
    let page = transcript_page(&app, buf.area.width);
    render_tool_view(buf.area, &mut buf, &app, &page);
    let header = row(&buf, 0, 40);
    assert!(
        header.starts_with("/ T R A N S C R I P T / / "),
        "the title overlays the slash tiling: {header:?}"
    );
    // body rows 1..=19, then the separator at 24 - 4.
    let sep = row(&buf, 20, 40);
    assert!(sep.starts_with('─'), "{sep:?}");
    assert!(
        sep.contains(" 100% "),
        "everything fits → pinned at 100%: {sep:?}"
    );
    assert!(sep.ends_with('─'), "one dash right of the percent: {sep:?}");
    // The first hint row is Ctrl+D's, in its order: the entry step second,
    // so a 40-column pager keeps both its own keys (docs/rendering/transcript-navigation.md).
    let hints = row(&buf, 21, 40);
    assert!(
        hints.contains("to scroll") && hints.contains("←/→ prev/next entry"),
        "{hints:?}"
    );
    assert!(
        row(&buf, 22, 40).contains("q/esc/ctrl+o to quit"),
        "{:?}",
        row(&buf, 22, 40)
    );
    assert_eq!(row(&buf, 23, 40).trim(), "", "a blank final row");
}

#[test]
fn render_tool_view_fills_rows_below_the_content_with_tildes() {
    // Body rows past the transcript's end read `~` (codex's pager, vi-style).
    let mut app = App::new();
    app.record_user_message("hi");
    let mut buf = buffer(40, 24);
    let page = transcript_page(&app, buf.area.width);
    render_tool_view(buf.area, &mut buf, &app, &page);
    // Content is the banner chrome + two lines (message + spacer) in a
    // 19-row body: the rows after it are filler.
    let chrome = header_lines(&app, 40).len() + 1;
    let msg_row = 1 + chrome as u16;
    assert!(
        row(&buf, msg_row, 40).contains("❯ hi"),
        "{:?}",
        row(&buf, msg_row, 40)
    );
    for y in (msg_row + 2)..=19 {
        assert_eq!(row(&buf, y, 40).trim_end(), "~", "row {y} is filler");
    }
}

#[test]
fn render_tool_view_separator_tracks_the_scroll_position() {
    // 0% at the top, 100% at the bottom — codex's pager percentage.
    let mut app = App::new();
    app.start_tool("Read", "f", None);
    let output = (0..20)
        .map(|i| format!("line{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.end_tool(&output, true);
    let mut buf = buffer(40, 12);
    let page = transcript_page(&app, buf.area.width);
    render_tool_view(buf.area, &mut buf, &app, &page);
    assert!(row(&buf, 8, 40).contains(" 0% "), "{:?}", row(&buf, 8, 40));

    app.tool_scroll = usize::MAX; // pinned to the bottom (clamped)
    let mut buf = buffer(40, 12);
    let page = transcript_page(&app, buf.area.width);
    render_tool_view(buf.area, &mut buf, &app, &page);
    assert!(
        row(&buf, 8, 40).contains(" 100% "),
        "{:?}",
        row(&buf, 8, 40)
    );
}

#[test]
fn render_tool_view_scrolls_past_the_top() {
    let mut app = App::new();
    app.start_tool("Read", "f", None);
    let output = (0..20)
        .map(|i| format!("line{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.end_tool(&output, true);
    app.view = crate::app::View::ToolOutput;
    app.tool_scroll = 9;
    let mut buf = buffer(40, 8);
    let page = transcript_page(&app, buf.area.width);
    render_tool_view(buf.area, &mut buf, &app, &page);
    let all: String = (0..8)
        .map(|y| row(&buf, y, 40))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !all.contains("line0"),
        "scrolled past the first line: {all:?}"
    );
    assert!(all.contains("line"), "still shows some output: {all:?}");
}

#[test]
fn tool_view_max_scroll_is_total_lines_minus_the_body() {
    let app = transcript_fixture();
    let total = transcript_lines(&app, 40).len();
    let screen_h = 10u16;
    let body = (screen_h - TOOL_VIEW_TITLE_ROWS - TOOL_VIEW_FOOTER_ROWS) as usize;
    assert_eq!(
        tool_view_max_scroll(&app, 40, screen_h),
        total.saturating_sub(body)
    );
}

#[test]
fn transcript_puts_the_user_stamp_on_its_own_line_bottom_right() {
    let mut app = App::new();
    app.history = stamped_history();
    let width = 60u16;
    let texts: Vec<String> = transcript_lines(&app, width).iter().map(plain).collect();

    let header = texts
        .iter()
        .position(|t| t.trim_end() == "❯ hi")
        .expect("the user header carries no stamp");
    assert_eq!(
        texts[header + 1].trim_end(),
        "",
        "a blank row separates the message from its stamp"
    );
    let stamp = &texts[header + 2];
    assert_eq!(stamp.trim(), STAMP, "the stamp sits alone on its own line");
    assert_eq!(
        cols(stamp),
        width as usize,
        "the stamp is flush to the right edge: {stamp:?}"
    );
}

#[test]
fn transcript_styles_the_user_stamp_dim() {
    let mut app = App::new();
    app.history = stamped_history();
    let stamp_line = transcript_lines(&app, 60)
        .into_iter()
        .find(|l| plain(l).trim() == STAMP)
        .expect("the user stamp line");
    let stamp_span = stamp_line
        .spans
        .iter()
        .find(|s| s.content.contains(STAMP))
        .expect("the stamp span");
    assert_eq!(stamp_span.style.fg, Some(timestamp_color()));
}

#[test]
fn transcript_omits_the_stamp_line_for_an_empty_user_stamp() {
    // No clock injected (the unit-test default) → no stamp line, no extra
    // blank under the user message.
    let mut app = App::new();
    app.history = vec![msg(Role::User, "hi"), msg(Role::Assistant, "hello")];
    assert_eq!(transcript_body(&app, 60), vec!["❯ hi", "", "● hello", ""]);
}

#[test]
fn the_tool_view_renders_a_shell_cell_headerless_with_full_output() {
    // In the Ctrl+O transcript the shell cell shows its `! ls` dark header
    // (the Role::Shell message) and the FULL output under `⎿` — no `● ls`
    // bullet, and uncapped (this is the expand view).
    let mut app = App::new();
    let output = ('a'..='f')
        .map(|c| c.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let mut t = tool("ls", "", ToolStatus::Ok, &output);
    t.shell = true;
    app.history = vec![
        HistoryItem::Message(Message {
            role: Role::Shell,
            text: "ls".to_string(),
            timestamp: String::new(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        }),
        HistoryItem::Tool(t),
    ];
    let texts: Vec<String> = transcript_lines(&app, 60)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert!(
        texts.contains(&"! ls".to_string()),
        "dark header: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.starts_with("● ls")),
        "no bullet header in the overlay: {texts:?}"
    );
    assert!(texts.contains(&"  ⎿  a".to_string()), "{texts:?}");
    assert!(
        texts.contains(&"     f".to_string()),
        "every output line, uncapped: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("ctrl+o to expand")),
        "no truncation hint in the expand view: {texts:?}"
    );
}

#[test]
fn transcript_lines_keep_the_shell_cell_flush() {
    // The Ctrl+O transcript renders the same shell cell as the inline view
    // (docs/input/shell-command.md): no blank spacer between the `! pwd` header
    // and its `⎿` output either.
    let mut t = tool("pwd", "", ToolStatus::Ok, "/home");
    t.shell = true;
    let mut app = App::new();
    app.history = vec![
        HistoryItem::Message(Message {
            role: Role::Shell,
            text: "pwd".to_string(),
            timestamp: String::new(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        }),
        HistoryItem::Tool(t),
    ];
    assert_eq!(transcript_body(&app, 40), vec!["! pwd", "  ⎿  /home", ""]);
}

#[test]
fn the_running_shell_transcript_sits_flush_under_its_header() {
    // The live tail too: while a `!` command runs, its committed header is
    // the last history item and the running tool renders flush below it.
    let mut app = App::new();
    app.begin_shell("sleep 5");
    let texts: Vec<String> = transcript_lines(&app, 40)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let header = texts
        .iter()
        .position(|t| t == "! sleep 5")
        .expect("the shell header is in the transcript");
    assert_eq!(
        texts[header + 1],
        "  ⎿  Running…",
        "no blank between the header and the running peek: {texts:?}"
    );
}

#[test]
fn a_backend_tool_keeps_its_transcript_spacing() {
    // Only the shell cell is flush — a backend tool still gets the blank
    // spacer after the preceding message, as today.
    let app = transcript_fixture();
    let texts: Vec<String> = transcript_lines(&app, 80)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let msg = texts.iter().position(|t| t == "● let me check").unwrap();
    assert_eq!(texts[msg + 1], "", "blank spacer after the message");
    assert_eq!(texts[msg + 2], "● Read(f)", "then the tool header");
}

#[test]
fn transcript_reverses_the_selected_user_message() {
    let mut app = backtrack_app();
    app.backtrack.selected = Some(0);
    let lines = transcript_lines(&app, 40);
    let range = transcript_selection(&app, 40).expect("a selection range");
    assert!(
        plain(&lines[range.start]).contains("first"),
        "the range points at the selected message"
    );
    for (i, line) in lines.iter().enumerate() {
        let reversed = line.style.add_modifier.contains(Modifier::REVERSED);
        assert_eq!(
            reversed,
            range.contains(&i),
            "only the highlighted rows are reversed (row {i})"
        );
    }
}

#[test]
fn transcript_selection_follows_the_stepped_ordinal() {
    let mut app = backtrack_app();
    app.backtrack.selected = Some(1);
    let lines = transcript_lines(&app, 40);
    let range = transcript_selection(&app, 40).expect("a selection range");
    assert!(plain(&lines[range.start]).contains("second"));
}

#[test]
fn transcript_without_a_selection_reverses_nothing() {
    let app = backtrack_app();
    assert!(transcript_selection(&app, 40).is_none());
    for line in transcript_lines(&app, 40) {
        assert!(!line.style.add_modifier.contains(Modifier::REVERSED));
    }
}

#[test]
fn scroll_into_view_moves_only_when_the_target_is_off_screen() {
    // Above the window: scroll up to its top. Below: down just enough.
    // Visible: stay put. Taller than the window: show its top.
    assert_eq!(scroll_into_view(10, &(2..4), 5), 2, "above → its top");
    assert_eq!(scroll_into_view(0, &(8..10), 5), 5, "below → just enough");
    assert_eq!(scroll_into_view(2, &(3..6), 5), 2, "visible → unchanged");
    assert_eq!(scroll_into_view(0, &(4..20), 5), 4, "tall → its top");
}

#[test]
fn backtrack_scroll_targets_the_highlight() {
    let mut app = backtrack_app();
    app.backtrack.selected = Some(0);
    app.tool_scroll = 50; // scrolled far past the first message
    let scroll = backtrack_scroll(&app, 40, 24).expect("a scroll decision");
    let range = transcript_selection(&app, 40).unwrap();
    assert_eq!(scroll, range.start, "scrolls back up to the highlight");
    assert!(
        backtrack_scroll(&App::new(), 40, 24).is_none(),
        "no selection, no decision"
    );
}

#[test]
fn tool_view_hints_swap_while_previewing() {
    let mut app = backtrack_app();
    let mut buf = buffer(80, 16);
    let page = transcript_page(&app, buf.area.width);
    render_tool_view(buf.area, &mut buf, &app, &page);
    let idle: String = (0..16).map(|y| row(&buf, y, 80)).collect();
    // backtrack_app is idle with targets, so Esc would begin the preview —
    // the closing hint says so instead of promising a quit
    // (the_quit_hint_tells_the_truth_about_esc covers every state).
    assert!(
        idle.contains("q/ctrl+o to quit") && idle.contains("esc to edit prev"),
        "normal pager hints: {idle:?}"
    );

    app.backtrack.selected = Some(1);
    let mut buf = buffer(80, 16);
    let page = transcript_page(&app, buf.area.width);
    render_tool_view(buf.area, &mut buf, &app, &page);
    let preview: String = (0..16)
        .map(|y| row(&buf, y, 80))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        preview.contains("enter to edit message"),
        "backtrack hints while previewing: {preview:?}"
    );
    assert!(
        !preview.contains("q/esc/ctrl+o to quit"),
        "the quit hint made way: {preview:?}"
    );
}

#[test]
fn conversation_and_transcript_walks_render_background_notices() {
    let mut app = App::new();
    app.history
        .push(HistoryItem::Background(bg_notice(Some(0), false)));
    let inline: Vec<String> = conversation_lines(&app.history, 80, &PathDisplay::VERBATIM, true)
        .iter()
        .map(plain)
        .collect();
    assert!(
        inline.iter().any(|l| l.contains("completed (exit code 0)")),
        "the inline repaint shows the notice: {inline:?}"
    );
    let transcript: Vec<String> = transcript_lines(&app, 80).iter().map(plain).collect();
    assert!(
        transcript
            .iter()
            .any(|l| l.contains("completed (exit code 0)")),
        "the Ctrl+O transcript shows the notice: {transcript:?}"
    );
}

#[test]
fn the_agent_view_overlays_show_the_agents_transcript_and_context() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Fetch Warsaw", false)]);
    for event in [
        crate::stream::StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "curl wttr.in".into(),
            detail: None,
            arguments: None,
        },
        crate::stream::StreamEvent::ToolEnd {
            output: "+19°C".into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        },
    ] {
        app.apply_agent_event("a1", &event);
    }
    assert!(
        agent_transcript_lines(&app, 80).is_none(),
        "no agent view — the main cache path renders"
    );
    app.open_agent_view("a1");
    let texts: Vec<String> = agent_transcript_lines(&app, 80)
        .expect("the agent view has its own transcript")
        .iter()
        .map(plain)
        .collect();
    assert!(
        texts.iter().any(|t| t.contains("task?")),
        "the prompt shows"
    );
    assert!(texts.iter().any(|t| t.starts_with("● Bash(curl wttr.in)")));
    assert!(texts.iter().any(|t| t.contains("+19°C")));
    // A settled turn shows the agent's own `{verb} for Ns · tokens` receipt —
    // the summary the settle records renders here and in the session view's
    // rebuild alike (docs/agents/agent-tool.md), its verb the past tense of the one
    // the view's line wore: 59 s in, the second (docs/screen/status-indicator.md).
    app.set_agent_runtime("a1", Duration::from_secs(59));
    for event in [
        crate::stream::StreamEvent::Usage(crate::stream::TokenUsage {
            input: 6000,
            output: 100,
            cached: 2800,
            ..crate::stream::TokenUsage::default()
        }),
        crate::stream::StreamEvent::StreamDone,
    ] {
        app.apply_agent_event("a1", &event);
    }
    let texts: Vec<String> = agent_transcript_lines(&app, 80)
        .expect("the settled agent still renders")
        .iter()
        .map(plain)
        .collect();
    assert!(
        texts
            .iter()
            .any(|t| t == "✻ Percolated for 59s · 6.1k tokens (2.8k cached)"),
        "the turn summary lands on the agent transcript: {texts:?}"
    );
    // Ctrl+D derives the *agent's* context: its prompt is the user entry.
    let ctx: Vec<String> = context_lines(&app, 80).iter().map(plain).collect();
    assert!(ctx.iter().any(|t| t.contains("task?")), "{ctx:?}");
    assert!(
        ctx.iter().any(|t| t.contains("→ bash(")),
        "the agent's tool call replays: {ctx:?}"
    );
}

/// The transcript rows *after* the banner chrome (banner + spacer),
/// trimmed — for tests asserting on the conversation walk itself (the
/// banner atop it has its own tests).
fn transcript_body(app: &App, width: u16) -> Vec<String> {
    let chrome = header_lines(app, width).len() + 1;
    transcript_lines(app, width)
        .iter()
        .skip(chrome)
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

#[test]
fn the_quit_hint_tells_the_truth_about_esc() {
    // Esc closes the overlay ONLY when there is nothing to backtrack to, a
    // turn is running, or an agent view is up; idle with a previous user
    // message it *begins* the edit-previous preview instead
    // (docs/input/backtrack.md). The closing hint used to promise
    // `q/esc/ctrl+o to quit` in that state too — the reported surprise:
    // "I tried to exit with Esc and got edit-previous-message". The row now
    // tells the truth per state, driven by the same predicate the key
    // handler uses (`App::overlay_esc_backtracks`).
    let hint_row = |app: &App| {
        let mut buf = buffer(60, 12);
        let page = transcript_page(app, 60);
        render_tool_view(buf.area, &mut buf, app, &page);
        row(&buf, 10, 60) // sep at 8, keys at 9, the closing hint at 10
    };
    // Idle with a previous user message: Esc edits, and the hint says so.
    let app = backtrack_app();
    assert!(app.overlay_esc_backtracks());
    let hint = hint_row(&app);
    assert!(
        hint.contains("q/ctrl+o to quit") && hint.contains("esc to edit prev"),
        "{hint:?}"
    );
    assert!(
        !hint.contains("q/esc/ctrl+o"),
        "esc is no longer promised as a quit key: {hint:?}"
    );
    // No previous user message: Esc quits, the classic hint stands.
    let empty = App::new();
    assert!(!empty.overlay_esc_backtracks());
    assert!(
        hint_row(&empty).contains("q/esc/ctrl+o to quit"),
        "{:?}",
        hint_row(&empty)
    );
    // Mid-turn Esc quits the overlay too (no preview over a running turn) —
    // transcript_fixture never ends its turn, so it is exactly that state.
    let streaming = transcript_fixture();
    assert!(streaming.turn_active() && !streaming.overlay_esc_backtracks());
    assert!(
        hint_row(&streaming).contains("q/esc/ctrl+o to quit"),
        "{:?}",
        hint_row(&streaming)
    );
    // An open inline modal quits too, even though the session is idle with a
    // target. Ctrl+O reaches *through* a permission prompt (docs/tools/permissions.md),
    // and a BACKGROUND agent's request arrives with no turn in flight — so the
    // `turn_active` clause above never covered it, and an Esc that armed the
    // preview would offer to truncate the history a parked tool thread is
    // still waiting on. The hint and the key read the same `modal_open`.
    let mut asking = backtrack_app();
    asking.open_permission(crate::permission::PermissionRequest {
        id: "p1".to_string(),
        kind: crate::permission::PermissionKind::Bash,
        target: "rm -rf /".to_string(),
        body: String::new(),
        detail: None,
        agent: Some("explorer".to_string()),
        agent_id: None,
        why_asked: None,
        skill: None,
    });
    assert!(!asking.turn_active(), "a background agent's request: idle");
    assert!(!asking.overlay_esc_backtracks());
    assert!(
        hint_row(&asking).contains("q/esc/ctrl+o to quit"),
        "{:?}",
        hint_row(&asking)
    );
    // An active preview swaps in the backtrack keys (unchanged).
    let mut preview = backtrack_app();
    preview.backtrack.selected = Some(0);
    assert!(
        hint_row(&preview).contains("enter to edit message"),
        "{:?}",
        hint_row(&preview)
    );
}

// --- the mid-turn queue in the transcript view (docs/input/queue.md) ---

#[test]
fn the_transcript_shows_a_message_waiting_for_the_running_turn() {
    // The Ctrl+O view never hides a pending message — and a message handed to
    // the running turn is pending exactly like a queued follow-up.
    let mut app = App::new();
    app.record_user_message("go");
    app.begin_stream();
    app.push_chunk("working");
    app.steered.push_back("also check the tests".into());
    let mut cache = TranscriptCache::default();
    let text = cache
        .lines(&app, 40)
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("❯ also check the tests"),
        "the pending message is missing from the transcript:\n{text}"
    );
}

#[test]
fn queueing_a_message_invalidates_the_transcript_cache() {
    // The signature has to see it: pushing onto `steered` changes no history
    // length and no tool queue, so a cache keyed only on those would show a
    // frozen page until something else moved.
    let mut app = App::new();
    app.record_user_message("go");
    app.begin_stream();
    app.push_chunk("working");
    let mut cache = TranscriptCache::default();
    let before = cache
        .lines(&app, 40)
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!before.contains("❯ later"));
    app.steered.push_back("later".into());
    let after = cache
        .lines(&app, 40)
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        after.contains("❯ later"),
        "the cache did not refresh when a message was queued:\n{after}"
    );
}

#[test]
fn an_agent_transcript_shows_that_agents_pending_message() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Fetch Manila weather", false)]);
    app.queue_agent_chat("a1", "also add Elixir");
    app.open_agent_view("a1");
    let lines = agent_transcript_lines(&app, 40).expect("the agent view is open");
    let text = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
    assert!(
        text.contains("❯ also add Elixir"),
        "the agent's pending message is missing from its transcript:\n{text}"
    );
}

#[test]
fn an_agent_transcript_shows_its_tab_follow_ups_too() {
    // A Tab follow-up is a pending message like any other, so the Ctrl+O view
    // must not hide it either (`docs/input/queue.md`) — and it is the only pending
    // set here, so a gate that asked about the steered rows alone would.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Fetch Manila weather", false)]);
    app.open_agent_view("a1");
    app.queue_agent_followup("and then Elixir");
    let lines = agent_transcript_lines(&app, 40).expect("the agent view is open");
    let text = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
    assert!(
        text.contains("❯ and then Elixir"),
        "the agent's queued follow-up turn is missing from its transcript:\n{text}"
    );
}

#[test]
fn the_cache_re_renders_its_frozen_prefix_when_the_theme_changes() {
    // A committed item's rows carry their colours, so the frozen prefix is
    // pinned on the active theme too: a `/theme` switch re-renders every
    // item in the new palette rather than serving the old rows
    // (`docs/rendering/theme.md`).
    use crate::app::Theme;
    use crate::ui::palette::{palette_of, with_theme};
    let app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    let bullet = |lines: &[Line<'static>]| {
        lines
            .iter()
            .find(|l| plain(l).contains("Read("))
            .expect("the tool header")
            .spans[0]
            .style
            .fg
    };
    let mocha = bullet(cache.lines(&app, 80));
    assert_eq!(mocha, Some(palette_of(Theme::Mocha).success));
    let dracula = with_theme(Theme::Dracula, || bullet(cache.lines(&app, 80)));
    assert_eq!(
        dracula,
        Some(palette_of(Theme::Dracula).success),
        "the frozen prefix re-rendered in the new theme"
    );
    assert_eq!(bullet(cache.lines(&app, 80)), mocha, "…and back");
}

#[test]
fn ctrl_o_shows_a_streaming_write_whole_and_follows_it() {
    // The transcript shows everything live — a file being written included,
    // every line of it, refreshed as each piece lands (docs/tools/write-streaming.md).
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&crate::stream::ToolCallFragment {
        index: 0,
        name: "write".to_string(),
        arguments: r#"{"file_path":"a.py","content":"first\nsecond\n"#.to_string(),
    });
    let mut cache = TranscriptCache::new();
    let texts: Vec<String> = cache.lines(&app, 80).iter().map(plain).collect();
    assert!(texts.iter().any(|row| row == "● Write(a.py)"), "{texts:#?}");
    assert!(
        texts.iter().any(|row| row.ends_with("1 first")),
        "{texts:#?}"
    );
    app.push_tool_call_fragment(&crate::stream::ToolCallFragment {
        index: 0,
        name: String::new(),
        arguments: r#"third\n"#.to_string(),
    });
    let texts: Vec<String> = cache.lines(&app, 80).iter().map(plain).collect();
    assert!(
        texts.iter().any(|row| row.ends_with("3 third")),
        "a new piece refreshes the overlay: {texts:#?}"
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}

#[test]
fn ctrl_o_shows_a_queued_writes_whole_file() {
    let mut app = App::new();
    app.begin_stream();
    let content: String = (1..=14).map(|i| format!("row {i}\n")).collect();
    let arguments = serde_json::json!({ "file_path": "a.py", "content": content }).to_string();
    app.push_tool_call_fragment(&crate::stream::ToolCallFragment {
        index: 0,
        name: "write".to_string(),
        arguments,
    });
    app.start_tool_batch(&[crate::stream::ToolCallSummary {
        name: "Write".to_string(),
        args: "a.py".to_string(),
    }]);
    let texts: Vec<String> = transcript_lines(&app, 80).iter().map(plain).collect();
    assert!(texts.iter().any(|row| row == "  ⎿  Waiting…"), "{texts:#?}");
    assert!(
        texts.iter().any(|row| row.ends_with("14 row 14")),
        "every line, past the inline peek: {texts:#?}"
    );
}

// --- rendering off the loop thread (`docs/performance/input-latency.md`) ---

/// A history with every shape the entry walk tells apart: messages, a tool
/// cell, a `!` command (header and output, one cell), a file cell, a
/// receipt — and more items than one window of jobs.
pub(super) fn job_fixture() -> App {
    let mut app = transcript_fixture();
    app.begin_shell("ls -la");
    app.end_tool("a\nb", true);
    app.finish_stream();
    for i in 0..TRANSCRIPT_WARM_WINDOW {
        app.record_user_message(&format!("question {i}"));
        app.begin_stream();
        app.start_tool("Write", "tasks.rs", None);
        let code = format!("fn task_{i}() -> u32 {{\n    {i}\n}}\n");
        app.end_tool(&crate::llm::tools::write_report("tasks.rs", &code), true);
        app.push_chunk("A [link](https://example.com) and `code`.");
        app.finish_stream();
    }
    // A reply of every block kind, its rows put down one at a time: blank
    // rows between blocks, a table that renders only once it closes, and a
    // fence left open over blank lines — which are content there, where the
    // blank rows a reply otherwise ends on are dropped.
    for reply in [
        crate::stream::MARKDOWN_TOUR,
        "text\n\n| a | b |\n| - | - |\n| 1 | 2 |",
        "ends on blank lines\n\n\n",
        "```rust\nlet open = 1;\n\n\n",
        "```\n```",
    ] {
        app.record_user_message("next");
        app.begin_stream();
        app.push_chunk(reply);
        app.finish_stream();
    }
    app
}

/// Run the job pipeline to its end on this thread: hand out, render, accept.
pub(super) fn warm_through_jobs(cache: &mut TranscriptCache, app: &App, width: u16) -> usize {
    let mut accepted = 0;
    loop {
        let jobs = cache.warm_jobs(app, width);
        if jobs.is_empty() {
            return accepted;
        }
        for job in jobs {
            assert!(cache.accept(job.run()), "an in-order result is accepted");
            accepted += 1;
        }
    }
}

#[test]
fn a_job_renders_an_item_exactly_as_the_cache_would() {
    // The loop's stall: every committed item was rendered — a whole file
    // through the grammar — at the loop bottom, a keystroke waiting behind
    // it. The same rows now come from jobs; the loop only splices them.
    let app = job_fixture();
    let mut cache = TranscriptCache::new();
    let accepted = warm_through_jobs(&mut cache, &app, 80);
    assert_eq!(accepted, app.history.len(), "every item, once");
    assert_eq!(
        cache.item_renders, 0,
        "nothing was rendered on the cache's own thread"
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    assert_eq!(
        cache.entries(&app, 80),
        transcript_page(&app, 80).entries.as_slice(),
        "the entries a from-scratch build records"
    );
    assert_eq!(cache.item_renders, 0, "the open rendered no item either");
}

#[test]
fn jobs_are_handed_out_once_a_window_at_a_time() {
    let app = job_fixture();
    assert!(app.history.len() > TRANSCRIPT_WARM_WINDOW + 2);
    let mut cache = TranscriptCache::new();
    let mut jobs = cache.warm_jobs(&app, 80);
    assert_eq!(jobs.len(), TRANSCRIPT_WARM_WINDOW, "one window");
    assert!(
        cache.warm_jobs(&app, 80).is_empty(),
        "nothing is handed out twice, and the window is full"
    );
    // Two come back: two more go out.
    let rest = jobs.split_off(2);
    for job in jobs {
        assert!(cache.accept(job.run()));
    }
    assert_eq!(cache.warm_jobs(&app, 80).len(), 2);
    drop(rest);
}

#[test]
fn a_result_from_before_a_reset_is_refused() {
    let mut app = job_fixture();
    let mut cache = TranscriptCache::new();
    let stale = cache.warm_jobs(&app, 80);
    let epoch = cache.epoch();
    assert!(stale.iter().all(|job| job.epoch() == epoch));

    // A resize: the prefix is re-keyed at once, and the old width's rows
    // must never be spliced into it.
    let fresh = cache.warm_jobs(&app, 40);
    assert!(cache.epoch() > epoch, "a reset is a new epoch");
    assert_eq!(fresh.len(), TRANSCRIPT_WARM_WINDOW, "handed out again");
    for job in stale {
        assert!(!cache.accept(job.run()), "the old width's rows are refused");
    }
    for job in fresh {
        assert!(cache.accept(job.run()));
    }
    warm_through_jobs(&mut cache, &app, 40);
    assert_eq!(cache.lines(&app, 40), transcript_lines(&app, 40).as_slice());

    // A rewound history is a reset too.
    let stale = {
        app.record_user_message("one more");
        cache.warm_jobs(&app, 40)
    };
    assert_eq!(stale.len(), 1);
    let loaded = transcript_fixture().history.clone();
    app.load_session(loaded);
    for job in stale {
        // Even before the cache has looked at the new history.
        let _ = cache.warm_jobs(&app, 40);
        assert!(!cache.accept(job.run()));
    }
    warm_through_jobs(&mut cache, &app, 40);
    assert_eq!(cache.lines(&app, 40), transcript_lines(&app, 40).as_slice());
}

#[test]
fn a_rewind_refuses_the_jobs_it_overtook_and_keeps_what_was_spliced() {
    // Rewound while the cache was still warming: the items already spliced
    // stay, and the jobs out with the worker are of the conversation as it
    // was. One of them may be of an item that still stands, but the one after
    // it need not be, so they are all refused and asked for again.
    let (mut app, users) = rewindable_fixture();
    let mut cache = TranscriptCache::new();
    let mut jobs = cache.warm_jobs(&app, 80);
    let stale = jobs.split_off(3);
    for job in jobs {
        assert!(cache.accept(job.run()));
    }
    let epoch = cache.epoch();
    preview_message(&mut app, users - 1);
    press(&mut app, KeyCode::Enter);

    let again = cache.warm_jobs(&app, 80);
    assert!(
        cache.epoch() > epoch,
        "the worker skips what is still queued"
    );
    assert_eq!(again.len(), TRANSCRIPT_WARM_WINDOW, "a window from item 3");
    for job in stale {
        assert!(!cache.accept(job.run()), "from before the rewind");
    }
    for job in again {
        assert!(cache.accept(job.run()));
    }
    assert_eq!(
        3 + TRANSCRIPT_WARM_WINDOW + warm_through_jobs(&mut cache, &app, 80),
        app.history.len(),
        "the three spliced before the rewind were not rendered again"
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    assert_eq!(cache.item_renders, 0);
}

#[test]
fn a_result_for_an_item_a_draw_already_rendered_is_refused() {
    // Ctrl+O pressed while jobs are out: the draw renders what is missing
    // itself, and the worker's copies must not be spliced in a second time.
    let app = job_fixture();
    let mut cache = TranscriptCache::new();
    let jobs = cache.warm_jobs(&app, 80);
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    for job in jobs {
        assert!(!cache.accept(job.run()));
    }
    assert!(
        cache.warm_jobs(&app, 80).is_empty(),
        "nothing left to render"
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}

#[test]
fn a_result_out_of_turn_is_refused_and_asked_for_again() {
    let app = job_fixture();
    let mut cache = TranscriptCache::new();
    let mut jobs = cache.warm_jobs(&app, 80);
    let first = jobs.remove(0);
    for job in jobs {
        assert!(!cache.accept(job.run()), "the prefix has no gaps");
    }
    assert!(cache.accept(first.run()));
    // The refused ones are handed out again rather than waited on for ever.
    assert_eq!(
        warm_through_jobs(&mut cache, &app, 80),
        app.history.len() - 1
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}

#[test]
fn a_job_carries_the_loop_threads_theme_and_link_display() {
    // The active theme and the way a labelled link shows its target are
    // per-thread cells: a worker thread has the defaults, so a job must
    // bring the loop's own or its rows would be another theme's.
    let app = job_fixture();
    with_theme(Theme::Dracula, || {
        crate::links::with_target_display(crate::links::TargetDisplay::Hidden, || {
            let mut cache = TranscriptCache::new();
            loop {
                let jobs = cache.warm_jobs(&app, 80);
                if jobs.is_empty() {
                    break;
                }
                let done = std::thread::spawn(move || {
                    jobs.into_iter().map(TranscriptJob::run).collect::<Vec<_>>()
                })
                .join()
                .expect("the worker rendered");
                for item in done {
                    assert!(cache.accept(item));
                }
            }
            assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
        });
    });
}

#[test]
fn accepting_an_item_keeps_the_live_tail_and_the_selection() {
    let mut app = job_fixture();
    app.record_user_message("the last question");
    app.begin_stream();
    app.push_chunk("a reply still streaming");
    app.backtrack.selected = Some(1);
    let mut cache = TranscriptCache::new();
    // The overlay is open and has drawn; then an item commits and its job
    // comes back between two draws.
    let _ = cache.lines(&app, 80);
    app.flush_streaming_segment();
    app.push_chunk("and more");
    let jobs = cache.warm_jobs(&app, 80);
    assert_eq!(jobs.len(), 1);
    for job in jobs {
        assert!(cache.accept(job.run()));
    }
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    assert_eq!(cache.selection(&app, 80), transcript_selection(&app, 80));
}

#[test]
fn a_streaming_reply_is_rendered_a_line_once_under_the_pager() {
    // Ctrl+O over a reply still streaming rendered the WHOLE reply on every
    // refresh — the grammar over every line so far, per frame — so a scroll
    // key waited ~150 ms behind a 60 KB reply. Each line is rendered once
    // now; a refresh costs the lines that completed since the last.
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    let _ = cache.lines(&app, 80);
    app.begin_stream();
    app.push_chunk("```rust\n");
    let before = crate::ui::assistant::fed_lines();
    let lines = 200;
    for i in 0..lines {
        app.push_chunk(&format!("let value_{i} = compute({i});\n"));
        let _ = cache.lines(&app, 80);
    }
    let fed = crate::ui::assistant::fed_lines() - before;
    assert!(
        fed <= 3 * lines,
        "{fed} lines rendered for a {lines}-line reply: the pager is \
         re-rendering the reply per refresh"
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}

#[test]
fn a_streaming_replys_settled_rows_are_put_down_once_under_the_pager() {
    // Rendering each line once was not the whole of it: the tail was still
    // rebuilt from the reply's first row on every refresh, copying every
    // row so far into the page again — 10 s of the loop's time over a 60 KB
    // reply under an open pager. The rows of the lines that are finished
    // stay where they are; a refresh puts down what follows them.
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    let _ = cache.lines(&app, 80);
    app.begin_stream();
    app.push_chunk("Here it is:\n\n```rust\n");
    let _ = cache.lines(&app, 80);
    let before = cache.rows_appended();
    let lines = 200;
    for i in 0..lines {
        app.push_chunk(&format!("let value_{i} = compute({i});\n"));
        let _ = cache.lines(&app, 80);
    }
    let appended = cache.rows_appended() - before;
    assert!(
        appended <= 4 * lines,
        "{appended} rows put down for a {lines}-line reply: the tail is \
         rebuilt from the reply's first row per refresh"
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}

#[test]
fn the_pagers_live_reply_is_a_fresh_build_at_every_step_of_a_stream() {
    // The kept rows must be exactly the rows a from-scratch build renders —
    // through blank lines that are trailing now and content later, a fence,
    // a table that renders whole only once it closes, a tool call splitting
    // the reply, an item's rows arriving from the worker mid-reply.
    for width in [24u16, 80] {
        let mut app = transcript_fixture();
        let mut cache = TranscriptCache::new();
        app.begin_stream();
        let tour = crate::stream::MARKDOWN_TOUR;
        let mut pushed = 0usize;
        for (at, piece) in crate::stream::tokens(tour).into_iter().enumerate() {
            app.push_chunk(&piece);
            pushed += piece.len();
            if at % 97 == 96 {
                // A tool call splits the reply: the segment is history now.
                app.flush_streaming_segment();
                app.start_tool("Read", "f", None);
                app.end_tool("L1\nL2", true);
                if at % 2 == 0 {
                    for job in cache.warm_jobs(&app, width) {
                        assert!(cache.accept(job.run()));
                    }
                }
            }
            assert_eq!(
                cache.lines(&app, width),
                transcript_lines(&app, width).as_slice(),
                "after {pushed} bytes of the tour (w={width})"
            );
        }
    }
}

#[test]
fn the_pagers_live_reply_follows_a_buffer_that_was_replaced() {
    // The reply's buffer is not append-only across a turn: a tool call
    // finalises the segment and a new one starts, a failed attempt is
    // withdrawn. Rows kept for the old text must never be shown for a new
    // one — even one that is longer.
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    app.begin_stream();
    app.push_chunk("first segment\nwith two lines\n");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    app.flush_streaming_segment();
    app.push_chunk("a second, longer segment\nof three\nlines in all\n");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());

    // The same length of history, a different buffer: an attempt withdrawn.
    app.track_attempt(&crate::stream::StreamEvent::Chunk("x".into()));
    app.push_chunk("an attempt that failed\n\nhalf way\n");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    let _ = app.withdraw_attempt();
    app.push_chunk("the attempt made again, differently\n\nand longer than before\n");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}

#[test]
fn a_job_can_cross_to_another_thread() {
    fn sendable<T: Send + 'static>() {}
    sendable::<TranscriptJob>();
    sendable::<RenderedTranscriptItem>();
}

#[test]
fn a_reply_withdrawn_while_the_pager_was_closed_is_not_shown_again() {
    // Ctrl+O opened on a streaming reply and closed; the connection drops,
    // the attempt is withdrawn and made again (docs/llm/offline.md); Ctrl+O
    // opened again once the new attempt has outgrown the old one. Nothing
    // refreshed the page in between, so a length is no way to tell the two
    // replies apart: the rows kept for the first must not come back under
    // the second.
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    app.begin_stream();
    app.track_attempt(&crate::stream::StreamEvent::Chunk("x".into()));
    app.push_chunk("The first attempt says one thing.\n\nIt was cut off here\n");
    let _ = cache.lines(&app, 80);
    cache.warm(&app, 80);
    let _ = app.withdraw_attempt();
    cache.warm(&app, 80);
    app.push_chunk(
        "A different answer entirely, and a longer one.\n\nWith a second paragraph.\n\nAnd a third.\n",
    );
    cache.warm(&app, 80);
    let shown: Vec<String> = cache
        .lines(&app, 80)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(
        !shown.iter().any(|row| row.contains("first attempt")),
        "the withdrawn attempt is back on the page: {shown:#?}"
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}

#[test]
fn a_reply_that_ends_under_the_pager_is_not_rendered_again() {
    // The reply the pager was following lands in history as an item, and
    // the item was rendered from its first line: the grammar over the whole
    // reply again, with the pager open and a scroll key waiting — 120 ms at
    // the end of a 60 KB code reply. Its lines are rendered already; the
    // item takes them from the reply's own render and renders what arrived
    // since the last refresh.
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    let _ = cache.lines(&app, 80);
    app.begin_stream();
    app.push_chunk("```rust\n");
    let lines = 200;
    for i in 0..lines {
        app.push_chunk(&format!("let value_{i} = compute({i});\n"));
        let _ = cache.lines(&app, 80);
    }
    // The last of it arrives with the end of the turn, between two draws.
    app.push_chunk("```\n\nDone.\n");
    let before = crate::ui::assistant::fed_lines();
    let put_down = cache.rows_appended();
    let _ = app.finish_stream();
    let _ = app.end_turn(3);
    let _ = cache.lines(&app, 80);
    let fed = crate::ui::assistant::fed_lines() - before;
    assert!(
        fed <= 10,
        "{fed} lines rendered when the {lines}-line reply landed: the item \
         was rendered from its first line"
    );
    // …and the rows of its finished lines stay where they are: a second
    // copy of a long reply's rows is megabytes made to be freed.
    let put_down = cache.rows_appended() - put_down;
    assert!(
        put_down <= 16,
        "{put_down} rows put down when the {lines}-line reply landed: its \
         settled rows were copied onto the page again"
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}

#[test]
fn a_reply_cut_by_a_tool_call_under_the_pager_is_not_rendered_again() {
    // The same at a tool call, which finalises the text before it as a
    // message of its own while the turn goes on.
    let mut app = transcript_fixture();
    let mut cache = TranscriptCache::new();
    app.begin_stream();
    let lines = 120;
    for i in 0..lines {
        app.push_chunk(&format!("- point {i} of the plan\n"));
        let _ = cache.lines(&app, 80);
    }
    let before = crate::ui::assistant::fed_lines();
    let _ = app.flush_streaming_segment();
    app.start_tool("Read", "f", None);
    let _ = cache.lines(&app, 80);
    let fed = crate::ui::assistant::fed_lines() - before;
    assert!(
        fed <= 10,
        "{fed} lines rendered when the {lines}-line segment landed"
    );
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
    // …and the text that follows the call is a reply of its own.
    app.end_tool("L1\nL2", true);
    app.push_chunk("After the read.\n");
    assert_eq!(cache.lines(&app, 80), transcript_lines(&app, 80).as_slice());
}
