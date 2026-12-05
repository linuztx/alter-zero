//! The **Agents** page (`docs/sessions/live-sessions.md`).

use super::*;
use crate::app::{LiveSession, LiveSessionState};
use crate::ui::sessions_view::{sessions_menu_rows, sessions_view_lines};
use crate::ui::theme::{
    ask_warning_color, model_meta_color, model_selected_color, sessions_done_color,
    sessions_working_color,
};
use crate::ui::wrap::cols;
use LiveSessionState::{Done, NeedsInput, Ready, Working};

/// The page open over `rows` (title and state), row `current` on screen.
fn open_app(rows: &[(Option<&str>, LiveSessionState)], current: usize) -> App {
    let mut app = with_session();
    app.set_live_sessions(
        rows.iter()
            .enumerate()
            .map(|(i, (title, state))| LiveSession {
                title: title.map(str::to_string),
                state: *state,
                current: i == current,
            })
            .collect(),
    );
    app.open_sessions_page();
    app
}

/// Three agents: a working one on screen, one waiting, a fresh one.
fn three() -> App {
    open_app(
        &[
            (Some("Fix the flaky login test"), Working),
            (Some("Draft the release notes"), NeedsInput),
            (None, Ready),
        ],
        0,
    )
}

/// The page with the highlight on row `selected`.
fn three_at(selected: usize) -> App {
    let mut app = three();
    app.sessions_page.as_mut().expect("open").selected = selected;
    app
}

fn texts(app: &App, width: u16) -> Vec<String> {
    sessions_view_lines(app, width).iter().map(plain).collect()
}

fn is_rule(t: &str) -> bool {
    let t = t.trim();
    !t.is_empty() && t.chars().all(|c| c == '─')
}

/// The text row that carries `needle`.
fn row_with<'a>(texts: &'a [String], needle: &str) -> &'a str {
    texts
        .iter()
        .find(|t| t.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} on the page: {texts:?}"))
}

#[test]
fn closed_builds_nothing() {
    assert!(sessions_view_lines(&with_session(), 80).is_empty());
    assert_eq!(sessions_page_height(&with_session(), 80, 200), None);
}

#[test]
fn the_title_wears_the_title_dress() {
    let lines = sessions_view_lines(&three(), 80);
    let title = lines
        .iter()
        .find(|line| plain(line).trim() == "Agents")
        .expect("the title row");
    assert!(wears_the_title_dress(title), "{title:?}");
}

#[test]
fn the_page_is_framed_with_title_blurb_rows_and_hint() {
    let texts = texts(&three(), 80);
    assert!(is_rule(texts.first().expect("a top rule")), "top rule");
    assert!(is_rule(texts.last().expect("a bottom rule")), "bottom rule");
    for expect in [
        "Each agent is its own conversation, working on while you are in another.",
        "❯ 1. Fix the flaky login test (current)",
        "  2. Draft the release notes",
        "  3. New agent",
        "↑↓ navigate  enter switch  n new  x end  esc close",
    ] {
        assert!(
            texts.iter().any(|t| t.contains(expect)),
            "{expect:?} is on the page: {texts:?}"
        );
    }
}

#[test]
fn each_row_ends_on_its_status() {
    let texts = texts(&three(), 80);
    assert!(row_with(&texts, "Fix the flaky").ends_with("working"));
    assert!(row_with(&texts, "Draft the release").ends_with("needs input"));
    assert!(row_with(&texts, "New agent").ends_with("ready"));
    let done = open_app(&[(Some("a"), Ready), (Some("b"), Done)], 0);
    assert!(row_with(&texts_of(&done), "2. b").ends_with("done"));
}

fn texts_of(app: &App) -> Vec<String> {
    texts(app, 80)
}

#[test]
fn the_statuses_line_up_in_one_column() {
    let texts = texts(&three(), 80);
    let starts: Vec<usize> = [
        ("Fix the flaky", "working"),
        ("Draft the release", "needs input"),
        ("New agent", "ready"),
    ]
    .iter()
    .map(|(row, status)| {
        let text = row_with(&texts, row);
        cols(&text[..text.rfind(status).expect("the status")])
    })
    .collect();
    assert!(
        starts.windows(2).all(|pair| pair[0] == pair[1]),
        "one column: {starts:?}"
    );
}

#[test]
fn each_status_reads_in_its_colour() {
    let lines = sessions_view_lines(
        &open_app(
            &[
                (Some("a"), Working),
                (Some("b"), NeedsInput),
                (Some("c"), Done),
                (Some("d"), Ready),
            ],
            0,
        ),
        80,
    );
    for (status, colour) in [
        ("working", sessions_working_color()),
        ("needs input", ask_warning_color()),
        ("done", sessions_done_color()),
        ("ready", model_meta_color()),
    ] {
        let span = lines
            .iter()
            .flat_map(|line| line.spans.iter())
            .find(|span| span.content == status)
            .unwrap_or_else(|| panic!("{status} span"));
        assert_eq!(span.style.fg, Some(colour), "{status}");
    }
}

#[test]
fn the_selection_lights_its_row() {
    for selected in 0..3 {
        let lines = sessions_view_lines(&three_at(selected), 80);
        for (i, title) in ["Fix the flaky", "Draft the release", "New agent"]
            .iter()
            .enumerate()
        {
            let line = lines
                .iter()
                .find(|l| plain(l).contains(title))
                .unwrap_or_else(|| panic!("{title} row"));
            assert_eq!(
                plain(line).contains('❯'),
                i == selected,
                "{title}: the ❯ marks the selection"
            );
            let span = line
                .spans
                .iter()
                .find(|s| s.content.contains(title))
                .expect("the title span");
            if i == selected {
                assert_eq!(span.style.fg, Some(model_selected_color()));
                assert!(span.style.add_modifier.contains(Modifier::BOLD));
            } else {
                assert_ne!(span.style.fg, Some(model_selected_color()));
            }
        }
    }
}

#[test]
fn an_armed_end_says_what_a_second_x_stops() {
    let mut app = three_at(1);
    app.sessions_page.as_mut().expect("open").confirm_end = Some(1);
    let lines = sessions_view_lines(&app, 80);
    let warning = lines
        .iter()
        .find(|l| plain(l).contains("x again to end agent 2"))
        .expect("the armed hint replaces the keys");
    assert!(
        plain(warning).contains("it is waiting for you"),
        "{warning:?}"
    );
    let span = warning
        .spans
        .iter()
        .find(|s| !s.content.trim().is_empty())
        .expect("text");
    assert_eq!(span.style.fg, Some(ask_warning_color()));
    assert!(
        !texts(&app, 80).iter().any(|t| t.contains("n new")),
        "the key hint gives the row up"
    );
    app.sessions_page.as_mut().expect("open").confirm_end = Some(0);
    assert!(
        texts(&app, 80)
            .iter()
            .any(|t| t.contains("x again to end agent 1 — it is still working")),
    );
}

#[test]
fn a_long_roster_windows_round_the_highlight() {
    let rows: Vec<(Option<&str>, LiveSessionState)> = [
        "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "a10", "a11", "a12",
    ]
    .iter()
    .map(|t| (Some(*t), Ready))
    .collect();
    let mut app = open_app(&rows, 0);
    let shown = |app: &App| texts(app, 80).iter().filter(|t| t.contains(". a")).count();
    assert_eq!(shown(&app), 8, "at most eight rows at once");
    app.sessions_page.as_mut().expect("open").selected = 11;
    let texts = texts(&app, 80);
    assert!(
        texts.iter().any(|t| t.contains("❯ 12. a12")),
        "the highlight is always in the window: {texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains(" 1. a1 ")));
}

#[test]
fn the_page_never_exceeds_the_width() {
    for width in [16u16, 20, 24, 40, 60, 80, 120] {
        for selected in 0..3 {
            for line in sessions_view_lines(&three_at(selected), width) {
                assert!(
                    cols(&plain(&line)) <= width as usize,
                    "width {width} selection {selected}: {:?} overflows",
                    plain(&line)
                );
            }
        }
    }
}

#[test]
fn no_page_ever_stacks_two_blank_rows() {
    for width in [30u16, 80] {
        for selected in 0..3 {
            let app = three_at(selected);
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
                &sessions_view_lines(&app, width),
            );
        }
    }
}

#[test]
fn height_is_the_line_count_clamped_to_the_terminal() {
    let app = three();
    let lines = sessions_view_lines(&app, 80).len() as u16;
    assert_eq!(sessions_menu_rows(&app, 80), lines);
    assert_eq!(sessions_page_height(&app, 80, 200), Some(lines));
    assert_eq!(
        sessions_page_height(&app, 80, 6),
        Some(6),
        "clamped to a short terminal"
    );
}

#[test]
fn the_page_flows_like_its_family() {
    let app = three();
    let page = sessions_view_lines(&app, 80).len();
    let flow = crate::ui::view_flow(&app, 80, 6, 1000).expect("flows on a 6-row terminal");
    assert_eq!(flow.lines.len(), page - 6, "the skipped top flows");
}

#[test]
fn render_paints_the_lines_and_the_cursor_hides_seated_on_the_marker() {
    let app = three();
    let height = sessions_page_height(&app, 80, 200).unwrap();
    let mut buf = buffer(80, height);
    render_sessions_page(buf.area, &mut buf, &app);
    assert!(row(&buf, 0, 80).starts_with('─'));
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    for expect in ["Fix the flaky login test", "Draft the release notes"] {
        assert!(
            painted.iter().any(|r| r.contains(expect)),
            "{expect} painted: {painted:?}"
        );
    }
    assert!(!cursor_visible(&app), "a page with no text entry");
    let area = Rect::new(0, 0, 80, height);
    let marker_row = (0..height)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the selected row wears the marker");
    assert_eq!(cursor_position(area, &app), (2, marker_row));
}

#[test]
fn the_page_replaces_the_composer_in_the_live_region() {
    let app = three();
    let height = sessions_page_height(&app, 80, 200).unwrap();
    let mut buf = buffer(80, height);
    render_live(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(
        painted
            .iter()
            .any(|r| r.contains("Draft the release notes")),
        "{painted:?}"
    );
}
