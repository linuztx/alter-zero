//! The agent command center page (`docs/agents/command-center.md`).

use super::*;
use crate::app::{AgentCenterTab, AgentStop};
use crate::stream::{AgentCallDone, AgentSpec, StreamEvent};
use crate::ui::agent_center_view::agent_center_view_lines;
use crate::ui::theme::{
    model_id_color, model_meta_color, model_selected_color, tool_fail_color, tool_ok_color,
};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn spec(id: &str, description: &str) -> AgentSpec {
    AgentSpec {
        id: id.to_string(),
        description: description.to_string(),
        agent_type: crate::agents::GENERAL_PURPOSE.to_string(),
        prompt: format!("Please {description}"),
        background: true,
        call_id: None,
        arguments: None,
    }
}

/// A conversation that launched two background agents, both running, with
/// the turn that launched them over.
fn two_agents() -> App {
    let mut app = with_session();
    app.record_user_message("check the weather in two cities");
    app.begin_stream();
    app.start_agent_group(
        true,
        &[
            spec("a1", "Fetch Warsaw weather"),
            spec("a2", "Fetch Manila weather"),
        ],
    );
    app.finish_agent_group(
        true,
        &[
            AgentCallDone {
                id: "a1".into(),
                output: "launched".into(),
                ok: true,
            },
            AgentCallDone {
                id: "a2".into(),
                output: "launched".into(),
                ok: true,
            },
        ],
    );
    app.apply_agent_event("a1", &StreamEvent::Chunk("looking".into()));
    app.apply_agent_event("a2", &StreamEvent::Chunk("looking".into()));
    app.finish_stream();
    app.end_turn(1);
    app
}

fn finish(app: &mut App, id: &str, answer: &str) {
    app.apply_agent_event(id, &StreamEvent::Chunk(answer.into()));
    app.apply_agent_event(id, &StreamEvent::StreamDone);
}

/// The page open on `app`, the highlight walked `down` rows from main.
fn open(mut app: App, down: usize) -> App {
    app.open_agent_center();
    for _ in 0..down {
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    app
}

fn texts(app: &App, width: u16) -> Vec<String> {
    agent_center_view_lines(app, width, 200)
        .iter()
        .map(plain)
        .collect()
}

#[track_caller]
fn assert_shows(texts: &[String], expect: &str) {
    assert!(
        texts.iter().any(|t| t.contains(expect)),
        "{expect:?} is on the page: {texts:#?}"
    );
}

/// The built row that names `needle`.
fn line_with<'a>(lines: &'a [Line<'static>], needle: &str) -> &'a Line<'static> {
    lines
        .iter()
        .find(|line| plain(line).contains(needle))
        .unwrap_or_else(|| panic!("a row with {needle:?}"))
}

/// The span of `line` whose text contains `needle`.
fn span_with<'a>(line: &'a Line<'static>, needle: &str) -> &'a Span<'static> {
    line.spans
        .iter()
        .find(|span| span.content.contains(needle))
        .unwrap_or_else(|| panic!("a span with {needle:?} in {line:?}"))
}

// ===== the frame =====

#[test]
fn closed_builds_nothing() {
    let app = two_agents();
    assert!(agent_center_view_lines(&app, 80, 40).is_empty());
    assert_eq!(crate::ui::agent_center_height(&app, 80, 40), None);
}

#[test]
fn the_page_is_framed_with_its_header_tabs_rows_details_and_hint() {
    let app = open(two_agents(), 0);
    let lines = agent_center_view_lines(&app, 100, 200);
    let texts: Vec<String> = lines.iter().map(plain).collect();
    assert_frame_hugs_content("the command center", &lines);
    for expect in [
        "Agent command center",
        "The conversation and the agents it started. Enter switches to one.",
        " All (3) ",
        " Working (2) ",
        " Ready (1) ",
        " Inactive (0) ",
        "❯ ● main",
        "check the weather in two cities",
        "◯ general-purpose",
        "Fetch Warsaw weather",
        "Fetch Manila weather",
        "↑/↓ to select · Enter to view · Tab to filter · Esc to close",
    ] {
        assert_shows(&texts, expect);
    }
    for pair in texts.windows(2) {
        assert!(
            !(pair[0].trim().is_empty() && pair[1].trim().is_empty()),
            "no two blank rows stack: {texts:#?}"
        );
    }
}

#[test]
fn the_title_wears_the_title_dress() {
    let lines = agent_center_view_lines(&open(two_agents(), 0), 80, 200);
    assert!(wears_the_title_dress(line_with(
        &lines,
        "Agent command center"
    )));
}

#[test]
fn height_is_the_line_count_clamped_to_the_terminal() {
    let app = open(two_agents(), 0);
    let built = agent_center_view_lines(&app, 80, 200).len();
    assert_eq!(
        crate::ui::agent_center_height(&app, 80, 200),
        Some(u16::try_from(built).unwrap())
    );
    assert!(crate::ui::agent_center_height(&app, 80, 6).unwrap() <= 6);
}

// ===== the rows =====

#[test]
fn a_row_reads_kind_title_status_and_time() {
    let mut app = two_agents();
    finish(&mut app, "a1", "Sunny, 21°C.");
    app.set_agent_runtime("a2", std::time::Duration::from_secs(75));
    let texts = texts(&open(app, 0), 100);
    let a1 = texts
        .iter()
        .find(|t| t.contains("Fetch Warsaw weather"))
        .unwrap();
    assert!(
        a1.contains("general-purpose  Fetch Warsaw weather"),
        "{a1:?}"
    );
    assert!(a1.contains("Done"), "{a1:?}");
    let a2 = texts
        .iter()
        .find(|t| t.contains("Fetch Manila weather"))
        .unwrap();
    assert!(a2.contains("Working"), "{a2:?}");
    assert!(a2.trim_end().ends_with("1m 15s"), "{a2:?}");
    let main = texts.iter().find(|t| t.contains("● main")).unwrap();
    assert!(main.contains("Ready"), "{main:?}");
}

#[test]
fn columns_hold_still_across_rows() {
    let mut app = two_agents();
    finish(&mut app, "a1", "Sunny.");
    app.set_agent_runtime("a2", std::time::Duration::from_secs(5));
    let texts = texts(&open(app, 0), 100);
    let rows: Vec<&String> = texts
        .iter()
        .filter(|t| t.contains("main") || t.contains("Fetch"))
        .collect();
    let status_at = |text: &str| {
        ["Working", "Ready", "Done"]
            .iter()
            .find_map(|word| text.find(word).map(|at| cols(&text[..at])))
            .unwrap()
    };
    let first = status_at(rows[0]);
    for row in &rows {
        assert_eq!(status_at(row), first, "the status column: {rows:#?}");
    }
    let widths: Vec<usize> = rows.iter().map(|row| cols(row.trim_end())).collect();
    let timed: Vec<usize> = rows
        .iter()
        .filter(|row| row.trim_end().ends_with('s'))
        .map(|row| cols(row.trim_end()))
        .collect();
    assert!(!timed.is_empty(), "{rows:#?}");
    assert!(
        timed.iter().all(|w| *w == timed[0]),
        "times end on one column: {widths:?}"
    );
}

#[test]
fn the_highlighted_row_wears_the_accent() {
    let app = open(two_agents(), 1);
    let lines = agent_center_view_lines(&app, 100, 200);
    let row = line_with(&lines, "Fetch Warsaw weather");
    assert!(plain(row).contains("❯ "), "{row:?}");
    let title = span_with(row, "Fetch Warsaw weather");
    assert_eq!(title.style.fg, Some(model_selected_color()));
    assert!(title.style.add_modifier.contains(Modifier::BOLD));
    assert_eq!(
        span_with(row, "general-purpose").style.fg,
        Some(model_selected_color())
    );
    let other = line_with(&lines, "Fetch Manila weather");
    assert_eq!(
        span_with(other, "Fetch Manila weather").style.fg,
        Some(model_id_color())
    );
    assert_eq!(
        span_with(other, "Working").style.fg,
        Some(model_meta_color()),
        "a status is a fact, dim"
    );
}

#[test]
fn the_bullet_carries_the_outcome_and_the_session_in_view() {
    let mut app = two_agents();
    finish(&mut app, "a1", "Sunny.");
    app.apply_agent_event("a2", &StreamEvent::Error("boom".into()));
    app.open_agent_view("a1");
    let lines = agent_center_view_lines(&open(app, 0), 100, 200);
    let a1 = line_with(&lines, "Fetch Warsaw weather");
    let bullet = span_with(a1, "●");
    assert_eq!(bullet.style.fg, Some(tool_ok_color()), "done, and in view");
    let a2 = line_with(&lines, "Fetch Manila weather");
    assert_eq!(span_with(a2, "◯").style.fg, Some(tool_fail_color()));
    assert!(plain(a2).contains("Failed"));
    let main = line_with(&lines, "main");
    assert!(plain(main).contains("◯ main"), "main is not in view");
}

#[test]
fn an_inactive_agents_title_is_dim() {
    let mut app = two_agents();
    finish(&mut app, "a1", "Sunny.");
    app.remove_agent("a1");
    let lines = agent_center_view_lines(&open(app, 0), 100, 200);
    let a1 = line_with(&lines, "Fetch Warsaw weather");
    assert_eq!(
        span_with(a1, "Fetch Warsaw weather").style.fg,
        Some(model_meta_color())
    );
    assert!(plain(a1).contains("Done"), "it still says how it ended");
}

#[test]
fn a_narrow_row_sheds_kind_then_time_then_status() {
    let mut app = two_agents();
    app.set_agent_runtime("a1", std::time::Duration::from_secs(9));
    let app = open(app, 0);
    let row = |width: u16| {
        texts(&app, width)
            .into_iter()
            .find(|t| t.contains("Fetch War"))
            .unwrap()
    };
    let wide = row(100);
    assert!(wide.contains("general-purpose") && wide.contains("9s"));
    let narrower = row(44);
    assert!(!narrower.contains("general-purpose"), "{narrower:?}");
    assert!(narrower.contains("Working") && narrower.contains("9s"));
    let narrow = row(32);
    assert!(
        narrow.contains("Working") && !narrow.contains("9s"),
        "{narrow:?}"
    );
    let narrowest = row(22);
    assert!(!narrowest.contains("Working"), "{narrowest:?}");
    for width in 10..=100u16 {
        for text in texts(&app, width) {
            assert!(cols(&text) <= usize::from(width), "{width}: {text:?}");
        }
    }
}

// ===== tabs =====

#[test]
fn the_strip_lights_the_current_tab() {
    let mut app = open(two_agents(), 0);
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(
        app.agent_center.as_ref().unwrap().tab,
        AgentCenterTab::Working
    );
    let lines = agent_center_view_lines(&app, 100, 200);
    let strip = line_with(&lines, "Working (2)");
    let lit = span_with(strip, "Working (2)");
    let idle = span_with(strip, "All (3)");
    assert_ne!(lit.style, idle.style, "{strip:?}");
    assert!(lit.style.bg.is_some(), "the current chip is lit: {lit:?}");
}

#[test]
fn an_empty_tab_says_so_in_the_rows_place() {
    let mut app = open(two_agents(), 0);
    for _ in 0..3 {
        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    }
    assert_eq!(
        app.agent_center.as_ref().unwrap().tab,
        AgentCenterTab::Inactive
    );
    let lines = agent_center_view_lines(&app, 100, 200);
    assert_shows(&texts(&app, 100), "No inactive agents");
    assert_frame_hugs_content("an empty tab", &lines);
}

// ===== details =====

#[test]
fn mains_details_open_its_last_reply_and_never_repeat_its_title() {
    // Main's row already names the conversation — its title, else its first
    // message. Under the list it says what main said last, the way a settled
    // agent's details say how its answer opens: the reply's first line.
    let mut app = two_agents();
    app.record_user_message("and the forecast?");
    app.begin_stream();
    app.push_chunk("Rain tomorrow in both.\nSun on Sunday.");
    app.finish_stream();
    app.end_turn(2);
    let texts = texts(&open(app, 0), 100);
    assert_shows(&texts, "Rain tomorrow in both.");
    assert!(
        !texts.iter().any(|t| t.contains("Sun on Sunday")),
        "one line"
    );
    let first = texts
        .iter()
        .filter(|t| t.contains("check the weather in two cities"))
        .count();
    assert_eq!(first, 1, "the title alone names it: {texts:#?}");
}

#[test]
fn main_before_its_first_reply_has_no_details() {
    let texts = texts(&open(two_agents(), 0), 100);
    let first = texts
        .iter()
        .filter(|t| t.contains("check the weather in two cities"))
        .count();
    assert_eq!(first, 1, "nothing said yet: no details: {texts:#?}");
}

#[test]
fn a_working_agents_details_show_what_it_is_doing_and_its_facts() {
    let texts = texts(&open(two_agents(), 1), 100);
    assert_shows(&texts, "Agent: looking");
    // The id is named as what it is, so a row of facts with none counted
    // yet never reads as a stray word.
    assert!(
        texts
            .iter()
            .any(|t| t.trim_start().starts_with("Agent a1 · ")),
        "the facts row names the agent: {texts:#?}"
    );
}

#[test]
fn a_settled_agents_details_show_how_it_ended() {
    let settled = || {
        let mut app = two_agents();
        finish(&mut app, "a1", "Sunny, 21°C.\nWindy later.");
        app.apply_agent_event("a2", &StreamEvent::Error("the provider is down".into()));
        app
    };
    let done = texts(&open(settled(), 1), 100);
    assert_shows(&done, "Sunny, 21°C.");
    assert!(!done.iter().any(|t| t.contains("Windy later")), "one line");
    let failed = texts(&open(settled(), 2), 100);
    assert_shows(&failed, "the provider is down");
}

#[test]
fn details_read_a_reply_as_it_renders_not_its_markdown() {
    // A reply's first line is markdown source: its markup is how the
    // transcript styles it, never text a reader is meant to see.
    let mut main = two_agents();
    main.record_user_message("and the keys?");
    main.begin_stream();
    main.push_chunk("Press **ctrl+b** to *background* it, or `↓` to step in.\nMore.");
    main.finish_stream();
    main.end_turn(2);
    let texts_main = texts(&open(main, 0), 120);
    assert_shows(
        &texts_main,
        "Press ctrl+b to background it, or ↓ to step in.",
    );
    assert!(
        !texts_main
            .iter()
            .any(|t| t.contains("**") || t.contains('`')),
        "no markup: {texts_main:#?}"
    );
    // The fixture's agent said "looking" already: its answer goes on that
    // line, and its first line is what the details read.
    let mut agent = two_agents();
    finish(&mut agent, "a1", " — **Sunny**, `21°C`.\nWindy later.");
    let texts_agent = texts(&open(agent, 1), 120);
    assert_shows(&texts_agent, "looking — Sunny, 21°C.");
    assert!(
        !texts_agent
            .iter()
            .any(|t| t.contains("**") || t.contains('`')),
        "no markup: {texts_agent:#?}"
    );
}

// ===== the hint =====

#[test]
fn the_hint_says_what_x_does_now() {
    let app = || {
        let mut app = two_agents();
        finish(&mut app, "a1", "Sunny.");
        app
    };
    let main = texts(&open(app(), 0), 120);
    assert!(!main.iter().any(|t| t.contains("x to")), "{main:#?}");
    let settled = texts(&open(app(), 1), 120);
    assert_shows(
        &settled,
        "↑/↓ to select · Enter to view · x to clear · Tab to filter · Esc to close",
    );
    let running = texts(&open(app(), 2), 120);
    assert_shows(&running, "x to stop");
}

#[test]
fn a_narrow_hint_drops_whole_clauses_and_keeps_esc() {
    let app = open(two_agents(), 1);
    for width in 14..=80u16 {
        let texts = texts(&app, width);
        let hint = texts
            .iter()
            .rev()
            .find(|t| t.contains("Esc to close"))
            .unwrap_or_else(|| panic!("{width}: {texts:#?}"));
        assert!(!hint.contains('…'), "{width}: whole clauses: {hint:?}");
    }
    let hint = texts(&app, 46)
        .into_iter()
        .find(|t| t.contains("Esc to close"))
        .unwrap();
    assert!(
        !hint.contains("Tab to filter"),
        "the least needed goes first"
    );
}

// ===== short terminals =====

#[test]
fn every_height_fits_hugs_its_frame_and_stacks_no_blanks() {
    let mut app = two_agents();
    for i in 3..12 {
        let id = format!("b{i}");
        app.begin_stream();
        app.start_agent_group(true, &[spec(&id, "Another errand")]);
        app.finish_agent_group(
            true,
            &[AgentCallDone {
                id,
                output: "launched".into(),
                ok: true,
            }],
        );
        app.finish_stream();
        app.end_turn(1);
    }
    let app = open(app, 5);
    for width in [30u16, 100] {
        for height in 1..=40u16 {
            let lines = agent_center_view_lines(&app, width, height);
            let texts: Vec<String> = lines.iter().map(plain).collect();
            let what = format!("width {width} on {height} rows");
            assert!(lines.len() <= usize::from(height), "{what}: {texts:#?}");
            if texts.first().is_some_and(|t| t.starts_with('─')) && lines.len() >= 3 {
                assert_frame_hugs_content(&what, &lines);
            }
            for pair in texts.windows(2) {
                assert!(
                    !(pair[0].trim().is_empty() && pair[1].trim().is_empty()),
                    "{what}: {texts:#?}"
                );
            }
            if height >= 5 {
                assert!(
                    texts.iter().any(|t| t.contains("❯ ")),
                    "{what}: the highlight stays: {texts:#?}"
                );
            }
        }
    }
}

#[test]
fn a_short_terminal_sheds_the_details_before_the_rows() {
    let app = open(two_agents(), 1);
    let whole = agent_center_view_lines(&app, 100, 200).len();
    let shorter = agent_center_view_lines(&app, 100, u16::try_from(whole - 1).unwrap());
    let texts: Vec<String> = shorter.iter().map(plain).collect();
    assert!(
        !texts.iter().any(|t| t.contains("Agent: looking")),
        "{texts:#?}"
    );
    assert_shows(&texts, "Fetch Manila weather");
    assert_shows(&texts, " All (3) ");
}

#[test]
fn a_cleared_row_leaves_the_page() {
    let mut app = two_agents();
    finish(&mut app, "a1", "Sunny.");
    assert_eq!(app.stop_agent("a1"), Some(AgentStop::Cleared));
    let texts = texts(&open(app, 0), 100);
    assert!(!texts.iter().any(|t| t.contains("Fetch Warsaw weather")));
}

#[test]
fn a_count_agrees_with_its_noun() {
    let mut app = two_agents();
    app.apply_agent_event(
        "a1",
        &StreamEvent::ToolStart {
            name: "read".into(),
            args: "src/lib.rs".into(),
            detail: None,
            arguments: None,
        },
    );
    let texts = texts(&open(app, 1), 100);
    let facts = texts
        .iter()
        .find(|t| t.trim_start().starts_with("Agent a1"))
        .unwrap_or_else(|| panic!("the facts row: {texts:#?}"));
    assert!(
        facts.contains("1 tool use") && !facts.contains("1 tool uses"),
        "{facts:?}"
    );
    assert!(!facts.contains("1 tokens"), "{facts:?}");
}

#[test]
fn render_paints_the_lines_and_the_cursor_hides_seated_on_the_marker() {
    let app = open(two_agents(), 1);
    let height = agent_center_height(&app, 80, 200).expect("open");
    let mut buf = buffer(80, height);
    render_agent_center(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(painted[0].starts_with('─'), "{painted:#?}");
    assert!(
        painted.iter().any(|r| r.contains("Agent command center")),
        "{painted:#?}"
    );
    // No text entry: no hardware cursor, while its seat tracks the ❯ row.
    assert!(
        !cursor_visible(&app),
        "a page with no field shows no cursor"
    );
    let area = Rect::new(0, 0, 80, height);
    let marker = (0..height)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the highlighted row wears the marker");
    assert!(row(&buf, marker, 80).contains("Fetch Warsaw weather"));
    assert_eq!(cursor_position(area, &app), (2, marker));
    let app = open(two_agents(), 2);
    let mut buf = buffer(80, height);
    render_agent_center(buf.area, &mut buf, &app);
    let moved = (0..height)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the marker moved");
    assert_eq!(moved, marker + 1);
    assert_eq!(cursor_position(area, &app), (2, moved));
}

#[test]
fn the_live_region_paints_the_page_in_the_composers_place() {
    // `render_live` hands the page the rows under the strip, as it does
    // every composer-replacing page.
    let mut app = open(two_agents(), 0);
    app.input.insert_str("hello");
    let height = agent_center_height(&app, 80, 200).expect("open");
    let mut buf = buffer(80, height);
    render_live(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(
        painted.iter().any(|r| r.contains("Agent command center")),
        "{painted:?}"
    );
    assert!(
        !painted
            .iter()
            .any(|r| r.trim_start().starts_with("❯ hello")),
        "the composer gave the page its seat: {painted:?}"
    );
}
