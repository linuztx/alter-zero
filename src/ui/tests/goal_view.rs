//! The goal's footer, editor and confirmations. See `docs/slash-commands/goal.md`.

use super::*;
use crate::app::GoalPage;
use crate::goal::{Goal, GoalStatus};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn command(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
    press(app, KeyCode::Enter);
}

fn painted(app: &App, width: u16, height: u16) -> Vec<String> {
    let mut buf = buffer(width, height);
    render_live(buf.area, &mut buf, app);
    (0..height).map(|y| row(&buf, y, width)).collect()
}

#[test]
fn the_goal_follows_the_session_in_the_existing_footer() {
    let mut app = with_session();
    app.set_permission_mode(Some(crate::permission::PermissionMode::Manual));
    let initial = footer_lines(&app, 80);
    for (draft, label) in [
        ("/goal improve the docs", "Pursuing goal (0s)"),
        ("/goal pause", "Goal paused (/goal resume)"),
        ("/goal resume", "Pursuing goal (0s)"),
    ] {
        command(&mut app, draft);
        let lines = footer_lines(&app, 80);
        assert_eq!(lines.len(), usize::from(footer_rows(&app, 0)));
        assert_eq!(lines[0], initial[0]);
        let workspace = plain(&lines[1]);
        assert!(workspace.contains(label), "{workspace}");
        assert!(workspace.starts_with("  ▸ ~/alter-zero"));
        assert!(workspace.ends_with("⏵⏵ manual"));
        assert_eq!(footer_rows(&app, 4), 0);
        assert_eq!(animation_frame_in(&app), None);
    }
    command(&mut app, "/goal clear");
    assert_eq!(footer_lines(&app, 80), initial);
}

#[test]
fn a_goal_never_clips_the_mode_or_appears_in_an_agent_session() {
    let mut app = with_session();
    app.set_session_info("model", "~/workspace/项目/my-project");
    app.set_git_branch(Some("feat/long-branch-name".into()));
    app.set_permission_mode(Some(crate::permission::PermissionMode::Manual));
    command(&mut app, "/goal improve the docs");
    command(&mut app, "/goal pause");
    for width in 1..=100 {
        let row = plain(&footer_workspace_line(&app, width));
        assert!(cols(&row) <= usize::from(width), "{width} {row}");
        if width >= 20 {
            assert!(row.ends_with("⏵⏵ manual"), "{row}");
        }
        if width >= 42 {
            assert!(row.contains("Goal paused"), "{row}");
        }
        if row.contains('(') {
            assert!(row.contains("(/goal resume)"), "{row}");
        }
    }
    app.begin_stream();
    app.start_agent_group(false, &[spec("a", "Read the docs", false)]);
    app.open_agent_view("a");
    assert!(app.viewed_agent().is_some());
    assert!(!plain(&footer_workspace_line(&app, 120)).contains("Goal paused"));
}

#[test]
fn the_footer_explains_why_work_stopped_and_what_was_spent() {
    let mut app = with_session();
    app.set_permission_mode(None);
    for (status, token_budget, label) in [
        (
            GoalStatus::Active,
            Some(50_000),
            "Pursuing goal (12.5k / 50k)",
        ),
        (GoalStatus::Blocked, None, "Goal stalled (/goal resume)"),
        (
            GoalStatus::UsageLimited,
            None,
            "Goal hit usage limits (/goal resume)",
        ),
        (GoalStatus::BudgetLimited, None, "Goal abandoned"),
        (
            GoalStatus::BudgetLimited,
            Some(12_000),
            "Goal unmet (12.5k / 12k tokens)",
        ),
        (
            GoalStatus::Complete,
            Some(50_000),
            "Goal achieved (12.5k tokens)",
        ),
        (GoalStatus::Complete, None, "Goal achieved (1m)"),
    ] {
        app.show_goal_snapshot(Some(Goal {
            status,
            tokens_used: 12_500,
            time_used_ms: 90_000,
            token_budget,
            ..Goal::new("Review the docs".into())
        }));
        let workspace = plain(&footer_workspace_line(&app, 100));
        assert!(workspace.ends_with(label), "{workspace}");
        assert_eq!(animation_frame_in(&app), None);
    }
}

#[test]
fn the_resume_prompt_shows_a_bounded_excerpt_and_leaves_work_paused_by_default() {
    let mut app = with_session();
    let mut goal = Goal::new(format!(
        "Review\n  the docs {}secret tail",
        "e\u{301}".repeat(240)
    ));
    goal.status = GoalStatus::Paused;
    app.restore_goal(Some(goal), true);
    let page = painted(&app, 80, 24).join("\n");
    for text in [
        "Resume paused goal?",
        "Review the docs",
        "e\u{301}…",
        "❯ 1. Leave paused",
        "2. Resume goal",
    ] {
        assert!(page.contains(text), "{text:?} missing from {page}");
    }
    assert!(!page.contains("secret tail"));
    assert!(!cursor_visible(&app));
}

#[test]
fn a_stalled_or_usage_limited_goal_can_stay_stopped_without_changing_its_status() {
    for (status, reason) in [
        (GoalStatus::Blocked, "Status: stalled"),
        (GoalStatus::UsageLimited, "Status: usage limited"),
    ] {
        let mut app = with_session();
        let mut goal = Goal::new("Review the docs".into());
        goal.status = status;
        app.restore_goal(Some(goal), true);
        for height in [7, 20] {
            let page = painted(&app, 80, height).join("\n");
            for text in [
                "Resume goal?",
                reason,
                "Goal: Review the docs",
                "❯ 1. Leave stopped",
                "2. Resume goal",
            ] {
                assert!(page.contains(text), "{text:?} missing from {page}");
            }
            assert!(!page.contains("paused"), "wrong state in {page}");
        }
        press(&mut app, KeyCode::Enter);
        assert!(app.goal_page.is_none());
        assert_eq!(app.goal().unwrap().status, status);
    }
}

#[test]
fn a_resume_on_the_first_frame_never_flows_over_the_shells_scrollback() {
    let mut app = with_session();
    app.restore_goal(
        Some(Goal::new(
            "Verify the installation instructions ".repeat(20),
        )),
        true,
    );
    for width in [20, 40, 80] {
        for height in 1..=20 {
            assert!(
                view_flow(&app, width, height, 100).is_none(),
                "{width}×{height}"
            );
            let reserved = goal_confirm_height(&app, width, height).expect("open");
            assert!(reserved <= height);
            let rows = painted(&app, width, reserved);
            assert!(rows.iter().any(|row| row.contains("Resume")), "{rows:?}");
            if height >= 6 && width >= 40 {
                assert!(
                    rows.iter().any(|row| row.contains("❯ 1. Leave paused")),
                    "{rows:?}"
                );
                assert!(
                    rows.iter().any(|row| row.contains("2. Resume goal")),
                    "{rows:?}"
                );
            }
        }
    }
}

#[test]
fn each_confirmation_uses_its_built_height_and_preserves_the_running_strip() {
    let mut app = with_session();
    assert_eq!(goal_confirm_height(&app, 80, 100), None);
    app.restore_goal(Some(Goal::new("Review the docs".into())), false);
    for selected in 0..2 {
        for page in [
            GoalPage::Resume { selected },
            GoalPage::Replace {
                objective: "Review the new documentation for 提交".into(),
                selected,
            },
        ] {
            app.goal_page = Some(page);
            for width in [30, 80] {
                let lines = crate::ui::goal_view::goal_view_lines(&app, width, 100).expect("open");
                assert_frame_hugs_content("goal confirmation", &lines);
                assert!(wears_the_title_dress(&lines[1]));
                assert!(
                    lines
                        .iter()
                        .all(|line| cols(&plain(line)) <= usize::from(width))
                );
                assert_eq!(
                    goal_confirm_height(&app, width, 100),
                    Some(lines.len() as u16)
                );
                assert_eq!(goal_confirm_height(&app, width, 6), Some(6));
            }
        }
    }
    let idle = goal_confirm_height(&app, 80, 100).unwrap();
    app.begin_stream();
    let running = goal_confirm_height(&app, 80, 100).unwrap();
    assert!(running > idle);
    let screen = painted(&app, 80, running);
    assert!(
        screen.iter().any(|line| line.contains("esc to interrupt")),
        "{screen:?}"
    );
    assert!(screen[usize::from(running - idle)].starts_with('─'));
}

#[test]
fn the_editor_keeps_the_composer_and_labels_what_enter_will_do() {
    let mut app = with_session();
    app.restore_thread_title(Some("Conversation title".into()));
    command(&mut app, "/goal make docs clearer");
    command(&mut app, "/goal edit");
    assert_eq!(goal_confirm_height(&app, 80, 100), None);
    let lines = painted(&app, 80, 5);
    assert!(lines[0].contains(" Edit goal "), "{lines:?}");
    assert!(lines[1].starts_with("❯ make docs clearer"));
    for hint in ["Enter to save", "Ctrl+J for newline", "Esc to cancel"] {
        assert!(lines[3].contains(hint), "{lines:?}");
    }
    assert!(cursor_visible(&app));
    assert_eq!(cursor_position(Rect::new(0, 0, 80, 5), &app), (19, 1));
    app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    app.on_paste("提交");
    assert_eq!(cursor_position(Rect::new(0, 0, 80, 6), &app), (6, 2));
    assert!(painted(&app, 32, 6)[4].contains("Esc to cancel"));
    press(&mut app, KeyCode::Esc);
    assert!(painted(&app, 80, 5)[0].contains(" Conversation title "));
}

#[test]
fn replacement_opens_the_two_answer_confirmation_and_seats_on_the_marker() {
    let mut app = with_session();
    command(&mut app, "/goal first");
    command(&mut app, "/goal second");
    let area = Rect::new(0, 0, 80, 18);
    for selected in ["❯ 1. Cancel", "❯ 2. Replace current goal"] {
        let lines = painted(&app, area.width, area.height);
        for text in [
            "Replace goal?",
            "New objective: second",
            selected,
            "esc close",
        ] {
            assert!(lines.iter().any(|line| line.contains(text)), "{lines:?}");
        }
        assert!(!cursor_visible(&app));
        let seat = cursor_position(area, &app);
        assert_eq!(seat.0, 2);
        assert!(lines[usize::from(seat.1)].contains(selected));
        press(&mut app, KeyCode::Down);
    }
    let flow = view_flow(&app, 80, 6, 100).expect("short terminal flows the head");
    assert!(
        flow.lines
            .iter()
            .map(plain)
            .any(|s| s.contains("Replace goal?"))
    );
    let short = painted(&app, 80, 6);
    assert!(short[4].contains("esc close"));
    assert!(short[5].starts_with('─'));
}
