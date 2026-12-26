//! The inline `/settings` menu. See `docs/config/settings.md`.
//!
//! `/skills`' page ([`StatusListPage`]) over the live session state
//! ([`App::setting_rows`]): the settings under their groups' headings, each
//! with its value as a status, and the highlighted one described beside the
//! list or under it. What a setting has that a skill does not is a choice of
//! values, which stand under its name in the preview as the ask modal's chips.

use super::model_view::{
    ListRows, RowStatus, StatusColumns, StatusListPage, StatusRow, chip, fitted_hint,
    model_placeholder_row, picker_header, search_field,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, spans_cols, wrap_text};
use super::*;

use crate::app::SettingRow;
use crate::settings::{OFF_LABEL, ON_LABEL, SettingKey};

/// A row's value as its status: `✔ on`, `◯ off`, `– unavailable`, and any
/// other value behind a blank mark, its words under theirs. The check alone is
/// green; a value that leaves the setting doing nothing is dim.
fn setting_status(row: &SettingRow) -> RowStatus {
    let (mark, mark_color) = match row.value.as_str() {
        _ if !row.available => (SETTINGS_UNAVAILABLE_MARK, model_meta_color()),
        ON_LABEL => (SETTINGS_ON_MARK, model_active_color()),
        OFF_LABEL => (SETTINGS_OFF_MARK, model_meta_color()),
        _ => (SETTINGS_BLANK_MARK, model_meta_color()),
    };
    let off = !row.available || SETTINGS_OFF_VALUES.contains(&row.value.as_str());
    RowStatus {
        mark,
        mark_color,
        words: ellipsize(&row.value, SETTINGS_VALUE_COLS - cols(mark) - 1),
        words_color: if off {
            settings_value_off_color()
        } else {
            settings_value_color()
        },
    }
}

/// What stands under the highlighted setting's name: a chip for every value it
/// offers, the one in force lit and the app's default tagged, or, for one this
/// session can't change, why.
fn setting_values(app: &App, row: &SettingRow, width: u16) -> Vec<Line<'static>> {
    let dim = Style::new().fg(model_meta_color());
    if let Some(reason) = row.key.unavailable_reason().filter(|_| !row.available) {
        return wrap_text(
            &format!("{SETTINGS_UNAVAILABLE_LEAD}{reason}"),
            width.max(1),
        )
        .into_iter()
        .map(|line| Line::from(Span::styled(line, dim)))
        .collect();
    }
    let room = usize::from(width);
    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    for choice in app.setting_choices(row.key) {
        let mut value = vec![chip(&choice.text, choice.current)];
        if choice.default
            && choice.text != SETTINGS_DEFAULT_VALUE
            && spans_cols(&value) + cols(SETTINGS_DEFAULT_TAG) <= room
        {
            value.push(Span::styled(SETTINGS_DEFAULT_TAG, dim));
        }
        match rows.last_mut() {
            Some(last) if spans_cols(last) + cols(ASK_CHIP_GAP) + spans_cols(&value) <= room => {
                last.push(Span::raw(ASK_CHIP_GAP));
                last.extend(value);
            }
            _ => rows.push(value),
        }
    }
    rows.into_iter()
        .map(|spans| clamp_spans(spans, room))
        .collect()
}

/// What the keys do now: a move while there is somewhere to go, a change while
/// the highlighted row has one to make, and the way out, which is never
/// dropped ([`fitted_hint`]). The arrows go before the change does.
fn settings_hint(rows: &[SettingRow], selected: usize, query: &str, width: u16) -> Line<'static> {
    let close = if query.is_empty() {
        MODEL_CLOSE_HINT
    } else {
        MODEL_CLEAR_HINT
    };
    let mut clauses = Vec::with_capacity(3);
    if rows.len() > 1 {
        clauses.push(MODEL_MOVE_HINT);
    }
    if rows.get(selected).is_some_and(|row| row.available) {
        let beside_close = |change: &str| {
            [MODEL_INDENT, change, FOOTER_SEPARATOR, close.0]
                .iter()
                .map(|part| cols(part))
                .sum::<usize>()
        };
        let whole = beside_close(SETTINGS_CHANGE_HINT.0) <= usize::from(width);
        clauses.push(if whole {
            SETTINGS_CHANGE_HINT
        } else {
            SETTINGS_CHANGE_HINT_SHORT
        });
    }
    clauses.push(close);
    fitted_hint(&clauses, width)
}

/// The framed page as lines, on a terminal `height` rows tall
/// ([`StatusListPage::lines`]): what [`render_settings`] paints and
/// [`settings_rows`] counts, so the reserved height and the painted rows can
/// never disagree. The columns are sized for every setting and every value
/// there is, so nothing typed, scrolled or changed moves the preview. A search
/// lists its matches without their headings, which would be most of a list
/// that short. Empty when the menu is closed.
pub(super) fn settings_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let Some(picker) = app.settings_picker.as_ref() else {
        return Vec::new();
    };
    let settings = app.setting_rows();
    let selected = picker.selected.min(settings.len().saturating_sub(1));
    let highlighted = settings.get(selected);
    let subtitle = if highlighted.is_some_and(|row| row.key.per_user()) {
        SETTINGS_SUBTITLE_PER_USER
    } else {
        SETTINGS_SUBTITLE
    };
    let searching = !picker.query.is_empty();
    let rows = settings
        .iter()
        .map(|row| StatusRow {
            group: (!searching).then(|| row.key.group().label()),
            name: row.label.into(),
            status: setting_status(row),
            title: row.label.into(),
            description: row.description.into(),
        })
        .collect();
    let labels = SettingKey::ALL.iter().map(|key| cols(key.label()));
    let values = |width| highlighted.map_or_else(Vec::new, |row| setting_values(app, row, width));
    StatusListPage {
        header: picker_header(SETTINGS_TITLE, subtitle, width),
        search: search_field(&picker.query, SETTINGS_SEARCH_PLACEHOLDER, width),
        rows,
        selected,
        columns: StatusColumns {
            name: labels.max().unwrap_or(0),
            status: SETTINGS_VALUE_COLS,
        },
        listed: ListRows {
            beside: SETTINGS_BESIDE_MAX_ROWS,
            stacked: SETTINGS_MENU_MAX_ROWS,
            least: COMPACT_LIST_ROWS,
        },
        preview_cols: SETTINGS_PREVIEW_MIN_COLS,
        under_title: Some(&values),
        empty: vec![model_placeholder_row(
            SETTINGS_NO_MATCH,
            model_meta_color(),
            width,
        )],
        hint: settings_hint(&settings, selected, &picker.query, width),
    }
    .lines(width, height)
}

/// The rows the menu's own frame occupies — the built page's line count
/// ([`settings_view_lines`]), so the height and the paint agree by
/// construction. What [`settings_height`] reserves under the strip, and what
/// [`render_live`] hands [`render_settings`].
pub(super) fn settings_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(settings_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/settings` menu is open, or `None`
/// when it isn't (the caller then falls back to [`live_height`]). Like the
/// `/model` picker the menu **replaces** the composer — and only the composer:
/// the streaming strip keeps its rows above it (`ui::layout`'s
/// `strip_above_rows`), so opening `/settings` mid-turn never hides the
/// running turn. Clamped to the terminal height. Shared by `tui::view`'s
/// `live_region_height`, [`render_live`], and [`cursor_position`] so all three
/// agree.
#[must_use]
pub fn settings_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.settings_picker.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        settings_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the **inline** `/settings` menu into the live region, in place of the
/// composer. The page is built for the area's height, so it always fits and
/// nothing flows (`docs/architecture/view-flow.md`). Pure — `render_live`
/// paints this. See `docs/config/settings.md`.
pub fn render_settings(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        settings_view_lines(app, area.width, area.height),
    );
}
