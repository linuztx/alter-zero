//! The `/goal` pages (`docs/slash-commands/goal.md`): the replace
//! confirmation, `/archive`'s shape, and the edit form, one field in the
//! `/secrets` form's frame.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::ui::goal_view::goal_menu_rows;
use crate::ui::theme::{model_meta_color, model_selected_color};
use crate::ui::wrap::cols;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

/// Put `text` in the composer and press Enter.
fn enter(app: &mut App, text: &str) {
    app.input = TextArea::from_text(text);
    app.on_key(key(KeyCode::Enter));
}

/// An app pursuing "Add retries to the upload client", asked to replace it
/// with "Port the parser to the new API", the highlight on `selected`.
fn replace_at(selected: usize) -> App {
    let mut app = with_session();
    enter(&mut app, "/goal Add retries to the upload client");
    enter(&mut app, "/goal Port the parser to the new API");
    for _ in 0..selected {
        app.on_key(key(KeyCode::Down));
    }
    assert!(app.goal_page.is_some(), "the replace page is open");
    app
}

/// An app editing the goal "Add retries to the upload client".
fn editing() -> App {
    let mut app = with_session();
    enter(&mut app, "/goal Add retries to the upload client");
    enter(&mut app, "/goal edit");
    assert!(app.goal_page.is_some(), "the edit page is open");
    app
}

fn texts(app: &App, width: u16) -> Vec<String> {
    goal_view_lines(app, width).iter().map(plain).collect()
}

fn is_rule(t: &str) -> bool {
    let t = t.trim();
    !t.is_empty() && t.chars().all(|c| c == '─')
}

const NEW_OBJECTIVE: &str = "New objective: \"Port the parser to the new API\"";
const KEEP_DESC: &str =
    "Keep the current goal, \"Add retries to the upload client\", and its usage so far.";
const REPLACE_DESC: &str = "Set the new objective and start it now, from zero usage.";

// ===== closed =====

#[test]
fn closed_builds_nothing() {
    let app = with_session();
    assert!(goal_view_lines(&app, 80).is_empty());
    assert_eq!(goal_page_height(&app, 80, 200), None);
}

// ===== the replace page =====

#[test]
fn the_replace_title_asks_in_the_title_dress() {
    let lines = goal_view_lines(&replace_at(0), 80);
    let title = lines
        .iter()
        .find(|line| plain(line).contains("Replace goal?"))
        .expect("the title row");
    assert!(wears_the_title_dress(title), "{title:?}");
}

#[test]
fn the_replace_page_frames_the_question_the_answers_and_the_hint() {
    let texts = texts(&replace_at(0), 100);
    assert!(is_rule(texts.first().expect("a top rule")), "{texts:?}");
    assert!(is_rule(texts.last().expect("a bottom rule")), "{texts:?}");
    for expect in [
        "Replace goal?",
        NEW_OBJECTIVE,
        "❯ 1. Keep current goal",
        "  2. Replace goal",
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
fn the_description_follows_the_highlight() {
    let keep = texts(&replace_at(0), 100);
    assert!(keep.iter().any(|t| t.contains(KEEP_DESC)), "{keep:?}");
    assert!(!keep.iter().any(|t| t.contains(REPLACE_DESC)), "{keep:?}");
    let replace = texts(&replace_at(1), 100);
    assert!(
        replace.iter().any(|t| t.contains(REPLACE_DESC)),
        "{replace:?}"
    );
    assert!(
        !replace.iter().any(|t| t.contains(KEEP_DESC)),
        "{replace:?}"
    );
}

#[test]
fn the_selection_lights_its_row_and_the_rest_is_dim() {
    for selected in 0..2 {
        let lines = goal_view_lines(&replace_at(selected), 100);
        for (i, label) in ["Keep current goal", "Replace goal"].iter().enumerate() {
            let line = lines
                .iter()
                .find(|l| {
                    plain(l)
                        .trim_start()
                        .trim_start_matches('❯')
                        .trim_start()
                        .ends_with(label)
                })
                .unwrap_or_else(|| panic!("{label} row"));
            assert_eq!(plain(line).contains('❯'), i == selected, "{label}");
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
        for needle in [NEW_OBJECTIVE, KEEP_DESC, REPLACE_DESC] {
            if let Some(line) = lines.iter().find(|l| plain(l).contains(needle)) {
                for span in line.spans.iter().filter(|s| !s.content.trim().is_empty()) {
                    assert_eq!(span.style.fg, Some(model_meta_color()), "{needle}");
                }
            }
        }
    }
}

#[test]
fn a_long_objective_is_quoted_cut_on_an_ellipsis() {
    let mut app = with_session();
    enter(&mut app, "/goal Ship it");
    let long = "word ".repeat(80);
    enter(&mut app, &format!("/goal {long}"));
    let joined = texts(&app, 100).join(" ");
    assert!(joined.contains("…\""), "{joined:?}");
}

// ===== the edit page =====

#[test]
fn the_edit_page_frames_the_field_under_its_title() {
    let lines = goal_view_lines(&editing(), 100);
    let texts: Vec<String> = lines.iter().map(plain).collect();
    assert!(is_rule(texts.first().expect("a top rule")), "{texts:?}");
    assert!(is_rule(texts.last().expect("a bottom rule")), "{texts:?}");
    let title = lines
        .iter()
        .find(|line| plain(line).contains("Edit goal"))
        .expect("the title row");
    assert!(wears_the_title_dress(title), "{title:?}");
    for expect in [
        "Saving keeps the goal's status and its usage so far.",
        "  ❯ Add retries to the upload client",
        "enter save  esc close",
    ] {
        assert!(
            texts.iter().any(|t| t.contains(expect)),
            "{expect:?} is on the page: {texts:?}"
        );
    }
}

#[test]
fn the_blurb_says_a_finished_goal_starts_again() {
    let mut app = with_session();
    enter(&mut app, "/goal Ship it");
    app.apply_goal_change(crate::goal::GoalChange::Status(
        crate::goal::GoalStatus::Complete,
    ));
    enter(&mut app, "/goal edit");
    let texts = texts(&app, 100);
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Saving makes the goal active again, keeping its usage so far.")),
        "{texts:?}"
    );
}

#[test]
fn an_empty_field_shows_its_placeholder_dim() {
    let mut app = editing();
    for _ in 0.."Add retries to the upload client".len() {
        app.on_key(key(KeyCode::Backspace));
    }
    let lines = goal_view_lines(&app, 100);
    let field = lines
        .iter()
        .find(|line| plain(line).contains("Type a goal objective"))
        .expect("the placeholder row");
    let span = field
        .spans
        .iter()
        .find(|s| s.content.contains("Type a goal objective"))
        .expect("the placeholder span");
    assert_eq!(span.style.fg, Some(model_meta_color()));
}

#[test]
fn a_long_objective_wraps_under_the_marker() {
    let mut app = editing();
    for ch in " with exponential backoff and jitter".chars() {
        app.on_key(key(KeyCode::Char(ch)));
    }
    let texts = texts(&app, 40);
    let first = texts
        .iter()
        .position(|t| t.starts_with("  ❯ Add retries"))
        .expect("the field's first row");
    assert!(
        texts[first + 1].starts_with("    ") && !texts[first + 1].trim().is_empty(),
        "the next row hangs under the text: {texts:?}"
    );
}

/// The whole live region painted for `app` at `width`: the strip, then
/// the page in the composer's place — and its rows as text.
fn painted(app: &App, width: u16) -> (Rect, Vec<String>) {
    let height = goal_page_height(app, width, 200).expect("open");
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, app);
    let rows = (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect();
    (area, rows)
}

#[test]
fn the_edit_caret_shows_at_the_end_of_the_text() {
    let app = editing();
    assert!(cursor_visible(&app), "a field brings the caret back");
    let (area, rows) = painted(&app, 80);
    let field_row = rows
        .iter()
        .position(|row| row.starts_with("  ❯ Add retries"))
        .expect("the field row");
    let text_end = cols("  ❯ Add retries to the upload client");
    assert_eq!(
        cursor_position(area, &app),
        (
            u16::try_from(text_end).unwrap(),
            u16::try_from(field_row).unwrap()
        )
    );
}

// ===== both =====

#[test]
fn every_state_hugs_its_frame_and_fits_the_width() {
    for width in [20u16, 30, 40, 80, 120] {
        for (what, app) in [
            ("keep", replace_at(0)),
            ("replace", replace_at(1)),
            ("edit", editing()),
        ] {
            let lines = goal_view_lines(&app, width);
            assert_frame_hugs_content(&format!("{what} at {width}"), &lines);
            for line in &lines {
                assert!(
                    cols(&plain(line)) <= usize::from(width),
                    "{what} at {width}: {:?} overflows",
                    plain(line)
                );
            }
        }
    }
}

#[test]
fn height_is_the_line_count_and_the_page_flows_when_short() {
    let app = replace_at(0);
    let lines = u16::try_from(goal_view_lines(&app, 80).len()).unwrap();
    assert_eq!(goal_menu_rows(&app, 80), lines);
    assert_eq!(
        goal_page_height(&app, 80, 200),
        Some(lines + 2),
        "the goal's resting row and its gap stay above the page"
    );
    assert_eq!(goal_page_height(&app, 80, 6), Some(6));
    let flow = crate::ui::view_flow(&app, 80, 6, 1000).expect("flows on a 6-row terminal");
    assert_eq!(
        flow.lines.len(),
        usize::from(lines) - 6,
        "the skipped top flows"
    );
}

#[test]
fn the_replace_cursor_hides_seated_on_the_marker() {
    let app = replace_at(1);
    assert!(
        !cursor_visible(&app),
        "a page with no field shows no cursor"
    );
    let (area, rows) = painted(&app, 80);
    let marker_row = rows
        .iter()
        .position(|row| row.trim_start().starts_with('❯'))
        .expect("the selected row wears the marker");
    assert!(rows[marker_row].ends_with("2. Replace goal"), "{rows:?}");
    assert_eq!(
        cursor_position(area, &app),
        (2, u16::try_from(marker_row).unwrap())
    );
}

#[test]
fn the_live_region_paints_the_page_under_the_strip_in_the_composers_place() {
    let app = replace_at(0);
    let (_, rows) = painted(&app, 80);
    assert_eq!(rows[0], "  Pursuing goal (0s)", "the strip keeps its row");
    assert_eq!(rows[1], "", "and its gap");
    assert!(rows[2].starts_with('─'), "the page's top rule: {rows:?}");
    assert!(rows.iter().any(|r| r.contains("Replace goal?")), "{rows:?}");
    assert!(
        !rows.iter().any(|r| r.contains("/goal Port")),
        "the composer gave the page its seat: {rows:?}"
    );
}

#[test]
fn render_goal_page_paints_the_built_lines() {
    let app = replace_at(0);
    let lines = goal_view_lines(&app, 80);
    let height = u16::try_from(lines.len()).unwrap();
    let mut buf = Buffer::empty(Rect::new(0, 0, 80, height));
    render_goal_page(buf.area, &mut buf, &app);
    for (y, line) in lines.iter().enumerate() {
        let row: String = (0..80)
            .map(|x| buf[(x, u16::try_from(y).unwrap())].symbol().to_string())
            .collect();
        assert_eq!(row.trim_end(), plain(line).trim_end());
    }
}
