//! The ↓ background-shell manager band (`docs/tools/background.md`).

use std::time::Duration;

use super::*;
use crate::llm::mcp::{McpTaskEnd, McpTaskOutcome};
use crate::ui::theme::{tool_dim_color, tool_fail_color, tool_ok_color};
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

/// 3:58 PM on December 18, 2026, UTC.
const ENDED_AT: i64 = 1_797_609_480;

/// How a shell ends: an exit code, a signal, or stopped.
#[derive(Clone, Copy, Debug)]
enum Ends {
    With(i32),
    Killed,
    Stopped,
}

/// Shell `bash_{n}` ends, at [`ENDED_AT`].
fn ends(app: &mut App, n: usize, how: Ends) {
    app.set_unix_clock(|| ENDED_AT);
    let (code, killed) = match how {
        Ends::With(code) => (Some(code), false),
        Ends::Killed => (None, false),
        Ends::Stopped => (None, true),
    };
    app.bg_exited(&format!("bash_{n}"), code, killed);
}

/// The manager open on `view` over `shells`, those of `finished` having ended
/// in that order.
fn showing(shells: &[Shell<'_>], finished: &[(usize, Ends)], view: BackgroundView) -> App {
    let mut app = list_of(shells);
    for (n, how) in finished {
        ends(&mut app, *n, *how);
    }
    app.background_view = Some(view);
    app
}

/// The manager open on its list of two running shells, three more having
/// finished: one of each outcome there is most of.
fn a_working_session() -> App {
    let mut app = list_of(&[
        ("npm run dev", Some("Start the dev server"), By::Main, 724),
        ("ping -c 50 google.com", None, By::You, 49),
        ("npm run build", None, By::Main, 12),
        (
            "cargo test --lib",
            Some("Run the unit tests"),
            By::Agent("explore"),
            90,
        ),
        ("cargo watch -x check", None, By::Main, 62),
    ]);
    ends(&mut app, 2, Ends::Stopped);
    ends(&mut app, 3, Ends::With(0));
    ends(&mut app, 4, Ends::With(101));
    app
}

/// The list page's rows with the `selected` one highlighted.
fn highlighting(app: &mut App, selected: usize) -> Vec<String> {
    highlighting_at(app, selected, 74)
}

/// The rows of the finished shells' page with the `selected` one highlighted.
fn earlier(app: &mut App, selected: usize) -> Vec<String> {
    earlier_at(app, selected, 74)
}

/// [`earlier`] on a terminal `width` columns wide.
fn earlier_at(app: &mut App, selected: usize, width: u16) -> Vec<String> {
    app.background_view = Some(BackgroundView::Earlier { selected });
    texts(app, width)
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

/// [`highlighting`] on a terminal `width` columns wide.
fn highlighting_at(app: &mut App, selected: usize, width: u16) -> Vec<String> {
    app.background_view = Some(BackgroundView::List { selected });
    texts(app, width)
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
        ("npm run dev", Some("Start the dev server"), By::Main, 125),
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
            "    Earlier in this session (0)",
            "",
            "    Start the dev server · started by the main agent",
            "",
            "  ↑/↓ to navigate · Enter to view · x to stop · Esc to close",
            "─".repeat(74).as_str(),
        ]
    );
    // The height helper reserves exactly the painted rows.
    assert_eq!(background_view_height(&app, 74, 40), Some(14));
}

#[test]
fn the_list_keeps_the_finished_shells_behind_one_row() {
    // What runs is what the list is opened for, and it stays as short as
    // that however many have come and gone.
    let mut app = a_working_session();
    assert_eq!(
        highlighting(&mut app, 2),
        [
            "─".repeat(74).as_str(),
            "  Background shells",
            "  2 running",
            "",
            "    npm run dev            12m 4s",
            "    cargo watch -x check   1m 2s",
            "",
            "  ❯ Earlier in this session (3)",
            "",
            "    Last: Run the unit tests · exit 101 · 3:58 PM",
            "",
            "  ↑/↓ to navigate · Enter to view · Esc to close",
            "─".repeat(74).as_str(),
        ]
    );
    // On a shell's row there is something to stop, and nothing else moves.
    let rows = highlighting(&mut app, 0);
    assert_eq!(rows.len(), 13);
    assert_eq!(rows[7], "    Earlier in this session (3)");
    assert_eq!(
        rows[9],
        "    Start the dev server · started by the main agent"
    );
    assert_eq!(
        rows[11],
        "  ↑/↓ to navigate · Enter to view · x to stop · Esc to close"
    );
}

#[test]
fn the_finished_shells_have_a_page_that_says_how_each_ended() {
    // They left the list the moment they ended, so what ran earlier in the
    // session, and what it printed, could not be looked at again.
    let mut app = a_working_session();
    assert_eq!(
        earlier(&mut app, 0),
        [
            "─".repeat(74).as_str(),
            "  Earlier in this session",
            "  3 shells finished",
            "",
            "  ❯ cargo test --lib        1m 30s   ✘ exit 101",
            "    npm run build           12s      ✔ exit 0",
            "    ping -c 50 google.com   49s      ✘ stopped",
            "",
            "    Run the unit tests · finished 3:58 PM",
            "",
            "  ↑/↓ to navigate · Enter to view · ← to go back · Esc to close",
            "─".repeat(74).as_str(),
        ]
    );
    assert_eq!(background_view_height(&app, 74, 40), Some(12));
}

#[test]
fn a_list_with_nothing_running_leads_to_what_did() {
    // The last shell ended with the list open on it.
    let mut app = list_of(&[("cargo test", Some("Run the tests"), By::Main, 90)]);
    ends(&mut app, 1, Ends::With(0));
    assert_eq!(
        texts(&app, 74),
        [
            "─".repeat(74).as_str(),
            "  Background shells",
            "  None running",
            "",
            "  ❯ Earlier in this session (1)",
            "",
            "    Last: Run the tests · exit 0 · 3:58 PM",
            "",
            "  Enter to view · Esc to close",
            "─".repeat(74).as_str(),
        ]
    );
}

#[test]
fn the_finished_shells_row_says_how_the_last_of_them_ended() {
    let detail = |command: &str, description: Option<&str>, how: Ends, width: u16| {
        let mut app = list_of(&[(command, description, By::Main, 0), bare("sleep 9")]);
        ends(&mut app, 1, how);
        let rows = highlighting_at(&mut app, 1, width);
        // On one row whatever its name, so the page holds its height as the
        // highlight comes and goes.
        assert_eq!(rows.len(), highlighting_at(&mut app, 0, width).len());
        assert!(cols(&rows[8]) <= usize::from(width), "{rows:#?}");
        rows[8].clone()
    };
    assert_eq!(
        detail("cargo test", Some("Run the tests"), Ends::With(0), 74),
        "    Last: Run the tests · exit 0 · 3:58 PM"
    );
    assert_eq!(
        detail("ping x.com", None, Ends::Stopped, 74),
        "    Last: ping x.com · stopped · 3:58 PM"
    );
    assert_eq!(
        detail("cd web\n  npm run dev", Some(" "), Ends::Killed, 74),
        "    Last: cd web npm run dev · terminated · 3:58 PM"
    );
    // A long name gives way to what became of it, and on the narrowest
    // terminals the time goes, then that.
    let long = "Start the dev server for the marketing site and keep it running";
    for (width, row) in [
        (50, "    Last: Start the dev server… · exit 1 · 3:58 PM"),
        (37, "    Last: Start t… · exit 1 · 3:58 PM"),
        (36, "    Last: Start the dev se… · exit 1"),
        (27, "    Last: Start t… · exit 1"),
        (26, "    Last: Start the dev s…"),
    ] {
        assert_eq!(detail("x", Some(long), Ends::With(1), width), row);
    }
}

#[test]
fn the_finished_shells_row_reads_as_a_row_with_a_count() {
    // An event's on `/hooks`: the name in a row's ink with the count in the
    // accent, all of it the accent once highlighted.
    use crate::ui::theme::{model_id_color, model_meta_color, model_selected_color};
    let mut app = a_working_session();
    let mut row = |selected: usize| {
        highlighting(&mut app, selected);
        background_view_lines(&app, 74, TALL)[7].clone()
    };
    let (resting, highlighted) = (row(0), row(2));
    let name = span_with(&resting, "Earlier in this session");
    assert_eq!(name.style.fg, Some(model_id_color()));
    assert!(!bold(name));
    let count = span_with(&resting, "(3)");
    assert_eq!(count.style.fg, Some(model_selected_color()));
    for part in ["❯", "Earlier in this session", "(3)"] {
        let span = span_with(&highlighted, part);
        assert_eq!(span.style.fg, Some(model_selected_color()), "{part}");
    }
    assert!(bold(span_with(&highlighted, "Earlier in this session")));
    // A count of none is nothing to choose, so the whole row is dim.
    let none = &background_view_lines(&list_of(&[bare("sleep 9")]), 74, TALL)[6];
    let row = span_with(none, "Earlier in this session (0)");
    assert_eq!(row.style.fg, Some(model_meta_color()));
}

#[test]
fn a_narrow_list_cuts_that_rows_name_and_never_its_count() {
    let mut app = a_working_session();
    for width in 14..=80_u16 {
        for selected in [0, 2] {
            let rows = highlighting_at(&mut app, selected, width);
            let row = rows
                .iter()
                .find(|row| row.contains("(3)"))
                .unwrap_or_else(|| panic!("{width}: the count: {rows:#?}"));
            assert!(cols(row) <= usize::from(width), "{width}: {row:?}");
            let whole = row.contains("Earlier in this session (3)");
            assert_eq!(whole, width >= 31, "{width}: {row:?}");
            assert!(whole || row.contains('…'), "{width}: {row:?}");
        }
    }
}

#[test]
fn each_lists_subtitle_counts_what_is_on_it() {
    let mut app = list_of(&[bare("a"), bare("b")]);
    assert_eq!(highlighting(&mut app, 0)[2], "  2 running");
    ends(&mut app, 1, Ends::With(0));
    assert_eq!(highlighting(&mut app, 0)[2], "  1 running");
    assert_eq!(earlier(&mut app, 0)[2], "  1 shell finished");
    ends(&mut app, 2, Ends::Killed);
    assert_eq!(highlighting(&mut app, 0)[2], "  None running");
    let rows = earlier(&mut app, 0);
    assert_eq!(rows[2], "  2 shells finished");
    assert_eq!(rows[4], "  ❯ b   0s   ✘ terminated", "no clock to wait for");
    assert_eq!(rows[5], "    a   0s   ✔ exit 0");
}

#[test]
fn a_finished_shells_detail_says_when_it_ended() {
    let mut app = list_of(&[
        ("cargo test", Some("Run the tests"), By::Main, 0),
        ("ping x.com", None, By::You, 0),
    ]);
    ends(&mut app, 1, Ends::With(0));
    ends(&mut app, 2, Ends::With(0));
    let detail = |app: &mut App, row: usize| earlier(app, row)[7].clone();
    assert_eq!(detail(&mut app, 0), "    Finished 3:58 PM");
    assert_eq!(detail(&mut app, 1), "    Run the tests · finished 3:58 PM");
    // Read again the next day, it says which day that was.
    app.set_unix_clock(|| ENDED_AT + 86_400);
    assert_eq!(detail(&mut app, 0), "    Finished Dec 18 at 3:58 PM");
    // With no clock to say when, it says whose it was, as a running one does.
    let mut app = list_of(&[bare("sleep 9"), bare("ping x.com")]);
    app.bg_exited("bash_2", Some(0), false);
    assert_eq!(earlier(&mut app, 0)[6], "    Started by you");
}

#[test]
fn an_outcome_colours_only_its_mark() {
    // A status is a fact: the check or the cross is what the eye hunts for
    // down the column, and its words stay dim, `/skills`' rule.
    use crate::ui::theme::{model_id_color, model_meta_color, model_selected_color};
    let mut app = a_working_session();
    earlier(&mut app, 0);
    let lines = background_view_lines(&app, 74, TALL);
    let (failed, passed) = (&lines[4], &lines[5]);
    assert_eq!(span_with(failed, "✘").style.fg, Some(tool_fail_color()));
    assert_eq!(span_with(passed, "✔").style.fg, Some(tool_ok_color()));
    for (line, words) in [(failed, "exit 101"), (passed, "exit 0")] {
        let words = span_with(line, words);
        assert_eq!(words.style.fg, Some(model_meta_color()));
        assert!(!bold(words), "{words:?}");
    }
    // The names keep a list's own inks.
    let highlighted = span_with(failed, "cargo test --lib");
    assert_eq!(highlighted.style.fg, Some(model_selected_color()));
    let other = span_with(passed, "npm run build");
    assert_eq!(other.style.fg, Some(model_id_color()));
}

#[test]
fn a_narrow_list_keeps_the_mark_and_drops_its_words() {
    let mut app = a_working_session();
    for width in 20..=80_u16 {
        let rows = earlier_at(&mut app, 0, width);
        // The title above the list wraps on the narrowest of them.
        let first = rows.iter().position(String::is_empty).unwrap() + 1;
        let list = &rows[first..first + 3];
        for row in list {
            assert!(cols(row) <= usize::from(width), "{width}: {row:?}");
        }
        let words = width >= 13 + 8 + 3 + 10;
        for (row, mark, word) in [
            (&list[0], '✘', "exit 101"),
            (&list[1], '✔', "exit 0"),
            (&list[2], '✘', "stopped"),
        ] {
            let end = if words {
                format!("{mark} {word}")
            } else {
                mark.to_string()
            };
            assert!(row.ends_with(&end), "{width}: {end:?} ends {row:?}");
        }
        // Marks stand in one column, whatever is beside them.
        let columns: Vec<usize> = list
            .iter()
            .map(|row| cols(&row[..row.find(['✔', '✘']).expect("the mark")]))
            .collect();
        assert!(
            columns.iter().all(|column| *column == columns[0]),
            "{width}: {list:#?}"
        );
    }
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
        assert_eq!(rows[11], detail);
        assert_eq!(rows.len(), 15, "one height for every row: {rows:#?}");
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
    assert_eq!(rows[8], "    Start the dev server for the");
    assert_eq!(rows[9], "    marketing site and keep it running ·");
    assert_eq!(rows[10], "    started by the explore agent");
    assert_eq!(rows[11], "", "one blank row before the hint: {rows:#?}");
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
    let commands: Vec<String> = (1..=9).map(|i| format!("sleep {i}00")).collect();
    let shells: Vec<Shell<'_>> = commands.iter().map(|command| bare(command)).collect();
    let mut app = list_of(&shells);
    ends(&mut app, 9, Ends::With(0));
    let top = highlighting(&mut app, 0);
    assert_eq!(top[2], "  8 running");
    assert_eq!(top[3], "", "nothing above: {top:#?}");
    assert_eq!(top[4], "  ❯ sleep 100   0s");
    assert_eq!(top[8], "    sleep 500   0s");
    assert_eq!(top[9], "  ↓ 3 more below");
    assert_eq!(top[10], "    Earlier in this session (1)");
    assert_eq!(top[11], "");
    assert_eq!(top[12], "    Started by you");
    assert!(top[14].starts_with("  ↑/↓ to navigate"), "{top:#?}");

    let middle = highlighting(&mut app, 4);
    assert_eq!(middle[3], "  ↑ 2 more above");
    assert_eq!(middle[6], "  ❯ sleep 500   0s", "centred: {middle:#?}");
    assert_eq!(middle[9], "  ↓ 1 more below");

    let end = highlighting(&mut app, 7);
    assert_eq!(end[3], "  ↑ 3 more above");
    assert_eq!(end[8], "  ❯ sleep 800   0s");
    assert_eq!(end[9], "", "nothing below: {end:#?}");

    // One further is the row under them, which leaves the window at its end.
    let under = highlighting(&mut app, 8);
    assert_eq!(under[3..8], end[3..8]);
    assert_eq!(under[8], "    sleep 800   0s");
    assert_eq!(under[10], "  ❯ Earlier in this session (1)");
    for page in [&middle, &end, &under] {
        assert_eq!(page.len(), top.len(), "scrolling never moves the hint");
    }
}

#[test]
fn a_long_page_of_finished_shells_windows_the_same_way() {
    let commands: Vec<String> = (1..=8).map(|i| format!("sleep {i}00")).collect();
    let shells: Vec<Shell<'_>> = commands.iter().map(|command| bare(command)).collect();
    let mut app = list_of(&shells);
    for n in 1..=8 {
        ends(&mut app, n, Ends::With(0));
    }
    let top = earlier(&mut app, 0);
    assert_eq!(top[2], "  8 shells finished");
    assert_eq!(top[4], "  ❯ sleep 800   0s   ✔ exit 0", "the newest");
    assert_eq!(top[9], "  ↓ 3 more below");
    let end = earlier(&mut app, 7);
    assert_eq!(end[3], "  ↑ 3 more above");
    assert_eq!(end[8], "  ❯ sleep 100   0s   ✔ exit 0");
    assert_eq!(end[9], "");
    assert_eq!(top.len(), end.len());
}

/// Check what a list page keeps as the terminal gets shorter: its `title` at
/// every height, the `highlighted` row from two up, the way out from three.
/// Each of `sheds` goes at the height beside it, one after another.
#[track_caller]
fn assert_sheds(app: &App, title: &str, highlighted: &str, sheds: &[(&str, usize)]) {
    let whole = texts(app, 74).len();
    assert_eq!(whole, sheds[0].1, "it goes first: {sheds:?}");
    let mut last = 0;
    for height in 1..=20_u16 {
        let rows = texts_at(app, 74, height);
        assert!(rows.len() <= usize::from(height), "{height}: {rows:#?}");
        assert!(rows.len() >= last, "more room never shows less: {rows:#?}");
        last = rows.len();
        assert!(
            rows.iter().any(|row| row.trim() == title),
            "{height} rows: the title stays: {rows:#?}"
        );
        assert_eq!(
            rows.iter()
                .any(|row| row.starts_with(&format!("  ❯ {highlighted}"))),
            height >= 2,
            "{height} rows: the highlighted row stays: {rows:#?}"
        );
        assert_eq!(
            rows.iter().any(|row| row.contains("Esc to close")),
            height >= 3,
            "{height} rows: the hint stays: {rows:#?}"
        );
        for (part, from) in sheds {
            assert_eq!(
                rows.iter().any(|row| row.contains(part)),
                usize::from(height) >= *from,
                "{part:?} at {height} rows: {rows:#?}"
            );
        }
        // Every reader builds the same page from the height it reserved.
        let reserved = u16::try_from(rows.len()).unwrap();
        assert_eq!(texts_at(app, 74, reserved), rows, "{height} rows");
    }
}

#[test]
fn a_short_terminal_sheds_the_lists_rows_and_never_flows() {
    // The `/worktree` page's ladder: the detail goes, then the count, then
    // rows of the window, down to the title. A list that ticks must not have
    // rows in scrollback to go stale. Before any of them goes the row that
    // counts no finished shell, the one that says the least.
    let running: Vec<Shell<'_>> = (0..8)
        .map(|_| ("npm run dev", Some("Start the dev server"), By::Main, 5))
        .collect();
    let mut app = list_of(&running);
    highlighting(&mut app, 4);
    assert_sheds(
        &app,
        "Background shells",
        "npm run dev",
        &[
            ("Earlier in this session (0)", 16),
            ("Start the dev server", 14),
        ],
    );
    // Once it counts some it is a stop like any other: the detail goes first.
    let mut shells = running.clone();
    shells.push(("cargo test", None, By::Main, 5));
    let mut app = list_of(&shells);
    ends(&mut app, 9, Ends::With(0));
    highlighting(&mut app, 4);
    let sheds = [
        ("Start the dev server", 16),
        ("Earlier in this session (1)", 14),
    ];
    assert_sheds(&app, "Background shells", "npm run dev", &sheds);
    highlighting(&mut app, 8);
    let sheds = [("Last: cargo test", 16)];
    assert_sheds(
        &app,
        "Background shells",
        "Earlier in this session (1)",
        &sheds,
    );
}

#[test]
fn a_short_terminal_sheds_the_finished_shells_page_the_same_way() {
    let shells: Vec<Shell<'_>> = (0..8)
        .map(|_| ("cargo test", Some("Run the tests"), By::Main, 5))
        .collect();
    let mut app = list_of(&shells);
    for n in 1..=8 {
        ends(&mut app, n, Ends::With(0));
    }
    earlier(&mut app, 4);
    assert_sheds(
        &app,
        "Earlier in this session",
        "cargo test",
        &[("Run the tests", 14), ("8 shells finished", 12)],
    );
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
    // The finished ones' row is somewhere to move to, once there are any.
    let mut one = list_of(&[bare("ping x.com"), bare("sleep 5")]);
    ends(&mut one, 2, Ends::With(0));
    let rows = highlighting(&mut one, 0);
    assert!(rows[rows.len() - 2].starts_with("  ↑/↓ to navigate · Enter"));
}

#[test]
fn the_finished_shells_hint_leads_back_and_offers_nothing_to_stop() {
    let mut app = list_of(&[bare("ping x.com"), bare("sleep 5")]);
    let hint = |app: &mut App, width: u16| {
        let rows = earlier_at(app, 0, width);
        rows[rows.len() - 2].clone()
    };
    // One of them: ↑/↓ have nowhere to go.
    ends(&mut app, 1, Ends::With(0));
    assert_eq!(
        hint(&mut app, 74),
        "  Enter to view · ← to go back · Esc to close"
    );
    ends(&mut app, 2, Ends::With(0));
    assert_eq!(
        hint(&mut app, 63),
        "  ↑/↓ to navigate · Enter to view · ← to go back · Esc to close"
    );
    // ← outlasts the keys any list takes.
    assert_eq!(
        hint(&mut app, 62),
        "  Enter to view · ← to go back · Esc to close"
    );
    assert_eq!(hint(&mut app, 44), "  ← to go back · Esc to close");
    assert_eq!(hint(&mut app, 28), "  Esc to close");
}

/// The empty page is the renderer's defensive fallback, not a page the app
/// walks to: a shell that ends leaves the finished ones' row behind
/// (`App::bg_exited`), and the footer indicator that opens the band needs one
/// to count. Only the public `open_background_view` can reach it — so that is
/// how it is driven here.
#[test]
fn the_empty_list_says_so_and_offers_only_the_way_out() {
    let app = list_of(&[]);
    assert_eq!(
        texts(&app, 60),
        [
            "─".repeat(60).as_str(),
            "  Background shells",
            "",
            "  No background shells",
            "",
            "  Esc to close",
            "─".repeat(60).as_str(),
        ]
    );
}

#[test]
fn details_of_a_vanished_shell_fall_back_to_the_list() {
    // A Details view pointing at an id that isn't listed renders the list
    // instead: the oldest finished shell leaves it as another ends.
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
fn a_finished_shells_page_opens_with_how_it_ended() {
    let mut app = details_of(
        ("cargo test --lib", Some("Run the unit tests"), By::Main, 90),
        "running 2 tests\ntest result: FAILED. 1 passed; 1 failed\n",
    );
    ends(&mut app, 1, Ends::With(101));
    let border = "─".repeat(70 - 2 - 9);
    assert_eq!(
        texts(&app, 74),
        [
            "─".repeat(74),
            "  Shell details".to_string(),
            "  ✘ Exit 101 after 1m 30s · 3:58 PM · started by the main agent".to_string(),
            String::new(),
            "  cargo test --lib".to_string(),
            "  Run the unit tests".to_string(),
            String::new(),
            format!("  ╭─ Output {border}╮"),
            format!("  │ {:<66} │", "running 2 tests"),
            format!("  │ {:<66} │", "test result: FAILED. 1 passed; 1 failed"),
            format!("  ╰{}╯", "─".repeat(68)),
            String::new(),
            // Nothing left to stop.
            "  ← to go back · Esc to close".to_string(),
            "─".repeat(74),
        ]
    );
    assert_eq!(background_view_height(&app, 74, 40), Some(14));
}

#[test]
fn every_way_a_shell_ends_has_its_word_and_its_mark() {
    use crate::ui::theme::model_meta_color;
    for (how, state, ok) in [
        (Ends::With(0), "✔ Exit 0 after 49s", true),
        (Ends::With(2), "✘ Exit 2 after 49s", false),
        (Ends::Stopped, "✘ Stopped after 49s", false),
        (Ends::Killed, "✘ Terminated after 49s", false),
    ] {
        let mut app = details_of(("ping x.com", None, By::You, 49), "PONG\n");
        ends(&mut app, 1, how);
        let lines = background_view_lines(&app, 74, TALL);
        assert_eq!(
            plain(&lines[2]),
            format!("  {state} · 3:58 PM · started by you")
        );
        let color = if ok {
            tool_ok_color()
        } else {
            tool_fail_color()
        };
        let mark = &state[..'✔'.len_utf8()];
        assert_eq!(span_with(&lines[2], mark).style.fg, Some(color));
        let words = span_with(&lines[2], "after 49s");
        assert_eq!(words.style.fg, Some(model_meta_color()));
    }
    // With no clock, how long it ran is still known.
    let mut app = details_of(("ping x.com", None, By::You, 49), "PONG\n");
    app.bg_exited("bash_1", Some(0), false);
    assert_eq!(texts(&app, 74)[2], "  ✔ Exit 0 after 49s · started by you");
}

#[test]
fn a_narrow_page_hangs_how_a_shell_ended_beside_its_mark() {
    let by = By::Agent("general-purpose");
    let mut app = details_of(("cargo test", None, by, 90), "ok\n");
    ends(&mut app, 1, Ends::With(101));
    let state = |width: u16| -> Vec<String> {
        let rows = texts(&app, width);
        let end = rows.iter().skip(1).position(String::is_empty).unwrap();
        rows[2..=end].to_vec()
    };
    assert_eq!(
        state(74),
        ["  ✘ Exit 101 after 1m 30s · 3:58 PM · started by the general-purpose agent"]
    );
    assert_eq!(
        state(73),
        [
            "  ✘ Exit 101 after 1m 30s · 3:58 PM",
            "    Started by the general-purpose agent",
        ]
    );
    assert_eq!(
        state(28),
        [
            "  ✘ Exit 101 after 1m 30s ·",
            "    3:58 PM",
            "    Started by the",
            "    general-purpose agent",
        ]
    );
}

#[test]
fn a_page_settles_in_place_as_its_shell_ends() {
    // The end is what the page was opened to see: the state row turns, the
    // hint loses `x`, and nothing between them moves.
    let output: String = (1..=14).map(|i| format!("line {i}\n")).collect();
    let mut app = details_of(("cargo test", Some("Run the tests"), By::Main, 90), &output);
    let running = texts(&app, 74);
    ends(&mut app, 1, Ends::With(0));
    let ended = texts(&app, 74);
    assert_eq!(ended.len(), running.len());
    assert_eq!(
        ended[3..ended.len() - 2],
        running[3..running.len() - 2],
        "the command, the description and the box with its last 10 lines"
    );
    assert_ne!(ended[2], running[2]);
}

#[test]
fn a_shell_that_ended_without_a_word_printed_nothing() {
    let mut app = details_of(bare("true"), "");
    ends(&mut app, 1, Ends::With(0));
    assert_eq!(boxed(&texts(&app, 74)), ["No output"], "there is no `yet`");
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

// ===== every page =====

#[test]
fn every_page_hugs_its_frame() {
    // The title straight under the opening rule, the key hints straight
    // over the closing one, on every state of each page.
    let shells = [
        (
            "npm run dev",
            Some("Start the dev server"),
            By::Agent("explore"),
            5,
        ),
        bare("ping x.com"),
    ];
    let (one, both) = (
        [(2, Ends::With(1))],
        [(2, Ends::With(1)), (1, Ends::Stopped)],
    );
    let list = |selected| BackgroundView::List { selected };
    let mut finished = details_of(shells[0], "ready\n");
    ends(&mut finished, 1, Ends::Stopped);
    for (what, app) in [
        ("the list", list_of(&shells)),
        ("a quiet row", showing(&shells, &[], list(1))),
        ("the empty list", list_of(&[])),
        (
            "a list with a finished shell",
            showing(&shells, &one, list(0)),
        ),
        (
            "a list on the finished ones' row",
            showing(&shells, &one, list(1)),
        ),
        (
            "a list with nothing running",
            showing(&shells, &both, list(0)),
        ),
        (
            "the finished shells' page",
            showing(&shells, &both, BackgroundView::Earlier { selected: 1 }),
        ),
        ("a finished shell's details", finished),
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
    let crashed = [(1, Ends::With(-1_073_741_819))];
    let list = |selected| BackgroundView::List { selected };
    let mut finished = details_of(shells[0], &long);
    ends(&mut finished, 1, crashed[0].1);
    let pages = [
        list_of(&shells),
        showing(&shells, &[], list(1)),
        finished,
        showing(&shells, &crashed, list(0)),
        showing(&shells, &crashed, list(1)),
        showing(&shells, &crashed, BackgroundView::Earlier { selected: 0 }),
        a_working_session(),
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
fn every_page_title_wears_the_menus_title_dress() {
    // The band is a walk like `/hooks` and `/mcp`, whose every level
    // headlines in the pages' one title dress — the row that answers "where
    // am I?".
    let mut app = a_working_session();
    for (view, title) in [
        (BackgroundView::List { selected: 0 }, "Background shells"),
        (
            BackgroundView::Earlier { selected: 0 },
            "Earlier in this session",
        ),
        (
            BackgroundView::Details {
                id: "bash_1".to_string(),
            },
            "Shell details",
        ),
    ] {
        app.background_view = Some(view);
        let lines = background_view_lines(&app, 60, TALL);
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
    let seat = |app: &App| {
        let height = background_view_height(app, 74, 40).unwrap();
        let (x, y) = cursor_position(Rect::new(0, 0, 74, height), app);
        (x, height - y)
    };
    let mut app = list_of(&[bare("ping x.com"), bare("sleep 5"), bare("true")]);
    ends(&mut app, 3, Ends::With(0));
    highlighting(&mut app, 1);
    assert_eq!(seat(&app), (2, 8), "the second shell, over the row below");
    highlighting(&mut app, 2);
    assert_eq!(seat(&app), (2, 6), "the finished ones' row");
    earlier(&mut app, 0);
    assert_eq!(seat(&app), (2, 6), "a finished shell");
    // The details page highlights nothing: the seat is just past its hint.
    let app = details_of(bare("ping x.com"), "PONG\n");
    let hint = u16::try_from(cols("  x to stop · ← to go back · Esc to close")).unwrap();
    assert_eq!(seat(&app), (hint, 2));
}

// ===== a server's tasks (docs/extensions/mcp-tasks.md) =====

/// A task an MCP server runs joins the band, `runtime` seconds old.
fn add_task(app: &mut App, id: &str, call: &str, runtime: u64) {
    app.mcp_task_started(id, call, None);
    app.set_background_runtime(id, Duration::from_secs(runtime));
}

/// Task `id` ends, at [`ENDED_AT`].
fn task_ends(app: &mut App, id: &str, how: McpTaskOutcome, text: &str) {
    app.set_unix_clock(|| ENDED_AT);
    let end = McpTaskEnd {
        how,
        text: text.to_string(),
        image: false,
        answers: None,
    };
    app.mcp_task_ended(id, &end);
}

/// The manager open on the details page of one task whose server has said
/// `news`.
fn details_of_task(news: &[&str]) -> App {
    let mut app = list_of(&[]);
    add_task(&mut app, "m1", "docs - render", 125);
    for message in news {
        app.mcp_task_news("m1", message);
    }
    app.background_view = Some(BackgroundView::Details {
        id: "m1".to_string(),
    });
    app
}

#[test]
fn a_servers_task_is_a_row_beside_the_shells() {
    let mut app = list_of(&[("npm run dev", Some("Start the dev server"), By::Main, 724)]);
    add_task(&mut app, "m1", "docs - render", 65);
    assert_eq!(
        highlighting(&mut app, 1),
        [
            "─".repeat(74).as_str(),
            "  Shells and MCP tasks",
            "  2 running",
            "",
            "    npm run dev     12m 4s",
            "  ❯ docs - render   1m 5s",
            "",
            "    Earlier in this session (0)",
            "",
            "    MCP task · started by the main agent",
            "",
            "  ↑/↓ to navigate · Enter to view · x to stop · Esc to close",
            "─".repeat(74).as_str(),
        ]
    );
}

/// The model's call of `docs`' `render` with `arguments`, which its server
/// keeps as task `id`.
fn add_called_task(app: &mut App, id: &str, arguments: &str, runtime: u64) {
    app.start_tool("docs - render (MCP)", arguments, Some(arguments));
    app.background_tool(&format!(
        "It goes on in the background: {id}. You are notified."
    ));
    add_task(app, id, "docs - render", runtime);
}

#[test]
fn two_tasks_of_one_tool_are_told_apart_by_what_they_were_given() {
    let mut app = list_of(&[]);
    add_called_task(&mut app, "m1a2b3c4d", r#"{"scene":"intro"}"#, 125);
    add_called_task(&mut app, "m5e6f7g8h", r#"{"scene":"outro","size":4}"#, 65);
    let under = |app: &mut App, row: usize| highlighting(app, row)[9].clone();
    assert_eq!(
        under(&mut app, 0),
        r#"    MCP task · scene: "intro" · started by the main agent"#
    );
    assert_eq!(
        under(&mut app, 1),
        r#"    MCP task · scene: "outro", size: 4 · started by the main agent"#
    );
    // Its page has it under the call, as a command's has its description.
    app.background_view = Some(BackgroundView::Details {
        id: "m5e6f7g8h".to_string(),
    });
    assert_eq!(
        texts(&app, 74)[4..7],
        [
            "  docs - render".to_string(),
            r#"  scene: "outro", size: 4"#.to_string(),
            String::new(),
        ]
    );
    // Over, it is told from the others in the same way.
    task_ends(&mut app, "m1a2b3c4d", McpTaskOutcome::Done, "Rendered.");
    app.background_view = Some(BackgroundView::Earlier { selected: 0 });
    assert_eq!(
        texts(&app, 74)[6],
        r#"    MCP task · scene: "intro" · finished 3:58 PM"#
    );
}

#[test]
fn a_task_given_a_lot_shows_the_start_of_it_under_the_list() {
    // The rows under the list come and go with the highlight: a whole brief
    // among them would push the page up and down.
    let mut app = list_of(&[]);
    let brief = "a slow pan over the harbour at dawn ".repeat(20);
    let arguments = serde_json::json!({ "brief": brief }).to_string();
    add_called_task(&mut app, "m1a2b3c4d", &arguments, 5);
    let rows = highlighting(&mut app, 0);
    let under = rows[8..rows.len() - 3].join(" ");
    assert!(
        under.starts_with(r#"    MCP task · brief: "a slow pan over"#),
        "{under}"
    );
    assert!(under.contains('…'), "{under}");
    assert!(under.ends_with("started by the main agent"), "{under}");
    assert_eq!(rows.len(), 13, "two rows of it: {rows:#?}");
    // Its page has all of it.
    app.background_view = Some(BackgroundView::Details {
        id: "m1a2b3c4d".to_string(),
    });
    let page = texts(&app, 74).join(" ");
    assert_eq!(page.matches("harbour").count(), 20, "{page}");
}

#[test]
fn the_lists_title_names_what_they_hold() {
    // Whatever has ended counts too, so the title doesn't change as the last
    // of a kind goes under the row that leads to it.
    let title = |app: &mut App| highlighting(app, 0)[1].clone();
    let mut app = list_of(&[]);
    add_task(&mut app, "m1", "docs - render", 0);
    assert_eq!(title(&mut app), "  MCP tasks");
    task_ends(&mut app, "m1", McpTaskOutcome::Done, "Done.");
    assert_eq!(title(&mut app), "  MCP tasks");
    app.bg_started("bash_1", "npm run dev", None, true, None);
    assert_eq!(title(&mut app), "  Shells and MCP tasks");
    let mut shells = list_of(&[bare("ping x.com")]);
    assert_eq!(title(&mut shells), "  Background shells");
}

#[test]
fn a_task_that_is_over_says_how_it_ended() {
    let mut app = list_of(&[("cargo test", None, By::Main, 90)]);
    for id in ["m1", "m2", "m3", "m4"] {
        add_task(&mut app, id, &format!("docs - {id}"), 12);
    }
    ends(&mut app, 1, Ends::With(0));
    task_ends(&mut app, "m1", McpTaskOutcome::Done, "Rendered.");
    task_ends(&mut app, "m2", McpTaskOutcome::Failed, "No such page.");
    task_ends(&mut app, "m3", McpTaskOutcome::Stopped, "Stopped.");
    task_ends(&mut app, "m4", McpTaskOutcome::Unknown, "Gone.");
    let rows = earlier(&mut app, 0);
    assert_eq!(
        rows[2..=10],
        [
            "  1 shell and 4 MCP tasks finished",
            "",
            "  ❯ docs - m4    12s      ✘ outcome unknown",
            "    docs - m3    12s      ✘ stopped",
            "    docs - m2    12s      ✘ failed",
            "    docs - m1    12s      ✔ completed",
            "    cargo test   1m 30s   ✔ exit 0",
            "",
            "    MCP task · finished 3:58 PM",
        ]
    );
    // The row that leads there says how the last of them did.
    let row = highlighting(&mut app, 0);
    assert_eq!(row[6], "    Last: docs - m4 · outcome unknown · 3:58 PM");
}

#[test]
fn a_page_of_finished_tasks_counts_them_by_what_they_are() {
    let mut app = list_of(&[]);
    for id in ["m1", "m2"] {
        add_task(&mut app, id, "docs - render", 0);
    }
    task_ends(&mut app, "m1", McpTaskOutcome::Done, "Done.");
    assert_eq!(earlier(&mut app, 0)[2], "  1 MCP task finished");
    task_ends(&mut app, "m2", McpTaskOutcome::Done, "Done.");
    assert_eq!(earlier(&mut app, 0)[2], "  2 MCP tasks finished");
}

#[test]
fn a_tasks_page_shows_what_its_server_says_of_it() {
    let app = details_of_task(&["Queued", "Rendering page 3 of 12"]);
    let border = "─".repeat(70 - 2 - 9);
    assert_eq!(
        texts(&app, 74),
        [
            "─".repeat(74),
            "  MCP task details".to_string(),
            "  Running for 2m 5s · started by the main agent".to_string(),
            String::new(),
            "  docs - render".to_string(),
            String::new(),
            format!("  ╭─ Output {border}╮"),
            format!("  │ {:<66} │", "Queued"),
            format!("  │ {:<66} │", "Rendering page 3 of 12"),
            format!("  ╰{}╯", "─".repeat(68)),
            String::new(),
            "  x to stop · ← to go back · Esc to close".to_string(),
            "─".repeat(74),
        ]
    );
    assert_eq!(
        boxed(&texts(&details_of_task(&[]), 74)),
        ["No output yet"],
        "a server need say nothing"
    );
}

#[test]
fn a_finished_tasks_page_shows_what_it_came_to() {
    for (how, state) in [
        (McpTaskOutcome::Done, "✔ Completed after 2m 5s"),
        (McpTaskOutcome::Failed, "✘ Failed after 2m 5s"),
        (McpTaskOutcome::Stopped, "✘ Stopped after 2m 5s"),
        (McpTaskOutcome::Unknown, "✘ Outcome unknown after 2m 5s"),
    ] {
        let mut app = details_of_task(&["Queued"]);
        task_ends(&mut app, "m1", how, "See out.pdf.");
        let rows = texts(&app, 74);
        assert_eq!(
            rows[2],
            format!("  {state} · 3:58 PM · started by the main agent")
        );
        assert_eq!(boxed(&rows), ["Queued", "See out.pdf."]);
        assert_eq!(rows[rows.len() - 2], "  ← to go back · Esc to close");
    }
}

#[test]
fn every_page_with_a_servers_task_hugs_its_frame_and_fits() {
    let mut running = list_of(&[bare("npm run dev")]);
    add_task(&mut running, "m1", &"docs - render ".repeat(12), 65);
    let mut earlier = list_of(&[bare("npm run dev")]);
    add_task(&mut earlier, "m1", "docs - render", 65);
    task_ends(&mut earlier, "m1", McpTaskOutcome::Unknown, "Gone.");
    earlier.background_view = Some(BackgroundView::Earlier { selected: 0 });
    let mut over = details_of_task(&["Queued"]);
    task_ends(&mut over, "m1", McpTaskOutcome::Unknown, &"why ".repeat(90));
    for (what, app) in [
        ("the list", running),
        ("the finished ones' page", earlier),
        ("a task's details", details_of_task(&["Queued"])),
        ("a finished task's details", over),
    ] {
        for width in [24, 60, 100] {
            for height in [6, 14, TALL] {
                let lines = background_view_lines(&app, width, height);
                assert_frame_hugs_content(what, &lines);
                for line in &lines {
                    assert!(
                        line.width() <= usize::from(width),
                        "{what}, {width} columns: {:?}",
                        plain(line)
                    );
                }
            }
        }
    }
}

#[test]
fn a_tasks_notice_wears_its_outcomes_colour() {
    for (how, headline, color) in [
        (
            McpTaskOutcome::Done,
            "● MCP task \"docs - render\" completed",
            tool_ok_color(),
        ),
        (
            McpTaskOutcome::Failed,
            "● MCP task \"docs - render\" failed",
            tool_fail_color(),
        ),
        (
            McpTaskOutcome::Unknown,
            "● MCP task \"docs - render\" has an unknown outcome",
            tool_fail_color(),
        ),
    ] {
        let mut app = details_of_task(&[]);
        let end = McpTaskEnd {
            how,
            text: "Text the model reads.".to_string(),
            image: false,
            answers: None,
        };
        let completion = app.mcp_task_ended("m1", &end).expect("it was listed");
        let lines = background_notice_lines(&app.record_background_notice(&completion), 80);
        assert_eq!(lines.len(), 1, "what it returned is the model's to report");
        assert_eq!(plain(&lines[0]), headline);
        assert_eq!(lines[0].spans[0].style.fg, Some(color));
    }
}

#[test]
fn a_tasks_notice_says_what_the_user_answered_on_the_way() {
    // The call was over when its server asked, so there is no cell to hang it
    // under but the word of the end (docs/extensions/mcp-elicitation.md).
    let mut app = details_of_task(&[]);
    let end = McpTaskEnd {
        how: McpTaskOutcome::Done,
        text: "Deployed.".to_string(),
        image: false,
        answers: Some("User accepted “Deploy it to production?”".to_string()),
    };
    let completion = app.mcp_task_ended("m1", &end).expect("it was listed");
    let notice = app.record_background_notice(&completion);
    let lines = background_notice_lines(&notice, 80);
    let rows: Vec<String> = lines.iter().map(plain).collect();
    assert_eq!(
        rows,
        [
            "● MCP task \"docs - render\" completed",
            "  ⎿  User accepted “Deploy it to production?”"
        ]
    );
    assert_eq!(lines[1].spans[0].style.fg, Some(tool_dim_color()));
    // It wraps under its corner.
    let rows: Vec<String> = background_notice_lines(&notice, 40)
        .iter()
        .map(plain)
        .collect();
    assert_eq!(
        rows[1..],
        ["  ⎿  User accepted “Deploy it to", "     production?”"]
    );
}
