//! The inline `/skills` menu. See `docs/extensions/skills.md`.
//!
//! A searchable list of skill switches and a preview of the highlighted
//! skill's composer mention and description. The preview sits beside the
//! list when both columns fit and below it otherwise. A short terminal
//! keeps the shared compact picker's search, selection and controls.

use super::model_view::{
    PreviewLayout, compact_page, compact_page_with_header, first_page_that_fits, list_counter_line,
    list_window, marked_row_head, model_placeholder_row, model_wrapped_rows, picker_page,
    placeholder_window, row_head_cols, search_line,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, wrap_text};
use super::*;

use crate::app::{SkillMenuRow, SkillsMenu};

/// The value a row ends on: its status mark, then its word — `✔ enabled`,
/// `◯ disabled` — each half in its own colour. The check alone is green
/// ([`model_active_color`]), the eye's target down a column of names, while
/// the circle stays dim; the word keeps the `/settings` two-tone, light when
/// the skill is on and dim when it is off.
fn skills_value(enabled: bool) -> (&'static str, Color, &'static str, Color) {
    if enabled {
        (
            SKILLS_ON_MARK,
            model_active_color(),
            SKILLS_ON_VALUE,
            settings_value_color(),
        )
    } else {
        (
            SKILLS_OFF_MARK,
            model_meta_color(),
            SKILLS_OFF_VALUE,
            settings_value_off_color(),
        )
    }
}

/// Width to reserve for either state, so toggling never moves a column.
fn status_width() -> usize {
    cols(SKILLS_OFF_MARK) + 1 + cols(SKILLS_OFF_VALUE)
}

/// Align status marks across the catalog. On a narrow terminal, keep a
/// recognizable part of the name and use the mark alone for the state.
fn skills_row(row: &SkillMenuRow, selected: bool, widest_name: usize, width: u16) -> Line<'static> {
    let room = usize::from(width).saturating_sub(row_head_cols());
    let show_word =
        room >= widest_name.min(SKILLS_MIN_NAME_COLS) + SETTINGS_VALUE_GAP + status_width();
    let (gap, status) = if show_word {
        (SETTINGS_VALUE_GAP, status_width())
    } else {
        (1, cols(SKILLS_OFF_MARK))
    };
    let name_cols = widest_name.min(room.saturating_sub(gap + status));
    let name = ellipsize(&row.name, name_cols);
    let pad = name_cols - cols(&name) + gap;
    let (mark, mark_color, word, word_color) = skills_value(row.enabled);
    let mut spans = marked_row_head(&name, selected);
    spans.push(Span::raw(" ".repeat(pad)));
    spans.push(Span::styled(mark, Style::new().fg(mark_color)));
    if show_word {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(word, Style::new().fg(word_color)));
    }
    clamp_spans(spans, usize::from(width))
}

/// The visible end of the search, leaving a cell after it for the caret.
/// The paint and the cursor seat use the same slice on a narrow terminal.
pub(super) fn visible_query(query: &str, width: u16) -> &str {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT) + cols(MODEL_PROMPT) + 1);
    let (range, _) = super::mcp_view::field_window(query, query.len(), room);
    &query[range]
}

fn skill_search_line(query: &str, width: u16) -> Line<'static> {
    let mut line = search_line(visible_query(query, width));
    if query.is_empty() {
        let room = usize::from(width).saturating_sub(line.width());
        line.push_span(Span::styled(
            ellipsize(SKILLS_SEARCH_PLACEHOLDER, room),
            Style::new().fg(model_meta_color()),
        ));
    }
    line
}

/// Keep Esc's current action visible. Offer toggling when there is a match,
/// and navigation when there is somewhere else to move.
fn skills_hint(matches: usize, query: &str, width: u16) -> Line<'static> {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    let escape = if query.is_empty() {
        SKILLS_HINT_CLOSE
    } else {
        SKILLS_HINT_CLEAR
    };
    let gap = cols(FOOTER_SEPARATOR);
    let action_room = room.saturating_sub(cols(escape) + gap);
    let mut clauses = Vec::with_capacity(3);
    if matches > 0
        && let Some(toggle) = [SKILLS_HINT_TOGGLE, SKILLS_HINT_TOGGLE_SHORT]
            .into_iter()
            .find(|toggle| cols(toggle) <= action_room)
    {
        if matches > 1 && cols(SKILLS_HINT_MOVE) + gap + cols(toggle) <= action_room {
            clauses.push(SKILLS_HINT_MOVE);
        }
        clauses.push(toggle);
    }
    clauses.push(if cols(escape) <= room {
        escape
    } else {
        SKILLS_HINT_ESC
    });
    model_placeholder_row(&clauses.join(FOOTER_SEPARATOR), model_meta_color(), width)
}

/// The placeholder lines shown in place of the list: one row saying nothing
/// matched the search, or — when nothing was discovered at all — the roots
/// skills are looked for in, since that is the only question an empty list
/// raises. The middle of [`skills_placeholder_body`].
fn skills_empty_lines(menu: &SkillsMenu, width: u16) -> Vec<Line<'static>> {
    if !menu.skills.is_empty() {
        return vec![model_placeholder_row(
            SKILLS_NO_MATCH,
            model_meta_color(),
            width,
        )];
    }
    let message = if menu.roots.is_empty() {
        SKILLS_NO_ROOTS
    } else {
        SKILLS_NONE_FOUND
    };
    let mut lines = vec![model_placeholder_row(message, model_meta_color(), width)];
    lines.extend(menu.roots.iter().flat_map(|root| {
        model_wrapped_rows(&format!("{root}/<name>/SKILL.md"), model_id_color(), width)
    }));
    lines
}

/// The window of `rows` that keeps the selection in view — `max` rows,
/// [`list_window`] riding the selection on the middle one — as how many rows
/// it hides above, its rows (the selected one marked) and how many it hides
/// below. The value column is sized off **every** listed row, not just the
/// ones in view, so it holds still as ↑/↓ scroll the window — the compact
/// page's three rows would otherwise move it at nearly every step. `rows` is
/// never empty here.
fn skills_window(
    rows: &[SkillMenuRow],
    selected: usize,
    max: usize,
    widest_name: usize,
    width: u16,
) -> (usize, Vec<Line<'static>>, usize) {
    let (above, range, below) = list_window(rows.len(), selected, max);
    let lines = rows[range.clone()]
        .iter()
        .zip(range)
        .map(|(row, i)| skills_row(row, i == selected, widest_name, width))
        .collect();
    (above, lines, below)
}

/// `{n} skill(s)` — the count line's noun, singular for one.
fn skill_noun(n: usize) -> String {
    if n == 1 {
        format!("{n} skill")
    } else {
        format!("{n} skills")
    }
}

/// The header's dim count line — `6 skills · 5 enabled`, `/hooks`' `3 hooks
/// configured` and `/mcp`'s `2 servers` for this page. It counts what is
/// **installed**, never what the search shows: the `(n/total)` counter under
/// the list already follows the query. An empty catalog reads `0 skills`
/// alone, since a `· 0 enabled` clause would say nothing twice over the
/// placeholder that answers an empty list. One `…`-cut row, so the header's
/// height never changes with the width.
fn skills_count_line(menu: &SkillsMenu, width: u16) -> Line<'static> {
    let total = menu.skills.len();
    let text = if total == 0 {
        skill_noun(total)
    } else {
        format!(
            "{}{FOOTER_SEPARATOR}{} {SKILLS_ON_VALUE}",
            skill_noun(total),
            menu.enabled_count()
        )
    };
    model_placeholder_row(&text, model_meta_color(), width)
}

/// The page's header: the title, the count line, and — when skills are off
/// for the session — the note saying so. The note joins the header because
/// it says what state the whole catalog is in, so it sits under the count
/// rather than between the search line and the rows it filters. It takes
/// rows only when there IS one to show, and it wraps — its "/settings" tail
/// is the fix, and a narrow terminal used to cut it. Which is also why the
/// search line has no fixed row: the caret's seat is found in the page
/// (`model_view::view_prompt_row`), never counted.
///
/// Never over an empty catalog: with nothing installed the `/settings` row
/// is unavailable, so the session always reads as off there, and the note's
/// advice is one that row refuses. It explains why *listed* rows do nothing;
/// with none listed, the placeholder answers instead.
fn skills_header_lines(menu: &SkillsMenu, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![
        super::header::page_title_line(SKILLS_TITLE, width),
        skills_count_line(menu, width),
    ];
    if !menu.session_enabled && !menu.skills.is_empty() {
        lines.extend(model_wrapped_rows(
            SKILLS_SESSION_OFF,
            toast_error_color(),
            width,
        ));
    }
    lines
}

/// The mention identifies a skill even when its list row had to cut its
/// name. Wrap it on the full page, and give it one row on the short preview.
fn skills_preview(
    row: &SkillMenuRow,
    width: u16,
    description_limit: Option<usize>,
) -> Vec<Line<'static>> {
    let mention = format!("${}", row.name);
    let titles = if description_limit.is_some() {
        vec![ellipsize(&mention, usize::from(width))]
    } else {
        wrap_text(&mention, width.max(1))
    };
    let mut lines: Vec<_> = titles
        .into_iter()
        .map(|title| Line::styled(title, Style::new().add_modifier(Modifier::BOLD)))
        .collect();
    let mut description = wrap_text(&row.description, width.max(1));
    if let Some(limit) = description_limit.filter(|&limit| description.len() > limit) {
        description.truncate(limit);
        if let Some(last) = description.last_mut() {
            last.push_str(STATUS_ELLIPSIS);
            *last = ellipsize(last, usize::from(width));
        }
    }
    lines.extend(
        description
            .into_iter()
            .map(|line| Line::styled(line, Style::new().fg(model_id_color()))),
    );
    lines
}

/// The body when the list is empty: the placeholder block between single
/// gaps — one gap carries it to the hint (the `/settings` menu's collapse,
/// so the two menus stay twins). There is no window to compact, so it is the
/// same at every height.
fn skills_placeholder_body(block: &[Line<'static>]) -> Vec<Line<'static>> {
    let mut lines = vec![Line::default()];
    lines.extend_from_slice(block);
    lines.push(Line::default());
    lines
}

/// Build the full picker with its responsive preview, then shed detail,
/// the header and eventually unselected rows as height requires. Every
/// reader (paint, height, flow and caret) uses this same page.
pub(super) fn skills_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let Some(menu) = app.skills_menu.as_ref() else {
        return Vec::new();
    };
    let rows = app.skill_menu_rows();
    let selected = menu.selected.min(rows.len().saturating_sub(1));
    let header = skills_header_lines(menu, width);
    let search = skill_search_line(&menu.query, width);
    let hint = skills_hint(rows.len(), &menu.query, width);
    let page = |mut body: Vec<Line<'static>>| {
        body.push(hint.clone());
        picker_page(&header, &search, body, width)
    };
    if rows.is_empty() {
        let block = skills_empty_lines(menu, width);
        return first_page_that_fits(
            height,
            &[&|| page(skills_placeholder_body(&block)), &|| {
                compact_page(
                    height,
                    &search,
                    &|max| placeholder_window(&block, max),
                    std::slice::from_ref(&hint),
                    width,
                )
            }],
        );
    }
    let widest_name = menu
        .skills
        .iter()
        .map(|skill| cols(&skill.name))
        .max()
        .unwrap_or(0);
    let layout = PreviewLayout {
        list_cols: row_head_cols()
            + widest_name.min(SKILLS_PREVIEW_NAME_MAX)
            + SETTINGS_VALUE_GAP
            + status_width(),
        gap: THEME_PREVIEW_GAP,
        min_cols: SKILLS_PREVIEW_MIN_COLS,
    };
    let window = |max, width| skills_window(&rows, selected, max, widest_name, width);
    let list = |width| {
        let (_, mut lines, _) = window(usize::from(SETTINGS_MENU_MAX_ROWS), width);
        lines.push(list_counter_line(selected, rows.len()));
        lines
    };
    let whole =
        |limit| page(layout.body(width, &list, &|w| skills_preview(&rows[selected], w, limit)));
    // Beside the list, the mention shares the first list row and the
    // counter supplies one more row for prose. Stacked, keep one summary
    // row before falling back to the compact picker.
    let short_description = if layout.fits_beside(width) {
        rows.len().min(usize::from(SETTINGS_MENU_MAX_ROWS))
    } else {
        1
    };
    let window = |max| window(max, width);
    let tail = std::slice::from_ref(&hint);
    first_page_that_fits(
        height,
        &[
            &|| whole(None),
            &|| whole(Some(short_description)),
            &|| compact_page_with_header(&header, &search, &window, tail, width),
            &|| compact_page(height, &search, &window, tail, width),
        ],
    )
}

/// The rows the menu's own frame occupies on a terminal `height` rows tall —
/// the built page's line count ([`skills_view_lines`]). What
/// [`skills_menu_height`] reserves under the strip, and what [`render_live`]
/// hands [`render_skills_menu`].
pub(super) fn skills_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(skills_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/skills` menu is open, or `None`
/// when it isn't (the caller then falls back to [`live_height`]). Like every
/// sibling picker the menu **replaces** the composer — and only the composer:
/// the streaming strip keeps its rows above it, so opening `/skills` mid-turn
/// never hides the running turn. The page is a compact one when the whole
/// one is taller than the terminal (`skills_view_lines`); clamped to the
/// terminal height.
#[must_use]
pub fn skills_menu_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.skills_menu.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        skills_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the inline skills browser in the composer's place. Its preview,
/// selection and controls adapt to the available region. See `docs/extensions/skills.md`.
pub fn render_skills_menu(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        skills_view_lines(app, area.width, area.height),
    );
}
