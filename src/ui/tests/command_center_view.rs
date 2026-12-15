//! The command center pager, sibling to the /resume picker
//! (`docs/sessions/command-center.md`).

use super::*;
use crate::command_center::{CommandCenter, LiveSession, LiveStatus};
use crate::ui::theme::{
    menu_dim_color, menu_selected_color, resume_focus_bg, resume_selected_bg, status_retry_color,
};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn session(pid: u32, title: &str, status: LiveStatus) -> LiveSession {
    LiveSession {
        id: pid.to_string(),
        title: title.into(),
        pid,
        status,
        cwd: "~/repo".into(),
        model: "example-model".into(),
        detail: "Reviewing changes".into(),
        prompt: "Check the new parser".into(),
    }
}

fn agents(current: &str) -> CommandCenter {
    let mut center = CommandCenter::new("11".into(), current.into());
    let mut waiting = session(33, "Lint", LiveStatus::NeedsInput);
    waiting.cwd = "~/tools".into();
    center.refresh(vec![
        waiting,
        session(11, "Dashboard", LiveStatus::Ready),
        session(22, "Parser", LiveStatus::Working),
    ]);
    center
}

fn render(center: &CommandCenter, width: u16, height: u16) -> Buffer {
    let mut buf = buffer(width, height);
    render_command_center(buf.area, &mut buf, center);
    buf
}

fn screen(buf: &Buffer) -> String {
    (0..buf.area.height)
        .map(|y| row(buf, y, buf.area.width).trim_end().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_pager_groups_sessions_and_keeps_current_distinct_from_home_and_selection() {
    let mut center = agents("22");
    center.on_key(KeyCode::End.into());
    let buf = render(&center, 112, 24);
    let text = screen(&buf);
    assert_eq!(
        text.lines().next(),
        Some("  Agent command center"),
        "{text}"
    );
    assert!(painted_title_wears_the_dress(&buf, 0));
    for expected in [
        "All 3",
        "Needs you 1",
        "Working 1",
        "Ready 1",
        "~/repo  2",
        "~/tools  1",
        "◯ Dashboard",
        "● Parser",
        "› ● Lint",
        "Needs input",
        "Session details",
        "example-model",
        "Reviewing changes",
        "Check the new parser",
        "#33",
        "↑/↓",
        "enter",
        "/ search",
        "tab",
        "ctrl+r",
        "h home",
        "esc",
    ] {
        assert!(text.contains(expected), "missing {expected:?}\n{text}");
    }
    let find = |part: &str| {
        text.lines()
            .enumerate()
            .find(|(_, s)| s.contains(part))
            .unwrap()
    };
    assert!(find("◯ Dashboard").1.contains("home"));
    assert!(find("● Parser").1.contains("current"));
    assert_eq!(buf[(3, 1)].bg, resume_focus_bg());
    let selected = find("› ● Lint").0 as u16;
    assert_eq!(buf[(2, selected)].fg, menu_selected_color());
    assert_eq!(buf[(4, selected)].fg, status_retry_color());
    assert_eq!(buf[(6, selected)].fg, menu_selected_color());
    assert!(buf[(6, selected)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(43, selected)].bg, resume_selected_bg());
    assert_eq!(buf[(4, find("● Parser").0 as u16)].fg, menu_dim_color());
}

#[test]
fn the_only_session_gets_an_invitation_and_an_empty_filter_gets_a_way_back() {
    let mut center = CommandCenter::new("11".into(), "11".into());
    center.refresh(vec![session(11, "New chat", LiveStatus::Ready)]);
    let text = screen(&render(&center, 80, 20));
    assert!(text.contains("› ◯ New chat"), "{text}");
    assert!(text.contains("No other live sessions"), "{text}");
    assert!(text.contains("another terminal"), "{text}");
    assert!(!text.contains("h home"), "{text}");
    center.on_key(KeyCode::Tab.into());
    let text = screen(&render(&center, 80, 20));
    assert!(text.contains("Needs you 0"), "{text}");
    assert!(text.contains("No matching sessions"), "{text}");
    assert!(!text.lines().last().unwrap().contains("enter"), "{text}");
    assert!(!text.contains("Session details"), "{text}");
    center.set_message(Some("Connection lost — try again".into()));
    let text = screen(&render(&center, 56, 8));
    assert!(text.contains("Connection lost — try again"), "{text}");
    center.set_message(None);
    assert!(!screen(&render(&center, 56, 8)).contains("Connection"));
}

#[test]
fn search_keeps_its_caret_and_group_changes_do_not_lose_the_matching_session() {
    let mut center = agents("22");
    center.on_key(KeyCode::Char('/').into());
    center.on_paste("dAsh");
    center.on_key(KeyCode::Left.into());
    let text = screen(&render(&center, 84, 18));
    for expected in [
        "dAs▏h",
        "All 1",
        "Ready 1",
        "Working 0",
        "› ◯ Dashboard",
        "esc clear",
    ] {
        assert!(text.contains(expected), "missing {expected:?}\n{text}");
    }
    assert!(!text.contains("h home"), "{text}");
    center.on_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL));
    let text = screen(&render(&center, 84, 18));
    assert!(
        text.contains("Ready  1") && text.contains("› ◯ Dashboard"),
        "{text}"
    );
    center.on_paste(&"界".repeat(100));
    let text = screen(&render(&center, 23, 8));
    assert!(text.contains("…") && text.contains("▏"), "{text}");
}

#[test]
fn the_list_keeps_its_selection_and_reports_its_page_even_across_group_boundaries() {
    let mut center = CommandCenter::new("1".into(), "1".into());
    center.refresh(
        (1..=25)
            .map(|pid| {
                let mut s = session(pid, &format!("task {pid}"), LiveStatus::Ready);
                s.cwd = format!("/r{:02}", pid / 3);
                s
            })
            .collect(),
    );
    for code in [KeyCode::Home, KeyCode::PageDown, KeyCode::End] {
        center.on_key(code.into());
        for (width, height) in [(30, 4), (36, 7), (57, 12), (80, 24), (112, 24)] {
            let buf = render(&center, width, height);
            let text = screen(&buf);
            assert!(text.contains("› ◯ task"), "{width}x{height}\n{text}");
            let shown = text.lines().filter(|line| line.contains("◯ task")).count();
            assert_eq!(command_center_page(buf.area, &center), shown, "{text}");
        }
    }
}

#[test]
fn a_narrow_window_moves_the_preview_below_two_identically_named_sessions() {
    let mut center = CommandCenter::new("11".into(), "11".into());
    center.refresh(vec![
        session(11, "New session", LiveStatus::Ready),
        session(22, "New session", LiveStatus::NeedsInput),
    ]);
    center.on_key(KeyCode::Down.into());
    let text = screen(&render(&center, 60, 19));
    let rows: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("New session"))
        .collect();
    assert!(rows[0].contains("#11") && rows[1].contains("#22"), "{text}");
    assert!(text.contains("Needs input"), "{text}");
    assert!(text.contains("Reviewing changes"), "{text}");
    assert!(text.contains("Check the new parser"), "{text}");
    assert!(!text.contains('│'), "{text}");
}

#[test]
fn a_stacked_preview_keeps_the_matching_project_when_grouped_by_status_or_model() {
    for steps in [1, 2] {
        let mut center = CommandCenter::new("11".into(), "11".into());
        let mut peer = session(22, "Check the new parser", LiveStatus::Working);
        peer.cwd = "~/engine".into();
        peer.detail.clear();
        center.refresh(vec![session(11, "Docs", LiveStatus::Ready), peer]);
        for _ in 0..steps {
            center.on_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL));
        }
        center.on_key(KeyCode::Char('/').into());
        center.on_paste("eng");
        let text = screen(&render(&center, 80, 24));
        assert!(text.contains("~/engine"), "{text}");
        assert_eq!(text.matches("Check the new parser").count(), 1, "{text}");
    }
}

#[test]
fn a_stacked_preview_can_show_a_distinct_prompt_and_pending_request_with_the_project() {
    let mut center = agents("33");
    center.on_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL));
    let text = screen(&render(&center, 64, 22));
    for expected in ["~/tools", "Reviewing changes", "Check the new parser"] {
        assert!(text.contains(expected), "missing {expected} in {text}");
    }
}

#[test]
fn status_is_one_column_that_yields_to_process_numbers_on_narrow_screens() {
    let mut center = CommandCenter::new("1".into(), "1".into());
    center.refresh(vec![
        session(1, "Short", LiveStatus::Ready),
        session(54321, "Long", LiveStatus::Working),
    ]);
    for width in [36, 48] {
        let text = screen(&render(&center, width, 13));
        let line = |needle: &str| text.lines().find(|s| s.contains(needle)).unwrap();
        let column = |row: &str, word| row.split_once(word).map(|(left, _)| cols(left));
        let heading = line("Sessions by project");
        for (number, label) in [("#1", "Ready"), ("#54321", "Working")] {
            let row = line(number);
            assert_eq!(column(row, label), column(heading, "Status"), "{text}");
            assert_eq!(row.contains(label), width == 48, "{text}");
        }
    }
}

#[test]
fn a_tight_split_keeps_the_process_numbers_that_distinguish_blank_chats() {
    let first = session(51234, "New session", LiveStatus::Ready);
    let second = session(54321, "New session", LiveStatus::Ready);
    let mut center = CommandCenter::new(first.id.clone(), second.id.clone());
    center.refresh(vec![first, second.clone()]);
    let text = screen(&render(&center, 32, 8));
    for number in ["#51234", "#54321"] {
        assert!(text.contains(number), "missing {number} in {text}");
    }
    let mut header = buffer(23, 1);
    render_live_header(header.area, &mut header, &second, None);
    let line = screen(&header);
    assert!(line.contains("#54321") && line.contains("F6"), "{line}");
}

#[test]
fn when_the_selected_project_scrolls_its_heading_stays_with_the_first_row() {
    let mut center = CommandCenter::new("1".into(), "1".into());
    center.refresh(
        (1..=30)
            .map(|pid| session(pid, &format!("task {pid}"), LiveStatus::Working))
            .collect(),
    );
    center.on_key(KeyCode::End.into());
    let buf = render(&center, 76, 12);
    let text = screen(&buf);
    assert!(text.contains("~/repo  30"), "{text}");
    assert!(text.contains("› ● task 30"), "{text}");
    let shown = text.lines().filter(|line| line.contains("● task")).count();
    assert_eq!(command_center_page(buf.area, &center), shown, "{text}");
}

#[test]
fn the_live_header_explains_how_to_read_a_long_prompt() {
    let owner = session(42, "Inspect this change", LiveStatus::NeedsInput);
    let mut buf = buffer(80, 1);
    render_live_header(buf.area, &mut buf, &owner, Some(0));
    let text = screen(&buf);
    assert!(text.contains("pgup/pgdn scroll"), "{text}");
    assert!(text.contains("#42") && text.trim_end().ends_with("F6 agents"));
}

#[test]
fn the_live_header_identifies_the_owner_and_keeps_the_way_back_on_resize() {
    let mut live = session(42, "Design", LiveStatus::Ready);
    let mut buf = buffer(80, 3);
    render_live_header(Rect::new(2, 1, 76, 1), &mut buf, &live, None);
    let text = row(&buf, 1, 80);
    assert!(text.contains("● Live · Design · #42"), "{text}");
    assert!(text.trim_end().ends_with("F6 agents"), "{text}");
    assert!(row(&buf, 0, 80).trim().is_empty());
    assert!(row(&buf, 2, 80).trim().is_empty());
    live.title = "A long title with 界 and emoji 👩‍💻".into();
    for width in [23, 31, 39] {
        let mut buf = buffer(width, 1);
        render_live_header(buf.area, &mut buf, &live, None);
        let text = screen(&buf);
        assert!(text.contains("● Live") && text.contains("F6"), "{text}");
    }
}

#[test]
fn the_return_key_and_the_search_caret_survive_the_smallest_splits() {
    let mut center = agents("22");
    center.on_key(KeyCode::Char('/').into());
    center.on_paste("Dashboard");
    for width in 1..=24 {
        let text = screen(&render(&center, width, 1));
        assert!(text.contains('▏'), "lost search cursor at {width}: {text}");
    }
    for width in 2..=24 {
        let mut buf = buffer(width, 1);
        render_live_header(
            buf.area,
            &mut buf,
            &session(11, "Home", LiveStatus::Ready),
            None,
        );
        let text = screen(&buf);
        assert!(text.contains("F6"), "lost return key at {width}: {text}");
    }
}

#[test]
fn display_text_cannot_move_the_terminal_or_reorder_markers() {
    let mut live = session(42, "Build\x1b[31m\r\u{202e}test", LiveStatus::Ready);
    live.cwd = "project\u{2067}name".into();
    live.detail = "untrusted\x07\u{009b}file".into();
    let mut center = CommandCenter::new("42".into(), "42".into());
    center.refresh(vec![live.clone()]);
    center.on_key(KeyCode::Char('/').into());
    center.on_paste("\x1b\u{202e}");
    let mut header = buffer(80, 1);
    render_live_header(header.area, &mut header, &live, None);
    for buf in [header, render(&center, 110, 21)] {
        let text = screen(&buf);
        assert!(text.contains("Build"), "{text}");
        assert!(
            buf.content().iter().all(|cell| !cell
                .symbol()
                .contains(|c: char| c.is_control() || matches!(c, '\u{202e}' | '\u{2067}'))),
            "{text}"
        );
    }
}

#[test]
fn tiny_and_offset_panes_stay_within_their_rectangle() {
    let mut center = agents("11");
    for _ in 0..2 {
        for width in [0, 1, 3, 6, 11, 18, 30, 54, 93, 94, 100] {
            for height in 0..=14 {
                let mut buf = buffer(width + 4, height + 4);
                let area = Rect::new(2, 2, width, height);
                render_command_center(area, &mut buf, &center);
                render_live_header(area, &mut buf, &session(42, "👩‍💻", LiveStatus::Ready), None);
                for pos in buf.area.positions() {
                    if !area.contains(pos) {
                        assert_eq!(buf[pos].symbol(), " ", "{pos:?} outside {area:?}");
                    }
                }
            }
        }
        center.on_key(KeyCode::Char('/').into());
        center.on_paste("👩‍💻");
    }
}
