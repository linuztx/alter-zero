//! The quit confirmation (`docs/sessions/background-conversations.md`
//! *Quitting*): `/archive`'s page, asking before a quit stops the
//! conversations still running in the background.

use std::time::Duration;

use super::*;
use crate::app::{BackgroundConversation, ConversationState};
use crate::ui::quit_view::{quit_confirm_height, quit_view_lines, render_quit_confirm};
use crate::ui::theme::{model_id_color, model_meta_color, model_selected_color};
use crate::ui::wrap::cols;

/// A conversation running in the background.
fn running(id: u64) -> BackgroundConversation {
    BackgroundConversation {
        id,
        title: format!("Conversation {id}"),
        state: ConversationState::Working,
        runtime: Duration::ZERO,
        waiting: None,
        agents: 0,
        shells: 0,
        running: true,
        turn_running: true,
        failed: false,
        path: None,
    }
}

/// The page open over `count` running conversations.
fn open_app(count: u64) -> App {
    let mut app = with_session();
    app.set_background_conversations((1..=count).map(running).collect());
    app.open_quit_confirm();
    app
}

fn texts(app: &App, width: u16) -> Vec<String> {
    quit_view_lines(app, width)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

#[test]
fn closed_builds_nothing() {
    assert!(quit_view_lines(&with_session(), 80).is_empty());
    assert_eq!(quit_confirm_height(&with_session(), 80, 200), None);
}

#[test]
fn the_page_reads_question_warning_answers_description_hint() {
    assert_eq!(
        texts(&open_app(2), 100),
        [
            "─".repeat(100).as_str(),
            "  Quit and stop 2 running conversations?",
            "",
            "  Quitting stops every running turn, agent and shell.",
            "",
            "  ❯ 1. Stay in Alter Zero",
            "    2. Stop and quit",
            "",
            "  Return to the conversation and leave the rest running.",
            "",
            "  ↑↓ navigate  enter select  esc close",
            "─".repeat(100).as_str(),
        ]
    );
}

#[test]
fn the_count_agrees_with_its_noun() {
    assert!(
        texts(&open_app(1), 100).contains(&"  Quit and stop 1 running conversation?".to_string())
    );
}

#[test]
fn the_title_asks_in_the_title_dress() {
    let lines = quit_view_lines(&open_app(2), 80);
    assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
}

#[test]
fn the_highlighted_answer_is_one_colour_and_its_description_follows() {
    let mut app = open_app(2);
    app.quit_confirm.as_mut().expect("open").selected = 1;
    let lines = quit_view_lines(&app, 100);
    let quit = lines
        .iter()
        .find(|line| plain(line).contains("Stop and quit"))
        .expect("the quit row");
    for span in quit
        .spans
        .iter()
        .filter(|span| !span.content.trim().is_empty())
    {
        assert_eq!(span.style.fg, Some(model_selected_color()), "{span:?}");
    }
    let label = quit.spans.last().expect("the label");
    assert!(label.style.add_modifier.contains(Modifier::BOLD));
    let stay = lines
        .iter()
        .find(|line| plain(line).contains("Stay in Alter Zero"))
        .expect("the stay row");
    assert_eq!(
        stay.spans.last().expect("the label").style.fg,
        Some(model_id_color())
    );
    assert!(
        texts(&app, 100)
            .contains(&"  Each conversation stays saved, and /resume opens it again.".to_string())
    );
    let hint = &lines[lines.len() - 2];
    assert_eq!(hint.spans[1].style.fg, Some(model_meta_color()));
}

#[test]
fn every_width_fits_and_hugs_its_frame() {
    let app = open_app(2);
    for width in [12u16, 20, 40, 100] {
        let lines = quit_view_lines(&app, width);
        assert_frame_hugs_content(&format!("width {width}"), &lines);
        for text in texts(&app, width) {
            assert!(cols(&text) <= usize::from(width), "{width}: {text:?}");
        }
    }
}

#[test]
fn height_is_the_line_count_and_the_hidden_cursor_sits_on_the_marker() {
    let app = open_app(2);
    let lines = u16::try_from(quit_view_lines(&app, 80).len()).unwrap();
    assert_eq!(quit_confirm_height(&app, 80, 200), Some(lines));
    let mut buf = buffer(80, lines);
    render_quit_confirm(buf.area, &mut buf, &app);
    assert!(painted_title_wears_the_dress(&buf, 1));
    assert!(!cursor_visible(&app), "no text entry, no cursor");
    let marker = (0..lines)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the highlighted answer wears the marker");
    assert_eq!(
        cursor_position(Rect::new(0, 0, 80, lines), &app),
        (2, marker)
    );
}

#[test]
fn the_page_covers_the_open_elsewhere_notice_it_was_raised_from() {
    let mut app = with_session();
    app.set_background_conversations(vec![running(1)]);
    app.show_open_elsewhere();
    app.open_quit_confirm();
    let height = 30;
    let mut buf = buffer(80, height);
    render_live(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(
        painted
            .iter()
            .any(|row| row.contains("Quit and stop 1 running conversation?")),
        "{painted:#?}"
    );
}
