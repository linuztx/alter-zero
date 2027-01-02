//! The warning cell (`docs/screen/warnings.md` *The cell*).

use super::*;
use crate::ui::theme::{ask_warning_color, error_color, model_selected_color, tool_dim_color};
use crate::ui::warning_lines;
use crate::ui::wrap::cols;
use crate::warnings::{Fix, Severity, Warning};

fn warning(severity: Severity, title: &str, tail: &str, fix: Fix) -> Warning {
    Warning {
        severity,
        title: title.into(),
        tail: tail.into(),
        detail: "Its 12 tools are off until you sign in again.".into(),
        fix,
    }
}

fn four() -> Vec<Warning> {
    vec![
        warning(
            Severity::Broken,
            "hooks.json doesn't parse",
            ", so your hooks are off",
            Fix::Copy("/h/hooks.json".into()),
        ),
        warning(
            Severity::Broken,
            "postgres failed to start",
            ": `mcp-server-postgres` not found",
            Fix::Mcp("postgres".into()),
        ),
        warning(
            Severity::Attention,
            "linear needs a sign-in",
            "",
            Fix::Mcp("linear".into()),
        ),
        warning(
            Severity::Attention,
            "Skill release isn't loaded",
            ": missing field `description`",
            Fix::Copy("/h/SKILL.md".into()),
        ),
    ]
}

fn texts(warnings: &[Warning], width: u16) -> Vec<String> {
    warning_lines(warnings, width).iter().map(plain).collect()
}

/// The colour `text`'s span wears.
fn ink(line: &Line, text: &str) -> Option<Color> {
    line.spans
        .iter()
        .find(|span| span.content.trim() == text)
        .unwrap_or_else(|| panic!("no span {text:?} in {line:?}"))
        .style
        .fg
}

#[test]
fn several_are_counted_and_listed_a_row_each() {
    assert_eq!(
        texts(&four(), 90),
        [
            "● 4 things need attention · /warnings",
            "  ⎿  ✘ hooks.json doesn't parse, so your hooks are off",
            "     ✘ postgres failed to start: `mcp-server-postgres` not found · /mcp",
            "     ⚠ linear needs a sign-in · /mcp",
            "     ⚠ Skill release isn't loaded: missing field `description`",
        ]
    );
}

#[test]
fn one_is_its_own_heading_over_what_it_costs() {
    let one = warning(
        Severity::Attention,
        "linear's sign-in expired",
        "",
        Fix::Mcp("linear".into()),
    );
    assert_eq!(
        texts(&[one], 90),
        [
            "● linear's sign-in expired",
            "  ⎿  Its 12 tools are off until you sign in again · /mcp",
        ]
    );
    assert!(warning_lines(&[], 90).is_empty());
}

#[test]
fn only_the_marks_and_the_bullet_are_coloured() {
    let lines = warning_lines(&four(), 90);
    let bullet = &lines[0].spans[0];
    assert_eq!(bullet.content, "● ");
    assert_eq!(bullet.style.fg, Some(ask_warning_color()));
    let heading = &lines[0].spans[1];
    assert!(heading.style.add_modifier.contains(Modifier::BOLD));
    assert_eq!(ink(&lines[0], "/warnings"), Some(model_selected_color()));
    assert_eq!(ink(&lines[1], "✘"), Some(error_color()));
    assert_eq!(ink(&lines[3], "⚠"), Some(ask_warning_color()));
    assert_eq!(ink(&lines[3], "/mcp"), Some(model_selected_color()));
    assert_eq!(ink(&lines[3], "·"), Some(tool_dim_color()));
    assert_eq!(
        ink(&lines[3], "linear needs a sign-in"),
        None,
        "the words keep the terminal's ink: they are there to be read"
    );
}

#[test]
fn a_narrow_row_wraps_under_its_own_words() {
    assert_eq!(
        texts(&four()[..3], 32),
        [
            "● 3 things need attention",
            "  ⎿  ✘ hooks.json doesn't parse,",
            "       so your hooks are off",
            "     ✘ postgres failed to start:",
            "       `mcp-server-postgres` not",
            "       found · /mcp",
            "     ⚠ linear needs a sign-in",
            "       · /mcp",
        ]
    );
    for width in 12..90 {
        for line in warning_lines(&four(), width) {
            assert!(
                cols(&plain(&line)) <= usize::from(width),
                "{width}: {:?}",
                plain(&line)
            );
        }
    }
}

#[test]
fn a_long_reason_is_cut_and_says_so() {
    let long = warning(
        Severity::Broken,
        "postgres failed to start",
        &format!(": {}", "could not read the socket ".repeat(20).trim_end()),
        Fix::Mcp("postgres".into()),
    );
    let rows = texts(&[long.clone(), long], 60);
    assert_eq!(rows.len(), 1 + 2 * 3, "three rows a warning: {rows:#?}");
    assert!(rows[3].ends_with("… · /mcp"), "{:?}", rows[3]);
}

#[test]
fn a_crowd_is_counted_rather_than_listed_whole() {
    let skill = |i: usize| {
        warning(
            Severity::Attention,
            &format!("Skill s{i} isn't loaded"),
            "",
            Fix::Read,
        )
    };
    let crowd: Vec<Warning> = (0..12).map(skill).collect();
    let rows = texts(&crowd, 90);
    assert_eq!(rows[0], "● 12 things need attention · /warnings");
    assert_eq!(rows.len(), 1 + 6 + 1, "{rows:#?}");
    assert_eq!(rows[7], "     … +6 more");
    // One more than fits is shown, not counted: it takes the same row.
    let rows = texts(&crowd[..7], 90);
    assert_eq!(rows.len(), 1 + 7);
    assert!(rows[7].contains("s6"), "{:?}", rows[7]);
}
