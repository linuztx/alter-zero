//! The inline `/skills` menu. See `docs/extensions/skills.md`.
//!
//! A searchable list of skill switches and a preview of the highlighted
//! skill: what a message says to use it, then its description. The page is
//! the kit's `StatusListPage`, which `/login`'s lists share: the preview sits
//! beside the list when both columns fit and below it otherwise, and a short
//! terminal keeps the shared compact picker's search, selection and controls.
//! An MCP server's skill says whose it is there
//! (`docs/extensions/mcp-skills.md`).

use super::model_view::{
    ListRows, RowStatus, StatusColumns, StatusListPage, StatusRow, model_placeholder_row,
    model_wrapped_rows, search_field,
};
use super::theme::*;
use super::wrap::{cols, wrap_text};
use super::*;

use crate::app::SkillsMenu;
use crate::mcp::one_line;

/// The value a row ends on: its status mark, then its word — `✔ enabled`,
/// `◯ disabled` — each half in its own colour. The check alone is green
/// ([`model_active_color`]), the eye's target down a column of names, while
/// the circle stays dim; the word keeps the `/settings` two-tone, light when
/// the skill is on and dim when it is off.
fn skills_value(enabled: bool) -> RowStatus {
    if enabled {
        RowStatus {
            mark: SKILLS_ON_MARK,
            mark_color: model_active_color(),
            words: SKILLS_ON_VALUE.into(),
            words_color: settings_value_color(),
        }
    } else {
        RowStatus {
            mark: SKILLS_OFF_MARK,
            mark_color: model_meta_color(),
            words: SKILLS_OFF_VALUE.into(),
            words_color: settings_value_off_color(),
        }
    }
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
/// raises.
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

/// Whose the highlighted skill is, when it is an MCP server's: the server and
/// the skill's address there, dim under the preview's title. Nothing for a
/// skill found on this machine.
fn skill_origin_lines(origin: Option<&(String, String)>, width: u16) -> Vec<Line<'static>> {
    let Some((server, uri)) = origin else {
        return Vec::new();
    };
    [
        format!("{MCP_ORIGIN_LABEL}{}", one_line(server)),
        one_line(uri),
    ]
    .iter()
    .flat_map(|row| wrap_text(row, width.max(1)))
    .map(|row| Line::styled(row, Style::new().fg(model_meta_color())))
    .collect()
}

/// The page's lines: every skill the search leaves, its switch in the status
/// column, the highlighted one previewed under what to type for it. The
/// status column is seated for either state, so toggling never moves it, and
/// the name column for the whole catalog, so a search never does.
pub(super) fn skills_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let Some(menu) = app.skills_menu.as_ref() else {
        return Vec::new();
    };
    let rows: Vec<StatusRow> = app
        .skill_menu_rows()
        .into_iter()
        .map(|row| StatusRow {
            group: None,
            name: row.name,
            status: skills_value(row.enabled),
            title: row.typed,
            description: row.description,
        })
        .collect();
    let names = menu.skills.iter().map(|skill| cols(&skill.name));
    let origin = app.highlighted_skill().and_then(|row| row.served_by);
    let origin_rows = |width: u16| skill_origin_lines(origin.as_ref(), width);
    StatusListPage {
        header: skills_header_lines(menu, width),
        search: search_field(&menu.query, SKILLS_SEARCH_PLACEHOLDER, width),
        hint: skills_hint(rows.len(), &menu.query, width),
        rows,
        selected: menu.selected,
        columns: StatusColumns {
            name: names.max().unwrap_or(0),
            status: skills_value(false).cols(),
        },
        listed: ListRows::fixed(SETTINGS_MENU_MAX_ROWS),
        preview_cols: SKILLS_PREVIEW_MIN_COLS,
        under_title: Some(&origin_rows),
        empty: skills_empty_lines(menu, width),
    }
    .lines(width, height)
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
