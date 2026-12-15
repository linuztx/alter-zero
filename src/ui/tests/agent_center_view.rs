//! The live session picker's rows and responsive details (`docs/sessions/agent-center.md`).

use super::*;
use crate::app::{AgentCenter, CenterAction, LiveSession, LiveStatus, Theme};
use crate::ui::theme::{
    error_color, menu_selected_color, resume_focus_bg, resume_selected_bg, status_retry_color,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn session(id: &str, title: &str, status: LiveStatus) -> LiveSession {
    LiveSession {
        id: id.into(),
        conversation: format!("chat-{id}"),
        title: title.into(),
        project: "~/studio".into(),
        cwd: "~/studio/web".into(),
        branch: Some("feat/session-switching".into()),
        model: "demo model".into(),
        prompt: "Check all the builds".into(),
        activity: "Waiting for approval".into(),
        status,
    }
}

fn center() -> AgentCenter {
    let mut center = AgentCenter::new("a".into(), "b".into());
    let mut other = session("c", "Publish changes", LiveStatus::Ready);
    other.project = "~/tools".into();
    center.update(vec![
        other,
        session("b", "Check tests", LiveStatus::NeedsInput),
        session("a", "Build app", LiveStatus::Working),
    ]);
    center
}

fn render(center: &AgentCenter, width: u16, height: u16) -> Buffer {
    let mut buf = buffer(width, height);
    render_agent_center(buf.area, &mut buf, center);
    buf
}

fn rows(buf: &Buffer) -> Vec<String> {
    (0..buf.area.height)
        .map(|y| row(buf, y, buf.area.width).trim_end().to_string())
        .collect()
}

fn press(center: &mut AgentCenter, code: KeyCode) -> CenterAction {
    center.on_key(KeyEvent::new(code, KeyModifiers::NONE), 2)
}

#[test]
fn shared_screen_pins_a_way_back_without_cutting_the_live_mark() {
    let mut remote = session("abc123456789", "Check tests", LiveStatus::Ready);
    let full = agent_mirror_header(&remote, 80);
    let text = plain(&full);
    assert!(
        text.starts_with("  ● Live · Check tests · ~/studio"),
        "{text:?}"
    );
    assert!(text.ends_with("ctrl+g agents"), "{text:?}");
    for span in ["ctrl+g", "● ", "Live"] {
        let ink = full.spans.iter().find(|s| s.content == span).unwrap();
        assert_eq!(ink.style.fg, Some(menu_selected_color()));
    }
    remote.title = "界👨‍👩‍👧".repeat(40);
    for width in 0..=130 {
        let text = plain(&agent_mirror_header(&remote, width));
        assert!(
            crate::ui::wrap::cols(&text) <= usize::from(width),
            "{width} {text:?}"
        );
        if width >= 24 {
            assert!(
                text.contains("● Live") && text.ends_with("ctrl+g agents"),
                "{width} {text:?}"
            );
        }
    }
    remote.title = String::new();
    assert!(plain(&agent_mirror_header(&remote, 48)).contains("New chat · abc123"));
}

#[test]
fn wide_center_groups_live_sessions_and_hangs_details_beside_the_list() {
    let buf = render(&center(), 120, 24);
    let rows = rows(&buf);
    assert!(rows[0].starts_with("  Agent command center"), "{rows:#?}");
    assert!(buf[(2, 0)].modifier.contains(Modifier::BOLD));
    let screen = rows.join("\n");
    for text in [
        "Group: Project",
        "All 3",
        "Needs you 1",
        "Working 1",
        "Ready 1",
        "~/studio  2",
        "~/tools  1",
        "› ● Check tests",
        "● Build app",
        "○ Publish changes",
        "Needs input",
        "Current",
        "Home",
        "Session details",
        "demo model",
        "feat/session-switching",
        "~/studio/web",
        "Waiting for approval",
        "Check all the builds",
        "2 / 3",
        "enter open",
        "esc back",
        "h home",
        "/ search",
        "filter",
        "ctrl+g",
        "refresh",
    ] {
        assert!(screen.contains(text), "missing {text} in {screen}");
    }
    assert!(
        rows.iter().any(|row| row.contains("│ Session details")),
        "{screen}"
    );
}

#[test]
fn tint_stops_at_the_list_and_the_attention_bullet_uses_the_warning_role() {
    for theme in [Theme::Mocha, Theme::Latte, Theme::Ansi] {
        with_theme(theme, || {
            let buf = render(&center(), 120, 24);
            let lines = rows(&buf);
            let y = lines
                .iter()
                .position(|row| row.contains("› ● Check tests"))
                .unwrap() as u16;
            for x in [2, 4, 6, 50] {
                assert_eq!(buf[(x, y)].bg, resume_selected_bg(), "{lines:#?}");
            }
            assert_ne!(buf[(90, y)].bg, resume_selected_bg());
            assert_eq!(buf[(4, y)].fg, status_retry_color());
            assert_eq!(buf[(6, y)].fg, menu_selected_color());
            assert!(buf[(6, y)].modifier.contains(Modifier::BOLD));
            assert_eq!(buf[(3, 1)].bg, resume_focus_bg());
        });
    }
}

#[test]
fn narrow_center_keeps_status_and_can_tell_fresh_chats_apart() {
    let mut center = AgentCenter::new("a1234567".into(), "b7654321".into());
    center.update(vec![
        session("a1234567", "", LiveStatus::Working),
        session("b7654321", "New chat", LiveStatus::Ready),
        session("c1234567", "New chat", LiveStatus::NeedsInput),
    ]);
    let narrow = rows(&render(&center, 40, 16)).join("\n");
    assert!(!narrow.contains("Session details"), "{narrow}");
    for text in [
        "a12345",
        "b76543",
        "c12345",
        "› ○ New chat",
        "Working",
        "Ready",
        "Needs input",
        "enter open",
        "esc back",
    ] {
        assert!(narrow.contains(text), "missing {text} in {narrow}");
    }
}

#[test]
fn single_column_uses_spare_rows_for_the_selection_without_hiding_other_sessions() {
    let mut center = center();
    let screen = rows(&render(&center, 80, 24)).join("\n");
    for text in [
        "demo model",
        "~/studio/web",
        "feat/session-switching",
        "Waiting for approval",
        "Check all the builds",
    ] {
        assert!(screen.contains(text), "missing {text} in {screen}");
    }
    let short = rows(&render(&center, 80, 10)).join("\n");
    assert!(short.contains("Publish changes"), "{short}");
    assert!(!short.contains("demo model"), "{short}");

    press(&mut center, KeyCode::Down);
    let mut changed = session("c", "New work", LiveStatus::Ready);
    changed.activity = "Deployed staging".into();
    center.update(vec![changed]);
    let changed = rows(&render(&center, 64, 16)).join("\n");
    assert!(changed.contains("Deployed staging"), "{changed}");
}

#[test]
fn narrow_filters_keep_the_chosen_tab_and_as_many_neighbors_as_fit() {
    let mut center = center();
    let tabs = rows(&render(&center, 40, 16))[1].clone();
    assert!(
        tabs.contains("All 3") && tabs.contains("Working 1"),
        "{tabs}"
    );
    press(&mut center, KeyCode::BackTab);
    let tabs = rows(&render(&center, 40, 16))[1].clone();
    assert!(
        tabs.contains("Working 1") && tabs.contains("Ready 1"),
        "{tabs}"
    );
}

#[test]
fn a_duplicate_titles_identifier_survives_truncation() {
    let mut center = AgentCenter::new("a1234567".into(), "b7654321".into());
    let title = "Task 界".repeat(20);
    center.update(vec![
        session("a1234567", &title, LiveStatus::Working),
        session("b7654321", &title, LiveStatus::Working),
    ]);
    for width in [24, 60, 100] {
        let text = rows(&render(&center, width, 16)).join("\n");
        assert!(text.contains("a12345") && text.contains("b76543"), "{text}");
    }
}

#[test]
fn filters_search_and_errors_are_contextual_and_control_free() {
    let mut center = center();
    press(&mut center, KeyCode::Tab);
    let filtered = rows(&render(&center, 96, 24)).join("\n");
    assert!(filtered.contains("Check tests"));
    assert!(!filtered.contains("Publish changes"));
    center.paste("Missing\u{1b} query");
    let empty = rows(&render(&center, 80, 16)).join("\n");
    assert!(empty.contains("Search"), "{empty}");
    assert!(empty.contains("No matching sessions"), "{empty}");
    assert!(!empty.contains("enter open"), "{empty}");
    assert!(!empty.contains('\u{1b}'));
    center.notice = Some("Session closed — try again".into());
    let buf = render(&center, 80, 16);
    let notice = rows(&buf).join("\n");
    for hint in ["esc dismiss", "ctrl+c back", "ctrl+r refresh"] {
        assert!(notice.contains(hint), "missing {hint} in {notice}");
    }
    assert!(
        !notice.contains("enter open") && !notice.contains("/ search"),
        "{notice}"
    );
    let y = rows(&buf)
        .iter()
        .position(|row| row.contains("Session closed"))
        .unwrap() as u16;
    assert_eq!(buf[(2, y)].fg, error_color());
    press(&mut center, KeyCode::Esc);
    assert!(
        rows(&render(&center, 80, 16))
            .join("\n")
            .contains("Missing")
    );
}

#[test]
fn notice_hides_the_open_action_even_when_home_is_selected() {
    let mut center = center();
    center.notice = Some("Connection lost".into());
    let notice = rows(&render(&center, 80, 16)).join("\n");
    assert!(notice.contains("esc dismiss"), "{notice}");
    assert!(
        !notice.contains("enter open") && !notice.contains("/ search"),
        "{notice}"
    );
}

#[test]
fn connecting_is_a_pending_action_with_only_the_allowed_keys() {
    let mut center = center();
    center.connecting = true;
    let buf = render(&center, 80, 16);
    let lines = rows(&buf);
    let y = lines
        .iter()
        .position(|row| row.contains("Connecting…"))
        .expect("show progress");
    assert_ne!(buf[(2, y as u16)].fg, error_color());
    let text = lines.join("\n");
    for hint in ["esc cancel", "ctrl+c back"] {
        assert!(text.contains(hint), "{text}");
    }
    for hint in [
        "enter open",
        "/ search",
        "refresh",
        "move",
        "filter",
        "group",
    ] {
        assert!(!text.contains(hint), "{text}");
    }
}

#[test]
fn search_window_exposes_the_grapheme_under_the_caret() {
    let mut center = center();
    center.paste("An extremely long query ending with 界z");
    press(&mut center, KeyCode::Left);
    press(&mut center, KeyCode::Left);
    for width in [24, 80] {
        let buf = render(&center, width, 16);
        let caret = buf
            .area
            .positions()
            .find(|&pos| buf[pos].symbol() == "界")
            .expect("the whole grapheme fits");
        assert_eq!(buf[caret].bg, resume_focus_bg(), "{:#?}", rows(&buf));
    }
}

#[test]
fn page_size_tracks_whole_visible_rows_and_selection_never_disappears() {
    let mut center = AgentCenter::new("00".into(), "12".into());
    center.update(
        (0..24)
            .map(|n| {
                let mut session = session(
                    &format!("{n:02}"),
                    &format!("Task {n:02}"),
                    LiveStatus::Working,
                );
                session.project = format!("/repo/{}", n / 3);
                session
            })
            .collect(),
    );
    for width in [32, 80, 96, 140] {
        for height in 1..=30 {
            let buf = render(&center, width, height);
            let lines = rows(&buf);
            assert!(
                lines.iter().any(|row| row.contains("› ● Task 12")),
                "{width}×{height}: {lines:#?}"
            );
            let shown = lines.iter().filter(|row| row.contains("● Task ")).count();
            assert_eq!(
                agent_center_page(buf.area, &center),
                shown,
                "{width}×{height}: {lines:#?}"
            );
        }
    }
    for width in [0, 1, 3, 6, 10, 17] {
        for height in 0..=12 {
            let buf = render(&center, width, height);
            assert!(agent_center_page(buf.area, &center) >= 1);
        }
    }
}

#[test]
fn notices_and_metadata_do_not_spill_over_an_inset_or_send_terminal_controls() {
    let mut center = AgentCenter::new("a".into(), "a".into());
    let mut row = session("a", "界".repeat(120).as_str(), LiveStatus::Ready);
    row.project = "/p\u{1b}[0m\n".into();
    row.activity = "\u{9b}[2J literal".into();
    center.update(vec![row]);
    let mut buf = buffer(121, 24);
    let area = Rect::new(3, 2, 112, 19);
    render_agent_center(area, &mut buf, &center);
    for pos in buf.area.positions() {
        let cell = &buf[pos];
        if !area.contains(pos) {
            assert_eq!(cell.symbol(), " ");
        }
        assert!(!cell.symbol().chars().any(char::is_control));
    }
    let text = rows(&buf).join("\n");
    assert!(text.contains('…') && text.contains('界'), "{text}");
}

#[test]
fn a_search_for_a_live_owner_can_finish_without_any_candidates() {
    let mut picker = AgentCenter::new("locked".into(), "locked".into());
    assert!(
        rows(&render(&picker, 80, 15))
            .join("\n")
            .contains("Finding live sessions…")
    );
    picker.update(Vec::new());
    let view = rows(&render(&picker, 80, 15)).join("\n");
    assert!(view.contains("No live sessions · r to refresh"), "{view}");
    assert!(!view.contains("enter open"));
}
