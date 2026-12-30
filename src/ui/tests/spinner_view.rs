//! The inline `/spinner` picker view (`docs/screen/spinner.md`).

use super::*;
use crate::app::{STATUS_VERBS, Spinner, Theme, VERB_ROTATION};
use crate::ui::palette::palette_of;
use crate::ui::spinner::{Wash, spinner_spans};
use crate::ui::spinner_view::{spinner_menu_rows, spinner_view_lines};
use crate::ui::theme::SPINNER_SEARCH_PLACEHOLDER;
use crate::ui::wrap::cols;

/// A standard terminal: wide enough for the side-by-side page.
const WIDE: u16 = 80;
/// A terminal too narrow for it: the preview stacks under the list.
const NARROW: u16 = 60;
/// A terminal tall enough for the whole page at any of these widths.
const TALL: u16 = 200;

/// An app with session info and the picker open (the ordinary shape).
fn open_app() -> App {
    let mut app = with_session();
    app.open_spinner_picker();
    app
}

fn texts(app: &App, width: u16) -> Vec<String> {
    page_at(app, width, TALL)
}

/// The page on a terminal `height` rows tall, as trimmed plain rows.
fn page_at(app: &App, width: u16, height: u16) -> Vec<String> {
    spinner_view_lines(app, width, height)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

fn select(app: &mut App, i: usize) {
    app.spinner_picker.as_mut().expect("open").selected = i;
}

/// Whether `text` is the list row for `name`: past the indent and the `→`
/// marker it opens with the name (a caption or preview row mentioning the
/// same word doesn't count).
fn is_row_for(text: &str, name: &str) -> bool {
    let t = text.trim_start();
    let t = t.strip_prefix("→ ").unwrap_or(t);
    t.starts_with(name) && t[name.len()..].chars().next().is_none_or(|c| c == ' ')
}

/// The page's row index for `name`.
fn row_index(texts: &[String], name: &str) -> usize {
    texts
        .iter()
        .position(|t| is_row_for(t, name))
        .unwrap_or_else(|| panic!("no row for {name}: {texts:#?}"))
}

/// The page's row for `name`.
fn row_for<'a>(texts: &'a [String], name: &str) -> &'a String {
    &texts[row_index(texts, name)]
}

/// The display column `needle` starts at in `text`.
fn col_of(text: &str, needle: &str) -> usize {
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} not in {text:?}"));
    cols(&text[..at])
}

/// The row carrying the sample status line.
fn preview(texts: &[String]) -> &String {
    texts
        .iter()
        .find(|t| t.contains("Hatching…"))
        .unwrap_or_else(|| panic!("no preview line: {texts:?}"))
}

/// Whether the page at `width` lays the preview **beside** the list: the
/// sample status line shares a row with a style's row.
fn is_beside(app: &App, width: u16) -> bool {
    texts(app, width)
        .iter()
        .any(|t| Spinner::ALL.iter().any(|s| is_row_for(t, s.name())) && t.contains("Hatching…"))
}

/// The frame `spinner` shows `ms` after the picker opened, ending in the
/// separator space the status line puts before its verb.
fn frame(spinner: Spinner, ms: u64) -> String {
    spinner_spans(spinner, Duration::from_millis(ms), Wash::Banner)
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

/// The display column the row's glyph starts at, for the list row naming
/// `name`.
fn glyph_col(texts: &[String], name: &str) -> usize {
    let row = row_for(texts, name);
    let after = row.find(name).expect("the name") + name.len();
    let glyph = row[after..].trim_start();
    cols(row) - cols(glyph)
}

#[test]
fn the_page_is_titled_and_its_five_rows_wear_the_pickers_arrow() {
    // A title over a dim line saying what a spinner is, a gap, the search
    // line, a gap, then five styles around the highlighted one — its `→`
    // under the `❯`, the only `❯` on the page — over the counter.
    for width in [WIDE, NARROW] {
        let lines = spinner_view_lines(&open_app(), width, TALL);
        let texts: Vec<String> = lines
            .iter()
            .map(|line| plain(line).trim_end().to_string())
            .collect();
        assert_eq!(texts[1], "  Select spinner", "{texts:#?}");
        assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
        assert!(
            texts[2].starts_with("  The status line's animation"),
            "{texts:#?}"
        );
        let search = texts
            .iter()
            .position(|t| t == EMPTY_NAME_SEARCH)
            .expect("the search line");
        assert_eq!(texts[search + 1], "", "a gap under it: {texts:#?}");
        let first = search + 2;
        assert!(texts[first].starts_with("    helix "), "{texts:#?}");
        assert!(texts[first + 2].starts_with("  → gravity "), "{texts:#?}");
        assert!(texts[first + 4].starts_with("    comet "), "{texts:#?}");
        assert!(
            texts[first + 5].starts_with(&format!("    (5/{})", Spinner::ALL.len())),
            "the counter closes the five rows: {texts:#?}"
        );
        assert_eq!(
            texts.iter().filter(|t| t.contains('❯')).count(),
            1,
            "one ❯, the search prompt's: {texts:#?}"
        );
    }
}

#[test]
fn closed_builds_nothing() {
    assert!(spinner_view_lines(&with_session(), 80, TALL).is_empty());
    assert_eq!(spinner_picker_height(&with_session(), 80, 200), None);
}

#[test]
fn the_page_is_framed_with_search_rows_preview_and_hint() {
    for width in [WIDE, NARROW] {
        let texts = texts(&open_app(), width);
        let is_rule = |t: &String| !t.trim().is_empty() && t.trim().chars().all(|c| c == '─');
        assert!(is_rule(texts.first().expect("a top rule")), "top rule");
        assert!(is_rule(texts.last().expect("a bottom rule")), "bottom rule");
        assert_eq!(
            texts[1], "  Select spinner",
            "the title sits straight under the top rule: {texts:#?}"
        );
        assert_eq!(
            texts[4], EMPTY_NAME_SEARCH,
            "the ❯ search line under the header: {texts:#?}"
        );
        for name in ["helix", "sparkle", "gravity", "heartbeat", "comet"] {
            row_for(&texts, name);
        }
        assert!(
            row_for(&texts, "gravity").starts_with("  → gravity"),
            "the open seats the marker on gravity, the default: {texts:#?}"
        );
        let title = texts
            .iter()
            .position(|t| t.contains("Gravity"))
            .expect("the highlighted style's name captions the preview");
        assert!(
            texts[title + 1].contains(Spinner::Gravity.description()),
            "its description on the row under it: {texts:#?}"
        );
        // The live preview: the highlighted (default gravity) style as a
        // whole status line, built by the status line's own renderer.
        assert!(
            preview(&texts).contains("⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (0s · esc to interrupt)"),
            "the sample status line wears the gravity track: {texts:#?}"
        );
        assert!(
            texts
                .iter()
                .any(|t| t == "  ↑/↓ to navigate · Enter to choose · Esc to cancel"),
            "the key hint leads with navigation: {texts:#?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("(5/9)")),
            "the (n/total) counter says where the window stands: {texts:#?}"
        );
    }
}

#[test]
fn rows_wear_the_pickers_marker_and_indent() {
    // The picker family's shape, /theme's: the selected row is the indent,
    // the accent `→` and the bold name; every other row keeps the marker's
    // width blank, so the names line up under it.
    let mut app = open_app();
    select(&mut app, 5); // heartbeat
    for width in [WIDE, NARROW] {
        let lines = spinner_view_lines(&app, width, TALL);
        let texts: Vec<String> = lines.iter().map(plain).collect();
        assert!(
            row_for(&texts, "heartbeat").starts_with("  → heartbeat"),
            "{texts:#?}"
        );
        for name in ["sparkle", "gravity", "comet", "whirl"] {
            assert!(
                row_for(&texts, name).starts_with(&format!("    {name}")),
                "{name} is indented under the marker: {texts:#?}"
            );
        }
        let row = &lines[row_index(&texts, "heartbeat")];
        let marker = row
            .spans
            .iter()
            .find(|s| s.content == "→ ")
            .expect("the marker span");
        assert_eq!(
            marker.style.fg,
            Some(palette_of(Theme::Mocha).accent),
            "the marker wears the active accent"
        );
        let name = row
            .spans
            .iter()
            .find(|s| s.content == "heartbeat")
            .expect("the name span");
        assert!(name.style.add_modifier.contains(Modifier::BOLD), "{name:?}");
    }
}

#[test]
fn every_row_carries_its_own_live_glyph() {
    // The list is a live catalog: each row shows its style's spinner at the
    // shared frame clock, so the styles compare at a glance. The window
    // shows five, so each style is highlighted to bring its row into view.
    let glyphs: std::collections::BTreeSet<String> =
        Spinner::ALL.map(|spinner| frame(spinner, 0)).into();
    assert_eq!(glyphs.len(), Spinner::ALL.len(), "no two open alike");
    for width in [WIDE, NARROW] {
        let mut app = open_app();
        for (i, spinner) in Spinner::ALL.into_iter().enumerate() {
            select(&mut app, i);
            let texts = texts(&app, width);
            let row = row_for(&texts, spinner.name());
            assert!(
                row.contains(frame(spinner, 0).trim_end()),
                "{spinner:?}: {row:?}"
            );
        }
    }
}

#[test]
fn a_wide_terminal_lays_the_preview_beside_the_list() {
    // codex's side-by-side picker, /theme's: the list on the left, the
    // highlighted style's caption and sample status line on the right,
    // every preview row starting on one column.
    let texts = texts(&open_app(), WIDE);
    let first = row_for(&texts, "helix");
    assert!(
        first.contains("Gravity"),
        "the caption's title sits beside the first row: {texts:#?}"
    );
    let column = col_of(first, "Gravity");
    for (row, piece) in [
        ("sparkle", Spinner::Gravity.description()),
        ("heartbeat", "⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (0s · esc to interrupt)"),
    ] {
        let text = row_for(&texts, row);
        assert!(text.contains(piece), "{piece:?} beside {row}: {texts:#?}");
        assert_eq!(
            col_of(text, piece),
            column,
            "{piece:?} on the preview column: {texts:#?}"
        );
    }
    assert!(
        row_for(&texts, "gravity").ends_with("⣤⣀⣀⣀⣀⣀⣀⣀ ✓"),
        "a gap between the caption and the sample: {texts:#?}"
    );
}

#[test]
fn a_narrow_terminal_stacks_the_preview_under_the_list() {
    let app = open_app();
    assert!(is_beside(&app, WIDE), "a standard terminal");
    assert!(!is_beside(&app, NARROW), "a narrow one stacks");
    // Stacked, the preview hangs under the list after a gap, inset two
    // columns: the caption, a gap, the sample status line.
    let texts = texts(&app, NARROW);
    let caption = texts
        .iter()
        .position(|t| t.trim_start() == "Gravity")
        .unwrap_or_else(|| panic!("the caption: {texts:#?}"));
    assert_eq!(texts[caption], "  Gravity", "{texts:#?}");
    assert_eq!(
        texts[caption + 1],
        format!("  {}", Spinner::Gravity.description()),
        "{texts:#?}"
    );
    assert_eq!(texts[caption - 1], "", "a gap over the caption: {texts:#?}");
    assert_eq!(
        texts[caption - 2],
        "    (5/9)",
        "the list's counter just above the gap: {texts:#?}"
    );
    assert_eq!(texts[caption + 2], "", "a gap over the sample: {texts:#?}");
    assert_eq!(
        texts[caption + 3],
        "  ⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (0s · esc to interrupt)",
        "{texts:#?}"
    );
}

#[test]
fn the_layout_switches_once_and_beside_the_list_the_sample_reads_whole() {
    // One breakpoint: every width from it up lays the preview beside the
    // list, every width under it stacks. At the breakpoint the sample status
    // line still reads whole, so the side-by-side page is one shape wherever
    // it is laid out.
    let app = open_app();
    let switch = (20u16..400)
        .find(|&w| is_beside(&app, w))
        .expect("some width lays the preview beside the list");
    assert!(switch <= WIDE, "a standard terminal gets it: {switch}");
    for width in 20u16..switch {
        assert!(!is_beside(&app, width), "width {width} is under the switch");
    }
    let tall = spinner_view_lines(&app, 400, TALL).len();
    for width in switch..400 {
        assert!(is_beside(&app, width), "width {width} is past the switch");
        assert_eq!(
            spinner_view_lines(&app, width, TALL).len(),
            tall,
            "width {width} changed the side-by-side page's height"
        );
    }
    assert!(
        preview(&texts(&app, switch)).contains("Hatching… (0s · esc to interrupt)"),
        "the sample reads whole at {switch}"
    );
}

#[test]
fn the_preview_column_holds_still_as_the_list_moves_and_filters() {
    // The list column is sized off the whole catalog, so neither ↑/↓ nor a
    // search moves the preview sideways.
    let mut app = open_app();
    let column_of = |app: &App| {
        let texts = texts(app, WIDE);
        let spinner = app.highlighted_spinner().expect("a highlight");
        let description = spinner.description();
        let row = texts
            .iter()
            .find(|t| t.contains(description))
            .unwrap_or_else(|| panic!("the {spinner:?} caption: {texts:#?}"));
        col_of(row, description)
    };
    let home = column_of(&app);
    for i in 0..Spinner::ALL.len() {
        select(&mut app, i);
        assert_eq!(column_of(&app), home, "selection {i} moved the preview");
    }
    for query in ["ri", "slow", "monitor", "a"] {
        let picker = app.spinner_picker.as_mut().expect("open");
        picker.query = query.to_string();
        picker.selected = 0;
        assert_eq!(column_of(&app), home, "query {query:?} moved the preview");
    }
}

#[test]
fn the_glyph_column_holds_still_as_a_search_narrows_the_list() {
    // The name column is sized off the whole catalog too, so the live
    // spinners stay on one column whatever the search leaves listed.
    let mut app = open_app();
    let home = glyph_col(&texts(&app, WIDE), "heartbeat");
    for query in ["heart", "monitor", "steady"] {
        let picker = app.spinner_picker.as_mut().expect("open");
        picker.query = query.to_string();
        picker.selected = 0;
        assert_eq!(
            glyph_col(&texts(&app, WIDE), "heartbeat"),
            home,
            "query {query:?} moved the glyphs"
        );
    }
}

#[test]
fn the_caption_is_a_bold_title_over_a_dim_description() {
    // /theme's caption: the highlighted style's name as a bold title, and
    // under it its description in the frame's dim.
    let mut app = open_app();
    select(&mut app, 3); // sparkle
    for width in [WIDE, NARROW] {
        let lines = spinner_view_lines(&app, width, TALL);
        let at = lines
            .iter()
            .position(|l| l.spans.iter().any(|s| s.content == "Sparkle"))
            .expect("the title row");
        let title = lines[at]
            .spans
            .iter()
            .find(|s| s.content == "Sparkle")
            .expect("the title span");
        assert!(
            title.style.add_modifier.contains(Modifier::BOLD),
            "{title:?}"
        );
        let blurb = lines[at + 1]
            .spans
            .iter()
            .find(|s| s.content.contains(Spinner::Sparkle.description()))
            .unwrap_or_else(|| panic!("the description span: {:?}", lines[at + 1]));
        assert!(
            !blurb.style.add_modifier.contains(Modifier::BOLD),
            "{blurb:?}"
        );
        assert_eq!(
            blurb.style.fg,
            Some(palette_of(Theme::Mocha).dim),
            "the description is the frame's dim"
        );
    }
}

#[test]
fn a_standard_terminal_shows_every_caption_whole() {
    // Beside the list the preview column of an 80-column terminal is the
    // narrowest it gets on a standard terminal; every style's description
    // must still read whole there — the default's above all.
    let mut app = open_app();
    for (i, spinner) in Spinner::ALL.iter().enumerate() {
        select(&mut app, i);
        let texts = texts(&app, WIDE);
        assert!(
            texts.iter().any(|t| t.contains(spinner.description())),
            "{spinner:?}'s caption: {texts:#?}"
        );
        assert!(
            !texts
                .iter()
                .any(|t| t.contains('…') && !t.contains("Hatching…")),
            "nothing on the page is cut: {texts:#?}"
        );
    }
}

#[test]
fn the_preview_walks_the_verbs_like_a_first_turn() {
    // The sample is a first turn's line, so it moves on to the next verb on
    // the clock a real turn does (docs/screen/status-indicator.md) — browse for
    // half a minute and it shows what a long turn would.
    let mut app = open_app();
    app.set_pulse(VERB_ROTATION + Duration::from_millis(120));
    let texts = texts(&app, 80);
    assert!(
        texts.iter().any(|t| t.contains("Percolating… (30s ·")),
        "the preview moved on to the second verb: {texts:?}"
    );
}

#[test]
fn the_preview_opens_on_the_sessions_first_verb() {
    // The sample is a first turn's line, and a session's first turn opens on
    // its random first verb (docs/screen/status-indicator.md *The verb catalog*).
    let mut app = with_session();
    app.seed_status_verbs(9);
    app.open_spinner_picker();
    let live = format!("{}… (0s · esc to interrupt)", STATUS_VERBS[9].working);
    let texts = texts(&app, WIDE);
    assert!(texts.iter().any(|t| t.contains(&live)), "{texts:#?}");
}

#[test]
fn every_verb_reads_whole_in_the_preview_on_a_standard_terminal() {
    // Browsing long enough walks the sample through the whole table, so
    // every word in it is one an 80-column terminal's preview column shows —
    // and shows whole, the clock past its minutes and the `esc to interrupt`
    // hint included (docs/screen/status-indicator.md *The verb catalog*). A word
    // cut here is cut on a narrow terminal's real line as well.
    let mut app = open_app();
    for (i, verb) in STATUS_VERBS.iter().enumerate() {
        let on = VERB_ROTATION * u32::try_from(i).expect("a short table");
        app.set_pulse(on + Duration::from_millis(120));
        let texts = texts(&app, WIDE);
        let live = format!("{}…", verb.working);
        let line = texts
            .iter()
            .find(|t| t.contains(&live))
            .unwrap_or_else(|| panic!("{verb:?} in the preview: {texts:#?}"));
        assert!(
            line.ends_with("esc to interrupt)"),
            "{verb:?} reads whole: {line:?}"
        );
    }
}

#[test]
fn the_rows_and_the_preview_tick_with_the_frame_clock() {
    let mut app = open_app();
    app.set_pulse(Duration::from_millis(3_120)); // 3.12 s after the open
    for width in [WIDE, NARROW] {
        let texts = texts(&app, width);
        for spinner in [
            Spinner::Helix,
            Spinner::Sparkle,
            Spinner::Gravity,
            Spinner::Heartbeat,
            Spinner::Comet,
        ] {
            let (then, now) = (frame(spinner, 0), frame(spinner, 3_120));
            assert_ne!(now, then, "{spinner:?} has moved on by 3.12 s");
            let row = row_for(&texts, spinner.name());
            assert!(
                row.contains(now.trim_end()),
                "{spinner:?} is 3.12 s on: {row:?}"
            );
        }
        let preview = preview(&texts);
        assert!(
            preview.contains("Hatching… (3s ·"),
            "the preview's seconds count from the open: {preview:?}"
        );
        // The preview wears the highlighted (default gravity) style on the
        // same frame its own row does.
        assert!(
            preview.contains(&format!("{}Hatching…", frame(Spinner::Gravity, 3_120))),
            "the preview's ball is on the same frame as its row: {preview:?}"
        );
    }
}

#[test]
fn the_preview_follows_the_selection() {
    let mut app = open_app();
    select(&mut app, 7); // whirl
    for width in [WIDE, NARROW] {
        let texts = texts(&app, width);
        let preview = preview(&texts);
        assert!(
            preview.contains("⠊  Hatching…"),
            "the whirl previews: {preview:?}"
        );
        assert!(
            texts
                .iter()
                .any(|t| t.contains(Spinner::Whirl.description())),
            "…with its description: {texts:?}"
        );
        assert!(
            !texts
                .iter()
                .any(|t| t.contains(Spinner::Gravity.description())),
            "the default's description left with the selection: {texts:?}"
        );
    }
}

#[test]
fn the_page_height_is_stable_across_selections_and_ticks() {
    // Styles differ in width (the tide is eight cells, the sparkle one) but
    // never in height: moving the selection or advancing the clock must not
    // move the frame (the /settings always-emit rule), beside the list or
    // under it.
    let mut app = open_app();
    for width in [WIDE, NARROW] {
        select(&mut app, 0);
        let h0 = spinner_view_lines(&app, width, TALL).len();
        for i in 1..Spinner::ALL.len() {
            select(&mut app, i);
            assert_eq!(
                spinner_view_lines(&app, width, TALL).len(),
                h0,
                "width {width}: selection {i} changed the page height"
            );
        }
        for ms in [40u64, 333, 999, 12_345] {
            app.set_pulse(Duration::from_millis(ms));
            assert_eq!(
                spinner_view_lines(&app, width, TALL).len(),
                h0,
                "width {width}: the clock at {ms} ms changed the page height"
            );
        }
    }
}

#[test]
fn the_active_style_wears_the_check_and_the_open_seats_on_it() {
    let mut app = with_session();
    app.set_spinner(Spinner::Heartbeat);
    app.open_spinner_picker();
    for width in [WIDE, NARROW] {
        let texts = texts(&app, width);
        assert!(
            row_for(&texts, "heartbeat").contains('✓'),
            "heartbeat carries the ✓: {texts:?}"
        );
        assert_eq!(
            texts.iter().filter(|t| t.contains('✓')).count(),
            1,
            "only the active row is marked: {texts:?}"
        );
        assert!(
            row_for(&texts, "heartbeat").starts_with("  → heartbeat"),
            "the highlight seats on the active style: {texts:?}"
        );
    }
}

#[test]
fn an_unmatched_search_collapses_to_placeholder_and_hint() {
    // Nothing matched means there is no list, no caption and no preview —
    // so the page collapses to the placeholder between single gaps instead
    // of a band of empty rows (the /mascot picker's rule, from /model's).
    let mut app = open_app();
    app.spinner_picker.as_mut().expect("open").query = "zzz".to_string();
    let texts = texts(&app, 80);
    let is_rule = |t: &str| !t.is_empty() && t.chars().all(|c| c == '─');
    assert_eq!(texts.len(), 10, "the collapsed page is 10 rows: {texts:?}");
    assert!(is_rule(&texts[0]), "{texts:?}");
    assert_eq!(texts[1], "  Select spinner", "the header stays: {texts:?}");
    assert_eq!(texts[3], "", "{texts:?}");
    assert!(texts[4].contains('❯'), "the search line: {texts:?}");
    assert_eq!(texts[5], "", "{texts:?}");
    assert!(
        texts[6].contains("No matching spinners"),
        "the placeholder: {texts:?}"
    );
    assert_eq!(texts[7], "", "one gap under the placeholder: {texts:?}");
    assert_eq!(texts[8], "  Esc to clear", "the hint: {texts:?}");
    assert!(is_rule(&texts[9]), "{texts:?}");
}

#[test]
fn every_page_hugs_its_frame() {
    // The search line straight under the opening rule, the key hint
    // straight over the closing one, whatever the search shows.
    let mut app = open_app();
    for width in [WIDE, NARROW] {
        for query in ["", "ri", "zzz"] {
            let picker = app.spinner_picker.as_mut().expect("open");
            picker.query = query.to_string();
            picker.selected = 0;
            assert_frame_hugs_content(
                &format!("the picker at {width} searching {query:?}"),
                &spinner_view_lines(&app, width, TALL),
            );
        }
    }
}

#[test]
fn no_page_ever_stacks_two_blank_rows() {
    let mut app = open_app();
    for width in [WIDE, NARROW] {
        for query in ["", "ri", "zzz"] {
            let picker = app.spinner_picker.as_mut().expect("open");
            picker.query = query.to_string();
            picker.selected = 0;
            let texts = texts(&app, width);
            for pair in texts.windows(2) {
                assert!(
                    !(pair[0].is_empty() && pair[1].is_empty()),
                    "width {width} query {query:?} stacked two blank rows: {texts:#?}"
                );
            }
        }
    }
}

#[test]
fn the_page_never_exceeds_the_width() {
    let mut app = open_app();
    for width in [24u16, 40, 60, 73, 74, 80, 120] {
        for i in 0..Spinner::ALL.len() {
            select(&mut app, i);
            for line in spinner_view_lines(&app, width, TALL) {
                assert!(
                    cols(&plain(&line)) <= width as usize,
                    "width {width} selection {i}: {:?} overflows",
                    plain(&line)
                );
            }
        }
    }
}

#[test]
fn height_is_the_line_count_clamped_to_the_terminal() {
    let app = open_app();
    let lines = spinner_view_lines(&app, 80, TALL).len() as u16;
    assert_eq!(spinner_menu_rows(&app, 80, TALL), lines);
    assert_eq!(
        spinner_picker_height(&app, 80, 200),
        Some(lines),
        "an idle app has no strip above the picker"
    );
    assert_eq!(
        spinner_picker_height(&app, 80, 10),
        Some(9),
        "a short terminal gets the page that fits it — the compact one"
    );
}

#[test]
fn the_picker_never_flows_its_page() {
    let app = open_app();
    for width in [WIDE, NARROW] {
        for height in (1..=21).chain([TALL]) {
            assert!(
                crate::ui::view_flow(&app, width, height, 1000).is_none(),
                "{width}x{height}: a rung fits"
            );
        }
    }
}

#[test]
fn a_tick_never_churns_the_page() {
    // The page animates at the 32 ms cadence. A page that flowed would have
    // to sign its selection rather than its rows so a frame never
    // purge-rebuilt the screen (it still does — `FlowSign::Frozen`); the
    // rungs make the question moot, since the page fits at every height and
    // holds its height through a tick.
    let mut app = open_app();
    for height in (1..=21).chain([TALL]) {
        let before = page_at(&app, 80, height).len();
        app.set_pulse(Duration::from_millis(480));
        assert_eq!(page_at(&app, 80, height).len(), before, "{height} rows");
        assert!(
            crate::ui::view_flow(&app, 80, height, 1000).is_none(),
            "{height} rows"
        );
    }
}

// --- the compact page: a short terminal keeps the choices on screen ---

fn is_rule(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c == '─')
}

#[test]
fn a_short_terminal_keeps_the_spinner_choices_on_screen() {
    // The whole page is fifteen rows beside the list and twenty stacked
    // under it; on a terminal shorter than that the preview yields, and the
    // header, the search line, three styles between the overflow slots and
    // the hint stay on screen (bottom-anchoring the whole page kept the
    // preview while the search line and the highlighted style flowed away).
    let app = open_app();
    assert_eq!(page_at(&app, WIDE, TALL).len(), 15, "beside the list");
    assert_eq!(page_at(&app, NARROW, TALL).len(), 20, "stacked");
    for width in [WIDE, NARROW] {
        let texts = page_at(&app, width, 12);
        assert_eq!(texts.len(), 12, "the compact page: {texts:#?}");
        assert!(is_rule(&texts[0]), "{texts:#?}");
        assert_eq!(texts[1], "  Select spinner", "the header: {texts:#?}");
        assert_eq!(texts[4], EMPTY_NAME_SEARCH, "the search line: {texts:#?}");
        assert_eq!(texts[5], "  ↑ 3 more above", "{texts:#?}");
        assert!(texts[6].starts_with("    sparkle"), "{texts:#?}");
        assert!(
            texts[7].starts_with("  → gravity"),
            "the open seats on it: {texts:#?}"
        );
        assert!(texts[8].starts_with("    heartbeat"), "{texts:#?}");
        assert_eq!(texts[9], "  ↓ 3 more below", "{texts:#?}");
        assert!(texts[10].contains("Enter to choose"), "{texts:#?}");
        assert!(is_rule(&texts[11]), "{texts:#?}");
        assert!(
            !texts.iter().any(|t| t.contains("Hatching")),
            "no preview: {texts:#?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Gravity")),
            "no caption: {texts:#?}"
        );
    }
}

#[test]
fn the_compact_spinner_window_rides_the_selection_and_holds_still() {
    // The glyph column is sized off the whole catalog, so it holds still as
    // the three rows in view change.
    let mut app = open_app();
    let col = glyph_col(&page_at(&app, 80, 12), "gravity");
    for (i, spinner) in Spinner::ALL.into_iter().enumerate() {
        select(&mut app, i);
        let texts = page_at(&app, 80, 12);
        assert_eq!(texts.len(), 12, "selection {i} moved the frame");
        // Read from the column on: a frame may open on an unlit cell.
        let row = row_for(&texts, spinner.name()).chars();
        assert!(
            String::from_iter(row.skip(col)).starts_with(frame(spinner, 0).trim_end()),
            "selection {i} moved the glyphs: {texts:#?}"
        );
    }
    select(&mut app, 5); // heartbeat
    let texts = page_at(&app, 80, 12);
    assert_eq!(texts[5], "  ↑ 4 more above", "{texts:#?}");
    assert!(texts[7].starts_with("  → heartbeat"), "{texts:#?}");
    assert_eq!(texts[9], "  ↓ 2 more below", "{texts:#?}");
}

#[test]
fn the_whole_spinner_page_returns_once_it_fits() {
    let app = open_app();
    let has_preview = |texts: &[String]| texts.iter().any(|t| t.contains("Hatching"));
    for width in [WIDE, NARROW] {
        let whole = u16::try_from(page_at(&app, width, TALL).len()).expect("rows");
        assert!(
            has_preview(&page_at(&app, width, whole)),
            "{width}: whole at its own height"
        );
        assert!(
            !has_preview(&page_at(&app, width, whole - 1)),
            "{width}: compact a row short"
        );
    }
}

#[test]
fn the_cursor_sits_on_the_compact_spinner_search_line() {
    // On 12 rows the compact page keeps its header, on 11 it has yielded.
    let app = open_app();
    for (rows, search, page) in [(12, 4, 12), (11, SEARCH_ROW, 9)] {
        let height = spinner_picker_height(&app, 80, rows).expect("open");
        assert_eq!(height, page, "the compact page");
        let area = Rect::new(0, 1, 80, height);
        let (_, y) = crate::ui::cursor_position(area, &app);
        assert_eq!(y, 1 + search, "{rows} rows: on the search line");
        assert!(
            crate::ui::view_flow(&app, 80, rows, 1000).is_none(),
            "nothing flows"
        );
    }
}

// --- what the field and the hint say ---

#[test]
fn the_spinner_search_field_says_what_it_matches_until_it_is_typed_in() {
    let mut app = open_app();
    let field = |app: &App| {
        spinner_view_lines(app, WIDE, TALL)
            .into_iter()
            .find(|line| plain(line).starts_with("  ❯"))
            .expect("the search line")
    };
    assert_suggests_a_name_search(&field(&app));
    assert_caret_on_search_line(&app, &texts(&app, WIDE), WIDE, "");
    app.spinner_picker.as_mut().expect("open").query = "c".to_string();
    assert_eq!(plain(&field(&app)), "  ❯ c");
}

#[test]
fn the_spinner_hint_says_what_the_keys_do_now() {
    assert_choosing_hint(
        |query, width| {
            let mut app = open_app();
            app.spinner_picker.as_mut().expect("open").query = query.to_string();
            let texts = texts(&app, width);
            texts[texts.len() - 2].trim_end().to_string()
        },
        "helix",
    );
}

// --- a terminal shorter than the compact page keeps the search line ---

#[test]
fn a_tiny_terminal_keeps_the_spinner_search_line() {
    let app = open_app();
    for width in [WIDE, NARROW] {
        assert_sheds_to_its_search_line(
            |height| page_at(&app, width, height),
            SPINNER_SEARCH_PLACEHOLDER,
            "→ gravity",
            "Enter to choose",
        );
        for height in 1..=10 {
            assert_caret_on_search_line(&app, &page_at(&app, width, height), width, "");
        }
    }
    let mut app = open_app();
    app.spinner_picker.as_mut().expect("open").query = "zzz".to_string();
    assert_sheds_to_its_search_line(
        |height| page_at(&app, 80, height),
        "zzz",
        "No matching spinners",
        "Esc to clear",
    );
}
