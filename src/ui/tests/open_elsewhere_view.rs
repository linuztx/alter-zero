//! The notice a conversation open in another app shows in place of the
//! composer (`docs/sessions/session-lock.md`).

use super::*;
use crate::app::{OPEN_ELSEWHERE_BODY, OPEN_ELSEWHERE_TITLE};
use crate::ui::open_elsewhere_view::{open_elsewhere_lines, open_elsewhere_rows};
use crate::ui::theme::{model_meta_color, model_selected_color};

/// The notice, showing.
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

/// The title row with `r to retry` right-aligned on it: two columns in from
/// the edge, the inset's mirror.
fn title_with_retry(width: usize) -> String {
    let title = format!("  🔒  {OPEN_ELSEWHERE_TITLE}");
    let gap = width - crate::ui::wrap::cols(&title) - "r to retry".len() - 2;
    format!("{title}{}r to retry", " ".repeat(gap))
}

#[test]
fn closed_builds_nothing() {
    assert!(open_elsewhere_lines(&with_session(), 80, TALL).is_empty());
    assert_eq!(open_elsewhere_height(&with_session(), 80, 200), None);
}

#[test]
fn the_page_reads_the_title_and_its_retry_key_the_body_and_the_hints() {
    let rule = "─".repeat(80);
    assert_eq!(
        page_at(&open(), 80, TALL),
        [
            rule.as_str(),
            title_with_retry(80).as_str(),
            "      Close it there and press R to continue here.",
            "",
            "  r retry · f fork · esc new chat · q quit · ctrl+o transcript",
            rule.as_str(),
        ]
    );
}

#[test]
fn the_title_wears_the_dress_and_the_keys_light_in_the_accent() {
    let lines = open_elsewhere_lines(&open(), 80, TALL);
    let title = &lines[1];
    // The words of the title, without the lock before them and the retry
    // key after them (the dress check skips the blank spans between).
    let dress = Line::from(
        title
            .spans
            .iter()
            .filter(|s| !["🔒", "r", " to retry"].contains(&s.content.as_ref()))
            .cloned()
            .collect::<Vec<_>>(),
    );
    assert!(wears_the_title_dress(&dress), "{title:?}");
    // The lock is a span of its own: the hidden cursor seats on it.
    assert!(title.spans.iter().any(|s| s.content == "🔒"), "{title:?}");
    // The last span of `text` on `line`: the title's dress colours it a
    // span a letter, so a key that is also a letter of the title comes
    // after it.
    let span = |line: &Line<'static>, text: &str| {
        line.spans
            .iter()
            .rev()
            .find(|s| s.content == text)
            .cloned()
            .unwrap_or_else(|| panic!("{text:?} in {line:?}"))
    };
    assert_eq!(span(title, "r").style.fg, Some(model_selected_color()));
    assert_eq!(span(title, " to retry").style.fg, Some(model_meta_color()));
    let body = &lines[2];
    assert_eq!(
        span(body, OPEN_ELSEWHERE_BODY).style.fg,
        Some(model_meta_color())
    );
    let hints = &lines[4];
    for key in ["r", "f", "esc", "q", "ctrl+o"] {
        assert_eq!(
            span(hints, key).style.fg,
            Some(model_selected_color()),
            "{key}"
        );
    }
    assert_eq!(span(hints, " fork").style.fg, Some(model_meta_color()));
}

#[test]
fn the_retry_key_takes_a_row_of_its_own_once_the_title_row_cannot_seat_it() {
    // Sixty columns seat both, two apart and two in from the edge.
    assert_eq!(page_at(&open(), 60, TALL)[1], title_with_retry(60));
    assert_eq!(
        page_at(&open(), 59, TALL)[1..4],
        [
            format!("  🔒  {OPEN_ELSEWHERE_TITLE}"),
            "      r to retry".to_string(),
            "      Close it there and press R to continue here.".to_string(),
        ]
    );
}

#[test]
fn the_title_and_the_body_wrap_at_the_title_column() {
    assert_eq!(
        page_at(&open(), 40, TALL),
        [
            "─".repeat(40).as_str(),
            "  🔒  This conversation is open in",
            "      another app",
            "      r to retry",
            "      Close it there and press R to",
            "      continue here.",
            "",
            "  r retry · f fork · esc new chat",
            "─".repeat(40).as_str(),
        ]
    );
}

#[test]
fn the_hint_row_sheds_pairs_from_the_right_rather_than_wrap_or_cut_one() {
    let hint = |width: u16| {
        page_at(&open(), width, TALL)[..]
            .iter()
            .rev()
            .nth(1)
            .cloned()
    };
    assert_eq!(
        hint(62).as_deref(),
        Some("  r retry · f fork · esc new chat · q quit · ctrl+o transcript")
    );
    assert_eq!(
        hint(61).as_deref(),
        Some("  r retry · f fork · esc new chat · q quit")
    );
    assert_eq!(hint(20).as_deref(), Some("  r retry · f fork"));
    assert_eq!(hint(9).as_deref(), Some("  r retry"));
    // Not even one pair fits: the row and the blank above it go.
    let tiny = page_at(&open(), 8, TALL);
    assert!(!tiny.iter().any(|row| row.contains("retry ·")), "{tiny:#?}");
    assert!(
        !tiny.iter().any(|row| row.ends_with("  r retry")),
        "{tiny:#?}"
    );
}

#[test]
fn every_page_fits_the_width_and_hugs_its_frame() {
    let app = open();
    for width in [6u16, 8, 12, 20, 30, 40, 59, 60, 61, 62, 80, 120] {
        for height in 1..=12u16 {
            let lines = open_elsewhere_lines(&app, width, height);
            let what = format!("width {width} on {height} rows");
            assert_frame_hugs_content(&what, &lines);
            let texts = page_at(&app, width, height);
            for pair in texts.windows(2) {
                assert!(
                    !(pair[0].is_empty() && pair[1].is_empty()),
                    "{what}: {texts:#?}"
                );
            }
            for line in &lines {
                assert!(
                    line.width() <= width as usize,
                    "{what}: {:?} overflows",
                    plain(line)
                );
            }
        }
    }
}

#[test]
fn a_short_terminal_drops_the_hints_first() {
    let app = open();
    let whole = page_at(&app, 80, TALL);
    let short = page_at(&app, 80, whole.len() as u16 - 1);
    let rule = "─".repeat(80);
    assert_eq!(
        short,
        [
            rule.as_str(),
            title_with_retry(80).as_str(),
            "      Close it there and press R to continue here.",
            rule.as_str(),
        ]
    );
}

#[test]
fn height_is_the_line_count_and_a_shorter_terminal_flows() {
    let app = open();
    let lines = open_elsewhere_lines(&app, 80, TALL).len() as u16;
    assert_eq!(open_elsewhere_rows(&app, 80, TALL), lines);
    assert_eq!(open_elsewhere_height(&app, 80, 200), Some(lines));
    assert_eq!(open_elsewhere_height(&app, 80, 3), Some(3), "clamped");
    // Shorter than the smallest page: bottom-anchored, the top flowing into
    // scrollback like its family.
    let page = open_elsewhere_lines(&app, 80, 3).len();
    let flow = crate::ui::view_flow(&app, 80, 3, 1000).expect("flows on 3 rows");
    assert_eq!(flow.lines.len(), page - 3);
}

#[test]
fn render_paints_the_notice_and_the_cursor_hides_seated_on_the_lock() {
    let app = open();
    let height = open_elsewhere_height(&app, 80, 200).unwrap();
    let area = Rect::new(0, 0, 80, height);
    let mut buf = buffer(80, height);
    render_live(area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(painted[0].starts_with('─'), "{painted:#?}");
    let title = (0..height)
        .find(|&y| row(&buf, y, 80).contains(OPEN_ELSEWHERE_TITLE))
        .expect("the title is painted");
    assert_eq!(buf[(2, title)].symbol(), "🔒");
    assert!(row(&buf, title, 80).trim_end().ends_with("r to retry"));
    assert!(
        !painted.iter().any(|r| r.contains('❯')),
        "no composer: {painted:#?}"
    );
    assert!(!cursor_visible(&app), "nothing to type into, so no cursor");
    assert_eq!(cursor_position(area, &app), (2, title));
}
