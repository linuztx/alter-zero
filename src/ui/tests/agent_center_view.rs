//! Agent command center — `/resume`'s alternate-screen sibling (`docs/agents/agent-center.md`).

use super::*;
use crate::session::SessionSummary;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn center() -> App {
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

fn paint(app: &App, w: u16, h: u16) -> String {
    let mut buf = buffer(w, h);
    render_agent_center(buf.area, &mut buf, app);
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
    assert!(paint(&app, 70, 7).contains("› Main"));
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
        "› Debug streams",
        "Live chat · Working",
        "Working 2",
        "Inactive 0",
    ] {
        assert!(screen.contains(expected), "{expected}: {screen}");
    }
    assert!(!screen.contains("archive") && !screen.contains("demo-model"));
}
