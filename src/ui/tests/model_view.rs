//! The inline `/model` picker (`docs/llm/llm.md`).

use super::*;
use crate::ui::theme::{
    MODEL_ERROR_MAX_ROWS, MODEL_MENU_MAX_ROWS, error_color, model_selected_color,
};

/// The page row the `❯` search line sits on on the whole page at a width
/// that holds the subtitle on one row: top rule (0), title (1), subtitle
/// (2), gap (3), search (4).
const MODEL_SEARCH_ROW: u16 = 4;

/// The page row the first model (or the placeholder) sits on: the search
/// line, a gap, then the list.
const MODEL_FIRST_ROW: u16 = MODEL_SEARCH_ROW + 2;

/// The wall clock the age tests read the page at (Unix seconds).
const NOW: i64 = 1_763_100_000;

/// A provider's list on the open page.
fn provider_list(
    name: &str,
    listed_at: Option<i64>,
    fetching: bool,
    error: Option<&str>,
) -> ProviderList {
    ProviderList {
        id: name.to_lowercase().replace(' ', "_"),
        name: name.into(),
        source: String::new(),
        listed_at,
        fetching,
        error: error.map(str::to_string),
    }
}

/// A provider whose fetch failed with nothing of it ever listed.
fn unavailable(name: &str, message: &str) -> ProviderList {
    provider_list(name, None, false, Some(message))
}

/// The page's counter row, as text.
fn counter_row(picker: &ModelPicker, width: u16) -> String {
    use crate::ui::model_view::model_view_lines;
    model_view_lines(picker, width, TALL)
        .iter()
        .map(plain)
        .find(|l| l.trim_start().starts_with('('))
        .expect("the counter row")
        .trim_end()
        .to_string()
}

/// Twelve models from one stub provider.
fn twelve_stub_models() -> Vec<ModelEntry> {
    (0..12)
        .map(|i| {
            model_entry(
                &format!("stub/model-{i:02}"),
                "stub",
                &format!("Stub: Model {i}"),
            )
        })
        .collect()
}

#[test]
fn the_whole_page_is_titled_and_lists_seven_models_under_the_search_prompt() {
    // A title over a dim line saying what a pick changes,
    // a gap, the search line, a gap, seven rows whose `→` sits under the
    // `❯`, then the counter (and the load status beside it) and the
    // highlighted model's name hanging under the ids.
    use crate::ui::model_view::model_view_lines;
    let mut picker = model_picker(twelve_stub_models(), 0, "stub/model-00");
    picker.lists.push(provider_list("Other", None, true, None));
    let texts: Vec<String> = model_view_lines(&picker, 90, 200)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let rule = "─".repeat(90);
    assert_eq!(
        texts,
        [
            rule.as_str(),
            "  Select model",
            "  Applies to this session and new ones in this directory",
            "",
            "  ❯ Search by model or provider",
            "",
            "  → stub/model-00    [stub] ✓",
            "    stub/model-01    [stub]",
            "    stub/model-02    [stub]",
            "    stub/model-03    [stub]",
            "    stub/model-04    [stub]",
            "    stub/model-05    [stub]",
            "    stub/model-06    [stub]",
            "    (1/12) · loading more…",
            "",
            "    Stub: Model 0",
            "",
            "  ↑/↓ to navigate · Enter to select · Esc to close",
            rule.as_str(),
        ]
    );
    assert_eq!(MODEL_MENU_MAX_ROWS, 7);
}

#[test]
fn a_placeholder_page_keeps_the_header_over_its_search_line() {
    use crate::ui::model_view::model_view_lines;
    let loading = ModelPicker {
        active_id: "x".into(),
        ..ModelPicker::default()
    };
    let texts: Vec<String> = model_view_lines(&loading, 90, 200)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let rule = "─".repeat(90);
    assert_eq!(
        texts,
        [
            rule.as_str(),
            "  Select model",
            "  Applies to this session and new ones in this directory",
            "",
            "  ❯ Search by model or provider",
            "",
            "  Loading models…",
            "",
            "  Esc to close",
            rule.as_str(),
        ]
    );
}

#[test]
fn model_picker_frames_with_rules_under_its_title() {
    let picker = model_picker(three_models(), 0, "anthropic/claude-3-haiku");
    let mut buf = buffer(60, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    // Top rule, the title straight under it — no padding row — then the
    // subtitle, a gap and the search line.
    assert!(row(&buf, 0, 60).starts_with('─'), "top rule");
    assert_eq!(row(&buf, 1, 60).trim_end(), "  Select model", "the title");
    assert!(
        row(&buf, MODEL_SEARCH_ROW, 60).contains('❯'),
        "the search line under the header"
    );
}

#[test]
fn the_picker_frame_hugs_its_content_in_every_state() {
    // The title and key guide hug the frame in every state.
    use crate::ui::model_view::model_view_lines;
    let ready = model_picker(three_models(), 0, "x");
    let mut no_match = model_picker(three_models(), 0, "x");
    no_match.query = "zzzz".into();
    let mut partial = model_picker(three_models(), 0, "x");
    partial
        .lists
        .push(unavailable("Agent Zero API", "HTTP 401"));
    let loading = ModelPicker {
        active_id: "x".into(),
        ..ModelPicker::default()
    };
    let error = ModelPicker {
        status: ModelLoad::Error("401 bad key".into()),
        active_id: "x".into(),
        ..ModelPicker::default()
    };
    let needs_login = ModelPicker {
        status: ModelLoad::NeedsLogin,
        active_id: "x".into(),
        ..ModelPicker::default()
    };
    for (what, picker) in [
        ("a ready list", &ready),
        ("a search matching nothing", &no_match),
        ("a list with a failed provider", &partial),
        ("the loading placeholder", &loading),
        ("the error placeholder", &error),
        ("the login hint", &needs_login),
    ] {
        assert_frame_hugs_content(what, &model_view_lines(picker, 60, u16::MAX));
    }
}

#[test]
fn model_picker_shows_the_search_prompt_and_query() {
    let mut picker = model_picker(three_models(), 0, "x");
    picker.query = "haiku".into();
    let mut buf = buffer(60, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    let search = row(&buf, MODEL_SEARCH_ROW, 60);
    assert!(search.contains("❯ haiku"), "{search:?}");
    // The `❯` prompt is cyan.
    assert_eq!(buf[(2, MODEL_SEARCH_ROW)].fg, model_selected_color());
}

#[test]
fn model_picker_counter_and_name_reflect_the_selection() {
    let picker = model_picker(three_models(), 2, "x");
    // Size the buffer to the picker's natural height (12 chrome + 3 list),
    // like the boundary does — otherwise the Min(0) list would expand and
    // push the counter/name rows down.
    let mut buf = buffer(60, 15);
    render_model_picker(buf.area, &mut buf, &picker);
    // Counter row = the list start (6) + the three rows → 9, hanging under
    // the ids.
    let counter = row(&buf, MODEL_FIRST_ROW + 3, 60);
    assert!(counter.starts_with("    (3/3)"), "{counter:?}");
    // Model-name row = counter(9) + gap(10) + 1 = 11, under the ids too.
    let name = row(&buf, MODEL_FIRST_ROW + 5, 60);
    assert!(name.starts_with("    MoonshotAI: Kimi K2.6"), "{name:?}");
    assert!(row(&buf, 13, 60).contains("Enter to select"));
    assert!(row(&buf, 14, 60).starts_with('─'), "bottom rule");
}

#[test]
fn model_list_keeps_the_selection_centered_not_pinned_to_an_edge() {
    // A long list (30 models) with a deep-interior selection (15) that has
    // plenty of room on both sides — the case the old bottom-anchored window
    // got wrong (it pinned the highlight to the last visible row).
    let models: Vec<ModelEntry> = (0..30)
        .map(|i| {
            model_entry(
                &format!("openrouter/model-{i:02}"),
                "openrouter",
                &format!("Model {i}"),
            )
        })
        .collect();
    let picker = model_picker(models, 15, "x");
    let mut buf = buffer(60, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    // The list spans the window's rows from the list start (6).
    let list: Vec<String> = (MODEL_FIRST_ROW..MODEL_FIRST_ROW + MODEL_MENU_MAX_ROWS)
        .map(|y| row(&buf, y, 60))
        .collect();
    // The highlight lands on the middle row of the window (max/2), carrying
    // the `→` marker — centered, not jammed against the bottom edge.
    let middle = &list[MODEL_MENU_MAX_ROWS as usize / 2];
    assert!(
        middle.contains("model-15") && middle.contains('→'),
        "selection sits centered: {middle:?}"
    );
    let joined = list.join("\n");
    // Models both above *and* below the selection are on screen — the broad
    // view the fix restores.
    assert!(joined.contains("model-12"), "rows above show: {joined:?}");
    assert!(
        joined.contains("model-18"),
        "rows below show (the old window hid these): {joined:?}"
    );
}

#[test]
fn model_picker_shows_a_loading_placeholder() {
    let picker = ModelPicker {
        active_id: "x".into(),
        ..ModelPicker::default()
    };
    assert_eq!(picker.status, ModelLoad::Loading);
    let mut buf = buffer(60, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    let list = row(&buf, MODEL_FIRST_ROW, 60);
    assert!(list.contains("Loading models…"), "{list:?}");
}

#[test]
fn a_short_loading_page_keeps_the_placeholder_and_close_key() {
    let picker = ModelPicker::default();
    let mut buf = buffer(60, 5);
    render_model_picker(buf.area, &mut buf, &picker);
    assert!(row(&buf, 0, 60).starts_with('─'), "top rule");
    assert!(row(&buf, 2, 60).contains("Loading models…"), "list row");
    assert!(row(&buf, 3, 60).contains("Esc to close"), "key guide");
    assert!(row(&buf, 4, 60).starts_with('─'), "bottom rule");
}

#[test]
fn model_picker_shows_an_error_placeholder_in_red() {
    let picker = ModelPicker {
        status: ModelLoad::Error("401 bad key".into()),
        active_id: "x".into(),
        ..ModelPicker::default()
    };
    let mut buf = buffer(60, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    let list = row(&buf, MODEL_FIRST_ROW, 60);
    assert!(list.contains("Error: 401 bad key"), "{list:?}");
    assert_eq!(buf[(2, MODEL_FIRST_ROW)].fg, error_color());
}

#[test]
fn model_picker_shows_no_match_when_the_query_filters_everything() {
    let mut picker = model_picker(three_models(), 0, "x");
    picker.query = "zzzz".into();
    let mut buf = buffer(60, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    assert!(row(&buf, MODEL_FIRST_ROW, 60).contains("No matching models"));
}

#[test]
fn model_picker_waits_for_every_provider_before_showing_no_match() {
    // A partial multi-provider list cannot prove a query has no match — the
    // provider still fetching may hold the very model being searched for. The
    // placeholder stays `Loading models…` until the count settles at zero.
    let mut picker = model_picker(three_models(), 0, "x");
    picker.query = "chatgpt".into();
    picker
        .lists
        .push(provider_list("ChatGPT Codex", None, true, None));
    let mut buf = buffer(60, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    let loading = row(&buf, MODEL_FIRST_ROW, 60);
    assert!(loading.contains("Loading models…"), "{loading:?}");
    assert!(!loading.contains("No matching models"), "{loading:?}");

    // Every provider has answered: the query genuinely matches nothing now.
    picker.lists[0].fetching = false;
    let mut buf = buffer(60, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    let settled = row(&buf, MODEL_FIRST_ROW, 60);
    assert!(settled.contains("No matching models"), "{settled:?}");
}

#[test]
fn cursor_sits_at_the_end_of_the_model_search_query() {
    let mut app = App::new();
    app.open_model_picker("x");
    app.set_models(three_models());
    app.model_picker.as_mut().unwrap().query = "hai".into();
    let area = Rect::new(0, 0, 60, model_picker_height(&app, 60, 40).unwrap());
    let (x, y) = cursor_position(area, &app);
    // indent(2) + prompt("❯ " = 2) + "hai"(3) = 7, on the row under the
    // header.
    assert_eq!((x, y), (7, MODEL_SEARCH_ROW));
}

/// Rejoin built rows word-by-word so a wrapped needle matches across rows.
fn joined(lines: &[Line<'_>]) -> String {
    lines
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn provider_errors_wrap_instead_of_clipping() {
    // The error text is the only diagnostic the user gets — at a narrow
    // width it wraps whole instead of losing its tail to a silent clip.
    use crate::ui::model_view::model_view_lines;
    let mut picker = model_picker(vec![], 0, "x");
    picker.status = ModelLoad::Error("legacy".into());
    picker.lists.push(unavailable(
        "openrouter",
        "HTTP 429 too many requests — retry after sixty seconds",
    ));
    let lines = model_view_lines(&picker, 40, TALL);
    for line in &lines {
        assert!(
            crate::ui::wrap::cols(plain(line).trim_end()) <= 40,
            "no row leaks past the width: {:?}",
            plain(line)
        );
    }
    assert!(
        joined(&lines).contains("retry after sixty seconds"),
        "the error's tail survives: {lines:#?}"
    );
}

#[test]
fn the_needs_login_hint_wraps_keeping_its_actionable_tail() {
    // "No provider set up yet — run /login to add one": the tail IS the fix;
    // a 30-column terminal keeps it by wrapping.
    use crate::ui::model_view::model_view_lines;
    let mut picker = model_picker(vec![], 0, "x");
    picker.status = ModelLoad::NeedsLogin;
    let lines = model_view_lines(&picker, 30, TALL);
    assert!(
        joined(&lines).contains("run /login to add one"),
        "{lines:#?}"
    );
}

#[test]
fn the_needs_login_hint_does_not_presume_an_api_key() {
    // `/login` has three ways in — a subscription, a key, a local server —
    // and a hint naming only a key sends someone with a local model looking
    // for a key they will never have (docs/providers/local-models.md).
    use crate::ui::model_view::model_view_lines;
    let mut picker = model_picker(vec![], 0, "x");
    picker.status = ModelLoad::NeedsLogin;
    let text = joined(&model_view_lines(&picker, 80, TALL));
    assert!(text.contains("No provider set up yet"), "{text}");
    assert!(!text.contains("API key"), "{text}");
}

#[test]
fn a_cut_model_id_keeps_its_suffix_and_provider() {
    // One row per entry is the window's shape, so a long id can't wrap — but
    // the cut must be visible before the user picks between two clipped twins.
    let models = vec![model_entry(
        "anthropic/claude-3.5-sonnet-20241022-preview-long",
        "openrouter",
        "Sonnet",
    )];
    let picker = model_picker(models, 0, "x");
    let mut buf = buffer(40, 14);
    render_model_picker(buf.area, &mut buf, &picker);
    let first = (0..buf.area.height)
        .map(|y| row(&buf, y, 40))
        .find(|r| r.contains('→'))
        .expect("the model row");
    assert!(
        first.contains('…') && first.contains("-long") && first.contains("[openrouter]"),
        "the id marks its cut and the tag keeps its seat: {first:?}"
    );
}

#[test]
fn a_long_provider_failure_wraps_without_displacing_the_counter() {
    use crate::ui::model_view::model_view_lines;
    let mut picker = model_picker(three_models(), 0, "x");
    picker
        .lists
        .push(unavailable("a-very-long-provider-name-indeed", "boom"));
    let lines = model_view_lines(&picker, 30, TALL);
    for line in &lines {
        assert!(
            crate::ui::wrap::cols(plain(line).trim_end()) <= 30,
            "no row leaks past the width: {:?}",
            plain(line)
        );
    }
    let counter = lines
        .iter()
        .map(plain)
        .find(|l| l.contains("(1/3)"))
        .expect("the counter row");
    assert_eq!(counter, "    (1/3)");
    assert!(joined(&lines).contains("unavailable"));
}

#[test]
fn a_cut_model_name_detail_ends_with_an_ellipsis() {
    let models = vec![model_entry(
        "m/id",
        "openrouter",
        "A Very Long Friendly Display Name For A Model",
    )];
    let picker = model_picker(models, 0, "x");
    use crate::ui::model_view::model_view_lines;
    let lines = model_view_lines(&picker, 30, TALL);
    let name = lines
        .iter()
        .map(plain)
        .find(|l| l.contains("A Very Long"))
        .expect("the name row");
    assert!(name.trim_end().ends_with('…'), "{name:?}");
}

// --- a failed provider says WHY, not just that it failed (docs/llm/llm.md) ---

#[test]
fn a_failed_provider_shows_its_reason_beneath_the_list() {
    // The collapsed `{provider} unavailable` counter suffix is a dead end: it
    // names the provider and nothing else, and the reason — the one thing that
    // tells the user whether to re-run /login, wait, or check their seat — was
    // recorded and never rendered anywhere.
    use crate::ui::model_view::model_view_lines;
    let mut picker = model_picker(three_models(), 0, "x");
    picker.lists.push(unavailable(
        "GitHub Copilot",
        "HTTP 403: no Copilot subscription on this account",
    ));
    let text = joined(&model_view_lines(&picker, 70, TALL));
    assert!(text.contains("GitHub Copilot unavailable"), "{text}");
    assert!(
        text.contains("no Copilot subscription on this account"),
        "the reason is on the page: {text}"
    );
}

#[test]
fn every_failed_providers_reason_is_shown() {
    use crate::ui::model_view::model_view_lines;
    let mut picker = model_picker(three_models(), 0, "x");
    for (provider, message) in [("GitHub Copilot", "boom"), ("OpenRouter", "kaboom")] {
        picker.lists.push(unavailable(provider, message));
    }
    let text = model_view_lines(&picker, 70, TALL)
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n");
    for name in ["GitHub Copilot", "OpenRouter"] {
        assert!(text.contains(&format!("{name} unavailable")), "{text}");
    }
    assert!(text.contains("boom") && text.contains("kaboom"), "{text}");
}

#[test]
fn a_page_length_failure_reason_is_capped_not_left_to_own_the_picker() {
    // A provider that answers a blocked request with an HTML page would
    // otherwise push the list off the top of the frame.
    use crate::ui::model_view::model_view_lines;
    let mut picker = model_picker(three_models(), 0, "x");
    picker
        .lists
        .push(unavailable("GitHub Copilot", &"wordy ".repeat(400)));
    let lines = model_view_lines(&picker, 70, TALL);
    let reason_rows = lines
        .iter()
        .map(plain)
        .filter(|l| l.contains("wordy"))
        .count();
    assert!(
        reason_rows <= MODEL_ERROR_MAX_ROWS as usize,
        "the reason block is bounded, got {reason_rows} rows"
    );
    // …and the cut shows, or a reason clipped mid-sentence reads as one that
    // simply ended there.
    let last = lines
        .iter()
        .map(plain)
        .rfind(|l| l.contains("wordy"))
        .expect("a reason row");
    assert!(last.trim_end().ends_with('…'), "{last:?}");
    for line in &lines {
        assert!(
            crate::ui::wrap::cols(plain(line).trim_end()) <= 70,
            "no row leaks past the width: {:?}",
            plain(line)
        );
    }
}

#[test]
fn a_clean_load_adds_no_reason_rows_at_all() {
    use crate::ui::model_view::model_view_lines;
    let picker = model_picker(three_models(), 0, "x");
    let before = model_view_lines(&picker, 70, TALL).len();
    let mut failed = model_picker(three_models(), 0, "x");
    failed.lists.push(unavailable("GitHub Copilot", "boom"));
    assert!(
        model_view_lines(&failed, 70, TALL).len() > before,
        "the block only exists when something failed"
    );
}

// --- the compact page's shared pieces (docs/architecture/view-flow.md) ---

#[test]
fn the_first_page_that_fits_wins_and_the_pages_after_it_are_never_built() {
    use crate::ui::model_view::first_page_that_fits;
    let built = std::cell::Cell::new(0);
    let page = |rows: usize| {
        built.set(built.get() + 1);
        vec![Line::default(); rows]
    };
    let whole = || page(20);
    let compact = || page(11);
    let smaller = || page(5);
    let chosen = first_page_that_fits(15, &[&whole, &compact, &smaller]);
    assert_eq!(
        chosen.len(),
        11,
        "the whole page is too tall, the compact fits"
    );
    assert_eq!(
        built.get(),
        2,
        "the page after the one that fits is never built"
    );
    assert_eq!(first_page_that_fits(20, &[&whole, &compact]).len(), 20);
}

#[test]
fn when_no_page_fits_the_last_is_used_and_bottom_anchors() {
    use crate::ui::model_view::first_page_that_fits;
    let whole = || vec![Line::default(); 20];
    let compact = || vec![Line::default(); 11];
    assert_eq!(first_page_that_fits(6, &[&whole, &compact]).len(), 11);
}

#[test]
fn the_list_window_names_what_it_hides_on_either_side() {
    use crate::ui::model_view::list_window;
    assert_eq!(list_window(8, 0, 3), (0, 0..3, 5), "pinned to the top");
    assert_eq!(
        list_window(8, 3, 3),
        (2, 2..5, 3),
        "the selection in the middle"
    );
    assert_eq!(list_window(8, 7, 3), (5, 5..8, 0), "pinned to the end");
    assert_eq!(
        list_window(2, 1, 3),
        (0, 0..2, 0),
        "a short list shows whole"
    );
}

#[test]
fn the_compact_list_reserves_a_slot_on_either_side_of_its_window() {
    use crate::ui::model_view::model_compact_list;
    let window = vec![Line::from("a"), Line::from("b"), Line::from("c")];
    let texts = |lines: Vec<Line<'static>>| -> Vec<String> {
        lines
            .iter()
            .map(|l| plain(l).trim_end().to_string())
            .collect()
    };
    assert_eq!(
        texts(model_compact_list(2, window.clone(), 4, 40)),
        ["  ↑ 2 more above", "a", "b", "c", "  ↓ 4 more below"]
    );
    // Nothing hidden that way: the slot stays, blank — one height at every
    // selection, and the gap the page wants there anyway.
    assert_eq!(
        texts(model_compact_list(0, window, 0, 40)),
        ["", "a", "b", "c", ""]
    );
}

// --- the compact page's rungs: the search line never yields ---

/// A `len`-row list named `row 0`, `row 1`, … with `selected` marked `→` —
/// a compact page's window, riding the selection like every picker's.
fn named_rows(len: usize, selected: usize) -> impl Fn(usize) -> (usize, Vec<Line<'static>>, usize) {
    move |max| {
        let (above, range, below) = crate::ui::model_view::list_window(len, selected, max);
        let rows = range
            .map(|i| {
                Line::from(if i == selected {
                    format!("→ row {i}")
                } else {
                    format!("  row {i}")
                })
            })
            .collect();
        (above, rows, below)
    }
}

/// The compact page on a terminal `height` rows tall over a `len`-row list
/// with `selected` highlighted and `tail` under it, as trimmed plain rows.
fn compact_at(height: u16, len: usize, selected: usize, tail: &[&str]) -> Vec<String> {
    use crate::ui::model_view::compact_page;
    let search = Line::from("  ❯ query");
    let tail: Vec<Line<'static>> = tail.iter().map(|t| Line::from(t.to_string())).collect();
    compact_page(height, &search, &named_rows(len, selected), &tail, 20)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

#[test]
fn the_compact_page_sheds_a_row_at_a_time_and_never_its_search_line() {
    // Bottom-anchored, a compact page taller than the terminal flowed its
    // search line into scrollback — and the caret with it — and, two rows
    // shorter, the highlighted row too. codex's rule instead: the search
    // line and the highlighted row stay; what is optional yields, one row at
    // a time, so every height has a page that fits it.
    let rule = "─".repeat(20);
    let rule = rule.as_str();
    let expect = |rows: &[&str]| rows.iter().map(|r| r.to_string()).collect::<Vec<_>>();
    // The compact page hugs its rules like every page: the search line
    // straight under the top one, the hint straight over the bottom one.
    let compact = expect(&[
        rule,
        "  ❯ query",
        "  ↑ 4 more above",
        "  row 4",
        "→ row 5",
        "  row 6",
        "  ↓ 4 more below",
        "  hint",
        rule,
    ]);
    assert_eq!(
        compact_at(9, 11, 5, &["  hint"]),
        compact,
        "the compact page"
    );
    // The overflow slots go first, a pair: codex reserves them only beside
    // three rows.
    let unslotted = expect(&[
        rule,
        "  ❯ query",
        "  row 4",
        "→ row 5",
        "  row 6",
        "  hint",
        rule,
    ]);
    assert_eq!(
        compact_at(8, 11, 5, &["  hint"]),
        unslotted,
        "the pair is two rows"
    );
    assert_eq!(compact_at(7, 11, 5, &["  hint"]), unslotted);
    // Then the top rule — on a terminal this short nothing is above it.
    assert_eq!(
        compact_at(6, 11, 5, &["  hint"]),
        expect(&["  ❯ query", "  row 4", "→ row 5", "  row 6", "  hint", rule])
    );
    // Then the rows, down to the highlighted one.
    assert_eq!(
        compact_at(5, 11, 5, &["  hint"]),
        expect(&["  ❯ query", "  row 4", "→ row 5", "  hint", rule])
    );
    assert_eq!(
        compact_at(4, 11, 5, &["  hint"]),
        expect(&["  ❯ query", "→ row 5", "  hint", rule])
    );
    // Then the bottom rule, the hint, and last the highlighted row.
    assert_eq!(
        compact_at(3, 11, 5, &["  hint"]),
        expect(&["  ❯ query", "→ row 5", "  hint"])
    );
    assert_eq!(
        compact_at(2, 11, 5, &["  hint"]),
        expect(&["  ❯ query", "→ row 5"])
    );
    assert_eq!(compact_at(1, 11, 5, &["  hint"]), expect(&["  ❯ query"]));
}

#[test]
fn every_compact_page_fits_keeps_its_search_line_and_holds_one_height() {
    for len in [1_usize, 2, 3, 4, 11] {
        for height in 1_u16..=12 {
            let mut heights = Vec::new();
            for selected in 0..len {
                let texts = compact_at(height, len, selected, &["  hint"]);
                let context = format!("len {len} height {height} at {selected}");
                assert!(texts.len() <= usize::from(height), "{context}: {texts:#?}");
                assert!(
                    texts.iter().any(|t| t == "  ❯ query"),
                    "{context}: the search line stays: {texts:#?}"
                );
                if height >= 2 {
                    let mark = format!("→ row {selected}");
                    assert!(texts.contains(&mark), "{context}: {texts:#?}");
                }
                if height >= 3 {
                    assert!(texts.iter().any(|t| t == "  hint"), "{context}: {texts:#?}");
                }
                assert!(
                    texts
                        .windows(2)
                        .all(|pair| !(pair[0].is_empty() && pair[1].is_empty())),
                    "{context}: two blank rows stack: {texts:#?}"
                );
                let rule = "─".repeat(20);
                assert!(
                    !(texts.first() == Some(&rule) && texts.get(1).is_some_and(String::is_empty)),
                    "{context}: a blank row hugs the top rule: {texts:#?}"
                );
                assert!(
                    !(texts.last() == Some(&rule)
                        && texts.iter().rev().nth(1).is_some_and(String::is_empty)),
                    "{context}: a blank row hugs the bottom rule: {texts:#?}"
                );
                heights.push(texts.len());
            }
            assert!(
                heights.windows(2).all(|pair| pair[0] == pair[1]),
                "len {len} height {height}: one height at every selection: {heights:?}"
            );
        }
    }
}

#[test]
fn a_page_with_no_tail_closes_on_its_list() {
    // `/model`'s placeholder pages have nothing under the list, so the page
    // closes on it: a blank `↓` slot there would hug the bottom rule
    // (`docs/architecture/view-flow.md` *The frame hugs its content*). The `↑` slot under
    // the search line is the gap the page keeps there anyway.
    let rule = "─".repeat(20);
    assert_eq!(
        compact_at(20, 2, 0, &[]),
        [
            rule.as_str(),
            "  ❯ query",
            "",
            "→ row 0",
            "  row 1",
            rule.as_str()
        ]
        .map(str::to_string)
    );
    assert_eq!(
        compact_at(4, 2, 0, &[]),
        ["  ❯ query", "→ row 0", "  row 1", rule.as_str()].map(str::to_string)
    );
}

#[test]
fn a_placeholder_window_is_whole_until_the_list_would_shrink() {
    use crate::ui::model_view::placeholder_window;
    let block: Vec<Line<'static>> = (0..4).map(|i| Line::from(format!("line {i}"))).collect();
    let rows = |max| {
        placeholder_window(&block, max)
            .1
            .iter()
            .map(plain)
            .collect::<Vec<_>>()
    };
    assert_eq!(placeholder_window(&block, 3).0, 0, "nothing hidden above");
    assert_eq!(placeholder_window(&block, 3).2, 0, "nothing hidden below");
    assert_eq!(rows(3), ["line 0", "line 1", "line 2", "line 3"], "whole");
    assert_eq!(rows(2), ["line 0", "line 1"], "its head");
    assert_eq!(rows(1), ["line 0"]);
}

// --- the compact page: a short terminal keeps the choices on screen ---

/// A terminal tall enough for the whole page.
const TALL: u16 = 200;

/// A ready picker over twelve models, the first highlighted and active.
fn twelve_models() -> ModelPicker {
    let models = (0..12)
        .map(|i| {
            model_entry(
                &format!("vendor/model-{i:02}"),
                "openrouter",
                &format!("Vendor: Model {i}"),
            )
        })
        .collect();
    model_picker(models, 0, "vendor/model-00")
}

fn page_at(picker: &ModelPicker, width: u16, height: u16) -> Vec<String> {
    crate::ui::model_view::model_view_lines(picker, width, height)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

fn is_rule(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c == '─')
}

#[test]
fn a_short_terminal_keeps_the_model_choices_on_screen() {
    // The counter and detail yield before the header and key guide.
    let picker = twelve_models();
    assert_eq!(page_at(&picker, 70, TALL).len(), 19, "the whole page");
    let texts = page_at(&picker, 70, 12);
    assert_eq!(texts.len(), 12, "{texts:#?}");
    assert!(is_rule(&texts[0]), "{texts:#?}");
    assert_eq!(texts[1], "  Select model", "the header stays: {texts:#?}");
    assert_eq!(texts[3], "", "{texts:#?}");
    assert_eq!(
        texts[4], "  ❯ Search by model or provider",
        "the search line: {texts:#?}"
    );
    assert_eq!(texts[5], "", "nothing above the first row: {texts:#?}");
    assert!(texts[6].starts_with("  → vendor/model-00"), "{texts:#?}");
    assert!(texts[7].starts_with("    vendor/model-01"), "{texts:#?}");
    assert!(texts[8].starts_with("    vendor/model-02"), "{texts:#?}");
    assert_eq!(texts[9], "  ↓ 9 more below", "{texts:#?}");
    assert!(
        texts[10].contains("Enter to select"),
        "the key guide: {texts:#?}"
    );
    assert!(is_rule(&texts[11]), "{texts:#?}");
    assert!(
        !texts.iter().any(|t| t.contains("(1/12)")),
        "no counter: {texts:#?}"
    );
    // A row shorter, the header yields: the search line hugs the rule.
    let texts = page_at(&picker, 70, 11);
    assert_eq!(texts.len(), 9, "{texts:#?}");
    assert_eq!(
        texts[1], "  ❯ Search by model or provider",
        "the search line: {texts:#?}"
    );
    assert_eq!(texts[2], "", "nothing above the first row: {texts:#?}");
    assert!(texts[3].starts_with("  → vendor/model-00"), "{texts:#?}");
    assert_eq!(texts[6], "  ↓ 9 more below", "{texts:#?}");
    assert!(texts[7].contains("Enter to select"), "{texts:#?}");
    assert!(is_rule(&texts[8]), "{texts:#?}");
}

#[test]
fn the_compact_model_window_rides_the_selection_and_holds_still() {
    let mut picker = twelve_models();
    picker.selected = 6;
    let texts = page_at(&picker, 70, 12);
    assert_eq!(texts[5], "  ↑ 5 more above", "{texts:#?}");
    assert!(texts[7].starts_with("  → vendor/model-06"), "{texts:#?}");
    assert_eq!(texts[9], "  ↓ 4 more below", "{texts:#?}");
    for i in 0..12 {
        picker.selected = i;
        assert_eq!(
            page_at(&picker, 70, 12).len(),
            12,
            "selection {i} moved the frame"
        );
    }
}

#[test]
fn the_whole_model_page_returns_once_it_fits() {
    let picker = twelve_models();
    let whole = u16::try_from(page_at(&picker, 70, TALL).len()).expect("rows");
    let has_counter = |texts: &[String]| texts.iter().any(|t| t.contains("(1/12)"));
    assert!(
        has_counter(&page_at(&picker, 70, whole)),
        "whole at its own height"
    );
    for rows in 3..=7 {
        let page = page_at(&picker, 70, 12 + rows);
        assert!(has_counter(&page), "{page:?}");
        assert_eq!(
            page.iter()
                .filter(|line| line.contains("[openrouter]"))
                .count(),
            usize::from(rows)
        );
        assert!(page.iter().any(|line| line.contains("Vendor: Model 0")));
    }
    assert!(
        !has_counter(&page_at(&picker, 70, 14)),
        "compact below three rows"
    );
}

#[test]
fn a_placeholder_page_sheds_like_the_list_page() {
    let mut picker = twelve_models();
    picker.query = "zzz".into();
    let rule = "─".repeat(70);
    assert_eq!(
        page_at(&picker, 70, TALL),
        [
            rule.as_str(),
            "  Select model",
            "  Applies to this session and new ones in this directory",
            "",
            "  ❯ zzz",
            "",
            "  No matching models",
            "",
            "  Esc to clear",
            rule.as_str()
        ]
    );
    assert_eq!(
        page_at(&picker, 70, 7),
        [
            rule.as_str(),
            "  ❯ zzz",
            "",
            "  No matching models",
            "",
            "  Esc to clear",
            rule.as_str()
        ]
    );
    assert_eq!(
        page_at(&picker, 70, 3),
        ["  ❯ zzz", "  No matching models", "  Esc to clear"]
    );
}

#[test]
fn the_cursor_sits_on_the_compact_model_search_line() {
    let mut app = App::new();
    app.open_model_picker("vendor/model-00");
    app.set_models(twelve_models().models);
    // On 12 rows the compact page keeps its header, on 11 it has yielded.
    for (rows, search, page) in [(12, MODEL_SEARCH_ROW, 12), (11, SEARCH_ROW, 9)] {
        let height = model_picker_height(&app, 70, rows).expect("open");
        assert_eq!(height, page, "the compact page");
        let area = Rect::new(0, 1, 70, height);
        let (_, y) = cursor_position(area, &app);
        assert_eq!(y, 1 + search, "{rows} rows: on the search line");
        assert!(
            crate::ui::view_flow(&app, 70, rows, 1000).is_none(),
            "nothing flows"
        );
    }
}

// --- a terminal shorter than the compact page keeps the search line ---

#[test]
fn a_tiny_terminal_keeps_the_model_search_line() {
    let mut picker = twelve_models();
    picker.query = "vendor".into();
    assert_sheds_to_its_search_line(
        |height| page_at(&picker, 70, height),
        "vendor",
        "→ vendor/model-00",
        "Esc to clear",
    );
    let mut app = App::new();
    app.open_model_picker("vendor/model-00");
    app.set_models(picker.models);
    app.on_paste("vendor");
    for height in 1..=10 {
        let page = page_at(app.model_picker.as_ref().expect("open"), 70, height);
        assert_caret_on_search_line(&app, &page, 70, "vendor");
    }
}

#[test]
fn a_tiny_terminal_keeps_the_model_search_line_over_a_placeholder() {
    // The query and the placeholder outlast the key guide.
    let mut picker = model_picker(three_models(), 0, "x");
    picker.query = "zzzz".into();
    for height in 1..=10_u16 {
        let texts = page_at(&picker, 70, height);
        assert!(texts.len() <= usize::from(height), "{height}: {texts:#?}");
        assert!(
            texts.iter().any(|t| t == "  ❯ zzzz"),
            "{height}: {texts:#?}"
        );
        if height >= 2 {
            assert!(
                texts.iter().any(|t| t.contains("No matching models")),
                "{height}: {texts:#?}"
            );
        }
    }
}

// --- what the page says about the lists it shows (docs/llm/model-cache.md) ---

/// Three models whose provider's list was listed `age` seconds before the
/// page is read, its fetch out or not, and failed or not.
fn kept_picker(age: i64, fetching: bool, error: Option<&str>) -> ModelPicker {
    let mut picker = model_picker(three_models(), 0, "x");
    picker.now = NOW;
    picker.lists.push(provider_list(
        "OpenRouter",
        Some(NOW - age),
        fetching,
        error,
    ));
    picker
}

#[test]
fn a_kept_list_says_how_old_it_is() {
    let picker = kept_picker(2 * 3_600, false, None);
    assert_eq!(counter_row(&picker, 90), "    (1/3) · updated 2h ago");
}

#[test]
fn a_list_fetched_just_now_says_nothing_more_than_its_count() {
    // A page whose lists were just listed is the page it always was: no age
    // to read, and nothing to gain from asking again.
    let picker = kept_picker(30, false, None);
    assert_eq!(counter_row(&picker, 90), "    (1/3)");
}

#[test]
fn a_kept_list_being_refreshed_keeps_its_age_and_says_so() {
    let picker = kept_picker(2 * 3_600, true, None);
    assert_eq!(
        counter_row(&picker, 90),
        "    (1/3) · updated 2h ago · refreshing…"
    );
    // A local server's list is asked for again however young it is.
    let young = kept_picker(10, true, None);
    assert_eq!(counter_row(&young, 90), "    (1/3) · refreshing…");
}

#[test]
fn the_oldest_list_on_screen_dates_the_page() {
    let mut picker = kept_picker(30, false, None);
    picker.lists.push(provider_list(
        "Agent Zero API",
        Some(NOW - 3 * 3_600),
        false,
        None,
    ));
    assert!(
        counter_row(&picker, 90).contains("updated 3h ago"),
        "{}",
        counter_row(&picker, 90)
    );
}

#[test]
fn a_failed_refresh_is_noted_in_amber_beside_the_rows_it_kept() {
    // Its rows are still on screen and still usable: not the red
    // `unavailable` of a provider with nothing to show, but the amber the
    // `/usage` page keeps a failed refresh's last report under.
    use crate::ui::theme::{model_meta_color, usage_warn_color};
    use crate::ui::wrap::cols;

    let picker = kept_picker(2 * 3_600, false, Some("HTTP 503: overloaded"));
    assert_eq!(counter_row(&picker, 120), "    (1/3) · updated 2h ago");
    let mut buf = buffer(120, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    let rows: Vec<_> = (0..buf.area.height).map(|y| row(&buf, y, 120)).collect();
    let y = rows
        .iter()
        .position(|line| line.trim() == "OpenRouter not refreshed — HTTP 503: overloaded")
        .expect("the stale status and reason");
    let reason = cols("    OpenRouter not refreshed — ");
    assert_eq!(buf[(4, y as u16)].fg, usage_warn_color());
    assert_eq!(buf[(reason as u16, y as u16)].fg, model_meta_color());
    assert!(rows.iter().all(|line| !line.contains("unavailable")));
}

#[test]
fn mixed_failures_keep_each_reason_with_its_status() {
    let mut picker = kept_picker(30, false, Some("busy"));
    picker.lists.push(provider_list(
        "Agent Zero API",
        Some(NOW - 30),
        false,
        Some("offline"),
    ));
    picker.lists.push(unavailable("GitHub Copilot", "HTTP 403"));
    let page = page_at(&picker, 80, TALL);
    assert_eq!(counter_row(&picker, 80), "    (1/3)");
    for message in [
        "OpenRouter not refreshed — busy",
        "Agent Zero API not refreshed — offline",
        "GitHub Copilot unavailable — HTTP 403",
    ] {
        assert!(page.iter().any(|line| line.trim() == message), "{page:?}");
    }
}

#[test]
fn the_refresh_hint_is_left_out_rather_than_cut() {
    // The hint is the first thing a narrow terminal gives up — whole, so a
    // half key name never reads as advice.
    let picker = kept_picker(2 * 3_600, false, None);
    let page = page_at(&picker, 45, TALL);
    assert!(!page.join("").contains("Ctrl"));
    assert!(page[page.len() - 2].ends_with("Esc to close"));
}

#[test]
fn a_search_with_no_match_in_a_kept_list_says_how_old_the_list_is() {
    // The model being searched for may have been listed since: say how old
    // the list is and how to ask again, where the counter would have.
    use crate::ui::model_view::model_view_lines;
    let mut picker = kept_picker(2 * 3_600, false, None);
    picker.query = "zzzz".into();
    let rows: Vec<String> = model_view_lines(&picker, 90, TALL)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert!(
        rows.iter()
            .any(|r| r == "  No matching models · updated 2h ago"),
        "{rows:#?}"
    );
    assert!(
        rows.iter()
            .any(|r| r == "  Ctrl+R to refresh · Esc to clear")
    );
    // …but not over a list listed a moment ago: nothing new would come.
    let mut fresh = kept_picker(30, false, None);
    fresh.query = "zzzz".into();
    let text = joined(&model_view_lines(&fresh, 90, TALL));
    assert!(text.contains("No matching models"), "{text}");
    assert!(!text.contains("Ctrl+R"), "{text}");
}

#[test]
fn a_search_waits_for_a_refresh_before_saying_nothing_matches() {
    // A refresh may list the very model being searched for — the loading
    // rule, over kept rows.
    use crate::ui::model_view::model_view_lines;
    let mut picker = kept_picker(2 * 3_600, true, None);
    picker.query = "zzzz".into();
    let text = joined(&model_view_lines(&picker, 90, TALL));
    assert!(text.contains("Loading models…"), "{text}");
    assert!(!text.contains("No matching models"), "{text}");
}

#[test]
fn a_page_where_every_provider_failed_offers_to_try_again() {
    use crate::ui::model_view::model_view_lines;
    let mut picker = model_picker(vec![], 0, "x");
    picker.status = ModelLoad::Error(String::new());
    picker.lists.push(unavailable("OpenRouter", "HTTP 500"));
    let texts: Vec<String> = model_view_lines(&picker, 60, TALL)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let at = texts
        .iter()
        .position(|t| t == "  OpenRouter: HTTP 500")
        .expect("the reason row");
    assert_eq!(
        texts[at + 2],
        "  Ctrl+R to try again · Esc to close",
        "{texts:#?}"
    );
}

#[test]
fn a_list_dated_at_the_edge_of_time_names_no_age() {
    // A hand-edited cache can date a list anywhere an i64 reaches: the age
    // is checked arithmetic, never a debug-build overflow, and a list whose
    // age cannot be told names none.
    let mut picker = kept_picker(0, false, None);
    picker.lists[0].listed_at = Some(i64::MIN);
    assert_eq!(counter_row(&picker, 90), "    (1/3)");
}

#[test]
fn model_tags_align_to_the_visible_ids_and_keep_the_active_provider() {
    use crate::ui::wrap::cols;

    let mut models = twelve_stub_models();
    models[0] = model_entry("界_id", "local", "Local");
    models[1] = model_entry("gpt-6.3-astra", "chatgpt_codex", "Astra");
    models[2] = model_entry("gpt-6.3-astra", "other_api_v2", "Astra");
    models[11] = model_entry("outside-the-first-window", "other", "Other");
    let mut picker = model_picker(models, 1, "gpt-6.3-astra");
    picker.active_provider = "other_api_v2".into();
    for height in [TALL, 12] {
        for (selected, longest) in [(1, "gpt-6.3-astra"), (10, "outside-the-first-window")] {
            picker.selected = selected;
            let page = page_at(&picker, 80, height);
            let rows: Vec<_> = page.iter().filter(|s| s.contains('[')).collect();
            assert_eq!(rows.len(), if height == TALL { 7 } else { 3 });
            for row in &rows {
                let (id, tag) = row.split_once('[').unwrap();
                assert_eq!(cols(id), cols("    ") + cols(longest) + 4, "{row}");
                assert_eq!(tag.contains('✓'), tag.starts_with("other-api-v2]"), "{row}");
            }
            if selected == 1 {
                assert!(rows[0].starts_with("    界_id"));
                assert_eq!(rows[1], "  → gpt-6.3-astra    [chatgpt-codex]");
                assert_eq!(rows[2], "    gpt-6.3-astra    [other-api-v2] ✓");
            }
        }
    }
}

#[test]
fn the_provider_gap_shrinks_before_either_label_is_cut() {
    let id = "gpt-6.3-astra";
    let picker = model_picker(vec![model_entry(id, "chatgpt_codex", "Astra")], 0, id);
    for (width, gap) in [(38, "    "), (37, "   "), (36, "  "), (35, " ")] {
        let page = page_at(&picker, width, TALL);
        let row = page.iter().find(|line| line.contains('→')).unwrap();
        assert_eq!(row, &format!("  → {id}{gap}[chatgpt-codex] ✓"));
    }
}

#[test]
fn a_narrow_model_row_preserves_variant_suffixes_and_the_active_check() {
    use crate::ui::wrap::cols;

    let id = "vendor/very-long-model-id-32b";
    let picker = model_picker(vec![model_entry(id, "provider-with-a-long-id", id)], 0, id);
    for width in 10..=80 {
        let page = page_at(&picker, width, TALL);
        let row = page.iter().find(|s| s.contains('→')).unwrap();
        assert!(cols(row) <= usize::from(width), "{width}: {row}");
        assert!(row.ends_with('✓'), "{width}: {row}");
        if width >= 28 {
            assert!(
                row.contains("32b") && row.contains('[') && row.contains(']'),
                "{row}"
            );
        }
    }
}

#[test]
fn the_highlight_drives_one_line_of_known_capabilities() {
    use crate::llm::{ReasoningSupport, ServiceTier};

    let mut picker = twelve_models();
    let first = &mut picker.models[0];
    first.context = Some(400_000);
    first.reasoning = Some(ReasoningSupport::default());
    first.vision = Some(true);
    first.service_tiers.push(ServiceTier::fast());
    picker.models[1].vision = Some(false);
    picker.models[1]
        .service_tiers
        .push(ServiceTier::new("other", "Other", ""));
    let detail = |picker: &ModelPicker, width| {
        let page = page_at(picker, width, TALL);
        let detail = page
            .iter()
            .find(|s| s.starts_with("    Vendor:"))
            .expect("model detail");
        (page.len(), detail.clone())
    };
    let (height, text) = detail(&picker, 90);
    assert_eq!(
        text,
        "    Vendor: Model 0 · 400k context · Reasoning · Image input · Fast mode"
    );
    assert_eq!(detail(&picker, 36).1, "    Vendor: Model 0 · 400k context");
    // Persistent mode is one more, named where the listing has it.
    if let Some(reasoning) = &mut picker.models[0].reasoning {
        reasoning.can_persist = Some(true);
    }
    assert_eq!(
        detail(&picker, 100),
        (height, format!("{text} · Persistent mode"))
    );
    assert_eq!(detail(&picker, 80).1, text, "a fact that does not fit goes");
    picker.selected = 1;
    assert_eq!(
        detail(&picker, 90),
        (height, "    Vendor: Model 1 · No image input".into())
    );
    picker.selected = 2;
    assert_eq!(detail(&picker, 90), (height, "    Vendor: Model 2".into()));
}

#[test]
fn model_search_explains_the_filter_and_keeps_the_end_of_a_paste_at_the_caret() {
    use crate::ui::theme::model_meta_color;

    let mut app = App::new();
    app.open_model_picker("x");
    app.set_models(three_models());
    let mut buf = buffer(80, model_picker_height(&app, 80, 40).unwrap());
    render_live(buf.area, &mut buf, &app);
    let (x, y) = cursor_position(buf.area, &app);
    assert_eq!(
        row(&buf, y, 80).trim_end(),
        "  ❯ Search by model or provider"
    );
    assert_eq!(x, 4);
    assert_eq!(buf[(x, y)].fg, model_meta_color());

    app.on_paste("too-long界界界");
    let picker = app.model_picker.as_ref().unwrap();
    let page = page_at(picker, 10, 12);
    assert_caret_on_search_line(&app, &page, 10, "界界");
    assert_eq!(picker.query, "too-long界界界");
}

#[test]
fn model_key_guide_tracks_the_actions_available_for_this_search() {
    let mut picker = kept_picker(3_600, false, None);
    let hint = |picker: &ModelPicker, width| {
        let page = page_at(picker, width, TALL);
        page[page.len() - 2].clone()
    };
    assert_eq!(
        hint(&picker, 90),
        "  ↑/↓ to navigate · Enter to select · Ctrl+R to refresh · Esc to close"
    );
    assert_eq!(hint(&picker, 36), "  Enter to select · Esc to close");
    assert_eq!(hint(&picker, 16), "  Esc to close");
    assert_eq!(hint(&picker, 10), "  Esc");
    picker.lists[0].fetching = true;
    picker.query = "haiku".into();
    assert_eq!(hint(&picker, 90), "  Enter to select · Esc to clear");
    picker.query = "zzz".into();
    assert_eq!(hint(&picker, 90), "  Esc to clear");
    picker.lists[0].fetching = false;
    assert_eq!(hint(&picker, 90), "  Ctrl+R to refresh · Esc to clear");
}

#[test]
fn a_failed_provider_has_one_diagnostic_separate_from_refresh_progress() {
    let mut picker = kept_picker(36_000, true, None);
    picker.lists.push(unavailable(
        "Anthropic Console",
        "HTTP 400: your Anthropic sign-in is no longer valid — run /login and sign in again.",
    ));
    let page = page_at(&picker, 87, TALL);
    let text = page.join("\n");
    assert_eq!(text.matches("Anthropic Console").count(), 1, "{text}");
    assert!(text.contains("Anthropic Console unavailable"), "{text}");
    assert!(text.contains("/login"), "{text}");
    assert_eq!(
        counter_row(&picker, 87),
        "    (1/3) · updated 10h ago · refreshing…"
    );
    assert_eq!(counter_row(&picker, 26), "    (1/3) · refreshing…");
    assert!(!text.contains("Ctrl+R"), "{text}");
}

#[test]
fn model_roles_distinguish_the_cursor_from_the_active_choice_in_every_theme() {
    use crate::app::Theme;
    use crate::ui::theme::{model_active_color, model_id_color, model_meta_color};

    let mut picker = twelve_models();
    picker.selected = 1;
    picker.models[1].context = Some(128_000);
    for theme in Theme::ALL {
        crate::ui::with_theme(theme, || {
            let mut buf = buffer(80, 19);
            render_model_picker(buf.area, &mut buf, &picker);
            let active = MODEL_FIRST_ROW;
            let selected = active + 1;
            assert_eq!(buf[(4, active)].fg, model_id_color());
            let check = u16::try_from(row(&buf, active, 80).find('✓').unwrap()).unwrap();
            assert_eq!(buf[(check, active)].fg, model_active_color());
            assert_eq!(buf[(2, selected)].fg, model_selected_color());
            assert_eq!(buf[(4, selected)].fg, model_selected_color());
            assert!(buf[(4, selected)].modifier.contains(Modifier::BOLD));
            let detail = MODEL_FIRST_ROW + MODEL_MENU_MAX_ROWS + 2;
            assert_eq!(buf[(4, detail)].fg, model_id_color());
            assert_eq!(buf[(22, detail)].fg, model_meta_color());
        });
    }
}

#[test]
fn the_model_page_fits_its_own_reservation_with_a_wrapping_error_and_subtitle() {
    let mut picker = twelve_models();
    picker.lists.push(unavailable(
        "Another provider",
        "Could not sign in — run /login and try again",
    ));
    picker.query = "vendor".into();
    for width in [28, 87] {
        for height in 1..=26 {
            let page = page_at(&picker, width, height);
            assert!(page.len() <= usize::from(height));
            assert_eq!(
                page,
                page_at(&picker, width, u16::try_from(page.len()).unwrap())
            );
            assert!(page.iter().any(|line| line == "  ❯ vendor"));
            if height >= 2 {
                // Narrow ids keep the suffix that distinguishes the selection.
                assert!(
                    page.iter().any(|line| line.starts_with("  → ")
                        && line.contains("00")
                        && line.ends_with('✓')),
                    "{page:?}"
                );
            }
        }
    }
}

// ===== the kit: a terse hint =====

const TERSE: &str = "↑↓ navigate  enter select  esc close";

#[test]
fn a_terse_hint_that_fits_reads_whole_and_dim() {
    use crate::ui::model_view::terse_hint_row;
    let row = terse_hint_row(TERSE, 38);
    assert_eq!(plain(&row), format!("  {TERSE}"));
    for span in row.spans.iter().filter(|s| !s.content.trim().is_empty()) {
        assert_eq!(span.style.fg, Some(crate::ui::theme::model_meta_color()));
    }
}

#[test]
fn a_narrow_terse_hint_gives_up_whole_clauses_and_keeps_the_closing_key() {
    use crate::ui::model_view::terse_hint_row;
    // The move gives way first, then the act; the way out stays.
    assert_eq!(
        plain(&terse_hint_row(TERSE, 37)),
        "  enter select  esc close"
    );
    assert_eq!(
        plain(&terse_hint_row(TERSE, 25)),
        "  enter select  esc close"
    );
    assert_eq!(plain(&terse_hint_row(TERSE, 24)), "  esc close");
    // Only a terminal too narrow for the closing key alone cuts it.
    assert_eq!(plain(&terse_hint_row(TERSE, 8)), "  esc c…");
}

// --- the chip every strip draws ---

#[test]
fn a_chip_lights_up_only_while_it_is_the_current_one() {
    // The ask modal's tabs and the /plugins page's marketplaces: the text
    // with a column either side of it, on the accent when the keys act on it
    // and dim when they don't.
    use crate::ui::model_view::chip;
    use crate::ui::theme::{ask_chip_color, ask_chip_current_bg, ask_chip_current_fg};
    let (lit, idle) = (chip("Installed (2)", true), chip("Installed (2)", false));
    assert_eq!(lit.content, " Installed (2) ");
    assert_eq!(
        idle.content, lit.content,
        "lighting one never moves a strip"
    );
    assert_eq!(
        lit.style,
        Style::new()
            .fg(ask_chip_current_fg())
            .bg(ask_chip_current_bg())
    );
    assert_eq!(idle.style, Style::new().fg(ask_chip_color()));
}
