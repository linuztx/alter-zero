//! The Agents page and the footer's `← for agents` hint
//! (`docs/sessions/live-sessions.md`).

use std::time::Duration;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::app::{LiveSessionRow, LiveSessionState, LiveSessions};
use crate::permission::PermissionMode;
use crate::ui::sessions_view::{sessions_menu_rows, sessions_view_lines};
use crate::ui::theme::{footer_color, sessions_waiting_color};
use crate::ui::wrap::cols;

fn row(title: Option<&str>, state: LiveSessionState) -> LiveSessionRow {
    LiveSessionRow {
        title: title.map(str::to_string),
        state,
    }
}

/// Three sessions — one working, one waiting on the user, one new — with
/// `current` on screen.
fn three(current: usize) -> LiveSessions {
    LiveSessions {
        rows: vec![
            row(
                Some("fix the flaky login test"),
                LiveSessionState::Working(Duration::from_secs(42)),
            ),
            row(Some("write the migration"), LiveSessionState::Waiting),
            row(None, LiveSessionState::Idle),
        ],
        current,
    }
}

/// An app with session info and the boundary's report of `sessions`.
fn live(sessions: LiveSessions) -> App {
    let mut app = with_session();
    app.set_live_sessions(Some(sessions));
    app
}

/// …with the Agents page open, through the real ← path.
fn open(sessions: LiveSessions) -> App {
    let mut app = live(sessions);
    app.on_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
    assert!(app.sessions_picker.is_some(), "← opened the page");
    app
}

fn texts(app: &App, width: u16) -> Vec<String> {
    sessions_view_lines(app, width).iter().map(plain).collect()
}

fn is_rule(t: &str) -> bool {
    let t = t.trim();
    !t.is_empty() && t.chars().all(|c| c == '─')
}

// ===== the page =====

#[test]
fn closed_builds_nothing() {
    assert!(sessions_view_lines(&live(three(0)), 80).is_empty());
    assert_eq!(sessions_picker_height(&live(three(0)), 80, 200), None);
}

#[test]
fn the_page_is_framed_with_title_blurb_rows_and_hint() {
    let texts = texts(&open(three(0)), 90);
    assert!(is_rule(texts.first().expect("a top rule")), "top rule");
    assert!(is_rule(texts.last().expect("a bottom rule")), "bottom rule");
    for expect in [
        "Agents",
        "keeps working while you are in another",
        "❯ 1. ● fix the flaky login test",
        "  2. ◯ write the migration",
        "  3. ◯ New session",
        "↑↓ navigate  enter switch  n new  x close  esc back",
    ] {
        assert!(
            texts.iter().any(|t| t.contains(expect)),
            "{expect:?} is on the page: {texts:?}"
        );
    }
}

#[test]
fn the_title_wears_the_title_dress() {
    let lines = sessions_view_lines(&open(three(0)), 80);
    let title = lines
        .iter()
        .find(|line| plain(line).trim() == "Agents")
        .expect("the title row");
    assert!(wears_the_title_dress(title), "{title:?}");
}

#[test]
fn each_row_ends_on_its_state_at_the_right_edge() {
    let width = 90;
    let texts = texts(&open(three(0)), width);
    for (title, state) in [
        ("fix the flaky login test", "working 42s"),
        ("write the migration", "waiting for you"),
        ("New session", "idle"),
    ] {
        let line = texts
            .iter()
            .find(|t| t.contains(title))
            .unwrap_or_else(|| panic!("{title:?} has a row: {texts:?}"));
        assert!(line.ends_with(state), "{line:?} ends on {state:?}");
        assert_eq!(
            cols(line),
            usize::from(width) - 2,
            "the state sits flush, one inset from the edge: {line:?}"
        );
    }
}

#[test]
fn the_marks_follow_the_session_on_screen_and_the_highlight() {
    let mut app = open(three(1));
    let texts_now: Vec<String> = texts(&app, 90);
    assert!(
        texts_now
            .iter()
            .any(|t| t.contains("❯ 2. ● write the migration")),
        "the page opens on the session on screen, marked ●: {texts_now:?}"
    );
    assert!(
        texts_now
            .iter()
            .any(|t| t.contains("  1. ◯ fix the flaky login test")),
        "{texts_now:?}"
    );
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let moved = texts(&app, 90);
    assert!(
        moved.iter().any(|t| t.contains("❯ 3. ◯ New session")),
        "the ❯ moves, the ● stays on the session on screen: {moved:?}"
    );
}

#[test]
fn a_long_title_gives_way_before_the_state() {
    let long = "a very long first message that will never fit in a narrow terminal row";
    let mut sessions = three(0);
    sessions.rows[0].title = Some(long.to_string());
    let width = 48;
    let texts = texts(&open(sessions), width);
    let line = texts
        .iter()
        .find(|t| t.contains("1. ●"))
        .expect("the first row");
    assert!(line.contains('…'), "the title was cut: {line:?}");
    assert!(
        line.ends_with("working 42s"),
        "the state survives: {line:?}"
    );
    assert!(cols(line) <= usize::from(width), "{line:?}");
}

#[test]
fn a_waiting_session_says_so_in_the_warning_tone() {
    let lines = sessions_view_lines(&open(three(0)), 90);
    let waiting = lines
        .iter()
        .find(|line| plain(line).contains("write the migration"))
        .expect("the waiting row");
    let state = waiting.spans.last().expect("the state span");
    assert_eq!(state.content, "waiting for you");
    assert_eq!(state.style.fg, Some(sessions_waiting_color()));
}

#[test]
fn the_height_is_the_built_page() {
    let app = open(three(0));
    let rows = sessions_menu_rows(&app, 90);
    assert_eq!(usize::from(rows), sessions_view_lines(&app, 90).len());
    assert!(sessions_picker_height(&app, 90, 200).is_some());
}

// ===== the footer hint =====

#[test]
fn the_footer_offers_left_for_agents_beside_the_mode() {
    let mut app = live(three(0));
    app.set_permission_mode(Some(PermissionMode::Auto));
    let line = footer_line(&app, 120);
    let text = plain(&line);
    assert!(
        text.starts_with("  dummy_model_name · ~/alter-zero"),
        "the left chain keeps its shape: {text}"
    );
    assert!(text.ends_with("← for agents · auto"), "{text}");
    assert_eq!(cols(&text), 120, "flush at the right edge: {text:?}");
    let label = line
        .spans
        .iter()
        .find(|span| span.content == " for agents")
        .expect("the hint's label");
    assert_eq!(label.style.fg, Some(footer_color()), "the label is dim");
}

#[test]
fn without_a_mode_the_hint_sits_flush_on_its_own() {
    let app = live(three(0));
    let text = plain(&footer_line(&app, 100));
    assert!(text.ends_with("← for agents"), "{text}");
    assert_eq!(cols(&text), 100, "{text:?}");
}

#[test]
fn the_hint_is_dropped_before_it_would_cut_the_chain() {
    // Wide enough for the chain and the mode, not for the hint as well: the
    // hint goes and nothing that was there before it is cut.
    let mut app = live(three(0));
    app.set_permission_mode(Some(PermissionMode::Auto));
    let text = plain(&footer_line(&app, 44));
    assert!(!text.contains("for agents"), "{text}");
    assert!(!text.contains('…'), "the chain is whole: {text}");
    assert!(text.ends_with("auto"), "{text}");
}

#[test]
fn no_hint_without_live_sessions_or_with_a_draft() {
    let mut app = with_session();
    app.set_permission_mode(Some(PermissionMode::Auto));
    assert!(!plain(&footer_line(&app, 120)).contains("for agents"));

    let mut app = live(three(0));
    app.on_key(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE));
    assert!(
        !plain(&footer_line(&app, 120)).contains("for agents"),
        "← moves the cursor in a draft, so the footer does not offer it"
    );
}
