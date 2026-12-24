//! The live status line and the committed summary
//! (`docs/screen/status-indicator.md`).

use super::*;
use crate::app::{OfflineInfo, Spinner, Theme};
use crate::app::{STATUS_VERBS, VERB_ROTATION};
use crate::ui::message::compaction_full_lines;
use crate::ui::palette::with_theme;
use crate::ui::theme::{
    FILE_MENU_SEARCHING, INDENT, MCP_CALLING_PREFIX, OFFLINE_VERB, REASONING_RUNNING,
    SESSION_WAITING_ROW, SHIMMER_SWEEP, SPINNER_COMET_CELLS, SPINNER_GRAVITY_CELLS,
    STATUS_ELLIPSIS, TOOL_RUNNING, TOOL_WAITING, TOOL_WRITING, header_gradient_end,
    header_gradient_start, shimmer_highlight, status_detail_color, status_done_color,
    status_offline_color, status_retry_color, status_thinking_color, tool_diff_add_color,
    tool_diff_del_color, tool_dim_color, tool_pulse_dim,
};

#[test]
fn edit_cell_colours_the_summary_counts() {
    let output = "Updated a.rs (+6 -2)\n1 +x";
    let lines = tool_lines(
        &tool("Edit", "a.rs", ToolStatus::Ok, output),
        80,
        &PathDisplay::VERBATIM,
    );
    let summary = &lines[1];
    let plus = summary
        .spans
        .iter()
        .find(|s| s.content.as_ref() == "+6")
        .unwrap();
    assert_eq!(plus.style.fg, Some(tool_diff_add_color()));
    let minus = summary
        .spans
        .iter()
        .find(|s| s.content.as_ref() == "-2")
        .unwrap();
    assert_eq!(minus.style.fg, Some(tool_diff_del_color()));
}

#[test]
fn transcript_shows_no_stamp_on_assistant_tool_or_summary_items() {
    let mut app = App::new();
    app.history = vec![
        HistoryItem::Message(Message {
            role: Role::Assistant,
            text: "hello".to_string(),
            timestamp: STAMP.to_string(),
            images: Vec::new(),
        }),
        HistoryItem::Tool(ToolCall {
            name: "Read".to_string(),
            args: "f".to_string(),
            status: ToolStatus::Ok,
            output: "out".to_string(),
            timestamp: STAMP.to_string(),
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
        }),
        HistoryItem::Summary(TurnSummary {
            verb: "Done",
            secs: 12,
            timestamp: STAMP.to_string(),
            shells: 0,
            tokens: 0,
            estimated: 0,
            cached: 0,
            cache_write: 0,
            finished_at: None,
        }),
    ];
    let all: String = transcript_lines(&app, 60)
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !all.contains(STAMP),
        "only the user message shows a stamp: {all:?}"
    );
}

#[test]
fn status_line_just_submitted_shows_only_the_verb_and_seconds() {
    // Which clauses show is style-independent, and the comet's frame is the
    // readable one to spell out — so this names the style rather than
    // riding the default (`the_default_status_line_opens_with_gravity`).
    let line = styled_status_line(
        &status(0, TokenArrow::Down, 0, None),
        None,
        Spinner::Comet,
        200,
    );
    let text = plain(&line);
    assert_eq!(
        text, "✦•······ Working… (0s · esc to interrupt)",
        "the bare just-submitted state, comet on the first frame"
    );
    assert!(
        !text.contains("tokens"),
        "no token clause while the tally is 0"
    );
    assert!(!text.contains("Thinking"), "no thinking clause");
}

#[test]
fn format_elapsed_is_bare_seconds_under_a_minute() {
    assert_eq!(format_elapsed(0), "0s");
    assert_eq!(format_elapsed(5), "5s");
    assert_eq!(format_elapsed(59), "59s");
}

#[test]
fn format_elapsed_combines_minutes_and_seconds() {
    // The live seconds keep ticking within the minute, so a "working…"
    // timer never looks frozen.
    assert_eq!(format_elapsed(60), "1m 0s");
    assert_eq!(format_elapsed(90), "1m 30s");
    assert_eq!(format_elapsed(600), "10m 0s");
    assert_eq!(format_elapsed(3_599), "59m 59s");
}

#[test]
fn format_elapsed_combines_hours_and_minutes_past_an_hour() {
    assert_eq!(format_elapsed(3_600), "1h 0m");
    assert_eq!(format_elapsed(3_661), "1h 1m");
    assert_eq!(format_elapsed(7_200), "2h 0m");
    assert_eq!(format_elapsed(7_380), "2h 3m");
    assert_eq!(format_elapsed(90_000), "25h 0m");
}

#[test]
fn an_elapsed_reading_next_changes_on_its_own_unit() {
    // The frame a still region books for a counter (`docs/performance/idle-cpu.md`):
    // a second away while the reading shows seconds, a minute's edge once it
    // reads `{h}h {m}m`.
    use crate::app::elapsed_change_in;
    let ms = std::time::Duration::from_millis;
    assert_eq!(elapsed_change_in(ms(0)), ms(1000));
    assert_eq!(elapsed_change_in(ms(4300)), ms(700));
    assert_eq!(elapsed_change_in(ms(362_250)), ms(750), "6m 2s");
    assert_eq!(
        elapsed_change_in(ms(3_599_500)),
        ms(500),
        "59m 59s, then 1h 0m"
    );
    assert_eq!(elapsed_change_in(ms(3_600_000)), ms(60_000), "1h 0m");
    assert_eq!(elapsed_change_in(ms(3_725_500)), ms(54_500), "1h 2m");
    // …each one exactly where the reading turns: still the same a
    // millisecond short of it, another reading at it.
    for at in [
        0, 4300, 59_999, 362_250, 3_599_500, 3_600_000, 3_725_500, 90_061_001,
    ] {
        let at = ms(at);
        let wait = elapsed_change_in(at);
        let reading = |elapsed: std::time::Duration| format_elapsed(elapsed.as_secs());
        assert_eq!(reading(at + wait - ms(1)), reading(at), "at {at:?}");
        assert_ne!(reading(at + wait), reading(at), "at {at:?}");
    }
}

#[test]
fn format_timeout_drops_the_zero_parts_a_limit_has_no_use_for() {
    // The running `bash` cell's `(22s · wait 1m 50s)` clause names the
    // command's timeout beside its ticking elapsed (docs/tools/tool-streaming.md).
    // A limit reads whole: `2m` for the tool's 120 000 ms default, never
    // `2m 0s` — the elapsed keeps its seconds because it moves.
    assert_eq!(format_timeout(120_000), "2m");
    assert_eq!(format_timeout(110_000), "1m 50s");
    assert_eq!(format_timeout(600_000), "10m");
    assert_eq!(format_timeout(30_000), "30s");
    assert_eq!(format_timeout(3_600_000), "1h");
    assert_eq!(format_timeout(3_661_000), "1h 1m 1s");
}

#[test]
fn format_timeout_keeps_a_sub_second_remainder() {
    // A model may send any millisecond count; a limit shown rounded is a
    // limit misreported, so the fraction stays, trailing zeros trimmed.
    assert_eq!(format_timeout(1_500), "1.5s");
    assert_eq!(format_timeout(250), "0.25s");
    assert_eq!(format_timeout(61_001), "1m 1.001s");
    assert_eq!(format_timeout(0), "0s");
}

#[test]
fn status_line_humanizes_a_long_elapsed_into_minutes_and_seconds() {
    let text = plain(&status_line(&status(100, TokenArrow::Down, 90, None), 200));
    assert!(
        text.contains("(1m 30s · ↓ 100 tokens"),
        "the elapsed reads m/s past a minute: {text:?}"
    );
    assert!(
        !text.contains("(90s"),
        "no bare-seconds form past a minute: {text:?}"
    );
}

#[test]
fn status_line_humanizes_the_thinking_clause_too() {
    // elapsed 200s → 3m 20s, thinking 75s → 1m 15s.
    let text = plain(&status_line(
        &status(150, TokenArrow::Down, 200, Some(75)),
        200,
    ));
    assert!(text.contains("(3m 20s "), "elapsed humanized: {text:?}");
    assert!(
        text.contains("Thinking for 1m 15s"),
        "thinking clause humanized: {text:?}"
    );
}

#[test]
fn summary_humanizes_a_long_turn() {
    let summary = TurnSummary {
        verb: "Done",
        secs: 3_661,
        timestamp: String::new(),
        shells: 0,
        tokens: 0,
        estimated: 0,
        cached: 0,
        cache_write: 0,
        finished_at: None,
    };
    assert_eq!(plain(&summary_lines(&summary, 80)[0]), "Done for 1h 1m");
}

fn finished(timestamp: &str, finished_at: Option<i64>) -> TurnSummary {
    TurnSummary {
        verb: "Glimmered",
        secs: 3,
        timestamp: timestamp.to_string(),
        shells: 0,
        tokens: 0,
        estimated: 0,
        cached: 0,
        cache_write: 0,
        finished_at,
    }
}

#[test]
fn the_summary_says_when_the_turn_finished() {
    // codex's `Worked for 3s • 11:14 PM`, in this app's separator.
    let summary = finished("11:14 PM", Some(1_797_635_645));
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Glimmered for 3s · 11:14 PM"
    );
    // The time stays beside the duration; the receipt's counts follow it.
    let summary = TurnSummary {
        tokens: 1_200,
        cached: 800,
        shells: 1,
        ..finished("Dec 18 at 11:14 PM", Some(1_797_635_645))
    };
    assert_eq!(
        plain(&summary_lines(&summary, 120)[0]),
        "Glimmered for 3s · Dec 18 at 11:14 PM · 1.2k tokens (800 cached) · 1 shell still running"
    );
}

#[test]
fn a_summary_with_no_finish_time_shows_no_time() {
    // A receipt recorded before the finish time existed keeps the item
    // stamp every record carries; it was never shown, and still isn't.
    let summary = finished("03:20 AM", None);
    assert_eq!(plain(&summary_lines(&summary, 80)[0]), "Glimmered for 3s");
}

#[test]
fn the_finish_time_is_dim_like_the_rest_of_the_receipt() {
    let summary = finished("11:14 PM", Some(1_797_635_645));
    let lines = summary_lines(&summary, 80);
    assert!(
        lines[0]
            .spans
            .iter()
            .all(|span| span.style.fg == Some(status_done_color())),
        "{:?}",
        lines[0]
    );
}

#[test]
fn status_line_shows_the_token_tally_with_a_down_arrow() {
    let text = plain(&status_line(&status(100, TokenArrow::Down, 1, None), 200));
    assert!(
        text.ends_with("Working… (1s · ↓ 100 tokens · esc to interrupt)"),
        "{text:?}"
    );
}

#[test]
fn format_token_count_humanizes_thousands_and_millions() {
    // Real usage tallies run to six digits (the whole context re-billed
    // per agent round) — raw ints stop reading in a one-line status.
    assert_eq!(format_token_count(0), "0");
    assert_eq!(format_token_count(999), "999");
    assert_eq!(format_token_count(1_000), "1k");
    assert_eq!(format_token_count(8_063), "8.1k");
    assert_eq!(format_token_count(15_049), "15k");
    assert_eq!(format_token_count(154_302), "154.3k");
    assert_eq!(format_token_count(2_000_000), "2M");
    assert_eq!(format_token_count(1_234_567), "1.2M");
}

#[test]
fn status_line_humanizes_a_large_token_tally() {
    // Once the real usage snaps the tally past a thousand, the status
    // shows the compact form (the small-estimate case stays bare).
    let text = plain(&status_line(&status(8_063, TokenArrow::Down, 1, None), 200));
    assert!(
        text.contains("↓ 8.1k tokens"),
        "the tally reads compact: {text:?}"
    );
}

#[test]
fn summary_lines_append_the_real_token_usage() {
    // A turn whose backend reported usage commits it with the summary —
    // the cached share beside it as the visible proof caching worked.
    let mut summary = TurnSummary {
        verb: "Done",
        secs: 12,
        timestamp: String::new(),
        shells: 0,
        tokens: 8_203,
        estimated: 0,
        cached: 8_063,
        cache_write: 0,
        finished_at: None,
    };
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Done for 12s · 8.2k tokens (8.1k cached)"
    );
    // The turn that *primed* the cache says so too: an explicit-caching
    // provider bills that write at a premium, and a receipt reading just
    // `8.2k tokens` made the first turn look like caching did nothing.
    summary.cache_write = 1_204;
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Done for 12s · 8.2k tokens (8.1k cached · 1.2k written)",
        "both halves when both apply"
    );
    summary.cached = 0;
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Done for 12s · 8.2k tokens (1.2k written)",
        "a zero half is omitted"
    );
    summary.cache_write = 0;
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Done for 12s · 8.2k tokens",
        "no parenthetical when nothing was cached or written"
    );
    summary.tokens = 0;
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Done for 12s",
        "a usage-less turn (the dummy) keeps the bare summary"
    );
}

#[test]
fn summary_lines_mark_an_estimated_share_with_approx() {
    // An interrupted turn's receipt (docs/input/interrupt.md): the round the Esc cut
    // never reported its usage, so its share is the app's estimate. The
    // line shows one total, marked the way the /context page marks a count it
    // made itself, so a bare number on a receipt is always the provider's.
    let mut summary = TurnSummary {
        verb: "Worked",
        secs: 8,
        timestamp: String::new(),
        shells: 0,
        tokens: 20_000,
        estimated: 4_300,
        cached: 8_000,
        cache_write: 0,
        finished_at: None,
    };
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Worked for 8s · ≈24.3k tokens (8k cached)",
        "the frames' tokens and the cut round's estimate, one marked total"
    );
    summary.tokens = 0;
    summary.cached = 0;
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Worked for 8s · ≈4.3k tokens",
        "nothing reported (the offline demo): all of it estimated"
    );
    summary.tokens = 24_300;
    summary.estimated = 0;
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Worked for 8s · 24.3k tokens",
        "nothing estimated reads bare"
    );
}

#[test]
fn status_line_flips_to_an_up_arrow_after_a_tool() {
    let text = plain(&status_line(&status(200, TokenArrow::Up, 1, None), 200));
    assert!(
        text.contains("↑ 200 tokens"),
        "up arrow after a tool: {text:?}"
    );
    assert!(!text.contains('↓'), "not the down arrow: {text:?}");
}

#[test]
fn status_line_shows_thinking_only_while_thinking() {
    let thinking = plain(&status_line(
        &status(150, TokenArrow::Down, 1, Some(0)),
        200,
    ));
    assert!(
        thinking.ends_with("Working… (1s · ↓ 150 tokens · Thinking for 0s · esc to interrupt)"),
        "{thinking:?}"
    );
    let not = plain(&status_line(&status(150, TokenArrow::Down, 1, None), 200));
    assert!(
        !not.contains("Thinking"),
        "dropped once thinking ends: {not:?}"
    );
}

#[test]
fn status_line_shows_the_retry_count_between_tokens_and_the_hint() {
    let text = plain(&status_line(&status_retrying(2, 3, 42), 200));
    assert!(
        text.ends_with("Working… (5s · ↑ 42 tokens · retrying 2/3 · esc to interrupt)"),
        "the retry clause sits after the tokens and before the hint: {text:?}"
    );
}

#[test]
fn status_line_shows_the_retry_count_even_with_no_tokens_yet() {
    // A connection that fails before the first byte has only the input
    // counted; the clause still shows.
    let text = plain(&status_line(&status_retrying(1, 3, 0), 200));
    assert!(text.contains("· retrying 1/3 ·"), "{text:?}");
}

#[test]
fn status_line_has_no_retry_clause_when_not_retrying() {
    let text = plain(&status_line(&status(42, TokenArrow::Down, 5, None), 200));
    assert!(!text.contains("retrying"), "{text:?}");
}

#[test]
fn the_retry_clause_stands_out_in_its_own_colour() {
    let line = status_line(&status_retrying(1, 3, 0), 200);
    let retry = line
        .spans
        .iter()
        .find(|s| s.content.contains("retrying"))
        .expect("a span carrying the retry clause");
    assert_eq!(
        retry.style.fg,
        Some(status_retry_color()),
        "the retry clause uses the warning colour, not the dim metric grey"
    );
    assert_ne!(
        status_retry_color(),
        status_detail_color(),
        "the retry colour is distinct from the dim metrics"
    );
}

#[test]
fn status_line_always_ends_with_the_interrupt_hint() {
    // Codex's discoverability hint, the detail's final dim clause in
    // every phase (docs/input/interrupt.md).
    for status in [
        status(0, TokenArrow::Down, 0, None),
        status(100, TokenArrow::Down, 1, None),
        status(150, TokenArrow::Down, 1, Some(0)),
    ] {
        let text = plain(&status_line(&status, 200));
        assert!(text.ends_with(" · esc to interrupt)"), "{text:?}");
    }
}

#[test]
fn the_comet_trails_the_title_colours_before_the_verb_and_dim_metrics() {
    let line = styled_status_line(
        &status(0, TokenArrow::Down, 0, None),
        None,
        Spinner::Comet,
        200,
    );
    let comet = &line.spans[..SPINNER_COMET_CELLS];
    assert_eq!(comet[0].style.fg, Some(header_gradient_start()));
    assert_eq!(comet[1].style.fg, Some(header_gradient_end()));
    assert_ne!(comet[2].style.fg, comet[1].style.fg);
    assert_ne!(comet[2].style.fg, Some(status_detail_color()));
    assert!(
        comet[3..]
            .iter()
            .all(|s| s.style.fg == Some(status_detail_color()))
    );
    assert_eq!(comet.last().unwrap().content.as_ref(), "· ");

    // The verb renders one bold span per char (the shimmer); at elapsed 0
    // the band is off the word, so every char rests in the page titles'
    // dress — the banner gradient across the verb's own width.
    let verb = "Working…";
    let verb_spans = &line.spans[SPINNER_COMET_CELLS..SPINNER_COMET_CELLS + verb.chars().count()];
    assert_eq!(
        verb_spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect::<String>(),
        verb,
        "per-char verb spans"
    );
    assert_eq!(
        verb_spans.iter().map(|s| s.style.fg).collect::<Vec<_>>(),
        title_dress_colours(verb),
        "the verb rests in the title gradient"
    );
    for span in verb_spans {
        assert!(
            span.style.add_modifier.contains(Modifier::BOLD),
            "verb chars are bold"
        );
    }
    assert_eq!(
        line.spans.last().unwrap().style.fg,
        Some(status_detail_color()),
        "dim metrics"
    );
}

#[test]
fn no_status_verb_borrows_a_word_the_strip_already_means_something_by() {
    // The strip's fixed labels each say one thing — `Running…` a command in
    // flight, `Waiting…` a call queued behind it, `Thinking…` the model's
    // reasoning, `Waiting for internet…` a lost connection, `Compacting…` a
    // /compact — and the status verb sits a row from all of them, so it may
    // never be one of their words (docs/screen/status-indicator.md *The verb
    // catalog*).
    let labels = [
        crate::app::SHELL_VERB,
        crate::app::COMPACT_VERB,
        TOOL_RUNNING,
        TOOL_WAITING,
        TOOL_WRITING,
        REASONING_RUNNING,
        OFFLINE_VERB,
        SESSION_WAITING_ROW,
        FILE_MENU_SEARCHING,
        MCP_CALLING_PREFIX,
    ];
    for label in labels {
        let word = label
            .split_whitespace()
            .next()
            .expect("a label has a word")
            .trim_end_matches(STATUS_ELLIPSIS);
        for verb in STATUS_VERBS {
            assert_ne!(verb.working, word, "{verb:?} reads as {label:?}");
        }
    }
}

#[test]
fn every_verb_swap_happens_with_the_shimmer_band_off_the_word() {
    // The rotation is a whole number of sweeps, so each swap lands at the top
    // of one: the outgoing verb's last frame (a re-arm before the boundary),
    // the swap frame and the incoming verb's next frame all draw every char
    // at rest — at every swap down the table, so the word never changes under
    // the crest (docs/screen/status-indicator.md).
    assert_eq!(VERB_ROTATION.as_millis() % SHIMMER_SWEEP.as_millis(), 0);
    let frame = Duration::from_millis(32);
    let mut app = App::new();
    app.begin_stream();
    for step in 1..=STATUS_VERBS.len() {
        let swap = VERB_ROTATION * u32::try_from(step).expect("a short table");
        let incoming = STATUS_VERBS[step % STATUS_VERBS.len()];
        for (elapsed, expected) in [
            (swap - frame, STATUS_VERBS[step - 1]),
            (swap, incoming),
            (swap + frame, incoming),
        ] {
            app.set_status_times(elapsed, None);
            let status = app.status().expect("a turn in flight");
            assert_eq!(status.verb, expected.working, "the verb at {elapsed:?}");
            let line = styled_status_line(status, None, Spinner::Comet, 200);
            let verb_cells = status.verb.chars().count() + 1; // + the `…`
            let rest = title_dress_colours(&format!("{}…", status.verb));
            for (i, span) in line.spans[SPINNER_COMET_CELLS..SPINNER_COMET_CELLS + verb_cells]
                .iter()
                .enumerate()
            {
                assert_eq!(
                    span.style.fg, rest[i],
                    "{:?} lit at {elapsed:?}: {span:?}",
                    status.verb
                );
            }
        }
    }
}

#[test]
fn status_verb_wave_peaks_where_the_band_is_and_moves_with_time() {
    // "Working…" is 8 chars → period = 8 + 2·10 = 28. The crest sits on
    // char 0 when pos = padding (10), i.e. elapsed = 10/28 · 2 s ≈ 715 ms:
    // char 0 is then lifted off its resting colour toward the highlight,
    // while char 7 (7 chars away — outside the band) sits exactly at rest.
    let rest = title_dress_colours("Working…");
    let toward_highlight = |fg: Option<Color>| {
        let (r, g, b) = rgb_of(fg.expect("a coloured char"));
        let (hr, hg, hb) = rgb_of(shimmer_highlight());
        r.abs_diff(hr) as u32 + g.abs_diff(hg) as u32 + b.abs_diff(hb) as u32
    };
    let mut at_crest = status(0, TokenArrow::Down, 0, None);
    at_crest.elapsed = Duration::from_millis(715);
    let crest_on_first = status_line(&at_crest, 200);
    let first = crest_on_first.spans[SPINNER_GRAVITY_CELLS].style.fg;
    assert!(
        toward_highlight(first) < toward_highlight(rest[0]),
        "the crest lifts its char toward the highlight: {first:?} vs rest {:?}",
        rest[0]
    );
    assert_eq!(
        crest_on_first.spans[SPINNER_GRAVITY_CELLS + 7].style.fg,
        rest[7],
        "off-band chars sit at their resting colour"
    );

    // Half a sweep later the band has moved on: char 0 is back at rest.
    let mut moved_on = status(0, TokenArrow::Down, 0, None);
    moved_on.elapsed = Duration::from_millis(715 + 1000);
    assert_eq!(
        status_line(&moved_on, 200).spans[SPINNER_GRAVITY_CELLS]
            .style
            .fg,
        rest[0],
        "the wave moved off char 0 as time advanced"
    );
}

#[test]
fn the_status_verb_rests_in_the_page_titles_dress_in_every_theme() {
    // docs/screen/status-indicator.md: between crests — most of the sweep — the
    // verb wears exactly what a `/mcp` or `/skills` title wears: bold, washed
    // in the active theme's banner gradient across its own width, so it
    // follows `/theme` the way the headlines do. A task's activeForm is the
    // verb too, and wears the same dress over its own width.
    for theme in Theme::ALL {
        with_theme(theme, || {
            for verb in ["Working", "Setting up project structure"] {
                let line = styled_status_line(
                    &status(0, TokenArrow::Down, 0, None),
                    Some(verb),
                    Spinner::Comet,
                    200,
                );
                let text = format!("{verb}…");
                let spans =
                    &line.spans[SPINNER_COMET_CELLS..SPINNER_COMET_CELLS + text.chars().count()];
                assert_eq!(
                    spans.iter().map(|s| s.content.as_ref()).collect::<String>(),
                    text
                );
                assert_eq!(
                    spans.iter().map(|s| s.style.fg).collect::<Vec<_>>(),
                    title_dress_colours(&text),
                    "{theme:?}: {verb:?}"
                );
                assert!(
                    spans
                        .iter()
                        .all(|s| s.style.add_modifier.contains(Modifier::BOLD)),
                    "{theme:?}: bold like a title"
                );
            }
        });
    }
}

#[test]
fn the_thinking_clause_wears_the_thinking_colour() {
    // While the model thinks, the clause saying so is in colour — the
    // palette's purple, which the footer's thinking mode wears too
    // (docs/screen/footer.md) — while every other metric stays dim.
    let line = status_line(&status(150, TokenArrow::Down, 1, Some(4)), 200);
    let clause = line
        .spans
        .iter()
        .find(|s| s.content.contains("Thinking for"))
        .expect("the thinking clause");
    assert_eq!(clause.style.fg, Some(status_thinking_color()));
    for span in line
        .spans
        .iter()
        .filter(|s| s.content.contains("tokens") || s.content.contains("esc to interrupt"))
    {
        assert_eq!(span.style.fg, Some(status_detail_color()), "{span:?}");
    }
    for theme in Theme::ALL {
        with_theme(theme, || {
            assert_ne!(
                status_thinking_color(),
                status_detail_color(),
                "{theme:?}: it stands out from the dim metrics"
            );
            assert_ne!(
                status_thinking_color(),
                status_retry_color(),
                "{theme:?}: and never reads as the retry warning"
            );
        });
    }
}

#[test]
fn summary_lines_is_a_single_dim_bulletless_line() {
    let summary = TurnSummary {
        verb: "Done",
        secs: 20,
        timestamp: String::new(),
        shells: 0,
        tokens: 0,
        estimated: 0,
        cached: 0,
        cache_write: 0,
        finished_at: None,
    };
    let lines = summary_lines(&summary, 80);
    assert_eq!(lines.len(), 1, "one line");
    assert_eq!(plain(&lines[0]), "Done for 20s");
    assert!(!plain(&lines[0]).contains('●'), "no bullet");
    assert_eq!(lines[0].spans[0].style.fg, Some(status_done_color()), "dim");
}

#[test]
fn conversation_lines_renders_a_committed_turn_summary() {
    let history = [
        msg(Role::Assistant, "all done"),
        HistoryItem::Summary(TurnSummary {
            verb: "Done",
            secs: 7,
            timestamp: String::new(),
            shells: 0,
            tokens: 0,
            estimated: 0,
            cached: 0,
            cache_write: 0,
            finished_at: None,
        }),
    ];
    let texts: Vec<String> = conversation_lines(&history, 80, &PathDisplay::VERBATIM, true)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert!(texts.iter().any(|t| t == "● all done"));
    assert!(
        texts.iter().any(|t| t == "Done for 7s"),
        "the summary flows inline: {texts:?}"
    );
}

#[test]
fn settled_one_liners_start_at_the_edge_like_the_turn_summary() {
    // What a step leaves once it is done — a finished thought, a read/search
    // group, a resolved MCP call — is one dim, bullet-less line, and it starts
    // at the edge in the turn summary's column. Only a cell's `●` opens a row
    // two columns in; none of these is a cell any more, so none keeps the
    // bullet's width as an inset.
    let history = [
        HistoryItem::Reasoning(crate::app::Reasoning {
            text: "hmm".to_string(),
            secs: 0,
            tokens: 16,
            timestamp: String::new(),
        }),
        HistoryItem::Tool(tool("Bash", "ls", ToolStatus::Ok, "src")),
        HistoryItem::Summary(TurnSummary {
            verb: "Conjured",
            secs: 4,
            timestamp: String::new(),
            shells: 0,
            tokens: 10_000,
            estimated: 1_000,
            cached: 9_000,
            cache_write: 0,
            finished_at: None,
        }),
        HistoryItem::Tool(tool(
            "brave-devtools - take_snapshot (MCP)",
            "{}",
            ToolStatus::Ok,
            "snapshot",
        )),
    ];
    let rows: Vec<String> = conversation_lines(&history, 80, &PathDisplay::VERBATIM, false)
        .iter()
        .map(plain)
        .filter(|row| !row.is_empty())
        .collect();
    assert_eq!(
        rows,
        [
            "Thought for 0s · 16 tokens (ctrl+o to expand)",
            "Listed 1 directory (ctrl+o to expand)",
            "Conjured for 4s · ≈11k tokens (9k cached)",
            "Called Brave-devtools (ctrl+o to expand)",
        ]
    );
}

#[test]
fn render_live_shell_run_shows_running_elapsed_and_hides_the_status_line() {
    // A `!` shell run suppresses the spinner status line entirely and shows
    // its elapsed in the `⎿ Running… (Ns)` preview (req 3): the strip is
    // the preview cell — the running row with its inline Ctrl+B hint —
    // plus its gap, then the box's top rule, with no status row. See
    // docs/input/shell-command.md.
    let mut app = App::new();
    app.begin_shell("sleep 30");
    app.set_status_times(Duration::from_secs(3), None);
    app.set_command_elapsed(Some(Duration::from_secs(3)));
    let mut buf = buffer(60, 5); // one preview row + gap + (two rules + one input)
    render_live(buf.area, &mut buf, &app);

    assert_eq!(
        row(&buf, 0, 60).trim_end(),
        "  ⎿  Running… (3s) (ctrl+b to run in background)",
        "the preview carries the clock and Ctrl+B, without an extra row"
    );
    assert!(
        row(&buf, 1, 60).trim().is_empty(),
        "blank gap row below the preview"
    );
    assert_eq!(
        buf[(0, 2)].symbol(),
        "─",
        "the box's top rule sits right under the preview gap — no status line between"
    );
    let all: String = (0..5).map(|y| row(&buf, y, 60)).collect();
    assert!(
        !all.contains("esc to interrupt"),
        "a shell run shows no status line (and so no interrupt hint): {all:?}"
    );
    assert_eq!(
        all.matches("Running…").count(),
        1,
        "`Running…` appears only in the preview, not also in a status line"
    );
}

#[test]
fn the_transcript_expands_the_compaction_summary_dim_below_the_marker() {
    let compaction = bare_compaction("kept the gist");
    let lines = compaction_full_lines(&compaction, 80);
    assert_eq!(plain(&lines[0]), format!("● {COMPACTED_NOTICE}"));
    assert_eq!(plain(&lines[1]), format!("{INDENT}kept the gist"));
    assert_eq!(
        lines[1].spans[1].style.fg,
        Some(tool_dim_color()),
        "the summary body is dim"
    );
}

#[test]
fn an_empty_compaction_summary_expands_to_just_the_marker() {
    assert_eq!(compaction_full_lines(&bare_compaction(""), 80).len(), 1);
}

#[test]
fn summary_lines_append_the_still_running_shell_count() {
    let mut summary = TurnSummary {
        verb: "Done",
        secs: 22,
        timestamp: String::new(),
        shells: 3,
        tokens: 0,
        estimated: 0,
        cached: 0,
        cache_write: 0,
        finished_at: None,
    };
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Done for 22s · 3 shells still running"
    );
    summary.shells = 1;
    assert_eq!(
        plain(&summary_lines(&summary, 80)[0]),
        "Done for 22s · 1 shell still running",
        "singular for one shell"
    );
    summary.shells = 0;
    assert_eq!(plain(&summary_lines(&summary, 80)[0]), "Done for 22s");
}

/// The colours a title in the pages' one dress wears, one per char of
/// `text` — [`page_title_spans`](crate::ui::header::page_title_spans)' runs
/// expanded — so the status verb can be held to the `/mcp` and `/skills`
/// titles char by char.
fn title_dress_colours(text: &str) -> Vec<Option<Color>> {
    crate::ui::header::page_title_spans(text)
        .iter()
        .flat_map(|span| span.content.chars().map(move |_| span.style.fg))
        .collect()
}

/// A live status carrying a retry indicator (verb fixed to "Working").
fn status_retrying(attempt: u32, max: u32, tokens: usize) -> TurnStatus {
    let mut s = status(tokens, TokenArrow::Up, 5, None);
    s.retry = Some(RetryInfo { attempt, max });
    s
}

/// A live status waiting for a lost connection (verb fixed to "Working"):
/// `began`/`elapsed` are the turn clock's readings when the outage started
/// and now.
fn status_offline(host: &str, attempts: u32, began: u64, elapsed: u64) -> TurnStatus {
    let mut s = status(42, TokenArrow::Up, elapsed, None);
    s.offline = Some(OfflineInfo {
        host: host.into(),
        attempts,
        began: Duration::from_secs(began),
    });
    s
}

#[test]
fn a_waiting_status_line_wears_the_offline_verb_and_how_long_the_host_is_gone() {
    // docs/llm/offline.md: the verb says what the turn is doing now, and the
    // clause — the retry clause's twin, in its slot — says for how long,
    // read off the turn's own clock.
    let text = plain(&status_line(
        &status_offline("api.venice.ai", 3, 20, 65),
        200,
    ));
    assert!(
        text.ends_with(
            "Waiting for internet… (1m 5s · ↑ 42 tokens · offline for 45s · esc to interrupt)"
        ),
        "{text:?}"
    );
    assert!(
        !text.contains("Working"),
        "the offline verb replaces the turn's own: {text:?}"
    );
}

#[test]
fn the_offline_verb_outranks_a_task_verb_and_shimmers_in_amber() {
    // A task's activeForm says what the model is doing; while the host is
    // gone it is doing nothing but waiting, so the wait wins the verb slot.
    // At elapsed 0 the shimmer band is off the text, so every verb char
    // rests on its base colour — the warning amber, not the grey base.
    let line = status_line_with_verb(
        &status_offline("api.venice.ai", 1, 0, 0),
        Some("Setting up project structure"),
        200,
    );
    let text = plain(&line);
    assert!(
        text.contains("Waiting for internet…") && !text.contains("Setting up"),
        "{text:?}"
    );
    let verb_len = "Waiting for internet…".chars().count();
    let verb = &line.spans[SPINNER_GRAVITY_CELLS..SPINNER_GRAVITY_CELLS + verb_len];
    assert!(
        verb.iter()
            .all(|s| s.style.fg == Some(status_offline_color())),
        "the verb rests on the warning colour: {:?}",
        verb.iter().map(|s| s.style.fg).collect::<Vec<_>>()
    );
    assert!(
        !title_dress_colours("Waiting for internet…").contains(&Some(status_offline_color())),
        "the offline verb is told apart from an ordinary one by colour"
    );
    let clause = line
        .spans
        .iter()
        .find(|s| s.content.contains("offline for"))
        .expect("the offline clause");
    assert_eq!(clause.style.fg, Some(status_offline_color()));
}

#[test]
fn a_status_line_not_waiting_has_no_offline_clause() {
    let text = plain(&status_line(&status(5, TokenArrow::Down, 3, None), 200));
    assert!(!text.contains("offline"), "{text:?}");
    assert!(!text.contains("Waiting for internet"), "{text:?}");
}

#[test]
fn the_status_line_clamps_to_the_width_with_an_ellipsis() {
    // The status line is one animated strip row by design (STATUS_ROWS is
    // fixed, and its shimmer/spinner spans must never commit) — so instead
    // of wrapping it degrades with a dim `…`, never a silent paint-clip
    // that swallowed the thinking clause and the esc hint at narrow widths.
    let wide = status_line(&status(12_345, TokenArrow::Down, 150, Some(75)), 200);
    assert!(
        plain(&wide).contains("esc to interrupt"),
        "a wide terminal keeps the whole line: {:?}",
        plain(&wide)
    );
    let narrow = status_line(&status(12_345, TokenArrow::Down, 150, Some(75)), 40);
    let text = plain(&narrow);
    assert!(
        crate::ui::wrap::cols(&text) <= 40,
        "never overflows the width: {text:?}"
    );
    assert!(text.ends_with('…'), "the cut says so: {text:?}");
    assert!(text.contains("Working"), "the verb survives: {text:?}");
}

#[test]
fn the_turn_summary_wraps_to_the_width() {
    // The committed summary is permanent scrollback — its token/cache/shell
    // clauses are the turn's receipts, so a narrow terminal wraps them whole
    // instead of losing the tail (the old `_width` was ignored).
    let summary = TurnSummary {
        verb: "Done",
        secs: 95,
        timestamp: String::new(),
        shells: 2,
        tokens: 1_500_000,
        estimated: 0,
        cached: 1_200_000,
        cache_write: 0,
        finished_at: None,
    };
    let lines = summary_lines(&summary, 30);
    assert!(lines.len() > 1, "the summary wrapped: {lines:?}");
    for line in &lines {
        assert!(
            crate::ui::wrap::cols(plain(line).trim_end()) <= 30,
            "no row leaks past the width: {:?}",
            plain(line)
        );
        assert!(
            line.spans
                .iter()
                .all(|s| s.style.fg == Some(status_done_color())),
            "every row keeps the summary's dim dress: {line:?}"
        );
    }
    let all = lines
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(
        all, "Done for 1m 35s · 1.5M tokens (1.2M cached) · 2 shells still running",
        "nothing lost, nothing reordered"
    );
}

// ===== the spinner styles (docs/screen/spinner.md) =====

/// The frame `styled_status_line` opens with for `spinner` at `ms` — the text
/// before the verb, trailing separator trimmed.
fn styled_frame(spinner: Spinner, ms: u64) -> String {
    let mut s = status(0, TokenArrow::Down, 0, None);
    s.elapsed = Duration::from_millis(ms);
    let text = plain(&styled_status_line(&s, None, spinner, 200));
    text.chars()
        .take_while(|&c| c != 'W')
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// The status line's first span (the spinner's glyph cell for a one-cell
/// style) for `spinner` at `ms`.
fn first_span(spinner: Spinner, ms: u64) -> Span<'static> {
    let mut s = status(0, TokenArrow::Down, 0, None);
    s.elapsed = Duration::from_millis(ms);
    styled_status_line(&s, None, spinner, 200).spans[0].clone()
}

#[test]
fn the_default_status_line_opens_with_gravity() {
    // `status_line` / `status_line_with_verb` are the catalog's *default*
    // style, whatever it is (docs/screen/spinner.md) — byte-for-byte, at every
    // phase of the animation.
    let mut s = status(42, TokenArrow::Down, 3, None);
    for ms in [0u64, 80, 400, 715] {
        s.elapsed = Duration::from_millis(ms);
        assert_eq!(
            status_line(&s, 200),
            styled_status_line(&s, None, Spinner::Gravity, 200),
            "at {ms} ms"
        );
        assert_eq!(
            status_line_with_verb(&s, Some("Testing"), 200),
            styled_status_line(&s, Some("Testing"), Spinner::Gravity, 200),
            "with a verb override at {ms} ms"
        );
    }
    // A new session opens with the first dot at its apex.
    s.elapsed = Duration::ZERO;
    assert!(
        plain(&status_line(&s, 200)).starts_with("⠛⣤⣤ Working…"),
        "the default line wears gravity: {:?}",
        plain(&status_line(&s, 200))
    );
}

#[test]
fn every_style_animates_in_single_width_fixed_width_frames() {
    // A wide glyph would shear the verb and the metrics after it
    // (docs/rendering/table-streaming.md "Wide glyphs"), and a frame of a different
    // width would jitter them — so every frame of every style is the same
    // width as its first, every glyph one column.
    for (spinner, period) in CYCLES {
        let first = styled_frame(spinner, 0);
        assert!(!first.is_empty(), "{}: empty frame", spinner.name());
        for ms in (0..period).step_by(16) {
            let frame = styled_frame(spinner, ms);
            assert_eq!(
                crate::ui::wrap::cols(&frame),
                frame.chars().count(),
                "{} at {ms} ms: wide glyph in {frame:?}",
                spinner.name()
            );
            assert_eq!(
                crate::ui::wrap::cols(&frame),
                crate::ui::wrap::cols(&first),
                "{} at {ms} ms: {frame:?} is not the width of {first:?}",
                spinner.name()
            );
        }
    }
}

#[test]
fn each_style_opens_the_line_with_its_own_first_frame() {
    let expect = [
        (Spinner::Comet, "✦•······"),
        (Spinner::Gravity, "⠛⣤⣤"),
        (Spinner::Wave, "⠔⠊⠉⠑⠢⢄⣀⡠"),
        (Spinner::Sparkle, "·"),
        (Spinner::Dots, "⠋"),
        (Spinner::Blocks, "▘"),
        (Spinner::Pulse, "◎"),
        (Spinner::Bars, "▂▅▇"),
        (Spinner::Line, "-"),
    ];
    for (spinner, frame) in expect {
        assert_eq!(styled_frame(spinner, 0), frame, "{}", spinner.name());
        let mut s = status(0, TokenArrow::Down, 0, None);
        s.elapsed = Duration::ZERO;
        let text = plain(&styled_status_line(&s, None, spinner, 200));
        assert!(
            text.starts_with(&format!("{frame} Working… (0s · esc to interrupt)")),
            "{}: one separator space between the spinner and the verb: {text:?}",
            spinner.name()
        );
    }
}

#[test]
fn a_one_cell_style_puts_the_glyph_and_its_separator_in_one_span() {
    let span = first_span(Spinner::Dots, 0);
    assert_eq!(span.content.as_ref(), "⠋ ");
    assert_eq!(span.style.fg, Some(header_gradient_start()));
    let mut s = status(0, TokenArrow::Down, 0, None);
    s.elapsed = Duration::ZERO;
    let line = styled_status_line(&s, None, Spinner::Dots, 200);
    assert_eq!(
        line.spans[1].content.as_ref(),
        "W",
        "the verb follows at once"
    );
}

#[test]
fn render_live_wears_the_session_spinner_on_the_status_row() {
    // The strip's status line is built for the session's chosen style — the
    // one thing `/spinner` exists to change — through the same renderer the
    // picker previews with.
    let mut app = App::new();
    app.set_spinner(Spinner::Dots);
    app.begin_stream();
    // Four complete orbits.
    app.set_status_times(Duration::from_millis(3_072), None);
    let mut buf = buffer(60, 5); // status + gap + (two rules + one input)
    render_live(buf.area, &mut buf, &app);
    assert_eq!(
        row(&buf, 0, 60).trim_end(),
        "⠋ Hatching… (3s · esc to interrupt)",
        "the status row opens with the dots spinner"
    );
    assert_eq!(buf[(0, 0)].fg, header_gradient_start());
}

/// One full loop of each style, measured from its visible motion.
const CYCLES: [(Spinner, u64); 9] = [
    (Spinner::Comet, 1_792),
    (Spinner::Gravity, 1_920),
    (Spinner::Wave, 2_560),
    (Spinner::Sparkle, 2_304),
    (Spinner::Dots, 768),
    (Spinner::Blocks, 1_536),
    (Spinner::Pulse, 3_200),
    (Spinner::Bars, 1_152),
    (Spinner::Line, 640),
];

#[test]
fn each_spinner_moves_at_its_own_pace_and_loops_in_every_theme() {
    assert_eq!(CYCLES.map(|(style, _)| style), Spinner::ALL);
    for theme in Theme::ALL {
        with_theme(theme, || {
            for (style, period) in CYCLES {
                let frame = |ms| crate::ui::status::spinner_spans(style, Duration::from_millis(ms));
                let start = frame(0);
                assert_ne!(frame(period / 2), start, "{theme:?} {style:?} must move");
                for offset in [0, 32, 257] {
                    assert_eq!(
                        frame(period + offset),
                        frame(offset),
                        "{theme:?} {style:?} at {offset} ms"
                    );
                }
            }
        });
    }
}

#[test]
fn the_gravity_dots_take_turns_at_the_apex() {
    for (ms, shape) in [
        (0, "⠛⣤⣤"),
        (320, "⠶⠶⣤"),
        (640, "⣤⠛⣤"),
        (960, "⣤⠶⠶"),
        (1280, "⣤⣤⠛"),
        (1600, "⠶⣤⠶"),
    ] {
        assert_eq!(styled_frame(Spinner::Gravity, ms), shape, "at {ms} ms");
    }
    for theme in Theme::ALL {
        with_theme(theme, || {
            for i in 0..3 {
                let dots = crate::ui::status::spinner_spans(
                    Spinner::Gravity,
                    Duration::from_millis(640 * i),
                );
                for (j, dot) in dots.iter().enumerate() {
                    let color = if i as usize == j {
                        crate::ui::theme::header_gradient_at(j, 3)
                    } else {
                        status_detail_color()
                    };
                    assert_eq!(dot.style.fg, Some(color), "{theme:?} at peak {i}, dot {j}");
                }
            }
        });
    }
}

#[test]
fn the_slow_wave_advances_one_dot_column_at_a_time() {
    let start = styled_frame(Spinner::Wave, 0);
    assert_eq!(start, "⠔⠊⠉⠑⠢⢄⣀⡠");
    assert_eq!(styled_frame(Spinner::Wave, 159), start);
    assert_eq!(styled_frame(Spinner::Wave, 160), "⠤⠒⠉⠉⠒⠤⣀⣀");
    // Every two steps the whole wave, including its colour, moves a cell.
    let frame = |ms| crate::ui::status::spinner_spans(Spinner::Wave, Duration::from_millis(ms));
    for ms in (0..2_560).step_by(160) {
        let before = frame(ms);
        let after = frame(ms + 320);
        for (i, left) in before.iter().enumerate() {
            let right = &after[(i + 1) % 8];
            assert_eq!(left.content.trim_end(), right.content.trim_end());
            assert_eq!(left.style, right.style);
            let glyph = left.content.chars().next().unwrap();
            assert!(('\u{2800}'..='\u{28FF}').contains(&glyph));
            assert_eq!((glyph as u32 - 0x2800).count_ones(), 2);
        }
    }
}

#[test]
fn the_ring_breathes_slowly_in_the_active_accent() {
    for theme in Theme::ALL {
        with_theme(theme, || {
            let ring = |ms| first_span(Spinner::Pulse, ms);
            assert_eq!(ring(0).content.as_ref(), "◎ ");
            assert_eq!(ring(0).style.fg, Some(tool_pulse_dim()));
            assert_eq!(ring(1600).style.fg, Some(header_gradient_start()));
            if theme != Theme::Ansi {
                assert_ne!(ring(800), ring(0));
                assert_ne!(ring(800), ring(1600));
            }
        });
    }
}

#[test]
fn the_equalizer_staggers_three_bars_by_a_quarter_cycle() {
    for (ms, frame) in [(0, "▂▅▇"), (288, "▅▇▄"), (576, "▇▄▂"), (864, "▄▂▅")]
    {
        assert_eq!(styled_frame(Spinner::Bars, ms), frame, "at {ms} ms");
    }
    let bars = crate::ui::status::spinner_spans(Spinner::Bars, Duration::ZERO);
    assert_eq!(bars[0].style.fg, Some(tool_dim_color()));
    assert_eq!(bars[2].style.fg, Some(header_gradient_start()));
}

#[test]
fn the_rotors_and_the_bloom_hold_each_step_for_their_own_interval() {
    for (spinner, interval, glyphs) in [
        (Spinner::Dots, 96, "⠋⠙⠸⢰⣠⣄⡆⠇"),
        (Spinner::Line, 160, "-\\|/"),
        (Spinner::Blocks, 192, "▘▀▝▐▗▄▖▌"),
        (Spinner::Sparkle, 288, "·⊹✧✦✦✧⊹·"),
    ] {
        for (i, glyph) in glyphs.chars().enumerate() {
            let start = i as u64 * interval;
            for ms in [start, start + interval - 1] {
                assert_eq!(
                    styled_frame(spinner, ms),
                    glyph.to_string(),
                    "{spinner:?} at {ms} ms"
                );
            }
        }
        assert_eq!(
            first_span(spinner, 0).style.fg,
            Some(header_gradient_start())
        );
        assert_eq!(
            first_span(spinner, interval * (glyphs.chars().count() as u64 / 2))
                .style
                .fg,
            Some(header_gradient_end())
        );
    }
}

#[test]
fn the_comet_leaves_a_trail_on_a_dotted_rail() {
    for (ms, frame) in [
        (0, "✦•······"),
        (127, "✦•······"),
        (128, "•✦······"),
        (256, "·•✦·····"),
        (896, "······•✦"),
        (1024, "······✦•"),
        (1152, "·····✦•·"),
    ] {
        assert_eq!(styled_frame(Spinner::Comet, ms), frame, "at {ms} ms");
    }
}
