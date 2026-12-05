//! The ← agents overview page (`docs/agents/agents-overview.md`).

use super::*;
use crate::ui::agents_overview_view::agents_overview_lines;
use crate::ui::theme::{
    AGENTS_OVERVIEW_MAX_SESSIONS, menu_selected_color, shortcuts_key_color, tool_dim_color,
    tool_ok_color, tool_output_color,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Two background agents under the lead's live turn — `a1` running a call,
/// `a2` not started yet — with the overview open on `main`.
fn overview_app() -> App {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(
        true,
        &[
            spec("a1", "Fetch Warsaw", true),
            spec("a2", "Fetch Manila", true),
        ],
    );
    app.apply_agent_event(
        "a1",
        &crate::stream::StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "curl wttr.in/Warsaw".into(),
            detail: Some("Fetching Warsaw weather".into()),
            arguments: None,
        },
    );
    app.set_agent_runtime("a1", Duration::from_secs(12));
    app.set_agent_runtime("a2", Duration::from_secs(3));
    app.open_agents_overview();
    app
}

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn texts(lines: &[Line]) -> Vec<String> {
    lines
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

/// The span of `line` whose text contains `needle`.
fn span_with<'a>(line: &'a Line, needle: &str) -> &'a Span<'a> {
    line.spans
        .iter()
        .find(|span| span.content.contains(needle))
        .unwrap_or_else(|| panic!("no span with {needle:?} in {:?}", plain(line)))
}

#[test]
fn the_page_lists_main_then_each_agent_over_what_it_is_doing() {
    let app = overview_app();
    let rule = "─".repeat(80);
    assert_eq!(
        texts(&agents_overview_lines(&app, 80, 40)),
        vec![
            rule.as_str(),
            "  Agents",
            "  2 agents · 2 running",
            "",
            "  ❯ ● main",
            "      ⎿  Working…",
            "    ◯ general-purpose  Fetch Warsaw 12s",
            "      ⎿  Bash: Fetching Warsaw weather",
            "    ◯ general-purpose  Fetch Manila 3s",
            "      ⎿  Initializing…",
            "",
            "  ↑/↓ to select · Enter to view · Esc to close",
            rule.as_str(),
        ]
    );
}

#[test]
fn the_lead_reads_idle_once_its_turn_is_over() {
    let mut app = overview_app();
    app.finish_stream();
    app.end_turn(1);
    let rows = texts(&agents_overview_lines(&app, 80, 40));
    assert_eq!(rows[5], "      ⎿  Idle");
}

#[test]
fn the_page_hugs_its_frame_and_its_title_wears_the_dress() {
    let app = overview_app();
    let lines = agents_overview_lines(&app, 60, 40);
    assert_frame_hugs_content("the agents overview", &lines);
    assert!(
        wears_the_title_dress(&lines[1]),
        "Agents headlines like every other page"
    );
}

#[test]
fn the_marker_rides_the_highlight_and_the_filled_bullet_the_session_in_view() {
    // The footer roster's two marks, kept apart the same way: `❯` is where
    // the highlight is, the filled `●` (bright, bold) is what is on screen.
    let mut app = overview_app();
    press(&mut app, KeyCode::Down);
    let lines = agents_overview_lines(&app, 80, 40);
    let rows = texts(&lines);
    assert_eq!(rows[4], "    ● main", "main is on screen, not highlighted");
    assert_eq!(rows[6], "  ❯ ◯ general-purpose  Fetch Warsaw 12s");
    assert_eq!(
        span_with(&lines[6], "Fetch Warsaw").style.fg,
        Some(menu_selected_color()),
        "the highlighted row wears the accent"
    );
    let main = span_with(&lines[4], "main").style;
    assert_eq!(main.fg, Some(tool_output_color()));
    assert!(main.add_modifier.contains(Modifier::BOLD));
    assert_eq!(
        span_with(&lines[8], "Fetch Manila").style.fg,
        Some(tool_dim_color()),
        "the rest are dim"
    );
    // Inside an agent's view the page opens on that agent, and the filled
    // bullet moves to it with the highlight.
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Left);
    let rows = texts(&agents_overview_lines(&app, 80, 40));
    assert_eq!(rows[4], "    ◯ main");
    assert_eq!(rows[6], "  ❯ ● general-purpose  Fetch Warsaw 12s");
}

#[test]
fn the_hint_offers_x_by_what_it_does_on_the_highlighted_row() {
    let mut app = overview_app();
    app.apply_agent_event("a2", &crate::stream::StreamEvent::Chunk("31°C".into()));
    app.apply_agent_event("a2", &crate::stream::StreamEvent::StreamDone);
    let hint = |app: &App| texts(&agents_overview_lines(app, 80, 40))[11].clone();
    assert_eq!(hint(&app), "  ↑/↓ to select · Enter to view · Esc to close");
    press(&mut app, KeyCode::Down);
    assert_eq!(
        hint(&app),
        "  ↑/↓ to select · Enter to view · x to stop · Esc to close"
    );
    press(&mut app, KeyCode::Down);
    assert_eq!(
        hint(&app),
        "  ↑/↓ to select · Enter to view · x to clear · Esc to close",
        "a settled agent's x takes its row off the roster"
    );
}

#[test]
fn a_finished_agent_reads_done_under_a_green_bullet() {
    let mut app = overview_app();
    app.apply_agent_event("a2", &crate::stream::StreamEvent::Chunk("31°C".into()));
    app.apply_agent_event("a2", &crate::stream::StreamEvent::StreamDone);
    let lines = agents_overview_lines(&app, 80, 40);
    let rows = texts(&lines);
    assert_eq!(rows[9], "      ⎿  Done");
    assert_eq!(span_with(&lines[8], "◯").style.fg, Some(tool_ok_color()));
    assert_eq!(rows[2], "  2 agents · 1 running");
}

#[test]
fn a_long_roster_windows_round_the_highlight_to_fit_the_terminal() {
    let mut app = App::new();
    app.begin_stream();
    let specs: Vec<_> = (1..=12)
        .map(|i| spec(&format!("a{i}"), &format!("Task {i}"), true))
        .collect();
    app.start_agent_group(true, &specs);
    app.open_agents_overview();
    let sessions_shown = |rows: &[String]| rows.iter().filter(|row| row.contains('⎿')).count();
    // A tall terminal shows a capped window, the highlight in it.
    let tall = texts(&agents_overview_lines(&app, 80, 80));
    assert_eq!(sessions_shown(&tall), AGENTS_OVERVIEW_MAX_SESSIONS);
    assert!(tall.iter().any(|row| row == "  ❯ ● main"), "{tall:?}");
    // A short one sheds sessions until the page fits.
    let short = texts(&agents_overview_lines(&app, 80, 15));
    assert!(short.len() <= 15, "{short:?}");
    assert_eq!(sessions_shown(&short), 4);
    // The window follows the highlight down the roster.
    for _ in 0..12 {
        press(&mut app, KeyCode::Down);
    }
    let rows = texts(&agents_overview_lines(&app, 80, 15));
    assert!(
        rows.iter()
            .any(|row| row.starts_with("  ❯ ◯ general-purpose  Task 12")),
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|row| row.ends_with(" main")),
        "main has scrolled out of the window: {rows:?}"
    );
    // The counts still speak for the whole roster.
    assert_eq!(rows[2], "  12 agents · 12 running");
}

#[test]
fn the_height_keeps_the_streaming_strip_above_the_page() {
    let mut app = overview_app();
    let page = agents_overview_lines(&app, 80, 40).len() as u16;
    let strip = crate::ui::layout::strip_above_rows(&app, 80);
    assert!(strip > 0, "the lead's turn shows its status line");
    assert_eq!(agents_overview_height(&app, 80, 40), Some(strip + page));
    // Clamped to the terminal, like every region.
    assert_eq!(agents_overview_height(&app, 80, 8), Some(8));
    app.close_agents_overview();
    assert_eq!(agents_overview_height(&app, 80, 40), None);
}

#[test]
fn the_page_replaces_the_composer_and_the_footer_under_the_running_strip() {
    let mut app = overview_app();
    app.set_session_info("dummy_model_name", "~/repo");
    let height = agents_overview_height(&app, 80, 40).unwrap();
    let mut buf = buffer(80, height);
    render_live(buf.area, &mut buf, &app);
    let rows: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    let all = rows.join("\n");
    assert!(all.contains("Fetch Manila"), "the page paints: {all}");
    assert!(
        all.contains("esc to interrupt"),
        "the lead's status line stays above it: {all}"
    );
    assert!(
        !all.contains("~/repo"),
        "the footer gave its row to the page: {all}"
    );
    let status = rows.iter().position(|r| r.contains("esc to interrupt"));
    let title = rows.iter().position(|r| r.trim() == "Agents");
    assert!(status < title, "the strip sits above the page: {all}");
    assert!(
        !cursor_visible(&app),
        "nothing on the page takes text, so no caret"
    );
}

#[test]
fn the_footer_offers_left_for_agents_where_left_opens_the_page() {
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/repo");
    assert!(
        !plain(&footer_line(&app, 80)).contains("for agents"),
        "no agent, nothing to switch to"
    );
    app.begin_stream();
    app.start_agent_group(true, &[spec("a1", "Fetch Warsaw", true)]);
    let line = footer_line(&app, 80);
    assert!(
        plain(&line).trim_end().ends_with("~/repo · ← for agents"),
        "{}",
        plain(&line)
    );
    assert_eq!(
        span_with(&line, "←").style.fg,
        Some(shortcuts_key_color()),
        "the key in the shortcuts' key colour"
    );
    // A draft owns ←, so the footer stops offering it.
    app.on_key(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE));
    assert!(!plain(&footer_line(&app, 80)).contains("for agents"));
}

#[test]
fn a_page_taller_than_the_terminal_flows_frozen_on_its_highlight() {
    // The rows tick — every agent's elapsed, tokens and activity move at the
    // 32 ms cadence — so the flow is signed on the highlight and the roster,
    // never on the rows: a tick must not purge-rebuild the screen.
    let mut app = overview_app();
    let (width, height) = (80u16, 6u16);
    let before = view_flow_signature(&app, width, height, usize::MAX).expect("overflows");
    app.set_agent_runtime("a1", Duration::from_secs(13));
    app.apply_agent_event(
        "a2",
        &crate::stream::StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "curl wttr.in/Manila".into(),
            detail: None,
            arguments: None,
        },
    );
    assert_eq!(
        Some(before),
        view_flow_signature(&app, width, height, usize::MAX),
        "a tick keeps the flow"
    );
    press(&mut app, KeyCode::Down);
    assert_ne!(
        Some(before),
        view_flow_signature(&app, width, height, usize::MAX),
        "a highlight move re-signs it"
    );
}
