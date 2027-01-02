//! The collapsed read/search group's two looks and where they show
//! (`docs/tools/tool-groups.md`): the live `● Reading 1 file…` cell over its `⎿`
//! hint in the strip, the settled bullet-less `Read 1 file (ctrl+o to
//! expand)` line in scrollback, and a rebuild that agrees with both.

use super::*;
use crate::app::Reasoning;
use crate::ui::live::preview_lines;
use crate::ui::theme::{
    TOOL_PULSE_PERIOD, reasoning_label_color, tool_dim_color, tool_running_color,
};
use crate::ui::tool_group::{live_group_lines, tool_group_lines};
use crate::ui::wrap::cols;

fn ok(name: &str, args: &str) -> HistoryItem {
    HistoryItem::Tool(tool(name, args, ToolStatus::Ok, "out"))
}

fn thought(secs: u64) -> HistoryItem {
    HistoryItem::Reasoning(Reasoning {
        text: "hmm".to_string(),
        secs,
        tokens: 0,
        timestamp: String::new(),
    })
}

fn texts(lines: &[Line]) -> Vec<String> {
    lines.iter().map(plain).collect()
}

/// An app mid-turn whose open group holds a resolved read of `path`.
fn holding_a_read(path: &str) -> App {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Read", path, None);
    app.end_tool("1 x", true);
    assert_eq!(app.place_resolved_tool(), crate::app::ToolPlacement::Held);
    app
}

#[test]
fn a_settled_group_is_one_dim_bullet_less_line_in_the_references_clause_order() {
    let items = [
        ok("Read", "mathutil.py"),
        ok("Bash", "grep -rn add ."),
        ok("Bash", "ls -la"),
    ];
    let lines = tool_group_lines(&items, 0..items.len(), 100, &PathDisplay::VERBATIM);
    assert_eq!(
        texts(&lines),
        ["Searched for 1 pattern, read 1 file, listed 1 directory (ctrl+o to expand)"]
    );
    assert!(
        lines[0]
            .spans
            .iter()
            .all(|span| span.style.fg == Some(reasoning_label_color())),
        "dim throughout, the settled thought's dress: {:?}",
        lines[0]
    );
}

#[test]
fn a_powershell_group_shows_the_command_and_its_exit_status() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "PowerShell",
        "Get-Item missing.txt",
        Some(r#"{"command":"Get-Item missing.txt","description":"Inspect the file"}"#),
    );
    app.end_tool("Exit code: 1\nNot found", false)
        .expect("running tool");
    assert_eq!(app.place_resolved_tool(), crate::app::ToolPlacement::Held);
    let live = texts(&live_group_lines(&app, 100, None, true)).join("\n");
    assert!(live.contains("Inspect the file…"), "{live}");
    assert!(live.contains("$ Get-Item missing.txt (exit 1)"), "{live}");
}

#[test]
fn the_clauses_count_in_the_plural_and_the_counts_stand_out() {
    let items = [
        ok("Read", "a.py"),
        ok("Read", "b.py"),
        ok("Bash", "cat c.py"),
        ok("Bash", "ls"),
        ok("Bash", "ls src"),
    ];
    let lines = tool_group_lines(&items, 0..items.len(), 100, &PathDisplay::VERBATIM);
    assert_eq!(
        texts(&lines),
        ["Read 3 files, listed 2 directories (ctrl+o to expand)"]
    );
    let count = lines[0]
        .spans
        .iter()
        .find(|span| span.content == "3")
        .expect("the count is its own span");
    assert!(count.style.add_modifier.contains(Modifier::BOLD));
}

#[test]
fn the_thoughts_a_group_held_leave_only_its_line() {
    // A thought that settled while the group was open shows nowhere inline:
    // the group's line is all the conversation shows of the run, and Ctrl+O
    // has every thought (docs/tools/tool-groups.md *Thoughts*).
    let items = [
        ok("Read", "a.py"),
        thought(2),
        ok("Bash", "ls -la"),
        thought(1),
    ];
    let lines = tool_group_lines(&items, 0..items.len(), 100, &PathDisplay::VERBATIM);
    assert_eq!(
        texts(&lines),
        ["Read 1 file, listed 1 directory (ctrl+o to expand)"]
    );
}

#[test]
fn only_a_thought_outside_the_group_keeps_its_line() {
    // The thought before the first read is no part of the group; the ones
    // between and after its calls are, and stay out of the conversation —
    // until Verbose output gives every call and every thought a cell again.
    let history = vec![
        msg(Role::User, "look around"),
        thought(3),
        ok("Bash", "ls -la"),
        thought(2),
        ok("Read", "a.py"),
        thought(1),
        msg(Role::Assistant, "Done."),
    ];
    let thoughts = |verbose: bool| -> Vec<String> {
        texts(&conversation_lines(
            &history,
            80,
            &PathDisplay::VERBATIM,
            verbose,
        ))
        .into_iter()
        .filter(|row| row.starts_with("Thought for"))
        .collect()
    };
    assert_eq!(thoughts(false), ["Thought for 3s (ctrl+o to expand)"]);
    assert_eq!(thoughts(true).len(), 3, "{:#?}", thoughts(true));
}

#[test]
fn a_narrow_terminal_drops_the_hint_before_it_cuts_the_clauses() {
    let items = [ok("Read", "a.py"), ok("Bash", "ls -la")];
    let line = &tool_group_lines(&items, 0..items.len(), 34, &PathDisplay::VERBATIM)[0];
    assert_eq!(plain(line), "Read 1 file, listed 1 directory");
    let line = &tool_group_lines(&items, 0..items.len(), 20, &PathDisplay::VERBATIM)[0];
    assert!(cols(&plain(line)) <= 20, "{:?}", plain(line));
    assert!(plain(line).ends_with('…'), "{:?}", plain(line));
}

#[test]
fn the_conversation_collapses_a_run_of_reads_unless_verbose() {
    let history = vec![
        msg(Role::User, "what does mathutil do?"),
        ok("Read", "mathutil.py"),
        ok("Bash", "ls -la"),
        msg(Role::Assistant, "It adds numbers."),
    ];
    let collapsed = texts(&conversation_lines(
        &history,
        80,
        &PathDisplay::VERBATIM,
        false,
    ));
    assert!(
        collapsed.contains(&"Read 1 file, listed 1 directory (ctrl+o to expand)".to_string()),
        "{collapsed:#?}"
    );
    assert!(
        !collapsed.iter().any(|row| row.starts_with("● Read(")),
        "{collapsed:#?}"
    );
    let verbose = texts(&conversation_lines(
        &history,
        80,
        &PathDisplay::VERBATIM,
        true,
    ));
    assert!(
        verbose
            .iter()
            .any(|row| row.starts_with("● Read(mathutil.py)")),
        "{verbose:#?}"
    );
    assert!(
        verbose.iter().any(|row| row.starts_with("● Bash(ls -la)")),
        "{verbose:#?}"
    );
    assert!(
        !verbose.iter().any(|row| row.contains("listed 1 directory")),
        "{verbose:#?}"
    );
}

#[test]
fn a_call_that_is_not_a_read_keeps_its_cell_between_two_groups() {
    let history = vec![
        ok("Read", "a.py"),
        HistoryItem::Tool(tool("Edit", "a.py", ToolStatus::Ok, "Updated a.py")),
        ok("Read", "a.py"),
    ];
    let rows = texts(&conversation_lines(
        &history,
        80,
        &PathDisplay::VERBATIM,
        false,
    ));
    assert_eq!(
        rows.iter()
            .filter(|row| row.as_str() == "Read 1 file (ctrl+o to expand)")
            .count(),
        2,
        "{rows:#?}"
    );
    assert!(
        rows.iter().any(|row| row.starts_with("● Edit(a.py)")),
        "{rows:#?}"
    );
}

#[test]
fn a_rebuild_leaves_out_the_group_still_open() {
    let history = vec![msg(Role::User, "look"), ok("Read", "a.py")];
    assert_eq!(
        committed_history(&history, &VecDeque::new(), Some(1), false).len(),
        1,
        "the held read is the strip's, not scrollback's"
    );
    assert_eq!(
        committed_history(&history, &VecDeque::new(), None, false).len(),
        2
    );
}

#[test]
fn the_live_cell_counts_the_held_and_the_running_reads_under_a_blinking_bullet() {
    let mut app = holding_a_read("mathutil.py");
    // The read has had the row for its hold when the listing starts, so the
    // listing's value is on the row at the next tick (docs/tools/tool-groups.md).
    app.advance_group_hint(Duration::ZERO);
    app.start_tool("Bash", "ls -la", None);
    app.advance_group_hint(crate::app::GROUP_HINT_HOLD);
    let lines = live_group_lines(&app, 80, Some(Duration::ZERO), true);
    assert_eq!(
        texts(&lines),
        [
            "● Reading 1 file, listing 1 directory… (ctrl+o to expand)",
            "  ⎿  $ ls -la",
        ]
    );
    assert_eq!(lines[0].spans[0].style.fg, Some(tool_running_color()));
    let hidden = live_group_lines(&app, 80, Some(TOOL_PULSE_PERIOD / 2), true);
    assert!(
        plain(&hidden[0]).starts_with("  Reading 1 file"),
        "the bullet blinks, the text holds its column: {:?}",
        plain(&hidden[0])
    );
}

#[test]
fn a_parallel_batch_shows_its_first_calls_value_first_then_the_next() {
    // docs/tools/tool-groups.md *The hint row*: a read and a listing in one round,
    // both resolved before a frame was drawn. The row used to jump straight
    // to the listing; each value now holds it for GROUP_HINT_HOLD in turn.
    let mut app = App::new();
    app.begin_stream();
    let batch: Vec<crate::stream::ToolCallSummary> = [("Read", "README.md"), ("Bash", "ls -la")]
        .iter()
        .map(|(name, args)| crate::stream::ToolCallSummary {
            name: (*name).to_string(),
            args: (*args).to_string(),
        })
        .collect();
    app.start_tool_batch(&batch);
    for (name, args) in [("Read", "README.md"), ("Bash", "ls -la")] {
        app.start_tool(name, args, None);
        app.end_tool("out", true).expect("running");
        app.place_resolved_tool();
    }
    let t0 = Duration::from_secs(5);
    app.advance_group_hint(t0);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true)),
        [
            "● Reading 1 file, listing 1 directory… (ctrl+o to expand)",
            "  ⎿  README.md",
        ]
    );
    app.advance_group_hint(t0 + crate::app::GROUP_HINT_HOLD);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true)),
        [
            "● Reading 1 file, listing 1 directory… (ctrl+o to expand)",
            "  ⎿  $ ls -la",
        ]
    );
}

#[test]
fn a_command_running_two_seconds_shows_its_clock_on_the_hint_row() {
    // The reference's collapsed group does the same, so a long search does
    // not look frozen: the command's own clock, then how much it has printed.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "grep -rn todo .", None);
    app.set_command_elapsed(Some(Duration::from_millis(1900)));
    let row = |app: &App| texts(&live_group_lines(app, 80, None, true))[1].clone();
    assert_eq!(row(&app), "  ⎿  $ grep -rn todo .");
    app.set_command_elapsed(Some(Duration::from_secs(12)));
    assert_eq!(row(&app), "  ⎿  $ grep -rn todo . (12s)");
    app.push_tool_output("a.rs:1: todo\n");
    assert_eq!(row(&app), "  ⎿  $ grep -rn todo . (12s · 1 line)");
    app.push_tool_output("b.rs:2: todo\n");
    app.set_command_elapsed(Some(Duration::from_secs(65)));
    assert_eq!(row(&app), "  ⎿  $ grep -rn todo . (1m 5s · 2 lines)");
    // A row too narrow for both keeps the whole command and moves the clock,
    // whole, under it.
    assert_eq!(
        texts(&live_group_lines(&app, 34, None, true))[1..],
        ["  ⎿  $ grep -rn todo .", "       (1m 5s · 2 lines)"]
    );
}

#[test]
fn the_last_output_line_cannot_push_a_clipped_commands_clock_onto_a_new_row() {
    // At 87 columns the date's "(2s · 1 line)" fits exactly. The weather
    // can reach the screen one frame before ToolEnd, with one more "s".
    let command = concat!(
        "TZ=Europe/Warsaw date '+%A, %B %-d, %Y, %-I:%M %p %Z'; curl -sS --max-time 12 ",
        "'https://wttr.in/Warsaw?format=j1' | python3 -c 'import json,sys; ",
        "d=json.load(sys.stdin); print(d[\"current_condition\"][0])'",
    );
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", command, None);
    app.push_tool_screen("", "Warsaw time");
    app.set_command_elapsed(Some(Duration::from_secs(2)));
    let preview = |app: &App| texts(&crate::ui::live::preview_tool_lines(app, 87));
    let before = preview(&app);
    assert_eq!(before.len(), 3);
    assert_eq!(cols(&before[2]), 87);
    assert!(before[2].ends_with("json,sys;… (2s · 1 line)"));

    app.push_tool_screen("", "Warsaw time\nObserved weather");
    let after = preview(&app);
    assert_eq!(after.len(), before.len(), "{after:#?}");
    assert_eq!(after[..2], before[..2]);
    assert!(after[2].ends_with("… (2s · 2 lines)"));
    assert!(cols(&after[2]) <= 87);

    app.end_tool("Exit code: 0\nWarsaw time\nObserved weather", true);
    app.place_resolved_tool();
    assert_eq!(usize::from(preview_rows(&app, 87)), before.len());
}

#[test]
fn a_clipped_command_makes_room_for_the_clock_in_display_columns() {
    // Both the two-row cut and the 160-column cut can leave a full last
    // row. Keep the earlier rows intact even when a wide glyph has to go.
    let command = format!("echo {}", "界".repeat(90));
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", &command, None);
    app.push_tool_output(&"line\n".repeat(10));
    for width in [40, 90, 167] {
        app.set_command_elapsed(None);
        let before = texts(&live_group_lines(&app, width, None, true));
        let last = before.len() - 1;
        assert!(before[last].ends_with('…'));
        app.set_command_elapsed(Some(Duration::from_secs(65)));
        let after = texts(&live_group_lines(&app, width, None, true));
        assert_eq!(after.len(), before.len(), "{after:#?}");
        assert_eq!(after[..last], before[..last]);
        assert!(
            after[last].ends_with("界… (1m 5s · 10 lines)"),
            "{after:#?}"
        );
        assert!(cols(&after[last]) <= usize::from(width));
    }
}

#[test]
fn a_grouped_command_counts_only_what_it_printed_since_the_last_frame() {
    // The hint row's `· N lines` counted by copying every line the command
    // had printed, every frame: a grouped `grep -r` over a big tree cost the
    // whole of its output per frame, and every key typed meanwhile waited
    // on it. Settled lines are counted once, as they settle
    // (`docs/tools/tool-streaming.md` *A flood costs what it adds*).
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "grep -rn todo .", None);
    app.set_command_elapsed(Some(Duration::from_secs(12)));
    let printed: String = (0..5_000)
        .map(|i| format!("src/{i}.rs:1: todo\n"))
        .collect();
    app.push_tool_output(&printed);
    let row = |app: &App| texts(&live_group_lines(app, 80, None, true))[1].clone();
    assert_eq!(row(&app), "  ⎿  $ grep -rn todo . (12s · 5000 lines)");
    for more in 1..=5 {
        app.push_tool_output("src/x.rs:1: todo\n");
        let before = crate::ui::tool::display_lines_split();
        let shown = row(&app);
        let split = crate::ui::tool::display_lines_split() - before;
        assert_eq!(
            shown,
            format!("  ⎿  $ grep -rn todo . (12s · {} lines)", 5_000 + more)
        );
        assert!(
            split <= 5,
            "frame {more} copied {split} lines to count them"
        );
    }
    // A line still arriving counts as printed, as before.
    app.push_tool_output("src/y.rs:1: to");
    assert_eq!(row(&app), "  ⎿  $ grep -rn todo . (12s · 5006 lines)");
}

#[test]
fn the_clock_rides_only_the_running_commands_own_value() {
    // A row still showing an earlier call's value never wears the clock of
    // the command running behind it.
    let mut app = holding_a_read("mathutil.py");
    app.start_tool("Bash", "grep -rn todo .", None);
    app.set_command_elapsed(Some(Duration::from_secs(12)));
    let t0 = Duration::from_secs(5);
    app.advance_group_hint(t0);
    let row = |app: &App| texts(&live_group_lines(app, 80, None, true))[1].clone();
    assert_eq!(row(&app), "  ⎿  mathutil.py");
    app.advance_group_hint(t0 + crate::app::GROUP_HINT_HOLD);
    assert_eq!(row(&app), "  ⎿  $ grep -rn todo . (12s)");
}

#[test]
fn between_calls_the_open_group_keeps_its_last_read_as_the_hint() {
    let app = holding_a_read("mathutil.py");
    let lines = live_group_lines(&app, 80, Some(Duration::ZERO), true);
    assert_eq!(
        texts(&lines),
        ["● Reading 1 file… (ctrl+o to expand)", "  ⎿  mathutil.py",]
    );
}

#[test]
fn a_short_command_hint_shows_each_of_its_lines_as_typed() {
    // Each line of a short command on a row of its own, its spacing as typed,
    // hanging under the text after the `$ ` — a longer one is cut (below).
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "Bash",
        "grep -rn  \"def add\"   src\ngrep -rn \"def sub\" src",
        None,
    );
    let lines = live_group_lines(&app, 80, None, true);
    assert_eq!(
        texts(&lines),
        [
            "● Searching for 1 pattern… (ctrl+o to expand)",
            "  ⎿  $ grep -rn  \"def add\"   src",
            "       grep -rn \"def sub\" src",
        ]
    );
}

#[test]
fn a_long_command_wraps_under_the_hint_instead_of_being_cut() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "Bash",
        "grep -rn \"fn render\" src/ui src/app src/tui",
        None,
    );
    assert_eq!(
        texts(&live_group_lines(&app, 34, None, true))[1..],
        [
            "  ⎿  $ grep -rn \"fn render\" src/ui",
            "       src/app src/tui",
        ]
    );
}

#[test]
fn a_long_command_on_the_row_is_cut_the_way_its_cell_header_is() {
    // A heredoc writing a whole file is two rows, not the file: its first two
    // lines, the `…` on the last kept word — the verbose cell's `● Bash(…)`
    // header's own cut (`docs/tools/tool-groups.md` *What the row says*). Ctrl+O
    // keeps the whole command.
    let script =
        "cat > snake.py << 'EOF'\nimport curses\nimport random\n\ndef main():\n    pass\nEOF";
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", script, None);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true))[1..],
        ["  ⎿  $ cat > snake.py << 'EOF'", "       import curses…"]
    );
    // The clock still rides the end of the cut row.
    app.set_command_elapsed(Some(Duration::from_secs(12)));
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true))[1..],
        [
            "  ⎿  $ cat > snake.py << 'EOF'",
            "       import curses… (12s)"
        ]
    );
    // One line past the header's 160 columns stops at them…
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "Bash",
        &format!("echo {}", vec!["word"; 60].join(" ")),
        None,
    );
    assert_eq!(
        texts(&live_group_lines(&app, 200, None, true))[1..],
        [format!("  ⎿  $ echo {}…", vec!["word"; 31].join(" "))]
    );
    // …and a terminal too narrow to hold those in two rows stops at the second.
    let narrow = texts(&live_group_lines(&app, 40, None, true));
    assert_eq!(narrow.len(), 3, "{narrow:#?}");
    assert!(narrow[2].ends_with('…'), "{narrow:#?}");
    assert!(narrow.iter().all(|row| cols(row) <= 40), "{narrow:#?}");
    // A commit's `"$(cat <<'EOF' … EOF)"` message is the message, as on the
    // header: the scaffolding says nothing about the command.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "Bash",
        "git commit -m \"$(cat <<'EOF'\nCut a long command on the row\nEOF\n)\"",
        None,
    );
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true))[1..],
        ["  ⎿  $ git commit -m \"Cut a long command on the row\""]
    );
}

#[test]
fn verbose_output_has_no_live_group() {
    let mut app = holding_a_read("a.py");
    app.settings_mut().verbose = true;
    assert!(live_group_lines(&app, 80, None, true).is_empty());
}

#[test]
fn the_strip_shows_the_open_group_between_rounds() {
    // The read resolved and the model is writing its next call: the cell
    // stays up, its bullet still blinking, until something else arrives.
    let app = holding_a_read("mathutil.py");
    let rows = preview_rows(&app, 80);
    let preview = preview_lines(&app, 80, None, rows);
    assert_eq!(usize::from(rows), preview.len());
    assert_eq!(
        texts(&preview),
        ["● Reading 1 file… (ctrl+o to expand)", "  ⎿  mathutil.py",]
    );
}

#[test]
fn the_strip_shows_the_group_over_the_rest_of_its_batch() {
    let mut app = holding_a_read("a.py");
    let batch: Vec<crate::stream::ToolCallSummary> = [("Bash", "ls -la"), ("Write", "b.py")]
        .iter()
        .map(|(name, args)| crate::stream::ToolCallSummary {
            name: (*name).to_string(),
            args: (*args).to_string(),
        })
        .collect();
    app.advance_group_hint(Duration::ZERO);
    app.start_tool_batch(&batch);
    app.start_tool("Bash", "ls -la", None);
    app.advance_group_hint(crate::app::GROUP_HINT_HOLD);
    let rows = preview_rows(&app, 80);
    let preview = texts(&preview_lines(&app, 80, None, rows));
    assert_eq!(usize::from(rows), preview.len());
    assert_eq!(
        preview[..4],
        [
            "● Reading 1 file, listing 1 directory… (ctrl+o to expand)".to_string(),
            "  ⎿  $ ls -la".to_string(),
            String::new(),
            "● Write(b.py)".to_string(),
        ],
        "{preview:#?}"
    );
    assert!(
        preview.iter().any(|row| row.contains("Waiting…")),
        "{preview:#?}"
    );
}

#[test]
fn a_thinking_phase_inside_the_group_leaves_the_strip_to_its_cell() {
    // No `● Thinking…` block while the group is open: the status line says
    // the model is thinking and Ctrl+O shows the thought
    // (docs/tools/tool-groups.md *Thoughts*).
    let mut app = holding_a_read("a.py");
    let frozen = crate::ui::view_flow_signature(&app, 44, 6, usize::MAX);
    assert!(frozen.is_some());
    app.begin_reasoning();
    app.push_thinking("Now the tests.");
    for ms in [12, 200] {
        app.set_status_times(Duration::from_secs(3), Some(Duration::from_millis(ms)));
        assert_eq!(
            crate::ui::view_flow_signature(&app, 44, 6, usize::MAX),
            frozen
        );
        let strip = crate::ui::live::strip_lines(&app, 100, None, 2);
        assert_eq!(
            strip.iter().any(|l| plain(l).contains("Thinking for")),
            ms == 200
        );
    }
    let rows = preview_rows(&app, 80);
    let preview = texts(&preview_lines(&app, 80, None, rows));
    assert_eq!(usize::from(rows), preview.len());
    assert_eq!(
        preview,
        ["● Reading 1 file… (ctrl+o to expand)", "  ⎿  a.py"]
    );
}

#[test]
fn a_thought_with_no_group_open_keeps_its_own_block() {
    let mut app = App::new();
    app.begin_stream();
    app.begin_reasoning();
    app.push_thinking("Before anything is read.");
    app.set_status_times(Duration::from_secs(1), Some(Duration::from_secs(1)));
    let rows = preview_rows(&app, 80);
    let preview = texts(&preview_lines(&app, 80, None, rows));
    assert_eq!(usize::from(rows), preview.len());
    assert_eq!(preview, ["● Thinking…", "  ⎿  Before anything is read."]);
}

#[test]
fn the_permission_prompt_keeps_the_open_group_above_the_call_it_asks_about() {
    let mut app = holding_a_read("a.py");
    app.start_tool_batch(&[crate::stream::ToolCallSummary {
        name: "Bash".to_string(),
        args: "ls -la".to_string(),
    }]);
    app.open_permission(crate::permission::PermissionRequest {
        id: "p1".to_string(),
        kind: crate::permission::PermissionKind::Bash,
        target: "ls -la".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        why_asked: None,
        skill: None,
    });
    let page = texts(&permission_lines(&app, 80, 40));
    assert_eq!(page[0], "● Reading 1 file… (ctrl+o to expand)", "{page:#?}");
    assert!(
        page.iter().any(|row| row.starts_with("● Bash(ls -la)")),
        "{page:#?}"
    );
}

// ===== scratchpad edits (docs/tools/tool-groups.md *Scratchpad edits*) =====

/// A session's scratchpad by the layout, so the verbatim policy knows it.
fn pad(name: &str) -> String {
    native_path(&format!("/tmp/alter-zero-0/s1/scratchpad/{name}"))
}

fn edited(name: &str, path: &str, output: &str) -> HistoryItem {
    HistoryItem::Tool(tool(name, path, ToolStatus::Ok, output))
}

/// One streamed piece of a `write` under slot 0.
fn write_piece(name: &str, arguments: &str) -> crate::stream::ToolCallFragment {
    crate::stream::ToolCallFragment {
        index: 0,
        name: name.to_string(),
        arguments: arguments.to_string(),
    }
}

#[test]
fn scratchpad_edits_settle_as_made_with_the_lines_they_changed() {
    let items = [
        edited(
            "Write",
            &pad("guess.py"),
            "Wrote 55 lines to guess.py\n 1 x",
        ),
        edited(
            "Edit",
            &pad("guess.py"),
            "Updated guess.py (+2 -1)\n3 -a\n3 +b",
        ),
    ];
    let lines = tool_group_lines(&items, 0..items.len(), 100, &PathDisplay::VERBATIM);
    assert_eq!(
        texts(&lines),
        ["Made 2 scratchpad edits +57 -1 (ctrl+o to expand)"]
    );
    let spans = &lines[0].spans;
    let span = |text: &str| {
        spans
            .iter()
            .find(|span| span.content == text)
            .unwrap_or_else(|| panic!("no {text:?} span in {spans:?}"))
    };
    assert!(span("2").style.add_modifier.contains(Modifier::BOLD));
    // The lines changed are dim, like the rest of the settled line — never
    // the diff colours, and never bold like the count.
    for count in ["+57", "-1"] {
        assert_eq!(
            span(count).style.fg,
            Some(reasoning_label_color()),
            "{count}"
        );
        assert!(!span(count).style.add_modifier.contains(Modifier::BOLD));
    }
}

#[test]
fn a_scratchpad_edit_leads_the_reads_on_their_line() {
    // The reference's order: what the group changed, then what it read.
    let items = [
        ok("Read", "a.py"),
        edited("Write", &pad("guess.py"), "Wrote 55 lines to guess.py"),
    ];
    assert_eq!(
        texts(&tool_group_lines(
            &items,
            0..items.len(),
            100,
            &PathDisplay::VERBATIM
        )),
        ["Made 1 scratchpad edit +55, read 1 file (ctrl+o to expand)"]
    );
    // An edit that changed nothing names no lines at all.
    let items = [edited("Write", &pad("guess.py"), "No changes to guess.py")];
    assert_eq!(
        texts(&tool_group_lines(
            &items,
            0..items.len(),
            100,
            &PathDisplay::VERBATIM
        )),
        ["Made 1 scratchpad edit (ctrl+o to expand)"]
    );
}

#[test]
fn an_open_scratchpad_edit_is_making_over_its_whole_path() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Write", &pad("guess_the_number.py"), None);
    app.end_tool("Wrote 55 lines to guess_the_number.py", true);
    app.place_resolved_tool();
    let lines = live_group_lines(&app, 100, None, true);
    assert_eq!(
        texts(&lines),
        [
            "● Making 1 scratchpad edit +55… (ctrl+o to expand)".to_string(),
            format!("  ⎿  {}", pad("guess_the_number.py")),
        ]
    );
    // Its lines are dim, in the `(ctrl+o to expand)` hint's colour.
    let added = lines[0]
        .spans
        .iter()
        .find(|span| span.content == "+55")
        .expect("a +55 span");
    assert_eq!(added.style.fg, Some(tool_dim_color()));
    // Too wide for the row, the path wraps under the corner instead of
    // losing its file name to a cut…
    assert_eq!(
        texts(&live_group_lines(&app, 40, None, true))[1..],
        if cfg!(windows) {
            [
                "  ⎿  C:/tmp/alter-zero-0/s1/scratchpad/g",
                "     uess_the_number.py",
            ]
        } else {
            [
                "  ⎿  /tmp/alter-zero-0/s1/scratchpad/gue",
                "     ss_the_number.py",
            ]
        }
    );
    // …over as many rows as it takes.
    assert_eq!(
        texts(&live_group_lines(&app, 20, None, true))[1..],
        if cfg!(windows) {
            [
                "  ⎿  C:/tmp/alter-ze",
                "     ro-0/s1/scratch",
                "     pad/guess_the_n",
                "     umber.py",
            ]
        } else {
            [
                "  ⎿  /tmp/alter-zero",
                "     -0/s1/scratchpa",
                "     d/guess_the_num",
                "     ber.py",
            ]
        }
    );
}

#[test]
fn a_write_streaming_into_the_scratchpad_is_the_group_counting_its_lines() {
    // No cell of its own: the group's line counts the lines as they arrive.
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&write_piece(
        "write",
        &format!(r#"{{"file_path":"{}","content":"a\nb\nc"#, pad("g.py")),
    ));
    let rows = preview_rows(&app, 80);
    let lines = preview_lines(&app, 80, None, rows);
    assert_eq!(usize::from(rows), lines.len(), "the count is the paint");
    assert_eq!(
        texts(&lines),
        [
            "● Making 1 scratchpad edit +3… (ctrl+o to expand)".to_string(),
            format!("  ⎿  {}", pad("g.py")),
        ]
    );
}

#[test]
fn a_scratchpad_write_joins_the_reads_while_it_streams() {
    let mut app = holding_a_read("mathutil.py");
    app.push_tool_call_fragment(&write_piece(
        "write",
        &format!(r#"{{"file_path":"{}","content":"a\nb"#, pad("g.py")),
    ));
    let rows = preview_rows(&app, 80);
    let lines = preview_lines(&app, 80, None, rows);
    assert_eq!(usize::from(rows), lines.len());
    assert_eq!(
        texts(&lines)[0],
        "● Making 1 scratchpad edit +2, reading 1 file… (ctrl+o to expand)"
    );
    assert!(
        !texts(&lines).iter().any(|row| row.contains("Write(")),
        "{:#?}",
        texts(&lines)
    );
}

#[test]
fn a_pending_write_keeps_the_read_group_still_until_the_scratchpad_path_closes() {
    let mut app = holding_a_read("mathutil.py");
    let preview = |app: &App| {
        let rows = preview_rows(app, 44);
        let lines = preview_lines(app, 44, None, rows);
        assert_eq!(usize::from(rows), lines.len());
        texts(&lines)
    };
    let before = preview(&app);
    assert_eq!(before.len(), 2);
    let flow = |app: &App| crate::ui::view_flow_signature(app, 44, 6, usize::MAX);
    let frozen = flow(&app).expect("the read overflows the short pane");
    app.push_tool_call_fragment(&write_piece("write", r#"{"file_path":""#));
    assert_eq!(preview(&app), before);
    assert_eq!(flow(&app), Some(frozen), "the read stays in scrollback");
    app.push_tool_call_fragment(&write_piece("", &pad("g.py")));
    assert_eq!(preview(&app), before);
    app.push_tool_call_fragment(&write_piece("", r#"","content":"a\nb"#));
    let after = preview(&app);
    assert_eq!(after.len(), before.len());
    assert!(
        after[0].contains("Making 1 scratchpad edit +2"),
        "{after:?}"
    );
}

#[test]
fn a_content_first_write_waits_for_its_path_only_in_the_compact_strip() {
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&write_piece("write", r#"{"content":""#));
    for _ in 0..14 {
        app.push_tool_call_fragment(&write_piece("", r"sample\n"));
        assert_eq!(preview_rows(&app, 44), 0);
        assert!(crate::ui::view_flow_signature(&app, 44, 14, usize::MAX).is_none());
    }
    app.push_tool_call_fragment(&write_piece("", r#"","file_path":""#));
    assert!(preview_lines(&app, 44, None, 0).is_empty());
    assert!(
        texts(&transcript_lines(&app, 44))
            .iter()
            .any(|row| row.contains("14 sample"))
    );
    app.settings_mut().verbose = true;
    let verbose = texts(&preview_lines(&app, 44, None, preview_rows(&app, 44)));
    assert_eq!(verbose[0], "● Write(waiting for path…)");
    assert!(verbose.iter().any(|row| row.contains("1 sample")));
    app.settings_mut().verbose = false;
    app.push_tool_call_fragment(&write_piece("", &format!("{}\"}}", pad("g.py"))));
    let rows = preview_rows(&app, 44);
    assert_eq!(rows, 2);
    let compact = texts(&preview_lines(&app, 44, None, rows));
    assert!(compact[0].contains("Making 1 scratchpad edit +14"));
    assert!(compact[1].ends_with("g.py"));
}

#[test]
fn a_pending_write_reveals_its_preview_when_the_project_path_arrives() {
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&write_piece(
        "write",
        r#"{"content":"one\ntwo","file_path":"a."#,
    ));
    assert_eq!(preview_rows(&app, 40), 0);
    app.push_tool_call_fragment(&write_piece("", r#"py"}"#));
    let preview = texts(&preview_lines(&app, 40, None, preview_rows(&app, 40)));
    assert_eq!(
        preview,
        [
            "● Write(a.py)",
            "  ⎿  Writing 2 lines…",
            "      1 one",
            "      2 two"
        ]
    );
}

#[test]
fn a_queued_scratchpad_write_stays_the_group_with_the_lines_it_streamed() {
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&write_piece(
        "write",
        &format!(r#"{{"file_path":"{}","content":"a\nb\n"}}"#, pad("g.py")),
    ));
    app.start_tool_batch(&[crate::stream::ToolCallSummary {
        name: "Write".to_string(),
        args: pad("g.py"),
    }]);
    let lines = crate::ui::live::preview_tool_lines(&app, 80);
    assert_eq!(
        texts(&lines),
        [
            "● Making 1 scratchpad edit +2… (ctrl+o to expand)".to_string(),
            format!("  ⎿  {}", pad("g.py")),
        ]
    );
}

// ===== shell commands and session steps (docs/tools/tool-groups.md) =====

/// `tool` carrying the verbatim `arguments` its call was made with.
fn called(name: &str, args: &str, arguments: &str, status: ToolStatus, output: &str) -> ToolCall {
    ToolCall {
        arguments: Some(arguments.to_string()),
        ..tool(name, args, status, output)
    }
}

/// An app mid-turn with `calls` resolved, in order, into the open group.
fn holding(calls: &[(&str, &str, &str, bool, &str)]) -> App {
    let mut app = App::new();
    app.begin_stream();
    for (name, args, arguments, ok, output) in calls {
        app.start_tool(name, args, Some(arguments));
        app.end_tool(output, *ok).expect("running");
        assert_eq!(app.place_resolved_tool(), crate::app::ToolPlacement::Held);
    }
    app
}

#[test]
fn a_settled_run_of_shell_commands_is_how_many_ran() {
    let one = [HistoryItem::Tool(tool(
        "Bash",
        "pwd && ls -la",
        ToolStatus::Ok,
        "Exit code: 0\n/home/u",
    ))];
    assert_eq!(
        texts(&tool_group_lines(
            &one,
            0..one.len(),
            100,
            &PathDisplay::VERBATIM
        )),
        ["Ran 1 shell command (ctrl+o to expand)"]
    );
    let two = [ok("Bash", "cargo build"), ok("Bash", "cargo test")];
    assert_eq!(
        texts(&tool_group_lines(
            &two,
            0..two.len(),
            100,
            &PathDisplay::VERBATIM
        )),
        ["Ran 2 shell commands (ctrl+o to expand)"]
    );
}

#[test]
fn the_settled_line_names_every_step_and_counts_what_errored() {
    let items: Vec<HistoryItem> = [
        tool("Bash", "cargo build", ToolStatus::Ok, "Exit code: 0"),
        tool("Bash", "cargo test", ToolStatus::Failed, "Exit code: 101"),
        called(
            "BashSend",
            "python3 ← 1⏎",
            r#"{"session_id":"b1","input":"1<Enter>"}"#,
            ToolStatus::Ok,
            "Running (session b1, waiting for input)\n>>>",
        ),
        called(
            "BashWait",
            "npm run dev",
            r#"{"session_id":"b2"}"#,
            ToolStatus::Ok,
            "Running (session b2)",
        ),
        called(
            "BashKill",
            "npm run dev",
            r#"{"session_id":"b2"}"#,
            ToolStatus::Ok,
            "Stopped (session b2)",
        ),
        called("BashList", "", "{}", ToolStatus::Ok, "No running sessions."),
        tool("Read", "a.rs", ToolStatus::Ok, "1 a"),
    ]
    .into_iter()
    .map(HistoryItem::Tool)
    .collect();
    let lines = tool_group_lines(&items, 0..items.len(), 200, &PathDisplay::VERBATIM);
    assert_eq!(
        texts(&lines),
        [
            "Ran 2 shell commands · 1 errored, typed into 1 session, waited on 1 session, \
             stopped 1 session, listed the running sessions, read 1 file (ctrl+o to expand)"
        ]
    );
    // A command that exited non-zero still ran and printed what it printed,
    // so the count says it errored, in the line's own dim — no red on a line
    // that is a fact about the turn.
    let errored = lines[0]
        .spans
        .iter()
        .find(|span| span.content.contains("1 errored"))
        .expect("the errors are a span of their own");
    assert_eq!(errored.style.fg, Some(reasoning_label_color()));
    // The count rides the first clause about commands or sessions, so a run
    // of waits that saw its build exit non-zero still says so.
    let waited = [HistoryItem::Tool(called(
        "BashWait",
        "cargo build",
        r#"{"session_id":"b1"}"#,
        ToolStatus::Failed,
        "Exit code: 101",
    ))];
    assert_eq!(
        texts(&tool_group_lines(
            &waited,
            0..waited.len(),
            100,
            &PathDisplay::VERBATIM
        )),
        ["Waited on 1 session · 1 errored (ctrl+o to expand)"]
    );
    // The open group's cell says it in its own dim, separator and all.
    let app = holding(&[(
        "Bash",
        "cargo test",
        r#"{"command":"cargo test"}"#,
        false,
        "Exit code: 101\nFAILED",
    )]);
    let live = live_group_lines(&app, 80, None, true);
    assert_eq!(
        texts(&live),
        [
            "● Running 1 shell command · 1 errored… (ctrl+o to expand)",
            "  ⎿  $ cargo test (exit 101)",
        ]
    );
    for piece in [" · ", "1 errored"] {
        let span = live[0]
            .spans
            .iter()
            .find(|span| span.content == piece)
            .unwrap_or_else(|| panic!("{piece:?} is a span of its own"));
        assert_eq!(span.style.fg, Some(tool_dim_color()), "{piece:?}");
    }
}

#[test]
fn a_running_described_command_is_its_description_over_the_command() {
    // The user's own example: what the command is for, over exactly what runs.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "Bash",
        "pwd && ls -la",
        Some(
            r#"{"command":"pwd && ls -la","description":"Showing current directory and list its contents"}"#,
        ),
    );
    let lines = live_group_lines(&app, 100, Some(Duration::ZERO), true);
    assert_eq!(
        texts(&lines),
        [
            "● Showing current directory and list its contents… (ctrl+o to expand)",
            "  ⎿  $ pwd && ls -la",
        ]
    );
    assert_eq!(lines[0].spans[0].style.fg, Some(tool_running_color()));
    // Once it ran, the line it settles into is the clauses.
    app.end_tool("Exit code: 0\n/home/u", true);
    app.place_resolved_tool();
    let range = app.tool_group_range().expect("held");
    assert_eq!(
        texts(&tool_group_lines(
            &app.history,
            range,
            100,
            &PathDisplay::VERBATIM
        )),
        ["Ran 1 shell command (ctrl+o to expand)"]
    );
}

#[test]
fn a_narrow_terminal_drops_the_hint_before_it_cuts_the_description() {
    let app = holding(&[(
        "Bash",
        "cargo test",
        r#"{"command":"cargo test","description":"Run the whole test suite"}"#,
        true,
        "Exit code: 0",
    )]);
    let head = |width: u16| plain(&live_group_lines(&app, width, None, true)[0]);
    assert_eq!(head(30), "● Run the whole test suite…");
    assert!(cols(&head(20)) <= 20, "{:?}", head(20));
    assert!(head(20).ends_with('…'), "{:?}", head(20));
}

#[test]
fn a_session_step_wears_its_launch_s_description_and_names_the_session() {
    let mut app = holding(&[(
        "Bash",
        "./configure.sh",
        r#"{"command":"./configure.sh","description":"Run the setup wizard"}"#,
        true,
        "Running (session b1, waiting for input)\nProject name:",
    )]);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true)),
        [
            "● Run the setup wizard… (ctrl+o to expand)",
            "  ⎿  $ ./configure.sh (waiting for input)",
        ]
    );
    app.advance_group_hint(Duration::ZERO);
    app.start_tool(
        "BashSend",
        "./configure.sh ← demo⏎",
        Some(r#"{"session_id":"b1","input":"demo<Enter>"}"#),
    );
    app.end_tool(
        "Running (session b1, waiting for input)\nInstall? [Y/n]",
        true,
    );
    app.place_resolved_tool();
    app.advance_group_hint(crate::app::GROUP_HINT_HOLD);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true)),
        [
            "● Run the setup wizard… (ctrl+o to expand)",
            "  ⎿  $ ./configure.sh ← demo⏎ (waiting for input)",
        ]
    );
    let range = app.tool_group_range().expect("held");
    assert_eq!(
        texts(&tool_group_lines(
            &app.history,
            range,
            100,
            &PathDisplay::VERBATIM
        )),
        ["Ran 1 shell command, typed into 1 session (ctrl+o to expand)"]
    );
}

#[test]
fn a_step_on_a_session_the_group_did_not_start_keeps_the_clauses() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("BashWait", "cargo build", Some(r#"{"session_id":"b1"}"#));
    app.set_command_elapsed(Some(Duration::from_secs(62)));
    app.push_tool_output("Compiling a\n");
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true)),
        [
            "● Waiting on 1 session… (ctrl+o to expand)",
            "  ⎿  $ cargo build (1m 2s · 1 line)",
        ]
    );
}

#[test]
fn a_session_the_call_could_not_name_is_named_by_its_id() {
    let app = holding(&[(
        "BashSend",
        "b7x2k9m1q ← y⏎",
        r#"{"session_id":"b7x2k9m1q","input":"y<Enter>"}"#,
        false,
        "No running session b7x2k9m1q.",
    )]);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true))[1],
        "  ⎿  session b7x2k9m1q ← y⏎"
    );
}

#[test]
fn the_row_says_how_a_command_or_step_ended_when_it_did_not_plainly_finish() {
    let row = |name: &str, args: &str, arguments: &str, ok: bool, output: &str| {
        let app = holding(&[(name, args, arguments, ok, output)]);
        texts(&live_group_lines(&app, 80, None, true))[1].clone()
    };
    let bash = |command: &str| serde_json::json!({ "command": command }).to_string();
    assert_eq!(
        row(
            "Bash",
            "cargo test",
            &bash("cargo test"),
            false,
            "Exit code: 101\nFAILED"
        ),
        "  ⎿  $ cargo test (exit 101)"
    );
    assert_eq!(
        row(
            "Bash",
            "sleep 9",
            &bash("sleep 9"),
            false,
            "Exit code: killed by signal\n(no output)"
        ),
        "  ⎿  $ sleep 9 (killed by signal)"
    );
    assert_eq!(
        row(
            "Bash",
            "sudo apt update",
            &bash("sudo apt update"),
            true,
            "Running (session b1, waiting for a password — only bashsend can type it)\n[sudo] password:"
        ),
        "  ⎿  $ sudo apt update (waiting for a password)"
    );
    assert_eq!(
        row(
            "Bash",
            "npm run dev",
            &bash("npm run dev"),
            true,
            "Running (session b1)\nready"
        ),
        "  ⎿  $ npm run dev (still running)"
    );
    assert_eq!(
        row(
            "BashKill",
            "npm run dev",
            r#"{"session_id":"b1"}"#,
            true,
            "Stopped (session b1)"
        ),
        "  ⎿  $ npm run dev (stopped)"
    );
    assert_eq!(
        row(
            "Bash",
            "cargo build",
            &bash("cargo build"),
            true,
            "Exit code: 0\nok"
        ),
        "  ⎿  $ cargo build",
        "a clean exit adds nothing"
    );
    // A read's exit 1 is its answer; a read left running says so.
    assert_eq!(
        row(
            "Bash",
            "grep -rn nope .",
            &bash("grep -rn nope ."),
            false,
            "Exit code: 1"
        ),
        "  ⎿  $ grep -rn nope ."
    );
    assert_eq!(
        row(
            "Bash",
            "less README.md",
            &bash("less README.md"),
            true,
            "Running (session b1, waiting for input)\n# about"
        ),
        "  ⎿  $ less README.md (waiting for input)"
    );
}

#[test]
fn a_read_s_late_exit_is_its_answer_on_the_row_and_the_line() {
    // `grep` past its `wait`, then the `bashwait` that sees it exit 1: the
    // same answer it would have been inside the first call, so no exit on
    // the row and no failure on the line.
    let search = r#"{"command":"grep -rn missing .","wait":10}"#;
    let mut app = holding(&[(
        "Bash",
        "grep -rn missing .",
        search,
        true,
        "Running (session b1)",
    )]);
    app.advance_group_hint(Duration::ZERO);
    app.start_tool(
        "BashWait",
        "grep -rn missing .",
        Some(r#"{"session_id":"b1"}"#),
    );
    app.end_tool("Exit code: 1", false);
    app.place_resolved_tool();
    app.advance_group_hint(crate::app::GROUP_HINT_HOLD);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true)),
        [
            "● Waiting on 1 session, searching for 1 pattern… (ctrl+o to expand)",
            "  ⎿  $ grep -rn missing .",
        ]
    );
    let range = app.tool_group_range().expect("held");
    assert_eq!(
        texts(&tool_group_lines(
            &app.history,
            range,
            100,
            &PathDisplay::VERBATIM
        )),
        ["Waited on 1 session, searched for 1 pattern (ctrl+o to expand)"]
    );
    // The model said something between the two: the wait settles as a group
    // of its own, and the session it waited on is still a read's.
    let narrated = [
        HistoryItem::Tool(called(
            "Bash",
            "grep -rn missing .",
            search,
            ToolStatus::Ok,
            "Running (session b1)",
        )),
        msg(Role::Assistant, "The search is still running."),
        HistoryItem::Tool(called(
            "BashWait",
            "grep -rn missing .",
            r#"{"session_id":"b1"}"#,
            ToolStatus::Failed,
            "Exit code: 1",
        )),
    ];
    assert_eq!(
        texts(&tool_group_lines(
            &narrated,
            2..3,
            100,
            &PathDisplay::VERBATIM
        )),
        ["Waited on 1 session (ctrl+o to expand)"]
    );
}

#[test]
fn a_listing_of_the_sessions_says_on_the_row_what_it_found() {
    // Its report's first line — the real formatter's — with no prompt: a
    // listing names no command.
    use crate::pty::report::{Listed, Waiting, list};
    let none = list(&[]);
    let app = holding(&[("BashList", "", "{}", true, &none)]);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true)),
        [
            "● Listing the running sessions… (ctrl+o to expand)",
            "  ⎿  No sessions are running",
        ]
    );
    let two = list(&[
        Listed {
            id: "b1".to_string(),
            command: "npm run dev".to_string(),
            running_for: Duration::from_secs(70),
            waiting: Waiting::No,
        },
        Listed {
            id: "b2".to_string(),
            command: "python3".to_string(),
            running_for: Duration::from_secs(5),
            waiting: Waiting::Input,
        },
    ]);
    let app = holding(&[("BashList", "", "{}", true, &two)]);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true))[1],
        "  ⎿  2 sessions running"
    );
    // Still running, it has found nothing yet: the clause alone says it.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("BashList", "", Some("{}"));
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true)),
        ["● Listing the running sessions… (ctrl+o to expand)"]
    );
}

#[test]
fn a_long_command_running_in_the_group_shows_its_ctrl_b_hint_on_the_command_row() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "cargo build", Some(r#"{"command":"cargo build"}"#));
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    let lines = texts(&crate::ui::live::preview_tool_lines(&app, 80));
    assert_eq!(
        lines,
        [
            "● Running 1 shell command… (ctrl+o to expand)",
            "  ⎿  $ cargo build (5s) (ctrl+b to run in background)",
        ]
    );
    // A wait on a session already in the background stops waiting instead.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("BashWait", "cargo build", Some(r#"{"session_id":"b1"}"#));
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    assert_eq!(
        texts(&crate::ui::live::preview_tool_lines(&app, 80))[1],
        "  ⎿  $ cargo build (5s) (ctrl+b to stop waiting)"
    );
}

#[test]
fn a_settled_group_counts_the_times_it_slept_after_what_it_ran() {
    // docs/llm/persistent-mode.md
    let line = |items: &[HistoryItem]| {
        let lines = tool_group_lines(items, 0..items.len(), 100, &PathDisplay::VERBATIM);
        texts(&lines)
    };
    assert_eq!(
        line(&[ok("Sleep", "2m")]),
        ["Slept 1 time (ctrl+o to expand)"]
    );
    assert_eq!(
        line(&[
            ok("Bash", "curl -s status"),
            ok("Sleep", "2m"),
            ok("Bash", "curl -s status"),
            ok("Sleep", "5m"),
            ok("Read", "deploy.log"),
        ]),
        ["Ran 2 shell commands, slept 2 times, read 1 file (ctrl+o to expand)"]
    );
}

#[test]
fn a_look_at_the_clock_is_a_clause_after_the_sleeps() {
    // docs/llm/persistent-mode.md *The time*: however many, since how often is
    // nothing to tell.
    let now = "It is now Thursday 2026-12-31 14:05:12 +08:00.";
    let clock = || HistoryItem::Tool(tool("CurrentTime", "", ToolStatus::Ok, now));
    let items = [
        ok("Bash", "curl -s status"),
        clock(),
        ok("Sleep", "2m"),
        clock(),
        ok("Read", "deploy.log"),
    ];
    assert_eq!(
        texts(&tool_group_lines(
            &items,
            0..items.len(),
            100,
            &PathDisplay::VERBATIM
        )),
        ["Ran 1 shell command, slept 1 time, checked the time, read 1 file (ctrl+o to expand)"]
    );
    let app = holding(&[("CurrentTime", "", "{}", true, now)]);
    assert_eq!(
        texts(&live_group_lines(&app, 80, None, true)),
        [
            "● Checking the time… (ctrl+o to expand)",
            "  ⎿  It is now Thursday 2026-12-31 14:05:12 +08:00",
        ]
    );
}

#[test]
fn a_running_sleep_says_for_how_long_it_has_slept_and_what_ends_it() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Sleep", "2m", Some(r#"{"seconds":120}"#));
    app.set_command_elapsed(Some(Duration::from_secs(1)));
    let lines = |app: &App| texts(&crate::ui::live::preview_tool_lines(app, 80));
    assert_eq!(
        lines(&app),
        ["● Sleeping… (ctrl+o to expand)", "  ⎿  for 2m"]
    );
    app.set_command_elapsed(Some(Duration::from_secs(41)));
    assert_eq!(lines(&app)[1], "  ⎿  for 2m (41s) (ctrl+b to stop waiting)");
    // Awake, and working on what woke it.
    app.end_tool("Woken after 41s by new input", true).unwrap();
    assert_eq!(app.place_resolved_tool(), crate::app::ToolPlacement::Held);
    assert_eq!(
        lines(&app),
        ["● Sleeping 1 time… (ctrl+o to expand)", "  ⎿  for 2m"]
    );
}

#[test]
fn the_conversation_collapses_a_run_of_commands_unless_verbose() {
    let history = vec![
        msg(Role::User, "build it"),
        ok("Bash", "cargo build"),
        msg(Role::Assistant, "Built."),
    ];
    let collapsed = texts(&conversation_lines(
        &history,
        80,
        &PathDisplay::VERBATIM,
        false,
    ));
    assert!(
        collapsed.contains(&"Ran 1 shell command (ctrl+o to expand)".to_string()),
        "{collapsed:#?}"
    );
    assert!(
        !collapsed.iter().any(|row| row.starts_with("● Bash(")),
        "{collapsed:#?}"
    );
    let verbose = texts(&conversation_lines(
        &history,
        80,
        &PathDisplay::VERBATIM,
        true,
    ));
    assert!(
        verbose
            .iter()
            .any(|row| row.starts_with("● Bash(cargo build)")),
        "{verbose:#?}"
    );
}

// ===== MCP calls (docs/tools/tool-groups.md *MCP calls*) =====

use crate::ui::tool::{resolved_tools_commit_lines, tool_commit_lines};

/// The arguments the MCP fixtures send, raw — the summary a call's record
/// keeps (`llm::tools::summarize_call`).
const ASK: &str = r#"{"repoName":"linuztx/flaredantic","question":"What does it do?"}"#;

/// The `⎿` row a call made with [`ASK`] wears: the call as its permission
/// prompt names it, the arguments in the `key: "value"` form.
const ASK_ROW: &str = r#"  ⎿  Deepwiki - ask_question(repoName: "linuztx/flaredantic", question: "What does it do?")"#;

/// An MCP call's record — the display name the loop records, [`ASK`] as
/// both its summary and its verbatim arguments.
fn mcp(server: &str, tool_name: &str, status: ToolStatus, output: &str) -> ToolCall {
    called(
        &format!("{server} - {tool_name} (MCP)"),
        ASK,
        ASK,
        status,
        output,
    )
}

fn mcp_ok(server: &str, tool_name: &str) -> HistoryItem {
    HistoryItem::Tool(mcp(server, tool_name, ToolStatus::Ok, "It tunnels."))
}

/// A batch announcement of MCP calls by display name, each made with [`ASK`].
fn mcp_batch(names: &[&str]) -> Vec<crate::stream::ToolCallSummary> {
    names
        .iter()
        .map(|name| crate::stream::ToolCallSummary {
            name: (*name).to_string(),
            args: ASK.to_string(),
        })
        .collect()
}

/// A server's question was the user's to answer, and their answer stays with
/// the line that folds the call away.
#[test]
fn a_settled_group_keeps_what_the_user_answered() {
    let asked = |note: &str| {
        let mut call = mcp("shop", "delete", ToolStatus::Ok, "Gone.");
        call.add_note("Allowed by auto mode classifier");
        call.add_note(note);
        HistoryItem::Tool(call)
    };
    let items = [
        asked("User accepted “Delete one?”"),
        mcp_ok("shop", "list"),
        asked("User declined “Delete two?”"),
    ];
    assert_eq!(
        texts(&tool_group_lines(
            &items,
            0..items.len(),
            120,
            &PathDisplay::VERBATIM
        )),
        [
            "Called Shop 3 times (ctrl+o to expand)",
            "  ⎿  User accepted “Delete one?”",
            "  ⎿  User declined “Delete two?”",
        ]
    );
}

#[test]
fn a_group_counts_the_resources_it_read() {
    let read = |name: &str, args: &str| {
        let mut call = mcp("shop", "x", ToolStatus::Ok, "text");
        call.name = name.to_string();
        call.args = args.to_string();
        HistoryItem::Tool(call)
    };
    let line = |items: &[HistoryItem]| {
        texts(&tool_group_lines(
            items,
            0..items.len(),
            120,
            &PathDisplay::VERBATIM,
        ))
    };
    let one = read("ReadMcpResource", "shop: bill://1");
    let two = read("ReadMcpResource", "shop: bill://2");
    let list = read("ListMcpResources", "shop");
    assert_eq!(
        line(std::slice::from_ref(&one)),
        ["Read 1 resource (ctrl+o to expand)"]
    );
    assert_eq!(
        line(std::slice::from_ref(&list)),
        ["Listed MCP resources (ctrl+o to expand)"]
    );
    assert_eq!(
        line(&[
            list,
            one.clone(),
            two,
            one,
            ok("Read", "a.py"),
            mcp_ok("shop", "pay")
        ]),
        ["Called Shop, read 1 file, read 2 resources, listed MCP resources (ctrl+o to expand)"]
    );
}

#[test]
fn a_settled_run_of_mcp_calls_names_its_servers_and_counts_its_calls() {
    let line = |items: &[HistoryItem]| {
        texts(&tool_group_lines(
            items,
            0..items.len(),
            120,
            &PathDisplay::VERBATIM,
        ))
    };
    // One call is the line the call's own cell always committed.
    assert_eq!(
        line(&[mcp_ok("deepwiki", "ask_question")]),
        ["Called Deepwiki (ctrl+o to expand)"]
    );
    assert_eq!(
        line(&[
            mcp_ok("deepwiki", "ask_question"),
            mcp_ok("deepwiki", "read_wiki_structure"),
            ok("Read", "a.py"),
        ]),
        ["Called Deepwiki 2 times, read 1 file (ctrl+o to expand)"]
    );
    // Each server once, in the order the run first called it.
    assert_eq!(
        line(&[
            mcp_ok("deepwiki", "ask_question"),
            mcp_ok("context7", "get-library-docs"),
            mcp_ok("deepwiki", "ask_question"),
        ]),
        ["Called Deepwiki, Context7 3 times (ctrl+o to expand)"]
    );
    let items = [
        mcp_ok("deepwiki", "ask_question"),
        mcp_ok("deepwiki", "ask_question"),
    ];
    let lines = tool_group_lines(&items, 0..items.len(), 120, &PathDisplay::VERBATIM);
    let count = lines[0]
        .spans
        .iter()
        .find(|span| span.content == "2")
        .expect("the count is its own span");
    assert!(count.style.add_modifier.contains(Modifier::BOLD));
}

#[test]
fn the_mcp_clause_follows_the_commands_and_leads_the_reads() {
    let items = [
        ok("Read", "a.py"),
        mcp_ok("deepwiki", "ask_question"),
        ok("Bash", "cargo test"),
        ok("Bash", "grep -rn tunnel ."),
    ];
    assert_eq!(
        texts(&tool_group_lines(
            &items,
            0..items.len(),
            120,
            &PathDisplay::VERBATIM
        )),
        [
            "Ran 1 shell command, called Deepwiki, searched for 1 pattern, read 1 file \
             (ctrl+o to expand)"
        ]
    );
}

#[test]
fn a_failed_mcp_call_is_counted_after_its_own_clause() {
    let items = [
        ok("Bash", "cargo build"),
        HistoryItem::Tool(tool(
            "Bash",
            "cargo test",
            ToolStatus::Failed,
            "Exit code: 101",
        )),
        mcp_ok("deepwiki", "ask_question"),
        HistoryItem::Tool(mcp(
            "deepwiki",
            "read_wiki_structure",
            ToolStatus::Failed,
            "Repository not found",
        )),
    ];
    assert_eq!(
        texts(&tool_group_lines(
            &items,
            0..items.len(),
            120,
            &PathDisplay::VERBATIM
        )),
        [
            "Ran 2 shell commands · 1 errored, called Deepwiki 2 times · 1 errored \
             (ctrl+o to expand)"
        ],
        "each clause counts its own failures"
    );
    // The open group's cell says it in its own dim.
    let app = holding(&[(
        "deepwiki - ask_question (MCP)",
        ASK,
        ASK,
        false,
        "Repository not found",
    )]);
    let live = live_group_lines(&app, 120, None, true);
    assert_eq!(
        texts(&live)[0],
        "● Calling Deepwiki · 1 errored… (ctrl+o to expand)"
    );
    let errored = live[0]
        .spans
        .iter()
        .find(|span| span.content == "1 errored")
        .expect("the errors are a span of their own");
    assert_eq!(errored.style.fg, Some(tool_dim_color()));
}

#[test]
fn a_running_mcp_call_is_the_group_s_cell_over_the_call_it_makes() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    let lines = live_group_lines(&app, 120, Some(Duration::ZERO), true);
    assert_eq!(
        texts(&lines),
        ["● Calling Deepwiki… (ctrl+o to expand)", ASK_ROW]
    );
    assert_eq!(lines[0].spans[0].style.fg, Some(tool_running_color()));
}

#[test]
fn a_running_mcp_call_wears_its_clock_after_two_seconds() {
    // A server answering a question can take tens of seconds; a row with no
    // clock reads as frozen. An MCP call streams nothing, so no line count.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    let row = |app: &App| texts(&live_group_lines(app, 120, None, true))[1].clone();
    app.set_command_elapsed(Some(Duration::from_millis(1900)));
    assert_eq!(row(&app), ASK_ROW);
    app.set_command_elapsed(Some(Duration::from_secs(12)));
    assert_eq!(row(&app), format!("{ASK_ROW} (12s)"));
}

#[test]
fn a_running_mcp_call_s_row_says_what_its_server_does() {
    // A call the server keeps as a task (docs/extensions/mcp-tasks.md) tells
    // how far it is while the turn waits for it. The words go in the row's
    // tail behind the clock, and stand there alone until there is one.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    let rows = |app: &App, width: u16| texts(&live_group_lines(app, width, None, true));
    app.push_tool_screen("", "Queued");
    assert_eq!(rows(&app, 120)[1], format!("{ASK_ROW} (Queued)"));
    app.set_command_elapsed(Some(Duration::from_secs(12)));
    // Each word of it takes the last one's place.
    app.push_tool_screen("", "Reading\n  page 3 of 12");
    assert_eq!(
        rows(&app, 120)[1],
        format!("{ASK_ROW} (12s · Reading page 3 of 12)")
    );
    // A server may say a lot: the row takes the beginning of it.
    app.push_tool_screen("", &"Reading page 3 of 12 ".repeat(9));
    let row = rows(&app, 120).split_off(1).join("");
    assert!(
        row.ends_with(" (12s · Reading page 3 of 12 Reading page 3 of…)"),
        "{row:?}"
    );
    // On a narrow terminal the call keeps its own row, and nothing overflows.
    for width in 20..=80 {
        for row in rows(&app, width) {
            assert!(cols(&row) <= usize::from(width), "{width}: {row:?}");
        }
    }
    // Over, the call is told of by what it came to.
    app.end_tool("It tunnels.", true).expect("running");
    assert_eq!(app.place_resolved_tool(), crate::app::ToolPlacement::Held);
    assert_eq!(rows(&app, 120)[1], ASK_ROW);
}

#[test]
fn a_failed_mcp_call_s_row_says_it_errored() {
    let failed = holding(&[(
        "deepwiki - ask_question (MCP)",
        ASK,
        ASK,
        false,
        "Repository not found",
    )]);
    assert_eq!(
        texts(&live_group_lines(&failed, 120, None, true))[1],
        format!("{ASK_ROW} (errored)")
    );
    let answered = holding(&[(
        "deepwiki - ask_question (MCP)",
        ASK,
        ASK,
        true,
        "It tunnels.",
    )]);
    assert_eq!(
        texts(&live_group_lines(&answered, 120, None, true))[1],
        ASK_ROW,
        "a call that answered adds nothing"
    );
}

#[test]
fn a_long_mcp_call_is_cut_on_the_row_the_way_a_command_is() {
    let question = "What is this project about, and how is it typically used? ".repeat(8);
    let arguments =
        serde_json::json!({"repoName": "linuztx/flaredantic", "question": question}).to_string();
    let app = holding(&[(
        "deepwiki - ask_question (MCP)",
        &arguments,
        &arguments,
        true,
        "It tunnels.",
    )]);
    let rows = texts(&live_group_lines(&app, 80, None, true));
    assert_eq!(
        rows.len(),
        1 + crate::ui::theme::TOOL_HEADER_MAX_ROWS,
        "{rows:#?}"
    );
    assert!(
        rows[1].starts_with("  ⎿  Deepwiki - ask_question(repoName: \"linuztx/flaredantic\""),
        "{rows:#?}"
    );
    assert!(
        rows[2].starts_with("     "),
        "it wraps under the corner: {rows:#?}"
    );
    assert!(rows[2].ends_with('…'), "{rows:#?}");
}

#[test]
fn an_all_mcp_batch_is_the_group_s_cell_in_the_strip() {
    // The clause counts the whole batch from its announcement, and the row
    // says what the running call asks — where the aggregated cell said only
    // who was being asked.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&mcp_batch(&[
        "deepwiki - ask_question (MCP)",
        "context7 - get-library-docs (MCP)",
        "deepwiki - read_wiki_structure (MCP)",
    ]));
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    let rows = preview_rows(&app, 120);
    let preview = texts(&preview_lines(&app, 120, None, rows));
    assert_eq!(usize::from(rows), preview.len());
    assert_eq!(
        preview,
        [
            "● Calling Deepwiki, Context7 3 times… (ctrl+o to expand)",
            ASK_ROW
        ]
    );
}

#[test]
fn verbose_output_keeps_the_aggregated_mcp_batch_cell() {
    let mut app = App::new();
    app.settings_mut().verbose = true;
    app.begin_stream();
    app.start_tool_batch(&mcp_batch(&[
        "deepwiki - ask_question (MCP)",
        "context7 - get-library-docs (MCP)",
    ]));
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    let rows = preview_rows(&app, 120);
    let preview = texts(&preview_lines(&app, 120, None, rows));
    assert_eq!(
        preview,
        ["● Calling Deepwiki, Context7 2 times… (ctrl+o to expand)"]
    );
}

#[test]
fn the_conversation_collapses_mcp_calls_into_the_group_unless_verbose() {
    let history = vec![
        msg(Role::User, "what is flaredantic?"),
        ok("Read", "README.md"),
        mcp_ok("deepwiki", "ask_question"),
        mcp_ok("deepwiki", "read_wiki_structure"),
        msg(Role::Assistant, "It tunnels."),
    ];
    let collapsed = texts(&conversation_lines(
        &history,
        120,
        &PathDisplay::VERBATIM,
        false,
    ));
    assert_eq!(
        collapsed
            .iter()
            .filter(|row| row.contains("(ctrl+o to expand)"))
            .collect::<Vec<_>>(),
        ["Called Deepwiki 2 times, read 1 file (ctrl+o to expand)"],
        "{collapsed:#?}"
    );
    let verbose = texts(&conversation_lines(
        &history,
        120,
        &PathDisplay::VERBATIM,
        true,
    ));
    assert_eq!(
        verbose
            .iter()
            .filter(|row| *row == "Called Deepwiki (ctrl+o to expand)")
            .count(),
        2,
        "every call its own line: {verbose:#?}"
    );
}

#[test]
fn a_refused_mcp_call_mid_batch_commits_its_own_cell_alone() {
    // The call that ran is the group's, committed in its line when the
    // refusal closes it; the refusal's own commit must not flush it again
    // the way Verbose output's parallel run would.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&mcp_batch(&[
        "deepwiki - ask_question (MCP)",
        "deepwiki - read_wiki_structure (MCP)",
    ]));
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    app.end_tool("It tunnels.", true);
    assert_eq!(app.place_resolved_tool(), crate::app::ToolPlacement::Held);
    app.start_tool("deepwiki - read_wiki_structure (MCP)", ASK, Some(ASK));
    app.reject_tool(
        "User rejected Deepwiki - read_wiki_structure (MCP)",
        "The user doesn't want to proceed",
    );
    let crate::app::ToolPlacement::Commit {
        closed: Some(range),
    } = app.place_resolved_tool()
    else {
        panic!("the refusal closes the group");
    };
    assert_eq!(
        texts(&tool_group_lines(
            &app.history,
            range,
            120,
            &PathDisplay::VERBATIM
        )),
        ["Called Deepwiki (ctrl+o to expand)"]
    );
    let own = texts(
        &tool_commit_lines(
            &app.history,
            app.tool_queue(),
            120,
            &PathDisplay::VERBATIM,
            false,
        )
        .expect("the refusal's cell"),
    );
    assert!(
        !own.iter().any(|row| row.starts_with("Called ")),
        "the group's line already holds the call that ran: {own:#?}"
    );
    assert!(
        own[0].starts_with("● Deepwiki - read_wiki_structure (MCP)("),
        "{own:#?}"
    );
}

#[test]
fn an_interrupted_mcp_batch_commits_only_the_calls_the_group_does_not_hold() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&mcp_batch(&[
        "deepwiki - ask_question (MCP)",
        "deepwiki - read_wiki_structure (MCP)",
        "deepwiki - ask_question (MCP)",
    ]));
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    app.end_tool("It tunnels.", true);
    app.place_resolved_tool();
    app.start_tool("deepwiki - read_wiki_structure (MCP)", ASK, Some(ASK));
    // Esc: the open group closes on what it held, then the interrupt
    // resolves the running call and its waiting sibling.
    let closed = app
        .close_tool_group()
        .expect("the group the interrupt closes");
    let line = texts(&tool_group_lines(
        &app.history,
        closed,
        120,
        &PathDisplay::VERBATIM,
    ));
    assert_eq!(line, ["Called Deepwiki (ctrl+o to expand)"]);
    let count = match app.interrupt_turn(0) {
        Some(crate::app::InterruptedTurn::Kept { tools, .. }) => tools.len(),
        other => panic!("a turn with calls in flight is kept: {other:?}"),
    };
    let rows = texts(&resolved_tools_commit_lines(
        &app.history,
        count,
        120,
        &PathDisplay::VERBATIM,
        false,
    ));
    assert!(
        !rows.iter().any(|row| row.starts_with("Called ")),
        "the group's line already holds the call that ran: {rows:#?}"
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row.contains(crate::app::INTERRUPT_TOOL_OUTPUT))
            .count(),
        2,
        "{rows:#?}"
    );
    // A rebuild paints the same: the group's line, then the two red cells.
    let repaint = texts(&conversation_lines(
        &app.history,
        120,
        &PathDisplay::VERBATIM,
        false,
    ));
    let mut committed = line;
    committed.push(String::new());
    committed.extend(rows);
    assert_eq!(repaint[..committed.len()], committed[..], "{repaint:#?}");
}

#[test]
fn a_rebuild_in_the_default_view_holds_back_no_mcp_run() {
    // In the default view an MCP call that ran is the group's, never a
    // parallel run's held cell: with no group open, nothing is held back.
    let mut app = App::new();
    app.start_tool_batch(&mcp_batch(&[
        "deepwiki - ask_question (MCP)",
        "deepwiki - read_wiki_structure (MCP)",
    ]));
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    app.end_tool("It tunnels.", true);
    assert_eq!(
        committed_history(&app.history, app.tool_queue(), None, false).len(),
        1
    );
    assert_eq!(
        committed_history(&app.history, app.tool_queue(), None, true).len(),
        0,
        "Verbose output's parallel run holds it until the run ends"
    );
}

/// A permission request about the MCP call made with [`ASK`].
fn mcp_request() -> crate::permission::PermissionRequest {
    crate::permission::PermissionRequest {
        id: "p1".to_string(),
        kind: crate::permission::PermissionKind::Mcp,
        target: "mcp__deepwiki__ask_question".to_string(),
        body: r#"repoName: "linuztx/flaredantic", question: "What does it do?""#.to_string(),
        detail: None,
        agent: None,
        agent_id: None,
        why_asked: None,
        skill: None,
    }
}

#[test]
fn a_prompt_about_an_mcp_call_keeps_the_group_over_the_calls_still_waiting() {
    let mut app = holding_a_read("a.py");
    app.start_tool_batch(&mcp_batch(&[
        "deepwiki - ask_question (MCP)",
        "deepwiki - read_wiki_structure (MCP)",
    ]));
    app.open_permission(mcp_request());
    let page = texts(&permission_lines(&app, 120, 40));
    assert_eq!(
        page[..4],
        [
            "● Reading 1 file… (ctrl+o to expand)".to_string(),
            "  ⎿  a.py".to_string(),
            String::new(),
            "● Calling Deepwiki 2 times… (ctrl+o to expand)".to_string(),
        ],
        "{page:#?}"
    );
}

#[test]
fn a_prompt_mid_mcp_batch_counts_only_the_calls_still_waiting() {
    // The call that ran is the group's, at rest above; the aggregated cell
    // under it is the call being asked about.
    let mut app = holding_a_read("a.py");
    app.start_tool_batch(&mcp_batch(&[
        "deepwiki - ask_question (MCP)",
        "deepwiki - read_wiki_structure (MCP)",
    ]));
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    app.end_tool("It tunnels.", true);
    assert_eq!(app.place_resolved_tool(), crate::app::ToolPlacement::Held);
    app.open_permission(mcp_request());
    let page = texts(&permission_lines(&app, 120, 40));
    assert_eq!(
        page[0], "● Calling Deepwiki, reading 1 file… (ctrl+o to expand)",
        "{page:#?}"
    );
    assert!(
        page.iter()
            .any(|row| row == "● Calling Deepwiki… (ctrl+o to expand)"),
        "{page:#?}"
    );
    assert!(
        !page.iter().any(|row| row.contains("2 times")),
        "the call that ran is counted once, by the group: {page:#?}"
    );
    // Verbose output has no group: its one cell counts the whole batch.
    app.settings_mut().verbose = true;
    let verbose = texts(&permission_lines(&app, 120, 40));
    assert_eq!(
        verbose[0], "● Calling Deepwiki 2 times… (ctrl+o to expand)",
        "{verbose:#?}"
    );
}

#[test]
fn a_subagent_s_prompt_shows_the_mcp_calls_still_waiting_as_one_cell() {
    // A subagent's request lands while the round's MCP calls wait behind its
    // tree: the strip counts them in one group cell, and the prompt's context
    // keeps them one cell too — not a `⎿ Waiting…` cell per call.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(
        false,
        &[crate::stream::AgentSpec {
            id: "a1".to_string(),
            description: "Audit the wiki".to_string(),
            agent_type: "general-purpose".to_string(),
            prompt: "p".to_string(),
            background: false,
            call_id: None,
            arguments: None,
        }],
    );
    app.start_tool_batch(&mcp_batch(&[
        "deepwiki - ask_question (MCP)",
        "deepwiki - read_wiki_structure (MCP)",
    ]));
    let mut request = mcp_request();
    request.kind = crate::permission::PermissionKind::Bash;
    request.target = "ls -la".to_string();
    request.body = String::new();
    request.agent = Some("general-purpose".to_string());
    request.agent_id = Some("a1".to_string());
    app.open_permission(request);
    let page = texts(&permission_lines(&app, 120, 40));
    assert!(
        page.iter()
            .any(|row| row == "● Calling Deepwiki 2 times… (ctrl+o to expand)"),
        "{page:#?}"
    );
    assert!(
        !page.iter().any(|row| row.contains("Waiting…")),
        "{page:#?}"
    );
    // Verbose output keeps a cell per call there, as it always did.
    app.settings_mut().verbose = true;
    let verbose = texts(&permission_lines(&app, 120, 40));
    assert!(
        verbose.iter().any(|row| row.contains("Waiting…")),
        "{verbose:#?}"
    );
}

#[test]
fn an_mcp_call_with_no_arguments_is_named_alone_on_the_row() {
    let app = holding(&[(
        "deepwiki - list_repos (MCP)",
        "{}",
        "{}",
        true,
        "linuztx/alter-zero",
    )]);
    assert_eq!(
        texts(&live_group_lines(&app, 100, None, true))[1],
        "  ⎿  Deepwiki - list_repos"
    );
}
