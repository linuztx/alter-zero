//! The prompt suggestion in the empty input box
//! (`docs/input/prompt-suggestion.md`).

use super::*;
use crate::prompt_suggestion::SuggestionAnswer;
use crate::ui::layout::{live_height_for, live_rows, strip_paint_rows};
use crate::ui::menu::shortcuts_for_app;
use crate::ui::theme::{VIEW_RULE, prompt_color, prompt_suggestion_color};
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

/// The region as painted `width` columns wide, on a screen tall enough for all
/// of it.
fn painted(app: &App, width: u16) -> Buffer {
    let footer = footer_rows(app, width);
    let height = live_height(app.composer(), width, 60, false, 0, 0, 0, 0, 0, footer, 0);
    let mut buf = buffer(width, height);
    render_live(buf.area, &mut buf, app);
    buf
}

/// The composer's rows, between its two rules.
fn box_rows(buf: &Buffer) -> Vec<String> {
    let width = buf.area.width;
    (1..buf.area.height)
        .map(|y| row(buf, y, width).trim_end().to_string())
        .take_while(|text| !text.starts_with(VIEW_RULE))
        .collect()
}

/// The composer's first row, and the colour its words are in.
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
fn a_short_suggestion_moves_neither_the_box_nor_the_caret() {
    let with = suggesting("yes, push it");
    let mut without = suggesting("yes, push it");
    without.settings_mut().prompt_suggestions = false;
    let (shown, bare) = (painted(&with, 40), painted(&without, 40));
    assert_eq!(shown.area, bare.area);
    assert_eq!(
        cursor_position(shown.area, &with),
        cursor_position(bare.area, &without)
    );
}

#[test]
fn a_long_suggestion_wraps_as_the_draft_tab_makes_of_it() {
    // Every word of it shows, on the rows it keeps once it is typed text:
    // Tab changes its colour and moves the caret, and nothing else.
    let text = "write a regression test for the wrap bug in src/ui/wrap.rs";
    let wide = "はい、ステージング環境で結合テストを実行してください".repeat(2);
    let path = format!("open {}", "src/ui/layout/".repeat(8));
    for (text, width) in [text, &wide, &path]
        .into_iter()
        .flat_map(|text| [80, 40, 30, 20, 8].map(|width| (text, width)))
    {
        let mut app = suggesting(text);
        let suggested = painted(&app, width);
        let rows = box_rows(&suggested);
        assert!(!rows.concat().contains('…'), "{width} columns: {rows:?}");
        for (y, line) in (1..).zip(&rows) {
            for x in (2..width).filter(|&x| !suggested[(x, y)].symbol().trim().is_empty()) {
                let ink = suggested[(x, y)].fg;
                assert_eq!(ink, prompt_suggestion_color(), "{width} columns: {line}");
            }
        }
        assert_eq!(
            cursor_position(suggested.area, &app),
            (2, 1),
            "{width} columns: the caret is where the first character typed goes"
        );

        press(&mut app, KeyCode::Tab);
        let taken = painted(&app, width);
        assert_eq!(taken.area, suggested.area, "{width} columns");
        assert_eq!(box_rows(&taken), rows, "{width} columns");
    }
    assert_eq!(
        box_rows(&painted(&suggesting(text), 30)),
        [
            "❯ write a regression test",
            "  for the wrap bug in",
            "  src/ui/wrap.rs"
        ]
    );
}

#[test]
fn typing_over_a_long_suggestion_takes_its_rows_back() {
    let mut app = suggesting("write a regression test for the wrap bug");
    assert_eq!(box_rows(&painted(&app, 30)).len(), 2);
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(box_rows(&painted(&app, 30)), ["❯ n"]);
    press(&mut app, KeyCode::Backspace);
    assert_eq!(box_rows(&painted(&app, 30)).len(), 2);
}

#[test]
fn a_suggestion_taller_than_the_screen_shows_from_its_start() {
    // As a draft too tall for its box does, around the caret.
    let app = suggesting("write a regression test for the wrap bug in src/ui/wrap.rs");
    let mut buf = buffer(20, 4);
    render_live(buf.area, &mut buf, &app);
    let first = box_rows(&buf);
    assert_eq!(first[0], "❯ write a", "{first:?}");
    assert_eq!(cursor_position(buf.area, &app), (2, 1));
}

#[test]
fn a_long_suggestion_shares_a_short_screen_as_a_draft_does() {
    // A recap being written keeps rows over the box, so both want them.
    let recapping = |taken: bool| {
        let mut app = suggesting("write a regression test for the wrap bug in src/ui/wrap.rs");
        for c in "/recap".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        assert!(app.recapping() && app.prompt_suggestion().is_some());
        if taken {
            press(&mut app, KeyCode::Tab);
        }
        app
    };
    let (suggested, taken) = (recapping(false), recapping(true));
    for height in 1..=20 {
        let reserved = |app: &App| {
            let rows = live_rows(app, 20, height);
            (
                live_height_for(app.composer(), 20, height, &rows),
                fitted_preview_rows(app, 20, height),
                strip_paint_rows(app, 20, height),
            )
        };
        assert_eq!(reserved(&suggested), reserved(&taken), "{height} rows");
        let mut buf = buffer(20, reserved(&suggested).0);
        render_live(buf.area, &mut buf, &suggested);
        let caret = cursor_position(buf.area, &suggested);
        assert!(buf.area.contains(caret.into()), "{height} rows: {caret:?}");
    }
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
