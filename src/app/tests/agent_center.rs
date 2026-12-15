//! Live session selection and search (`docs/sessions/agent-center.md`).

use super::*;
use ratatui::crossterm::event::KeyEventKind;

fn session(id: &str, project: &str, status: LiveStatus) -> LiveSession {
    LiveSession {
        id: id.into(),
        conversation: format!("chat-{id}"),
        title: format!("Chat {id}"),
        project: project.into(),
        cwd: format!("{project}/source"),
        branch: Some(format!("branch/{id}")),
        model: format!("model-{id}"),
        prompt: format!("Please inspect {id}"),
        activity: format!("Reading {id}"),
        status,
    }
}

fn sessions() -> Vec<LiveSession> {
    vec![
        session("c", "/docs", LiveStatus::Ready),
        session("a", "/app", LiveStatus::Working),
        session("b", "/app", LiveStatus::NeedsInput),
    ]
}

fn center() -> AgentCenter {
    let mut center = AgentCenter::new("a".into(), "b".into());
    center.update(sessions());
    center
}

fn press(center: &mut AgentCenter, code: KeyCode) -> CenterAction {
    center.on_key(key(code), 2)
}

fn selected(center: &mut AgentCenter, id: &str) {
    assert_eq!(press(center, KeyCode::Enter), CenterAction::Open(id.into()));
}

#[test]
fn opens_the_current_session_and_keeps_it_through_discovery_and_regrouping() {
    let mut center = center();
    selected(&mut center, "b");
    let mut reordered = sessions();
    reordered.reverse();
    reordered[0].project = "/z".into();
    reordered[0].status = LiveStatus::Working;
    center.update(reordered);
    selected(&mut center, "b");
    for _ in 0..4 {
        assert_eq!(center.on_key(ctrl('g'), 2), CenterAction::Stay);
        selected(&mut center, "b");
    }
    assert_eq!(
        press(&mut center, KeyCode::Char('h')),
        CenterAction::Open("a".into())
    );
}

#[test]
fn rows_wrap_and_pages_clamp_even_with_zero_room() {
    let mut center = center();
    press(&mut center, KeyCode::Home);
    selected(&mut center, "a");
    press(&mut center, KeyCode::Up);
    selected(&mut center, "c");
    press(&mut center, KeyCode::Down);
    selected(&mut center, "a");
    press(&mut center, KeyCode::PageDown);
    selected(&mut center, "c");
    center.on_key(key(KeyCode::PageDown), usize::MAX);
    selected(&mut center, "c");
    center.on_key(key(KeyCode::PageUp), 0);
    selected(&mut center, "b");
    press(&mut center, KeyCode::PageUp);
    selected(&mut center, "a");
    press(&mut center, KeyCode::End);
    selected(&mut center, "c");
    center.on_key(ctrl('p'), 2);
    selected(&mut center, "b");
    center.on_key(ctrl('n'), 2);
    selected(&mut center, "c");
}

#[test]
fn tabs_filter_by_live_status_and_allow_home_even_with_no_matches() {
    let mut center = center();
    for id in ["b", "a", "c", "c"] {
        press(&mut center, KeyCode::Tab);
        selected(&mut center, id);
    }
    press(&mut center, KeyCode::BackTab);
    selected(&mut center, "c");
    center.update(vec![session("a", "/app", LiveStatus::Working)]);
    assert_eq!(press(&mut center, KeyCode::Enter), CenterAction::Stay);
    assert_eq!(press(&mut center, KeyCode::Esc), CenterAction::Stay);
    assert_eq!(
        press(&mut center, KeyCode::Char('h')),
        CenterAction::Open("a".into())
    );
    center.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT), 2);
    selected(&mut center, "a");
}

#[test]
fn losing_the_selection_requires_review_before_enter_opens_a_neighbor() {
    let mut center = center();
    let mut fresh = sessions();
    fresh.retain(|r| r.id != "b");
    center.update(fresh.clone());
    center.update(fresh);
    assert_eq!(press(&mut center, KeyCode::Enter), CenterAction::Stay);
    assert!(center.notice.is_some());
    press(&mut center, KeyCode::Esc);
    selected(&mut center, "c");
    center.update(vec![session("a", "/app", LiveStatus::Ready)]);
    assert_eq!(press(&mut center, KeyCode::Enter), CenterAction::Stay);
    press(&mut center, KeyCode::Esc);
    selected(&mut center, "a");
    center.update(Vec::new());
    for key in [KeyCode::Up, KeyCode::Down, KeyCode::End, KeyCode::Enter] {
        assert_eq!(press(&mut center, key), CenterAction::Stay);
    }
}

#[test]
fn searches_all_the_displayed_facts_and_paste_joins_one_line() {
    for query in [
        "CHAT C",
        "/Docs",
        "docs/source",
        "branch/c",
        "model-c",
        "Please\n   inspect\tc",
        "reading C",
    ] {
        let mut center = center();
        center.paste(query);
        selected(&mut center, "c");
        assert_eq!(press(&mut center, KeyCode::Esc), CenterAction::Stay);
        assert_eq!(press(&mut center, KeyCode::Esc), CenterAction::Close);
    }
    let mut center = center();
    press(&mut center, KeyCode::Char('/'));
    for ch in "chat c".chars() {
        assert_eq!(press(&mut center, KeyCode::Char(ch)), CenterAction::Stay);
    }
    selected(&mut center, "c");
    press(&mut center, KeyCode::Char('界'));
    assert_eq!(press(&mut center, KeyCode::Enter), CenterAction::Stay);
    press(&mut center, KeyCode::Backspace);
    selected(&mut center, "c");
    assert_eq!(center.on_key(ctrl('c'), 2), CenterAction::Close);
}

#[test]
fn search_edits_whole_graphemes_and_plain_shortcuts_belong_to_the_query() {
    let mut center = center();
    center.paste("chat 界c");
    press(&mut center, KeyCode::Left);
    press(&mut center, KeyCode::Backspace);
    selected(&mut center, "c");
    press(&mut center, KeyCode::Delete);
    press(&mut center, KeyCode::Char('b'));
    selected(&mut center, "b");
    center.on_key(ctrl('a'), 2);
    press(&mut center, KeyCode::Right);
    assert_eq!(press(&mut center, KeyCode::Char('h')), CenterAction::Stay);
    press(&mut center, KeyCode::Delete);
    selected(&mut center, "b");
    center.on_key(ctrl('e'), 2);
    press(&mut center, KeyCode::Backspace);
    press(&mut center, KeyCode::Char('a'));
    selected(&mut center, "a");
}

#[test]
fn stale_input_cannot_trigger_actions_and_errors_survive_refresh() {
    let mut center = center();
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        let event = KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, kind);
        assert_eq!(center.on_key(event, 2), CenterAction::Stay);
    }
    center.notice = Some("Session closed".into());
    center.update(sessions());
    assert_eq!(center.notice.as_deref(), Some("Session closed"));
    assert_eq!(press(&mut center, KeyCode::Esc), CenterAction::Stay);
    assert!(center.notice.is_none());
    assert_eq!(
        press(&mut center, KeyCode::Char('r')),
        CenterAction::Refresh
    );
    assert_eq!(center.on_key(ctrl('r'), 2), CenterAction::Refresh);
    assert_eq!(press(&mut center, KeyCode::Esc), CenterAction::Close);
}

#[test]
fn a_failed_connection_guards_the_next_chat_from_input_in_flight() {
    let mut center = center();
    center.paste("chat");
    center.notice = Some("Session closed".into());
    for code in [
        KeyCode::Enter,
        KeyCode::Char('/'),
        KeyCode::Char('c'),
        KeyCode::Backspace,
        KeyCode::Down,
    ] {
        assert_eq!(press(&mut center, code), CenterAction::Stay);
        assert!(center.notice.is_some());
    }
    center.paste("stale input");
    assert_eq!(center.search.as_ref().unwrap().text(), "chat");
    assert_eq!(press(&mut center, KeyCode::Enter), CenterAction::Stay);
    assert_eq!(press(&mut center, KeyCode::Esc), CenterAction::Stay);
    selected(&mut center, "b");
    center.notice = Some("Session closed".into());
    assert_eq!(center.on_key(ctrl('r'), 2), CenterAction::Refresh);
    assert!(center.notice.is_none());
    center.notice = Some("Session closed".into());
    assert_eq!(center.on_key(ctrl('c'), 2), CenterAction::Close);
}

#[test]
fn only_an_explicit_escape_cancels_an_attachment_and_returns_to_the_same_query() {
    let mut center = center();
    center.paste("chat b");
    center.connecting = true;
    for code in [
        KeyCode::Enter,
        KeyCode::Down,
        KeyCode::Tab,
        KeyCode::Char('r'),
        KeyCode::Backspace,
    ] {
        assert_eq!(press(&mut center, code), CenterAction::Stay);
        assert!(center.connecting);
    }
    center.paste("in flight");
    assert_eq!(press(&mut center, KeyCode::Esc), CenterAction::Cancel);
    assert!(!center.connecting);
    selected(&mut center, "b");
    center.connecting = true;
    assert_eq!(press(&mut center, KeyCode::Char('h')), CenterAction::Stay);
    assert!(center.connecting);
    assert_eq!(center.on_key(ctrl('c'), 2), CenterAction::Close);
}

#[test]
fn a_read_only_home_starts_on_the_owners_row_before_sorting() {
    // A locked chat has no live row of its own. The boundary offers the
    // holder first, even if another project sorts ahead of it.
    let mut picker = AgentCenter::new("locked".into(), "locked".into());
    picker.update(sessions());
    selected(&mut picker, "c");
    press(&mut picker, KeyCode::Down);
    picker.update(sessions());
    selected(&mut picker, "a");
    assert_eq!(
        press(&mut picker, KeyCode::Char('h')),
        CenterAction::Open("locked".into())
    );
}

#[test]
fn queued_text_can_neither_switch_home_nor_refresh_a_failed_connection() {
    for pending in [true, false] {
        for text in ["hello", "retry", "/agents"] {
            let mut center = AgentCenter::new("home".into(), "remote".into());
            center.connecting = pending;
            if !pending {
                center.notice = Some("Disconnected".into());
            }
            for ch in text.chars() {
                assert_eq!(press(&mut center, KeyCode::Char(ch)), CenterAction::Stay);
            }
            assert_eq!(press(&mut center, KeyCode::Enter), CenterAction::Stay);
            assert!(center.connecting || center.notice.is_some());
        }
    }
}

#[test]
fn a_new_conversation_at_a_known_terminal_is_a_different_target() {
    let mut center = center();
    let mut refreshed = sessions();
    refreshed[2].conversation = "replacement".into();
    center.update(refreshed);
    assert_eq!(press(&mut center, KeyCode::Enter), CenterAction::Stay);
    press(&mut center, KeyCode::Esc);
    selected(&mut center, "b");
}
