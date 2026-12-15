//! `/goal` (`docs/slash-commands/goal.md`): the `/goal ` list on the
//! palette's band, the *Replace goal?* and *Edit goal* pages, and the
//! footer's goal label.

use super::*;
use crate::goal::{Goal, GoalStatus};
use crate::ui::goal_view::{goal_menu_rows, goal_view_lines};
use crate::ui::palette::with_theme;
use crate::ui::theme::{
    GOAL_EDIT_MAX_ROWS, MENU_DESC_COL, MENU_INDENT, MENU_MARKER, MENU_MAX_ROWS, footer_color,
    menu_dim_color, menu_selected_color, model_meta_color, model_selected_color,
    status_retry_color, tool_ok_color,
};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn type_in(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

/// A session whose goal (`ship the release`) stands at `status`.
fn goal_app(status: GoalStatus) -> App {
    let mut app = with_session();
    app.goal = Some(Goal {
        status,
        ..Goal::new(1, "ship the release", None)
    });
    app
}

/// A session with `text` typed into the composer through the real keys.
fn typed(text: &str) -> App {
    let mut app = with_session();
    type_in(&mut app, text);
    app
}

fn band(app: &App, width: u16) -> Vec<String> {
    command_menu_lines(app, width)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

/// A list row as it reads unhighlighted: the word in the names' column,
/// its description from the palette's description column.
fn list_row(word: &str, description: &str) -> String {
    let name_width = MENU_DESC_COL - cols(MENU_INDENT);
    format!("{MENU_INDENT}{word:<name_width$}{description}")
}

// ===== the `/goal ` list =====

#[test]
fn the_list_names_each_control_over_its_description_and_counts_nothing() {
    // Four rows and no `(n/total)` counter: the list never windows, so a
    // counter would say nothing the rows don't.
    let app = typed("/goal ");
    assert_eq!(
        band(&app, 80),
        [
            list_row("clear", "Clear the goal"),
            list_row("edit", "Edit the goal's objective"),
            list_row("pause", "Pause work toward the goal"),
            list_row("resume", "Resume work toward the goal"),
        ]
    );
    assert_eq!(menu_rows(&app, 80), 4);
}

#[test]
fn no_row_is_highlighted_until_one_is_picked() {
    let app = typed("/goal ");
    let lines = command_menu_lines(&app, 80);
    assert!(
        lines
            .iter()
            .all(|line| !plain(line).starts_with(MENU_MARKER)),
        "Enter runs the draft as typed while nothing is highlighted"
    );
    for line in &lines {
        for span in line.spans.iter().filter(|s| !s.content.trim().is_empty()) {
            assert_eq!(span.style.fg, Some(menu_dim_color()), "{line:?}");
        }
    }

    let mut app = app;
    press(&mut app, KeyCode::Down);
    let lines = command_menu_lines(&app, 80);
    assert!(
        plain(&lines[0]).starts_with(&format!("{MENU_MARKER}clear ")),
        "{:?}",
        plain(&lines[0])
    );
    let [marker, word, ..] = lines[0].spans.as_slice() else {
        panic!("marker, word, …: {:?}", lines[0].spans);
    };
    assert_eq!(marker.content, MENU_MARKER);
    assert_eq!(word.content, "clear");
    assert_eq!(word.style.fg, Some(menu_selected_color()));
    assert!(word.style.add_modifier.contains(Modifier::BOLD));
    assert!(
        lines[1..]
            .iter()
            .all(|line| plain(line).starts_with(MENU_INDENT)),
        "one row wears the marker"
    );
}

#[test]
fn a_typed_letter_leaves_its_match_highlighted() {
    let app = typed("/goal p");
    assert_eq!(
        band(&app, 80),
        [format!(
            "{MENU_MARKER}{:<width$}Pause work toward the goal",
            "pause",
            width = MENU_DESC_COL - cols(MENU_MARKER)
        )]
    );
}

#[test]
fn a_word_no_control_starts_with_shows_no_band() {
    for draft in ["/goal fix", "/goal pause now", "/goal"] {
        let app = typed(draft);
        let rows = band(&app, 80);
        assert!(
            !rows
                .iter()
                .any(|row| row.contains("Pause work toward the goal")),
            "{draft:?}: {rows:?}"
        );
    }
    assert_eq!(menu_rows(&typed("/goal fix"), 80), 0);
}

#[test]
fn a_narrow_list_sheds_its_descriptions_before_it_outgrows_the_band() {
    // A row too narrow gives up whole clauses: the descriptions wrap while
    // the list fits the palette's ceiling and all go once it would not —
    // every control's word stays on a row of its own.
    const DESCRIPTIONS: [&str; 4] = [
        "Clear the goal",
        "Edit the goal's objective",
        "Pause work toward the goal",
        "Resume work toward the goal",
    ];
    for width in 1..=120u16 {
        let app = typed("/goal ");
        let lines = command_menu_lines(&app, width);
        assert_eq!(usize::from(menu_rows(&app, width)), lines.len());
        assert!(
            lines.len() <= usize::from(MENU_MAX_ROWS),
            "width {width}: {} rows",
            lines.len()
        );
        for line in &lines {
            assert!(
                cols(&plain(line)) <= usize::from(width),
                "width {width}: {:?} overflows",
                plain(line)
            );
        }
        let words = lines
            .iter()
            .map(plain)
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let shown = DESCRIPTIONS.iter().filter(|d| words.contains(*d)).count();
        assert!(
            shown == 0 || shown == 4,
            "width {width}: all or none: {words:?}"
        );
        if width >= 10 {
            for word in ["clear", "edit", "pause", "resume"] {
                assert!(
                    lines
                        .iter()
                        .any(|l| plain(l).trim_start().starts_with(word)),
                    "width {width}: {word} starts a row"
                );
            }
        }
        if width <= 40 {
            assert_eq!(lines.len(), 4, "width {width}: the words alone");
        }
    }
}

#[test]
fn the_list_sits_under_the_box_in_the_footers_place() {
    let app = typed("/goal ");
    let band = menu_rows(&app, 60);
    assert_eq!(footer_rows(&app, band), 0, "the band displaces the footer");
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, band, 0, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..h).map(|y| row(&buf, y, 60)).collect();
    assert!(
        painted.iter().any(|r| r.starts_with("❯ /goal")),
        "the draft stays in the box: {painted:?}"
    );
    assert!(
        row(&buf, h - 1, 60).contains("resume"),
        "the list's last row is the region's last: {painted:?}"
    );
}

// ===== Replace goal? =====

/// *Replace goal?* over an active goal, asked by `/goal fix the flaky test`.
fn replace_app() -> App {
    let mut app = goal_app(GoalStatus::Active);
    type_in(&mut app, "/goal fix the flaky test");
    press(&mut app, KeyCode::Enter);
    assert!(app.goal_page.is_some(), "the page opened");
    app
}

fn texts(app: &App, width: u16) -> Vec<String> {
    goal_view_lines(app, width)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

#[test]
fn a_closed_page_builds_nothing() {
    let app = goal_app(GoalStatus::Active);
    assert!(goal_view_lines(&app, 80).is_empty());
    assert_eq!(goal_page_height(&app, 80, 200), None);
}

#[test]
fn replace_asks_in_the_title_dress_and_names_the_new_objective() {
    let app = replace_app();
    let lines = goal_view_lines(&app, 80);
    let title = lines
        .iter()
        .find(|line| plain(line).contains("Replace goal?"))
        .expect("the title row");
    assert!(wears_the_title_dress(title), "{title:?}");
    let texts = texts(&app, 80);
    for expect in [
        "New objective: fix the flaky test",
        "❯ 1. Cancel",
        "  2. Replace current goal",
        "Keep the current goal.",
        "↑↓ navigate  enter select  esc close",
    ] {
        assert!(
            texts.iter().any(|t| t.contains(expect)),
            "{expect:?} is on the page: {texts:?}"
        );
    }
    assert_frame_hugs_content("Replace goal?", &lines);
}

#[test]
fn the_description_follows_the_highlight() {
    let mut app = replace_app();
    press(&mut app, KeyCode::Down);
    let texts = texts(&app, 80);
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Set the new objective and start it now.")),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("Keep the current goal.")),
        "one description at a time: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("❯ 2. Replace current goal"))
    );
}

#[test]
fn the_selection_lights_its_row_and_the_rest_is_dim() {
    let app = replace_app();
    let lines = goal_view_lines(&app, 80);
    let row_of = |label: &str| {
        lines
            .iter()
            .find(|line| plain(line).contains(label))
            .unwrap_or_else(|| panic!("the {label} row"))
            .clone()
    };
    let cancel = row_of("Cancel");
    let span = cancel
        .spans
        .iter()
        .find(|s| s.content.contains("Cancel"))
        .expect("the label");
    assert_eq!(span.style.fg, Some(model_selected_color()));
    assert!(span.style.add_modifier.contains(Modifier::BOLD));
    let replace = row_of("Replace current goal");
    let span = replace
        .spans
        .iter()
        .find(|s| s.content.contains("Replace current goal"))
        .expect("the label");
    assert_ne!(span.style.fg, Some(model_selected_color()));
    for needle in ["New objective", "Keep the current goal."] {
        let line = row_of(needle);
        for span in line.spans.iter().filter(|s| !s.content.trim().is_empty()) {
            assert_eq!(span.style.fg, Some(model_meta_color()), "{needle}");
        }
    }
}

#[test]
fn a_long_objective_is_flattened_and_cut_on_one_row() {
    let mut app = goal_app(GoalStatus::Active);
    let objective = format!("first line\nsecond {}", "word ".repeat(80));
    app.input = TextArea::from_text(&format!("/goal {objective}"));
    press(&mut app, KeyCode::Enter);
    for width in [20u16, 40, 80, 200] {
        let texts = texts(&app, width);
        let line = texts
            .iter()
            .find(|t| t.contains("New objective"))
            .unwrap_or_else(|| panic!("width {width}: {texts:?}"));
        if width >= 40 {
            assert!(line.contains("first line second"), "flattened: {line:?}");
        }
        assert!(line.ends_with('…'), "cut on its one row: {line:?}");
        for text in &texts {
            assert!(cols(text) <= usize::from(width), "{width}: {text:?}");
        }
    }
}

#[test]
fn the_replace_page_hides_the_cursor_on_its_marker() {
    let app = replace_app();
    assert!(!cursor_visible(&app), "a confirmation has no field");
    let height = goal_page_height(&app, 80, 200).expect("open");
    let mut buf = buffer(80, height);
    render_goal_page(buf.area, &mut buf, &app);
    let marker_row = (0..height)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the highlighted row wears the marker");
    assert_eq!(
        cursor_position(Rect::new(0, 0, 80, height), &app),
        (2, marker_row)
    );
}

// ===== Edit goal =====

/// *Edit goal* over the goal `objective`.
fn edit_app(objective: &str) -> App {
    let mut app = goal_app(GoalStatus::Active);
    app.goal.as_mut().expect("a goal").objective = objective.to_string();
    type_in(&mut app, "/goal edit");
    press(&mut app, KeyCode::Enter);
    assert!(app.goal_page.is_some(), "the editor opened");
    app
}

#[test]
fn the_editor_titles_itself_and_shows_the_objective_in_its_field() {
    let app = edit_app("ship the release");
    let lines = goal_view_lines(&app, 80);
    let title = lines
        .iter()
        .find(|line| plain(line).trim() == "Edit goal")
        .expect("the title row");
    assert!(wears_the_title_dress(title), "{title:?}");
    let texts = texts(&app, 80);
    for expect in [
        "❯ ship the release",
        "enter save  shift+enter newline  esc back",
    ] {
        assert!(
            texts.iter().any(|t| t.contains(expect)),
            "{expect:?} is on the page: {texts:?}"
        );
    }
    assert_frame_hugs_content("Edit goal", &lines);
}

#[test]
fn an_emptied_field_shows_its_placeholder_dim() {
    let mut app = edit_app("ship the release");
    app.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    let lines = goal_view_lines(&app, 80);
    let line = lines
        .iter()
        .find(|line| plain(line).contains("Type a goal objective and press Enter"))
        .expect("the placeholder");
    let span = line
        .spans
        .iter()
        .find(|s| s.content.contains("Type a goal"))
        .expect("its span");
    assert_eq!(span.style.fg, Some(model_meta_color()));
}

#[test]
fn a_long_objective_wraps_in_its_field_within_the_width() {
    let objective = "word ".repeat(60);
    let app = edit_app(objective.trim());
    for width in [16u16, 30, 80] {
        let lines = goal_view_lines(&app, width);
        for line in &lines {
            assert!(
                cols(&plain(line)) <= usize::from(width),
                "width {width}: {:?}",
                plain(line)
            );
        }
        assert_frame_hugs_content(&format!("width {width}"), &lines);
    }
}

#[test]
fn the_field_shows_at_most_eight_rows_around_the_caret() {
    let objective = (1..=20)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut app = edit_app(&objective);
    let field_rows = |app: &App| {
        texts(app, 80)
            .into_iter()
            .filter(|t| {
                t.trim_start()
                    .trim_start_matches('❯')
                    .trim()
                    .starts_with("line ")
            })
            .collect::<Vec<_>>()
    };
    let rows = field_rows(&app);
    assert_eq!(rows.len(), usize::from(GOAL_EDIT_MAX_ROWS), "{rows:?}");
    assert!(
        rows.last().is_some_and(|r| r.ends_with("line 20")),
        "the caret's row, at the end, shows: {rows:?}"
    );
    for _ in 0..19 {
        app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    }
    let rows = field_rows(&app);
    assert!(
        rows.first().is_some_and(|r| r.ends_with("line 1")),
        "the window follows the caret up: {rows:?}"
    );
}

#[test]
fn the_editor_shows_the_caret_at_the_end_of_the_objective() {
    let app = edit_app("ship it");
    assert!(cursor_visible(&app), "the editor is typed into");
    let height = goal_page_height(&app, 80, 200).expect("open");
    let area = Rect::new(0, 0, 80, height);
    let mut buf = buffer(80, height);
    render_goal_page(buf.area, &mut buf, &app);
    let field_row = (0..height)
        .find(|&y| row(&buf, y, 80).contains("❯ ship it"))
        .expect("the field's row");
    let prompt = u16::try_from(cols("  ❯ ")).expect("narrow");
    assert_eq!(
        cursor_position(area, &app),
        (
            prompt + u16::try_from(cols("ship it")).expect("narrow"),
            field_row
        )
    );
}

#[test]
fn the_page_reserves_its_line_count_and_flows_on_a_short_terminal() {
    let app = replace_app();
    let page = goal_view_lines(&app, 80).len();
    assert_eq!(usize::from(goal_menu_rows(&app, 80)), page);
    assert_eq!(
        goal_page_height(&app, 80, 200),
        Some(u16::try_from(page).expect("short")),
        "an idle app has no strip above the page"
    );
    assert_eq!(goal_page_height(&app, 80, 6), Some(6), "clamped");
    let flow = crate::ui::view_flow(&app, 80, 6, 1000).expect("flows on a 6-row terminal");
    assert_eq!(flow.lines.len(), page - 6, "the skipped top flows");
}

#[test]
fn the_live_region_paints_the_page_in_the_composers_place() {
    let app = replace_app();
    let height = goal_page_height(&app, 80, 200).expect("open");
    let mut buf = buffer(80, height);
    render_live(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(
        painted.iter().any(|r| r.contains("Replace goal?")),
        "{painted:?}"
    );
    assert!(
        painted.iter().any(|r| r.contains("Replace current goal")),
        "{painted:?}"
    );
}

// ===== the footer's goal label =====

fn model_row(app: &App, width: u16) -> String {
    plain(&footer_model_line(app, width))
}

/// The goal label's span on the model row.
fn label_span(app: &App, needle: &str) -> Span<'static> {
    footer_model_line(app, 120)
        .spans
        .into_iter()
        .find(|span| span.content.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} on {:?}", model_row(app, 120)))
}

#[test]
fn no_goal_no_label() {
    assert_eq!(model_row(&with_session(), 120), "  ◆ dummy_model_name");
}

#[test]
fn each_status_reads_as_codexs_footer_says_it() {
    let mut app = goal_app(GoalStatus::Active);
    app.goal.as_mut().expect("a goal").seconds_used = 372;
    for (status, label) in [
        (GoalStatus::Active, "Pursuing goal (6m 12s)"),
        (GoalStatus::Paused, "Goal paused (/goal resume)"),
        (GoalStatus::Blocked, "Goal stalled (/goal resume)"),
        (GoalStatus::Complete, "Goal achieved (6m 12s)"),
    ] {
        app.goal.as_mut().expect("a goal").status = status;
        assert_eq!(
            model_row(&app, 120),
            format!("  ◆ dummy_model_name · {label}"),
            "{status:?}"
        );
    }
}

#[test]
fn a_budget_counts_tokens_in_place_of_time() {
    let mut app = goal_app(GoalStatus::Active);
    let goal = app.goal.as_mut().expect("a goal");
    goal.token_budget = Some(80_000);
    goal.tokens_used = 12_500;
    goal.seconds_used = 372;
    assert!(model_row(&app, 120).ends_with(" · Pursuing goal (12.5k / 80k)"));
    let goal = app.goal.as_mut().expect("a goal");
    goal.status = GoalStatus::BudgetLimited;
    goal.tokens_used = 80_000;
    assert!(
        model_row(&app, 120).ends_with(" · Goal unmet (80k / 80k tokens)"),
        "{}",
        model_row(&app, 120)
    );
    app.goal.as_mut().expect("a goal").status = GoalStatus::Complete;
    assert!(model_row(&app, 120).ends_with(" · Goal achieved (80k tokens)"));
}

#[test]
fn the_time_runs_with_the_turn_that_counts_toward_the_goal() {
    let mut app = goal_app(GoalStatus::Active);
    app.goal.as_mut().expect("a goal").seconds_used = 50;
    app.begin_stream();
    app.set_status_times(std::time::Duration::from_secs(25), None);
    assert!(
        model_row(&app, 120).ends_with("Pursuing goal (1m 15s)"),
        "{}",
        model_row(&app, 120)
    );
}

#[test]
fn the_label_is_coloured_by_how_the_goal_stands() {
    // A status is a fact, not an alert: the running and the stopped goal
    // dim, a stuck one amber, an achieved one green — in every theme.
    for theme in crate::app::Theme::ALL {
        with_theme(theme, || {
            for (status, needle, color) in [
                (GoalStatus::Active, "Pursuing goal", footer_color()),
                (GoalStatus::Paused, "Goal paused", footer_color()),
                (GoalStatus::Blocked, "Goal stalled", status_retry_color()),
                (
                    GoalStatus::BudgetLimited,
                    "Goal unmet",
                    status_retry_color(),
                ),
                (GoalStatus::Complete, "Goal achieved", tool_ok_color()),
            ] {
                let app = goal_app(status);
                assert_eq!(
                    label_span(&app, needle).style.fg,
                    Some(color),
                    "{theme:?} {status:?}"
                );
            }
        });
    }
}

#[test]
fn a_narrow_row_cuts_the_label_first() {
    let app = goal_app(GoalStatus::Paused);
    let full = model_row(&app, 120);
    assert!(full.ends_with("Goal paused (/goal resume)"), "{full}");
    let narrow = model_row(&app, 30);
    assert!(narrow.starts_with("  ◆ dummy_model_name"), "{narrow}");
    assert!(narrow.ends_with('…'), "the label gives way: {narrow}");
    for width in 1..60u16 {
        assert!(
            cols(&model_row(&app, width)) <= usize::from(width),
            "{width}"
        );
    }
}

#[test]
fn an_agents_view_shows_no_goal_label() {
    // The goal is the main conversation's; an agent's view names that
    // agent's work.
    let mut app = goal_app(GoalStatus::Active);
    app.start_agent_group(false, &[spec("a1", "Survey the parser", false)]);
    assert!(model_row(&app, 120).contains("Pursuing goal"));
    app.open_agent_view("a1");
    assert!(
        !model_row(&app, 120).contains("goal"),
        "{}",
        model_row(&app, 120)
    );
}
