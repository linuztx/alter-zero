//! The quit confirmation. See `docs/sessions/background-conversations.md`
//! *Quitting*.
//!
//! The `/archive` confirmation's page ([`super::archive_view`]): the
//! question as the title, the warning as its blurb, the two answers in
//! `archive_view`'s rows, the highlighted answer's description under them
//! and the dim hint, in the menu pages' frame (`model_view::framed`).
//! [`quit_view_lines`] builds the whole framed body line by line, so the
//! height is content-driven and falls out as `lines.len()`.

use super::archive_view::answer_line;
use super::model_view::{framed, model_placeholder_row, model_wrapped_rows};
use super::plugins_view::counted;
use super::theme::*;
use super::*;

use crate::app::QuitChoice;

/// An answer's label.
fn label(choice: QuitChoice) -> String {
    match choice {
        QuitChoice::Stay => format!("{QUIT_STAY_PREFIX}{}", crate::APP_NAME),
        QuitChoice::Quit => QUIT_STOP.to_string(),
    }
}

/// The highlighted answer's description.
const fn description(choice: QuitChoice) -> &'static str {
    match choice {
        QuitChoice::Stay => QUIT_STAY_DESC,
        QuitChoice::Quit => QUIT_STOP_DESC,
    }
}

/// The whole framed page as lines: the title — the question, its count
/// derived on every frame from the boundary's report — the warning, the two
/// answers, the highlighted answer's description and the hint, between the
/// family's rules. What [`render_quit_confirm`] paints (bottom-anchored) and
/// `quit_menu_rows` counts. Empty when the page is closed.
#[must_use]
pub fn quit_view_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let Some(confirm) = app.quit_confirm.as_ref() else {
        return Vec::new();
    };
    let title = format!(
        "Quit and stop {}?",
        counted(app.running_conversations(), QUIT_TITLE_NOUN)
    );
    let rows: Vec<Line<'static>> = QuitChoice::ALL
        .iter()
        .enumerate()
        .map(|(i, choice)| answer_line(i, &label(*choice), i == confirm.selected, width))
        .collect();
    let highlighted = QuitChoice::ALL
        .get(confirm.selected)
        .copied()
        .unwrap_or(QuitChoice::Stay);
    framed(
        vec![
            vec![super::header::page_title_line(&title, width)],
            model_wrapped_rows(QUIT_WARNING, model_meta_color(), width),
            rows,
            model_wrapped_rows(description(highlighted), model_meta_color(), width),
            vec![model_placeholder_row(QUIT_HINT, model_meta_color(), width)],
        ],
        width,
    )
}

/// The rows the page's own frame occupies — the built page's line count
/// ([`quit_view_lines`]). What [`quit_confirm_height`] reserves under the
/// strip, and what `render_live` hands [`render_quit_confirm`].
pub(super) fn quit_menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(quit_view_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the quit confirmation is open, or
/// `None` when it isn't. Like every sibling page it replaces the composer
/// and only the composer, so the running turn's strip stays on screen above
/// it. Clamped to the terminal height.
#[must_use]
pub fn quit_confirm_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.quit_confirm.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        quit_menu_rows(app, width),
        term_height,
    ))
}

/// Render the quit confirmation into the live region, in place of the
/// composer — bottom-anchored, so a squeezed area keeps the answers, the
/// hint and the closing rule on screen while the skipped top flows into
/// scrollback (`docs/architecture/view-flow.md`). Pure — `render_live`
/// paints this.
pub fn render_quit_confirm(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, quit_view_lines(app, area.width));
}
