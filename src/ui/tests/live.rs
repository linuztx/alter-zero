//! Painting the live region and its streaming strip
//! (`docs/architecture/design.md`, `docs/architecture/strip-flow.md`).

use super::*;
use crate::app::CD_HEAD_START;
use crate::ui::frame_memo::live_cell_builds;
use crate::ui::live::{preview_lines, preview_tool_lines};
use crate::ui::theme::{
    FOOTER_ROWS, INPUT_CHROME_ROWS, STATUS_GAP_ROWS, STATUS_ROWS, TOOL_BACKGROUND_HINT,
    TOOL_BACKGROUND_HINT_DELAY, TOOL_PULSE_PERIOD, TOOL_TAIL_DELAY, footer_focus_bg,
    footer_focus_fg, tool_dim_color, tool_name_color, tool_running_color,
};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[test]
fn render_live_tails_a_running_bash_tool_with_its_streamed_output() {
    // End-to-end: streamed output accumulates on the running call and the
    // live strip tails it — the newest line and the `+N lines (Ns)` footer
    // both show (docs/tools/tool-streaming.md).
    let mut app = verbose_app();
    app.begin_stream();
    app.start_tool("Bash", "ping -c 10 x", None);
    for i in 1..=9 {
        app.push_tool_output(&format!("line {i}\n"));
    }
    // The `(Ns)` is the command's own clock, not the status line's
    // (`set_command_elapsed`, docs/tools/tool-streaming.md) — inject both, apart.
    app.set_status_times(Duration::from_secs(60), None);
    app.set_command_elapsed(Some(Duration::from_secs(9)));
    let pv = preview_rows(&app, 60);
    let h = live_height(&app.input, 60, 24, true, pv, 0, 0, 0, 0, 0, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let all: String = (0..h)
        .map(|y| row(&buf, y, 60))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("line 9"), "the newest line tails: {all:?}");
    assert!(!all.contains("line 4"), "older lines are hidden: {all:?}");
    assert!(
        all.contains("+5 lines (9s · wait 2m)"),
        "the footer shows: {all:?}"
    );
}

/// The strip's rows with the running command's clock at `elapsed`.
fn strip_at(app: &mut App, elapsed: Duration) -> Vec<String> {
    app.set_command_elapsed(Some(elapsed));
    preview_tool_lines(app, 80).iter().map(plain).collect()
}

#[test]
fn a_running_commands_tail_waits_out_a_burst() {
    // A search, an API call, a small script: silent while it works, then all
    // it has to say as it exits. The tail opened on the first of it and was
    // gone a frame later with the call, so the strip took four rows and gave
    // them back for nothing. The cell keeps its `⎿ Running…` row until the
    // output has been coming for a moment, on the command's own clock
    // (docs/tools/tool-streaming.md).
    let mut app = verbose_app();
    app.begin_stream();
    app.start_tool("Bash", "python3 search.py", None);
    let quiet = ["● Bash(python3 search.py)", "  ⎿  Running… (1s · wait 2m)"];
    let began = Duration::from_millis(1200);
    assert_eq!(strip_at(&mut app, began), quiet);
    app.push_tool_output("one\n");
    assert_eq!(strip_at(&mut app, began), quiet, "a burst may end here");
    app.push_tool_screen("two\n", "three");
    assert_eq!(
        strip_at(&mut app, began + TOOL_TAIL_DELAY - Duration::from_millis(1)),
        quiet,
        "nor does more of it open the tail early"
    );
    let tail = [
        "● Bash(python3 search.py)",
        "  ⎿  one",
        "     two",
        "     three",
        "     (1s · wait 2m)",
    ];
    assert_eq!(
        strip_at(&mut app, began + TOOL_TAIL_DELAY),
        tail,
        "it opens on everything printed so far"
    );
    // Later output lands on the open tail: the wait is the first line's.
    app.push_tool_screen("three\n", "four");
    assert_eq!(
        strip_at(&mut app, began + TOOL_TAIL_DELAY)[4..],
        ["     four", "     (1s · wait 2m)"]
    );
}

#[test]
fn each_calls_tail_waits_for_its_own_output() {
    // The next call of a batch starts from scratch: what the last one printed
    // opens nothing for it.
    let mut app = verbose_app();
    app.begin_stream();
    app.start_tool("Bash", "one", None);
    app.push_tool_output("first\n");
    assert!(strip_at(&mut app, Duration::from_secs(3))[1].contains("first"));
    app.end_tool("first", true);
    app.start_tool("Bash", "two", None);
    let three = Duration::from_secs(3);
    let _ = strip_at(&mut app, three);
    app.push_tool_output("second\n");
    assert!(strip_at(&mut app, three)[1].contains("Running…"));
    assert!(strip_at(&mut app, three + TOOL_TAIL_DELAY)[1].contains("second"));
}

#[test]
fn a_silent_running_command_shows_its_clock_and_timeout_live() {
    // The reported ask, third shape: a command that has printed nothing
    // shows how long it has run and how long it may on its Running row —
    // `⎿ Running… (10s · wait 2m)` with the delayed Ctrl+B hint on the
    // same row, instead of a bare `⎿ Running…` (docs/tools/tool-streaming.md).
    let mut app = verbose_app();
    app.begin_stream();
    let command = r#"python3 -c "import time; time.sleep(100)""#;
    app.start_tool(
        "Bash",
        command,
        Some(&format!(r#"{{"command":{command:?},"timeout":120000}}"#)),
    );
    app.set_command_elapsed(Some(Duration::from_secs(10)));
    let preview: Vec<String> = preview_tool_lines(&app, 80).iter().map(plain).collect();
    assert_eq!(
        preview,
        [
            format!("● Bash({command})"),
            "  ⎿  Running… (10s · wait 2m) (ctrl+b to run in background)".to_string(),
        ]
    );
    // The strip is sized off the same walk; the hint needs no extra row.
    assert_eq!(usize::from(preview_rows(&app, 80)), preview.len());
}

#[test]
fn a_running_image_generation_shows_how_long_it_has_run() {
    // A generation takes minutes; a bare `⎿ Running…` for that long reads as
    // stuck (docs/tools/imagegen.md). The clock is the call's own.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        crate::llm::imagegen::IMAGEGEN_TOOL_DISPLAY,
        "a red fox at dawn",
        Some(r#"{"prompt":"a red fox at dawn"}"#),
    );
    app.set_status_times(Duration::from_secs(90), None);
    app.set_command_elapsed(Some(Duration::from_secs(42)));
    let preview: Vec<String> = preview_tool_lines(&app, 80).iter().map(plain).collect();
    assert_eq!(
        preview,
        [
            "● ImageGen(a red fox at dawn)".to_string(),
            "  ⎿  Generating image… (42s)".to_string(),
        ]
    );
    assert_eq!(usize::from(preview_rows(&app, 80)), preview.len());
}

#[test]
fn a_running_sleep_shows_how_long_it_has_slept_under_verbose_output() {
    // Its cell of its own, as an image generation's says what it is doing
    // rather than `Running…` (docs/llm/persistent-mode.md).
    let mut app = verbose_app();
    app.begin_stream();
    app.start_tool("Sleep", "2m", Some(r#"{"seconds":120}"#));
    app.set_command_elapsed(Some(Duration::from_secs(41)));
    let preview: Vec<String> = preview_tool_lines(&app, 80).iter().map(plain).collect();
    assert_eq!(
        preview,
        [
            "● Sleep(2m)".to_string(),
            "  ⎿  Sleeping… (41s) (ctrl+b to stop waiting)".to_string(),
        ]
    );
    assert_eq!(usize::from(preview_rows(&app, 80)), preview.len());
}

#[test]
fn a_running_command_whose_output_fits_shows_the_clock_row_under_it() {
    // Second shape: output, but nothing hidden above the window — the clock
    // row stands alone under the output, counting against the model's own
    // `timeout` (600 000 ms here, read off the verbatim arguments).
    let mut app = verbose_app();
    app.begin_stream();
    app.start_tool(
        "Bash",
        "python3 -u -c \"…\"",
        Some(r#"{"command":"python3 -u -c \"…\"","timeout":600000}"#),
    );
    app.push_tool_output("hello world\n");
    app.set_command_elapsed(Some(Duration::from_secs(10)));
    let preview: Vec<String> = preview_tool_lines(&app, 80).iter().map(plain).collect();
    assert_eq!(
        preview[1..],
        [
            "  ⎿  hello world",
            "     (10s · wait 10m) (ctrl+b to run in background)",
        ],
        "{preview:?}"
    );
    assert_eq!(usize::from(preview_rows(&app, 80)), preview.len());
}

#[test]
fn the_running_tails_footer_counts_from_the_commands_own_start() {
    // The reported bug: a `bash` call that started a minute into a turn
    // opened on `+N lines (60s)` — the footer copied the status indicator's
    // number (the turn's elapsed) under a cell that had just begun. The
    // footer counts from the command's own `ToolStart` instead: the clock
    // the boundary already keeps for the delayed Ctrl+B hint
    // (`set_command_elapsed`, docs/tools/background.md), read unmasked
    // (docs/tools/tool-streaming.md).
    let mut app = verbose_app();
    app.begin_stream();
    app.set_status_times(Duration::from_secs(60), None);
    app.start_tool(
        "Bash",
        "for i in $(seq 1 100); do echo $i; sleep 1; done",
        None,
    );
    for i in 1..=9 {
        app.push_tool_output(&format!("{i}\n"));
    }
    app.set_command_elapsed(Some(Duration::from_secs(9)));
    let footer = |app: &App| {
        preview_tool_lines(app, 60)
            .iter()
            .map(plain)
            .find(|l| l.contains("lines ("))
            .expect("the tail carries its footer")
            .trim()
            .to_string()
    };
    assert_eq!(
        footer(&app),
        "+5 lines (9s · wait 2m) (ctrl+b to run in background)",
        "the command's own runtime, never the turn's 60s"
    );
    // A clock to *display*, not the Ctrl+B hint's gate: a composer-replacing
    // picker blanks `background_hint_elapsed` (it swallows the key) while
    // keeping the strip — this running cell — on screen above itself, so the
    // footer must keep counting there (docs/llm/llm.md, docs/tools/background.md).
    app.open_settings();
    assert_eq!(
        app.background_hint_elapsed(),
        None,
        "the picker swallows Ctrl+B"
    );
    assert_eq!(
        footer(&app),
        "+5 lines (9s · wait 2m)",
        "the footer still counts under a picker"
    );
}

#[test]
fn render_live_draws_the_status_row_while_streaming() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("hi");
    app.set_status_times(Duration::from_secs(3), None);
    let h = live_height(&app.input, 40, 24, true, 1, 0, 0, 0, 0, 0, 0);
    let mut buf = buffer(40, h);
    render_live(buf.area, &mut buf, &app);
    let all: String = (0..h)
        .map(|y| row(&buf, y, 40))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all.contains("Hatching…") && all.contains("3s"),
        "the live status line is drawn in the strip: {all:?}"
    );
}

#[test]
fn the_pre_stream_pause_shows_up_tokens_and_no_preview_bullet() {
    // After submit, before the first chunk arrives: the user's input is
    // counted into the tally (arrow ↑), the status spins, and the empty
    // reply buffer shows NO preview bullet (just the status line).
    let mut app = App::new();
    app.begin_stream();
    app.count_user_input("hello there"); // ↑ N tokens
    // No preview content yet → the strip is status + gap only (no preview
    // row, no preview gap): exactly the box + status + the two gaps.
    assert_eq!(preview_rows(&app, 60), 0);
    let h = live_height(&app.input, 60, 24, true, 0, 0, 0, 0, 0, 0, 0);
    assert_eq!(
        h,
        STATUS_ROWS + STATUS_GAP_ROWS + INPUT_CHROME_ROWS + 1,
        "no preview row is reserved during the pause"
    );
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    // The status sits on the strip's top row (row 0) — no blank preview
    // line above it.
    assert!(
        row(&buf, 0, 60).contains('↑') && row(&buf, 0, 60).contains("tokens"),
        "the status with ↑ tokens is the strip's first row: {:?}",
        row(&buf, 0, 60)
    );
    // No row is an assistant preview line (`● ` at the start). The spinner
    // cannot be mistaken for one: every style is drawn in braille dots or
    // block bars, never in a `●`.
    for y in 0..h {
        assert!(
            !row(&buf, y, 60).starts_with("● "),
            "no reserved preview bullet row: {:?}",
            row(&buf, y, 60)
        );
    }
}

#[test]
fn whitespace_only_chunks_do_not_open_a_preview_before_a_tool() {
    let mut app = App::new();
    app.begin_stream();
    for piece in ["\n", "\n", "  "] {
        app.push_chunk(piece);
        assert_eq!(preview_rows(&app, 60), 0, "no bullet and gap for {piece:?}");
        assert!(preview_lines(&app, 60, None, 1).is_empty());
    }
    assert_eq!(app.flush_streaming_segment(), None);
    app.start_tool("Bash", "pwd", None);
    assert!(preview_rows(&app, 60) > 0, "a real cell takes the slot");
}

#[test]
fn render_live_grows_the_box_and_wraps_input_across_rows() {
    let mut app = App::new();
    app.input = TextArea::from_text("first\nsecond");
    let h = live_height(&app.input, 20, 24, false, 0, 0, 0, 0, 0, 0, 0);
    assert_eq!(h, 4, "two rules + two input rows (no strip when idle)");
    let mut buf = buffer(20, h);
    render_live(buf.area, &mut buf, &app);

    assert_eq!(buf[(0, 0)].symbol(), "─", "top rule");
    assert!(row(&buf, 1, 20).contains("❯ first"), "prompt on first line");
    assert!(
        row(&buf, 2, 20).contains("second") && !row(&buf, 2, 20).contains("❯"),
        "continuation line is indented, no prompt"
    );
    assert_eq!(
        buf[(0, 3)].symbol(),
        "─",
        "bottom rule moved down as box grew"
    );
}

#[test]
fn render_live_scrolls_input_to_keep_the_end_visible() {
    // Six input lines but a terminal that only fits four text rows: the box
    // shows the tail (so the cursor's line stays visible), not the head.
    let mut app = App::new();
    app.input = TextArea::from_text(
        &(0..6)
            .map(|i| format!("line{i}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let term_h = 6; // live clamps to 6 → text rows = 6 - 2 = 4
    assert_eq!(
        live_height(&app.input, 20, term_h, false, 0, 0, 0, 0, 0, 0, 0),
        6
    );
    let mut buf = buffer(20, 6);
    render_live(buf.area, &mut buf, &app);

    let text: String = (1..5).map(|y| row(&buf, y, 20)).collect();
    assert!(text.contains("line5"), "last line is visible: {text:?}");
    assert!(!text.contains("line0"), "first line scrolled off: {text:?}");
}

#[test]
fn the_caret_moves_through_a_draft_taller_than_the_box_and_the_text_stands_still() {
    // Six lines in a box of four rows. ↑ used to keep the caret on the box's
    // last row and scroll the text under it, so whatever follows the caret was
    // out of sight while it was being edited (`TextArea::scroll`).
    let mut app = App::new();
    app.input = TextArea::from_text("line0\nline1\nline2\nline3\nline4\nline5");
    let area = Rect::new(0, 0, 20, 6);
    let draw = |app: &App| {
        let mut buf = Buffer::empty(area);
        render_live(area, &mut buf, app);
        let shown: Vec<String> = (1..5)
            .map(|y| row(&buf, y, 20).trim().trim_start_matches("❯ ").to_string())
            .collect();
        (shown, cursor_position(area, app).1)
    };
    let end = ["line2", "line3", "line4", "line5"];
    assert_eq!(draw(&app), (end.map(str::to_string).to_vec(), 4));
    let up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
    for y in [3, 2, 1] {
        app.on_key(up);
        assert_eq!(draw(&app), (end.map(str::to_string).to_vec(), y));
    }
    app.on_key(up);
    let above = ["line1", "line2", "line3", "line4"].map(str::to_string);
    assert_eq!(draw(&app), (above.to_vec(), 1), "one row more, no further");
}

#[test]
fn a_tab_in_the_draft_is_drawn_and_the_caret_stands_after_the_text() {
    // ratatui paints nothing for a tab, so a draft that held one (a long paste
    // recalled with ↑) lost its indentation on screen and left the caret a
    // column past the text for each.
    let mut app = App::new();
    app.input = TextArea::from_text("if x {\n\treturn");
    let area = Rect::new(0, 0, 40, 4);
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, &app);
    assert_eq!(row(&buf, 2, 40).trim_end(), "      return");
    assert_eq!(cursor_position(area, &app), (12, 2));
}

#[test]
fn render_live_strip_stacks_preview_gap_status_then_gap_above_the_box() {
    // While streaming the strip is four rows: the reply preview, a blank gap,
    // the live status line, then another blank gap — and only below them the
    // box's top rule, so the status never butts up against the box.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("streaming reply");
    let mut buf = buffer(40, 7); // preview + gap + status + gap + (two rules + one input)
    render_live(buf.area, &mut buf, &app);

    assert!(
        row(&buf, 0, 40).contains("streaming reply"),
        "preview on row 0"
    );
    assert!(
        row(&buf, 1, 40).trim().is_empty(),
        "blank gap row below the preview"
    );
    assert!(
        row(&buf, 2, 40).contains("Hatching"),
        "status line on row 2: {:?}",
        row(&buf, 2, 40)
    );
    assert!(
        row(&buf, 3, 40).trim().is_empty(),
        "blank gap row below the status line"
    );
    assert_eq!(
        buf[(0, 4)].symbol(),
        "─",
        "top rule below the status gap, not touching the status"
    );
}

#[test]
fn render_live_has_no_strip_when_idle() {
    // Idle, the box sits directly under the chat — no preview/gap strip — so
    // the only separation is the committed blank after the last message.
    let mut app = App::new();
    app.input = TextArea::from_text("hello");
    let mut buf = buffer(40, 3); // just the box: two rules + one input row
    render_live(buf.area, &mut buf, &app);

    assert_eq!(
        buf[(0, 0)].symbol(),
        "─",
        "top rule on row 0 — no preview strip above it"
    );
    assert!(row(&buf, 1, 40).contains("❯ hello"), "input on row 1");
    assert_eq!(buf[(0, 2)].symbol(), "─", "bottom rule on row 2");
}

#[test]
fn render_live_shows_streaming_text_in_preview_row() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("Hi there");
    // Sized like the boundary sizes it — a 4-row region cannot hold the
    // preview, the status and the box at once, and it is the preview that
    // yields (`ui::preview_budget`).
    let pv = preview_rows(&app, 40);
    let h = live_height(&app.input, 40, 24, true, pv, 0, 0, 0, 0, 0, 0);
    let mut buf = buffer(40, h);
    render_live(buf.area, &mut buf, &app);

    let preview = row(&buf, 0, 40);
    assert!(preview.contains("●"), "preview shows assistant bullet");
    assert!(preview.contains("Hi there"), "preview shows streamed text");
}

#[test]
fn render_live_previews_a_running_tool_with_a_blinking_bullet() {
    // While a tool runs, the strip's preview row shows its coloured header
    // instead of the assistant text, so the user sees what's executing — and
    // the bullet **blinks** at the injected frame phase, Claude Code's running
    // dot: shown in the one resting grey, then hidden, the header text never
    // moving (`docs/rendering/tool-pulse.md`). This is the only place the blink reaches
    // the screen, so it is the wiring this test pins — on the per-call cell
    // **Verbose output** shows, since a read collapses into the read/search
    // group's cell otherwise (whose own blink `ui/tests/tool_group.rs` pins).
    let mut app = App::new();
    app.settings_mut().verbose = true;
    app.begin_stream();
    app.start_tool("Read", "src/main.rs", None);
    let pv = preview_rows(&app, 40);
    let h = live_height(&app.input, 40, 24, true, pv, 0, 0, 0, 0, 0, 0);
    let mut buf = buffer(40, h);
    render_live(buf.area, &mut buf, &app);

    let shown = row(&buf, 0, 40);
    assert!(
        shown.starts_with("● Read(src/main.rs)"),
        "an un-injected clock shows the bullet: {shown:?}"
    );
    assert_eq!(
        buf[(0, 0)].fg,
        tool_running_color(),
        "the shown bullet wears the one resting grey"
    );
    // Half a period on, the same cell is blank — the boundary's per-frame
    // `set_pulse` is what blinks it — and the header has not shifted.
    app.set_pulse(TOOL_PULSE_PERIOD / 2);
    render_live(buf.area, &mut buf, &app);
    let hidden = row(&buf, 0, 40);
    assert_eq!(buf[(0, 0)].symbol(), " ", "hidden at the half: {hidden:?}");
    assert!(
        hidden.starts_with("  Read(src/main.rs)"),
        "the header text keeps its column: {hidden:?}"
    );
}

#[test]
fn preview_shows_the_whole_parallel_batch_running_plus_waiting() {
    // A parallel batch previews every call: the running one + each `Waiting`
    // sibling, blank-separated. `preview_rows` counts them all, and
    // `render_live` paints the running cell alongside the `⎿ Waiting…`
    // siblings — so the batch is visible and clear. See
    // `docs/tools/parallel-tools.md`.
    let mut app = verbose_app();
    app.begin_stream();
    let batch: Vec<crate::stream::ToolCallSummary> =
        ["ping google.com", "ping facebook.com", "ping x.com"]
            .iter()
            .map(|cmd| crate::stream::ToolCallSummary {
                name: "Bash".to_string(),
                args: (*cmd).to_string(),
            })
            .collect();
    app.start_tool_batch(&batch);
    app.start_tool("Bash", "ping google.com", None); // the front call → Running
    app.set_command_elapsed(Some(Duration::from_secs(3)));
    // Three 2-row cells (header + peek) with two blank separators.
    assert_eq!(
        preview_rows(&app, 40),
        8,
        "the whole batch (3 cells + 2 gaps) is previewed"
    );
    let pv = preview_rows(&app, 40);
    let h = live_height(&app.input, 40, 30, true, pv, 0, 0, 0, 0, 0, 0);
    let mut buf = buffer(40, h);
    render_live(buf.area, &mut buf, &app);
    let all: String = (0..h)
        .map(|y| row(&buf, y, 40))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all.contains("ping google.com") && all.contains("Running…"),
        "the running call shows its header + Running…: {all:?}"
    );
    assert!(
        all.contains("ping facebook.com") && all.contains("ping x.com"),
        "the waiting siblings are shown: {all:?}"
    );
    assert_eq!(
        all.matches("Waiting…").count(),
        2,
        "exactly the two not-yet-run siblings show Waiting…: {all:?}"
    );
}

#[test]
fn render_live_previews_a_running_tool_with_its_running_row() {
    // While a backend tool runs the strip shows the whole cell — the header
    // *and* a `⎿ Running…` row beneath it — not just the header (req 2).
    let mut app = verbose_app();
    app.begin_stream();
    app.start_tool("Bash", "sleep 1", None);
    let pv = preview_rows(&app, 40);
    let h = live_height(&app.input, 40, 24, true, pv, 0, 0, 0, 0, 0, 0);
    let mut buf = buffer(40, h);
    render_live(buf.area, &mut buf, &app);
    assert!(
        row(&buf, 0, 40).contains("Bash(sleep 1)"),
        "row 0 shows the header: {:?}",
        row(&buf, 0, 40)
    );
    let all: String = (0..h)
        .map(|y| row(&buf, y, 40))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all.contains('⎿') && all.contains("Running…"),
        "the strip shows the ⎿ Running… row: {all:?}"
    );
}

#[test]
fn render_live_draws_the_queue_above_the_box_as_a_user_message() {
    let mut app = App::new();
    app.begin_stream();
    app.queued.push_back(batch(&["world"]));
    let q = queued_rows(&app, 40);
    let h = live_height(&app.input, 40, 24, true, 1, 0, q, 0, 0, 0, 0);
    let mut buf = buffer(40, h);
    render_live(buf.area, &mut buf, &app);
    let rows: Vec<String> = (0..h).map(|y| row(&buf, y, 40)).collect();
    // The queued "❯ world" sits *above* the box's (first) top rule, not below.
    let rule = rows
        .iter()
        .position(|r| r.contains('─'))
        .expect("a box rule");
    let world = rows
        .iter()
        .position(|r| r.contains("❯ world"))
        .expect("the queued message");
    assert!(
        world < rule,
        "the queued message is above the box: {rows:?}"
    );
    assert!(
        rows[world].starts_with("  ❯"),
        "the queued row is inset two columns: {:?}",
        rows[world]
    );
}

#[test]
fn render_live_paints_the_footer_on_the_last_rows() {
    let app = with_session();
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, FOOTER_ROWS, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    assert_eq!(
        row(&buf, h - 2, 60).trim_end(),
        "  ◆ dummy_model_name",
        "the model row right under the box, inset two columns"
    );
    assert_eq!(
        row(&buf, h - 1, 60).trim_end(),
        "  ▸ ~/alter-zero",
        "the workspace row on the region's last row"
    );
    assert_eq!(
        buf[(0, h - 3)].symbol(),
        "─",
        "bottom rule right above them"
    );
}

#[test]
fn render_live_paints_the_toast_directly_above_the_box_when_idle() {
    let mut app = App::new();
    app.show_toast("Copied last message to clipboard", ToastKind::Info);
    let h = live_height(
        &app.input,
        60,
        24,
        false,
        0,
        0,
        0,
        toast_rows(&app),
        0,
        0,
        0,
    );
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    assert!(
        row(&buf, 0, 60).contains("Copied last message to clipboard"),
        "the toast is the region's first row: {:?}",
        row(&buf, 0, 60)
    );
    assert!(row(&buf, 0, 60).starts_with("  "), "two-column inset");
    assert_eq!(
        buf[(0, 1)].symbol(),
        "─",
        "the box's top rule sits directly below the toast"
    );
}

#[test]
fn render_live_paints_the_toast_below_the_status_while_streaming() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("hi");
    app.set_status_times(Duration::from_secs(1), None);
    app.show_toast(
        "/resume is disabled while a task is in progress",
        ToastKind::Info,
    );
    let h = live_height(&app.input, 60, 24, true, 1, 0, 0, toast_rows(&app), 0, 0, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    // The toast sits on the strip's last row — directly above the box's top
    // rule, below the status line.
    let top_rule = (0..h)
        .find(|&y| row(&buf, y, 60).chars().all(|c| c == '─'))
        .expect("the box has a top rule");
    assert!(top_rule >= 1);
    assert!(
        row(&buf, top_rule - 1, 60).contains("/resume is disabled"),
        "the toast is the row just above the box: {:?}",
        row(&buf, top_rule - 1, 60)
    );
    let all: String = (0..h).map(|y| row(&buf, y, 60)).collect();
    assert!(all.contains("Hatching…"), "the status still shows above it");
}

#[test]
fn the_previewed_match_highlights_the_query_reversed() {
    let app = searching(&["git status"], "stat");
    assert_eq!(app.input.text(), "git status", "the match previews");
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, 1, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    // The input row is "❯ git status" on the row inside the box frame:
    // "stat" starts at column 2 (prompt) + 4 ("git ").
    let y = 1;
    assert_eq!(row(&buf, y, 60).trim_end(), "❯ git status");
    for x in 6..10 {
        assert!(
            buf[(x, y)].modifier.contains(Modifier::REVERSED),
            "match cols reversed at x={x}"
        );
    }
    assert!(
        !buf[(2, y)].modifier.contains(Modifier::REVERSED),
        "outside the match stays plain"
    );
    assert!(
        !buf[(10, y)].modifier.contains(Modifier::REVERSED),
        "the highlight ends with the match"
    );
}

#[test]
fn a_match_past_a_tab_highlights_the_match() {
    // A tab is one byte of the draft and four columns of its row.
    let app = searching(&["\tgo\tbuild"], "build");
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, 1, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    assert_eq!(row(&buf, 1, 60).trim_end(), "❯     go    build");
    let lit: Vec<u16> = (0..60)
        .filter(|&x| buf[(x, 1)].modifier.contains(Modifier::REVERSED))
        .collect();
    assert_eq!(lit, [12, 13, 14, 15, 16], "the five columns of `build`");
}

#[test]
fn a_long_shell_output_shows_every_row_inline() {
    // Past what a `bash` cell would fold, the `!` shell cell keeps going:
    // every row inline, continuation rows aligned under the corner, and no
    // `… +N lines (ctrl+o to expand)` row (docs/input/shell-command.md).
    let output = (1..=6)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let mut t = tool("seq 6", "", ToolStatus::Ok, &output);
    t.shell = true;
    let lines: Vec<String> = tool_lines(&t, 60, &PathDisplay::VERBATIM)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert_eq!(lines.len(), 6, "every row, no hint: {lines:?}");
    assert_eq!(lines[0], "  ⎿  1");
    assert_eq!(lines[1], "     2", "continuation aligned, no corner");
    assert_eq!(lines[5], "     6");
    assert!(
        !lines.iter().any(|l| l.contains("ctrl+o")),
        "nothing folded: {lines:?}"
    );
}

#[test]
fn the_running_shell_preview_is_the_flush_running_peek() {
    let mut app = App::new();
    app.begin_shell("sleep 5");
    app.set_status_times(Duration::from_secs(5), None);
    // The `!` run IS the command: `run_shell` starts both clocks together,
    // and the row shows the command's (docs/input/shell-command.md).
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    let q = queued_rows(&app, 60);
    // A shell turn hides the status line (has_status false), so the strip is
    // preview + gap only — sized exactly as main.rs::draw does.
    let h = live_height(
        &app.input,
        60,
        24,
        strip_has_status(&app),
        preview_rows(&app, 60),
        0,
        q,
        0,
        0,
        footer_rows(&app, 0),
        0,
    );
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    assert_eq!(
        row(&buf, 0, 60).trim_end(),
        "  ⎿  Running… (5s) (ctrl+b to run in background)",
        "the strip preview is the cell's running peek with its elapsed, flush \
         under the committed `! sleep 5` header just above the live region"
    );
}

#[test]
fn render_live_paints_the_hint_in_the_footer_slot() {
    let mut app = backtrack_app();
    app.set_session_info("model", "~/repo");
    app.backtrack.primed = true;
    let footer = footer_rows(&app, 0);
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, footer, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let first = row(&buf, h - 2, 60);
    assert!(
        first.contains("esc again to edit previous message"),
        "the hint takes the model row's place: {first:?}"
    );
    assert!(!first.contains("model"), "the model row made way");
    assert_eq!(
        row(&buf, h - 1, 60).trim_end(),
        "  ▸ ~/repo",
        "the workspace row stays under the hint"
    );
}

#[test]
fn render_live_shows_the_model_picker_when_open() {
    let mut app = App::new();
    app.open_model_picker("anthropic/claude-3-haiku");
    app.set_models(three_models());
    // At its natural height, like the boundary paints it — the picker is
    // pinned at the region's bottom (the strip above it owns any slack).
    let mut buf = buffer(60, model_picker_height(&app, 60, 40).unwrap());
    render_live(buf.area, &mut buf, &app);
    // The picker stands in for the composer: top rule, the title over its
    // subtitle, the `❯` search line under them, then the model rows.
    assert!(row(&buf, 0, 60).starts_with('─'), "top rule");
    assert!(row(&buf, 1, 60).contains("Select model"), "the title");
    assert!(row(&buf, 4, 60).contains('❯'), "search line");
    assert!(
        row(&buf, 6, 60).contains("anthropic/claude-3-haiku"),
        "a model row"
    );
}

#[test]
fn the_model_picker_keeps_the_running_turn_strip_above_it() {
    // The user report: `/model` opened mid-turn swallowed the status
    // indicator and the running tool's live cell. Like the ↓ manager band, the
    // picker replaces the composer only — the strip stays above it
    // (docs/llm/llm.md, docs/tools/background.md).
    let mut app = verbose_app();
    app.begin_stream();
    app.start_tool("Bash", "seq 1 100", None);
    app.push_tool_output("35\n36\n");
    app.open_model_picker("anthropic/claude-3-haiku");
    app.set_models(three_models());
    let h = model_picker_height(&app, 60, 40).unwrap();
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let rows: Vec<String> = (0..h).map(|y| row(&buf, y, 60)).collect();
    let all = rows.join("\n");
    assert!(
        all.contains("● Bash(seq 1 100)"),
        "the running cell stays visible: {all}"
    );
    assert!(all.contains("36"), "…tailing its streamed output: {all}");
    assert!(
        all.contains("esc to interrupt"),
        "the status indicator stays: {all}"
    );
    assert!(
        all.contains("anthropic/claude-3-haiku"),
        "the picker renders too: {all}"
    );
    let cell = rows.iter().position(|r| r.contains("● Bash")).unwrap();
    let picker = rows.iter().position(|r| r.contains('❯')).unwrap();
    assert!(cell < picker, "the strip sits above the picker: {all}");
    // The cursor lands on the picker's painted search row, wherever the strip
    // has pushed it (the seat and the paint share one split).
    let (_, y) = cursor_position(buf.area, &app);
    assert_eq!(y as usize, picker, "the cursor sits on the search row");
}

#[test]
fn the_login_flow_keeps_the_running_turn_strip_above_it() {
    // `/login` opens mid-turn for the same reason and keeps the same strip.
    let mut app = login_app_provider();
    app.begin_stream();
    app.push_chunk("checking that for you");
    let h = key_onboarding_height(&app, 60, 40).unwrap();
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let rows: Vec<String> = (0..h).map(|y| row(&buf, y, 60)).collect();
    let all = rows.join("\n");
    assert!(
        all.contains("esc to interrupt"),
        "the status indicator stays: {all}"
    );
    assert!(
        all.contains("checking that for you"),
        "…over the streaming reply's preview: {all}"
    );
    assert!(all.contains("OpenRouter"), "the flow renders too: {all}");
    let status = rows
        .iter()
        .position(|r| r.contains("esc to interrupt"))
        .unwrap();
    let flow = rows.iter().position(|r| r.contains("OpenRouter")).unwrap();
    assert!(status < flow, "the strip sits above the flow: {all}");
    let (_, y) = cursor_position(buf.area, &app);
    assert!(
        rows[y as usize].contains('❯'),
        "the cursor sits on the painted filter row: {:?}",
        rows[y as usize]
    );
}

#[test]
fn cursor_position_stays_in_the_live_region_when_the_box_collapses() {
    // A tall queue on a short terminal leaves the input frame no rows at
    // all: Rect::inner returns Rect::ZERO (origin discarded) and the
    // hardware cursor used to teleport to the screen's top-left, sitting
    // over the scrollback.
    let mut app = App::new();
    for i in 0..20 {
        let text = format!("q{i}");
        app.queued.push_back(batch(&[text.as_str()]));
    }
    let area = Rect::new(0, 5, 30, 15);
    let (_, y) = cursor_position(area, &app);
    assert!(
        y >= area.y,
        "the cursor stays inside the live region (y={y}, region starts at {})",
        area.y
    );
}

#[test]
fn the_running_preview_hints_ctrl_b_but_the_committed_cell_does_not() {
    // The hint is live-only: the preview renderer appends it to the
    // running cell; the committed `tool_lines` never carry it. The hint
    // waits a few seconds (see below), so inject an elapsed past the delay.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "ping google.com -c 50", None);
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    let preview: Vec<String> = preview_tool_lines(&app, 80).iter().map(plain).collect();
    assert!(
        preview.iter().any(|l| l.ends_with(TOOL_BACKGROUND_HINT)),
        "the running preview hints Ctrl+B: {preview:?}"
    );
    let committed: Vec<String> =
        tool_lines(app.current_tool().unwrap(), 60, &PathDisplay::VERBATIM)
            .iter()
            .map(plain)
            .collect();
    assert!(
        !committed.iter().any(|l| l.contains("ctrl+b")),
        "the commit-path cell never carries the hint: {committed:?}"
    );
}

#[test]
fn the_ctrl_b_hint_does_not_move_the_composer_as_a_silent_command_finishes() {
    // `sleep 3` can be drawn just as Ctrl+B becomes eligible, before ToolEnd
    // reaches the loop. That frame must not grow the strip for one tick.
    for (mut app, shell) in [
        (App::new(), false),
        (verbose_app(), false),
        (App::new(), true),
    ] {
        if shell {
            app.begin_shell("sleep 3");
        } else {
            app.begin_stream();
            app.start_tool(
                "Bash",
                "sleep 3",
                Some(r#"{"command":"sleep 3","description":"Run sleep for three seconds"}"#),
            );
        }
        for width in [30, 100] {
            let shows_hint = |app: &App| {
                preview_tool_lines(app, width)
                    .iter()
                    .any(|line| plain(line).contains(TOOL_BACKGROUND_HINT))
            };
            app.set_command_elapsed(Some(Duration::from_millis(2999)));
            let before = preview_rows(&app, width);
            assert!(!shows_hint(&app));

            app.set_command_elapsed(Some(Duration::from_secs(3)));
            assert_eq!(
                preview_rows(&app, width),
                before,
                "Ctrl+B must not add a preview row at width {width}"
            );
            assert_eq!(shows_hint(&app), width == 100, "at width {width}");
            assert!(preview_tool_lines(&app, width).iter().all(|line| {
                !plain(line).contains(TOOL_BACKGROUND_HINT) || line.width() <= usize::from(width)
            }));
        }
        assert!(app.end_tool("Exit code: 0\n(no output)", true).is_some());
        let _ = app.place_resolved_tool();
        assert!(
            preview_tool_lines(&app, 100)
                .iter()
                .all(|line| !plain(line).contains(TOOL_BACKGROUND_HINT))
        );
    }
}

#[test]
fn the_ctrl_b_hint_is_left_out_of_a_row_it_would_be_cut_on() {
    // Whether it fits is asked of the columns the row is painted into. The
    // command's lam-alefs take two each, and a string's own width counts one.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "echo لا لا لا لا لا لا", None);
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    let mut shown = 0;
    for width in 30..=90 {
        for line in preview_tool_lines(&app, width) {
            let line = plain(&line);
            assert!(cols(&line) <= usize::from(width), "at {width}: {line:?}");
            shown += usize::from(line.contains(TOOL_BACKGROUND_HINT));
        }
    }
    assert!(shown > 0, "it shows where it fits");
}

#[test]
fn the_ctrl_b_hint_waits_a_few_seconds_before_showing() {
    // Like Claude Code: a command that finishes right away never shows the
    // Ctrl+B hint (it isn't needed) — the hint appears only once the
    // command has been running a few seconds. The boundary injects the
    // running command's own elapsed each frame (`set_command_elapsed`);
    // the preview gates the hint on it (docs/tools/background.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "ping google.com -c 50", None);
    let shows_hint = |app: &App| {
        preview_tool_lines(app, 80)
            .iter()
            .map(plain)
            .any(|l| l.ends_with(TOOL_BACKGROUND_HINT))
    };

    // Freshly started — no elapsed injected yet: no hint.
    assert!(!shows_hint(&app), "no hint the instant the command starts");
    // Under the delay: still no hint (a fast command stays clean).
    app.set_command_elapsed(Some(TOOL_BACKGROUND_HINT_DELAY - Duration::from_millis(1)));
    assert!(
        !shows_hint(&app),
        "no hint before the command has run a few seconds"
    );
    // At/past the delay: the hint appears.
    app.set_command_elapsed(Some(TOOL_BACKGROUND_HINT_DELAY));
    assert!(
        shows_hint(&app),
        "the hint shows once the command has run a few seconds"
    );
}

#[test]
fn a_running_shell_only_hints_ctrl_b_after_the_delay() {
    // The `!` shell run is the same: its own elapsed rides the status
    // (turn == command for a shell), so a quick `!` command never flashes
    // the hint, and a long one shows it after the delay.
    let mut app = App::new();
    app.begin_shell("sleep 30");
    let shows_hint = |app: &App| {
        preview_tool_lines(app, 60)
            .iter()
            .map(plain)
            .any(|l| l.ends_with(TOOL_BACKGROUND_HINT))
    };
    app.set_command_elapsed(Some(Duration::from_secs(1)));
    assert!(!shows_hint(&app), "a fast `!` command shows no hint");
    app.set_command_elapsed(Some(Duration::from_secs(4)));
    assert!(
        shows_hint(&app),
        "a long `!` command hints Ctrl+B after the delay"
    );
}

#[test]
fn a_wait_on_a_session_hints_that_ctrl_b_stops_waiting() {
    // Ctrl+B on `bashwait` or `bashsend` ends the wait, not the command:
    // the session already runs in the background, so the hint says what the
    // key does there. `bashkill` does not answer the key at all, so it hints
    // nothing (docs/tools/background.md).
    let hints = |name: &str| {
        let mut app = App::new();
        app.begin_stream();
        app.start_tool(name, "gh run watch 36209800650", None);
        app.set_command_elapsed(Some(TOOL_BACKGROUND_HINT_DELAY));
        preview_tool_lines(&app, 100)
            .iter()
            .map(plain)
            .filter_map(|line| line.find("(ctrl+b").map(|start| line[start..].to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(hints("Bash"), ["(ctrl+b to run in background)"]);
    assert_eq!(hints("BashWait"), ["(ctrl+b to stop waiting)"]);
    assert_eq!(hints("BashSend"), ["(ctrl+b to stop waiting)"]);
    assert_eq!(hints("BashKill"), Vec::<String>::new());
    // A waiting `agentoutput` too — the agent runs on (docs/agents/agent-tools.md).
    assert_eq!(hints("AgentOutput"), ["(ctrl+b to stop waiting)"]);
    assert_eq!(hints("AgentSend"), Vec::<String>::new());
    // And one for a server's task (docs/extensions/mcp-tasks.md).
    assert_eq!(hints("McpTaskOutput"), ["(ctrl+b to stop waiting)"]);
    assert_eq!(hints("McpTaskKill"), Vec::<String>::new());
}

#[test]
fn a_wait_for_a_servers_task_shows_what_it_is_doing_under_its_clock() {
    // docs/extensions/mcp-tasks.md
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "McpTaskOutput",
        "docs - render",
        Some(r#"{"task_id":"m1a2b3c4d","wait":300}"#),
    );
    app.push_tool_screen("", "Rendering page 2 of 12");
    app.push_tool_screen("", "Rendering page 3 of 12");
    app.set_command_elapsed(Some(Duration::from_secs(12)));
    let texts: Vec<String> = preview_tool_lines(&app, 100).iter().map(plain).collect();
    assert!(
        texts[0].contains("McpTaskOutput(docs - render)"),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Rendering page 3 of 12")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains("page 2")), "{texts:?}");
    assert!(
        texts.iter().any(|t| t.contains("(12s · wait 5m)")),
        "{texts:?}"
    );
}

#[test]
fn a_waiting_agentoutput_tails_the_agents_calls_under_its_wait_clock() {
    // The lead watches the agent work from its own transcript: each call the
    // agent starts streams into the waiting cell, which tails them like a
    // running command, under the wait the call asked for
    // (docs/agents/agent-tools.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "AgentOutput",
        "Fetch GitHub profile",
        Some(r#"{"agent_id":"a7k2m9x4q","wait":300}"#),
    );
    app.push_tool_screen(
        "Bash(curl -s https://api.github.com/users/linuztx)\nBash(curl -s https://api.github.com/users/linuztx/repos)\n",
        "",
    );
    app.set_command_elapsed(Some(Duration::from_secs(12)));
    let texts: Vec<String> = preview_tool_lines(&app, 100).iter().map(plain).collect();
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Bash(curl -s https://api.github.com/users/linuztx/repos)")),
        "the newest call is on screen: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("(12s · wait 5m)")),
        "under the wait it runs: {texts:?}"
    );
}

#[test]
fn a_waiting_batch_sibling_gets_no_ctrl_b_hint() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&[
        crate::stream::ToolCallSummary {
            name: "Bash".to_string(),
            args: "a".to_string(),
        },
        crate::stream::ToolCallSummary {
            name: "Bash".to_string(),
            args: "b".to_string(),
        },
    ]);
    app.start_tool("Bash", "a", None);
    // Past the hint delay so the running call shows its hint — the point
    // here is that the `⎿ Waiting…` sibling still gets none.
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    let preview: Vec<String> = preview_tool_lines(&app, 60).iter().map(plain).collect();
    let hints = preview.iter().filter(|l| l.contains("ctrl+b")).count();
    assert_eq!(hints, 1, "only the running call hints: {preview:?}");
}

#[test]
fn render_live_paints_the_focused_count_on_the_footer_row() {
    // The painted cells, not just the styled spans: the tint must cover
    // exactly the `1 shell` columns on the footer's model row — the
    // ` · ` separator before it stays untinted, so the highlight hugs the
    // indicator instead of bleeding across the footer.
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = App::new();
    app.set_session_info("kimi-k2", "~/repo");
    app.bg_started("bash_1", "ping x.com", None, true, None);
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let footer = footer_rows(&app, 0);
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, footer, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    // The model row: the region's second-to-last, over the workspace row.
    let y = h - 2;
    let model_row = row(&buf, y, 60);
    assert_eq!(
        model_row.trim_end(),
        "  ◆ kimi-k2 · 1 shell",
        "{model_row:?}"
    );
    // Column, not byte offset — the ` · ` separators are multi-byte.
    let byte = model_row.find("1 shell").expect("the count");
    let start = u16::try_from(cols(&model_row[..byte])).unwrap();
    for x in start..start + u16::try_from(cols("1 shell")).unwrap() {
        assert_eq!(buf[(x, y)].bg, footer_focus_bg(), "tinted at column {x}");
        assert_eq!(buf[(x, y)].fg, footer_focus_fg(), "ink at column {x}");
    }
    assert_ne!(
        buf[(start - 1, y)].bg,
        footer_focus_bg(),
        "the separator before the count stays clean"
    );
}

#[test]
fn the_manager_band_replaces_the_composer_in_render_live() {
    let mut app = App::new();
    app.bg_started("bash_1", "ping x.com", None, true, None);
    app.open_background_view();
    let h = background_view_height(&app, 60, 30).unwrap();
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let all: String = (0..h)
        .map(|y| row(&buf, y, 60))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("Background shells"), "the band renders: {all}");
    assert!(all.contains("1 running"));
    assert!(
        !all.contains('❯') || all.contains("❯ ping"),
        "no composer prompt — the band replaced it: {all}"
    );
}

#[test]
fn the_manager_band_keeps_the_running_tool_strip_above_it() {
    // The user report (docs/tools/background.md): mid-turn, opening the ↓ manager
    // hid the running tool's live cell and the status line — the band
    // replaced the whole region. It replaces the composer only: the
    // streaming strip stays above it, the running cell tailing its output
    // and the spinner status still ticking.
    let mut app = verbose_app();
    app.bg_started("bash_1", "sleep 100", None, true, None);
    app.begin_stream();
    app.start_tool("Bash", "seq 1 100", None);
    app.push_tool_output("35\n36\n");
    app.open_background_view();
    let h = background_view_height(&app, 60, 40).unwrap();
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let rows: Vec<String> = (0..h).map(|y| row(&buf, y, 60)).collect();
    let all = rows.join("\n");
    assert!(
        all.contains("● Bash(seq 1 100)"),
        "the running cell stays visible: {all}"
    );
    assert!(all.contains("36"), "…tailing its streamed output: {all}");
    assert!(
        all.contains("esc to interrupt"),
        "the status line stays: {all}"
    );
    assert!(all.contains("1 running"), "the band renders too: {all}");
    let cell = rows.iter().position(|r| r.contains("● Bash")).unwrap();
    let band = rows.iter().position(|r| r.contains("1 running")).unwrap();
    assert!(cell < band, "the strip sits above the band: {all}");
}

// --- the composer survives a tall preview under an open band
// (docs/rendering/table-streaming.md *The preview slot is budgeted*) ---

/// The reported bug's own shape: a wide GFM table streaming into a narrow
/// terminal, its grid taller than the region has rows.
const STREAMING_TABLE: &str = "\
## Stats\n\n\
| Metric | Value |\n\
|---|---|\n\
| Followers | 32 |\n\
| Following | 1 |\n\
| Public repos | 11 |\n\
| Public gists | 0 |\n\
| Account created | 2024-05-29 |\n\
| Last profile update | 2026-07-30 |";

/// Paint the conversation view the way the boundary does: the frontier
/// rendered once through a `StreamRender` under the budget's cap, its height
/// injected, the region sized from the fit — then the whole live region drawn.
fn paint_live_region(app: &mut App, text: &str, width: u16, term_height: u16) -> Buffer {
    let mut render = StreamRender::new();
    let _committed = render.commit(text, width);
    let preview = render.preview(
        text,
        width,
        stream_preview_max_rows(app, width, term_height),
    );
    app.set_stream_preview_rows(u16::try_from(preview.len()).unwrap());
    let band = band_rows(app, width);
    let height = live_height(
        &app.input,
        width,
        term_height,
        strip_has_status(app),
        fitted_preview_rows(app, width, term_height),
        crate::ui::tasks::task_rows(app, width),
        queued_rows(app, width),
        toast_rows(app),
        band,
        footer_rows(app, band),
        agent_list_rows(app),
    );
    let mut buf = buffer(width, height);
    render_live_with_preview(buf.area, &mut buf, app, Some(&preview));
    buf
}

#[test]
fn the_palette_over_a_streaming_table_keeps_the_composer_on_screen() {
    // The reported bug: mid-table, on a small terminal, pressing `/` made the
    // textarea vanish until the turn ended — the forming grid's preview had
    // been sized against a fixed chrome allowance that knew nothing about the
    // band, so the strip took every row the region had.
    let (width, term_height) = (51u16, 24u16);
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk(STREAMING_TABLE);
    app.set_status_times(Duration::from_secs(9), None);
    app.input = TextArea::from_text("/");
    app.command_menu = Some(crate::app::CommandMenu { selected: 0 });

    let buf = paint_live_region(&mut app, STREAMING_TABLE, width, term_height);
    let rows: Vec<String> = (0..buf.area.height).map(|y| row(&buf, y, width)).collect();
    let all = rows.join("\n");
    assert!(
        rows.iter().any(|r| r.starts_with("❯ /")),
        "the composer's prompt row is painted: {all}"
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.trim_end() == "─".repeat(width as usize))
            .count(),
        2,
        "both of the box's rules are painted: {all}"
    );
    assert!(all.contains("/clear"), "the palette shows below it: {all}");
    assert!(
        all.contains("Hatching…"),
        "and the turn's status line is still there: {all}"
    );
    assert!(
        all.contains('│'),
        "the forming grid still previews in what is left: {all}"
    );
}

#[test]
fn every_band_and_terminal_size_keeps_the_composer() {
    // The stress sweep behind that one case: a forming table, a thinking
    // block and a parallel tool batch — the three previews that can outgrow a
    // screen — under every band that can open below the box, at every
    // terminal height from the region's floor up. The composer's rules and
    // its text row survive all of them, and the strip never draws a row it
    // did not reserve (`render_live_with_preview`'s debug_assert, live here
    // because tests run with debug assertions on).
    let width = 51u16;
    for band in ["", "/", "?", "@src", "$sk"] {
        for kind in 0..3 {
            for term_height in LIVE_MIN_HEIGHT..30 {
                let mut app = App::new();
                app.begin_stream();
                match kind {
                    0 => app.push_chunk(STREAMING_TABLE),
                    1 => {
                        app.begin_reasoning();
                        app.push_thinking(&"a long reasoning line to wrap. ".repeat(20));
                    }
                    _ => {
                        let batch: Vec<crate::stream::ToolCallSummary> = (1..=9)
                            .map(|i| crate::stream::ToolCallSummary {
                                name: "Bash".to_string(),
                                args: format!("sleep {i}"),
                            })
                            .collect();
                        app.start_tool_batch(&batch);
                        app.start_tool("Bash", "sleep 1", None);
                    }
                }
                app.set_status_times(Duration::from_secs(9), None);
                app.input = TextArea::from_text(band);
                match band {
                    "/" => app.command_menu = Some(crate::app::CommandMenu { selected: 0 }),
                    "?" => app.shortcuts_open = true,
                    "@src" => {
                        app.file_search = Some(FileSearch {
                            query: "src".to_string(),
                            matches: (0..8)
                                .map(|i| crate::file_search::FileMatch {
                                    path: format!("src/module_{i}/main.rs"),
                                    score: 10,
                                })
                                .collect(),
                            selected: 0,
                            waiting: false,
                            truncated: false,
                            ..FileSearch::default()
                        });
                    }
                    _ => {}
                }
                let buf = paint_live_region(&mut app, STREAMING_TABLE, width, term_height);
                let rows: Vec<String> = (0..buf.area.height).map(|y| row(&buf, y, width)).collect();
                let ctx = format!("band={band:?} kind={kind} h={term_height}");
                assert!(
                    rows.iter().any(|r| r.starts_with('❯')),
                    "{ctx}: the composer keeps its prompt row:\n{}",
                    rows.join("\n")
                );
                assert!(
                    buf.area.height <= term_height,
                    "{ctx}: and the region never outgrows the terminal"
                );
            }
        }
    }
}

// --- the caret's own column (docs/input/textarea.md) ---

#[test]
fn a_word_that_would_touch_the_box_edge_wraps_instead() {
    // Two columns of the field are kept past its text: the caret's, and one
    // more so the caret is never in the terminal's last. `who` moves to the
    // next row and the caret sits after it. Filling the row used to leave
    // the caret no cell, and the wrap added an empty row for it, which read
    // as a newline the user never typed.
    let mut app = App::new();
    app.input.insert_str(&format!("{} who", ".".repeat(65)));
    assert_eq!(
        live_height(&app.input, 72, 24, false, 0, 0, 0, 0, 0, 0, 0),
        4,
        "two rules + two text rows, no empty third"
    );
    let area = Rect::new(0, 0, 72, 4);
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, &app);
    assert_eq!(row(&buf, 1, 72).trim_end(), format!("❯ {}", ".".repeat(65)));
    assert_eq!(row(&buf, 2, 72).trim_end(), "  who");
    assert_eq!(cursor_position(area, &app), (5, 2), "right after `who`");
}

/// The composer's text rows and its caret, painted at `width` with nothing
/// around them but its rules — none of them reaching the terminal's last two
/// columns, whatever the draft.
fn composer(app: &App, width: u16) -> (Vec<String>, (u16, u16)) {
    let height = live_height(&app.input, width, 200, false, 0, 0, 0, 0, 0, 0, 0);
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, app);
    let rows: Vec<String> = (1..height - 1)
        .map(|y| row(&buf, y, width).trim_end().to_string())
        .collect();
    for y in 1..height - 1 {
        for x in width - 2..width {
            assert_eq!(buf[(x, y)].symbol(), " ", "w={width}: {:?}", rows);
        }
    }
    let (x, y) = cursor_position(area, app);
    (rows, (x, y - 1))
}

#[test]
fn a_draft_that_reaches_the_box_edge_takes_its_caret_to_the_next_row() {
    // The reported paste: 84 characters in an 87-column terminal, exactly
    // what the box could hold. The caret stayed on the row, in the
    // terminal's very last column. The last character now brings it down,
    // and one character less leaves a free column on its right.
    let mut app = App::new();
    app.input.insert_str(&"l".repeat(83));
    assert_eq!(
        composer(&app, 87),
        (vec![format!("❯ {}", "l".repeat(83))], (85, 0)),
        "a full row: the caret, then the terminal's last column"
    );
    app.input.insert_char('.');
    assert_eq!(
        composer(&app, 87),
        (
            vec![format!("❯ {}", "l".repeat(83)), "  .".to_string()],
            (3, 1)
        ),
        "never an empty row under a full one"
    );
}

#[test]
fn the_caret_never_reaches_the_last_column_while_typing() {
    // Every draft length, the exact fits included, solid and in words,
    // narrow and wide characters.
    for width in [10u16, 23, 72] {
        for unit in ["x", "word ", "ab c", "\u{4f60}\u{597d}", "\u{4f60} a"] {
            let mut app = App::new();
            for (n, c) in unit.chars().cycle().take(200).enumerate() {
                app.input.insert_char(c);
                let (rows, (x, y)) = composer(&app, width);
                assert!(
                    x < width - 1,
                    "w={width} {unit:?}, {n} typed: the caret sits at column {x}"
                );
                assert_eq!(usize::from(y), rows.len() - 1, "on the last row");
            }
        }
    }
}

#[test]
fn every_character_typed_moves_the_caret_on() {
    // A word that ends on the box's edge used to take the space after it to
    // the next row as an indent, one column in; the next word's first letter
    // then dropped the space and landed on it, so the caret stood still for
    // a keystroke. A space past the edge is where the wrap breaks: the caret
    // goes to the start of the row the next word will take.
    let prose = "the quick brown fox jumps over the lazy dog while it is busy typing";
    for width in 8u16..60 {
        let mut app = App::new();
        let mut last = composer(&app, width).1;
        for c in prose.chars() {
            app.input.insert_char(c);
            let (rows, caret) = composer(&app, width);
            assert!(
                (caret.1, caret.0) > (last.1, last.0),
                "w={width}: {c:?} moved the caret from {last:?} to {caret:?}\n{}",
                rows.join("\n")
            );
            last = caret;
        }
    }
}

// --- a `write` streaming into its cell (docs/tools/write-streaming.md) ---

/// One streamed piece of a `write` under slot 0.
fn write_piece(name: &str, arguments: &str) -> crate::stream::ToolCallFragment {
    crate::stream::ToolCallFragment {
        index: 0,
        name: name.to_string(),
        arguments: arguments.to_string(),
    }
}

#[test]
fn a_streaming_write_takes_the_preview_slot_and_is_counted_exactly() {
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&write_piece(
        "write",
        r#"{"file_path":"a.py","content":"one\ntwo\nthr"#,
    ));
    let rows = preview_rows(&app, 60);
    let lines = preview_lines(&app, 60, None, rows);
    assert_eq!(usize::from(rows), lines.len(), "the count is the paint");
    let texts: Vec<String> = lines.iter().map(plain).collect();
    assert_eq!(
        texts,
        [
            "● Write(a.py)",
            "  ⎿  Writing 3 lines…",
            "      1 one",
            "      2 two",
            "      3 thr",
        ]
    );
}

#[test]
fn a_streaming_write_shows_in_the_painted_region() {
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&write_piece(
        "write",
        r#"{"file_path":"a.py","content":"print(1)\npri"#,
    ));
    let pv = preview_rows(&app, 60);
    let h = live_height(&app.input, 60, 30, true, pv, 0, 0, 0, 0, 0, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let all: String = (0..h)
        .map(|y| row(&buf, y, 60))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("Write(a.py)"), "{all}");
    assert!(all.contains("Writing 2 lines…"), "{all}");
    assert!(all.contains("1 print(1)"), "{all}");
}

#[test]
fn a_queued_write_previews_its_head_under_waiting() {
    // After the batch announcement the call is a queued cell — and it keeps
    // the file it streamed, not a bare `⎿ Waiting…` row, so the cell does
    // not collapse and then grow back when it resolves.
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&write_piece(
        "write",
        r#"{"file_path":"a.py","content":"one\ntwo\n"}"#,
    ));
    app.push_tool_call_fragment(&crate::stream::ToolCallFragment {
        index: 1,
        name: "bash".to_string(),
        arguments: r#"{"command":"ls"}"#.to_string(),
    });
    app.start_tool_batch(&[
        crate::stream::ToolCallSummary {
            name: "Bash".to_string(),
            args: "ls".to_string(),
        },
        crate::stream::ToolCallSummary {
            name: "Write".to_string(),
            args: "a.py".to_string(),
        },
    ]);
    app.start_tool("Bash", "ls", None);
    let texts: Vec<String> = preview_tool_lines(&app, 60).iter().map(plain).collect();
    let at = texts
        .iter()
        .position(|row| row == "● Write(a.py)")
        .expect("the queued write's header");
    assert_eq!(
        texts[at + 1..],
        ["  ⎿  Waiting…", "      1 one", "      2 two"],
        "{texts:#?}"
    );
}

#[test]
fn a_write_that_stops_waiting_for_its_path_re_signs_the_strip_flow() {
    // A header row the strip flowed into scrollback stays frozen until the
    // strip's flow key moves (docs/architecture/strip-flow.md), so whatever changes the
    // header must move it: here a round sealed on a `write` that never named
    // its path, whose content had already closed — the header drops its
    // `waiting for path…` note while its path and its window stay as they
    // were (docs/tools/write-streaming.md *Where it sits in the strip*).
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&write_piece("write", r#"{"content":"x\n"}"#));
    let waiting = crate::ui::live::strip_flow_key(&app);
    app.open_round(Vec::new());
    assert_ne!(crate::ui::live::strip_flow_key(&app), waiting);
}

// --- One build of the strip's live cells a frame (docs/performance/input-latency.md) ---

/// A turn whose strip is a running command tailing `lines` lines of output.
fn app_with_a_running_command(lines: usize) -> App {
    let mut app = verbose_app();
    app.begin_stream();
    app.start_tool("Bash", "make", None);
    for i in 1..=lines {
        app.push_tool_output(&format!("line {i}\n"));
    }
    app.set_command_elapsed(Some(Duration::from_secs(3)));
    app
}

/// The live region's height for `app` — the sum the boundary reserves.
fn region_height(app: &App, width: u16, height: u16) -> u16 {
    let band = band_rows(app, width);
    live_height(
        &app.input,
        width,
        height,
        strip_has_status(app),
        fitted_preview_rows(app, width, height),
        hang_rows(app, width),
        queued_rows(app, width),
        toast_rows(app),
        band,
        footer_rows(app, band),
        agent_list_rows(app),
    )
}

/// Everything one draw asks of the strip, in the boundary's order: the flow
/// check, the region's height (twice — the modal check takes one), the paint
/// and the cursor seat.
fn one_draw(app: &App, width: u16, height: u16) -> Buffer {
    let _ = view_flow_signature(app, width, height, 10_000);
    let _ = region_height(app, width, height);
    let mut buf = buffer(width, region_height(app, width, height));
    render_live(buf.area, &mut buf, app);
    let _ = cursor_position(buf.area, app);
    buf
}

#[test]
fn a_frame_builds_the_strips_live_cells_once() {
    // A draw sizes the strip's preview again and again before it paints it,
    // and every sizing used to build the cells to count them: a command's
    // whole tail, a `write`'s highlighted window, eight times a frame.
    let app = app_with_a_running_command(40);
    let before = live_cell_builds();
    let loose = one_draw(&app, 80, 24);
    assert!(
        live_cell_builds() - before > 1,
        "outside a frame every reading builds — the cost a frame saves"
    );
    let before = live_cell_builds();
    let framed = frame(|| one_draw(&app, 80, 24));
    assert_eq!(
        live_cell_builds() - before,
        1,
        "one build serves the whole frame"
    );
    assert_eq!(framed, loose, "and paints what a fresh build paints");
}

#[test]
fn a_frame_keeps_a_build_for_each_width_it_is_asked_at() {
    let app = app_with_a_running_command(40);
    let before = live_cell_builds();
    frame(|| {
        for _ in 0..3 {
            assert_eq!(preview_rows(&app, 80), preview_rows(&app, 80));
            assert_eq!(preview_rows(&app, 30), preview_rows(&app, 30));
        }
    });
    assert_eq!(live_cell_builds() - before, 2);
}

#[test]
fn a_frame_opened_inside_another_is_part_of_it() {
    let app = app_with_a_running_command(40);
    let before = live_cell_builds();
    frame(|| {
        let outer = preview_rows(&app, 80);
        let inner = frame(|| preview_rows(&app, 80));
        assert_eq!(outer, inner);
        // …and the inner one closing does not end the outer.
        assert_eq!(preview_rows(&app, 80), outer);
    });
    assert_eq!(live_cell_builds() - before, 1);
}

#[test]
fn each_frame_reads_the_state_it_opens_on() {
    // Nothing outlives its frame: the next one builds from the conversation
    // as it then is.
    let mut app = app_with_a_running_command(2);
    let short = frame(|| preview_rows(&app, 80));
    app.push_tool_output("line 3\nline 4\n");
    let grown = frame(|| preview_rows(&app, 80));
    assert_eq!(grown, short + 2, "two more rows of output, two more rows");
    let _ = app.end_tool("Exit code: 0\ndone", true);
    assert_eq!(
        frame(|| preview_rows(&app, 80)),
        0,
        "the call resolved: nothing live is left to preview"
    );
}

#[test]
fn outside_a_frame_nothing_is_kept() {
    // The loop reads the strip's height right after a state change, with no
    // draw around it — to reseat the region before a commit. Such a reading
    // must be of the state as it is.
    let mut app = app_with_a_running_command(2);
    let short = preview_rows(&app, 80);
    app.push_tool_output("line 3\nline 4\n");
    assert_eq!(preview_rows(&app, 80), short + 2);
    // …and a frame that has closed left nothing behind either.
    let framed = frame(|| preview_rows(&app, 80));
    app.push_tool_output("line 5\n");
    assert_eq!(
        preview_rows(&app, 80),
        framed,
        "a fifth line: still four rows"
    );
    let _ = app.end_tool("Exit code: 0", true);
    assert_eq!(preview_rows(&app, 80), 0);
}

#[test]
fn a_frame_that_panics_leaves_nothing_open() {
    let mut app = app_with_a_running_command(2);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        frame(|| {
            let _ = preview_rows(&app, 80);
            panic!("a draw that failed part-way");
        })
    }));
    assert!(caught.is_err());
    // No frame is open: readings are fresh again.
    let before = preview_rows(&app, 80);
    app.push_tool_output("line 3\nline 4\n");
    assert_eq!(preview_rows(&app, 80), before + 2);
}

#[test]
fn an_agent_views_strip_is_one_build_a_frame_too() {
    // The session view sizes and paints the viewed agent's cells through the
    // same walk (docs/agents/agent-view-streaming.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Build the thing", false)]);
    app.apply_agent_event(
        "a1",
        &crate::stream::StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "make".into(),
            detail: None,
            arguments: None,
        },
    );
    app.open_agent_view("a1");
    assert!(app.viewed_agent().is_some(), "the session view is open");
    let before = live_cell_builds();
    let framed = frame(|| one_draw(&app, 80, 24));
    assert_eq!(live_cell_builds() - before, 1);
    assert_eq!(framed, one_draw(&app, 80, 24));
}

// ===== the thread title on the composer's rule (docs/screen/thread-title.md) =====

/// An app whose conversation the model titled `title`.
fn titled(title: &str) -> App {
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/repo");
    app.record_user_message("who is the current world chess champ");
    let request = app.thread_title_request().expect("a message to name");
    assert!(app.apply_thread_title(crate::thread_title::TitleAnswer {
        round: request.round(),
        title: Some(title.to_string()),
    }));
    app
}

/// The composer's top rule — the row right above the `❯` prompt — as text,
/// and its row.
fn composer_rule(app: &App, area: Rect) -> (String, u16, Buffer) {
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, app);
    let rows: Vec<String> = (0..area.height).map(|y| row(&buf, y, area.width)).collect();
    let prompt = rows
        .iter()
        .position(|r| r.starts_with('❯'))
        .expect("the composer prompt");
    let y = u16::try_from(prompt - 1).expect("a small row");
    (rows[prompt - 1].trim_end().to_string(), y, buf)
}

#[test]
fn the_conversations_title_rides_the_composer_rule_as_a_lit_chip() {
    // Right-aligned into the rule exactly as the agent session view's label
    // is: the lit chip — the theme's accent under its on-accent ink, the
    // padding inside the fill — then one rule glyph.
    use crate::ui::theme::{agent_view_label_bg, agent_view_label_fg, border_color};
    let app = titled("Current world chess champion");
    let (rule, y, buf) = composer_rule(&app, Rect::new(0, 0, 76, 24));
    assert_eq!(
        rule,
        format!("{} Current world chess champion ─", "─".repeat(45))
    );
    for x in 45..75u16 {
        let cell = &buf[(x, y)];
        assert_eq!(cell.bg, agent_view_label_bg(), "the fill at {x}: {cell:?}");
        assert_eq!(cell.fg, agent_view_label_fg(), "the ink at {x}: {cell:?}");
    }
    for x in (0..45u16).chain(75..76) {
        let cell = &buf[(x, y)];
        assert_eq!(cell.fg, border_color(), "the rule's colour at {x}");
        assert_eq!(cell.bg, Color::Reset, "no fill outside the chip at {x}");
    }
}

#[test]
fn a_long_title_keeps_its_head_and_closes_with_an_ellipsis() {
    // Half the rule at most, so the rest still reads as a rule.
    let app = titled("Investigate the flaky payment webhook retries in staging");
    let (rule, _, _) = composer_rule(&app, Rect::new(0, 0, 76, 24));
    assert_eq!(
        rule,
        format!("{} Investigate the flaky payment webh… ─", "─".repeat(38))
    );
}

#[test]
fn a_conversation_without_a_title_keeps_a_bare_rule() {
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/repo");
    app.record_user_message("hi");
    let (rule, _, _) = composer_rule(&app, Rect::new(0, 0, 76, 24));
    assert_eq!(rule, "─".repeat(76));
}

#[test]
fn the_title_leaves_the_rule_with_its_setting_off() {
    let mut app = titled("Current world chess champion");
    app.settings_mut().thread_title = false;
    let (rule, _, _) = composer_rule(&app, Rect::new(0, 0, 76, 24));
    assert_eq!(rule, "─".repeat(76));
}

#[test]
fn an_agent_view_names_its_agent_and_going_back_brings_the_title_back() {
    let mut app = titled("Current world chess champion");
    app.begin_stream();
    app.start_agent_group(
        false,
        &[crate::stream::AgentSpec {
            id: "a1".into(),
            description: "Greet user".into(),
            agent_type: "general-purpose".into(),
            prompt: "say hello".into(),
            background: false,
            call_id: None,
            arguments: None,
        }],
    );
    let area = Rect::new(0, 0, 76, 24);
    app.open_agent_view("a1");
    let (rule, _, _) = composer_rule(&app, area);
    assert_eq!(rule, format!("{} Greet user ─", "─".repeat(63)));
    app.close_agent_view();
    let (rule, _, _) = composer_rule(&app, area);
    assert_eq!(
        rule,
        format!("{} Current world chess champion ─", "─".repeat(45))
    );
}

/// `/cd src` sent, its directory looked at for `elapsed`
/// (`docs/sessions/cd.md`).
pub(super) fn changing_directory(elapsed: Duration) -> App {
    let mut app = App::new();
    app.on_paste("/cd src");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.begin_cd();
    app.set_cd_elapsed(elapsed);
    app
}

fn strip(app: &App, width: u16) -> Vec<Line<'static>> {
    preview_lines(app, width, None, preview_rows(app, width))
}

#[test]
fn a_directory_slow_to_answer_has_a_row_in_the_strip() {
    let quick = changing_directory(CD_HEAD_START - Duration::from_millis(1));
    assert!(strip(&quick, 60).is_empty(), "it would only flash");

    let mut app = changing_directory(CD_HEAD_START);
    let lines = strip(&app, 60);
    assert_eq!(
        lines.iter().map(plain).collect::<Vec<_>>(),
        ["● Changing directory… (esc to interrupt)"]
    );
    let label = &lines[0].spans[1];
    assert_eq!(label.style.fg, Some(tool_name_color()));
    assert!(label.style.add_modifier.contains(Modifier::BOLD));
    assert_eq!(lines[0].spans[2].style.fg, Some(tool_dim_color()));
    // It is at work, so its bullet blinks like a running call's.
    let bullet = |app: &App| strip(app, 60)[0].spans[0].clone();
    let lit = bullet(&app);
    app.set_pulse(TOOL_PULSE_PERIOD / 2);
    assert_ne!(bullet(&app), lit);
    // Let go, it is gone, and so is the room it took.
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(strip(&app, 60).is_empty());
    assert_eq!(preview_rows(&app, 60), 0);
}

#[test]
fn a_narrow_row_gives_up_the_key_before_it_is_cut() {
    let app = changing_directory(CD_HEAD_START);
    for width in 1..=60 {
        let lines = strip(&app, width);
        assert_eq!(lines.len(), 1, "{width}");
        let row = plain(&lines[0]);
        assert!(cols(&row) <= usize::from(width.max(3)), "{width}: {row}");
    }
    let row = |width| plain(&strip(&app, width)[0]);
    assert!(row(40).ends_with("(esc to interrupt)"));
    assert_eq!(row(39), "● Changing directory…");
    assert_eq!(row(20), "● Changing director…");
}

#[test]
fn a_finished_agents_session_view_shows_the_row_too() {
    // `/cd` works there, and the main strip's rows are not that view's.
    let mut app = changing_directory(CD_HEAD_START);
    app.start_agent_group(true, &[spec("a1", "Audit", true)]);
    app.apply_agent_event("a1", &crate::stream::StreamEvent::StreamDone);
    app.open_agent_view("a1");
    assert_eq!(
        plain(&strip(&app, 60)[0]),
        "● Changing directory… (esc to interrupt)"
    );
}
