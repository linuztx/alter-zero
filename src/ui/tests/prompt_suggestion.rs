//! The prompt suggestion in the empty input box
//! (`docs/input/prompt-suggestion.md`).

use super::*;
use crate::prompt_suggestion::SuggestionAnswer;
use crate::ui::menu::shortcuts_for_app;
use crate::ui::theme::{prompt_color, prompt_suggestion_color};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// A conversation whose next message is suggested to be `text`.
fn suggesting(text: &str) -> App {
    let mut app = App::new();
    app.record_user_message("fix CI");
    app.begin_stream();
    app.push_chunk("Fixed. Shall I push it?");
    app.finish_stream();
    app.end_turn(1);
    let round = app.prompt_suggestion_request().expect("one is due").round();
    app.apply_prompt_suggestion(SuggestionAnswer {
        round,
        suggestion: Some(text.to_string()),
        usage: None,
    });
    app
}

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// The region as painted `width` columns wide.
fn painted(app: &App, width: u16) -> Buffer {
    let footer = footer_rows(app, width);
    let height = live_height(&app.input, width, 24, false, 0, 0, 0, 0, 0, footer, 0);
    let mut buf = buffer(width, height);
    render_live(buf.area, &mut buf, app);
    buf
}

/// The composer's one row, and the colour its words are in.
fn composer(app: &App, width: u16) -> (String, Color) {
    let buf = painted(app, width);
    let text = row(&buf, 1, width).trim_end().to_string();
    (text, buf[(2, 1)].fg)
}

#[test]
fn a_suggestion_is_dim_until_tab_makes_it_the_users_own() {
    let mut app = suggesting("yes, push it");
    let (text, ink) = composer(&app, 60);
    assert_eq!(text, "❯ yes, push it");
    assert_eq!(ink, prompt_suggestion_color());
    let buf = painted(&app, 60);
    assert_eq!(buf[(0, 1)].fg, prompt_color(), "the prompt keeps its own");

    press(&mut app, KeyCode::Tab);
    let (text, ink) = composer(&app, 60);
    assert_eq!(text, "❯ yes, push it");
    assert_eq!(ink, Color::Reset, "typed text's ink");
}

#[test]
fn typing_replaces_the_suggestion_on_screen_and_deleting_brings_it_back() {
    let mut app = suggesting("yes, push it");
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(composer(&app, 60), ("❯ n".to_string(), Color::Reset));
    press(&mut app, KeyCode::Backspace);
    let (text, ink) = composer(&app, 60);
    assert_eq!(text, "❯ yes, push it");
    assert_eq!(ink, prompt_suggestion_color());
}

#[test]
fn a_suggestion_moves_neither_the_box_nor_the_caret() {
    // It lands on its own, under a user who may be about to type.
    let long = "write a regression test for the wrap bug in src/ui/wrap.rs";
    let with = suggesting(long);
    let mut without = suggesting(long);
    without.settings_mut().prompt_suggestions = false;
    for width in [80, 40, 20, 8] {
        let (shown, bare) = (painted(&with, width), painted(&without, width));
        assert_eq!(shown.area, bare.area, "{width} columns");
        assert_eq!(
            cursor_position(shown.area, &with),
            cursor_position(bare.area, &without),
            "{width} columns"
        );
    }
}

#[test]
fn a_suggestion_too_long_for_its_row_says_that_it_was_cut() {
    // One row, so the box keeps its height; Tab shows the whole of it before
    // it is sent.
    let mut app = suggesting("write a regression test for the wrap bug");
    let (text, _) = composer(&app, 30);
    assert_eq!(text, "❯ write a regression test f…");
    press(&mut app, KeyCode::Tab);
    let footer = footer_rows(&app, 30);
    let height = live_height(&app.input, 30, 24, false, 0, 0, 0, 0, 0, footer, 0);
    let mut buf = buffer(30, height);
    render_live(buf.area, &mut buf, &app);
    assert_eq!(row(&buf, 1, 30).trim_end(), "❯ write a regression test");
    assert_eq!(row(&buf, 2, 30).trim_end(), "  for the wrap bug");
}

#[test]
fn the_shortcuts_band_says_what_tab_does_now() {
    let mut app = suggesting("yes, push it");
    let band = |app: &App| -> String {
        shortcuts_for_app(app, 80, u16::MAX)
            .iter()
            .map(plain)
            .collect::<Vec<_>>()
            .join("\n")
    };
    app.shortcuts_open = true;
    let with = band(&app);
    assert!(with.contains("tab to use suggestion"), "{with}");
    assert!(!with.contains("to queue next turn"), "{with}");
    app.settings_mut().prompt_suggestions = false;
    let without = band(&app);
    assert!(without.contains("tab to queue next turn"), "{without}");
    // Every other entry stays where it was.
    let others = |band: &str| {
        band.replace("tab to use suggestion ", "")
            .replace("tab to queue next turn", "")
    };
    assert_eq!(others(&with), others(&without));
}
