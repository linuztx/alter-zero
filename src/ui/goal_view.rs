//! The `/goal` pages (`docs/slash-commands/goal.md`), drawn in the
//! composer's place: the replace confirmation and the edit form.
//!
//! The replace page is the `/archive` page's shape
//! ([`super::archive_view`], whose answer rows it shares): the question as
//! the title, the new objective quoted as the dim line under it, the safe
//! answer first and highlighted, the highlighted answer's description under
//! the list, and the family's terse hint. The edit page is one field in the
//! `/secrets` form's frame ([`super::secrets_view`]): the title, a blurb
//! saying what saving keeps, the objective behind the `❯` wrapped under
//! it, and the hint. Both build through the kit's
//! [`FramedPage`](super::model_view::FramedPage), so the height is the
//! line count and the edit page reports its caret's seat with its lines.

use super::archive_view::answer_line;
use super::model_view::{
    FramedPage, PageBlock, framed_page, model_placeholder_row, model_wrapped_rows, text_field_rows,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols};
use super::*;

use crate::app::{GoalPage, GoalReplaceChoice, goal_objective_excerpt};
use crate::goal::GoalStatus;
use crate::textarea::TextArea;

/// The open page built at `width`: its lines and, on the edit page, the
/// caret's seat. Empty when no goal page is open.
pub(super) fn goal_build(app: &App, width: u16) -> FramedPage {
    let blocks = match app.goal_page.as_ref() {
        None => {
            return FramedPage {
                lines: Vec::new(),
                cursor: None,
            };
        }
        Some(GoalPage::Replace {
            objective,
            selected,
        }) => replace_blocks(app, objective, *selected, width),
        Some(GoalPage::Edit { field }) => edit_blocks(app, field, width),
    };
    framed_page(blocks, width)
}

/// The objective as a notice names it: its excerpt in double quotes.
fn quoted(objective: &str) -> String {
    format!("\"{}\"", goal_objective_excerpt(objective))
}

/// The replace page: the question in the title dress over the new
/// objective, the two answers, the highlighted one's description, the hint.
fn replace_blocks(app: &App, objective: &str, selected: usize, width: u16) -> Vec<PageBlock> {
    let dim = model_meta_color();
    let mut head = vec![super::header::page_title_line(GOAL_REPLACE_TITLE, width)];
    head.extend(model_wrapped_rows(
        &format!("{GOAL_REPLACE_NEW_LEAD}{}", quoted(objective)),
        dim,
        width,
    ));
    let answers = GoalReplaceChoice::ALL
        .iter()
        .enumerate()
        .map(|(i, choice)| answer_line(i, choice.label(), i == selected, width))
        .collect();
    let description = match GoalReplaceChoice::ALL.get(selected) {
        Some(GoalReplaceChoice::Replace) => GOAL_REPLACE_DESC.to_string(),
        _ => app.goal().map_or_else(
            || GOAL_KEEP_DESC.to_string(),
            |goal| {
                format!(
                    "{GOAL_KEEP_DESC_LEAD}{}{GOAL_KEEP_DESC_TAIL}",
                    quoted(&goal.objective)
                )
            },
        ),
    };
    vec![
        (head, None),
        (answers, None),
        (model_wrapped_rows(&description, dim, width), None),
        (
            vec![model_placeholder_row(GOAL_REPLACE_HINT, dim, width)],
            None,
        ),
    ]
}

/// The edit page: the title over the blurb — which says an edit makes a
/// finished goal active again when it will — the field with the caret's
/// seat, the hint.
fn edit_blocks(app: &App, field: &TextArea, width: u16) -> Vec<PageBlock> {
    let dim = model_meta_color();
    let reopens = app.goal().is_some_and(|goal| {
        matches!(
            goal.status,
            GoalStatus::Complete | GoalStatus::BudgetLimited
        )
    });
    let blurb = if reopens {
        GOAL_EDIT_BLURB_REOPENS
    } else {
        GOAL_EDIT_BLURB
    };
    let mut head = vec![super::header::page_title_line(GOAL_EDIT_TITLE, width)];
    head.extend(model_wrapped_rows(blurb, dim, width));
    let (rows, seat) = field_rows(field, width);
    vec![
        (head, None),
        (rows, Some(seat)),
        (
            vec![model_placeholder_row(GOAL_EDIT_HINT, dim, width)],
            None,
        ),
    ]
}

/// The field: the accent `❯` before the objective's first row, its other
/// rows hung under the text, in the form's ink — the dim placeholder when
/// it is empty — and the caret's `(column, row)` among them.
fn field_rows(field: &TextArea, width: u16) -> (Vec<Line<'static>>, (u16, usize)) {
    let lead = cols(MODEL_INDENT) + cols(HOOKS_MARKER);
    let room = usize::from(width).saturating_sub(lead).max(1);
    let ink = Style::new().fg(model_id_color());
    let marker = Style::new()
        .fg(model_selected_color())
        .add_modifier(Modifier::BOLD);
    let (rows, (col, row)) = text_field_rows(field, GOAL_EDIT_EMPTY, ink, room);
    let lines = rows
        .into_iter()
        .enumerate()
        .map(|(i, content)| {
            let mut spans = vec![Span::raw(MODEL_INDENT)];
            spans.push(if i == 0 {
                Span::styled(HOOKS_MARKER, marker)
            } else {
                Span::raw(" ".repeat(cols(HOOKS_MARKER)))
            });
            spans.extend(content);
            clamp_spans(spans, usize::from(width))
        })
        .collect();
    let col = u16::try_from(lead + col).unwrap_or(u16::MAX);
    (lines, (col, row))
}

/// The open page's lines (`goal_build`'s): what [`render_goal_page`]
/// paints, bottom-anchored, and `goal_menu_rows` counts, so the reserved
/// height and the painted rows can never disagree. Empty when closed.
#[must_use]
pub fn goal_view_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    goal_build(app, width).lines
}

/// The rows the page's own frame occupies — the built page's line count.
pub(super) fn goal_menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(goal_view_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height while a `/goal` page is open, `None` when
/// none is. Like every sibling page it replaces the composer and only the
/// composer: the strip keeps its rows above it, so a page opened mid-turn
/// hides nothing of the turn. Clamped to the terminal height.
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

/// Render the open `/goal` page into the live region in the composer's
/// place, bottom-anchored, so a squeezed area keeps the answers or the
/// field, the hint and the closing rule on screen while the skipped top
/// flows into scrollback (`docs/architecture/view-flow.md`). Pure —
/// `render_live` paints this.
pub fn render_goal_page(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, goal_view_lines(app, area.width));
}
