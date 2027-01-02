//! The inline `/settings` menu's rendering (`docs/config/settings.md`).

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::permission::PermissionMode;
use crate::settings::{SettingAvailability, SettingKey};
use crate::ui::settings_view::settings_view_lines;
use crate::ui::theme::{
    GAP_ROWS, SETTINGS_BESIDE_MAX_ROWS, SETTINGS_SEARCH_PLACEHOLDER, SETTINGS_VALUE_COLS,
    STATUS_GAP_ROWS, STATUS_ROWS, ask_chip_color, ask_chip_current_bg, ask_chip_current_fg,
    model_active_color, model_id_color, model_meta_color, model_selected_color,
    settings_value_color, settings_value_off_color,
};
use crate::ui::wrap::cols;

/// A terminal wide enough for the highlighted setting to be described beside
/// the list.
const WIDE: u16 = 90;

/// One too narrow for that: the description goes under the list.
const NARROW: u16 = 64;

/// A terminal tall enough for the whole page.
const TALL: u16 = 200;

/// The page row the `❯` search line sits on under the header: top rule (0),
/// title (1), subtitle (2), gap (3), search (4).
const SETTINGS_SEARCH_ROW: u16 = 4;

/// The page row the list starts on: the search line, a gap, then the first
/// group's heading.
const LIST_ROW: u16 = SETTINGS_SEARCH_ROW + 2;

/// An app with the menu open and a gate present (the ordinary session shape).
fn settings_app() -> App {
    let mut app = App::new();
    app.set_permission_mode(Some(PermissionMode::Manual));
    app.open_settings();
    app
}

/// …with nothing the host can refuse available.
fn unavailable_app() -> App {
    let mut app = settings_app();
    app.set_permission_mode(None);
    app.set_setting_availability(SettingAvailability {
        checkpoints: false,
        hooks: false,
        skills: false,
        mcp: false,
        native_tools: false,
        imagegen: false,
        images: false,
        terminal_title: false,
        telemetry: false,
        update_check: false,
        announcements: false,
    });
    app
}

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// Render the menu at its natural height, like the boundary does.
fn render(app: &App, width: u16) -> Buffer {
    let height = settings_height(app, width, TALL).expect("the menu is open");
    let mut buf = buffer(width, height);
    render_settings(buf.area, &mut buf, app);
    buf
}

/// The menu's page on a terminal `height` rows tall, as trimmed plain rows.
fn page_at(app: &App, width: u16, height: u16) -> Vec<String> {
    settings_view_lines(app, width, height)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

/// Highlight row `i` of the filtered list.
fn select(app: &mut App, i: usize) {
    app.settings_picker.as_mut().expect("open").selected = i;
}

/// Highlight `key`.
fn select_key(app: &mut App, key: SettingKey) {
    let at = app
        .setting_rows()
        .iter()
        .position(|row| row.key == key)
        .expect("the row is listed");
    select(app, at);
}

/// The settings' labels, in list order.
fn labels(app: &App) -> Vec<&'static str> {
    app.setting_rows().iter().map(|row| row.label).collect()
}

/// The groups' headings.
fn headings() -> Vec<&'static str> {
    let mut headings: Vec<&str> = Vec::new();
    for key in SettingKey::ALL {
        let heading = key.group().label();
        if !headings.contains(&heading) {
            headings.push(heading);
        }
    }
    headings
}

/// What stands in the list's column of a page row painted beside a preview:
/// the row up to the preview's.
fn list_part(text: &str) -> &str {
    let at = text
        .char_indices()
        .map(|(at, _)| at)
        .find(|&at| cols(&text[..at]) == PREVIEW_COL)
        .unwrap_or(text.len());
    text[..at].trim_end()
}

/// …and in the preview's.
fn preview_part(text: &str) -> &str {
    text[list_part(text).len()..].trim()
}

/// The column the preview beside the list starts on: the list's — the head
/// (4), the widest label (18), the gap (3) and the values — and a gap.
const PREVIEW_COL: usize = 4 + 18 + 3 + SETTINGS_VALUE_COLS + 4;

/// The label a page row lists, with the column its mark or value seat starts
/// at, or `None` for a row that is not a setting's.
fn listed<'a>(text: &str, labels: &[&'a str]) -> Option<(&'a str, usize)> {
    let body = text.strip_prefix("  → ").or_else(|| {
        text.strip_prefix("    ")
            .filter(|body| !body.starts_with(' '))
    })?;
    // The longest label the row could be, so `MCP` never stands for another.
    let label = labels
        .iter()
        .filter(|label| body.starts_with(**label))
        .max_by_key(|label| label.len())?;
    body[label.len()..]
        .starts_with("   ")
        .then_some((*label, 4 + 18 + 3))
}

fn setting_rows(texts: &[String], labels: &[&str]) -> usize {
    texts.iter().filter(|t| listed(t, labels).is_some()).count()
}

/// The row of `texts` the `→` is on.
fn highlighted_at(texts: &[String]) -> usize {
    texts
        .iter()
        .position(|t| t.starts_with("  → "))
        .unwrap_or_else(|| panic!("a row is highlighted: {texts:#?}"))
}

// --- the page's shape (docs/config/settings.md, docs/architecture/view-flow.md) ---

#[test]
fn the_whole_page_describes_the_highlighted_setting_beside_the_list() {
    // The family's page: the header saying what a change does, the search
    // field saying what to type, the settings under their groups' headings
    // with each value as a state, the counter — and beside them the
    // highlighted one: its values, the lit one in force, and what it does.
    let rule = "─".repeat(90);
    assert_eq!(
        page_at(&settings_app(), WIDE, TALL),
        [
            rule.as_str(),
            "  Settings",
            "  Changes apply at once and are saved for this directory",
            "",
            "  ❯ Search by name or description",
            "",
            "  Display                                      Hide thinking",
            "  → Hide thinking        ✔ on                   on (default)   off",
            "    Verbose output       ◯ off",
            "    Show images          ✔ on                  Hide the model's chain-of-thought instead",
            "    Image width            120                 of streaming it above the composer",
            "    Auto-resize images   ✔ on",
            "    Animate mascot       ✔ on",
            "    Thread title         ✔ on",
            "    Terminal title         thread + project",
            "    (1/28)",
            "",
            "  ↑/↓ to navigate · ←/→ or Enter/Space to change · Esc to close",
            rule.as_str(),
        ]
    );
}

#[test]
fn a_narrow_page_describes_it_under_five_rows_of_the_list() {
    let rule = "─".repeat(usize::from(NARROW));
    assert_eq!(
        page_at(&settings_app(), NARROW, TALL),
        [
            rule.as_str(),
            "  Settings",
            "  Changes apply at once and are saved for this directory",
            "",
            "  ❯ Search by name or description",
            "",
            "  Display",
            "  → Hide thinking        ✔ on",
            "    Verbose output       ◯ off",
            "    Show images          ✔ on",
            "    Image width            120",
            "    (1/28)",
            "",
            "  Hide thinking",
            "   on (default)   off",
            "",
            "  Hide the model's chain-of-thought instead of streaming it",
            "  above the composer",
            "",
            "  ↑/↓ to navigate · ←/→ or Enter/Space to change · Esc to close",
            rule.as_str(),
        ]
    );
}

#[test]
fn a_standard_terminal_has_room_for_both_columns() {
    // Eighty columns: the list's 43, the gap and the narrowest preview.
    let app = settings_app();
    let beside = |width| {
        page_at(&app, width, TALL)
            .iter()
            .any(|t| t.starts_with("  Display") && t.ends_with("Hide thinking"))
    };
    assert!(beside(80));
    assert!(!beside(79), "a column short, it goes under the list");
}

#[test]
fn the_title_wears_the_page_title_dress_over_a_dim_subtitle() {
    let lines = settings_view_lines(&settings_app(), WIDE, TALL);
    assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
    assert!(
        lines[2]
            .spans
            .iter()
            .filter(|span| !span.content.trim().is_empty())
            .all(|span| span.style.fg == Some(model_meta_color())),
        "{:?}",
        lines[2]
    );
}

#[test]
fn the_subtitle_says_how_far_the_highlighted_change_reaches() {
    // Three rows are the user's own (docs/config/per-directory-state.md);
    // every other one is this directory's, and the page used to say neither.
    let mut app = settings_app();
    for i in 0..SettingKey::ALL.len() {
        select(&mut app, i);
        let reach = if SettingKey::ALL[i].per_user() {
            "  Changes apply at once and are saved for every directory"
        } else {
            "  Changes apply at once and are saved for this directory"
        };
        // On one row wherever the siblings' are: nothing under it moves as
        // the highlight goes from one kind to the other.
        for width in [60, NARROW, WIDE] {
            assert_eq!(
                page_at(&app, width, TALL)[2..4],
                [reach, ""],
                "{width} {:?}",
                SettingKey::ALL[i]
            );
        }
    }
}

// --- the list ---

#[test]
fn a_highlighted_setting_is_always_under_its_groups_heading() {
    // The window scrolls past a heading long before the last of its rows;
    // the heading then stays on the window's first row.
    let mut app = settings_app();
    let headings = headings();
    for width in [NARROW, 80, WIDE] {
        for (i, key) in SettingKey::ALL.iter().enumerate() {
            select(&mut app, i);
            let texts = page_at(&app, width, TALL);
            let above = &texts[usize::from(LIST_ROW)..highlighted_at(&texts)];
            let heading = above
                .iter()
                .rev()
                .map(|t| list_part(t).trim())
                .find(|t| headings.contains(t));
            assert_eq!(
                heading,
                Some(key.group().label()),
                "{width} {key:?}: {texts:#?}"
            );
        }
    }
}

#[test]
fn a_heading_never_stands_over_another() {
    let mut app = settings_app();
    let headings = headings();
    let labels = labels(&app);
    for width in [NARROW, WIDE] {
        for i in 0..labels.len() {
            select(&mut app, i);
            let texts = page_at(&app, width, TALL);
            for pair in texts.windows(2) {
                if headings.contains(&list_part(&pair[0]).trim()) {
                    assert!(
                        listed(&pair[1], &labels).is_some(),
                        "{width} row {i}: a heading over no row: {texts:#?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_heading_is_set_apart_from_the_rows_under_it() {
    let lines = settings_view_lines(&settings_app(), WIDE, TALL);
    let heading = &lines[usize::from(LIST_ROW)];
    let words = heading
        .spans
        .iter()
        .find(|span| span.content.trim() == "Display")
        .expect("the first group");
    assert_eq!(words.style.fg, Some(model_id_color()));
    assert!(words.style.add_modifier.contains(Modifier::BOLD));
}

#[test]
fn a_search_lists_its_matches_bare() {
    // A match or two under a heading each would be more heading than list.
    let mut app = settings_app();
    type_into(&mut app, "title");
    let texts = page_at(&app, WIDE, TALL);
    assert_eq!(setting_rows(&texts, &labels(&app)), 2, "{texts:#?}");
    assert!(
        texts[usize::from(LIST_ROW)].starts_with("  → Thread title"),
        "straight under the search: {texts:#?}"
    );
    assert!(texts.iter().any(|t| t == "    (1/2)"), "{texts:#?}");
}

#[test]
fn the_counter_counts_the_settings_and_not_their_headings() {
    let mut app = settings_app();
    let total = SettingKey::ALL.len();
    for i in [0, 1, 11, total - 1] {
        select(&mut app, i);
        let texts = page_at(&app, WIDE, TALL);
        assert!(
            texts
                .iter()
                .any(|t| list_part(t) == format!("    ({}/{total})", i + 1)),
            "{texts:#?}"
        );
    }
}

#[test]
fn nothing_moves_but_the_highlight_as_the_selection_walks() {
    // One height, one value column and one preview column at every setting,
    // on every terminal with room for the two columns — whatever this
    // session can and can't change.
    for mut app in [settings_app(), unavailable_app()] {
        let labels = labels(&app);
        for width in [80, WIDE, 100, 120, 200] {
            for i in 0..labels.len() {
                select(&mut app, i);
                let texts = page_at(&app, width, TALL);
                let context = format!("{width} columns, {}: {texts:#?}", labels[i]);
                assert_eq!(texts.len(), 19, "{context}");
                let rows = &texts[usize::from(LIST_ROW)..];
                assert_eq!(preview_part(&rows[0]), labels[i], "the title: {context}");
                let listed_rows = rows.iter().filter(|t| listed(t, &labels).is_some());
                assert!(
                    listed_rows.count() + headings().len() >= usize::from(SETTINGS_BESIDE_MAX_ROWS),
                    "{context}"
                );
            }
        }
    }
}

#[test]
fn every_label_and_value_fits_its_column() {
    // The columns are constants, so nothing scrolled, searched or changed
    // moves the preview; a value longer than its column would be cut.
    for app in [settings_app(), unavailable_app()] {
        for row in app.setting_rows() {
            assert!(cols(row.label) <= 18, "{}", row.label);
            let choices = app.setting_choices(row.key);
            for value in choices.iter().map(|c| c.text.as_str()).chain([&*row.value]) {
                assert!(
                    2 + cols(value) <= SETTINGS_VALUE_COLS,
                    "{}: {value:?}",
                    row.label
                );
            }
        }
    }
    assert_eq!(2 + cols("thread + project"), SETTINGS_VALUE_COLS);
}

#[test]
fn a_switch_wears_its_mark_and_any_other_value_stands_under_the_words() {
    // `✔ on` / `◯ off`, the family's marks: green on the check alone, and
    // `off` dim, so a glance down the column finds what is doing something.
    let buf = render(&settings_app(), WIDE);
    let value = |label: &str| {
        let y = (0..buf.area.height)
            .find(|&y| row(&buf, y, WIDE).contains(&format!(" {label}  ")))
            .unwrap_or_else(|| panic!("{label} is listed"));
        let cell = |x: u16| (buf[(x, y)].symbol().to_string(), buf[(x, y)].fg);
        (cell(25), cell(27))
    };
    let (check, on) = value("Show images");
    assert_eq!(check, ("✔".to_string(), model_active_color()));
    assert_eq!(on, ("o".to_string(), settings_value_color()));
    let (circle, off) = value("Verbose output");
    assert_eq!(circle, ("◯".to_string(), model_meta_color()));
    assert_eq!(off, ("o".to_string(), settings_value_off_color()));
    let (blank, width) = value("Image width");
    assert_eq!(blank.0, " ", "no mark stands for a number");
    assert_eq!(width, ("1".to_string(), settings_value_color()));
}

#[test]
fn a_value_that_leaves_a_setting_doing_nothing_is_dim() {
    // `never` is the Ask timeout's off state (docs/tools/ask.md): no clock
    // runs. `default` leaves the temperature to the provider, and with no
    // limit nothing counts a turn's tool calls.
    let mut app = settings_app();
    app.settings_mut().ask_timeout_secs = 0;
    for (search, value) in [
        ("timeout", "never"),
        ("temperature", "default"),
        ("max tool", "no limit"),
    ] {
        app.settings_picker.as_mut().expect("open").query = search.to_string();
        let buf = render(&app, WIDE);
        assert_eq!(buf[(27, LIST_ROW)].fg, settings_value_off_color());
        assert!(
            row(&buf, LIST_ROW, WIDE).contains(&format!("  {value}")),
            "{value}"
        );
    }
}

#[test]
fn an_unavailable_row_says_only_that() {
    // `false (unavailable)` named a value nothing in the session was acting
    // on.
    let mut app = unavailable_app();
    select_key(&mut app, SettingKey::Checkpoints);
    let buf = render(&app, WIDE);
    let y = (0..buf.area.height)
        .find(|&y| row(&buf, y, WIDE).contains("→ Checkpoints"))
        .expect("listed");
    let text = row(&buf, y, WIDE);
    assert_eq!(list_part(&text), "  → Checkpoints          – unavailable");
    for x in [25, 27] {
        assert_eq!(buf[(x, y)].fg, settings_value_off_color());
    }
}

// --- the highlighted setting's values ---

/// The rows of `key`'s preview beside the list at `width`, its title first.
fn preview(app: &mut App, key: SettingKey, width: u16) -> Vec<String> {
    select_key(app, key);
    let mut rows: Vec<String> = page_at(app, width, TALL)[usize::from(LIST_ROW)..]
        .iter()
        .take(usize::from(SETTINGS_BESIDE_MAX_ROWS) + 1)
        .map(|t| preview_part(t).to_string())
        .collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

#[test]
fn the_values_a_setting_offers_stand_under_its_name() {
    // They used to come out one Enter at a time. The one in force is lit and
    // the one a fresh directory starts on says so — but not where the value
    // is itself called `default`.
    let mut app = settings_app();
    for (key, strip) in [
        (SettingKey::Verbose, "on    off (default)"),
        (SettingKey::ImageWidth, "60    80    120 (default)"),
        (
            SettingKey::PermissionMode,
            "manual    edit    auto (default)   master",
        ),
        (
            SettingKey::TerminalTitle,
            "thread + project (default)   thread only    off",
        ),
        (
            SettingKey::Temperature,
            "default    0.0    0.3    0.5    0.7    1.0",
        ),
        (
            SettingKey::AskTimeout,
            "5m    10m (default)   20m    30m    1h    never",
        ),
    ] {
        assert_eq!(preview(&mut app, key, 120)[1], strip, "{key:?}");
    }
}

#[test]
fn only_the_value_in_force_is_lit_and_a_change_moves_the_light() {
    let mut app = settings_app();
    select_key(&mut app, SettingKey::ImageWidth);
    let lit = |app: &App| -> Vec<String> {
        let lines = settings_view_lines(app, WIDE, TALL);
        let strip = &lines[usize::from(LIST_ROW) + 1];
        let chips = strip.spans.iter().filter(|span| {
            let text = span.content.trim();
            !text.is_empty() && text.parse::<u16>().is_ok()
        });
        for chip in chips.clone() {
            let style = Style::new()
                .fg(ask_chip_current_fg())
                .bg(ask_chip_current_bg());
            assert!(
                chip.style == style || chip.style == Style::new().fg(ask_chip_color()),
                "{chip:?}"
            );
        }
        chips
            .filter(|span| span.style.bg == Some(ask_chip_current_bg()))
            .map(|span| span.content.to_string())
            .collect()
    };
    assert_eq!(lit(&app), [" 120 "]);
    press(&mut app, KeyCode::Left);
    assert_eq!(lit(&app), [" 80 "]);
}

#[test]
fn a_strip_too_wide_for_its_column_wraps_between_values() {
    // At 80 columns the preview has 33.
    let mut app = settings_app();
    let rows = preview(&mut app, SettingKey::AskTimeout, 80);
    assert_eq!(rows[1], "5m    10m (default)   20m");
    assert_eq!(rows[2], "30m    1h    never");
    assert_eq!(rows[3], "", "a gap over the description");
    // However narrow, every value is there and in one piece.
    for width in [24, 30, 40, 50, NARROW, 80, WIDE] {
        for &key in SettingKey::ALL {
            select_key(&mut app, key);
            let lines = settings_view_lines(&app, width, TALL);
            let chips: Vec<&str> = lines
                .iter()
                .flat_map(|line| &line.spans)
                .map(|span| &*span.content)
                .collect();
            for choice in app.setting_choices(key) {
                assert!(
                    chips.contains(&format!(" {} ", choice.text).as_str()),
                    "{width} {key:?} lost {:?}: {chips:?}",
                    choice.text
                );
            }
        }
    }
}

#[test]
fn a_value_the_menu_does_not_offer_is_the_first_and_lit() {
    let mut app = settings_app();
    app.settings_mut().ask_timeout_secs = 90;
    let rows = preview(&mut app, SettingKey::AskTimeout, 120);
    assert_eq!(
        rows[1],
        "1m 30s    5m    10m (default)   20m    30m    1h    never"
    );
}

#[test]
fn an_unavailable_setting_says_why_where_its_values_would_be() {
    let mut app = unavailable_app();
    let rows = preview(&mut app, SettingKey::ImageGen, WIDE);
    assert_eq!(rows[0], "Image generation");
    assert_eq!(rows[1], "Unavailable — it needs a ChatGPT sign-in");
    assert_eq!(rows[2], "(/login, then Sign in with an account)");
    assert_eq!(rows[3], "");
    let dim = settings_view_lines(&app, WIDE, TALL)
        .iter()
        .flat_map(|line| line.spans.clone())
        .find(|span| span.content.starts_with("Unavailable"))
        .expect("the reason");
    assert_eq!(dim.style.fg, Some(model_meta_color()));
}

#[test]
fn a_description_reads_whole_beside_the_list() {
    for mut app in [settings_app(), unavailable_app()] {
        for width in [80, 81, 85, WIDE, 120] {
            for &key in SettingKey::ALL {
                let rows = preview(&mut app, key, width);
                let words = rows
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                assert!(
                    words.ends_with(key.description()),
                    "{width} {key:?}: {rows:#?}"
                );
            }
        }
    }
}

// --- the hint ---

/// The page's hint row.
fn hint(app: &App, width: u16) -> String {
    let texts = page_at(app, width, TALL);
    texts[texts.len() - 2].clone()
}

#[test]
fn the_hint_offers_what_the_keys_do_now() {
    let mut app = settings_app();
    assert_eq!(
        hint(&app, WIDE),
        "  ↑/↓ to navigate · ←/→ or Enter/Space to change · Esc to close"
    );
    // One match has nowhere to move to, and Esc clears the search first.
    type_into(&mut app, "retry");
    assert_eq!(
        hint(&app, WIDE),
        "  ←/→ or Enter/Space to change · Esc to clear"
    );
    type_into(&mut app, "zzz");
    assert_eq!(hint(&app, WIDE), "  Esc to clear", "nothing to change");
    // A row this session can't change offers no change.
    let mut app = unavailable_app();
    select_key(&mut app, SettingKey::Checkpoints);
    assert_eq!(hint(&app, WIDE), "  ↑/↓ to navigate · Esc to close");
}

#[test]
fn a_narrow_hint_gives_up_the_move_then_the_arrows_and_never_the_way_out() {
    let app = settings_app();
    assert_eq!(hint(&app, 63).len(), hint(&app, WIDE).len(), "whole at 63");
    assert_eq!(
        hint(&app, 62),
        "  ←/→ or Enter/Space to change · Esc to close"
    );
    assert_eq!(
        hint(&app, 45),
        "  ←/→ or Enter/Space to change · Esc to close"
    );
    assert_eq!(hint(&app, 44), "  Enter/Space to change · Esc to close");
    assert_eq!(hint(&app, 38), "  Enter/Space to change · Esc to close");
    assert_eq!(hint(&app, 37), "  Esc to close");
}

// --- the search line ---

#[test]
fn the_empty_search_field_says_what_to_type() {
    let app = settings_app();
    let buf = render(&app, WIDE);
    let search = row(&buf, SETTINGS_SEARCH_ROW, WIDE);
    assert_eq!(
        search.trim_end(),
        format!("  ❯ {SETTINGS_SEARCH_PLACEHOLDER}")
    );
    assert_eq!(buf[(2, SETTINGS_SEARCH_ROW)].fg, model_selected_color());
    assert_eq!(buf[(4, SETTINGS_SEARCH_ROW)].fg, model_meta_color());
    assert_eq!(
        cursor_position(buf.area, &app),
        (4, SETTINGS_SEARCH_ROW),
        "typing starts ahead of the suggestion"
    );
}

#[test]
fn the_search_query_takes_the_suggestions_place() {
    let mut app = settings_app();
    type_into(&mut app, "temp");
    let buf = render(&app, WIDE);
    assert_eq!(row(&buf, SETTINGS_SEARCH_ROW, WIDE).trim_end(), "  ❯ temp");
    // …and the list narrowed to the one match.
    assert!(row(&buf, LIST_ROW, WIDE).starts_with("  → Temperature"));
    let area = Rect::new(0, 3, WIDE, buf.area.height);
    assert_eq!(
        cursor_position(area, &app),
        (2 + 2 + 4, 3 + SETTINGS_SEARCH_ROW),
        "at the end of the query"
    );
}

#[test]
fn a_search_matching_nothing_collapses_to_a_placeholder_and_the_hint() {
    // Nothing matched means there is no count and nothing to describe, so
    // those slots collapse to one blank gap (the `/model` picker's
    // placeholder rule).
    let mut app = settings_app();
    type_into(&mut app, "zzz");
    let rule = "─".repeat(usize::from(WIDE));
    assert_eq!(
        page_at(&app, WIDE, TALL),
        [
            rule.as_str(),
            "  Settings",
            "  Changes apply at once and are saved for this directory",
            "",
            "  ❯ zzz",
            "",
            "  No matching settings",
            "",
            "  Esc to clear",
            rule.as_str(),
        ]
    );
}

// --- the region the page reserves ---

#[test]
fn the_height_is_the_built_page_clamped_to_the_terminal() {
    let mut app = settings_app();
    assert_eq!(settings_height(&app, WIDE, TALL), Some(19));
    assert_eq!(settings_height(&app, WIDE, 5), Some(5));
    // A narrowed search shrinks the list — and so the region.
    type_into(&mut app, "retry");
    let page = page_at(&app, WIDE, TALL).len();
    assert!(page < 19, "{page}");
    assert_eq!(
        settings_height(&app, WIDE, TALL),
        Some(u16::try_from(page).expect("rows"))
    );
    // Closed, there is no menu height at all (the caller falls back to the
    // composer's).
    app.close_settings();
    assert_eq!(settings_height(&app, WIDE, TALL), None);
}

#[test]
fn the_menu_reserves_the_running_turn_strip_above_it() {
    // `/settings` opens mid-turn like `/model` and `/login`, and replaces the
    // composer only: the streaming strip (here a running tool's live cell over
    // the spinner status line) keeps its rows above the menu's frame — the ↓
    // manager band's rule (docs/tools/background.md, docs/config/settings.md).
    let mut app = settings_app();
    let alone = settings_height(&app, WIDE, TALL).expect("open");
    app.begin_stream();
    app.start_tool("Bash", "cargo test", None);
    let preview = preview_rows(&app, WIDE);
    assert!(preview > 0, "the running tool previews mid-turn");
    let strip = preview + GAP_ROWS + STATUS_ROWS + STATUS_GAP_ROWS;
    assert_eq!(settings_height(&app, WIDE, TALL), Some(strip + alone));
    // Idle again, the menu is alone.
    app.end_tool("ok", true);
    app.finish_stream();
    app.end_turn(1);
    assert_eq!(settings_height(&app, WIDE, TALL), Some(alone));
}

#[test]
fn the_menu_paints_the_page_its_height_reserves() {
    let app = settings_app();
    for (width, terminal) in [(WIDE, TALL), (WIDE, 12), (NARROW, TALL), (NARROW, 12)] {
        let height = settings_height(&app, width, terminal).expect("open");
        let mut buf = buffer(width, height);
        render_settings(buf.area, &mut buf, &app);
        let painted: Vec<String> = (0..height)
            .map(|y| row(&buf, y, width).trim_end().to_string())
            .collect();
        assert_eq!(
            painted,
            page_at(&app, width, terminal),
            "{width} {terminal}"
        );
    }
}

#[test]
fn the_settings_menu_never_flows() {
    let app = settings_app();
    for width in [NARROW, WIDE] {
        for height in (1..=24).chain([TALL]) {
            assert!(
                crate::ui::view_flow(&app, width, height, 1000).is_none(),
                "{height} rows: a rung fits"
            );
        }
    }
}

#[test]
fn every_page_fits_hugs_its_frame_and_never_stacks_blank_rows() {
    for mut app in [settings_app(), unavailable_app()] {
        for query in ["", "image", "tools", "zzz"] {
            app.settings_picker.as_mut().expect("open").query = query.to_string();
            for width in [12_u16, 16, 24, 40, NARROW, 78, 80, WIDE, 140] {
                for i in 0..app.setting_rows().len().max(1) {
                    select(&mut app, i);
                    for height in [1, 2, 5, 7, 9, 11, 12, 13, 15, 16, 17, 18, 19, 21, 24, TALL] {
                        let texts = page_at(&app, width, height);
                        let context =
                            format!("{width}×{height} searching {query:?} at {i}: {texts:#?}");
                        if width >= 40 || height <= 9 {
                            assert!(texts.len() <= usize::from(height), "{context}");
                        }
                        assert!(
                            texts.iter().all(|t| cols(t) <= usize::from(width)),
                            "a row overflows: {context}"
                        );
                        assert!(
                            texts
                                .windows(2)
                                .all(|pair| !(pair[0].is_empty() && pair[1].is_empty())),
                            "two blank rows stack: {context}"
                        );
                        // The rungs under seven rows shed a rule or both.
                        if height >= 7 {
                            let lines: Vec<Line<'static>> =
                                texts.iter().cloned().map(Line::from).collect();
                            assert_frame_hugs_content(&context, &lines);
                        }
                    }
                }
            }
        }
    }
}

// --- shorter terminals: what is optional goes, the choices stay ---

#[test]
fn the_window_gives_up_a_row_at_a_time_before_the_page_turns_compact() {
    // Nineteen rows down to thirteen: the page always fills the terminal it
    // is given, the description cut to the list's height beside it, and the
    // setting Enter would change always listed.
    let mut app = settings_app();
    let labels = labels(&app);
    for i in 0..labels.len() {
        select(&mut app, i);
        for height in 13..=19_u16 {
            let texts = page_at(&app, WIDE, height);
            let context = format!("{height} rows, {}: {texts:#?}", labels[i]);
            assert_eq!(texts.len(), usize::from(height), "{context}");
            let at = highlighted_at(&texts);
            assert!(
                texts[at].starts_with(&format!("  → {}", labels[i])),
                "{context}"
            );
            assert!(
                texts
                    .iter()
                    .any(|t| list_part(t) == format!("    ({}/{})", i + 1, labels.len())),
                "the counter: {context}"
            );
            assert_eq!(
                preview_part(&texts[usize::from(LIST_ROW)]),
                labels[i],
                "its name: {context}"
            );
        }
    }
}

#[test]
fn the_headings_go_once_the_window_is_too_short_for_them() {
    let app = settings_app();
    let headed = |height| {
        page_at(&app, WIDE, height)
            .iter()
            .any(|t| list_part(t) == "  Display")
    };
    assert!(headed(15), "five rows of list");
    assert!(!headed(14), "four");
    assert!(!headed(12), "nor on the compact page");
}

#[test]
fn a_cut_description_ends_on_an_ellipsis_and_leaves_the_values_whole() {
    let mut app = settings_app();
    select_key(&mut app, SettingKey::AskTimeout);
    let texts = page_at(&app, WIDE, 13);
    let rows: Vec<&str> = texts[usize::from(LIST_ROW)..]
        .iter()
        .take(4)
        .map(|t| preview_part(t))
        .collect();
    assert_eq!(rows[0], "Ask timeout");
    for value in ["5m", "10m (default)", "20m", "30m", "1h", "never"] {
        assert!(
            rows[1..].iter().any(|row| row.contains(value)),
            "{value}: {rows:#?}"
        );
    }
    let texts = page_at(&app, WIDE, 15);
    assert!(
        texts.iter().any(|t| t.ends_with('…')),
        "cut, never silently: {texts:#?}"
    );
}

#[test]
fn a_narrow_page_cuts_its_description_to_a_row_before_the_list_shrinks() {
    let mut app = settings_app();
    let labels = labels(&app);
    select_key(&mut app, SettingKey::AskTimeout);
    let whole = page_at(&app, NARROW, TALL);
    let texts = page_at(&app, NARROW, u16::try_from(whole.len()).expect("rows") - 1);
    assert_eq!(
        setting_rows(&texts, &labels),
        setting_rows(&whole, &labels),
        "the list is whole: {texts:#?}"
    );
    let description = texts
        .iter()
        .find(|t| t.contains("How long a question waits"))
        .expect("the description");
    assert!(description.ends_with('…'), "{texts:#?}");
}

#[test]
fn the_compact_page_is_the_familys_short_page() {
    // Rule, the header and its gap, the search line with the `↑` slot
    // directly under it, three rows, the `↓` slot directly over the hint,
    // rule — the /theme and /skills compact pages, row for row, no blank row
    // hugging either rule.
    let rule = "─".repeat(usize::from(WIDE));
    let more = format!("  ↓ {} more below", SettingKey::ALL.len() - 3);
    let compact = [
        "  ❯ Search by name or description",
        "",
        "  → Hide thinking        ✔ on",
        "    Verbose output       ◯ off",
        "    Show images          ✔ on",
        more.as_str(),
        "  ↑/↓ to navigate · ←/→ or Enter/Space to change · Esc to close",
        rule.as_str(),
    ];
    let mut headed = vec![
        rule.as_str(),
        "  Settings",
        "  Changes apply at once and are saved for this directory",
        "",
    ];
    headed.extend(compact);
    assert_eq!(page_at(&settings_app(), WIDE, 12), headed);
    // A row shorter, the header yields too: the search line hugs the rule.
    let mut bare = vec![rule.as_str()];
    bare.extend(compact);
    assert_eq!(page_at(&settings_app(), WIDE, 11), bare);
}

#[test]
fn the_compact_window_keeps_the_selection_in_its_middle_and_holds_still() {
    // Neither the frame nor the value column moves as ↑/↓ walk the window.
    let mut app = settings_app();
    let labels = labels(&app);
    for i in 0..labels.len() {
        select(&mut app, i);
        let texts = page_at(&app, WIDE, 12);
        assert_eq!(texts.len(), 12, "{texts:#?}");
        assert_eq!(setting_rows(&texts, &labels), 3, "{texts:#?}");
        if (1..labels.len() - 1).contains(&i) {
            assert!(
                texts[7].starts_with(&format!("  → {}", labels[i])),
                "{texts:#?}"
            );
        }
        if i > 1 {
            let hidden = (i - 1).min(labels.len() - 3);
            assert_eq!(texts[5], format!("  ↑ {hidden} more above"), "{texts:#?}");
        }
    }
}

#[test]
fn a_tiny_terminal_keeps_the_settings_search_line() {
    let app = settings_app();
    for width in [NARROW, WIDE] {
        assert_sheds_to_its_search_line(
            |height| page_at(&app, width, height),
            SETTINGS_SEARCH_PLACEHOLDER,
            "→ Hide thinking",
            "Enter/Space to change",
        );
        for height in 1..=24 {
            assert_caret_on_search_line(&app, &page_at(&app, width, height), width, "");
        }
    }
}

#[test]
fn a_tiny_terminal_keeps_what_was_typed_over_no_settings_match() {
    let mut app = settings_app();
    type_into(&mut app, "zzz");
    assert_sheds_to_its_search_line(
        |height| page_at(&app, WIDE, height),
        "zzz",
        "No matching settings",
        "Esc to clear",
    );
    for height in 1..=9 {
        assert_caret_on_search_line(&app, &page_at(&app, WIDE, height), WIDE, "zzz");
    }
}

#[test]
fn a_row_too_narrow_for_its_columns_keeps_the_name_and_says_the_value() {
    // A switch's mark stands for its word there; a value with no mark has
    // nothing shorter to say, so it stays and the name gives way.
    let mut app = settings_app();
    let texts = page_at(&app, 28, TALL);
    assert!(
        texts.iter().any(|t| t == "  → Hide thinking      ✔"),
        "{texts:#?}"
    );
    assert!(
        texts.iter().any(|t| t == "    Image width          120"),
        "{texts:#?}"
    );
    select_key(&mut app, SettingKey::TerminalTitle);
    let texts = page_at(&app, 28, TALL);
    let row = &texts[highlighted_at(&texts)];
    assert!(row.ends_with("thread + project"), "{texts:#?}");
}
