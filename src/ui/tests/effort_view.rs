//! The `/effort` slider page (`docs/slash-commands/effort.md`).

use super::*;
use crate::app::Theme;
use crate::llm::reasoning::LevelDescriptions;
use crate::llm::{ReasoningEffort, ReasoningSupport, ThinkingMode};
use crate::ui::effort_view::{effort_menu_rows, effort_view_lines};
use crate::ui::palette::palette_of;
use crate::ui::theme::{
    EFFORT_KNOB, effort_ahead_color, effort_knob_color, effort_track_color, model_active_color,
    model_meta_color, model_selected_color, status_thinking_color,
};
use crate::ui::wrap::cols;

/// A standard terminal.
const WIDE: u16 = 80;
/// A terminal tall enough for the whole page.
const TALL: u16 = 200;

const OFF: ThinkingMode = ThinkingMode::Off;
const LOW: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Low);
const MEDIUM: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Medium);
const HIGH: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::High);
const XHIGH: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::XHigh);

/// A ladder of `efforts`, with or without the off switch, whose record
/// described nothing and named no default.
fn ladder(efforts: &[ReasoningEffort], can_disable: bool) -> ReasoningSupport {
    ReasoningSupport {
        efforts: efforts.to_vec(),
        can_disable,
        default_effort: None,
        descriptions: Some(LevelDescriptions::NONE),
        can_persist: None,
        persistent_instructions: None,
        ultra_effort: None,
    }
}

/// The common ladder: off, low, medium, high.
fn trio() -> ReasoningSupport {
    ladder(
        &[
            ReasoningEffort::Low,
            ReasoningEffort::Medium,
            ReasoningEffort::High,
        ],
        true,
    )
}

/// The longest ladder there is: off and all seven levels.
fn full() -> ReasoningSupport {
    ladder(ReasoningEffort::LADDER, true)
}

/// A session on `support` running at `mode`, the page open.
fn open(support: ReasoningSupport, mode: ThinkingMode) -> App {
    let mut app = with_session();
    app.set_thinking(Some((support, mode)));
    assert!(app.open_effort_picker());
    app
}

/// [`open`] with the knob moved onto `knob`.
fn open_at(support: ReasoningSupport, mode: ThinkingMode, knob: ThinkingMode) -> App {
    let mut app = open(support, mode);
    slide(&mut app, knob);
    app
}

/// Put the knob on `mode`.
fn slide(app: &mut App, mode: ThinkingMode) {
    app.effort_picker.as_mut().expect("open").mode = mode;
}

/// The page on a terminal `height` rows tall, as trimmed plain rows.
fn page_at(app: &App, width: u16, height: u16) -> Vec<String> {
    effort_view_lines(app, width, height)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

/// The whole page at `width`.
fn texts(app: &App, width: u16) -> Vec<String> {
    page_at(app, width, TALL)
}

/// Whether `text` is the track: the row carrying the knob.
fn is_track(text: &str) -> bool {
    text.contains(EFFORT_KNOB)
}

/// The page's track row index.
fn track_at(texts: &[String]) -> usize {
    texts
        .iter()
        .position(|t| is_track(t))
        .unwrap_or_else(|| panic!("no track: {texts:#?}"))
}

/// The display columns of the track's stops, left to right.
fn stop_cols(track: &str) -> Vec<usize> {
    let mut at = 0;
    let mut found = Vec::new();
    for ch in track.chars() {
        if matches!(ch, '●' | '◉' | '○') {
            found.push(at);
        }
        at += cols(&ch.to_string());
    }
    found
}

/// The words of a row with the display column each starts at — the labels
/// under the track, the `default` tag, the axis words.
fn words(row: &str) -> Vec<(usize, String)> {
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut at = 0;
    let mut open: Option<(usize, String)> = None;
    for ch in row.chars() {
        if ch == ' ' {
            found.extend(open.take());
        } else {
            open.get_or_insert_with(|| (at, String::new())).1.push(ch);
        }
        at += cols(&ch.to_string());
    }
    found.extend(open);
    found
}

/// The labels row's level names (the `✓` left out) with their columns.
fn labels(texts: &[String]) -> Vec<(usize, String)> {
    words(&texts[track_at(texts) + 1])
        .into_iter()
        .filter(|(_, word)| word != "✓")
        .collect()
}

/// The span of `line` whose text is exactly `text`.
fn span_of<'a>(line: &'a Line<'static>, text: &str) -> &'a Span<'static> {
    line.spans
        .iter()
        .find(|span| span.content.as_ref() == text)
        .unwrap_or_else(|| panic!("no {text:?} span in {line:?}"))
}

/// The foreground of the cell at display column `col` of `line`.
fn ink_at(line: &Line<'static>, col: usize) -> Option<Color> {
    let mut at = 0;
    for span in &line.spans {
        let width = cols(&span.content);
        if col < at + width {
            return span.style.fg;
        }
        at += width;
    }
    None
}

// ===== the whole page =====

#[test]
fn closed_builds_nothing() {
    let app = with_session();
    assert!(effort_view_lines(&app, WIDE, TALL).is_empty());
    assert_eq!(effort_picker_height(&app, WIDE, TALL), None);
    assert_eq!(effort_menu_rows(&app, WIDE, TALL), 0);
}

#[test]
fn the_page_reads_header_axis_track_labels_caption_and_hint() {
    // Four stops twenty columns apart: everything up to the knob filled,
    // the rest ahead of it; each level named under its stop — the ends
    // flush with the track's, the others centred — the current one checked,
    // the default tagged; then what the knob's level is for.
    let app = open_at(trio(), LOW, MEDIUM);
    let fill = "━".repeat(19);
    let ahead = "─".repeat(19);
    assert_eq!(
        texts(&app, WIDE),
        [
            "─".repeat(80),
            "  Thinking effort".to_string(),
            "  How much dummy_model_name thinks before it answers".to_string(),
            String::new(),
            format!("  faster{}deeper", " ".repeat(49)),
            format!("  ●{fill}●{fill}◉{ahead}○"),
            format!(
                "  off{}low ✓{}medium{}high",
                " ".repeat(16),
                " ".repeat(14),
                " ".repeat(13)
            ),
            format!("  {}default", " ".repeat(37)),
            String::new(),
            "  Medium · default".to_string(),
            "  A balance of speed and depth for everyday work".to_string(),
            String::new(),
            "  ←/→ to adjust · d for default · Enter to confirm · Esc to cancel".to_string(),
            "─".repeat(80),
        ]
    );
}

#[test]
fn the_title_wears_the_pages_dress_and_the_rest_of_the_chrome_is_dim() {
    let lines = effort_view_lines(&open(trio(), MEDIUM), WIDE, TALL);
    assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
    let dim = Some(model_meta_color());
    let texts: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    for needle in ["How much", "faster", "default", "to adjust"] {
        let row = texts
            .iter()
            .position(|t| t.contains(needle))
            .unwrap_or_else(|| panic!("{needle}: {texts:#?}"));
        let word = lines[row]
            .spans
            .iter()
            .find(|span| span.content.contains(needle))
            .expect("the span");
        assert_eq!(word.style.fg, dim, "{needle} is chrome: {word:?}");
    }
}

#[test]
fn the_subtitle_says_when_a_change_takes_effect_while_a_turn_runs() {
    // A confirmed level rides the next request; the turn already streaming
    // keeps the one it started with (docs/llm/reasoning.md).
    let mut app = with_session();
    app.set_thinking(Some((trio(), MEDIUM)));
    app.begin_stream();
    assert!(app.open_effort_picker());
    let page = texts(&app, WIDE);
    assert_eq!(
        page[2], "  How much dummy_model_name thinks before it answers, from the next message on",
        "{page:#?}"
    );
    // With no session info to name the model, the sentence still reads.
    let mut bare = App::new();
    bare.set_thinking(Some((trio(), MEDIUM)));
    assert!(bare.open_effort_picker());
    assert_eq!(
        texts(&bare, WIDE)[2],
        "  How much the model thinks before it answers"
    );
}

#[test]
fn the_subtitle_says_that_a_level_turns_persistent_mode_off() {
    // No level is in force there, so none wears the `✓`, and what a choice
    // changes is the mode (docs/llm/persistent-mode.md).
    let mut app = with_session();
    let support = ReasoningSupport {
        can_persist: Some(true),
        ..trio()
    };
    app.set_thinking(Some((support, MEDIUM)));
    app.set_persistent(true);
    assert!(app.open_effort_picker());
    let page = texts(&app, WIDE);
    assert_eq!(
        page[2], "  Persistent mode is on — any level turns it off",
        "{page:#?}"
    );
    assert!(page.iter().all(|row| !row.contains('✓')), "{page:#?}");
    assert!(page.iter().all(|row| !row.contains("current")), "{page:#?}");
    app.begin_stream();
    assert_eq!(
        texts(&app, WIDE)[2],
        "  Persistent mode is on — any level turns it off, from the next message on"
    );
}

// ===== the track =====

#[test]
fn the_track_gradient_runs_from_the_accent_to_the_reasoning_purple() {
    assert_eq!(effort_track_color(0, 61), model_selected_color());
    assert_eq!(effort_track_color(60, 61), status_thinking_color());
    assert_eq!(
        effort_track_color(0, 1),
        model_selected_color(),
        "a one-cell track is its near end"
    );
}

#[test]
fn the_track_fills_up_to_the_knob_and_dims_past_it() {
    let lines = effort_view_lines(&open_at(trio(), LOW, MEDIUM), WIDE, TALL);
    let texts: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let track = &lines[track_at(&texts)];
    let stops = stop_cols(&texts[track_at(&texts)]);
    assert_eq!(stops, [2, 22, 42, 62], "twenty columns apart, at the inset");
    // Filled: every cell before the knob wears the track's own colour for
    // its column.
    for col in 2..42 {
        assert_eq!(
            ink_at(track, col),
            Some(effort_track_color(col - 2, 61)),
            "column {col} is filled"
        );
    }
    // The knob: its own glyph, bold, in the brightest ink.
    let knob = span_of(track, EFFORT_KNOB);
    assert_eq!(knob.style.fg, Some(effort_knob_color()));
    assert!(knob.style.add_modifier.contains(Modifier::BOLD));
    // Ahead: dim, whatever the column.
    for col in 43..=62 {
        assert_eq!(
            ink_at(track, col),
            Some(effort_ahead_color()),
            "column {col}"
        );
    }
}

#[test]
fn a_cell_keeps_its_colour_as_the_knob_passes() {
    // The gradient is anchored to the track, not to the fill: sliding right
    // reveals more of one gradient instead of repainting what was shown.
    let ink = |knob| {
        let lines = effort_view_lines(&open_at(full(), MEDIUM, knob), WIDE, TALL);
        let texts: Vec<String> = lines.iter().map(|l| plain(l)).collect();
        let row = texts.iter().position(|t| is_track(t)).expect("a track");
        ink_at(&lines[row], 6)
    };
    assert_eq!(ink(MEDIUM), ink(XHIGH));
    assert_eq!(
        ink(MEDIUM),
        ink(ThinkingMode::Effort(ReasoningEffort::Ultra))
    );
    assert_ne!(ink(MEDIUM), Some(effort_ahead_color()));
}

#[test]
fn the_knob_at_either_end_leaves_nothing_filled_or_nothing_ahead() {
    let row = |knob| {
        let page = texts(&open_at(trio(), LOW, knob), WIDE);
        page[track_at(&page)].clone()
    };
    let lowest = row(OFF);
    assert!(lowest.trim_start().starts_with('◉'), "{lowest}");
    assert!(!lowest.contains('●') && !lowest.contains('━'), "{lowest}");
    let highest = row(HIGH);
    assert!(highest.ends_with('◉'), "{highest}");
    assert!(
        !highest.contains('○') && !highest.contains('─'),
        "{highest}"
    );
}

#[test]
fn every_theme_tells_the_filled_track_from_the_rest() {
    // The fill is the page's one reading: its two ends, the knob and the
    // unfilled track must not share an ink in any theme — the terminal's
    // own sixteen colours included.
    for theme in Theme::ALL {
        crate::ui::with_theme(theme, || {
            let ahead = effort_ahead_color();
            assert_ne!(effort_track_color(0, 61), ahead, "{theme:?}: the near end");
            assert_ne!(effort_track_color(60, 61), ahead, "{theme:?}: the far end");
            assert_ne!(effort_knob_color(), ahead, "{theme:?}: the knob");
            assert_eq!(effort_track_color(0, 61), palette_of(theme).accent);
            assert_eq!(effort_track_color(60, 61), palette_of(theme).purple);
        });
    }
}

// ===== the labels =====

#[test]
fn the_knobs_label_is_lit_and_the_current_level_wears_the_check() {
    let lines = effort_view_lines(&open_at(trio(), LOW, HIGH), WIDE, TALL);
    let texts: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let row = &lines[track_at(&texts) + 1];
    let lit = span_of(row, "high");
    assert!(lit.style.add_modifier.contains(Modifier::BOLD), "{lit:?}");
    assert_eq!(
        lit.style.fg,
        Some(effort_track_color(60, 61)),
        "the track's colour at its stop"
    );
    for quiet in ["off", "low", "medium"] {
        let span = span_of(row, quiet);
        assert_eq!(span.style.fg, Some(model_meta_color()), "{quiet}");
        assert!(!span.style.add_modifier.contains(Modifier::BOLD), "{quiet}");
    }
    let check = row
        .spans
        .iter()
        .find(|span| span.content.contains('✓'))
        .expect("the current level's check");
    assert_eq!(check.style.fg, Some(model_active_color()));
    let low = words(&texts[track_at(&texts) + 1])
        .into_iter()
        .position(|(_, word)| word == "low")
        .expect("low");
    assert_eq!(
        words(&texts[track_at(&texts) + 1])[low + 1].1,
        "✓",
        "the check follows the current level's name"
    );
}

#[test]
fn every_level_is_named_under_its_own_stop() {
    for support in [trio(), full(), ladder(&[ReasoningEffort::Max], false)] {
        let modes = support.modes();
        let page = texts(&open(support, modes[0]), WIDE);
        let stops = stop_cols(&page[track_at(&page)]);
        let named = labels(&page);
        assert_eq!(stops.len(), modes.len());
        assert_eq!(
            named.iter().map(|(_, w)| w.as_str()).collect::<Vec<_>>(),
            modes.iter().map(|m| m.label()).collect::<Vec<_>>(),
            "every level, in order: {page:#?}"
        );
        let last = stops.len() - 1;
        for (i, (start, word)) in named.iter().enumerate() {
            let end = start + cols(word) - 1;
            if i == 0 {
                assert_eq!(*start, stops[0], "{word}: flush with the left end");
            } else if i == last {
                assert_eq!(end, stops[last], "{word}: flush with the right end");
            } else {
                let middle = (start + end) / 2;
                assert!(
                    middle.abs_diff(stops[i]) <= 1,
                    "{word} at {start}..={end} is centred on {}",
                    stops[i]
                );
            }
        }
    }
}

#[test]
fn the_longest_ladder_fits_a_standard_terminal_with_every_label() {
    // Off and seven levels in eighty columns, `minimal` and `ultra` among
    // them, the current one checked — with room between every two names.
    for mode in full().modes() {
        let page = texts(&open(full(), mode), WIDE);
        assert!(
            page.iter().all(|row| cols(row) <= usize::from(WIDE)),
            "{page:#?}"
        );
        let row = &page[track_at(&page) + 1];
        let named = words(row);
        assert_eq!(named.iter().filter(|(_, w)| w != "✓").count(), 8, "{row}");
        for pair in named.windows(2) {
            let (start, word) = &pair[0];
            assert!(
                pair[1].0 > start + cols(word),
                "{word} and {} have a gap between them: {row}",
                pair[1].1
            );
        }
    }
}

#[test]
fn a_narrow_terminal_leaves_out_the_labels_that_would_collide() {
    // Who stays is fixed: the knob's, then the ends, the default, the
    // current, then the rest. The knob's own is never the one to go.
    let width = 40;
    for knob in full().modes() {
        let page = texts(&open_at(full(), MEDIUM, knob), width);
        assert!(
            page.iter().all(|row| cols(row) <= usize::from(width)),
            "{page:#?}"
        );
        let row = &page[track_at(&page) + 1];
        let named = words(row);
        let names: Vec<&str> = named.iter().map(|(_, w)| w.as_str()).collect();
        assert!(names.contains(&knob.label()), "{knob:?}: {row}");
        assert!(names.len() < 9, "some gave way: {row}");
        for pair in named.windows(2) {
            let (start, word) = &pair[0];
            assert!(
                pair[1].0 > start + cols(word),
                "{word} touches {}: {row}",
                pair[1].1
            );
        }
        // A level named is still named under its own stop.
        let stops = stop_cols(&page[track_at(&page)]);
        assert_eq!(stops.len(), 8, "the track keeps every stop: {page:#?}");
    }
}

#[test]
fn the_default_tag_sits_under_the_default_stop() {
    // The ladder's default with no word from the provider is `medium`…
    let page = texts(&open(trio(), LOW), WIDE);
    let stops = stop_cols(&page[track_at(&page)]);
    let (start, word) = words(&page[track_at(&page) + 2]).remove(0);
    assert_eq!(word, "default");
    let middle = start + cols(&word) / 2;
    assert!(middle.abs_diff(stops[2]) <= 1, "under medium: {page:#?}");
    // …and the provider's own where its record names one, here the last
    // stop, so the tag ends flush with the track.
    let named = ReasoningSupport {
        default_effort: Some(ThinkingMode::Effort(ReasoningEffort::High)),
        ..trio()
    };
    let page = texts(&open(named, LOW), WIDE);
    let stops = stop_cols(&page[track_at(&page)]);
    let (start, word) = words(&page[track_at(&page) + 2]).remove(0);
    assert_eq!(start + cols(&word) - 1, stops[3], "{page:#?}");
    // …and `off` for a model whose provider says it does not think unless
    // asked: the first stop, so the tag starts flush with the track, and
    // the caption says so when the knob is on it.
    let quiet = ReasoningSupport {
        default_effort: Some(ThinkingMode::Off),
        ..trio()
    };
    let page = texts(&open(quiet, ThinkingMode::Off), WIDE);
    let stops = stop_cols(&page[track_at(&page)]);
    let (start, word) = words(&page[track_at(&page) + 2]).remove(0);
    assert_eq!((start, word.as_str()), (stops[0], "default"), "{page:#?}");
    assert!(
        page.iter()
            .any(|row| row.trim() == "Off · current · default"),
        "{page:#?}"
    );
}

// ===== the caption =====

#[test]
fn the_caption_names_the_level_and_says_current_and_default() {
    let caption = |mode, knob| {
        let page = texts(&open_at(full(), mode, knob), WIDE);
        page[track_at(&page) + 4].clone()
    };
    assert_eq!(caption(MEDIUM, MEDIUM), "  Medium · current · default");
    assert_eq!(caption(LOW, MEDIUM), "  Medium · default");
    assert_eq!(caption(LOW, LOW), "  Low · current");
    assert_eq!(caption(LOW, HIGH), "  High");
    // A level's wire label is not always a word.
    assert_eq!(caption(LOW, XHIGH), "  Extra high");
    assert_eq!(caption(LOW, OFF), "  Off");
    let lines = effort_view_lines(&open_at(full(), MEDIUM, MEDIUM), WIDE, TALL);
    let texts: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let row = &lines[track_at(&texts) + 4];
    let name = span_of(row, "Medium");
    assert!(name.style.add_modifier.contains(Modifier::BOLD));
    assert!(
        row.spans
            .iter()
            .filter(|span| span.content.contains("current") || span.content.contains("default"))
            .all(|span| span.style.fg == Some(model_meta_color())),
        "the tags are chrome: {row:?}"
    );
}

#[test]
fn the_description_is_the_providers_own_words_where_its_record_gave_them() {
    let described = ReasoningSupport {
        descriptions: Some(LevelDescriptions::new([
            (
                HIGH,
                "Greater reasoning depth for complex problems".to_string(),
            ),
            (OFF, "No reasoning".to_string()),
        ])),
        ..trio()
    };
    let described_by = |knob| {
        let page = texts(&open_at(described.clone(), MEDIUM, knob), WIDE);
        page[track_at(&page) + 5].clone()
    };
    assert_eq!(
        described_by(HIGH),
        "  Greater reasoning depth for complex problems"
    );
    assert_eq!(described_by(OFF), "  No reasoning");
    // A level the record left undescribed reads the built-in line.
    assert_eq!(described_by(LOW), format!("  {}", LOW.description()));
}

#[test]
fn the_page_is_one_height_wherever_the_knob_is() {
    // A description that wraps on a narrow terminal must not make the page
    // jump as the knob crosses it: the block is as tall as the tallest
    // level's at this width, every position of the knob.
    let described = ReasoningSupport {
        descriptions: Some(LevelDescriptions::new([(
            HIGH,
            "Greater reasoning depth for complex problems, the kind worth \
             waiting a good deal longer for an answer to"
                .to_string(),
        )])),
        ..trio()
    };
    for width in [WIDE, 60, 44, 30] {
        let heights: Vec<usize> = described
            .modes()
            .into_iter()
            .map(|knob| texts(&open_at(described.clone(), MEDIUM, knob), width).len())
            .collect();
        assert!(
            heights.windows(2).all(|pair| pair[0] == pair[1]),
            "{width} columns: {heights:?}"
        );
    }
    // And the long one is read whole where the rows allow it.
    let page = texts(&open_at(described, MEDIUM, HIGH), 60);
    let whole = page.join(" ");
    assert!(whole.contains("waiting a good deal longer"), "{page:#?}");
}

#[test]
fn a_description_longer_than_its_rows_is_cut_with_a_mark() {
    let long = "word ".repeat(40);
    let described = ReasoningSupport {
        descriptions: Some(LevelDescriptions::new([(HIGH, long)])),
        ..trio()
    };
    let page = texts(&open_at(described, MEDIUM, HIGH), 30);
    let caption = page
        .iter()
        .position(|row| row.trim_start().starts_with("High"))
        .expect("the caption");
    let block: Vec<&String> = page[caption + 1..]
        .iter()
        .take_while(|row| !row.is_empty())
        .collect();
    assert_eq!(block.len(), 3, "three rows at most: {page:#?}");
    assert!(block[2].ends_with('…'), "{page:#?}");
}

// ===== short ladders =====

#[test]
fn an_on_off_reasoner_is_a_two_stop_toggle() {
    let support = ladder(&[], true);
    let page = texts(&open(support, ThinkingMode::On), WIDE);
    let track = &page[track_at(&page)];
    assert_eq!(*track, format!("  ●{}◉", "━".repeat(19)), "{page:#?}");
    assert_eq!(
        page[track_at(&page) + 1],
        format!("  off{}on ✓", " ".repeat(16))
    );
    assert!(
        page.iter().any(|row| row == "  On · current · default"),
        "{page:#?}"
    );
    assert!(
        page.iter()
            .any(|row| row.contains(ThinkingMode::On.description())),
        "{page:#?}"
    );
}

#[test]
fn the_hint_names_d_for_the_default_where_it_fits_and_never_cuts_esc() {
    // `d` takes the knob to the default (docs/slash-commands/effort.md). On a
    // terminal too narrow for the whole hint that clause goes first, so the
    // three the page cannot be used without — adjust, confirm, cancel — stay
    // whole rather than losing their end to a `…`.
    let app = open(trio(), MEDIUM);
    let hint_row = |width: u16| {
        page_at(&app, width, TALL)
            .into_iter()
            .find(|row| row.contains("to adjust"))
            .unwrap_or_else(|| panic!("{width}: no hint"))
    };
    let whole = "  ←/→ to adjust · d for default · Enter to confirm · Esc to cancel";
    let short = "  ←/→ to adjust · Enter to confirm · Esc to cancel";
    for width in [80, 67, 66] {
        assert_eq!(hint_row(width), whole, "{width}");
    }
    for width in [65, 56, 50] {
        assert_eq!(hint_row(width), short, "{width}");
    }
    // Under that the short one is cut like any row.
    assert!(hint_row(40).ends_with('…'), "{}", hint_row(40));
}

#[test]
fn a_model_with_one_level_shows_its_stop_and_says_there_is_nothing_to_adjust() {
    // A mandatory reasoner that takes one effort: the knob, its name, what
    // it is for — and a hint that does not offer keys that move nothing.
    let page = texts(
        &open(
            ladder(&[ReasoningEffort::Max], false),
            ThinkingMode::Effort(ReasoningEffort::Max),
        ),
        WIDE,
    );
    assert_eq!(page[track_at(&page)], "  ◉", "{page:#?}");
    assert_eq!(page[track_at(&page) + 1], "  max ✓", "{page:#?}");
    assert!(
        !page.iter().any(|row| row.contains("faster")),
        "no axis: {page:#?}"
    );
    assert!(
        page.iter()
            .any(|row| row == "  The only level this model offers · Esc to close"),
        "{page:#?}"
    );
    assert!(
        !page.iter().any(|row| row.contains("to adjust")),
        "{page:#?}"
    );
}

// ===== a short terminal =====

#[test]
fn every_page_of_the_ladder_fits_keeps_the_track_and_hugs_its_rules() {
    for support in [trio(), full(), ladder(&[], true)] {
        let app = open(support, ThinkingMode::Off);
        for width in [WIDE, 50, 30] {
            let whole = effort_view_lines(&app, width, TALL).len();
            let mut last = 0;
            for height in 1..=u16::try_from(whole).unwrap() + 2 {
                let lines = effort_view_lines(&app, width, height);
                let page = page_at(&app, width, height);
                assert!(
                    page.len() <= usize::from(height),
                    "{width}x{height}: {} rows: {page:#?}",
                    page.len()
                );
                assert!(
                    page.iter().any(|row| is_track(row)),
                    "{width}x{height}: the track is on every page: {page:#?}"
                );
                assert!(page.len() >= last, "a taller terminal never shows less");
                last = page.len();
                if page[0].starts_with('─') {
                    assert_frame_hugs_content(&format!("/effort {width}x{height}"), &lines);
                }
                // Where no description wraps, no two blank rows stack. (A
                // narrower terminal pads the description block to its
                // tallest level's height, which is a blank row of its own.)
                if width == WIDE {
                    assert!(
                        page.windows(2)
                            .all(|pair| !(pair[0].is_empty() && pair[1].is_empty())),
                        "{width}x{height}: no two blank rows stack: {page:#?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_short_terminal_sheds_the_adornments_then_the_frame() {
    let app = open_at(trio(), LOW, MEDIUM);
    let fill = "━".repeat(19);
    let ahead = "─".repeat(19);
    let track = format!("  ●{fill}●{fill}◉{ahead}○");
    let names = format!(
        "  off{}low ✓{}medium{}high",
        " ".repeat(16),
        " ".repeat(14),
        " ".repeat(13)
    );
    let hint = "  ←/→ to adjust · d for default · Enter to confirm · Esc to cancel".to_string();
    let rule = "─".repeat(80);
    // One row short of the whole page: the axis, the tag row and the
    // subtitle go, and the description keeps one row.
    assert_eq!(
        page_at(&app, WIDE, 13),
        [
            rule.clone(),
            "  Thinking effort".to_string(),
            String::new(),
            track.clone(),
            names.clone(),
            String::new(),
            "  Medium · default".to_string(),
            "  A balance of speed and depth for everyday work".to_string(),
            String::new(),
            hint.clone(),
            rule.clone(),
        ]
    );
    // Then the title: the slider, one caption row, the hint.
    let caption = "  Medium · A balance of speed and depth for everyday work".to_string();
    assert_eq!(
        page_at(&app, WIDE, 10),
        [
            rule.clone(),
            track.clone(),
            names.clone(),
            caption.clone(),
            hint.clone(),
            rule.clone()
        ]
    );
    // Then the rules, the labels, the hint, the caption — the track last.
    assert_eq!(
        page_at(&app, WIDE, 5),
        [track.clone(), names, caption.clone(), hint.clone()]
    );
    assert_eq!(
        page_at(&app, WIDE, 3),
        [track.clone(), caption.clone(), hint]
    );
    assert_eq!(page_at(&app, WIDE, 2), [track.clone(), caption]);
    assert_eq!(page_at(&app, WIDE, 1), [track]);
}

// ===== in the live region =====

#[test]
fn the_page_replaces_the_composer_and_keeps_the_running_turn_above_it() {
    // Idle: the page's own rows are the whole region.
    let app = open(trio(), MEDIUM);
    let rows = effort_menu_rows(&app, WIDE, 24);
    assert_eq!(usize::from(rows), texts(&app, WIDE).len());
    assert_eq!(effort_picker_height(&app, WIDE, 24), Some(rows));
    let mut buf = buffer(WIDE, rows);
    render_live(buf.area, &mut buf, &app);
    assert!(row(&buf, 0, WIDE).starts_with('─'), "opens on its rule");
    assert!(
        row(&buf, rows - 1, WIDE).starts_with('─'),
        "closes on its rule"
    );
    assert!(
        (0..rows).any(|y| row(&buf, y, WIDE).contains("Thinking effort")),
        "the page painted"
    );
    assert!(
        !(0..rows).any(|y| row(&buf, y, WIDE).contains('❯')),
        "the composer is gone while the page is open"
    );

    // Mid-turn: the strip keeps its rows above the page.
    let mut app = with_session();
    app.set_thinking(Some((trio(), MEDIUM)));
    app.begin_stream();
    app.set_status_times(Duration::from_secs(3), None);
    assert!(app.open_effort_picker());
    let page = effort_menu_rows(&app, WIDE, 40);
    let height = effort_picker_height(&app, WIDE, 40).expect("open");
    assert!(height > page, "the strip's rows are reserved too");
    let mut buf = buffer(WIDE, height);
    render_live(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, WIDE)).collect();
    let status = painted
        .iter()
        .position(|r| r.contains("esc to interrupt"))
        .unwrap_or_else(|| panic!("the status line stays: {painted:#?}"));
    let rule = painted
        .iter()
        .position(|r| r.starts_with('─'))
        .expect("the page's top rule");
    assert!(status < rule, "above the page: {painted:#?}");
}

#[test]
fn the_cursor_hides_and_seats_on_the_knob() {
    // No text entry anywhere on the page: no hardware cursor at all, while
    // its seat tracks the knob, so a terminal that ignores the hide — and
    // the cursor's return when the page closes — starts somewhere sensible.
    let mut app = open(trio(), MEDIUM);
    assert!(!cursor_visible(&app), "a slider has nothing to type into");
    let rows = effort_menu_rows(&app, WIDE, 24);
    let area = Rect::new(0, 0, WIDE, rows);
    let page = texts(&app, WIDE);
    let track = u16::try_from(track_at(&page)).unwrap();
    assert_eq!(cursor_position(area, &app), (42, track), "on medium's stop");
    slide(&mut app, HIGH);
    assert_eq!(
        cursor_position(area, &app),
        (62, track),
        "it follows the knob"
    );
    slide(&mut app, OFF);
    assert_eq!(cursor_position(area, &app), (2, track));
}

#[test]
fn the_page_never_flows() {
    // Every rung of its ladder fits the terminal it was built for, so there
    // is never a row to hand to scrollback (docs/architecture/view-flow.md).
    let app = open(full(), MEDIUM);
    for height in 1..=30 {
        assert!(
            crate::ui::view_flow(&app, WIDE, height, 1000).is_none(),
            "{height} rows"
        );
    }
}

#[test]
fn the_region_height_is_clamped_to_the_terminal() {
    let app = open(trio(), MEDIUM);
    for height in 1..=20 {
        let reserved = effort_picker_height(&app, WIDE, height).expect("open");
        assert!(reserved <= height, "{height}: reserved {reserved}");
        let mut buf = buffer(WIDE, reserved);
        render_live(buf.area, &mut buf, &app);
        assert!(
            (0..reserved).any(|y| row(&buf, y, WIDE).contains(EFFORT_KNOB)),
            "{height}: the knob is painted"
        );
    }
}
