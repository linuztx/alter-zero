//! The agent command center page (`docs/agents/command-center.md`).

use super::*;
use crate::app::{AgentCenterTab, AgentStop, LiveConversation, LiveState, SavedConversation};
use crate::stream::{AgentCallDone, AgentSpec, StreamEvent};
use crate::ui::agent_center_view::agent_center_view_lines;
use crate::ui::theme::{
    model_id_color, model_meta_color, model_selected_color, status_retry_color, tool_fail_color,
    tool_ok_color,
};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::Duration;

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
fn the_subtitle_is_one_row_at_eighty_columns() {
    // The family's header is a title over one dim line
    // (`docs/architecture/tui-design.md` *Pages*); a second row would cost
    // the page its blurb on a terminal short enough to need every row.
    let texts = texts(&open(two_agents(), 0), 80);
    let title = texts
        .iter()
        .position(|t| t.contains("Agent command center"))
        .expect("the title");
    assert!(
        texts[title + 1]
            .trim_end()
            .ends_with("Enter switches to one."),
        "{texts:#?}"
    );
}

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
        "This conversation, its agents and the others here. Enter switches to one.",
        " All (3) ",
        " Needs you (0) ",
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
    for _ in 0..2 {
        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    }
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
    // The rows are main, agents and conversations alike: a placeholder names
    // them all as sessions.
    let mut done = two_agents();
    finish(&mut done, "a1", "Sunny.");
    finish(&mut done, "a2", "Rainy.");
    for (mut app, tabs, tab, expect) in [
        (
            open(two_agents(), 0),
            1,
            AgentCenterTab::NeedsYou,
            "No sessions need you",
        ),
        (
            open(done, 0),
            2,
            AgentCenterTab::Working,
            "No working sessions",
        ),
        (
            open(two_agents(), 0),
            4,
            AgentCenterTab::Inactive,
            "No inactive sessions",
        ),
    ] {
        for _ in 0..tabs {
            app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        }
        assert_eq!(app.agent_center.as_ref().unwrap().tab, tab);
        let lines = agent_center_view_lines(&app, 100, 200);
        assert_shows(&texts(&app, 100), expect);
        assert_frame_hugs_content("an empty tab", &lines);
    }
}

// ===== other conversations =====

fn live(id: u64, title: &str, state: LiveState) -> LiveConversation {
    LiveConversation {
        id,
        title: title.to_string(),
        state,
        elapsed: None,
        detail: String::new(),
    }
}

fn saved(title: &str, age_secs: u64) -> SavedConversation {
    SavedConversation {
        path: format!("/rollouts/{title}.jsonl").into(),
        title: title.to_string(),
        age_secs,
    }
}

/// [`two_agents`] beside three other live conversations — one working for
/// 1m 5s, one waiting for the user, one ready — and a saved one last written
/// 3h ago. The page lists main, the two agents, then the waiting one, the
/// working one, the ready one and the saved one.
fn among_others() -> App {
    let mut app = two_agents();
    app.set_other_conversations(vec![
        LiveConversation {
            elapsed: Some(Duration::from_secs(65)),
            detail: "Running cargo test".into(),
            ..live(1, "refactor the tests", LiveState::Working)
        },
        LiveConversation {
            // Its turn waits on the prompt it raised.
            elapsed: Some(Duration::from_secs(20)),
            detail: "Waiting for approval: write src/ui/toast.rs".into(),
            ..live(2, "port the toast table", LiveState::NeedsInput)
        },
        live(3, "add the changelog entry", LiveState::Ready),
    ]);
    let round = app.next_saved_round();
    app.set_saved_conversations(round, vec![saved("fix the wrap bug", 3 * 3_600)]);
    app
}

#[test]
fn other_conversations_follow_in_a_block_of_their_own() {
    let app = open(among_others(), 0);
    let lines = agent_center_view_lines(&app, 100, 200);
    let texts: Vec<String> = lines.iter().map(plain).collect();
    assert_frame_hugs_content("the command center among others", &lines);
    let at = |needle: &str| texts.iter().position(|t| t.contains(needle)).unwrap();
    let last_agent = at("Fetch Manila weather");
    assert!(
        texts[last_agent + 1].trim().is_empty(),
        "a blank row closes this conversation's block: {texts:#?}"
    );
    assert_eq!(last_agent + 2, at("port the toast table"), "{texts:#?}");
    assert!(
        at("port the toast table") < at("refactor the tests")
            && at("refactor the tests") < at("add the changelog entry")
            && at("add the changelog entry") < at("fix the wrap bug"),
        "{texts:#?}"
    );
    for pair in texts.windows(2) {
        assert!(
            !(pair[0].trim().is_empty() && pair[1].trim().is_empty()),
            "no two blank rows stack: {texts:#?}"
        );
    }
}

#[test]
fn a_conversation_row_reads_kind_title_status_and_time() {
    let texts = texts(&open(among_others(), 0), 100);
    let row = |needle: &str| texts.iter().find(|t| t.contains(needle)).unwrap().clone();
    let working = row("refactor the tests");
    assert!(
        working.contains("conversation     refactor the tests"),
        "{working:?}"
    );
    assert!(working.contains("Working"), "{working:?}");
    assert!(working.trim_end().ends_with("1m 5s"), "{working:?}");
    let waiting = row("port the toast table");
    assert!(waiting.contains("Needs input"), "{waiting:?}");
    let ready = row("add the changelog entry");
    assert!(
        ready.trim_end().ends_with("Ready"),
        "no turn runs, so no time: {ready:?}"
    );
    let saved = row("fix the wrap bug");
    assert!(saved.contains("Inactive"), "{saved:?}");
    assert!(saved.trim_end().ends_with("3h ago"), "{saved:?}");
}

#[test]
fn the_status_and_time_columns_hold_still_beside_conversations() {
    let texts = texts(&open(among_others(), 0), 100);
    let rows: Vec<&String> = texts
        .iter()
        .filter(|t| t.contains("● ") || t.contains("◯ "))
        .collect();
    assert_eq!(rows.len(), 7, "{texts:#?}");
    let status_at = |text: &str| {
        ["Needs input", "Working", "Ready", "Inactive"]
            .iter()
            .find_map(|word| text.find(word).map(|at| cols(&text[..at])))
            .unwrap()
    };
    let first = status_at(rows[0]);
    for row in &rows {
        assert_eq!(status_at(row), first, "the status column: {rows:#?}");
    }
    let timed: Vec<usize> = rows
        .iter()
        .filter(|row| {
            let row = row.trim_end();
            row.ends_with('s') || row.ends_with("ago")
        })
        .map(|row| cols(row.trim_end()))
        .collect();
    assert!(timed.len() >= 2, "{rows:#?}");
    assert!(
        timed.iter().all(|w| *w == timed[0]),
        "times end on one column: {rows:#?}"
    );
}

#[test]
fn a_long_age_widens_the_time_column_rather_than_cut() {
    let mut app = among_others();
    let round = app.next_saved_round();
    app.set_saved_conversations(round, vec![saved("fix the wrap bug", 150 * 86_400)]);
    let texts = texts(&open(app, 0), 100);
    let saved = texts
        .iter()
        .find(|t| t.contains("fix the wrap bug"))
        .unwrap();
    assert!(saved.trim_end().ends_with("150d ago"), "{saved:?}");
    let working = texts
        .iter()
        .find(|t| t.contains("refactor the tests"))
        .unwrap();
    assert_eq!(
        cols(saved.trim_end()),
        cols(working.trim_end()),
        "the times end on one column: {texts:#?}"
    );
}

#[test]
fn a_conversation_is_never_the_session_in_view() {
    let lines = agent_center_view_lines(&open(among_others(), 0), 100, 200);
    for needle in [
        "refactor the tests",
        "add the changelog entry",
        "fix the wrap bug",
    ] {
        let row = line_with(&lines, needle);
        assert!(plain(row).contains("◯ conversation"), "{row:?}");
        assert_eq!(span_with(row, "◯").style.fg, Some(model_meta_color()));
    }
    assert!(plain(line_with(&lines, "check the weather")).contains("● main"));
}

#[test]
fn a_conversation_waiting_for_you_wears_the_warning_bullet() {
    let lines = agent_center_view_lines(&open(among_others(), 0), 100, 200);
    let row = line_with(&lines, "port the toast table");
    assert_eq!(span_with(row, "◯").style.fg, Some(status_retry_color()));
    assert_eq!(
        span_with(row, "Needs input").style.fg,
        Some(model_meta_color()),
        "its status is a fact, dim"
    );
}

#[test]
fn a_saved_conversations_title_is_dim_and_a_live_ones_is_not() {
    let lines = agent_center_view_lines(&open(among_others(), 0), 100, 200);
    let saved = line_with(&lines, "fix the wrap bug");
    assert_eq!(
        span_with(saved, "fix the wrap bug").style.fg,
        Some(model_meta_color())
    );
    let live = line_with(&lines, "add the changelog entry");
    assert_eq!(
        span_with(live, "add the changelog entry").style.fg,
        Some(model_id_color())
    );
}

#[test]
fn the_strip_counts_the_conversations_in_their_tabs() {
    let texts = texts(&open(among_others(), 0), 100);
    for expect in [
        " All (7) ",
        " Needs you (1) ",
        " Working (3) ",
        " Ready (2) ",
        " Inactive (1) ",
    ] {
        assert_shows(&texts, expect);
    }
}

#[test]
fn a_conversations_details_say_what_it_is_doing() {
    // main, the two agents, then the waiting conversation.
    let waiting = texts(&open(among_others(), 3), 100);
    assert_shows(&waiting, "Waiting for approval: write src/ui/toast.rs");
    let working = texts(&open(among_others(), 4), 100);
    assert_shows(&working, "Running cargo test");
    assert!(
        !working.iter().any(|t| t.contains("Waiting for approval")),
        "only the highlighted row's details: {working:#?}"
    );
}

#[test]
fn a_ready_conversations_details_read_its_last_reply_rendered() {
    // A ready conversation's details are how its last reply opens, as
    // markdown; the page renders it as main's are. A working one's are its
    // activity, words to read as they are.
    let app = || {
        let mut app = among_others();
        let mut others = app.other_conversations().to_vec();
        others[0].detail = "Running grep -n '**' src".into();
        others[2].detail = "**Added.** The `[Unreleased]` entry names it.".into();
        app.set_other_conversations(others);
        app
    };
    let ready = texts(&open(app(), 5), 100);
    assert_shows(&ready, "Added. The [Unreleased] entry names it.");
    assert!(
        !ready.iter().any(|t| t.contains("**Added")),
        "the reply's markup styles it, never reads: {ready:#?}"
    );
    let working = texts(&open(app(), 4), 100);
    assert_shows(&working, "Running grep -n '**' src");
}

#[test]
fn the_hint_says_what_enter_and_x_do_on_a_conversation() {
    for (down, expect) in [
        (
            3,
            "↑/↓ to select · Enter to switch · x to stop · Tab to filter · Esc to close",
        ),
        (
            4,
            "↑/↓ to select · Enter to switch · x to stop · Tab to filter · Esc to close",
        ),
        (
            5,
            "↑/↓ to select · Enter to switch · x to close · Tab to filter · Esc to close",
        ),
        (
            6,
            "↑/↓ to select · Enter to open · Tab to filter · Esc to close",
        ),
    ] {
        let texts = texts(&open(among_others(), down), 100);
        assert_shows(&texts, expect);
    }
}

#[test]
fn x_closes_a_conversation_that_works_with_no_turn_running() {
    let mut app = two_agents();
    app.set_other_conversations(vec![LiveConversation {
        detail: "2 agents working".into(),
        ..live(1, "watch the logs", LiveState::Working)
    }]);
    let texts = texts(&open(app, 3), 100);
    assert_shows(
        &texts,
        "↑/↓ to select · Enter to switch · x to close · Tab to filter · Esc to close",
    );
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
fn the_caret_sits_on_the_painted_highlight_at_every_height() {
    // A frame builds the page three times: at the region's height to size
    // its body, at the body's to paint it, and at the region's again for
    // the hidden caret's seat. A page that sheds into a different shape at
    // the body's height than at the region's paints its highlight one place
    // and seats the caret another — phase 139's 12-row page, a row off.
    let cases = [
        (open(two_agents(), 1), "on an agent"),
        (open(among_others(), 4), "on another conversation"),
    ];
    for (app, what) in cases {
        for width in [40u16, 90] {
            for height in 3..=30u16 {
                let area = Rect::new(0, 0, width, height);
                let mut buf = buffer(width, height);
                render_live(area, &mut buf, &app);
                let painted: Vec<String> = (0..height).map(|y| row(&buf, y, width)).collect();
                let Some(marker) = painted.iter().position(|r| r.trim_start().starts_with('❯'))
                else {
                    continue;
                };
                assert_eq!(
                    cursor_position(area, &app),
                    (2, u16::try_from(marker).unwrap()),
                    "{what}, width {width} on {height} rows: {painted:#?}"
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
