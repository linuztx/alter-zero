//! `/goal`'s two pages, drawn in the composer's place. See
//! `docs/slash-commands/goal.md`.
//!
//! *Replace goal?* is the `/archive` confirmation's frame
//! ([`super::archive_view`]): the question as the title, the new objective
//! as the dim row under it, the two answers on the confirmations' numbered
//! row with the safe one first, the highlighted answer's description under
//! the list, and the dim hint. *Edit goal* is the `/secrets` form's
//! ([`super::secrets_view`]): the title, a dim blurb, the objective in one
//! field behind the search line's accent `❯` — wrapped, and windowed to
//! [`GOAL_EDIT_MAX_ROWS`] around the caret — and the hint. [`goal_build`]
//! builds either page whole, line by line, with the editor's caret seat
//! ([`FramedPage`]), so the height is the line count and the cursor is
//! seated from the built page.

use super::layout::{input_scroll, text_field_width};
use super::model_view::{
    CaretBlock, FramedPage, framed_page, model_placeholder_row, model_wrapped_rows,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize};
use super::*;

use crate::app::{GoalEditor, GoalPage, GoalReplace, ReplaceChoice};

/// What the highlighted answer of *Replace goal?* does.
const fn replace_description(choice: ReplaceChoice) -> &'static str {
    match choice {
        ReplaceChoice::Keep => GOAL_REPLACE_KEEP_DESC,
        ReplaceChoice::Replace => GOAL_REPLACE_DESC,
    }
}

/// The dim row under *Replace goal?*'s title: `New objective: …`, the
/// objective flattened to one row — its line breaks and runs of spaces read
/// as one space — and cut with a `…` at
/// [`GOAL_REPLACE_OBJECTIVE_MAX_COLS`] and at the width (codex's subtitle).
fn objective_row(objective: &str, width: u16) -> Line<'static> {
    let flat = objective.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = format!(
        "{GOAL_REPLACE_OBJECTIVE}{}",
        ellipsize(&flat, GOAL_REPLACE_OBJECTIVE_MAX_COLS)
    );
    model_placeholder_row(&text, model_meta_color(), width)
}

/// *Replace goal?*'s blocks: the question, the new objective, the answers,
/// the highlighted answer's description, the hint — `/archive`'s.
fn replace_blocks(page: &GoalReplace, width: u16) -> Vec<CaretBlock> {
    let rows = ReplaceChoice::ALL
        .iter()
        .enumerate()
        .map(|(i, choice)| {
            super::archive_view::answer_line(i, choice.label(), i == page.selected, width)
        })
        .collect();
    let highlighted = ReplaceChoice::ALL
        .get(page.selected)
        .copied()
        .unwrap_or(ReplaceChoice::Keep);
    let dim = model_meta_color();
    vec![
        (
            vec![super::header::page_title_line(GOAL_REPLACE_TITLE, width)],
            None,
        ),
        (vec![objective_row(&page.objective, width)], None),
        (rows, None),
        (
            model_wrapped_rows(replace_description(highlighted), dim, width),
            None,
        ),
        (
            vec![model_placeholder_row(GOAL_REPLACE_HINT, dim, width)],
            None,
        ),
    ]
}

/// *Edit goal*'s field: the objective wrapped to the room behind the
/// prompt (one column kept for the caret, `text_field_width`) and windowed
/// to [`GOAL_EDIT_MAX_ROWS`] around the caret — the composer's prompt rule:
/// the accent `❯` before the text's first row, its width in blanks before
/// the others — or, emptied, the dim placeholder behind the prompt. Returns
/// the rows and the caret's `(column, row)` within them.
fn field_rows(editor: &GoalEditor, width: u16) -> (Vec<Line<'static>>, (u16, usize)) {
    let indent = cols(MODEL_INDENT) + cols(GOAL_EDIT_PROMPT);
    let room = usize::from(width).saturating_sub(indent).max(1);
    let prompt = |first: bool| {
        if first {
            Span::styled(GOAL_EDIT_PROMPT, Style::new().fg(model_selected_color()))
        } else {
            Span::raw(" ".repeat(cols(GOAL_EDIT_PROMPT)))
        }
    };
    let seat = |col: usize| u16::try_from(indent + col).unwrap_or(u16::MAX);
    let field = &editor.field;
    if field.is_empty() {
        let line = clamp_spans(
            vec![
                Span::raw(MODEL_INDENT),
                prompt(true),
                Span::styled(
                    ellipsize(GOAL_EDIT_EMPTY, room),
                    Style::new().fg(model_meta_color()),
                ),
            ],
            usize::from(width),
        );
        return (vec![line], (seat(0), 0));
    }
    let wrap = text_field_width(u16::try_from(room).unwrap_or(u16::MAX));
    let (row, col) = field.cursor_row_col(wrap);
    let rows = field.display_rows(wrap);
    let shown = usize::from(GOAL_EDIT_MAX_ROWS);
    let scroll = input_scroll(rows.len(), row, shown);
    let lines = rows
        .into_iter()
        .enumerate()
        .skip(scroll)
        .take(shown)
        .map(|(i, text)| {
            clamp_spans(
                vec![Span::raw(MODEL_INDENT), prompt(i == 0), Span::raw(text)],
                usize::from(width),
            )
        })
        .collect();
    (lines, (seat(col), row.saturating_sub(scroll)))
}

/// *Edit goal*'s blocks: the title and blurb, the field with the caret in
/// it, the hint — the `/secrets` form's.
fn edit_blocks(editor: &GoalEditor, width: u16) -> Vec<CaretBlock> {
    let dim = model_meta_color();
    let (field, caret) = field_rows(editor, width);
    vec![
        (
            vec![super::header::page_title_line(GOAL_EDIT_TITLE, width)],
            None,
        ),
        (model_wrapped_rows(GOAL_EDIT_BLURB, dim, width), None),
        (field, Some(caret)),
        (
            vec![model_placeholder_row(GOAL_EDIT_HINT, dim, width)],
            None,
        ),
    ]
}

/// The open goal page, framed, with the editor's caret — empty when no goal
/// page is open. Neither page sheds rows on a short terminal: like
/// `/archive` and the `/secrets` form, it flows.
pub(super) fn goal_build(app: &App, width: u16) -> FramedPage {
    let blocks = match &app.goal_page {
        Some(GoalPage::Replace(page)) => replace_blocks(page, width),
        Some(GoalPage::Edit(editor)) => edit_blocks(editor, width),
        None => {
            return FramedPage {
                lines: Vec::new(),
                cursor: None,
            };
        }
    };
    framed_page(blocks, width)
}

/// The open goal page as lines — what [`render_goal_page`] paints
/// (bottom-anchored), what `goal_menu_rows` counts and what flows
/// (`docs/architecture/view-flow.md`), so the reserved height and the
/// painted rows can never disagree. Empty when no goal page is open.
#[must_use]
pub fn goal_view_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    goal_build(app, width).lines
}

/// The rows the page's own frame occupies — the built page's line count.
pub(super) fn goal_menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(goal_view_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height while a goal page is open, or `None` when
/// none is. Like every sibling it **replaces** the composer — and only the
/// composer: a running turn's strip keeps its rows above it. Clamped to the
/// terminal height.
#[must_use]
pub fn goal_page_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.goal_page.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        goal_menu_rows(app, width),
        term_height,
    ))
}

/// Render the open goal page into the live region, in place of the
/// composer — bottom-anchored, so a squeezed area keeps the answers or the
/// field, the hint and the closing rule on screen while the skipped top
/// flows into scrollback (`docs/architecture/view-flow.md`). Pure —
/// `render_live` paints this.
pub fn render_goal_page(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, goal_view_lines(app, area.width));
}
