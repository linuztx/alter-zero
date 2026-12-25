//! The ↓ background-shell manager band (`docs/tools/background.md`).

use std::time::Duration;

use super::*;
use crate::ui::theme::{tool_fail_color, tool_ok_color};
use crate::ui::wrap::cols;

#[test]
fn background_notice_lines_render_the_headline_with_outcome_colours() {
    let ok = background_notice_lines(&bg_notice(Some(0), false), 80);
    assert_eq!(
        plain(&ok[0]),
        "● Background command \"Ping x.com 200 times\" completed (exit code 0)"
    );
    assert_eq!(
        ok[0].spans[0].style.fg,
        Some(tool_ok_color()),
        "green bullet"
    );
    let failed = background_notice_lines(&bg_notice(Some(2), false), 80);
    assert_eq!(
        failed[0].spans[0].style.fg,
        Some(tool_fail_color()),
        "red bullet on failure"
    );
    let stopped = background_notice_lines(&bg_notice(None, true), 80);
    assert!(plain(&stopped[0]).contains("was stopped by the user"));
    assert!(
        !plain(&ok[0]).contains("tail"),
        "the output tail is context-only, never rendered"
    );
}

#[test]
fn a_waiting_notice_wears_the_caution_amber() {
    // A session that stopped to ask for input has neither succeeded nor
    // failed: it is waiting on someone (docs/tools/bash-tools.md).
    let notice = crate::app::BackgroundNotice {
        waiting: true,
        ..bg_notice(None, false)
    };
    let lines = background_notice_lines(&notice, 80);
    assert_eq!(
        plain(&lines[0]),
        "● Background command \"Ping x.com 200 times\" is waiting for input"
    );
    assert_eq!(
        lines[0].spans[0].style.fg,
        Some(crate::ui::theme::bg_notice_waiting_color())
    );
    assert_ne!(
        crate::ui::theme::bg_notice_waiting_color(),
        tool_fail_color()
    );
}

// ===== the page's fixtures =====

/// Taller than either page, so nothing is shed.
const TALL: u16 = 60;

/// Who started a shell: the user's own `!` command, the main agent, or a
/// subagent of this type.
#[derive(Clone, Copy)]
enum By<'a> {
    You,
    Main,
    Agent(&'a str),
}

/// A running shell: its command, the model's description of it, who started
/// it, and its runtime in seconds.
type Shell<'a> = (&'a str, Option<&'a str>, By<'a>, u64);

/// The manager open on its list over `shells`, `bash_1` first.
fn list_of(shells: &[Shell<'_>]) -> App {
    let mut app = App::new();
    for (i, (command, description, by, runtime)) in shells.iter().enumerate() {
        let id = format!("bash_{}", i + 1);
        let origin = match by {
            By::Agent(agent_type) => Some(crate::background::BgOrigin {
                agent_id: "a1".into(),
                agent_type: (*agent_type).into(),
            }),
            By::You | By::Main => None,
        };
        let from_model = !matches!(by, By::You);
        let description = description.map(str::to_string);
        app.bg_started(&id, command, description, from_model, origin);
        app.set_background_runtime(&id, Duration::from_secs(*runtime));
    }
    app.open_background_view();
    app
}

/// A bare command, as a `!` run moved to the background is.
fn bare(command: &str) -> Shell<'_> {
    (command, None, By::You, 0)
}

/// The page's rows with the list's `selected` one highlighted.
fn highlighting(app: &mut App, selected: usize) -> Vec<String> {
    app.background_view = Some(BackgroundView::List { selected });
    texts(app, 74)
}

/// The manager open on the details page of one shell that has printed
/// `output`.
fn details_of(shell: Shell<'_>, output: &str) -> App {
    let mut app = list_of(&[shell]);
    app.bg_output("bash_1", output);
    app.background_view = Some(BackgroundView::Details {
        id: "bash_1".to_string(),
    });
    app
}

fn texts_at(app: &App, width: u16, height: u16) -> Vec<String> {
    background_view_lines(app, width, height)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

fn texts(app: &App, width: u16) -> Vec<String> {
    texts_at(app, width, TALL)
}

/// What the output box holds, its borders and padding taken off.
fn boxed(rows: &[String]) -> Vec<String> {
    rows.iter()
        .filter_map(|row| row.strip_prefix("  │ "))
        .map(|row| {
            row.strip_suffix('│')
                .expect("the row is closed")
                .trim_end()
                .to_string()
        })
        .collect()
}

/// The span of `line` whose text contains `needle`.
#[track_caller]
fn span_with<'a>(line: &'a Line<'static>, needle: &str) -> &'a Span<'static> {
    line.spans
        .iter()
        .find(|span| span.content.contains(needle))
        .unwrap_or_else(|| panic!("a span with {needle:?} in {line:?}"))
}

fn bold(span: &Span<'_>) -> bool {
    span.style.add_modifier.contains(Modifier::BOLD)
}

// ===== the list =====

#[test]
fn the_list_shows_what_each_shell_is_and_how_long_it_has_run() {
    let mut app = list_of(&[
        ("ping -c 50 google.com", None, By::You, 26),
        (
            "npm run dev",
            Some("Start the dev server"),
            By::Agent("explore"),
            125,
        ),
        ("cargo watch -x test", None, By::Main, 4320),
    ]);
    assert_eq!(
        highlighting(&mut app, 1),
        [
            "─".repeat(74).as_str(),
            "  Background shells",
            "  3 running",
            "",
            "    ping -c 50 google.com   26s",
            "  ❯ npm run dev             2m 5s",
            "    cargo watch -x test     1h 12m",
            "",
            "    Start the dev server · started by the explore agent",
            "",
            "  ↑/↓ to navigate · Enter to view · x to stop · Esc to close",
            "─".repeat(74).as_str(),
        ]
    );
    // The height helper reserves exactly the painted rows.
    assert_eq!(background_view_height(&app, 74, 40), Some(12));
}

#[test]
fn every_shells_detail_says_who_started_it() {
    // Yours or the agent's: what to know before `x`. A `!` command and a
    // bare call looked the same, and with nothing under them the page lost a
    // row each time the highlight passed.
    let mut app = list_of(&[
        bare("ping x.com"),
        ("npm run dev", Some("Start the dev server"), By::Main, 0),
        ("sleep 60", None, By::Agent("general-purpose"), 0),
        ("sleep 90", Some("  \n "), By::Main, 0),
    ]);
    for (selected, detail) in [
        (0, "    Started by you"),
        (1, "    Start the dev server · started by the main agent"),
        (2, "    Started by the general-purpose agent"),
        (3, "    Started by the main agent"),
    ] {
        let rows = highlighting(&mut app, selected);
        assert_eq!(rows[9], detail);
        assert_eq!(rows.len(), 13, "one height for every row: {rows:#?}");
    }
}

#[test]
fn a_long_description_wraps_under_the_names() {
    let app = list_of(&[(
        "npm run dev",
        Some("Start the dev server for the marketing site and keep it running"),
        By::Agent("explore"),
        0,
    )]);
    let rows = texts(&app, 40);
    assert_eq!(rows[6], "    Start the dev server for the");
    assert_eq!(rows[7], "    marketing site and keep it running ·");
    assert_eq!(rows[8], "    started by the explore agent");
    assert_eq!(rows[9], "", "one blank row before the hint: {rows:#?}");
}

#[test]
fn the_highlighted_row_is_one_accent_and_the_runtimes_stay_dim() {
    // The page's rule for a list (`docs/architecture/tui-design.md` *Pages*):
    // marker and label in the accent, the label bold, the other rows in the
    // muted ink, what trails a label dim on every row.
    use crate::ui::theme::{model_id_color, model_meta_color, model_selected_color};
    let app = list_of(&[
        ("npm run dev", None, By::Main, 125),
        ("ping x.com", None, By::You, 26),
    ]);
    let lines = background_view_lines(&app, 74, TALL);
    let (selected, other) = (&lines[4], &lines[5]);
    assert_eq!(
        span_with(selected, "❯").style.fg,
        Some(model_selected_color())
    );
    let label = span_with(selected, "npm run dev");
    assert_eq!(label.style.fg, Some(model_selected_color()));
    assert!(bold(label), "the highlighted label is bold: {label:?}");
    let label = span_with(other, "ping x.com");
    assert_eq!(label.style.fg, Some(model_id_color()));
    assert!(!bold(label));
    for (line, runtime) in [(selected, "2m 5s"), (other, "26s")] {
        let runtime = span_with(line, runtime);
        assert_eq!(runtime.style.fg, Some(model_meta_color()));
        assert!(!bold(runtime), "a runtime is a fact: {runtime:?}");
    }
    assert_eq!(
        span_with(&lines[2], "2 running").style.fg,
        Some(model_meta_color())
    );
}

#[test]
fn a_long_command_gives_way_to_its_runtime() {
    // The old row cut the command where the terminal ended and said nothing.
    let long = "ping -c 50 a-host-with-a-very-long-name.internal.example.com";
    let app = list_of(&[
        (long, None, By::You, 26),
        ("npm run dev", None, By::Main, 3599),
    ]);
    let rows = texts(&app, 50);
    assert_eq!(rows[4], "  ❯ ping -c 50 a-host-with-a-very-long-…   26s");
    assert_eq!(rows[5], format!("    {:<36}   59m 59s", "npm run dev"));
    assert_eq!(cols(&rows[5]), 50, "the widest runtime just fits");
    // Past its hundredth hour a runtime takes a column more, never a cut.
    let app = list_of(&[(long, None, By::You, 403_140)]);
    let row = texts(&app, 50)[4].clone();
    assert!(row.ends_with("…   111h 59m"), "{row:?}");
    assert_eq!(cols(&row), 50);
}

#[test]
fn the_runtimes_hold_their_column_and_their_cuts_as_the_clocks_tick() {
    let long = "ping -c 50 a-host-with-a-very-long-name.internal.example.com";
    let mut app = list_of(&[bare(long), bare("npm run dev")]);
    let head = |app: &App, width: u16| -> Vec<String> {
        texts(app, width)[4..6]
            .iter()
            .map(|row| row.rsplit_once("   ").expect("the gap").0.to_string())
            .collect()
    };
    for width in [50, 90] {
        app.set_background_runtime("bash_1", Duration::ZERO);
        app.set_background_runtime("bash_2", Duration::ZERO);
        let first = head(&app, width);
        for secs in [9, 59, 60, 3599, 3600, 86_340, 345_540] {
            app.set_background_runtime("bash_1", Duration::from_secs(secs));
            assert_eq!(head(&app, width), first, "{width} columns, {secs}s");
            for row in texts(&app, width) {
                assert!(cols(&row) <= usize::from(width), "{row:?} fits {width}");
            }
        }
    }
}

#[test]
fn a_command_of_several_lines_reads_as_one_row() {
    // A heredoc or a pasted loop: the newlines painted as nothing, so its
    // lines ran together (`cd web` + `npm run dev` read `cd webnpm run dev`).
    let app = list_of(&[bare("cd web\n  npm run dev\t-- --host")]);
    assert_eq!(texts(&app, 74)[4], "  ❯ cd web npm run dev -- --host   0s");
}

#[test]
fn a_long_list_windows_on_the_highlight_and_counts_what_it_hides() {
    let commands: Vec<String> = (1..=8).map(|i| format!("sleep {i}00")).collect();
    let shells: Vec<Shell<'_>> = commands.iter().map(|command| bare(command)).collect();
    let mut app = list_of(&shells);
    let top = highlighting(&mut app, 0);
    assert_eq!(top[2], "  8 running");
    assert_eq!(top[3], "", "nothing above: {top:#?}");
    assert_eq!(top[4], "  ❯ sleep 100   0s");
    assert_eq!(top[8], "    sleep 500   0s");
    assert_eq!(top[9], "  ↓ 3 more below");
    assert_eq!(top[10], "    Started by you");
    assert!(top[12].starts_with("  ↑/↓ to navigate"), "{top:#?}");

    let middle = highlighting(&mut app, 4);
    assert_eq!(middle[3], "  ↑ 2 more above");
    assert_eq!(middle[6], "  ❯ sleep 500   0s", "centred: {middle:#?}");
    assert_eq!(middle[9], "  ↓ 1 more below");

    let end = highlighting(&mut app, 7);
    assert_eq!(end[3], "  ↑ 3 more above");
    assert_eq!(end[8], "  ❯ sleep 800   0s");
    assert_eq!(end[9], "", "nothing below: {end:#?}");
    assert_eq!(top.len(), middle.len(), "scrolling never moves the hint");
    assert_eq!(top.len(), end.len());
}

#[test]
fn a_short_terminal_sheds_the_lists_rows_and_never_flows() {
    // The `/worktree` page's ladder: the detail goes first, then the count,
    // then rows of the window, down to the title. A list that ticks must not
    // have rows in scrollback to go stale.
    let shells: Vec<Shell<'_>> = (0..8)
        .map(|_| ("npm run dev", Some("Start the dev server"), By::Main, 5))
        .collect();
    let mut app = list_of(&shells);
    highlighting(&mut app, 4);
    let whole = texts(&app, 74).len();
    assert_eq!(whole, 14);
    let mut last = 0;
    for height in 1..=20_u16 {
        let rows = texts_at(&app, 74, height);
        assert!(rows.len() <= usize::from(height), "{height}: {rows:#?}");
        assert!(rows.len() >= last, "more room never shows less: {rows:#?}");
        last = rows.len();
        assert!(
            rows.iter().any(|row| row == "  Background shells"),
            "{height} rows: the title stays: {rows:#?}"
        );
        assert_eq!(
            rows.iter().any(|row| row.contains("❯ npm run dev")),
            height >= 2,
            "{height} rows: the highlighted shell stays: {rows:#?}"
        );
        assert_eq!(
            rows.iter().any(|row| row.contains("Esc to close")),
            height >= 3,
            "{height} rows: the hint stays: {rows:#?}"
        );
        assert_eq!(
            rows.iter().any(|row| row.contains("Start the dev server")),
            usize::from(height) >= whole,
            "{height} rows: the detail is the first to go: {rows:#?}"
        );
        // Every reader builds the same page from the height it reserved.
        let reserved = u16::try_from(rows.len()).unwrap();
        assert_eq!(texts_at(&app, 74, reserved), rows, "{height} rows");
    }
}

#[test]
fn the_lists_hint_names_only_what_a_key_does_now() {
    // One shell: ↑/↓ have nowhere to go.
    let one = list_of(&[bare("ping x.com")]);
    let rows = texts(&one, 74);
    assert_eq!(
        rows[rows.len() - 2],
        "  Enter to view · x to stop · Esc to close"
    );
    // A narrow terminal drops whole clauses, and keeps the key that closes.
    let two = list_of(&[bare("ping x.com"), bare("sleep 5")]);
    let hint = |width: u16| {
        let rows = texts(&two, width);
        rows[rows.len() - 2].clone()
    };
    assert_eq!(
        hint(60),
        "  ↑/↓ to navigate · Enter to view · x to stop · Esc to close"
    );
    assert_eq!(hint(59), "  Enter to view · x to stop · Esc to close");
    assert_eq!(hint(40), "  x to stop · Esc to close");
    assert_eq!(hint(20), "  Esc to close");
}

/// The empty page is the renderer's defensive fallback, not a page the app
/// walks to: a live band closes with its last shell (`App::bg_exited`), and
/// the footer indicator that opens one needs a shell to light. Only the
/// public `open_background_view` can reach it — so that is how it is driven
/// here.
#[test]
fn the_empty_list_says_so_and_offers_only_the_way_out() {
    let mut app = list_of(&[bare("ping x.com")]);
    app.bg_exited("bash_1", Some(0), false);
    app.open_background_view();
    assert_eq!(
        texts(&app, 60),
        [
            "─".repeat(60).as_str(),
            "  Background shells",
            "",
            "  No shells running",
            "",
            "  Esc to close",
            "─".repeat(60).as_str(),
        ]
    );
}

#[test]
fn details_of_a_vanished_shell_fall_back_to_the_list() {
    // A Details view pointing at an unknown id renders the list instead
    // (bg_exited retargets, so this is the defensive path).
    let mut app = list_of(&[bare("ping x.com")]);
    app.background_view = Some(BackgroundView::Details {
        id: "ghost".to_string(),
    });
    let rows = texts(&app, 60);
    assert_eq!(rows[1], "  Background shells");
    assert_eq!(rows[4], "  ❯ ping x.com   0s");
}

// ===== the details page =====

#[test]
fn the_details_page_leads_with_the_command_over_its_live_output() {
    let app = details_of(
        (
            "npm run dev",
            Some("Start the dev server"),
            By::Agent("explore"),
            125,
        ),
        "VITE v7.1.2  ready in 412 ms\n\n->  Local:   http://localhost:5173/\n",
    );
    let border = "─".repeat(70 - 2 - 9);
    assert_eq!(
        texts(&app, 74),
        [
            "─".repeat(74),
            "  Shell details".to_string(),
            "  Running for 2m 5s · started by the explore agent".to_string(),
            String::new(),
            "  npm run dev".to_string(),
            "  Start the dev server".to_string(),
            String::new(),
            format!("  ╭─ Output {border}╮"),
            format!("  │ {:<66} │", "VITE v7.1.2  ready in 412 ms"),
            format!("  │ {:<66} │", ""),
            format!("  │ {:<66} │", "->  Local:   http://localhost:5173/"),
            format!("  ╰{}╯", "─".repeat(68)),
            String::new(),
            "  x to stop · ← to go back · Esc to close".to_string(),
            "─".repeat(74),
        ]
    );
    assert_eq!(background_view_height(&app, 74, 40), Some(15));
}

#[test]
fn a_user_run_shells_page_has_no_description() {
    let rows = texts(&details_of(("ping x.com", None, By::You, 3), "PONG\n"), 74);
    assert_eq!(rows[2], "  Running for 3s · started by you");
    assert_eq!(rows[4], "  ping x.com");
    assert_eq!(rows[5], "", "nothing to add under it: {rows:#?}");
    assert!(rows[6].starts_with("  ╭─ Output ─"), "{rows:#?}");
}

#[test]
fn the_ticking_clock_never_changes_the_details_pages_height() {
    // `1m 9s` to `1m 10s` takes a column more: where the row just fitted, who
    // started the shell wrapped onto another and back twice a minute, and the
    // command and the box under it moved each time.
    let by = By::Agent("general-purpose");
    let mut app = details_of(("npm run dev", None, by, 0), "ready\n");
    // (Narrower than this, the clock's own words wrap.)
    for width in 21..=100_u16 {
        app.set_background_runtime("bash_1", Duration::ZERO);
        let height = texts(&app, width).len();
        for secs in [9, 10, 59, 60, 69, 70, 599, 600, 3599, 3600, 86_340, 345_540] {
            app.set_background_runtime("bash_1", Duration::from_secs(secs));
            let rows = texts(&app, width);
            assert_eq!(rows.len(), height, "{width} columns, {secs}s: {rows:#?}");
        }
    }
    // Where the two don't fit one row, each has its own.
    let rows = texts(&app, 48);
    assert_eq!(rows[2], "  Running for 95h 59m");
    assert_eq!(rows[3], "  Started by the general-purpose agent");
    assert_eq!(rows[4], "");
}

#[test]
fn a_long_command_wraps_whole_with_its_own_spacing() {
    let command = "for i in $(seq 1 100); do echo tick $i; sleep 1; done \
                   && echo all done at the end";
    let rows = texts(&details_of((command, None, By::Main, 123), ""), 60);
    assert_eq!(rows[2], "  Running for 2m 3s · started by the main agent");
    assert_eq!(
        rows[4],
        "  for i in $(seq 1 100); do echo tick $i; sleep 1; done &&"
    );
    assert_eq!(rows[5], "  echo all done at the end");
    // A script keeps its lines and its indent, a tab's included.
    let script = "while true; do\n\tcurl -s localhost\ndone";
    let rows = texts(&details_of(bare(script), ""), 60);
    assert_eq!(rows[4], "  while true; do");
    assert_eq!(rows[5], "      curl -s localhost");
    assert_eq!(rows[6], "  done");
}

#[test]
fn a_line_wider_than_the_box_keeps_both_its_ends_on_one_row() {
    // The report's own screen: every row of a ping was cut at the border
    // with no `…`, losing the time, the one part worth reading. Wrapped, half
    // as many fitted and nothing lined up; a build's or a JSON log's lines
    // ran into one block.
    let output: String = (18..=27)
        .map(|i| {
            format!(
                "64 bytes from ncmnlh-ak-in-x0e.1e100.net (2404:6800:4017:809::200e): \
                 icmp_seq={i} ttl=117 time=36.7 ms\n"
            )
        })
        .collect();
    let rows = boxed(&texts(&details_of(bare("ping google.com"), &output), 90));
    assert_eq!(rows.len(), 10, "a row for each line: {rows:#?}");
    for (row, i) in rows.iter().zip(18..) {
        assert_eq!(
            *row,
            format!(
                "64 bytes from ncmnlh-ak-in-x0e.1e100.net…::200e): \
                 icmp_seq={i} ttl=117 time=36.7 ms"
            )
        );
    }
}

#[test]
fn a_terminal_sessions_screen_is_cut_at_its_right_edge() {
    // A screen is a picture: `top`'s columns line up down the box. Cut in the
    // middle, each row would lose a different stretch and none of them would.
    let mut app = details_of(bare("top"), "");
    app.bg_screen(
        "bash_1",
        "  PID USER     %CPU COMMAND\n    \
         1 root      0.0 /usr/lib/systemd/systemd --system\n  \
         812 postgres 12.5 postgres: background writer",
    );
    assert_eq!(
        boxed(&texts(&app, 44)),
        [
            "  PID USER     %CPU COMMAND",
            "    1 root      0.0 /usr/lib/system…",
            "  812 postgres 12.5 postgres: backg…",
        ]
    );
}

#[test]
fn the_box_holds_the_newest_lines_of_a_long_output() {
    let output: String = (1..=12)
        .map(|i| format!("64 bytes from x.com seq={i}\n"))
        .collect();
    let rows = boxed(&texts(&details_of(bare("ping x.com"), &output), 74));
    assert_eq!(rows.len(), 10, "{rows:#?}");
    assert_eq!(rows[0], "64 bytes from x.com seq=3");
    assert_eq!(rows[9], "64 bytes from x.com seq=12");
    // One endless line is one row, not the whole box.
    let long = format!(
        "first\n{{\"id\":1{}}}\nlast",
        ",\"key\":\"value\"".repeat(200)
    );
    let rows = boxed(&texts(&details_of(bare("cat"), &long), 74));
    assert_eq!(rows.len(), 3, "{rows:#?}");
    assert!(rows[1].starts_with("{\"id\":1,"), "{rows:#?}");
    assert!(rows[1].ends_with("\"value\"}"), "{rows:#?}");
}

#[test]
fn the_box_says_when_it_holds_only_the_last_lines() {
    let printing = |lines: usize| {
        let output: String = (1..=lines).map(|i| format!("line {i}\n")).collect();
        details_of(bare("cmd"), &output)
    };
    let top = |app: &App, width: u16, height: u16| {
        let rows = texts_at(app, width, height);
        rows.into_iter()
            .find(|row| row.starts_with("  ╭"))
            .expect("the box's top border")
    };
    // All of it is there: nothing to add.
    assert_eq!(
        top(&printing(10), 74, TALL),
        format!("  ╭─ Output {}╮", "─".repeat(59))
    );
    assert_eq!(
        top(&printing(11), 74, TALL),
        format!("  ╭─ Output {} last 10 lines ─╮", "─".repeat(43))
    );
    // The box of a short terminal holds fewer, and says how many.
    let short = top(&printing(11), 74, 12);
    assert!(short.ends_with(" last 3 lines ─╮"), "{short:?}");
    // Too narrow for both, the count goes first and the name after it.
    for width in 12..=74_u16 {
        let border = top(&printing(11), width, TALL);
        assert_eq!(cols(&border), usize::from(width) - 2, "{border:?}");
        assert_eq!(
            border.contains(" last 10 lines "),
            width >= 32,
            "{border:?}"
        );
        assert_eq!(border.contains(" Output "), width >= 16, "{border:?}");
    }
}

#[test]
fn the_box_is_as_tall_as_its_output() {
    // A quiet shell used to sit over nine blank rows and `Showing 1 line`.
    let one = boxed(&texts(&details_of(bare("cmd"), "listening on :8080\n"), 74));
    assert_eq!(one, ["listening on :8080"]);
    // Blank rows around the output say nothing; the ones inside it do.
    let spaced = boxed(&texts(&details_of(bare("cmd"), "\n\na\n\nb\n\n"), 74));
    assert_eq!(spaced, ["a", "", "b"]);
}

#[test]
fn a_silent_shell_says_it_has_printed_nothing() {
    use crate::ui::theme::model_meta_color;
    for output in ["", "\n", "\n\n"] {
        let app = details_of(bare("sleep 60"), output);
        assert_eq!(boxed(&texts(&app, 74)), ["No output yet"], "{output:?}");
        let lines = background_view_lines(&app, 74, TALL);
        let placeholder = lines
            .iter()
            .find(|line| plain(line).contains("No output yet"))
            .expect("the placeholder");
        assert_eq!(
            span_with(placeholder, "No output yet").style.fg,
            Some(model_meta_color()),
            "dim: it is the page's word, not the shell's"
        );
    }
}

#[test]
fn tabs_keep_the_outputs_columns_apart() {
    // A tab is zero display columns, so `ps`'s and `docker`'s tab-separated
    // columns ran together in the box.
    let rows = boxed(&texts(&details_of(bare("cmd"), "PID\tNAME\n\tnode\n"), 74));
    assert_eq!(rows, ["PID    NAME", "    node"]);
}

#[test]
fn a_cleared_screen_never_shrinks_the_box() {
    // A TTY session's output is a screen, not a log, and a program may clear
    // and redraw it for as long as it runs. The box keeps the rows of the
    // tallest screen it has shown, or each pass would move the hint under it.
    let mut app = details_of(bare("top"), "");
    app.bg_screen("bash_1", "one\ntwo\nthree\nfour");
    let full = texts(&app, 74);
    assert_eq!(boxed(&full), ["one", "two", "three", "four"]);
    for screen in ["", "one", "one\ntwo\nthree\nfour"] {
        app.bg_screen("bash_1", screen);
        let rows = texts(&app, 74);
        assert_eq!(rows.len(), full.len(), "after {screen:?}: {rows:#?}");
        assert_eq!(boxed(&rows).len(), 4);
    }
    app.bg_screen("bash_1", "");
    assert_eq!(
        boxed(&texts(&app, 74)),
        ["", "", "", ""],
        "a cleared screen is blank, not a shell that never printed"
    );
    // A screen taller than the box takes the whole box, and still keeps it.
    let tall: Vec<String> = (1..=24).map(|i| format!("row {i}")).collect();
    app.bg_screen("bash_1", &tall.join("\n"));
    assert_eq!(boxed(&texts(&app, 74)).len(), 10);
    app.bg_screen("bash_1", "one");
    assert_eq!(boxed(&texts(&app, 74)).len(), 10);
}

#[test]
fn lines_dropped_from_the_kept_output_never_shrink_the_box() {
    // Only the newest 16 KiB of a log is kept, and lines this long fill it
    // with a handful: one longer still pushes several out at once.
    let line = |id: usize, bytes: usize| format!("{id}{}\n", "x".repeat(bytes));
    let output: String = (1..=8).map(|id| line(id, 2000)).collect();
    let mut app = details_of(bare("api"), &output);
    assert_eq!(boxed(&texts(&app, 74)).len(), 8);
    assert!(!texts(&app, 74).join("\n").contains(" last "), "all of it");
    app.bg_output("bash_1", &line(9, 6000));
    let kept = app.background()[0].output.lines().count();
    assert!(kept < 8, "some of them left: {kept}");
    let rows = texts(&app, 74);
    assert_eq!(boxed(&rows).len(), 8, "{rows:#?}");
    // …and the lines that left count as hidden, though all the kept ones show.
    assert!(
        rows.iter()
            .any(|row| row.contains(&format!(" last {kept} lines "))),
        "{rows:#?}"
    );
}

#[test]
fn a_short_terminal_takes_rows_from_the_box_before_the_page_flows() {
    // Title, state and command stay beside the latest output; the box gives
    // up its older rows first, down to three.
    let output: String = (1..=30).map(|i| format!("line {i}\n")).collect();
    let app = details_of(("npm run dev", Some("Dev server"), By::Main, 5), &output);
    let whole = texts(&app, 74).len();
    assert_eq!(whole, 22);
    for height in 1..=40_u16 {
        let rows = texts_at(&app, 74, height);
        let shown = boxed(&rows);
        assert!((3..=10).contains(&shown.len()), "{height} rows: {rows:#?}");
        assert_eq!(shown.last().map(String::as_str), Some("line 30"));
        if usize::from(height) >= whole - 7 {
            assert_eq!(
                rows.len(),
                whole.min(usize::from(height)),
                "{height} rows: the page fills what it is given and no more"
            );
        } else {
            assert_eq!(rows.len(), whole - 7, "{height} rows: it flows from here");
        }
        // Every reader of the page builds the same one, whether it passes
        // the terminal's height or the region already reserved for the page.
        let reserved = u16::try_from(rows.len()).unwrap().min(height);
        assert_eq!(texts_at(&app, 74, reserved), rows, "{height} rows");
    }
}

#[test]
fn the_details_hint_leads_with_the_act_and_keeps_the_way_out() {
    let app = details_of(bare("ping x.com"), "PONG\n");
    let hint = |width: u16| {
        let rows = texts(&app, width);
        rows[rows.len() - 2].clone()
    };
    assert_eq!(hint(74), "  x to stop · ← to go back · Esc to close");
    assert_eq!(hint(40), "  x to stop · Esc to close");
    assert_eq!(hint(20), "  Esc to close");
}

#[test]
fn the_details_pages_parts_wear_their_roles() {
    use crate::ui::theme::{ai_color, border_color, model_meta_color, tool_output_color};
    let app = details_of(
        ("npm run dev", Some("Dev server"), By::Agent("explore"), 5),
        "ready\n",
    );
    let lines = background_view_lines(&app, 74, TALL);
    let ink = |needle: &str| {
        let line = lines
            .iter()
            .find(|line| plain(line).contains(needle))
            .unwrap_or_else(|| panic!("a row with {needle:?}"));
        span_with(line, needle).style.fg
    };
    let state = "Running for 5s · started by the explore agent";
    assert_eq!(ink(state), Some(model_meta_color()));
    assert_eq!(ink("npm run dev"), Some(ai_color()));
    assert_eq!(ink("Dev server"), Some(model_meta_color()));
    assert_eq!(ink("Output"), Some(model_meta_color()));
    assert_eq!(ink("╭"), Some(border_color()));
    assert_eq!(ink("ready"), Some(tool_output_color()));
    assert_eq!(ink("╰"), Some(border_color()));
}

// ===== both pages =====

#[test]
fn both_pages_hug_their_frame() {
    // The title straight under the opening rule, the key hints straight
    // over the closing one, on every state of either page.
    let shells = [
        (
            "npm run dev",
            Some("Start the dev server"),
            By::Agent("explore"),
            5,
        ),
        bare("ping x.com"),
    ];
    let mut empty = list_of(&[bare("ping x.com")]);
    empty.bg_exited("bash_1", Some(0), false);
    empty.open_background_view();
    let mut quiet = list_of(&shells);
    highlighting(&mut quiet, 1);
    for (what, app) in [
        ("the list", list_of(&shells)),
        ("a quiet row", quiet),
        ("the empty list", empty),
        ("a shell's details", details_of(shells[0], "ready\n")),
        ("a silent shell's details", details_of(shells[1], "")),
    ] {
        for width in [24, 60, 100] {
            for height in [6, 14, TALL] {
                assert_frame_hugs_content(what, &background_view_lines(&app, width, height));
            }
        }
    }
}

#[test]
fn every_row_fits_its_width() {
    let long = "x".repeat(300);
    let wide = "世界👩‍💻".repeat(12);
    let shells = [
        (
            long.as_str(),
            Some(long.as_str()),
            By::Agent("explore"),
            359_999,
        ),
        (wide.as_str(), None, By::You, 5),
    ];
    let mut second = list_of(&shells);
    highlighting(&mut second, 1);
    let pages = [
        list_of(&shells),
        second,
        details_of(shells[0], &long),
        details_of(shells[1], &format!("{wide}\n").repeat(11)),
    ];
    for width in 1..=100_u16 {
        for app in &pages {
            for line in background_view_lines(app, width, TALL) {
                // Below a dozen columns the family's own inset and borders
                // are wider than the terminal; painting clips them.
                assert!(
                    width < 12 || line.width() <= usize::from(width),
                    "{width} columns: {:?}",
                    plain(&line)
                );
                // The box is one straight-sided shape whatever is in it.
                if width >= 12 && plain(&line).trim_start().starts_with(['╭', '│', '╰']) {
                    assert_eq!(line.width(), usize::from(width) - 2, "{:?}", plain(&line));
                }
            }
        }
    }
}

#[test]
fn both_page_titles_wear_the_menus_title_dress() {
    // The band is a walk like `/hooks` and `/mcp`, whose every level
    // headlines in the pages' one title dress — the row that answers "where
    // am I?". `Background shells` and `Shell details` are this walk's two
    // levels.
    let list = background_view_lines(&list_of(&[bare("ping x.com")]), 60, TALL);
    let details = background_view_lines(&details_of(bare("ping x.com"), ""), 60, TALL);
    for (lines, title) in [(&list, "Background shells"), (&details, "Shell details")] {
        assert_eq!(plain(&lines[1]).trim(), title);
        assert!(
            wears_the_title_dress(&lines[1]),
            "{title} wears the title dress the other menus' titles do"
        );
    }
}

#[test]
fn the_hidden_cursor_rests_on_the_highlighted_row() {
    // Its siblings' seat, so the caret has a short way to travel when the
    // band closes; it used to park in the band's far corner.
    let mut app = list_of(&[bare("ping x.com"), bare("sleep 5")]);
    highlighting(&mut app, 1);
    let height = background_view_height(&app, 74, 40).unwrap();
    let area = Rect::new(0, 0, 74, height);
    assert_eq!(cursor_position(area, &app), (2, 5));
    // The details page highlights nothing: the seat is just past its hint.
    let app = details_of(bare("ping x.com"), "PONG\n");
    let height = background_view_height(&app, 74, 40).unwrap();
    let area = Rect::new(0, 0, 74, height);
    let hint = u16::try_from(cols("  x to stop · ← to go back · Esc to close")).unwrap();
    assert_eq!(cursor_position(area, &app), (hint, height - 2));
}
