//! The agent command center (`docs/agents/agent-command-center.md`): its
//! frame, tabs, rows, detail and hint, how it sheds on a short terminal, and
//! the roster's `← for agents`.

use std::path::PathBuf;

use super::*;
use crate::app::{AgentsRowId, BackgroundConversation, ConversationState};
use crate::session::SessionSummary;
use crate::stream::{AgentCallDone, AgentSpec, StreamEvent};
use crate::ui::agents_view::{agents_page_height, agents_view_lines, render_agents_page};
use crate::ui::theme::{
    footer_color, menu_dim_color, model_id_color, model_meta_color, model_selected_color,
    resume_focus_bg, resume_focus_fg, shortcuts_key_color, tool_dim_color, tool_fail_color,
    tool_ok_color,
};
use crate::ui::wrap::cols;

const TALL: u16 = 200;

fn launched(id: &str) -> AgentCallDone {
    AgentCallDone {
        id: id.to_string(),
        output: "launched".to_string(),
        ok: true,
    }
}

/// An idle conversation whose turn launched `specs` in the background.
fn launch(specs: &[AgentSpec]) -> App {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, specs);
    let done: Vec<AgentCallDone> = specs.iter().map(|spec| launched(&spec.id)).collect();
    app.finish_agent_group(true, &done);
    app.end_turn(1);
    app
}

/// Two agents at work, `a1` 48s in, the page closed.
fn two_agents() -> App {
    let mut app = launch(&[
        spec("a1", "Fetch weather in Warsaw", true),
        spec("a2", "Fetch time in Manila", true),
    ]);
    app.set_agent_runtime("a1", Duration::from_secs(48));
    app
}

/// [`two_agents`] with the page open on `main`.
fn open() -> App {
    let mut app = two_agents();
    app.open_agents_page();
    app
}

/// `count` agents at work, the page open on `main`.
fn many(count: usize) -> App {
    let specs: Vec<AgentSpec> = (1..=count)
        .map(|i| spec(&format!("a{i}"), &format!("Agent number {i}"), true))
        .collect();
    let mut app = launch(&specs);
    app.open_agents_page();
    app
}

fn highlight(app: &mut App, id: &str) {
    highlight_row(app, AgentsRowId::Agent(id.to_string()));
}

fn highlight_row(app: &mut App, id: AgentsRowId) {
    app.agents_page.as_mut().expect("open").selected = id;
}

/// A conversation in the background: one that works or needs you has a
/// turn 3m 10s in.
fn background(id: u64, title: &str, state: ConversationState) -> BackgroundConversation {
    let busy = state != ConversationState::Ready;
    BackgroundConversation {
        id,
        title: title.to_string(),
        state,
        runtime: Duration::from_secs(190),
        waiting: None,
        agents: 0,
        shells: 0,
        running: busy,
        turn_running: busy,
        failed: false,
        path: Some(PathBuf::from(format!("/sessions/{id}.jsonl"))),
    }
}

/// A saved conversation of this directory, last written `age` seconds ago.
fn saved(name: &str, age: u64) -> SessionSummary {
    SessionSummary {
        path: PathBuf::from(format!("/sessions/{name}.jsonl")),
        updated_secs: age,
        preview: name.to_string(),
        ..SessionSummary::default()
    }
}

/// [`two_agents`] with conversation 7 needing you and 8 ready in the
/// background, one saved conversation listed, and the page open on `main`.
fn with_conversations() -> App {
    let mut app = two_agents();
    app.set_background_conversations(vec![
        background(7, "Port the theme picker", ConversationState::NeedsYou),
        background(8, "Explore the wrap code", ConversationState::Ready),
    ]);
    let crate::app::Action::ListConversations(round) = app.open_agents_page() else {
        panic!("opening asks for the saved conversations");
    };
    app.set_saved_conversations(round, vec![saved("Rename the config dir", 172_800)]);
    app
}

fn finish(app: &mut App, id: &str, answer: &str) {
    app.apply_agent_event(id, &StreamEvent::Chunk(answer.into()));
    app.apply_agent_event(id, &StreamEvent::StreamDone);
}

fn texts_at(app: &App, width: u16, height: u16) -> Vec<String> {
    agents_view_lines(app, width, height)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

fn texts(app: &App) -> Vec<String> {
    texts_at(app, 100, TALL)
}

/// The row whose text starts with `head` after the inset.
fn line_of<'a>(lines: &'a [Line<'static>], head: &str) -> &'a Line<'static> {
    lines
        .iter()
        .find(|line| plain(line).trim_start().starts_with(head))
        .unwrap_or_else(|| panic!("no row starts with {head:?}"))
}

/// The span whose text is `text`.
fn span_of<'a>(line: &'a Line<'static>, text: &str) -> &'a Span<'static> {
    line.spans
        .iter()
        .find(|span| span.content.trim() == text)
        .unwrap_or_else(|| panic!("no span {text:?} in {:?}", plain(line)))
}

/// The hint: the page's last row before its closing rule.
fn hint(app: &App, width: u16) -> String {
    let texts = texts_at(app, width, TALL);
    texts[texts.len() - 2].trim().to_string()
}

// ===== the frame =====

#[test]
fn closed_builds_nothing() {
    let app = two_agents();
    assert!(agents_view_lines(&app, 80, TALL).is_empty());
    assert_eq!(agents_page_height(&app, 80, TALL), None);
}

#[test]
fn the_title_wears_the_title_dress_over_what_a_row_opens() {
    let app = open();
    let lines = agents_view_lines(&app, 100, TALL);
    assert_eq!(plain(&lines[1]).trim(), "Agent command center");
    assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
    assert_eq!(
        plain(&lines[2]).trim(),
        "Your conversations and this one's agents — open one to follow its work or talk to it"
    );
    assert_eq!(lines[2].spans[1].style.fg, Some(model_meta_color()));
}

#[test]
fn the_whole_page_reads_header_tabs_list_detail_hint() {
    let mut app = open();
    highlight(&mut app, "a1");
    assert_eq!(
        texts(&app),
        [
            "─".repeat(100).as_str(),
            "  Agent command center",
            "  Your conversations and this one's agents — open one to follow its work or talk to it",
            "",
            "   All 3   Needs you 0   Working 2   Ready 1   Inactive 0",
            "",
            "    ● main                       Ready",
            "  ❯   ◯ Fetch weather in Warsaw  Working    48s",
            "      ◯ Fetch time in Manila     Working    0s",
            "",
            "    general-purpose agent",
            "    Initializing…",
            "    Task: task?",
            "",
            "  ↑/↓ to select · Enter to view · x to stop · n to start new · Tab to filter · Esc to close",
            "─".repeat(100).as_str(),
        ]
    );
}

#[test]
fn every_page_fits_the_width_and_hugs_its_frame() {
    // Whichever page a height builds, nothing overflows, no blank row meets
    // a rule or another blank, and the page never outgrows the terminal,
    // so it never has rows to flow (docs/architecture/view-flow.md).
    for app in [open(), many(12), with_conversations()] {
        for width in [20u16, 30, 60, 100] {
            for height in 1..=40u16 {
                let what = format!("width {width} on {height} rows");
                let lines = agents_view_lines(&app, width, height);
                assert!(
                    lines.len() <= usize::from(height),
                    "{what}: {}",
                    lines.len()
                );
                let texts = texts_at(&app, width, height);
                let rule = |text: Option<&String>| text.is_some_and(|t| t.starts_with('─'));
                if rule(texts.first()) && rule(texts.last()) {
                    assert_frame_hugs_content(&what, &lines);
                }
                for pair in texts.windows(2) {
                    assert!(
                        !(pair[0].is_empty() && pair[1].is_empty()),
                        "{what}: {texts:#?}"
                    );
                }
                for text in &texts {
                    assert!(cols(text) <= usize::from(width), "{what}: {text:?}");
                }
            }
        }
    }
}

// ===== the tabs =====

#[test]
fn the_chosen_tab_is_a_lit_chip_and_the_rest_are_dim() {
    let mut app = open();
    let lines = agents_view_lines(&app, 100, TALL);
    let tabs = line_of(&lines, "All 3");
    let all = span_of(tabs, "All 3");
    assert_eq!(all.style.bg, Some(resume_focus_bg()));
    assert_eq!(all.style.fg, Some(resume_focus_fg()));
    assert!(all.style.add_modifier.contains(Modifier::BOLD));
    let working = span_of(tabs, "Working 2");
    assert_eq!(working.style.fg, Some(menu_dim_color()));
    assert_eq!(working.style.bg, None);
    // Tab lights the next one; the counts stay over every row.
    app.on_key(ratatui::crossterm::event::KeyEvent::from(
        ratatui::crossterm::event::KeyCode::Tab,
    ));
    let lines = agents_view_lines(&app, 100, TALL);
    let tabs = line_of(&lines, "All 3");
    assert_eq!(
        span_of(tabs, "Needs you 0").style.bg,
        Some(resume_focus_bg())
    );
    assert_eq!(span_of(tabs, "All 3").style.bg, None);
}

#[test]
fn a_tab_lists_only_its_rows_or_says_it_has_none() {
    let mut app = open();
    app.agents_page.as_mut().unwrap().filter = crate::app::AgentsFilter::Working;
    let working = texts(&app);
    assert!(!working.iter().any(|t| t.contains("main")), "{working:#?}");
    assert!(working.iter().any(|t| t.contains("Fetch time in Manila")));
    app.agents_page.as_mut().unwrap().filter = crate::app::AgentsFilter::Inactive;
    let inactive = texts(&app);
    assert!(
        inactive.contains(&"  Nothing inactive".to_string()),
        "{inactive:#?}"
    );
    assert_eq!(
        hint(&app, 100),
        "n to start new · Tab to filter · Esc to close"
    );
    let lines = agents_view_lines(&app, 100, TALL);
    let none = line_of(&lines, "Nothing inactive");
    assert_eq!(none.spans[1].style.fg, Some(model_meta_color()));
    app.agents_page.as_mut().unwrap().filter = crate::app::AgentsFilter::NeedsYou;
    assert!(texts(&app).contains(&"  Nothing needs you".to_string()));
}

#[test]
fn a_narrow_terminal_keeps_the_chosen_tab_alone() {
    let app = open();
    let texts = texts_at(&app, 30, TALL);
    assert!(texts.contains(&"   All 3".to_string()), "{texts:#?}");
}

// ===== the rows =====

#[test]
fn the_highlighted_row_is_one_colour_its_label_bold() {
    let mut app = open();
    highlight(&mut app, "a1");
    let lines = agents_view_lines(&app, 100, TALL);
    let row = line_of(&lines, "❯");
    assert_eq!(span_of(row, "❯").style.fg, Some(model_selected_color()));
    let label = span_of(row, "Fetch weather in Warsaw");
    assert_eq!(label.style.fg, Some(model_selected_color()));
    assert!(label.style.add_modifier.contains(Modifier::BOLD));
    assert_eq!(span_of(row, "Working").style.fg, Some(model_meta_color()));
    assert_eq!(span_of(row, "48s").style.fg, Some(model_meta_color()));
    let other = line_of(&lines, "◯ Fetch time in Manila");
    let label = span_of(other, "Fetch time in Manila");
    assert_eq!(label.style.fg, Some(model_id_color()));
    assert!(!label.style.add_modifier.contains(Modifier::BOLD));
}

#[test]
fn the_bullet_marks_the_conversation_on_screen_and_how_an_agent_ended() {
    let mut app = open();
    let lines = agents_view_lines(&app, 100, TALL);
    assert!(
        plain(line_of(&lines, "❯")).contains("● main"),
        "main is on screen"
    );
    let running = line_of(&lines, "◯ Fetch time in Manila");
    assert_eq!(span_of(running, "◯").style.fg, Some(tool_dim_color()));
    // Inside an agent's view the filled bullet moves to that agent.
    app.open_agent_view("a2");
    let texts = texts(&app);
    assert!(
        texts
            .iter()
            .any(|t| t.ends_with("◯ main                       Ready"))
    );
    assert!(texts.iter().any(|t| t.contains("● Fetch time in Manila")));
    // A finished agent's bullet is green, a stopped one's red.
    let mut app = open();
    finish(&mut app, "a1", "It is sunny.");
    app.stop_agent("a2");
    let lines = agents_view_lines(&app, 100, TALL);
    let done = line_of(&lines, "◯ Fetch weather in Warsaw");
    assert_eq!(span_of(done, "◯").style.fg, Some(tool_ok_color()));
    let stopped = line_of(&lines, "◯ Fetch time in Manila");
    assert_eq!(span_of(stopped, "◯").style.fg, Some(tool_fail_color()));
}

#[test]
fn a_settled_row_says_how_it_ended() {
    let mut app = launch(&[
        spec("a1", "Fetch weather in Warsaw", true),
        spec("a2", "Fetch time in Manila", true),
        spec("a3", "Read the logs", true),
    ]);
    finish(&mut app, "a1", "It is sunny.");
    app.apply_agent_event("a2", &StreamEvent::Error("boom".into()));
    app.stop_agent("a3");
    app.open_agents_page();
    let texts = texts(&app);
    for expect in [
        "      ◯ Fetch weather in Warsaw  Ready      0s",
        "      ◯ Fetch time in Manila     Failed     0s",
        "      ◯ Read the logs            Stopped    0s",
    ] {
        assert!(
            texts.contains(&expect.to_string()),
            "{expect:?}: {texts:#?}"
        );
    }
    assert!(
        texts.contains(&"   All 4   Needs you 0   Working 0   Ready 2   Inactive 2".to_string())
    );
}

#[test]
fn a_long_label_is_cut_and_the_columns_hold() {
    let app = {
        let mut app = launch(&[
            spec("a1", &"A very long description ".repeat(6), true),
            spec("a2", "Short", true),
        ]);
        app.open_agents_page();
        app
    };
    let texts = texts_at(&app, 60, TALL);
    let long = texts
        .iter()
        .find(|t| t.contains("A very long"))
        .expect("the long row");
    assert!(long.contains('…'), "{long:?}");
    let short = texts
        .iter()
        .find(|t| t.contains("Short"))
        .expect("the short row");
    // The word column starts where it starts on every row.
    let column = |row: &str| cols(&row[..row.find("Working").expect("the word")]);
    assert_eq!(column(long), column(short), "{texts:#?}");
    assert!(cols(long) <= 60);
}

// ===== the detail =====

/// The rows between the list and the hint, the list's last row being the
/// one that holds `last`.
fn detail(app: &App, width: u16, last: &str) -> Vec<String> {
    let texts = texts_at(app, width, TALL);
    let end = texts
        .iter()
        .position(|t| t.contains(last))
        .expect("the last row");
    let hint = texts.len() - 2;
    texts[end + 1..hint]
        .iter()
        .filter(|t| !t.is_empty())
        .cloned()
        .collect()
}

#[test]
fn a_settled_agents_detail_says_how_it_ended() {
    let mut app = launch(&[
        spec("a1", "Fetch weather in Warsaw", true),
        spec("a2", "Fetch time in Manila", true),
        spec("a3", "Read the logs", true),
    ]);
    finish(&mut app, "a1", "It is sunny.\nAnd warm.");
    app.apply_agent_event("a2", &StreamEvent::Error("connection reset".into()));
    app.stop_agent("a3");
    app.open_agents_page();
    highlight(&mut app, "a1");
    assert_eq!(
        detail(&app, 100, "Read the logs"),
        [
            "    general-purpose agent · 0 tool uses · 7 tokens",
            "    It is sunny.",
            "    Task: task?"
        ],
        "the counters are the roster tree's, the reply's estimate counted"
    );
    highlight(&mut app, "a2");
    assert!(
        detail(&app, 100, "Read the logs").contains(&"    connection reset".to_string()),
        "the error, whole"
    );
    highlight(&mut app, "a3");
    assert!(detail(&app, 100, "Read the logs").contains(&"    Stopped by you".to_string()));
}

#[test]
fn a_long_task_is_cut_to_two_rows() {
    let mut long = spec("a1", "Survey the code", true);
    long.prompt = "Read every module under src and list each one's purpose. ".repeat(5);
    let mut app = launch(&[long]);
    app.open_agents_page();
    highlight(&mut app, "a1");
    let rows = detail(&app, 60, "Survey the code");
    let task: Vec<&String> = rows
        .iter()
        .skip_while(|row| !row.starts_with("    Task: "))
        .collect();
    assert_eq!(task.len(), 2, "{rows:#?}");
    assert!(task[1].ends_with('…'), "{rows:#?}");
    assert!(task.iter().all(|row| cols(row) <= 60));
}

#[test]
fn mains_detail_is_the_conversations_title() {
    let mut app = open();
    app.restore_thread_title(Some("Fix the wrap bug".to_string()));
    assert_eq!(
        detail(&app, 100, "Fetch time in Manila"),
        ["    Fix the wrap bug"]
    );
    // Without one there is no detail block at all: the hint follows the
    // list one blank row down.
    let app = open();
    assert!(detail(&app, 100, "Fetch time in Manila").is_empty());
}

// ===== the other conversations =====

#[test]
fn other_conversations_list_at_mains_level_after_its_agents() {
    let app = with_conversations();
    assert_eq!(
        texts(&app)[4..12],
        [
            "   All 6   Needs you 1   Working 2   Ready 2   Inactive 1",
            "",
            "  ❯ ● main                       Ready",
            "      ◯ Fetch weather in Warsaw  Working    48s",
            "      ◯ Fetch time in Manila     Working    0s",
            "    ◯ Port the theme picker      Needs you  3m 10s",
            "    ◯ Explore the wrap code      Ready",
            "    ◯ Rename the config dir      Saved      2d ago",
        ],
        "a turn's runtime while it runs, a saved one's age"
    );
    let lines = agents_view_lines(&app, 100, TALL);
    let other = line_of(&lines, "◯ Port the theme picker");
    assert_eq!(span_of(other, "◯").style.fg, Some(tool_dim_color()));
    assert_eq!(
        span_of(other, "Port the theme picker").style.fg,
        Some(model_id_color())
    );
    assert_eq!(
        span_of(other, "Needs you").style.fg,
        Some(model_meta_color())
    );
}

#[test]
fn a_conversations_detail_is_its_title_over_what_it_waits_on() {
    let mut app = with_conversations();
    app.set_background_conversations(vec![
        BackgroundConversation {
            waiting: Some("Bash wants to run cargo test".to_string()),
            ..background(7, "Port the theme picker", ConversationState::NeedsYou)
        },
        BackgroundConversation {
            agents: 2,
            shells: 1,
            ..background(8, "Explore the wrap code", ConversationState::Working)
        },
    ]);
    highlight_row(&mut app, AgentsRowId::Conversation(7));
    assert_eq!(
        detail(&app, 100, "Rename the config dir"),
        [
            "    Port the theme picker",
            "    Bash wants to run cargo test"
        ]
    );
    highlight_row(&mut app, AgentsRowId::Conversation(8));
    assert_eq!(
        detail(&app, 100, "Rename the config dir"),
        ["    Explore the wrap code", "    2 agents · 1 shell"],
        "or what it has running"
    );
    highlight_row(
        &mut app,
        AgentsRowId::Saved(PathBuf::from("/sessions/Rename the config dir.jsonl")),
    );
    assert_eq!(
        detail(&app, 100, "Rename the config dir"),
        ["    Rename the config dir"]
    );
}

#[test]
fn the_hint_says_what_enter_does_to_another_conversation() {
    let mut app = with_conversations();
    highlight_row(&mut app, AgentsRowId::Conversation(7));
    assert_eq!(
        hint(&app, 100),
        "↑/↓ to select · Enter to switch · x to stop · n to start new · Tab to filter · Esc to close",
        "its turn runs, so x stops it"
    );
    highlight_row(&mut app, AgentsRowId::Conversation(8));
    assert_eq!(
        hint(&app, 100),
        "↑/↓ to select · Enter to switch · n to start new · Tab to filter · Esc to close"
    );
    highlight_row(
        &mut app,
        AgentsRowId::Saved(PathBuf::from("/sessions/Rename the config dir.jsonl")),
    );
    assert_eq!(
        hint(&app, 100),
        "↑/↓ to select · Enter to open · n to start new · Tab to filter · Esc to close"
    );
}

// ===== the hint =====

#[test]
fn the_hint_says_what_x_does_to_the_highlighted_row() {
    let mut app = open();
    assert_eq!(
        hint(&app, 100),
        "↑/↓ to select · Enter to view · n to start new · Tab to filter · Esc to close",
        "main takes no x"
    );
    highlight(&mut app, "a1");
    assert_eq!(
        hint(&app, 100),
        "↑/↓ to select · Enter to view · x to stop · n to start new · Tab to filter · Esc to close"
    );
    finish(&mut app, "a1", "It is sunny.");
    assert_eq!(
        hint(&app, 100),
        "↑/↓ to select · Enter to view · x to clear · n to start new · Tab to filter · Esc to close"
    );
    let lines = agents_view_lines(&app, 100, TALL);
    let row = &lines[lines.len() - 2];
    assert!(
        row.spans
            .iter()
            .filter(|span| !span.content.trim().is_empty())
            .all(|span| span.style.fg == Some(model_meta_color())),
        "spoken: dim throughout"
    );
}

#[test]
fn a_narrow_hint_gives_up_whole_clauses() {
    let mut app = open();
    highlight(&mut app, "a1");
    let forms = [
        "↑/↓ to select · Enter to view · x to stop · n to start new · Tab to filter · Esc to close",
        "↑/↓ to select · Enter to view · x to stop · n to start new · Esc to close",
        "Enter to view · x to stop · n to start new · Esc to close",
        "Enter to view · x to stop · Esc to close",
        "Enter to view · Esc to close",
        "Esc to close",
    ];
    let mut seen = Vec::new();
    for width in 16u16..=100 {
        let hint = hint(&app, width);
        assert!(forms.contains(&hint.as_str()), "{width}: {hint:?}");
        if seen.last() != Some(&hint) {
            seen.push(hint);
        }
    }
    let widest_first: Vec<String> = forms.iter().rev().map(|f| (*f).to_string()).collect();
    assert_eq!(
        seen, widest_first,
        "each width keeps the widest form that fits"
    );
}

// ===== short terminals =====

#[test]
fn a_short_terminal_sheds_the_detail_then_the_subtitle_then_windows_the_list() {
    let mut app = many(6);
    highlight(&mut app, "a3");
    let whole = texts_at(&app, 100, TALL);
    assert!(whole.iter().any(|t| t.starts_with("    Task: ")));
    let rows = u16::try_from(whole.len()).unwrap();
    let less = texts_at(&app, 100, rows - 1);
    assert!(
        !less.iter().any(|t| t.starts_with("    Task: ")),
        "the detail goes first"
    );
    assert!(less.iter().any(|t| t.starts_with("  Your conversations")));
    let fewer = texts_at(&app, 100, u16::try_from(less.len()).unwrap() - 1);
    assert!(
        !fewer.iter().any(|t| t.starts_with("  Your conversations")),
        "then the subtitle"
    );
    assert!(fewer.iter().any(|t| t.contains("All 7")), "the tabs stay");
    assert_eq!(
        fewer.iter().filter(|t| t.contains("Agent number")).count(),
        6
    );
    // Then the list windows round its highlight, under the title and tabs.
    let windowed = texts_at(&app, 100, 10);
    assert_eq!(windowed.len(), 10, "{windowed:#?}");
    assert!(
        windowed.iter().any(|t| t.contains("All 7")),
        "{windowed:#?}"
    );
    assert!(
        windowed.iter().any(|t| t.contains("❯   ◯ Agent number 3")),
        "{windowed:#?}"
    );
    assert!(
        windowed.iter().any(|t| t.contains("more above")),
        "{windowed:#?}"
    );
    assert!(
        windowed.iter().any(|t| t.contains("more below")),
        "{windowed:#?}"
    );
}

#[test]
fn the_highlighted_row_stays_on_every_page_that_has_rows() {
    let mut app = many(6);
    highlight(&mut app, "a5");
    for height in 2..=40u16 {
        let texts = texts_at(&app, 80, height);
        assert!(
            texts.iter().any(|t| t.contains("❯   ◯ Agent number 5")),
            "{height}: {texts:#?}"
        );
    }
    // One row tall, the title holds the seat alone.
    assert_eq!(texts_at(&app, 80, 1), ["  Agent command center"]);
}

#[test]
fn the_page_never_flows() {
    let app = many(12);
    for height in 1..=40u16 {
        assert!(
            crate::ui::view_flow(&app, 80, height, 1000).is_none(),
            "{height}"
        );
    }
}

// ===== height, paint and cursor =====

#[test]
fn height_is_the_line_count_clamped_to_the_terminal() {
    let app = open();
    let lines = u16::try_from(agents_view_lines(&app, 80, TALL).len()).unwrap();
    assert_eq!(agents_page_height(&app, 80, TALL), Some(lines));
    assert_eq!(agents_page_height(&app, 80, 5), Some(5));
}

#[test]
fn render_paints_the_page_and_seats_the_hidden_cursor_on_the_marker() {
    let mut app = open();
    highlight(&mut app, "a2");
    let height = agents_page_height(&app, 80, TALL).unwrap();
    let mut buf = buffer(80, height);
    render_agents_page(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(painted[0].starts_with('─'), "{painted:#?}");
    assert!(painted_title_wears_the_dress(&buf, 1), "{painted:#?}");
    assert!(!cursor_visible(&app), "no text entry, no cursor");
    let marker = (0..height)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the highlighted row wears the marker");
    assert!(row(&buf, marker, 80).contains("Fetch time in Manila"));
    assert_eq!(
        cursor_position(Rect::new(0, 0, 80, height), &app),
        (2, marker)
    );
}

// ===== the roster's hint =====

#[test]
fn the_rosters_main_row_says_left_opens_the_page() {
    let app = two_agents();
    let lines = agent_list_lines(&app, 100);
    let main = plain(&lines[1]);
    assert!(main.starts_with("  ● main  "), "{main:?}");
    assert!(main.ends_with("← for agents"), "pinned right: {main:?}");
    assert_eq!(cols(&main), 100);
    assert_eq!(
        span_of(&lines[1], "←").style.fg,
        Some(shortcuts_key_color())
    );
    assert_eq!(
        span_of(&lines[1], "for agents").style.fg,
        Some(footer_color())
    );
}

#[test]
fn the_rosters_hint_goes_where_left_would_not_open_the_page() {
    let mut app = two_agents();
    app.input = crate::textarea::TextArea::from_text("a draft");
    assert_eq!(plain(&agent_list_lines(&app, 100)[1]), "  ● main");
    // …and where it has no room beside `main`.
    let app = two_agents();
    assert_eq!(plain(&agent_list_lines(&app, 21)[1]), "  ● main");
    assert!(plain(&agent_list_lines(&app, 22)[1]).ends_with("← for agents"));
}
