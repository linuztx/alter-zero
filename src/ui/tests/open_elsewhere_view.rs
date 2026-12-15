//! The open-elsewhere notice (`docs/sessions/session-lock.md`) and the way
//! to live session control (`docs/sessions/agent-center.md`).

use super::*;
use crate::app::{OPEN_ELSEWHERE_TITLE, STILL_OPEN_ELSEWHERE_NOTICE};
use crate::ui::open_elsewhere_view::open_elsewhere_rows;
use crate::ui::theme::{model_meta_color, model_selected_color};
use crate::ui::wrap::cols;

/// The notice, open over a conversation.
fn open() -> App {
    let mut app = with_session();
    app.show_open_elsewhere();
    app
}

/// A terminal tall enough for the whole page.
const TALL: u16 = 200;

/// The page on a terminal `height` rows tall, as trimmed plain rows.
fn page_at(app: &App, width: u16, height: u16) -> Vec<String> {
    open_elsewhere_lines(app, width, height)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

/// The title row `width` columns wide: the glyph, the title, and `r to
/// retry` flush right two columns in, the user's mock.
fn title_row(width: usize) -> String {
    let head = format!("  🔒  {OPEN_ELSEWHERE_TITLE}");
    let gap = width - 2 - cols(&head) - cols("r to retry");
    format!("{head}{}r to retry", " ".repeat(gap))
}

/// The frame's rule, `width` columns of it.
fn rule(width: usize) -> String {
    "─".repeat(width)
}

/// The message row on a page wide enough for it.
const MESSAGE: &str = "      Close it there and press R to continue here.";

/// The hint row on a page wide enough for it.
const HINT: &str = "  r retry · f fork · n new chat · esc other chats · q quit · ← for agents";

/// The title's own spans on its row: those after the `🔒` that spell it.
fn title_spans(line: &Line<'static>) -> Vec<Span<'static>> {
    let mut spelled = String::new();
    let spans: Vec<Span<'static>> = line
        .spans
        .iter()
        .skip_while(|span| !span.content.contains('🔒'))
        .skip(1)
        .take_while(|span| {
            let more = spelled.len() < OPEN_ELSEWHERE_TITLE.len();
            spelled.push_str(&span.content);
            more
        })
        .cloned()
        .collect();
    let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
    assert_eq!(text, OPEN_ELSEWHERE_TITLE, "{line:?}");
    spans
}

#[test]
fn closed_builds_nothing() {
    assert!(open_elsewhere_lines(&with_session(), 80, TALL).is_empty());
    assert_eq!(open_elsewhere_height(&with_session(), 80, TALL), None);
}

#[test]
fn the_page_reads_the_title_and_its_retry_the_message_and_the_hint() {
    assert_eq!(
        page_at(&open(), 80, TALL),
        [
            rule(80),
            title_row(80),
            MESSAGE.to_string(),
            String::new(),
            HINT.to_string(),
            rule(80),
        ]
    );
}

#[test]
fn the_notice_offers_agents_after_quit_only_when_enabled() {
    let mut app = open();
    let private = "  r retry · f fork · n new chat · esc other chats · q quit";
    assert_eq!(page_at(&app, 80, TALL)[4], HINT);
    app.set_agent_center_enabled(false);
    assert_eq!(page_at(&app, 80, TALL)[4], private);
    assert_eq!(page_at(&app, 60, TALL)[4], private);
}

#[test]
fn a_wrapped_agents_hint_gives_way_before_the_other_shortcuts() {
    // At 60 columns the live shortcut needs a second hint row. Five rows
    // leave room for one hint row after the message and before the rule.
    let mut app = open();
    let short = page_at(&app, 60, 5);
    app.set_agent_center_enabled(false);
    assert_eq!(short, page_at(&app, 60, 5));
}

#[test]
fn the_retry_sits_flush_right_two_columns_in_wherever_it_fits_beside_the_title() {
    for width in 60u16..=120 {
        let texts = page_at(&open(), width, TALL);
        assert_eq!(texts[1], title_row(usize::from(width)), "width {width}");
        assert_eq!(cols(&texts[1]), usize::from(width) - 2, "width {width}");
    }
}

#[test]
fn a_title_with_no_room_for_the_retry_puts_it_on_its_own_row_under_the_title_text() {
    // One column short of two spaces between them.
    let texts = page_at(&open(), 59, TALL);
    assert_eq!(texts[1], format!("  🔒  {OPEN_ELSEWHERE_TITLE}"));
    assert_eq!(texts[2], "      r to retry");
    assert_eq!(texts[3], MESSAGE);
}

#[test]
fn a_narrow_page_hangs_its_text_under_the_title_and_breaks_the_hint_between_keys() {
    assert_eq!(
        page_at(&open(), 40, TALL),
        [
            rule(40),
            "  🔒  This conversation is open in".to_string(),
            "      another app".to_string(),
            "      r to retry".to_string(),
            "      Close it there and press R to".to_string(),
            "      continue here.".to_string(),
            String::new(),
            "  r retry · f fork · n new chat".to_string(),
            "  esc other chats · q quit".to_string(),
            "  ← for agents".to_string(),
            rule(40),
        ]
    );
}

#[test]
fn the_title_wears_the_page_title_dress_and_the_keys_light_in_the_accent() {
    let lines = open_elsewhere_lines(&open(), 80, TALL);
    let title = &lines[1];
    assert!(
        wears_the_title_dress(&Line::from(title_spans(title))),
        "{title:?}"
    );
    // `r to retry`: the key lit, its label dim.
    let n = title.spans.len();
    assert_eq!(title.spans[n - 2].content, "r", "{title:?}");
    assert_eq!(title.spans[n - 2].style.fg, Some(model_selected_color()));
    assert_eq!(title.spans[n - 1].content, " to retry", "{title:?}");
    assert_eq!(title.spans[n - 1].style.fg, Some(model_meta_color()));
    // The message, dim.
    for span in lines[2]
        .spans
        .iter()
        .filter(|s| !s.content.trim().is_empty())
    {
        assert_eq!(span.style.fg, Some(model_meta_color()), "{span:?}");
    }
    // The hint: each key in the accent, its label and the separators dim.
    for span in lines[4]
        .spans
        .iter()
        .filter(|s| !s.content.trim().is_empty())
    {
        let key = ["r", "f", "n", "esc", "q", "←"].contains(&span.content.as_ref());
        let ink = if key {
            model_selected_color()
        } else {
            model_meta_color()
        };
        assert_eq!(span.style.fg, Some(ink), "{span:?}");
    }
}

#[test]
fn every_page_fits_its_terminal_hugs_its_frame_and_never_flows() {
    // The notice opens on a `--continue` boot's first frame, where a flowed
    // page would purge the terminal's own scrollback when it closed, so every
    // height builds a page that fits — down to the title alone.
    let app = open();
    for width in 20u16..=100 {
        for height in 1..=12u16 {
            let lines = open_elsewhere_lines(&app, width, height);
            let texts = page_at(&app, width, height);
            let what = format!("width {width} on {height} rows");
            assert!(
                lines.len() <= usize::from(height),
                "{what}: fits: {texts:#?}"
            );
            assert!(
                crate::ui::view_flow(&app, width, height, 1000).is_none(),
                "{what}: flows"
            );
            assert!(
                texts.iter().any(|t| t.contains('🔒')),
                "{what}: the title stays: {texts:#?}"
            );
            if texts[0].starts_with('─') {
                assert_frame_hugs_content(&what, &lines);
            } else {
                assert!(
                    !texts.iter().any(|t| t.starts_with('─') || t.is_empty()),
                    "{what}: the rules go together, and no blank row stays: {texts:#?}"
                );
            }
            for pair in texts.windows(2) {
                assert!(
                    !(pair[0].is_empty() && pair[1].is_empty()),
                    "{what}: {texts:#?}"
                );
            }
            for text in &texts {
                assert!(
                    cols(text) <= usize::from(width),
                    "{what}: {text:?} overflows"
                );
            }
        }
    }
}

#[test]
fn a_short_terminal_sheds_the_gap_then_the_hint_then_the_message_then_the_rules() {
    let app = open();
    let title = title_row(80);
    assert_eq!(
        page_at(&app, 80, 5),
        [
            rule(80),
            title.clone(),
            MESSAGE.to_string(),
            HINT.to_string(),
            rule(80),
        ]
    );
    assert_eq!(
        page_at(&app, 80, 4),
        [rule(80), title.clone(), MESSAGE.to_string(), rule(80)]
    );
    assert_eq!(page_at(&app, 80, 3), [rule(80), title.clone(), rule(80)]);
    assert_eq!(page_at(&app, 80, 2), std::slice::from_ref(&title));
    assert_eq!(page_at(&app, 80, 1), [title]);
}

#[test]
fn a_wrapped_title_on_too_few_rows_for_it_is_cut_to_one() {
    // At 40 columns the title takes two rows and `r to retry` a third.
    let app = open();
    assert_eq!(
        page_at(&app, 40, 3),
        [
            "  🔒  This conversation is open in",
            "      another app",
            "      r to retry",
        ]
    );
    assert_eq!(
        page_at(&app, 40, 2),
        ["  🔒  This conversation is open in anot…"]
    );
}

#[test]
fn height_is_the_line_count_clamped_to_the_terminal() {
    let app = open();
    let lines = u16::try_from(open_elsewhere_lines(&app, 80, TALL).len()).unwrap();
    assert_eq!(open_elsewhere_rows(&app, 80, TALL), lines);
    assert_eq!(open_elsewhere_height(&app, 80, TALL), Some(lines));
    assert_eq!(
        open_elsewhere_height(&app, 80, 4),
        Some(4),
        "the four-row rung"
    );
}

#[test]
fn render_paints_the_notice_over_the_draft_and_hides_the_cursor_after_the_hint() {
    let mut app = with_session();
    app.input.set_text("a draft that must not show");
    app.show_open_elsewhere();
    let height = open_elsewhere_height(&app, 80, TALL).unwrap();
    let area = Rect::new(0, 0, 80, height);
    let mut buf = buffer(80, height);
    render_live(area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(painted[0].starts_with('─'), "{painted:#?}");
    assert!(
        painted.iter().any(|r| r.contains(OPEN_ELSEWHERE_TITLE)),
        "{painted:#?}"
    );
    assert!(
        !painted.iter().any(|r| r.contains("a draft")),
        "the draft stays out of sight: {painted:#?}"
    );
    assert!(!cursor_visible(&app), "nothing to type into, so no cursor");
    let hint = (0..height)
        .find(|&y| row(&buf, y, 80).contains("q quit"))
        .expect("the hint is painted");
    let after = u16::try_from(cols(HINT)).unwrap();
    assert_eq!(cursor_position(area, &app), (after, hint), "after the hint");
}

#[test]
fn a_retrys_toast_shows_above_the_notice() {
    let mut app = open();
    app.show_toast(STILL_OPEN_ELSEWHERE_NOTICE, ToastKind::Info);
    let page = open_elsewhere_rows(&app, 80, TALL);
    let height = open_elsewhere_height(&app, 80, TALL).unwrap();
    assert!(
        height > page,
        "the strip keeps the toast's rows above the page"
    );
    let area = Rect::new(0, 0, 80, height);
    let mut buf = buffer(80, height);
    render_live(area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    let toast = painted
        .iter()
        .position(|r| r.contains(STILL_OPEN_ELSEWHERE_NOTICE))
        .expect("the toast is painted");
    let rule = painted
        .iter()
        .position(|r| r.starts_with('─'))
        .expect("the page's rule");
    assert!(toast < rule, "{painted:#?}");
}
