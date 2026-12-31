//! The recap's cell and its live row (`docs/slash-commands/recap.md`).

use super::*;
use crate::app::RecapOutcome;
use crate::recap::Recap;
use crate::ui::live::preview_lines;
use crate::ui::recap_cell::recap_cell;
use crate::ui::theme::{TOOL_PULSE_PERIOD, system_color, tool_dim_color, tool_name_color};
use crate::ui::wrap::cols;
use std::time::Duration;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn recap(summary: &str, next_action: Option<&str>) -> Recap {
    Recap {
        summary: summary.to_string(),
        next_action: next_action.map(str::to_string),
        timestamp: "11:14 PM".to_string(),
        secs: 4,
    }
}

fn rows(recap: &Recap, width: u16) -> Vec<String> {
    recap_lines(recap, width).iter().map(plain).collect()
}

#[test]
fn a_recap_hangs_where_the_work_stands_under_its_heading() {
    let whole = recap(
        "The parser is finished and its tests pass.",
        Some("Run the whole suite."),
    );
    assert_eq!(
        rows(&whole, 60),
        [
            "● Recap · 4s",
            "  ⎿  The parser is finished and its tests pass.",
            "     Next: Run the whole suite.",
        ]
    );
    let settled = recap("The parser is finished.", None);
    assert_eq!(
        rows(&settled, 60),
        ["● Recap · 4s", "  ⎿  The parser is finished."],
        "nothing to do next, nothing said about it"
    );
}

#[test]
fn a_long_recap_wraps_under_its_own_text() {
    let long = recap(
        "The parser is finished and its tests pass, but nothing calls it yet.",
        Some("Wire it into the loader."),
    );
    assert_eq!(
        rows(&long, 32),
        [
            "● Recap · 4s",
            "  ⎿  The parser is finished and",
            "     its tests pass, but nothing",
            "     calls it yet.",
            "     Next: Wire it into the",
            "     loader.",
        ]
    );
}

#[test]
fn a_recap_says_how_long_it_took_as_every_other_duration_is_written() {
    let heading = |secs: u64, width: u16| {
        let mut timed = recap("The parser is finished.", None);
        timed.secs = secs;
        rows(&timed, width)[0].clone()
    };
    assert_eq!(heading(90, 60), "● Recap · 1m 30s");
    // A second not yet over, or a session file from before it was kept, has
    // no time to tell.
    assert_eq!(heading(0, 60), "● Recap");
    // Whole, or not at all.
    assert_eq!(heading(4, 12), "● Recap · 4s");
    assert_eq!(heading(4, 11), "● Recap");
}

#[test]
fn a_recap_never_outgrows_its_width() {
    let wide = recap(
        "パーサーは完成し、テストはすべて通りました。",
        Some("ローダーに接続する。"),
    );
    for width in 1..40 {
        for line in rows(&wide, width) {
            // Under the gutter's own width there is no room left to keep to.
            let room = usize::from(width).max(7);
            assert!(cols(&line) <= room, "{width}: {line:?}");
        }
    }
}

/// A row's text beside its gutter, with how each run of it is set.
fn body(line: &Line<'static>) -> Vec<(String, Style)> {
    line.spans[1..]
        .iter()
        .map(|span| (span.content.to_string(), span.style))
        .collect()
}

/// How a recap's words are set, then how its `Next:` is.
fn dress() -> (Style, Style) {
    let words = Style::new()
        .fg(tool_dim_color())
        .add_modifier(Modifier::ITALIC);
    let label = words.fg(system_color()).add_modifier(Modifier::BOLD);
    (words, label)
}

#[test]
fn a_recap_is_dim_and_italic_and_only_its_next_label_stands_out() {
    let whole = recap("Finished, all of it.", Some("Ship it before the weekend."));
    let lines = recap_lines(&whole, 28);
    assert_eq!(lines[0].spans[0].style.fg, Some(system_color()));
    assert_eq!(lines[0].spans[1].content, "Recap");
    let heading = lines[0].spans[1].style;
    assert!(heading.add_modifier.contains(Modifier::BOLD));
    // How long it took is a fact beside the name, as it is on a thought.
    let took = &lines[0].spans[2];
    assert_eq!(took.content, " · 4s");
    assert_eq!(took.style, Style::new().fg(tool_dim_color()));
    assert_eq!(lines[1].spans[0].style.fg, Some(tool_dim_color()));
    let (words, label) = dress();
    assert_eq!(
        lines[1..].iter().map(body).collect::<Vec<_>>(),
        [
            vec![("Finished, all of it.".to_string(), words)],
            vec![
                ("Next:".to_string(), label),
                (" Ship it before".to_string(), words),
            ],
            vec![("the weekend.".to_string(), words)],
        ]
    );
}

#[test]
fn a_next_label_keeps_its_dress_at_any_width() {
    // A terminal too narrow for the word breaks it over two rows or more.
    let whole = recap("Next: is a word it may use.", Some("Next in line: ship."));
    let (words, label) = dress();
    for width in 1..=60 {
        let (lines, header) = recap_cell(&whole, width);
        let runs: Vec<_> = lines[header..].iter().flat_map(body).collect();
        assert!(runs.iter().all(|(text, _)| !text.is_empty()), "{width}");
        let set_in = |dress: Style| -> String {
            let runs = runs.iter().filter(|(_, style)| *style == dress);
            let text: String = runs.map(|(text, _)| text.as_str()).collect();
            text.split_whitespace().collect()
        };
        assert_eq!(set_in(label), "Next:", "{width}");
        let rest = "Next:isaworditmayuse.Nextinline:ship.";
        assert_eq!(set_in(words), rest, "{width}");
    }
}

#[test]
fn a_rebuild_and_the_transcript_draw_the_committed_cell() {
    let written = recap("The parser is finished.", Some("Run the whole suite."));
    let mut app = App::new();
    app.record_user_message("go");
    app.history.push(HistoryItem::Recap(written.clone()));
    let mut cell = rows(&written, 40);
    let inline: Vec<String> = conversation_lines(&app.history, 40, &PathDisplay::VERBATIM, false)
        .iter()
        .map(plain)
        .collect();
    // The cell, then the one blank row every cell ends on.
    cell.push(String::new());
    assert_eq!(inline[2..], cell[..]);
    let page = transcript_page(&app, 40);
    let entry = page.entries.last().expect("the recap is a stop");
    assert_eq!(entry.body, entry.start + 1, "its heading pins above it");
    let shown: Vec<String> = page.lines[entry.start..].iter().map(plain).collect();
    assert_eq!(shown[..3], cell[..3]);
}

// --- one being written ---

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// `/recap` run over a conversation with something to tell.
pub(super) fn recapping() -> App {
    let mut app = App::new();
    app.record_user_message("fix CI");
    for c in "/recap".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    assert!(app.recapping());
    app
}

fn strip(app: &App, width: u16) -> Vec<Line<'static>> {
    preview_lines(app, width, None, preview_rows(app, width))
}

#[test]
fn a_recap_being_written_has_a_row_in_the_strip() {
    let mut app = recapping();
    let lines = strip(&app, 60);
    assert_eq!(
        lines.iter().map(plain).collect::<Vec<_>>(),
        ["● Recapping… (0s)"]
    );
    let label = &lines[0].spans[1];
    assert_eq!(label.style.fg, Some(tool_name_color()));
    assert!(label.style.add_modifier.contains(Modifier::BOLD));
    let clock = &lines[0].spans[2];
    assert_eq!(clock.style, Style::new().fg(tool_dim_color()));
    // It is at work, so its bullet blinks like a running call's.
    let bullet = |app: &App| strip(app, 60)[0].spans[0].clone();
    let lit = bullet(&app);
    app.set_pulse(TOOL_PULSE_PERIOD / 2);
    assert_ne!(bullet(&app), lit);
    // Let go, it is gone, and so is the room it took.
    press(&mut app, KeyCode::Esc);
    assert!(strip(&app, 60).is_empty());
    assert_eq!(preview_rows(&app, 60), 0);
}

#[test]
fn the_row_counts_up_to_what_the_cell_then_says() {
    let mut app = recapping();
    let row = |app: &App| plain(&strip(app, 60)[0]);
    app.set_recap_elapsed(Duration::from_millis(1_200));
    assert_eq!(row(&app), "● Recapping… (1s)");
    app.set_recap_elapsed(Duration::from_millis(64_900));
    assert_eq!(row(&app), "● Recapping… (1m 4s)");
    let answer = crate::recap::RecapAnswer {
        round: 1,
        recap: Ok(recap("CI is fixed.", None)),
        usage: None,
    };
    let RecapOutcome::Landed(_, landed) = app.apply_recap(answer) else {
        panic!("it landed");
    };
    assert_eq!(rows(&landed, 60)[0], "● Recap · 1m 4s");
}

#[test]
fn a_narrow_row_gives_up_its_clock_before_it_is_cut() {
    let app = recapping();
    for width in 1..=60 {
        let lines = strip(&app, width);
        assert_eq!(lines.len(), 1);
        let row = plain(&lines[0]);
        assert!(cols(&row) <= usize::from(width.max(3)), "{width}: {row}");
    }
    assert_eq!(plain(&strip(&app, 17)[0]), "● Recapping… (0s)");
    assert_eq!(plain(&strip(&app, 16)[0]), "● Recapping…");
    assert_eq!(plain(&strip(&app, 12)[0]), "● Recapping…");
    assert_eq!(plain(&strip(&app, 8)[0]), "● Recap…");
}

#[test]
fn a_recap_row_never_flows_into_a_short_terminals_scrollback() {
    let app = recapping();
    for height in 1..=24 {
        let flow = crate::ui::view_flow(&app, 60, height, usize::MAX);
        let flowed = flow.map(|flow| flow.lines).unwrap_or_default();
        assert!(
            flowed.iter().all(|line| !plain(line).contains("Recapping")),
            "{height}"
        );
    }
}

#[test]
fn an_agents_session_view_keeps_its_own_strip() {
    let mut app = recapping();
    app.start_agent_group(true, &[spec("a1", "Audit", true)]);
    app.open_agent_view("a1");
    assert!(
        strip(&app, 60)
            .iter()
            .all(|line| !plain(line).contains("Recapping"))
    );
}

#[test]
fn the_shortcuts_say_esc_interrupts_a_recap() {
    // The strip's row is only its name and its clock, so the band is where
    // the key that stops it is told.
    let mut app = recapping();
    app.shortcuts_open = true;
    let shown = |app: &App| {
        let mut buf = buffer(100, 30);
        render_live(buf.area, &mut buf, app);
        (0..30).map(|y| row(&buf, y, 100)).collect::<String>()
    };
    assert_eq!(shown(&app).matches("esc to interrupt").count(), 1);
    app.drop_recap();
    assert!(!shown(&app).contains("esc to interrupt"));
}
