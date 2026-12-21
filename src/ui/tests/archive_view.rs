//! The `/archive` confirmation page (`docs/sessions/archive.md`).

use super::*;
use crate::ui::archive_view::{archive_menu_rows, archive_view_lines};
use crate::ui::theme::{model_meta_color, model_selected_color};
use crate::ui::wrap::cols;

/// An app with a conversation and the page open (the ordinary shape).
fn open_app() -> App {
    let mut app = with_session();
    app.record_user_message("hello");
    app.open_archive_confirm();
    app
}

/// The page with the highlight on row `selected`.
fn open_at(selected: usize) -> App {
    let mut app = open_app();
    app.archive_confirm.as_mut().expect("open").selected = selected;
    app
}

fn texts(app: &App, width: u16) -> Vec<String> {
    archive_view_lines(app, width).iter().map(plain).collect()
}

fn is_rule(t: &str) -> bool {
    let t = t.trim();
    !t.is_empty() && t.chars().all(|c| c == '─')
}

const IDLE_WARNING: &str = "Are you sure? This will archive the current conversation.";
const TURN_WARNING: &str = "This will stop the current turn and archive the conversation.";
const KEEP_DESC: &str = "Return to the current conversation.";
const ARCHIVE_DESC: &str = "Archive it now and start a new one; /resume lists it under Archived.";

// ===== the page =====

#[test]
fn closed_builds_nothing() {
    assert!(archive_view_lines(&with_session(), 80).is_empty());
    assert_eq!(archive_confirm_height(&with_session(), 80, 200), None);
}

#[test]
fn the_title_asks_in_the_title_dress() {
    let lines = archive_view_lines(&open_app(), 80);
    let title = lines
        .iter()
        .find(|line| plain(line).contains("Archive this conversation?"))
        .expect("the title row");
    assert!(wears_the_title_dress(title), "{title:?}");
}

#[test]
fn the_page_is_framed_with_title_warning_answers_description_and_hint() {
    let texts = texts(&open_app(), 100);
    assert!(is_rule(texts.first().expect("a top rule")), "top rule");
    assert!(is_rule(texts.last().expect("a bottom rule")), "bottom rule");
    for expect in [
        "Archive this conversation?",
        IDLE_WARNING,
        "❯ 1. No, don't archive",
        "  2. Yes, archive",
        KEEP_DESC,
        "↑↓ navigate  enter select  esc close",
    ] {
        assert!(
            texts.iter().any(|t| t.contains(expect)),
            "{expect:?} is on the page: {texts:?}"
        );
    }
}

#[test]
fn the_warning_says_a_running_turn_will_stop() {
    // Derived on every frame from the turn state, never stored: it says
    // what Yes does now.
    let mut app = open_app();
    app.begin_stream();
    let running = texts(&app, 100);
    assert!(
        running.iter().any(|t| t.contains(TURN_WARNING)),
        "{running:?}"
    );
    assert!(
        !running.iter().any(|t| t.contains(IDLE_WARNING)),
        "one warning at a time: {running:?}"
    );
    let idle = texts(&open_app(), 100);
    assert!(!idle.iter().any(|t| t.contains(TURN_WARNING)), "{idle:?}");
}

#[test]
fn each_row_reads_its_answer_and_nothing_after() {
    let texts = texts(&open_app(), 80);
    for expect in ["❯ 1. No, don't archive", "2. Yes, archive"] {
        assert!(
            texts.iter().any(|t| t.trim() == expect),
            "the row reads {expect:?} and nothing more: {texts:?}"
        );
    }
}

#[test]
fn the_description_follows_the_highlight() {
    let keep = texts(&open_at(0), 100);
    assert!(keep.iter().any(|t| t.contains(KEEP_DESC)), "{keep:?}");
    assert!(!keep.iter().any(|t| t.contains("/resume")), "{keep:?}");
    let archive = texts(&open_at(1), 100);
    assert!(
        archive.iter().any(|t| t.contains(ARCHIVE_DESC)),
        "the Yes row says where the conversation goes: {archive:?}"
    );
    assert!(
        !archive.iter().any(|t| t.contains(KEEP_DESC)),
        "only the highlighted row's description shows: {archive:?}"
    );
}

#[test]
fn the_selection_lights_its_row() {
    for selected in 0..2 {
        let lines = archive_view_lines(&open_at(selected), 100);
        for (i, label) in ["No, don't archive", "Yes, archive"].iter().enumerate() {
            let line = lines
                .iter()
                .find(|l| plain(l).contains(label))
                .unwrap_or_else(|| panic!("{label} row"));
            assert_eq!(
                plain(line).contains('❯'),
                i == selected,
                "{label}: the ❯ marks the selection"
            );
            let span = line
                .spans
                .iter()
                .find(|s| s.content.contains(label))
                .expect("the label span");
            if i == selected {
                assert_eq!(span.style.fg, Some(model_selected_color()));
                assert!(span.style.add_modifier.contains(Modifier::BOLD));
            } else {
                assert_ne!(span.style.fg, Some(model_selected_color()));
            }
        }
        // The warning and the description are dim.
        for needle in [IDLE_WARNING, KEEP_DESC, ARCHIVE_DESC] {
            if let Some(line) = lines.iter().find(|l| plain(l).contains(needle)) {
                for span in line.spans.iter().filter(|s| !s.content.trim().is_empty()) {
                    assert_eq!(span.style.fg, Some(model_meta_color()), "{needle}");
                }
            }
        }
    }
}

#[test]
fn the_page_never_exceeds_the_width_and_never_cuts_a_word() {
    for width in [20u16, 24, 40, 60, 80, 120] {
        for selected in 0..2 {
            let lines = archive_view_lines(&open_at(selected), width);
            for line in &lines {
                assert!(
                    cols(&plain(line)) <= width as usize,
                    "width {width} selection {selected}: {:?} overflows",
                    plain(line)
                );
            }
            // The warning wraps rather than being cut: its last word is
            // still on the page.
            let joined = lines.iter().map(plain).collect::<Vec<_>>().join(" ");
            assert!(
                joined.contains("conversation."),
                "width {width}: the warning was cut: {joined:?}"
            );
        }
    }
}

#[test]
fn a_narrow_hint_keeps_the_key_that_closes() {
    // Whole clauses give way, the move first; the way out never does
    // (docs/architecture/tui-design.md *Hints*).
    let narrow = texts(&open_app(), 30);
    assert_eq!(narrow[narrow.len() - 2], "  enter select  esc close");
    let narrower = texts(&open_app(), 20);
    assert_eq!(narrower[narrower.len() - 2], "  esc close");
}

#[test]
fn no_page_ever_stacks_two_blank_rows() {
    for width in [30u16, 80] {
        for selected in 0..2 {
            let app = open_at(selected);
            let texts: Vec<String> = texts(&app, width)
                .iter()
                .map(|t| t.trim_end().to_string())
                .collect();
            for pair in texts.windows(2) {
                assert!(
                    !(pair[0].is_empty() && pair[1].is_empty()),
                    "width {width} selection {selected} stacked two blank rows: {texts:?}"
                );
            }
            assert_frame_hugs_content(
                &format!("width {width} selection {selected}"),
                &archive_view_lines(&app, width),
            );
        }
    }
}

#[test]
fn height_is_the_line_count_clamped_to_the_terminal() {
    let app = open_app();
    let lines = archive_view_lines(&app, 80).len() as u16;
    assert_eq!(archive_menu_rows(&app, 80), lines);
    assert_eq!(
        archive_confirm_height(&app, 80, 200),
        Some(lines),
        "an idle app has no strip above the page"
    );
    assert_eq!(
        archive_confirm_height(&app, 80, 6),
        Some(6),
        "clamped to a short terminal"
    );
}

#[test]
fn the_page_flows_like_its_family() {
    // A short terminal bottom-anchors the page and flows the skipped top
    // into scrollback (docs/architecture/view-flow.md).
    let app = open_app();
    let page = archive_view_lines(&app, 80).len();
    let flow = crate::ui::view_flow(&app, 80, 6, 1000).expect("flows on a 6-row terminal");
    assert_eq!(flow.lines.len(), page - 6, "the skipped top flows");
}

#[test]
fn render_paints_the_lines_and_the_cursor_hides_seated_on_the_marker() {
    let app = open_app();
    let height = archive_confirm_height(&app, 80, 200).expect("open");
    let mut buf = buffer(80, height);
    render_archive_confirm(buf.area, &mut buf, &app);
    assert!(row(&buf, 0, 80).starts_with('─'));
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    for expect in ["No, don't archive", "Yes, archive"] {
        assert!(
            painted.iter().any(|r| r.contains(expect)),
            "{expect} painted: {painted:?}"
        );
    }
    // No text entry: no hardware cursor, while its seat tracks the ❯ row.
    assert!(
        !cursor_visible(&app),
        "a page with no field shows no cursor"
    );
    let area = Rect::new(0, 0, 80, height);
    let marker_row = (0..height)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the selected row wears the marker");
    assert_eq!(cursor_position(area, &app), (2, marker_row));
    let app = open_at(1);
    let mut buf = buffer(80, height);
    render_archive_confirm(buf.area, &mut buf, &app);
    let moved = (0..height)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the marker moved");
    assert_eq!(moved, marker_row + 1);
    assert_eq!(cursor_position(area, &app), (2, moved));
}

#[test]
fn the_live_region_paints_the_page_in_the_composers_place() {
    // `render_live` hands the page the rows under the strip, as it does
    // every composer-replacing page.
    let app = open_app();
    let height = archive_confirm_height(&app, 80, 200).expect("open");
    let mut buf = buffer(80, height);
    render_live(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(
        painted
            .iter()
            .any(|r| r.contains("Archive this conversation?")),
        "{painted:?}"
    );
    assert!(
        !painted
            .iter()
            .any(|r| r.trim_start().starts_with("❯ hello")),
        "the composer gave the page its seat: {painted:?}"
    );
}
