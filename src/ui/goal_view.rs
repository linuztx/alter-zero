//! The `/goal` editor keeps the composer. Its two confirmations share the
//! `/archive` frame, including the safe first answer, hint and cursor seat.
//! See `docs/slash-commands/goal.md`.

use super::archive_view::{answer_line, confirmation_lines};
use super::model_view::{
    compact_page, first_page_that_fits, list_window, model_placeholder_row, model_rule,
};
use super::theme::*;
use super::wrap::cols;
use super::*;
use crate::app::GoalPage;
use crate::goal::{Goal, GoalStatus};

pub(super) fn editing(app: &App) -> bool {
    matches!(app.goal_page, Some(GoalPage::Edit))
}

/// Preserve the save and cancel keys first when the editor is narrow.
pub(super) fn editor_hint(width: u16) -> Line<'static> {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    let hint = GOAL_EDIT_HINTS
        .into_iter()
        .find(|hint| cols(hint) <= room)
        .unwrap_or(GOAL_EDIT_CANCEL);
    model_placeholder_row(hint, footer_color(), width)
}

/// Bound the preview before collapsing whitespace so a long pasted objective
/// never needs to be copied or wrapped in full to draw a confirmation.
fn excerpt(objective: &str) -> String {
    let cut = objective.grapheme_indices(true).nth(GOAL_PREVIEW_GRAPHEMES);
    let head = cut.map_or(objective, |(end, _)| &objective[..end]);
    let mut text = crate::llm::tools::flatten_one_line(&head.replace(char::is_control, " "));
    if cut.is_some() {
        text.push_str(TOOL_HEADER_ELLIPSIS);
    }
    text
}

/// A resume prompt can appear on the first frame of `--continue`, when
/// flowing the page would purge the shell's scrollback. Keep a one-line
/// preview if it fits, then use the picker ladder down to the title alone.
fn resume_lines(goal: &Goal, selected: usize, width: u16, height: u16) -> Vec<Line<'static>> {
    let objective = excerpt(&goal.objective);
    let (question, answers, blurb) = match goal.status {
        GoalStatus::Blocked | GoalStatus::UsageLimited => (
            GOAL_STOPPED_TITLE,
            GOAL_STOPPED_ANSWERS,
            format!(
                "Status: {}{FOOTER_SEPARATOR}Goal: {objective}",
                goal.status.label()
            ),
        ),
        _ => (
            GOAL_RESUME_TITLE,
            GOAL_RESUME_ANSWERS,
            format!("Goal: {objective}"),
        ),
    };
    let title = || super::header::page_title_line(question, width);
    let hint = || model_placeholder_row(ARCHIVE_HINT, model_meta_color(), width);
    let row = |i: usize| answer_line(i, answers[i].0, selected == i, width);
    let window = |max| {
        let (above, range, below) = list_window(answers.len(), selected, max);
        (above, range.map(row).collect(), below)
    };
    first_page_that_fits(
        height,
        &[
            &|| confirmation_lines(question, &blurb, answers, selected, width),
            &|| {
                vec![
                    model_rule(width),
                    title(),
                    model_placeholder_row(&blurb, model_meta_color(), width),
                    row(0),
                    row(1),
                    hint(),
                    model_rule(width),
                ]
            },
            &|| compact_page(height, &title(), &window, &[hint()], width),
        ],
    )
}

/// One builder for height, paint, cursor position and the head of a
/// replacement confirmation that flows into scrollback on a short terminal.
pub(super) fn goal_view_lines(app: &App, width: u16, height: u16) -> Option<Vec<Line<'static>>> {
    match app.goal_page.as_ref()? {
        GoalPage::Edit => None,
        GoalPage::Replace {
            objective,
            selected,
        } => Some(confirmation_lines(
            GOAL_REPLACE_TITLE,
            &format!("New objective: {}", excerpt(objective)),
            GOAL_REPLACE_ANSWERS,
            *selected,
            width,
        )),
        GoalPage::Resume { selected } => Some(resume_lines(app.goal()?, *selected, width, height)),
    }
}

/// Live-region height for a goal confirmation, including the running strip.
/// An edit uses the ordinary composer height and returns `None` here.
#[must_use]
pub fn goal_confirm_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    let lines = goal_view_lines(app, width, term_height)?;
    Some(super::layout::view_height(
        app,
        width,
        u16::try_from(lines.len()).unwrap_or(u16::MAX),
        term_height,
    ))
}
