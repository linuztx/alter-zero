//! The agents overview page (`docs/agents/agents-overview.md`).

use super::*;
use crate::stream::{StreamEvent, TokenUsage};
use crate::ui::agents_overview_view::{agents_overview_lines, agents_overview_rows};
use crate::ui::layout::strip_above_rows;
use crate::ui::theme::{
    menu_selected_color, model_meta_color, tool_dim_color, tool_fail_color, tool_ok_color,
    tool_output_color,
};
use crate::ui::view_flow_signature;
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Rows enough for the whole page.
const TALL: u16 = 200;

/// The main session mid-turn with two subagents, 48s and 52s in.
fn app_with_agents() -> App {
    let mut app = with_session();
    app.begin_stream();
    app.start_agent_group(
        false,
        &[
            spec("a1", "Fetch Warsaw weather", false),
            spec("a2", "Fetch Manila weather", false),
        ],
    );
    app.set_agent_runtime("a1", Duration::from_secs(48));
    app.set_agent_runtime("a2", Duration::from_secs(52));
    app
}

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// `app` with the page opened the way the user opens it: ← on the empty
/// composer.
fn opened(mut app: App) -> App {
    press(&mut app, KeyCode::Left);
    assert!(app.agents_overview.is_some(), "← opened the page");
    app
}

fn open_app() -> App {
    opened(app_with_agents())
}

/// a1 at work: a running `bash` call, 16.5k tokens spent.
fn busy(app: &mut App) {
    app.apply_agent_event(
        "a1",
        &StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "curl -s 'wttr.in/Warsaw?format=3'".into(),
            detail: None,
            arguments: None,
        },
    );
    app.apply_agent_event(
        "a1",
        &StreamEvent::Usage(TokenUsage {
            input: 16_000,
            output: 500,
            ..TokenUsage::default()
        }),
    );
}

/// The page's rows as text, each without the padding a cell carries.
fn texts(app: &App, width: u16, height: u16) -> Vec<String> {
    agents_overview_lines(app, width, height)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

fn owned(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| (*row).to_string()).collect()
}

fn rule(width: u16) -> String {
    "─".repeat(usize::from(width))
}

/// The page's line whose text contains `needle`.
fn line_with<'a>(lines: &'a [Line<'static>], needle: &str) -> &'a Line<'static> {
    lines
        .iter()
        .find(|line| plain(line).contains(needle))
        .unwrap_or_else(|| {
            let texts: Vec<String> = lines.iter().map(plain).collect();
            panic!("{needle:?} is on the page: {texts:#?}")
        })
}

/// The span of `line` whose text contains `needle`.
fn span_with<'a>(line: &'a Line<'static>, needle: &str) -> &'a Span<'static> {
    line.spans
        .iter()
        .find(|span| span.content.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} is a span of {line:?}"))
}

const HINT_MAIN: &str = "  ↑/↓ to select · Enter to switch · Esc to close";
const HINT_RUNNING: &str = "  ↑/↓ to select · Enter to switch · x to stop · Esc to close";
const HINT_SETTLED: &str = "  ↑/↓ to select · Enter to switch · x to clear · Esc to close";

// ===== the page =====

#[test]
fn closed_builds_nothing() {
    let app = app_with_agents();
    assert!(agents_overview_lines(&app, 80, TALL).is_empty());
    assert_eq!(agents_overview_height(&app, 80, TALL), None);
}

#[test]
fn the_title_wears_the_title_dress() {
    let lines = agents_overview_lines(&open_app(), 80, TALL);
    let title = line_with(&lines, "Agents");
    assert!(wears_the_title_dress(title), "{title:?}");
}

#[test]
fn the_page_lists_main_then_each_agent_with_what_it_is_doing() {
    // The frame, the title over its count, one two-row entry per session —
    // main first, then the agents in launch order — the Alt+←/→ line and
    // the hint. An entry is the footer roster's row over the live tree's
    // `⎿` row, so the page reads as the roster drawn out. Main was in view
    // and nothing was remembered, so the `❯` opens on it.
    assert_eq!(
        texts(&open_app(), 80, TALL),
        owned(&[
            &rule(80),
            "  Agents",
            "  2 agents · 2 running",
            "",
            "  ❯ ● main",
            "      ⎿  Working…",
            "    ◯ general-purpose  Fetch Warsaw weather 48s",
            "      ⎿  Initializing…",
            "    ◯ general-purpose  Fetch Manila weather 52s",
            "      ⎿  Initializing…",
            "",
            "  Alt+← / Alt+→ step through these sessions from the composer.",
            "",
            HINT_MAIN,
            &rule(80),
        ])
    );
}

#[test]
fn a_busy_agent_shows_its_activity_its_clock_and_its_tokens() {
    // The roster's counters on its row, the live tree's activity under it.
    let mut app = open_app();
    busy(&mut app);
    let texts = texts(&app, 100, TALL);
    for expect in [
        "    ◯ general-purpose  Fetch Warsaw weather 48s · ↓ 16.5k tokens",
        "      ⎿  Bash: curl -s 'wttr.in/Warsaw?format=3'",
    ] {
        assert!(texts.contains(&expect.into()), "{expect:?}: {texts:#?}");
    }
}

#[test]
fn main_reads_ready_while_its_turn_is_idle() {
    // Background agents outlive the turn that launched them; main is then
    // waiting on the user.
    let mut app = with_session();
    app.start_agent_group(true, &[spec("a1", "Fetch Warsaw weather", true)]);
    let texts = texts(&opened(app), 80, TALL);
    assert!(texts.contains(&"      ⎿  Ready".into()), "{texts:#?}");
    assert!(
        texts.contains(&"  1 agent · 1 running".into()),
        "{texts:#?}"
    );
}

#[test]
fn the_session_in_view_wears_the_filled_bullet() {
    // Inside a1's session view the filled `●` is a1's and main demotes to
    // the ring — the roster's rule — and the page opens on a1.
    let mut app = app_with_agents();
    app.open_agent_view("a1");
    let texts = texts(&opened(app), 80, TALL);
    for expect in [
        "    ◯ main",
        "  ❯ ● general-purpose  Fetch Warsaw weather 48s",
        "    ◯ general-purpose  Fetch Manila weather 52s",
    ] {
        assert!(texts.contains(&expect.into()), "{expect:?}: {texts:#?}");
    }
}

#[test]
fn the_selection_and_the_session_in_view_wear_the_rosters_colours() {
    // The `❯` and the accent mark the selection; the session in view is
    // bold, in the bright ink once the selection leaves it; the rest is dim.
    let mut app = open_app();
    let lines = agents_overview_lines(&app, 80, TALL);
    let main = line_with(&lines, "● main");
    assert_eq!(span_with(main, "❯").style.fg, Some(menu_selected_color()));
    let label = span_with(main, "main");
    assert_eq!(label.style.fg, Some(menu_selected_color()));
    assert!(
        label.style.add_modifier.contains(Modifier::BOLD),
        "{main:?}"
    );
    let warsaw = line_with(&lines, "Fetch Warsaw weather");
    assert_eq!(
        span_with(warsaw, "Fetch Warsaw").style.fg,
        Some(tool_dim_color())
    );

    press(&mut app, KeyCode::Down);
    let lines = agents_overview_lines(&app, 80, TALL);
    let main = line_with(&lines, "● main");
    assert!(!plain(main).contains('❯'), "{main:?}");
    let label = span_with(main, "main");
    assert_eq!(label.style.fg, Some(tool_output_color()));
    assert!(
        label.style.add_modifier.contains(Modifier::BOLD),
        "{main:?}"
    );
    let warsaw = line_with(&lines, "Fetch Warsaw weather");
    assert_eq!(span_with(warsaw, "❯").style.fg, Some(menu_selected_color()));
    assert_eq!(
        span_with(warsaw, "Fetch Warsaw").style.fg,
        Some(menu_selected_color())
    );
    // What a session is doing is dim, whichever row is selected.
    for needle in ["⎿  Working…", "⎿  Initializing…"] {
        let row = line_with(&lines, needle);
        for span in row.spans.iter().filter(|s| !s.content.trim().is_empty()) {
            assert_eq!(span.style.fg, Some(tool_dim_color()), "{row:?}");
        }
    }
}

#[test]
fn a_settled_agent_wears_the_rosters_bullet_over_the_live_trees_status() {
    // The roster's bullet turns green for done and red for a stop; the
    // live tree's status row under it stays dim for done and turns red for
    // a stop; and the count stops calling either running.
    let mut app = app_with_agents();
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    app.stop_agent("a2");
    let app = opened(app);
    let lines = agents_overview_lines(&app, 80, TALL);
    let texts: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    for expect in ["  2 agents", "      ⎿  Done", "      ⎿  Interrupted"] {
        assert!(texts.contains(&expect.into()), "{expect:?}: {texts:#?}");
    }
    let done = line_with(&lines, "⎿  Done");
    assert_eq!(span_with(done, "Done").style.fg, Some(tool_dim_color()));
    let warsaw = line_with(&lines, "Fetch Warsaw weather");
    assert_eq!(span_with(warsaw, "◯").style.fg, Some(tool_ok_color()));
    let stopped = line_with(&lines, "⎿  Interrupted");
    assert_eq!(
        span_with(stopped, "Interrupted").style.fg,
        Some(tool_fail_color())
    );
    let manila = line_with(&lines, "Fetch Manila weather");
    assert_eq!(span_with(manila, "◯").style.fg, Some(tool_fail_color()));
}

#[test]
fn the_hint_follows_the_selection() {
    // Main has nothing to stop; a running agent offers `x to stop`, a
    // settled one `x to clear` — the roster's grammar.
    let mut app = app_with_agents();
    app.apply_agent_event("a2", &StreamEvent::StreamDone);
    let mut app = opened(app);
    let hint = |app: &App| {
        let texts = texts(app, 80, TALL);
        texts[texts.len() - 2].clone()
    };
    assert_eq!(hint(&app), HINT_MAIN);
    press(&mut app, KeyCode::Down);
    assert_eq!(hint(&app), HINT_RUNNING);
    press(&mut app, KeyCode::Down);
    assert_eq!(hint(&app), HINT_SETTLED);
    // The hint and the Alt line are dim.
    let lines = agents_overview_lines(&app, 80, TALL);
    for needle in ["Enter to switch", "Alt+←"] {
        let row = line_with(&lines, needle);
        for span in row.spans.iter().filter(|s| !s.content.trim().is_empty()) {
            assert_eq!(span.style.fg, Some(model_meta_color()), "{row:?}");
        }
    }
}

#[test]
fn a_narrow_page_cuts_the_description_and_keeps_the_counters_whole() {
    // The roster's rule: the `{type}  {description}` gives way, the clock
    // and the tokens never do; the activity row under it is clipped.
    let mut app = open_app();
    busy(&mut app);
    for width in [40u16, 50, 60] {
        let texts = texts(&app, width, TALL);
        let entry = texts
            .iter()
            .find(|t| t.ends_with(" 48s · ↓ 16.5k tokens"))
            .unwrap_or_else(|| panic!("{width}: a1's entry: {texts:#?}"));
        assert!(
            entry.starts_with("    ◯ general-") && entry.contains('…'),
            "{width}: the description gave way: {entry:?}"
        );
        let activity = texts
            .iter()
            .find(|t| t.starts_with("      ⎿  Bash:"))
            .unwrap_or_else(|| panic!("{width}: the activity row: {texts:#?}"));
        assert!(
            cols(activity) <= usize::from(width),
            "{width}: {activity:?}"
        );
    }
}

#[test]
fn the_page_never_exceeds_the_width() {
    let mut app = open_app();
    busy(&mut app);
    for width in [8u16, 12, 20, 24, 40, 60, 80, 120] {
        for selected in 0..3 {
            for height in [5u16, 8, 10, 13, TALL] {
                for line in agents_overview_lines(&app, width, height) {
                    assert!(
                        cols(&plain(&line)) <= usize::from(width),
                        "{width}x{height} on {selected}: {:?} overflows",
                        plain(&line)
                    );
                }
            }
            press(&mut app, KeyCode::Down);
        }
    }
}

#[test]
fn no_page_stacks_two_blank_rows_or_pads_its_frame() {
    let app = open_app();
    for width in [30u16, 80] {
        for height in [5u16, 6, 8, 10, 13, 14, 15, TALL] {
            let lines = agents_overview_lines(&app, width, height);
            let texts: Vec<String> = lines
                .iter()
                .map(|l| plain(l).trim_end().to_string())
                .collect();
            for pair in texts.windows(2) {
                assert!(
                    !(pair[0].is_empty() && pair[1].is_empty()),
                    "{width}x{height} stacked two blank rows: {texts:#?}"
                );
            }
            assert_frame_hugs_content(&format!("{width}x{height}"), &lines);
        }
    }
}

#[test]
fn at_most_six_sessions_show_windowed_around_the_selection() {
    let mut app = with_session();
    app.begin_stream();
    let specs: Vec<_> = (1..=8)
        .map(|i| spec(&format!("a{i}"), &format!("Task {i}"), false))
        .collect();
    app.start_agent_group(false, &specs);
    let mut app = opened(app);
    let entries = |app: &App| -> Vec<String> {
        texts(app, 80, TALL)
            .into_iter()
            .filter(|t| t.ends_with(" main") || t.contains("Task "))
            .collect()
    };
    let shown = entries(&app);
    assert_eq!(shown.len(), 6, "six of the nine sessions: {shown:#?}");
    assert_eq!(shown[0], "  ❯ ● main");
    assert!(
        texts(&app, 80, TALL).contains(&"  8 agents · 8 running".into()),
        "the count says how many there are"
    );
    // The window rides the selection to the end of the list.
    press(&mut app, KeyCode::End);
    let shown = entries(&app);
    assert_eq!(shown.len(), 6, "{shown:#?}");
    assert_eq!(shown[5], "  ❯ ◯ general-purpose  Task 8 0s");
    assert!(
        !shown.iter().any(|t| t.ends_with(" main")),
        "main scrolled out: {shown:#?}"
    );
}

#[test]
fn height_is_the_line_count_under_the_strip_clamped_to_the_terminal() {
    let app = open_app();
    let page = u16::try_from(agents_overview_lines(&app, 80, TALL).len()).unwrap();
    assert_eq!(agents_overview_rows(&app, 80, TALL), page);
    assert_eq!(
        agents_overview_height(&app, 80, TALL),
        Some(strip_above_rows(&app, 80) + page),
        "the running turn keeps its strip above the page"
    );
    assert_eq!(agents_overview_height(&app, 80, 6), Some(6), "clamped");
}

#[test]
fn a_short_terminal_sheds_rows_before_the_page_would_flow() {
    // What yields first is what a switch doesn't need: the Alt+←/→ line,
    // then each session's activity row, then every session but the
    // highlighted one, then the title.
    let mut app = open_app();
    press(&mut app, KeyCode::Down);
    assert_eq!(texts(&app, 80, TALL).len(), 15, "the whole page");
    let no_cycle = texts(&app, 80, 14);
    assert_eq!(no_cycle.len(), 13, "{no_cycle:#?}");
    assert!(
        !no_cycle.iter().any(|t| t.contains("Alt+←")),
        "{no_cycle:#?}"
    );
    assert!(
        no_cycle.contains(&"      ⎿  Initializing…".into()),
        "{no_cycle:#?}"
    );
    assert_eq!(
        texts(&app, 80, 12),
        owned(&[
            &rule(80),
            "  Agents",
            "  2 agents · 2 running",
            "",
            "    ● main",
            "  ❯ ◯ general-purpose  Fetch Warsaw weather 48s",
            "    ◯ general-purpose  Fetch Manila weather 52s",
            "",
            HINT_RUNNING,
            &rule(80),
        ])
    );
    assert_eq!(
        texts(&app, 80, 9),
        owned(&[
            &rule(80),
            "  Agents",
            "  2 agents · 2 running",
            "",
            "  ❯ ◯ general-purpose  Fetch Warsaw weather 48s",
            "",
            HINT_RUNNING,
            &rule(80),
        ])
    );
    assert_eq!(
        texts(&app, 80, 7),
        owned(&[
            &rule(80),
            "  ❯ ◯ general-purpose  Fetch Warsaw weather 48s",
            "",
            HINT_RUNNING,
            &rule(80),
        ])
    );
    // Down to five rows every page fits, so nothing flows.
    for height in 5..=20 {
        assert!(
            crate::ui::view_flow(&app, 80, height, 1000).is_none(),
            "{height} rows"
        );
    }
}

#[test]
fn below_its_last_rung_the_page_flows_its_top() {
    let mut app = open_app();
    press(&mut app, KeyCode::Down);
    let flow = crate::ui::view_flow(&app, 80, 4, 1000).expect("five rows on four flow");
    assert_eq!(
        flow.lines.iter().map(plain).collect::<Vec<_>>(),
        vec![rule(80)],
        "the top rule flows"
    );
}

#[test]
fn a_flowing_page_is_signed_on_its_sessions_not_on_its_ticking_rows() {
    // Below its last rung the page flows its top, and the roster's rows in
    // it tick — every agent's clock and tokens — so the flow is signed on
    // the selection and the sessions, never on the rows: a tick must not
    // purge-rebuild the screen, while a move re-flows it.
    let mut app = open_app();
    press(&mut app, KeyCode::Down);
    let sign = |app: &App| view_flow_signature(app, 80, 3, usize::MAX);
    let before = sign(&app).expect("five rows on three flow");
    app.set_agent_runtime("a1", Duration::from_secs(49));
    busy(&mut app);
    assert_eq!(sign(&app), Some(before), "a tick keeps the flow");
    press(&mut app, KeyCode::Down);
    assert_ne!(sign(&app), Some(before), "a move re-signs it");
}

#[test]
fn render_paints_the_page_and_the_cursor_hides_seated_on_the_marker() {
    let mut app = open_app();
    let height = agents_overview_rows(&app, 80, TALL);
    let mut buf = buffer(80, height);
    render_agents_overview(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(painted[0].starts_with('─'), "{painted:#?}");
    assert!(
        painted.iter().any(|r| r.contains("Fetch Manila weather")),
        "{painted:#?}"
    );
    // No text entry anywhere: no hardware cursor, its seat on the `❯`.
    assert!(!cursor_visible(&app));
    let area = Rect::new(0, 0, 80, height);
    let marker = |buf: &Buffer| {
        (0..height)
            .find(|&y| row(buf, y, 80).trim_start().starts_with('❯'))
            .expect("the selection wears the marker")
    };
    let first = marker(&buf);
    assert_eq!(cursor_position(area, &app), (2, first));
    // …and it follows the selection, an entry (two rows) down.
    press(&mut app, KeyCode::Down);
    let mut buf = buffer(80, height);
    render_agents_overview(buf.area, &mut buf, &app);
    let second = marker(&buf);
    assert_eq!(second, first + 2);
    assert_eq!(cursor_position(area, &app), (2, second));
}

#[test]
fn the_page_replaces_the_composer_and_keeps_the_strip_above() {
    // The running turn keeps its rows above the page; the footer and the
    // roster under the composer are not drawn while it is open.
    let app = open_app();
    let height = agents_overview_height(&app, 80, 40).expect("open");
    let page = usize::from(agents_overview_rows(&app, 80, 40));
    let area = Rect::new(0, 0, 80, height);
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    let top = painted.len() - page;
    assert!(painted[top].starts_with('─'), "{painted:#?}");
    assert!(painted[top + 1].contains("Agents"), "{painted:#?}");
    assert!(
        painted[..top].iter().any(|r| !r.trim().is_empty()),
        "the strip is above the page: {painted:#?}"
    );
    assert!(
        !painted.iter().any(|r| r.contains("dummy_model_name")),
        "no footer under the page: {painted:#?}"
    );
}
