//! The `/resume` picker (`docs/sessions/resume.md`).

use super::*;
use crate::app::{
    PathDisplay, ResumeControl, ResumeDensity, ResumeExcerpt, ResumeFilter, ResumeNotice,
    ResumePreviewState, ResumeRepo, ResumeSort, ResumeStatus,
};
use crate::session::{ExcerptLine, SessionSummary};
use crate::ui::theme::{
    ai_color, error_color, menu_dim_color, menu_selected_color, model_id_color, resume_choice_bg,
    resume_focus_bg, resume_focus_fg, resume_notice_color, resume_selected_bg,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

// --- restore_cursor_row (where the shell prompt resumes on exit) ---

#[test]
fn restore_cursor_row_lands_just_below_a_top_anchored_box() {
    // Box at rows 0..3 of a 24-row screen → prompt resumes on row 3, NOT at
    // the screen bottom (which would leave a 20-row blank gap).
    assert_eq!(restore_cursor_row(0, 3, 24), Some(3));
}

// ===== /resume session picker (docs/sessions/resume.md) =====

/// An app with the picker open over one session per preview, all aged
/// `5m ago` (updated) / `2h ago` (created), recorded in the picker's own
/// cwd, at paths `s0`, `s1`, ….
fn resume_app(previews: &[&str]) -> App {
    let mut app = App::new();
    app.open_resume_picker(
        previews
            .iter()
            .enumerate()
            .map(|(i, preview)| SessionSummary {
                path: std::path::PathBuf::from(format!("s{i}")),
                updated_secs: 300,
                created_secs: 7_200,
                cwd: "/repo".into(),
                preview: (*preview).into(),
                ..SessionSummary::default()
            })
            .collect(),
        "/repo".into(),
    );
    app
}

/// `count` sessions previewed `message number {i}`.
fn numbered_app(count: usize) -> App {
    let previews: Vec<String> = (0..count).map(|i| format!("message number {i}")).collect();
    let refs: Vec<&str> = previews.iter().map(String::as_str).collect();
    resume_app(&refs)
}

fn render(app: &App, width: u16, height: u16) -> Buffer {
    let mut buf = buffer(width, height);
    render_resume_picker(buf.area, &mut buf, app, None);
    buf
}

/// Every row of `buf`, trailing blanks trimmed.
fn rows(buf: &Buffer) -> Vec<String> {
    (0..buf.area.height)
        .map(|y| row(buf, y, buf.area.width).trim_end().to_string())
        .collect()
}

#[test]
fn resume_picker_titles_the_page_in_the_page_title_dress() {
    let buf = render(&resume_app(&["hello"]), 80, 24);
    assert_eq!(rows(&buf)[0], "  Resume a previous session");
    assert!(buf[(2, 0)].modifier.contains(Modifier::BOLD), "bold title");
}

#[test]
fn resume_picker_stacks_title_toolbar_search_list_and_footer() {
    // 24 rows: each band of chrome gets a gap under it; the list takes the
    // middle, the rule and two hint rows close the page over a blank row.
    let buf = render(&resume_app(&["hello"]), 80, 24);
    let rows = rows(&buf);
    assert_eq!(rows[1], "", "{rows:#?}");
    assert!(rows[2].starts_with("  Filter:"), "{rows:#?}");
    assert_eq!(rows[3], "", "{rows:#?}");
    assert_eq!(rows[4], "  Type to search", "{rows:#?}");
    assert_eq!(rows[5], "", "{rows:#?}");
    assert_eq!(rows[6], "  › 5m ago      hello", "{rows:#?}");
    assert!(rows[20].starts_with('─'), "{rows:#?}");
    assert!(rows[21].contains("enter resume"), "{rows:#?}");
    assert!(rows[22].contains("↑/↓ browse"), "{rows:#?}");
    assert_eq!(rows[23], "", "{rows:#?}");
}

#[test]
fn one_blank_row_parts_the_search_line_from_the_list_however_far_it_scrolls() {
    // At the top no row is kept for what lies above: the first session sits
    // one blank row under the search line, as in a list that fits.
    for app in [numbered_app(30), comfortable(numbered_app(30))] {
        let rows = rows(&render(&app, 80, 24));
        assert_eq!(rows[4], "  Type to search", "{rows:#?}");
        assert_eq!(rows[5], "", "{rows:#?}");
        assert!(rows[6].starts_with("  › "), "{rows:#?}");
        assert!(rows[6].ends_with("message number 0"), "{rows:#?}");
    }
    // Scrolled, the `↑` row comes under that blank row, never in it, its
    // arrow in the marker's column, as the `↓` row's is.
    let mut app = numbered_app(30);
    app.resume_picker.as_mut().unwrap().selected = 15;
    let rows = rows(&render(&app, 80, 24));
    assert_eq!(rows[5], "", "{rows:#?}");
    assert_eq!(rows[6], "  ↑ 9 more above", "{rows:#?}");
    assert_eq!(rows[7], "    5m ago      message number 9", "{rows:#?}");
    assert_eq!(rows[19], "  ↓ 9 more below", "{rows:#?}");
}

#[test]
fn a_short_screen_gives_the_list_its_gaps_second_hint_row_and_closing_blank() {
    // 12 rows: no gaps, one hint row holding the keys of both, no blank
    // closing the page — so the list keeps seven rows.
    let buf = render(&resume_app(&["hello"]), 80, 12);
    let rows = rows(&buf);
    assert_eq!(rows[0], "  Resume a previous session", "{rows:#?}");
    assert!(rows[1].starts_with("  Filter:"), "{rows:#?}");
    assert_eq!(rows[2], "  Type to search", "{rows:#?}");
    assert_eq!(rows[3], "  › 5m ago      hello", "{rows:#?}");
    assert!(rows[10].starts_with('─'), "{rows:#?}");
    assert_eq!(
        rows[11], "  enter resume · esc start new · ctrl+a archive · tab focus · ↑/↓ browse",
        "the most needed keys of both rows, on one"
    );
}

#[test]
fn fourteen_rows_still_show_two_sessions_and_both_hint_rows() {
    // The list keeps two sessions and their overflow rows before the page
    // spends a row on anything else; the second hint row is the first
    // thing it gets back, then the gap over the list.
    let buf = render(&comfortable(numbered_app(6)), 80, 14);
    let rows = rows(&buf);
    assert_eq!(rows[2], "  Type to search", "{rows:#?}");
    assert_eq!(rows[3], "", "the gap over the list: {rows:#?}");
    assert_eq!(rows[4], "  › message number 0", "{rows:#?}");
    assert_eq!(rows[7], "    message number 1", "{rows:#?}");
    assert_eq!(rows[10], "  ↓ 4 more below", "{rows:#?}");
    assert!(rows[11].starts_with('─'), "{rows:#?}");
    assert!(rows[12].contains("enter resume"), "{rows:#?}");
    assert!(rows[13].contains("↑/↓ browse"), "{rows:#?}");
}

#[test]
fn a_taller_screen_never_shows_fewer_sessions() {
    // A row more is a row more for the list or for one of the page's
    // spare rows, never a trade that costs the list rows. (From ten rows:
    // shorter, a list too short for its overflow rows shows a session more
    // without them.)
    for density in [ResumeDensity::Comfortable, ResumeDensity::Dense] {
        let mut app = numbered_app(30);
        app.resume_picker.as_mut().unwrap().density = density;
        let list_rows = |height| {
            let buf = render(&app, 80, height);
            let rows = rows(&buf);
            let search = rows.iter().position(|row| row == "  Type to search");
            let rule = rows.iter().position(|row| row.starts_with('─'));
            let shown = rows
                .iter()
                .filter(|row| row.contains("message number"))
                .count();
            (shown, search.zip(rule).map(|(s, r)| r - s))
        };
        let mut last = list_rows(10);
        for height in 11..=40 {
            let now = list_rows(height);
            assert!(
                now.0 >= last.0 && now.1 >= last.1,
                "{density:?}: {height} rows show {now:?} sessions and rows to the rule, \
                 {} showed {last:?}",
                height - 1
            );
            last = now;
        }
    }
}

#[test]
fn resume_search_line_shows_the_placeholder_then_the_query() {
    let mut app = resume_app(&["hello wrap"]);
    let buf = render(&app, 80, 24);
    assert_eq!(rows(&buf)[4], "  Type to search");
    assert_eq!(buf[(2, 4)].fg, menu_dim_color());
    app.resume_picker.as_mut().unwrap().query = "wrap".into();
    let buf = render(&app, 80, 24);
    assert_eq!(rows(&buf)[4], "  Search: wrap");
    assert_eq!(
        buf[(10, 4)].fg,
        menu_selected_color(),
        "the query in the accent"
    );
}

#[test]
fn resume_toolbar_sits_on_its_own_row_with_every_value() {
    let buf = render(&resume_app(&["hello"]), 80, 24);
    assert_eq!(
        rows(&buf)[2],
        "  Filter:  Cwd  All   Status:  Active  Archived   Sort:  Updated  Created"
    );
}

#[test]
fn the_focused_controls_value_is_the_accent_chip_and_the_others_choice_a_quiet_one() {
    // Focus starts on Filter: its chosen `Cwd` is the accent chip; Sort's
    // chosen `Updated` sits on the quieter ground; the values not chosen are
    // dim text.
    let buf = render(&resume_app(&["hello"]), 80, 24);
    let cwd = 11; // `  Filter: ` then ` Cwd `
    assert_eq!(buf[(cwd, 2)].symbol(), "C");
    assert_eq!(buf[(cwd, 2)].bg, resume_focus_bg());
    assert_eq!(buf[(cwd, 2)].fg, resume_focus_fg());
    assert!(buf[(cwd, 2)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(cwd - 1, 2)].bg, resume_focus_bg(), "padded chip");
    let all = 16;
    assert_eq!(buf[(all, 2)].symbol(), "A");
    assert_eq!(buf[(all, 2)].fg, menu_dim_color());
    assert_ne!(buf[(all, 2)].bg, resume_focus_bg());
    let active = 31; // after `   Status: `
    assert_eq!(buf[(active, 2)].symbol(), "A");
    assert_eq!(buf[(active, 2)].bg, resume_choice_bg());
    let updated = 57;
    assert_eq!(buf[(updated, 2)].symbol(), "U");
    assert_eq!(buf[(updated, 2)].bg, resume_choice_bg());
    // Tab moves the focus, and the chips trade places.
    let mut app = resume_app(&["hello"]);
    app.resume_picker.as_mut().unwrap().focus = ResumeControl::Sort;
    let buf = render(&app, 80, 24);
    assert_eq!(buf[(updated, 2)].bg, resume_focus_bg());
    assert_eq!(buf[(cwd, 2)].bg, resume_choice_bg());
}

#[test]
fn resume_toolbar_chips_follow_the_chosen_values() {
    let mut app = resume_app(&["hello"]);
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.filter = ResumeFilter::All;
        picker.status = ResumeStatus::Archived;
        picker.sort = ResumeSort::Created;
    }
    let buf = render(&app, 80, 24);
    assert_eq!(buf[(16, 2)].symbol(), "A");
    assert_eq!(buf[(16, 2)].bg, resume_focus_bg(), "All is chosen");
    assert_eq!(buf[(11, 2)].fg, menu_dim_color(), "Cwd is not");
    assert_eq!(buf[(39, 2)].symbol(), "A");
    assert_eq!(buf[(39, 2)].bg, resume_choice_bg(), "Archived is chosen");
    assert_eq!(buf[(31, 2)].fg, menu_dim_color(), "Active is not");
    assert_eq!(buf[(66, 2)].symbol(), "C");
    assert_eq!(buf[(66, 2)].bg, resume_choice_bg(), "Created is chosen");
}

/// `app` opened inside a checkout, so its Filter control offers `Repo`.
fn in_checkout(mut app: App) -> App {
    app.resume_picker.as_mut().unwrap().repo = Some(ResumeRepo {
        repo: "/repo/.git".into(),
        root: "/repo".into(),
    });
    app
}

#[test]
fn inside_a_checkout_the_filter_offers_the_repository() {
    let mut app = in_checkout(resume_app(&["hello"]));
    assert_eq!(
        rows(&render(&app, 80, 24))[2],
        "  Filter:  Cwd  Repo  All   Status:  Active  Archived   Sort:  Updated  Created"
    );
    app.resume_picker.as_mut().unwrap().filter = ResumeFilter::Repo;
    let buf = render(&app, 80, 24);
    let repo = 16; // `  Filter: ` then ` Cwd ` and ` Repo `
    assert_eq!(buf[(repo, 2)].symbol(), "R");
    assert_eq!(buf[(repo, 2)].bg, resume_focus_bg(), "Repo is chosen");
    assert_eq!(
        rows(&render(&app, 50, 24))[2],
        "  Filter: Repo   Status: Active   Sort: Updated"
    );
}

#[test]
fn an_empty_repository_says_so() {
    let mut app = in_checkout(resume_app(&["hello"]));
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.filter = ResumeFilter::Repo;
        picker.sessions[0].cwd = "/elsewhere".into();
    }
    let rows = rows(&render(&app, 80, 24));
    assert_eq!(rows[6], "    No sessions in this repository", "{rows:#?}");
}

#[test]
fn resume_toolbar_compacts_to_the_chosen_values_then_to_the_focused_control() {
    let mut app = resume_app(&["hello"]);
    let buf = render(&app, 50, 24);
    assert_eq!(
        rows(&buf)[2],
        "  Filter: Cwd   Status: Active   Sort: Updated"
    );
    let buf = render(&app, 24, 24);
    assert_eq!(rows(&buf)[2], "  Filter: Cwd");
    app.resume_picker.as_mut().unwrap().focus = ResumeControl::Status;
    let buf = render(&app, 24, 24);
    assert_eq!(rows(&buf)[2], "  Status: Active");
    app.resume_picker.as_mut().unwrap().focus = ResumeControl::Sort;
    let buf = render(&app, 24, 24);
    assert_eq!(rows(&buf)[2], "  Sort: Updated");
}

#[test]
fn a_refusal_takes_the_search_lines_place_in_red() {
    // Why a session could not be archived or restored shows where the search
    // was, cut to the width, until the next key clears it.
    let mut app = resume_app(&["hello"]);
    app.resume_picker.as_mut().unwrap().notice = Some(ResumeNotice {
        text: "This conversation is open in another app".into(),
        failed: true,
    });
    let buf = render(&app, 80, 24);
    assert_eq!(rows(&buf)[4], "  This conversation is open in another app");
    assert_eq!(buf[(2, 4)].fg, error_color());
    assert_eq!(rows(&render(&app, 24, 24))[4], "  This conversation is …");
}

#[test]
fn what_ctrl_a_did_takes_the_search_lines_place_in_green() {
    // A session archived or restored leaves the list it was in; the search
    // line says where it went, in the notice colour, until the next key.
    let mut app = resume_app(&["hello"]);
    app.resume_picker.as_mut().unwrap().notice = Some(ResumeNotice {
        text: "Archived “hello”".into(),
        failed: false,
    });
    let buf = render(&app, 80, 24);
    assert_eq!(rows(&buf)[4], "  Archived “hello”");
    assert_eq!(buf[(2, 4)].fg, resume_notice_color());
    assert_ne!(resume_notice_color(), error_color());
}

/// `app` with its first session put away, listing the archived sessions.
fn archived(mut app: App) -> App {
    let picker = app.resume_picker.as_mut().unwrap();
    picker.sessions[0].archived = true;
    picker.status = ResumeStatus::Archived;
    app
}

#[test]
fn the_archived_list_shows_only_archived_sessions() {
    let app = archived(resume_app(&["put away", "still here"]));
    let rows = rows(&render(&app, 80, 24));
    assert_eq!(rows[6], "  › 5m ago      put away", "{rows:#?}");
    assert!(
        !rows.iter().any(|row| row.contains("still here")),
        "{rows:#?}"
    );
}

#[test]
fn an_empty_archive_says_so() {
    let mut app = resume_app(&["hello"]);
    app.resume_picker.as_mut().unwrap().status = ResumeStatus::Archived;
    assert_eq!(rows(&render(&app, 80, 24))[6], "    No archived sessions");
    let mut app = archived(resume_app(&["hello"]));
    app.resume_picker.as_mut().unwrap().sessions[0].cwd = "/elsewhere".into();
    assert_eq!(
        rows(&render(&app, 80, 24))[6],
        "    No archived sessions in this directory"
    );
    let mut app = in_checkout(app);
    app.resume_picker.as_mut().unwrap().filter = ResumeFilter::Repo;
    assert_eq!(
        rows(&render(&app, 80, 24))[6],
        "    No archived sessions in this repository"
    );
}

#[test]
fn resume_rows_are_a_title_over_the_age_and_branch() {
    let mut app = comfortable(resume_app(&["first message", "second message"]));
    app.resume_picker.as_mut().unwrap().sessions[1].branch = Some("feat/picker".into());
    let rows = rows(&render(&app, 80, 24));
    assert_eq!(rows[6], "  › first message", "{rows:#?}");
    assert_eq!(rows[7], "    5m ago", "{rows:#?}");
    assert_eq!(rows[8], "", "a blank row between sessions: {rows:#?}");
    assert_eq!(rows[9], "    second message", "{rows:#?}");
    assert_eq!(rows[10], "    5m ago      ⎇ feat/picker", "{rows:#?}");
}

#[test]
fn resume_rows_show_the_age_of_the_active_sort_key() {
    // The fixture's rows were updated 5m ago but created 2h ago: a row's
    // age, first on its one line or under its title, is the sort key's.
    let mut app = resume_app(&["hello"]);
    assert_eq!(rows(&render(&app, 80, 24))[6], "  › 5m ago      hello");
    app.resume_picker.as_mut().unwrap().sort = ResumeSort::Created;
    assert_eq!(rows(&render(&app, 80, 24))[6], "  › 2h ago      hello");
    let app = comfortable(app);
    assert_eq!(rows(&render(&app, 80, 24))[7], "    2h ago");
}

#[test]
fn every_row_names_its_directory_under_the_all_filter() {
    // Under Cwd every row shares the picker's directory, so none says it;
    // under All each does, home folded to `~`, in a column the branches
    // line up after.
    let mut app = comfortable(resume_app(&["here", "there"]));
    let repo = native_path("/home/me/repo");
    app.set_path_display(PathDisplay::new(
        &repo,
        Some(native_path("/home/me").into()),
    ));
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.filter = ResumeFilter::All;
        picker.sessions[0].cwd = repo;
        picker.sessions[1].cwd = "/srv/www".into();
        picker.sessions[1].branch = Some("main".into());
    }
    let rows = rows(&render(&app, 80, 24));
    let folded = format!("    5m ago      ~{}repo", std::path::MAIN_SEPARATOR);
    assert!(rows[7].starts_with(&folded), "{rows:#?}");
    assert!(
        rows[10].starts_with("    5m ago      /srv/www"),
        "{rows:#?}"
    );
    let column = rows[10].find("⎇ main").expect("the branch");
    assert!(column > "    5m ago      /srv/www".len() + 1, "{rows:#?}");
}

#[test]
fn a_long_directory_keeps_its_tail_in_its_column() {
    let mut app = comfortable(resume_app(&["hello"]));
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.filter = ResumeFilter::All;
        picker.sessions[0].cwd = format!("/{}project", "deep/".repeat(30));
        picker.sessions[0].branch = Some("main".into());
    }
    let rows = rows(&render(&app, 80, 24));
    assert!(rows[7].starts_with("    5m ago      …"), "{rows:#?}");
    assert!(rows[7].contains("/deep/project  "), "{rows:#?}");
    assert!(
        rows[7].ends_with("⎇ main"),
        "the branch survives: {rows:#?}"
    );
}

#[test]
fn resume_selected_row_tints_both_lines_across_the_list() {
    let mut app = comfortable(resume_app(&["first message", "second message"]));
    app.resume_picker.as_mut().unwrap().selected = 1;
    let buf = render(&app, 80, 24);
    for y in [9, 10] {
        for x in [2, 40, 77] {
            assert_eq!(buf[(x, y)].bg, resume_selected_bg(), "({x}, {y})");
        }
        assert_ne!(buf[(1, y)].bg, resume_selected_bg(), "a margin left");
        assert_ne!(buf[(78, y)].bg, resume_selected_bg(), "a margin right");
    }
    assert_ne!(buf[(40, 8)].bg, resume_selected_bg(), "the gap stays plain");
    assert_ne!(buf[(40, 6)].bg, resume_selected_bg(), "the other row too");
}

#[test]
fn the_selected_title_is_accent_and_bold_and_the_others_plain_text() {
    let mut app = comfortable(resume_app(&["first message", "second message"]));
    app.resume_picker.as_mut().unwrap().selected = 1;
    let buf = render(&app, 80, 24);
    assert_eq!(buf[(2, 9)].symbol(), "›");
    assert_eq!(buf[(2, 9)].fg, menu_selected_color());
    assert_eq!(buf[(4, 9)].fg, menu_selected_color());
    assert!(buf[(4, 9)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(4, 10)].fg, model_id_color(), "the age, lifted");
    assert_eq!(buf[(4, 6)].fg, ai_color(), "an unselected title");
    assert!(!buf[(4, 6)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(4, 7)].fg, menu_dim_color(), "an unselected age");
}

#[test]
fn a_cut_session_title_ends_with_an_ellipsis() {
    let app = resume_app(&["a very long preview that cannot possibly fit"]);
    let rows = rows(&render(&app, 30, 24));
    assert!(rows[6].starts_with("  › 5m ago      a very"), "{rows:#?}");
    assert!(rows[6].ends_with('…'), "{rows:#?}");
}

#[test]
fn a_titled_session_is_listed_under_its_thread_title() {
    // The name the conversation had on the rule replaces what was asked,
    // in either density; a session never named keeps its first message
    // (docs/screen/thread-title.md).
    let mut app = resume_app(&["who is the current world chess champ", "! cargo test"]);
    app.resume_picker.as_mut().unwrap().sessions[0].title =
        Some("Current world chess champion".into());
    let one_line = rows(&render(&app, 80, 24));
    assert_eq!(
        one_line[6], "  › 5m ago      Current world chess champion",
        "{one_line:#?}"
    );
    assert_eq!(one_line[7], "    5m ago      ! cargo test", "{one_line:#?}");
    let app = comfortable(app);
    let two_line = rows(&render(&app, 80, 24));
    assert_eq!(
        two_line[6], "  › Current world chess champion",
        "{two_line:#?}"
    );
    assert_eq!(two_line[9], "    ! cargo test", "{two_line:#?}");
}

#[test]
fn resume_picker_shows_no_sessions_yet_when_nothing_is_saved() {
    let buf = render(&resume_app(&[]), 80, 24);
    let rows = rows(&buf);
    assert_eq!(rows[6], "    No sessions yet", "{rows:#?}");
    assert_eq!(rows[20], "─".repeat(80), "nothing to count");
}

#[test]
fn resume_picker_shows_no_results_for_a_query_matching_nothing() {
    let mut app = resume_app(&["hello"]);
    app.resume_picker.as_mut().unwrap().query = "zzz".into();
    let rows = rows(&render(&app, 80, 24));
    assert_eq!(rows[6], "    No results for your search", "{rows:#?}");
}

#[test]
fn an_empty_directory_says_so_rather_than_blaming_the_search() {
    // Sessions saved elsewhere, none here, nothing typed: the Cwd filter
    // hid them, not a search.
    let mut app = resume_app(&["hello"]);
    app.resume_picker.as_mut().unwrap().sessions[0].cwd = "/elsewhere".into();
    let rows = rows(&render(&app, 80, 24));
    assert_eq!(rows[6], "    No sessions in this directory", "{rows:#?}");
}

#[test]
fn resume_footer_counts_the_selection_and_where_the_window_is() {
    let rule = |app: &App| rows(&render(app, 80, 24))[20].clone();
    let mut app = resume_app(&["one", "two", "three"]);
    app.resume_picker.as_mut().unwrap().selected = 1;
    // Everything fits: the window is at both ends at once.
    assert!(rule(&app).ends_with(" 2 / 3 · 100% ─"), "{:?}", rule(&app));
    let mut app = numbered_app(30);
    assert!(rule(&app).ends_with(" 1 / 30 · 0% ─"), "{:?}", rule(&app));
    app.resume_picker.as_mut().unwrap().selected = 29;
    assert!(
        rule(&app).ends_with(" 30 / 30 · 100% ─"),
        "{:?}",
        rule(&app)
    );
}

#[test]
fn resume_footer_label_shortens_on_a_narrow_screen() {
    let app = numbered_app(30);
    let rule = |width| rows(&render(&app, width, 24))[20].clone();
    assert!(rule(14).ends_with(" 1/30 · 0% ─"), "{:?}", rule(14));
    assert!(rule(12).ends_with(" 0% ─"), "{:?}", rule(12));
}

#[test]
fn resume_picker_keeps_the_selection_centered_and_counts_what_is_hidden() {
    // 30 sessions in a 14-row list: the overflow rows take its first and
    // last rows, and the highlight rides the middle of the four sessions
    // between them.
    let mut app = comfortable(numbered_app(30));
    app.resume_picker.as_mut().unwrap().selected = 15;
    let rows = rows(&render(&app, 80, 24));
    assert_eq!(rows[6], "  ↑ 13 more above", "{rows:#?}");
    assert_eq!(rows[7], "    message number 13", "{rows:#?}");
    assert_eq!(rows[10], "    message number 14", "{rows:#?}");
    assert_eq!(rows[13], "  › message number 15", "{rows:#?}");
    assert_eq!(rows[16], "    message number 16", "{rows:#?}");
    assert_eq!(rows[19], "  ↓ 13 more below", "{rows:#?}");
}

#[test]
fn a_page_is_the_sessions_the_list_shows_at_once() {
    // 24 rows leave the list 14, two of them the overflow rows: four
    // two-line sessions and the blanks between them, or twelve dense ones.
    let app = comfortable(numbered_app(30));
    let screen = |height| Rect::new(0, 0, 80, height);
    assert_eq!(resume_page(&app, screen(24)), 4);
    assert_eq!(resume_page(&numbered_app(30), screen(24)), 12);
    assert_eq!(resume_page(&app, screen(8)), 1, "never less than one");
    // What the list shows once it has scrolled, both overflow rows up, as
    // drawn, at any height it overflows.
    for mut app in [comfortable(numbered_app(60)), numbered_app(60)] {
        app.resume_picker.as_mut().unwrap().selected = 30;
        for height in [14, 24, 40] {
            let rows = rows(&render(&app, 80, height));
            let shown = rows
                .iter()
                .filter(|row| row.contains("message number"))
                .count();
            assert_eq!(shown, resume_page(&app, screen(height)), "{rows:#?}");
        }
    }
}

#[test]
fn the_overflow_rows_say_only_what_lies_their_way() {
    let mut app = comfortable(numbered_app(30));
    let rows_at_top = rows(&render(&app, 80, 24));
    assert_eq!(rows_at_top[5], "", "the gap: {rows_at_top:#?}");
    assert_eq!(
        rows_at_top[6], "  › message number 0",
        "nothing above, no row for it: {rows_at_top:#?}"
    );
    assert_eq!(rows_at_top[19], "  ↓ 26 more below", "{rows_at_top:#?}");
    app.resume_picker.as_mut().unwrap().selected = 29;
    let rows_at_end = rows(&render(&app, 80, 24));
    assert_eq!(rows_at_end[5], "", "the gap: {rows_at_end:#?}");
    assert_eq!(rows_at_end[6], "  ↑ 26 more above", "{rows_at_end:#?}");
    assert_eq!(rows_at_end[19], "", "nothing below: {rows_at_end:#?}");
}

#[test]
fn resume_hints_name_the_keys_in_two_rows() {
    let buf = render(&resume_app(&["hello"]), 80, 24);
    let rows = rows(&buf);
    assert_eq!(
        rows[21],
        "  enter resume · esc start new · ctrl+a archive · tab focus · ←/→ change"
    );
    // At 80 columns the page key, the first to give way, has no room
    // beside the default view's `ctrl+o comfortable`.
    assert_eq!(
        rows[22],
        "  ↑/↓ browse · ctrl+o comfortable · ctrl+e expand · ctrl+t transcript"
    );
    // Each key in the accent beside its dim label.
    assert_eq!(buf[(2, 21)].fg, menu_selected_color(), "enter");
    assert_eq!(buf[(8, 21)].fg, menu_dim_color(), "resume");
}

#[test]
fn the_archive_hint_says_what_ctrl_a_will_do() {
    // Ctrl+A puts a session away, or, among the archived, back; with no
    // row it has nothing to do and isn't offered.
    let hint = |app: &App| rows(&render(app, 80, 24))[21].clone();
    let app = archived(resume_app(&["hello"]));
    assert!(hint(&app).contains("ctrl+a restore"), "{:?}", hint(&app));
    let app = resume_app(&[]);
    assert_eq!(
        hint(&app),
        "  enter resume · esc start new · tab focus · ←/→ change"
    );
}

#[test]
fn the_transcript_hint_needs_a_session_to_show() {
    let app = resume_app(&[]);
    assert_eq!(
        rows(&render(&app, 80, 24))[22],
        "  ↑/↓ browse · ctrl+o comfortable · ctrl+e expand · pgup/pgdn page"
    );
}

#[test]
fn the_esc_hint_says_what_esc_will_do() {
    let mut app = resume_app(&["hello"]);
    let esc = |app: &App| rows(&render(app, 80, 24))[21].clone();
    assert!(esc(&app).contains("esc start new"), "a fresh conversation");
    app.record_user_message("an earlier prompt");
    assert!(esc(&app).contains("esc back"), "{:?}", esc(&app));
    app.resume_picker.as_mut().unwrap().query = "he".into();
    assert!(esc(&app).contains("esc clear search"), "{:?}", esc(&app));
}

#[test]
fn resume_hints_drop_the_least_needed_keys_on_a_narrow_screen() {
    let app = resume_app(&["hello"]);
    let at_40 = rows(&render(&app, 40, 24));
    assert_eq!(at_40[21], "  enter resume · esc start new", "{at_40:#?}");
    assert_eq!(at_40[22], "  ↑/↓ browse · ctrl+o comfortable", "{at_40:#?}");
    let at_26 = rows(&render(&app, 26, 24));
    assert_eq!(at_26[22], "  ↑/↓ browse", "{at_26:#?}");
}

// --- the dense view (Ctrl+O) ---

fn dense(mut app: App) -> App {
    app.resume_picker.as_mut().unwrap().density = ResumeDensity::Dense;
    app
}

/// `app`'s picker in two-line rows, as Ctrl+O switches it.
fn comfortable(mut app: App) -> App {
    app.resume_picker.as_mut().unwrap().density = ResumeDensity::Comfortable;
    app
}

#[test]
fn dense_rows_are_one_line_each_the_age_before_the_title() {
    let mut app = dense(resume_app(&["first message", "second message"]));
    app.resume_picker.as_mut().unwrap().sessions[1].branch = Some("main".into());
    let buf = render(&app, 80, 24);
    let rows = rows(&buf);
    assert_eq!(rows[6], "  › 5m ago      first message", "{rows:#?}");
    assert_eq!(rows[7], "    5m ago      second message", "{rows:#?}");
    assert_eq!(rows[8], "", "no branch, no gap: {rows:#?}");
    // The selection still tints the row across the list.
    assert_eq!(buf[(2, 6)].bg, resume_selected_bg());
    assert_eq!(buf[(77, 6)].bg, resume_selected_bg());
    assert_eq!(buf[(16, 6)].fg, menu_selected_color(), "the accent title");
    assert_eq!(buf[(4, 7)].fg, menu_dim_color(), "a dim age");
    assert_eq!(buf[(16, 7)].fg, ai_color(), "a plain title");
}

#[test]
fn dense_rows_name_their_directories_where_the_list_spans_several() {
    // A dense row has no second line to name its directory on: where the
    // list holds sessions from more than one directory, each row names its
    // own in a column between the age and the title — as wide as the
    // longest, home folded to `~` — and the titles line up after it.
    let mut app = dense(resume_app(&["here", "there"]));
    let repo = native_path("/home/me/repo");
    app.set_path_display(PathDisplay::new(
        &repo,
        Some(native_path("/home/me").into()),
    ));
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.filter = ResumeFilter::All;
        picker.cwd = repo.clone();
        picker.sessions[0].cwd = repo.clone();
        picker.sessions[1].cwd = "/srv/www/site".into();
    }
    let buf = render(&app, 80, 24);
    let shown = rows(&buf);
    let folded = format!("~{}repo", std::path::MAIN_SEPARATOR);
    assert_eq!(
        shown[6],
        format!("  › 5m ago      {folded}         here"),
        "{shown:#?}"
    );
    assert_eq!(
        shown[7], "    5m ago      /srv/www/site  there",
        "{shown:#?}"
    );
    assert_eq!(buf[(16, 7)].fg, menu_dim_color(), "a dim directory");
    // Every session from this directory: nothing to tell apart.
    app.resume_picker.as_mut().unwrap().sessions[1].cwd = repo;
    let shown = rows(&render(&app, 80, 24));
    assert_eq!(shown[7], "    5m ago      there", "{shown:#?}");
}

#[test]
fn a_dense_directory_keeps_to_a_third_of_the_row_and_leaves_a_narrow_one() {
    // A long directory keeps its tail in a third of what the marker and the
    // age leave; a row too narrow for a column keeps it all for the title.
    let mut app = dense(resume_app(&["hello", "other"]));
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.filter = ResumeFilter::All;
        picker.sessions[0].cwd = format!("/{}project", "deep/".repeat(30));
    }
    let shown = rows(&render(&app, 80, 24));
    assert!(shown[6].starts_with("  › 5m ago      …"), "{shown:#?}");
    assert!(shown[6].contains("…deep/deep/project  hello"), "{shown:#?}");
    assert!(
        shown[7].starts_with("    5m ago      /repo               other"),
        "{shown:#?}"
    );
    let shown = rows(&render(&app, 50, 24));
    assert_eq!(shown[6], "  › 5m ago      hello", "{shown:#?}");
}

#[test]
fn dense_rows_window_a_session_a_row() {
    // 30 sessions in a 14-row list: twelve rows of sessions between the
    // overflow rows, the highlight in the middle.
    let mut app = dense(numbered_app(30));
    app.resume_picker.as_mut().unwrap().selected = 15;
    let rows = rows(&render(&app, 80, 24));
    assert_eq!(rows[6], "  ↑ 9 more above", "{rows:#?}");
    assert_eq!(rows[7], "    5m ago      message number 9", "{rows:#?}");
    assert_eq!(rows[13], "  › 5m ago      message number 15", "{rows:#?}");
    assert_eq!(rows[18], "    5m ago      message number 20", "{rows:#?}");
    assert_eq!(rows[19], "  ↓ 9 more below", "{rows:#?}");
}

#[test]
fn the_density_hint_names_the_other_view() {
    let app = resume_app(&["hello"]);
    let hint = |app: &App| rows(&render(app, 80, 24))[22].clone();
    assert_eq!(
        hint(&app),
        "  ↑/↓ browse · ctrl+o comfortable · ctrl+e expand · ctrl+t transcript"
    );
    let app = comfortable(app);
    assert_eq!(
        hint(&app),
        "  ↑/↓ browse · ctrl+o dense · ctrl+e expand · ctrl+t transcript · pgup/pgdn page"
    );
}

// --- the expanded row (Ctrl+E) ---

/// 2026-12-07 10:00 UTC — the scan's clock in the expanded-row tests.
const SCANNED_AT: i64 = 1_796_637_600;

/// One excerpt line: who wrote it, whether it opens its message, the text.
fn said(role: Role, first: bool, text: &str) -> ExcerptLine {
    ExcerptLine {
        role,
        text: text.into(),
        first,
    }
}

/// The first session of `app` expanded, its latest messages as `excerpt`
/// (`None`: still being read), the scan's clock at [`SCANNED_AT`].
fn expanded(mut app: App, excerpt: Option<ResumeExcerpt>) -> App {
    let picker = app.resume_picker.as_mut().unwrap();
    picker.expanded = true;
    picker.now = SCANNED_AT;
    picker.sessions[0].id = "0f4c2a9e".into();
    if let Some(excerpt) = excerpt {
        picker
            .excerpts
            .insert(std::path::PathBuf::from("s0"), excerpt);
    }
    app
}

/// A short exchange: a two-line ask and a two-line answer.
fn exchange() -> ResumeExcerpt {
    ResumeExcerpt::Read(vec![
        said(Role::User, true, "how do I fix the wrap"),
        said(Role::User, false, "it breaks on wide glyphs"),
        said(Role::Assistant, true, "The wrap measures columns now."),
        said(Role::Assistant, false, "Every stream test passes."),
    ])
}

#[test]
fn an_expanded_session_shows_its_details_and_latest_messages() {
    // Ctrl+E opens the highlighted session under its title: its id, when it
    // began and last changed, where it ran, its branch, and where the
    // conversation left off — each message bulleted where it begins, as the
    // transcript does.
    let mut app = expanded(
        comfortable(resume_app(&["hello", "other"])),
        Some(exchange()),
    );
    app.resume_picker.as_mut().unwrap().sessions[0].branch = Some("main".into());
    let rows = rows(&render(&app, 80, 40));
    assert_eq!(
        rows[6..20],
        [
            "  ⌄ hello",
            "    │ Session:    0f4c2a9e",
            "    │ Created:    2 hours ago · 2026-12-07 8:00 AM",
            "    │ Updated:    5 minutes ago · 2026-12-07 9:55 AM",
            "    │ Directory:  /repo",
            "    │ Branch:     main",
            "    │",
            "    │ ❯ how do I fix the wrap",
            "    │   it breaks on wide glyphs",
            "    │ ● The wrap measures columns now.",
            "    └   Every stream test passes.",
            "",
            "    other",
            "    5m ago",
        ],
        "{rows:#?}"
    );
}

#[test]
fn the_expanded_row_tints_only_its_title() {
    let app = expanded(resume_app(&["hello"]), Some(exchange()));
    let buf = render(&app, 80, 40);
    assert_eq!(buf[(2, 6)].bg, resume_selected_bg(), "the title row");
    assert_eq!(buf[(2, 6)].fg, menu_selected_color(), "the accent marker");
    assert_ne!(buf[(4, 7)].bg, resume_selected_bg(), "the details");
    assert_eq!(buf[(4, 7)].fg, menu_dim_color(), "a dim gutter");
    assert_eq!(buf[(6, 7)].fg, menu_dim_color(), "a dim label");
    assert_eq!(buf[(18, 7)].fg, ai_color(), "a plain value");
    assert_eq!(buf[(8, 13)].fg, ai_color(), "the user's words");
    assert_eq!(buf[(8, 15)].fg, menu_dim_color(), "the assistant's");
}

#[test]
fn the_expanded_row_says_while_it_reads_and_when_it_cannot() {
    let last =
        |excerpt| rows(&render(&expanded(resume_app(&["hello"]), excerpt), 80, 40))[13].clone();
    assert_eq!(last(None), "    └ Reading the latest messages…");
    assert_eq!(
        last(Some(ResumeExcerpt::Read(Vec::new()))),
        "    └ No messages to show"
    );
    assert_eq!(
        last(Some(ResumeExcerpt::Unreadable)),
        "    └ Couldn't read this session's file"
    );
    let buf = render(
        &expanded(resume_app(&["hello"]), Some(ResumeExcerpt::Unreadable)),
        80,
        40,
    );
    assert_eq!(buf[(6, 13)].fg, error_color(), "a failure reads as one");
}

#[test]
fn a_session_with_no_branch_says_none_was_recorded() {
    let rows = rows(&render(
        &expanded(resume_app(&["hello"]), Some(exchange())),
        80,
        40,
    ));
    assert_eq!(rows[11], "    │ Branch:     not recorded", "{rows:#?}");
}

#[test]
fn an_expanded_session_taller_than_the_list_gives_up_its_oldest_lines() {
    // 24 rows leave the list 14, the last the row counting what lies
    // below: the expanded session keeps its title and details whole and
    // shows the newest of its messages that still fit.
    let mut app = comfortable(numbered_app(3));
    let seven = (1..=7)
        .map(|n| said(Role::Assistant, n == 1, &format!("line {n}")))
        .collect();
    app = expanded(app, Some(ResumeExcerpt::Read(seven)));
    let rows = rows(&render(&app, 80, 24));
    assert_eq!(rows[6], "  ⌄ message number 0", "{rows:#?}");
    assert_eq!(rows[13], "    │   line 2", "{rows:#?}");
    assert_eq!(rows[18], "    └   line 7", "{rows:#?}");
    assert_eq!(rows[19], "  ↓ 2 more below", "{rows:#?}");
}

#[test]
fn an_expanded_session_on_a_short_list_closes_its_gutter_on_what_fits() {
    // 11 rows leave the list 6, the last the row counting what lies below:
    // too few for the details and a message line, so the session shows the
    // details that fit, the last closing the gutter, rather than running
    // into the row under it.
    let app = expanded(comfortable(numbered_app(3)), Some(exchange()));
    let rows = rows(&render(&app, 80, 11));
    assert_eq!(
        rows[3..9],
        [
            "  ⌄ message number 0",
            "    │ Session:    0f4c2a9e",
            "    │ Created:    2 hours ago · 2026-12-07 8:00 AM",
            "    │ Updated:    5 minutes ago · 2026-12-07 9:55 AM",
            "    └ Directory:  /repo",
            "  ↓ 2 more below",
        ],
        "{rows:#?}"
    );
    // However short the screen, in either view, what is shown of the
    // details ends the gutter.
    for app in [app, dense(expanded(numbered_app(3), Some(exchange())))] {
        for height in 6..14 {
            let rows = self::rows(&render(&app, 80, height));
            let gutter: Vec<&String> = rows
                .iter()
                .filter(|row| row.starts_with("    │") || row.starts_with("    └"))
                .collect();
            if let Some(last) = gutter.last() {
                assert!(last.starts_with("    └"), "{height} rows: {rows:#?}");
            }
        }
    }
}

#[test]
fn a_dense_row_expands_under_its_one_line() {
    let app = expanded(dense(resume_app(&["hello", "other"])), Some(exchange()));
    let rows = rows(&render(&app, 80, 40));
    assert_eq!(rows[6], "  ⌄ 5m ago      hello", "{rows:#?}");
    assert_eq!(rows[7], "    │ Session:    0f4c2a9e", "{rows:#?}");
    assert_eq!(rows[16], "    └   Every stream test passes.", "{rows:#?}");
    assert_eq!(rows[17], "    5m ago      other", "{rows:#?}");
}

#[test]
fn the_expand_hint_says_what_ctrl_e_will_do() {
    let app = resume_app(&["hello"]);
    let hint = |app: &App| rows(&render(app, 80, 24))[22].clone();
    assert_eq!(
        hint(&app),
        "  ↑/↓ browse · ctrl+o comfortable · ctrl+e expand · ctrl+t transcript"
    );
    let app = expanded(app, None);
    assert_eq!(
        hint(&app),
        "  ↑/↓ browse · ctrl+o comfortable · ctrl+e collapse · ctrl+t transcript"
    );
}

// --- the transcript preview (Ctrl+T) ---

/// A conversation to preview: a question, its answer, and a command whose
/// thirty lines of output run past the screen.
fn conversation() -> Vec<HistoryItem> {
    let out: String = (0..30).map(|i| format!("line {i}\n")).collect();
    vec![
        msg(Role::User, "hello there"),
        msg(Role::Assistant, "general kenobi"),
        HistoryItem::Tool(tool(
            "bash",
            r#"{"command":"seq 30"}"#,
            ToolStatus::Ok,
            &out,
        )),
    ]
}

/// `app` with the transcript preview open on its highlighted session,
/// `state` far.
fn previewing(mut app: App, state: ResumePreviewState) -> App {
    app.on_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL));
    let path = app
        .resume_picker
        .as_ref()
        .unwrap()
        .preview
        .as_ref()
        .unwrap()
        .path
        .clone();
    app.set_resume_preview(&path, state);
    app
}

/// The preview's transcript of `items` for a screen `width` columns wide.
fn page_of(items: &[HistoryItem], width: u16) -> SessionTranscript {
    SessionTranscriptJob::new(resume_preview_width(width), &PathDisplay::VERBATIM).render(items)
}

/// The picker drawn with the preview's transcript `page`.
fn render_preview(app: &App, page: &SessionTranscript, width: u16, height: u16) -> Buffer {
    let mut buf = buffer(width, height);
    render_resume_picker(buf.area, &mut buf, app, Some(page));
    buf
}

/// Scroll the open preview to `scroll`.
fn scrolled(mut app: App, scroll: usize) -> App {
    let preview = app
        .resume_picker
        .as_mut()
        .unwrap()
        .preview
        .as_mut()
        .unwrap();
    preview.scroll = scroll;
    preview.follow = false;
    app
}

#[test]
fn a_stopped_render_gives_up_its_transcript() {
    // The preview's worker renders while its token says the transcript is
    // still wanted, and stops, with nothing, once it is not.
    let job = SessionTranscriptJob::new(resume_preview_width(80), &PathDisplay::VERBATIM);
    let cancel = crate::stream::CancelToken::new();
    let whole = job
        .render_until(&conversation(), &cancel)
        .expect("rendered while wanted");
    assert_eq!(whole.len(), page_of(&conversation(), 80).len());
    cancel.cancel();
    assert!(job.render_until(&conversation(), &cancel).is_none());
}

#[test]
fn appended_batches_page_exactly_like_one_render_of_the_saved_conversation() {
    let mut app = transcript_fixture();
    app.end_turn(3); // The receipt adds rows but no entry.
    app.begin_shell("echo ready\nseq 5");
    app.end_tool("ready\n1\n2\n3\n4\n5", true);
    app.history.extend(conversation());

    // Every possible first split, including between the two-row `!` header
    // and its output. A save with no new items must not break that pair.
    let job = SessionTranscriptJob::new(resume_preview_width(30), &PathDisplay::VERBATIM);
    let whole = job.render(&app.history);
    for size in 1..=app.history.len() {
        let mut page = job.render(&[]);
        for batch in app.history.chunks(size) {
            page.append(job.render(batch));
            page.append(job.render(&[]));
        }
        assert_eq!(page.width(), whole.width());
        assert_eq!(page.len(), whole.len());
        assert_eq!(
            page.entry_starts(),
            whole.entry_starts(),
            "batch size {size}"
        );
        for scroll in 0..whole.len() {
            assert_eq!(
                page.window(scroll, 6),
                whole.window(scroll, 6),
                "batch size {size}, row {scroll}"
            );
        }
    }
}

#[test]
fn a_shell_header_stays_a_separate_entry_unless_its_output_is_flush_below() {
    let mut app = App::new();
    app.begin_stream();
    let receipt = HistoryItem::Summary(app.end_turn(3).unwrap());
    let mut output = tool("ls", "", ToolStatus::Ok, "a\nb\nc");
    output.shell = true;
    let items = [
        msg(Role::Shell, "ls"),
        msg(Role::Assistant, "not its output"),
        HistoryItem::Tool(output.clone()),
        msg(Role::Shell, "ls"),
        receipt,
        HistoryItem::Tool(output),
    ];
    let job = SessionTranscriptJob::new(40, &PathDisplay::VERBATIM);
    let mut page = job.render(&[]);
    for (i, item) in items.iter().enumerate() {
        page.append(job.render(std::slice::from_ref(item)));
        let whole = job.render(&items[..=i]);
        assert_eq!(page.len(), whole.len(), "item {i}");
        assert_eq!(page.entry_starts(), whole.entry_starts(), "item {i}");
    }
}

#[test]
fn the_preview_pages_the_whole_conversation_under_the_sessions_title() {
    // The picker's frame — its title, rule and two hint rows where the
    // list's were — round the transcript the Ctrl+O pager would show, inset
    // like the list, under the title of the session it is.
    let app = previewing(resume_app(&["hello there"]), ResumePreviewState::Ready);
    let page = page_of(&conversation(), 80);
    let buf = render_preview(&app, &page, 80, 24);
    let rows = rows(&buf);
    assert_eq!(rows[0], "  Resume a previous session", "{rows:#?}");
    assert_eq!(rows[1], "", "{rows:#?}");
    assert_eq!(rows[2], "  › hello there", "{rows:#?}");
    assert_eq!(rows[3], "", "{rows:#?}");
    assert_eq!(rows[4], "  ❯ hello there", "{rows:#?}");
    assert_eq!(rows[6], "  ● general kenobi", "{rows:#?}");
    assert_eq!(rows[8], r#"  ● bash({"command":"seq 30"})"#, "{rows:#?}");
    assert_eq!(rows[9], "    ⎿  line 0", "{rows:#?}");
    assert_eq!(rows[19], "       line 10", "{rows:#?}");
    assert_eq!(rows[20], format!("{} 0% ─", "─".repeat(75)), "{rows:#?}");
    assert_eq!(rows[21], "  enter resume · esc back", "{rows:#?}");
    assert_eq!(
        rows[22], "  ↑/↓ scroll · ←/→ entry · pgup/pgdn page · home/end jump",
        "{rows:#?}"
    );
    assert_eq!(rows[23], "", "{rows:#?}");
    // The session's title in the accent, as its row showed it.
    assert_eq!(buf[(4, 2)].fg, menu_selected_color());
    assert!(buf[(4, 2)].modifier.contains(Modifier::BOLD));
}

#[test]
fn the_preview_names_a_titled_session_as_its_row_does() {
    let mut app = resume_app(&["hello there"]);
    app.resume_picker.as_mut().unwrap().sessions[0].title = Some("Greeting Obi-Wan".into());
    let app = previewing(app, ResumePreviewState::Ready);
    let page = page_of(&conversation(), 80);
    let rows = rows(&render_preview(&app, &page, 80, 24));
    assert_eq!(rows[2], "  › Greeting Obi-Wan", "{rows:#?}");
}

#[test]
fn a_refused_restore_takes_the_previews_session_line_in_red() {
    // Enter on an archived session's preview restores it first: refused,
    // the reason shows where the preview names its session — the search
    // line it would go to is not on screen — until the next key.
    let mut app = previewing(resume_app(&["hello there"]), ResumePreviewState::Ready);
    app.set_resume_picker_error("Can't restore: this conversation is open in another app");
    let page = page_of(&conversation(), 80);
    let buf = render_preview(&app, &page, 80, 24);
    let refused = rows(&buf);
    assert_eq!(
        refused[2], "  Can't restore: this conversation is open in another app",
        "{refused:#?}"
    );
    assert_eq!(buf[(2, 2)].fg, error_color());
    assert_eq!(
        refused[4], "  ❯ hello there",
        "the transcript stays: {refused:#?}"
    );
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let next = rows(&render_preview(&app, &page, 80, 24));
    assert_eq!(next[2], "  › hello there", "the next key: {next:#?}");
}

#[test]
fn deep_in_a_long_output_the_preview_pins_the_command_that_printed_it() {
    let app = scrolled(
        previewing(resume_app(&["hello there"]), ResumePreviewState::Ready),
        12,
    );
    let page = page_of(&conversation(), 80);
    let deep = rows(&render_preview(&app, &page, 80, 24));
    assert_eq!(deep[4], r#"  ● bash({"command":"seq 30"})"#, "{deep:#?}");
    assert_eq!(deep[5], "       line 8", "{deep:#?}");
    assert!(deep[20].ends_with(" 60% ─"), "{deep:#?}");
    // Past the end, the window stops on the last rows.
    let app = scrolled(app, 99);
    let end = rows(&render_preview(&app, &page, 80, 24));
    assert_eq!(end[18], "       line 29", "{end:#?}");
    assert!(end[20].ends_with(" 100% ─"), "{end:#?}");
}

#[test]
fn the_preview_says_while_it_reads_and_when_it_cannot() {
    let app = previewing(resume_app(&["hello there"]), ResumePreviewState::Loading);
    let buf = render(&app, 80, 24);
    let reading = rows(&buf);
    assert_eq!(reading[2], "  › hello there", "{reading:#?}");
    assert_eq!(reading[4], "    Reading the conversation…", "{reading:#?}");
    assert_eq!(buf[(4, 4)].fg, menu_dim_color());
    assert_eq!(
        reading[20],
        "─".repeat(80),
        "nothing to place: {reading:#?}"
    );
    assert_eq!(reading[21], "  enter resume · esc back", "{reading:#?}");
    let app = previewing(resume_app(&["hello there"]), ResumePreviewState::Unreadable);
    let buf = render(&app, 80, 24);
    let unreadable = rows(&buf);
    assert_eq!(
        unreadable[4], "    Couldn't read this session's file",
        "{unreadable:#?}"
    );
    assert_eq!(buf[(4, 4)].fg, error_color());
    let app = previewing(resume_app(&["hello there"]), ResumePreviewState::Ready);
    let page = page_of(&[], 80);
    assert!(page.is_empty());
    let empty = rows(&render_preview(&app, &page, 80, 24));
    assert_eq!(empty[4], "    No messages to show", "{empty:#?}");
}

#[test]
fn the_preview_records_where_each_entry_starts() {
    // What ←/→ step between: the question, the answer, the command.
    let page = page_of(&conversation(), 80);
    assert_eq!(page.entry_starts(), [0, 2, 4]);
    assert_eq!(page.width(), 76);
    assert_eq!(page.len(), 36);
    assert_eq!(resume_preview_max_scroll(page.len(), 24), 20);
    assert_eq!(resume_preview_max_scroll(3, 24), 0);
}

#[test]
fn a_short_screen_gives_the_transcript_the_gaps_first() {
    // 12 rows: the six of chrome leave six, the fewest the list keeps
    // before it spends a row on a gap, so all of them are transcript.
    let app = previewing(resume_app(&["hello there"]), ResumePreviewState::Ready);
    let page = page_of(&conversation(), 80);
    let short = rows(&render_preview(&app, &page, 80, 12));
    assert_eq!(short[1], "  › hello there", "{short:#?}");
    assert_eq!(short[2], "  ❯ hello there", "{short:#?}");
    assert!(short[8].starts_with('─'), "{short:#?}");
    assert_eq!(resume_preview_max_scroll(page.len(), 12), 30);
    // One more row is the gap over the transcript, as over the list.
    let taller = rows(&render_preview(&app, &page, 80, 13));
    assert_eq!(taller[1], "  › hello there", "{taller:#?}");
    assert_eq!(taller[2], "", "{taller:#?}");
}

#[test]
fn the_preview_hints_drop_the_least_needed_keys_on_a_narrow_screen() {
    let app = previewing(resume_app(&["hello there"]), ResumePreviewState::Ready);
    let page = page_of(&conversation(), 40);
    let rows = rows(&render_preview(&app, &page, 40, 24));
    assert_eq!(
        rows[22], "  ↑/↓ scroll · ←/→ entry · home/end jump",
        "{rows:#?}"
    );
}
