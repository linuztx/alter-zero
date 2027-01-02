//! The `/warnings` page (`docs/screen/warnings.md` *The page*).

use super::*;
use crate::ui::theme::{
    ask_warning_color, error_color, model_id_color, model_meta_color, model_selected_color,
};
use crate::ui::{warnings_page_height, warnings_view_lines};
use crate::warnings::{Area, Fix, Severity, Warning};

const TALL: u16 = 60;

fn warning(severity: Severity, title: &str, detail: &str, fix: Fix) -> Warning {
    Warning {
        severity,
        title: title.into(),
        tail: ", so something is off".into(),
        detail: detail.into(),
        fix,
    }
}

fn open_app() -> App {
    let mut app = with_session();
    app.set_warnings(
        Area::Hooks,
        vec![warning(
            Severity::Broken,
            "hooks.json doesn't parse",
            "~/.alter-zero/hooks.json: expected `,` at line 3. Fix the file, then restart Alter Zero.",
            Fix::Copy("/h/hooks.json".into()),
        )],
    );
    app.set_warnings(
        Area::Mcp,
        vec![warning(
            Severity::Attention,
            "linear needs a sign-in",
            "Its tools are off until you sign in.",
            Fix::Mcp("linear".into()),
        )],
    );
    app.set_warnings(
        Area::Checkpoints,
        vec![warning(
            Severity::Attention,
            "Checkpoints are off",
            "The project is too big to snapshot.",
            Fix::Read,
        )],
    );
    app.open_warnings_page();
    app
}

fn at(selected: usize) -> App {
    let mut app = open_app();
    app.warnings_page.as_mut().expect("open").selected = selected;
    app
}

fn texts(app: &App, width: u16, height: u16) -> Vec<String> {
    warnings_view_lines(app, width, height)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

#[test]
fn closed_builds_nothing() {
    assert!(warnings_view_lines(&with_session(), 80, TALL).is_empty());
    assert_eq!(warnings_page_height(&with_session(), 80, TALL), None);
}

#[test]
fn the_page_lists_what_is_wrong_over_how_to_fix_the_highlighted_one() {
    let rule = "─".repeat(80);
    assert_eq!(
        texts(&at(1), 80, TALL),
        [
            rule.as_str(),
            "  Warnings",
            "  Each one goes away by itself once it's fixed",
            "",
            "    ✘ hooks.json doesn't parse",
            "  ❯ ⚠ linear needs a sign-in",
            "    ⚠ Checkpoints are off",
            "",
            "  Its tools are off until you sign in.",
            "",
            "  ↑/↓ to navigate · Enter to open /mcp · Esc to close",
            rule.as_str(),
        ]
    );
}

#[test]
fn the_hint_says_what_enter_does_to_the_highlighted_one() {
    let hint = |app: &App| {
        let rows = texts(app, 80, TALL);
        rows[rows.len() - 2].clone()
    };
    assert_eq!(
        hint(&at(0)),
        "  ↑/↓ to navigate · Enter to copy the path · Esc to close"
    );
    assert_eq!(hint(&at(2)), "  ↑/↓ to navigate · Esc to close");
}

#[test]
fn the_marks_keep_their_colour_and_the_highlight_is_the_accent() {
    let lines = warnings_view_lines(&at(1), 80, TALL);
    let row = |text: &str| {
        lines
            .iter()
            .find(|line| plain(line).contains(text))
            .unwrap_or_else(|| panic!("no row {text:?}"))
    };
    let ink = |line: &Line, text: &str| {
        let span = line
            .spans
            .iter()
            .find(|span| span.content.trim() == text)
            .unwrap_or_else(|| panic!("no span {text:?} in {line:?}"));
        (
            span.style.fg,
            span.style.add_modifier.contains(Modifier::BOLD),
        )
    };
    let broken = row("hooks.json doesn't parse");
    assert_eq!(ink(broken, "✘").0, Some(error_color()));
    assert_eq!(
        ink(broken, "hooks.json doesn't parse"),
        (Some(model_id_color()), false)
    );
    let lit = row("linear needs");
    assert_eq!(ink(lit, "❯").0, Some(model_selected_color()));
    assert_eq!(ink(lit, "⚠").0, Some(ask_warning_color()));
    assert_eq!(
        ink(lit, "linear needs a sign-in"),
        (Some(model_selected_color()), true)
    );
    assert!(wears_the_title_dress(row("Warnings")));
    assert_eq!(
        row("until you sign in").spans[1].style.fg,
        Some(model_meta_color())
    );
}

#[test]
fn the_last_one_fixed_leaves_the_page_saying_so() {
    let mut app = open_app();
    for area in [Area::Hooks, Area::Mcp, Area::Checkpoints] {
        app.set_warnings(area, Vec::new());
    }
    let rule = "─".repeat(60);
    assert_eq!(
        texts(&app, 60, TALL),
        [
            rule.as_str(),
            "  Warnings",
            "",
            "  Nothing needs attention",
            "",
            "  Esc to close",
            rule.as_str(),
        ]
    );
}

#[test]
fn a_long_list_windows_round_the_highlight() {
    let mut app = with_session();
    let skills = (0..9)
        .map(|i| {
            warning(
                Severity::Attention,
                &format!("Skill s{i} isn't loaded"),
                "Fix it.",
                Fix::Read,
            )
        })
        .collect();
    app.set_warnings(Area::Skills, skills);
    app.open_warnings_page();
    app.warnings_page.as_mut().expect("open").selected = 4;
    let rows = texts(&app, 80, TALL);
    let listed: Vec<&String> = rows.iter().filter(|row| row.contains("Skill s")).collect();
    assert_eq!(
        listed,
        [
            "  ↑ ⚠ Skill s2 isn't loaded",
            "    ⚠ Skill s3 isn't loaded",
            "  ❯ ⚠ Skill s4 isn't loaded",
            "    ⚠ Skill s5 isn't loaded",
            "  ↓ ⚠ Skill s6 isn't loaded",
        ]
    );
    assert!(rows.contains(&"    (5/9)".to_string()), "{rows:#?}");
}

#[test]
fn the_frame_hugs_its_content_at_every_width() {
    for width in [24, 40, 80, 140] {
        for selected in 0..3 {
            assert_frame_hugs_content(
                "/warnings",
                &warnings_view_lines(&at(selected), width, TALL),
            );
        }
    }
}

#[test]
fn a_short_terminal_sheds_the_detail_then_the_subtitle_and_never_the_row() {
    for width in [30, 80] {
        let app = at(1);
        assert_sheds_to_its_line(
            |height| texts(&app, width, height),
            "  Warnings",
            "linear needs a sign-in",
            "Esc to close",
        );
    }
}

#[test]
fn the_page_replaces_the_composer_alone_and_hides_the_cursor() {
    let app = open_app();
    let height = warnings_page_height(&app, 80, TALL).expect("open");
    assert_eq!(
        usize::from(height),
        warnings_view_lines(&app, 80, TALL).len()
    );
    assert!(!cursor_visible(&app));
    let area = Rect::new(0, 0, 80, height);
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, &app);
    let (x, y) = cursor_position(area, &app);
    assert_eq!(buf[(x, y)].symbol(), "❯", "its seat is the highlighted row");
}
