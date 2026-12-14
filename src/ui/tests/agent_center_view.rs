//! Agent command center — `/resume`'s alternate-screen sibling (`docs/agents/agent-center.md`).

use super::*;
use crate::app::Theme;
use crate::permission::{PermissionKind, PermissionRequest};
use crate::session::SessionSummary;
use crate::stream::StreamEvent;
use crate::ui::theme::{
    error_color, menu_dim_color, menu_selected_color, model_id_color, resume_selected_bg,
    status_retry_color, tool_ok_color,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

pub(super) fn center() -> App {
    let mut app = App::new();
    app.set_session_info("demo-model", "/work");
    app.set_git_branch(Some("main".into()));
    app.record_user_message("Explain the compiler");
    app.start_agent_group(true, &[spec("a1", "Check the specs", true)]);
    press(&mut app, KeyCode::Left);
    app.set_center_sessions(vec![SessionSummary {
        path: "old".into(),
        cwd: "/elsewhere".into(),
        branch: Some("fix/sidebar".into()),
        title: Some("Restore sidebar".into()),
        preview: "界面の修正".into(),
        updated_secs: 300,
        ..Default::default()
    }]);
    app
}

fn render(app: &App, w: u16, h: u16) -> Buffer {
    let mut buf = buffer(w, h);
    render_agent_center(buf.area, &mut buf, app);
    buf
}

fn paint(app: &App, w: u16, h: u16) -> String {
    let buf = render(app, w, h);
    (0..h)
        .map(|y| row(&buf, y, w))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn saved_chat_read_offers_cancel_not_another_open() {
    let mut app = center();
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.view, crate::app::View::AgentCenter);
    let text = paint(&app, 90, 14);
    assert!(
        text.contains("Opening chat…") && text.contains("esc cancel"),
        "{text}"
    );
    assert!(!text.contains("archive") && !text.contains("enter resume"));
}

#[test]
fn a_followed_chat_names_the_source_and_offers_back_instead_of_resume() {
    let mut app = center();
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Enter);
    app.follow_center_chat();
    let page = SessionTranscriptJob::new(resume_preview_width(80), &PathDisplay::VERBATIM)
        .render(&[msg(Role::Assistant, "Changes saved")]);
    let draw = |app: &App, w, h| {
        let mut buf = buffer(w, h);
        render_center_preview(buf.area, &mut buf, app, Some(&page));
        (0..h)
            .map(|y| row(&buf, y, w))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(draw(&app, 80, 18).contains("Reading the conversation…"));
    app.set_center_preview(true, true);
    let text = draw(&app, 80, 18);
    for expected in [
        "Read-only · Following saved updates",
        "› Restore sidebar",
        "Changes saved",
        "←/esc agents",
        "r retry",
        "f fork",
        "n new chat",
        "end follow",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    assert!(!text.contains("resume") && !text.contains("←/→"));
    assert!(draw(&app, 24, 9).contains("←/esc agents"));
    press(&mut app, KeyCode::Char('r'));
    assert!(draw(&app, 70, 15).contains("Opening chat…"));
    app.follow_center_chat();
    assert!(draw(&app, 70, 15).contains("Still open in another app"));
    app.set_center_preview(true, false);
    let snapshot = draw(&app, 80, 18);
    assert!(snapshot.contains("Updates unavailable") && snapshot.contains("Changes saved"));
    assert!(!snapshot.contains("Following saved updates"));
    assert!(!snapshot.contains("end follow"), "{snapshot}");
    assert!(snapshot.contains("end bottom"));
    for (w, h) in [(0, 0), (1, 1), (8, 5), (40, 7)] {
        draw(&app, w, h);
    }
}

#[test]
fn wide_list_has_live_counts_groups_details_and_the_selected_chat() {
    let mut app = center();
    let text = paint(&app, 128, 24);
    for expected in [
        "Agent command center",
        "All 3",
        "Working 1",
        "Ready 1",
        "Inactive 1",
        "Needs you 0",
        "Main",
        "Check the specs",
        "Restore sidebar",
        "/elsewhere",
        "5m ago",
        "Task details",
        "demo-model",
        "Explain the compiler",
        "? help",
        "n new chat",
    ] {
        assert!(text.contains(expected), "missing {expected} in:\n{text}");
    }
    press(&mut app, KeyCode::End);
    let text = paint(&app, 128, 24);
    assert!(
        text.contains("fix/sidebar") && text.contains("界"),
        "{text}"
    );
    assert!(
        !text.contains("demo-model"),
        "a saved chat must not claim the lead's model"
    );
    press(&mut app, KeyCode::Char('a'));
    assert!(paint(&app, 80, 14).contains("Archive"));
}

#[test]
fn search_empty_help_and_an_agent_settling_change_the_same_page() {
    let mut app = center();
    app.stop_agent("a1");
    let text = paint(&app, 84, 16);
    assert!(
        text.contains("Ready 2") && text.contains("Interrupted"),
        "{text}"
    );
    press(&mut app, KeyCode::Char('?'));
    assert!(paint(&app, 67, 19).contains("Task shortcuts"));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('/'));
    app.paste_into_center_search("not found");
    let text = paint(&app, 72, 12);
    assert!(
        text.contains("not found") && text.contains("No matching tasks"),
        "{text}"
    );
    assert!(text.contains("All 0"));
}

#[test]
fn shrinking_the_screen_preserves_the_selection_not_the_chrome() {
    let mut app = center();
    press(&mut app, KeyCode::End);
    for w in [0, 1, 5, 16, 32, 56, 80, 99, 100, 120] {
        for h in 0..=18 {
            let text = paint(&app, w, h);
            if w >= 32 && h > 0 {
                assert!(
                    text.lines()
                        .any(|s| s.contains('›') && s.contains("Restore")),
                    "{w}x{h}: {text}"
                );
            }
        }
    }
}

#[test]
fn a_saved_chat_here_joins_the_live_directory_even_with_a_tilde_in_the_footer() {
    let mut app = center();
    app.set_session_info("demo", "~/work");
    app.set_path_display(crate::app::PathDisplay::new(
        "/home/me/work",
        Some("/home/me".into()),
    ));
    app.set_center_sessions(vec![SessionSummary {
        path: "one".into(),
        cwd: "/home/me/work".into(),
        preview: "Saved here".into(),
        ..Default::default()
    }]);
    let text = paint(&app, 80, 12);
    assert!(text.contains("Saved here"));
    assert_eq!(text.matches("~/work").count(), 1, "{text}");
}

#[test]
fn a_short_help_page_scrolls_without_moving_the_task_or_overprinting_the_hint() {
    let mut app = center();
    press(&mut app, KeyCode::Char('?'));
    press(&mut app, KeyCode::End);
    let screen = paint(&app, 70, 7);
    assert!(
        screen.contains("Archive a saved chat") && screen.contains("ctrl+c"),
        "{screen}"
    );
    assert!(
        screen
            .lines()
            .last()
            .unwrap()
            .trim_end()
            .ends_with("esc back")
    );
    press(&mut app, KeyCode::Esc);
    assert!(paint(&app, 70, 7).contains("› ○ Main"));
}

#[test]
fn an_observing_host_can_still_open_a_subagent_but_is_not_offered_stop() {
    let mut app = center();
    press(&mut app, KeyCode::Down);
    assert!(paint(&app, 134, 20).contains("x stop"));
    app.set_controlled_elsewhere(true);
    let screen = paint(&app, 134, 20);
    assert!(
        screen.contains("enter open") && !screen.contains("x stop"),
        "{screen}"
    );
}

#[test]
fn a_reachable_writer_is_a_live_chat_until_the_report_goes_away() {
    use crate::app::ChatStatus;

    let mut app = center();
    press(&mut app, KeyCode::End);
    for (state, label) in [
        (ChatStatus::NeedsInput, "Needs input"),
        (ChatStatus::Working, "Working"),
        (ChatStatus::Error, "Error"),
        (ChatStatus::Ready, "Ready"),
    ] {
        app.set_external_status(Path::new("old"), state);
        let screen = paint(&app, 134, 20);
        let selected = screen.lines().find(|s| s.contains('›')).unwrap();
        assert!(selected.contains("Live"), "{screen}");
        assert!(screen.contains(&format!("Live chat · {label}")), "{screen}");
        assert!(screen.contains("enter open"));
        for stale in ["5m ago", "Saved chat", "a archive", "enter resume"] {
            assert!(!screen.contains(stale), "{stale}: {screen}");
        }
    }
    app.set_external_status(Path::new("old"), ChatStatus::Inactive);
    let saved = paint(&app, 134, 20);
    for expected in [
        "5m ago",
        "Saved chat · Inactive",
        "a archive",
        "enter resume",
    ] {
        assert!(saved.contains(expected), "{expected}: {saved}");
    }
}

#[test]
fn a_background_chat_is_live_not_archivable_or_the_current_model() {
    let mut app = center();
    let mut other = App::new();
    other.record_user_message("Debug streams");
    other.begin_stream();
    app.sync_live_chat(&other, "live-1", Some(std::path::Path::new("task")));
    app.set_center_sessions(vec![SessionSummary {
        path: "task".into(),
        preview: "Debug streams".into(),
        ..Default::default()
    }]);
    press(&mut app, KeyCode::End);
    let screen = paint(&app, 134, 20);
    for expected in [
        "› ● Debug streams",
        "Live chat · Working",
        "Working 2",
        "Inactive 0",
    ] {
        assert!(screen.contains(expected), "{expected}: {screen}");
    }
    assert!(!screen.contains("archive") && !screen.contains("demo-model"));
}

fn line_with(buf: &Buffer, text: &str) -> u16 {
    (0..buf.area.height)
        .find(|&y| row(buf, y, buf.area.width).contains(text))
        .unwrap_or_else(|| panic!("missing {text:?} in {buf:?}"))
}

#[test]
fn markers_keep_their_own_ink_on_selection_and_align_with_the_heading() {
    let mut app = center();
    let mut peer = App::new();
    peer.record_user_message("Fix migration");
    peer.begin_stream();
    peer.fail_stream("could not connect");
    app.sync_live_chat(&peer, "other", None);
    for theme in Theme::ALL {
        with_theme(theme, || {
            let buf = render(&app, 128, 24);
            let heading = line_with(&buf, "Status");
            assert!(row(&buf, heading, 128).starts_with("      Task"));
            for (prefix, status, color) in [
                ("  › ○ Main", "Ready", tool_ok_color()),
                ("    ● Check the specs", "Working", menu_selected_color()),
                ("    ! Fix migration", "Error", error_color()),
                ("    ○ Restore sidebar", "Inactive", menu_dim_color()),
            ] {
                let y = line_with(&buf, prefix);
                assert!(row(&buf, y, 76).contains(status));
                assert_eq!(buf[(4, y)].fg, color, "{theme:?}: {prefix}");
            }
            assert_eq!(
                buf[(4, line_with(&buf, "› ○ Main"))].bg,
                resume_selected_bg()
            );
        });
    }
    press(&mut app, KeyCode::Tab);
    let buf = render(&app, 128, 24);
    let y = line_with(&buf, "› ! Fix migration");
    assert_eq!(buf[(4, y)].fg, error_color());
    line_with(&buf, "Live chat · Error");
    assert!(paint(&app, 24, 1).contains("› ! Fix migration"));
}

#[test]
fn a_prompt_and_an_error_share_a_filter_not_a_mark_or_a_label() {
    let mut app = center();
    app.apply_agent_event("a1", &StreamEvent::Error("stopped responding".into()));
    app.open_permission(PermissionRequest {
        id: "prompt".into(),
        kind: PermissionKind::Write,
        target: "project".into(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    });
    press(&mut app, KeyCode::Tab);
    let buf = render(&app, 80, 16);
    line_with(&buf, "Needs you 2");
    for (prefix, status, color) in [
        ("› ● Main", "Needs input", status_retry_color()),
        ("! Check the specs", "Error", error_color()),
    ] {
        let y = line_with(&buf, prefix);
        assert!(row(&buf, y, 80).contains(status));
        assert_eq!(buf[(4, y)].fg, color);
    }
    line_with(&buf, "Main · Needs input · demo-model");
    assert!(app.permission().is_some());
}

#[test]
fn compact_and_split_details_use_neutral_ink_and_keep_the_branch_beside_a_long_path() {
    let mut app = center();
    app.set_center_sessions(vec![SessionSummary {
        path: "old".into(),
        cwd: "/a/very/long/directory/whose/start/can/go/important".into(),
        branch: Some("fix/sidebar".into()),
        preview: "Bring it back".into(),
        ..Default::default()
    }]);
    press(&mut app, KeyCode::End);
    for width in [48, 100, 200] {
        let buf = render(&app, width, 20);
        let y = line_with(&buf, "important ⎇ fix/sidebar");
        let x = (0..width).find(|&x| buf[(x, y)].symbol() == "⎇").unwrap();
        assert_eq!(buf[(x - 2, y)].fg, menu_dim_color());
        assert_eq!(buf[(x, y)].fg, menu_dim_color());
        assert_eq!(buf[(x + 2, y)].fg, model_id_color());
    }
}
