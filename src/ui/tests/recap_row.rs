//! The strip's row while the recap the user asked for is being written
//! (`docs/slash-commands/recap.md`), the MCP prompt's loading row's sibling.

use super::*;
use crate::recap::RecapCause;
use crate::ui::live::preview_lines;
use crate::ui::theme::*;
use crate::ui::wrap::cols;

/// An idle conversation with `cause`'s recap being written.
fn recapping(cause: RecapCause) -> App {
    let mut app = App::new();
    app.record_user_message("fix the wrap bug");
    app.begin_stream();
    app.push_chunk("Done.");
    app.finish_stream();
    app.end_turn(1);
    app.begin_recap(cause);
    app
}

fn strip(app: &App, width: u16) -> Vec<Line<'static>> {
    preview_lines(app, width, None, preview_rows(app, width))
}

#[test]
fn a_recap_being_written_has_a_row_in_the_strip() {
    let mut app = recapping(RecapCause::Asked);
    let lines = strip(&app, 60);
    assert_eq!(
        lines.iter().map(plain).collect::<Vec<_>>(),
        ["● Recapping the conversation… (esc to cancel)"]
    );
    let label = &lines[0].spans[1];
    assert_eq!(label.style.fg, Some(tool_name_color()));
    assert!(label.style.add_modifier.contains(Modifier::BOLD));
    let hint = &lines[0].spans[2];
    assert_eq!(hint.style.fg, Some(tool_dim_color()));
    // It is at work, so its bullet blinks like a running call's.
    let bullet = |app: &App| strip(app, 60)[0].spans[0].clone();
    let lit = bullet(&app);
    app.set_pulse(TOOL_PULSE_PERIOD / 2);
    assert_ne!(bullet(&app), lit);
    // Nothing of it is left once it is over.
    app.end_recap();
    assert!(strip(&app, 60).is_empty());
}

#[test]
fn a_recap_written_while_the_user_is_away_shows_nothing() {
    assert!(strip(&recapping(RecapCause::Away), 60).is_empty());
}

#[test]
fn the_row_gives_up_its_hint_before_its_words() {
    let whole = cols("● Recapping the conversation… (esc to cancel)");
    let app = recapping(RecapCause::Asked);
    for width in 1..=60u16 {
        let lines = strip(&app, width);
        assert_eq!(lines.len(), 1);
        let row = plain(&lines[0]);
        assert!(cols(&row) <= usize::from(width.max(3)), "{width}: {row:?}");
        assert_eq!(
            row.contains("(esc to cancel)"),
            usize::from(width) >= whole,
            "{width}: a hint is whole or not there: {row:?}"
        );
    }
    assert_eq!(plain(&strip(&app, 40)[0]), "● Recapping the conversation…");
    assert_eq!(plain(&strip(&app, 14)[0]), "● Recapping t…");
}

#[test]
fn the_row_never_flows_into_a_short_terminals_scrollback() {
    // It is gone in a few seconds, and a row that flowed takes a purge
    // rebuild to take back.
    let app = recapping(RecapCause::Asked);
    for height in 1..=24 {
        let flow = crate::ui::view_flow(&app, 60, height, usize::MAX);
        let flowed = flow.map(|flow| flow.lines).unwrap_or_default();
        assert!(
            flowed.iter().all(|line| !plain(line).contains("Recapping")),
            "{height}"
        );
    }
}

#[test]
fn the_shortcuts_band_says_what_esc_does_to_it() {
    let esc = |app: &App| {
        crate::ui::menu::shortcuts_for_app(app, 200, u16::MAX)
            .iter()
            .map(plain)
            .collect::<String>()
    };
    let mut app = recapping(RecapCause::Asked);
    app.shortcuts_open = true;
    assert!(esc(&app).contains("esc to cancel recap"), "{}", esc(&app));
    // Over one nobody asked for, Esc is what it always was.
    let mut away = recapping(RecapCause::Away);
    away.shortcuts_open = true;
    assert!(esc(&away).contains("esc esc to edit previous"));
}

// ===== the cell it leaves =====

/// The rows a recap leaves in the conversation at `width`.
fn cell(summary: &str, next: Option<&str>, width: u16) -> Vec<Line<'static>> {
    let recap = crate::recap::Recap {
        summary: summary.into(),
        next: next.map(str::to_string),
    };
    message_lines(Role::Local, &recap.notice(), width)
}

#[test]
fn a_recap_is_a_cell_under_its_own_heading() {
    let lines = cell(
        "You are fixing the wrap bug.",
        Some("Run the resize phase"),
        60,
    );
    assert_eq!(
        lines.iter().map(plain).collect::<Vec<_>>(),
        [
            "● Recap",
            "  ⎿  You are fixing the wrap bug.",
            "     Next: Run the resize phase",
        ]
    );
    assert_eq!(lines[0].spans[0].style.fg, Some(menu_selected_color()));
}

#[test]
fn a_long_recap_wraps_under_its_gutter() {
    let lines = cell("alpha beta gamma delta", Some("epsilon zeta eta"), 18);
    assert_eq!(
        lines
            .iter()
            .map(|line| plain(line).trim_end().to_string())
            .collect::<Vec<_>>(),
        [
            "● Recap",
            "  ⎿  alpha beta",
            "     gamma delta",
            "     Next: epsilon",
            "     zeta eta",
        ]
    );
}
