//! An attached terminal's live rendering (docs/sessions/command-center.md).
use super::*;
use crate::app::View;

fn text(buf: &Buffer) -> String {
    (0..buf.area.height)
        .map(|y| row(buf, y, buf.area.width))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_same_frame_contains_history_stream_and_editable_draft() {
    let mut app = App::new();
    app.record_user_message("the first question");
    app.begin_stream();
    app.push_chunk("the first answer row\nthe frontier");
    app.input.set_text("edit me");
    app.input.move_left();
    app.set_stream_preview_rows(9);
    let mut mirror = MirrorView::default();
    for width in [88, 88, 40, 100] {
        let (buf, caret) = mirror.render(&mut app, Rect::new(0, 0, width, 32), None);
        let all = text(&buf);
        for phrase in [
            "the first question",
            "the first answer row",
            "the frontier",
            "❯ edit me",
        ] {
            assert_eq!(all.matches(phrase).count(), 1, "{phrase}: {all}");
        }
        let (x, y) = caret.unwrap();
        assert_eq!(buf[(x, y)].symbol(), "e");
        assert_eq!(app.stream_preview_rows(), 9, "never resize the owner");
    }
}

#[test]
fn a_retry_behind_a_pager_cannot_reuse_old_stream_bytes() {
    let mut app = App::new();
    let mut mirror = MirrorView::default();
    let area = Rect::new(0, 0, 80, 28);
    app.begin_stream();
    for (first, second) in [("A", "界"), ("old line\nold", "new line\nnew")] {
        app.push_chunk(first);
        let _ = mirror.render(&mut app, area, None);
        app.view = View::ToolOutput;
        let _ = mirror.render(&mut app, area, None);
        assert!(app.withdraw_attempt().live);
        app.push_chunk(second);
        app.view = View::Conversation;
        let (buf, _) = mirror.render(&mut app, area, None);
        let shown = text(&buf);
        assert!(shown.contains(second.lines().next().unwrap()), "{shown}");
        assert!(!shown.contains("old line"), "{shown}");
        let _ = app.withdraw_attempt();
    }
}

#[test]
fn a_context_tab_change_abandons_steps_waiting_on_the_old_page() {
    use ratatui::crossterm::event::KeyCode;
    let mut app = App::new();
    app.view = View::ContextDebug;
    app.debug_page = crate::app::DebugPage::Classifier;
    app.set_classifier_context(Some(format!(
        "first entry\n{}last entry",
        "read a file\n".repeat(80)
    )));
    app.classifier_follow = true;
    let mut mirror = MirrorView::default();
    let area = Rect::new(0, 0, 70, 20);
    let _ = mirror.render(&mut app, area, None);
    for code in [KeyCode::Left, KeyCode::Home, KeyCode::Tab, KeyCode::BackTab] {
        mirror.observe_key(&app, code);
        let _ = app.on_key(code.into());
    }
    let (buf, _) = mirror.render(&mut app, area, None);
    assert!(app.classifier_follow);
    assert!(text(&buf).contains("last entry"), "{}", text(&buf));
    // A movement *before* the first deferred step has already happened.
    for code in [
        KeyCode::Home,
        KeyCode::Left,
        KeyCode::End,
        KeyCode::BackTab,
        KeyCode::Tab,
    ] {
        mirror.observe_key(&app, code);
        let _ = app.on_key(code.into());
    }
    let (buf, _) = mirror.render(&mut app, area, None);
    assert!(!app.classifier_follow);
    assert!(text(&buf).contains("first entry"), "{}", text(&buf));
}

#[test]
fn a_queued_jump_cannot_scroll_the_backtrack_target_out_of_a_live_view() {
    use ratatui::crossterm::event::KeyCode;
    let mut app = App::new();
    app.record_user_message("edit this question");
    for i in 0..35 {
        app.record_system_message(&format!("later content {i}"));
    }
    app.view = View::ToolOutput;
    app.tool_follow = true;
    let mut mirror = MirrorView::default();
    let area = Rect::new(0, 0, 72, 16);
    let (bottom, _) = mirror.render(&mut app, area, None);
    assert!(
        text(&bottom).contains("later content 34"),
        "{}",
        text(&bottom)
    );
    for code in [KeyCode::Right, KeyCode::End, KeyCode::Esc] {
        mirror.observe_key(&app, code);
        let _ = app.on_key(code.into());
    }
    assert_eq!(app.view, View::ToolOutput);
    let (buf, _) = mirror.render(&mut app, area, None);
    assert!(text(&buf).contains("edit this question"), "{}", text(&buf));
}

#[test]
fn a_short_viewer_can_read_the_entire_approval_without_changing_the_prompt() {
    use crate::permission::{PermissionKind, PermissionRequest};
    use ratatui::crossterm::event::KeyCode;
    let mut app = App::new();
    app.open_permission(PermissionRequest {
        id: "big".into(),
        kind: PermissionKind::Write,
        target: "big.py".into(),
        body: (1..=60).map(|i| format!("{i:>3} VALUE_{i:02}\n")).collect(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    });
    let mut mirror = MirrorView::default();
    let area = Rect::new(0, 0, 80, 16);
    let (tail, _) = mirror.render(&mut app, area, None);
    assert!(text(&tail).contains("Do you want to create big.py?"));
    let mut all = text(&tail);
    for _ in 0..6 {
        mirror.observe_key(&app, KeyCode::PageUp);
        let (buf, cursor) = mirror.render(&mut app, area, None);
        assert_eq!(cursor, None);
        all.push_str(&text(&buf));
    }
    for i in 1..=60 {
        assert!(
            all.contains(&format!("VALUE_{i:02}")),
            "could not inspect row {i}"
        );
    }
    for _ in 0..6 {
        mirror.observe_key(&app, KeyCode::PageDown);
    }
    assert_eq!(mirror.render(&mut app, area, None).0, tail);
    mirror.observe_key(&app, KeyCode::PageUp);
    mirror.observe_key(&app, KeyCode::Down);
    assert_eq!(mirror.render(&mut app, area, None).0, tail);
    assert!(app.permission().is_some());
}

#[test]
fn a_transcript_is_live_and_cannot_move_the_owners_window() {
    let mut app = App::new();
    for i in 0..50 {
        app.record_user_message(&format!("transcript row {i}"));
    }
    app.view = View::ToolOutput;
    app.tool_follow = true;
    app.tool_scroll = 8;
    let mut mirror = MirrorView::default();
    let (buf, caret) = mirror.render(&mut app, Rect::new(0, 0, 60, 18), None);
    assert!(text(&buf).contains("transcript row 49"), "{}", text(&buf));
    assert_eq!(caret, None);
    assert_eq!(app.tool_scroll, 8);
    app.view = View::Conversation;
    let (buf, caret) = mirror.render(&mut app, Rect::new(0, 0, 60, 18), None);
    assert!(text(&buf).contains("transcript row 49"));
    assert!(!text(&buf).contains("transcript row 30"));
    assert!(caret.is_some());
}

#[test]
fn a_short_chat_grows_from_the_banner_on_each_screen() {
    let mut app = App::new();
    app.set_session_info("demo", "~/here");
    app.input.set_text("a");
    let mut mirror = MirrorView::default();
    let (buf, caret) = mirror.render(&mut app, Rect::new(0, 0, 100, 50), None);
    assert!(text(&buf).contains("~/here"));
    let (x, y) = caret.unwrap();
    assert_eq!(x, 3);
    assert!(y < 30, "the draft stays with the banner, got {y}");
}

#[test]
fn following_the_classifier_page_uses_its_own_scroll_position() {
    let mut app = App::new();
    app.view = View::ContextDebug;
    app.debug_page = crate::app::DebugPage::Classifier;
    app.set_classifier_context(Some(format!("{}last entry", "read a file\n".repeat(80))));
    app.classifier_follow = true;
    app.classifier_scroll = 4;
    let mut mirror = MirrorView::default();
    let (buf, caret) = mirror.render(&mut app, Rect::new(0, 0, 70, 20), None);
    assert!(text(&buf).contains("last entry"), "{}", text(&buf));
    assert!(caret.is_none());
    assert_eq!(app.classifier_scroll, 4);
}

#[test]
fn a_narrow_viewer_does_not_change_the_owners_vertical_motion() {
    let mut app = App::new();
    app.input
        .set_text("one two three four five six seven eight nine");
    // At the owner's width there is only one line. Up goes to the start.
    assert_eq!(app.input.row_count(97), 1);
    let mut mirror = MirrorView::default();
    let _ = mirror.render(&mut app, Rect::new(0, 0, 24, 18), None);
    app.input.move_up();
    assert_eq!(app.input.cursor(), 0);
}

#[test]
fn editing_reuses_the_tail_but_rewinding_replaces_it_at_the_same_length() {
    let mut app = App::new();
    app.history
        .push(msg(Role::Assistant, "the original answer"));
    let mut mirror = MirrorView::default();
    let area = Rect::new(0, 0, 72, 28);
    let _ = mirror.render(&mut app, area, None);
    let built = crate::ui::assistant::fed_lines();
    app.input.insert_char('x');
    let (buf, _) = mirror.render(&mut app, area, None);
    assert!(text(&buf).contains("the original answer"));
    assert_eq!(crate::ui::assistant::fed_lines(), built);
    app.history[0] = msg(Role::Assistant, "the replacement");
    app.invalidate_rendered_history();
    let (buf, _) = mirror.render(&mut app, area, None);
    assert!(!text(&buf).contains("the original answer"));
    assert!(text(&buf).contains("the replacement"));
}

#[test]
fn a_short_viewer_can_scroll_a_transcript_that_fits_on_the_owner() {
    use ratatui::crossterm::event::KeyCode;
    let mut app = App::new();
    for i in 0..14 {
        app.record_user_message(&format!("entry-{i:02}"));
    }
    app.view = View::ToolOutput;
    app.tool_follow = true;
    let mut mirror = MirrorView::default();
    let area = Rect::new(0, 0, 72, 16);
    let (last, _) = mirror.render(&mut app, area, None);
    assert!(text(&last).contains("entry-13"));
    assert!(!text(&last).contains("entry-00"));
    for (code, expected) in [(KeyCode::Home, "entry-00"), (KeyCode::End, "entry-13")] {
        mirror.observe_key(&app, code);
        let _ = app.on_key(code.into());
        app.settle_tool_scroll(0);
        let (buf, _) = mirror.render(&mut app, area, None);
        assert!(text(&buf).contains(expected), "{:?}\n{}", code, text(&buf));
        assert!(app.tool_follow);
        assert_eq!(app.tool_scroll, 0);
    }
}

#[test]
fn a_tiny_viewer_never_seats_the_cursor_outside_the_frame() {
    let mut app = App::new();
    app.input.set_text("a long draft 世界");
    let mut mirror = MirrorView::default();
    for width in [1, 2, 3, 7, 19, 42] {
        for height in 1..8 {
            let area = Rect::new(0, 0, width, height);
            let (_, cursor) = mirror.render(&mut app, area, None);
            assert!(
                cursor.is_none_or(|(x, y)| x < width && y < height),
                "{area:?} {cursor:?}"
            );
        }
    }
}
