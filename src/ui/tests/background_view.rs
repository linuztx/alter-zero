//! The ↓ background-shell manager band (`docs/tools/background.md`).

use super::*;
use crate::ui::theme::{
    model_id_color, model_meta_color, model_selected_color, tool_fail_color, tool_ok_color,
};
use crate::ui::wrap::cols;

#[test]
fn background_notice_lines_render_the_headline_with_outcome_colours() {
    let ok = background_notice_lines(&bg_notice(Some(0), false), 80);
    assert_eq!(
        plain(&ok[0]),
        "● Background command \"Ping x.com 200 times\" completed (exit code 0)"
    );
    assert_eq!(
        ok[0].spans[0].style.fg,
        Some(tool_ok_color()),
        "green bullet"
    );
    let failed = background_notice_lines(&bg_notice(Some(2), false), 80);
    assert_eq!(
        failed[0].spans[0].style.fg,
        Some(tool_fail_color()),
        "red bullet on failure"
    );
    let stopped = background_notice_lines(&bg_notice(None, true), 80);
    assert!(plain(&stopped[0]).contains("was stopped by the user"));
    assert!(
        !plain(&ok[0]).contains("tail"),
        "the output tail is context-only, never rendered"
    );
}

#[test]
fn a_waiting_notice_wears_the_caution_amber() {
    // A session that stopped to ask for input has neither succeeded nor
    // failed: it is waiting on someone (docs/tools/bash-tools.md).
    let notice = crate::app::BackgroundNotice {
        waiting: true,
        ..bg_notice(None, false)
    };
    let lines = background_notice_lines(&notice, 80);
    assert_eq!(
        plain(&lines[0]),
        "● Background command \"Ping x.com 200 times\" is waiting for input"
    );
    assert_eq!(
        lines[0].spans[0].style.fg,
        Some(crate::ui::theme::bg_notice_waiting_color())
    );
    assert_ne!(
        crate::ui::theme::bg_notice_waiting_color(),
        tool_fail_color()
    );
}

/// The empty page is the renderer's defensive fallback, not a page the app
/// walks to: a live band closes with its last shell (`App::bg_exited`), and
/// the footer indicator that opens one needs a shell to light. Only the
/// public `open_background_view` can reach it — so that is how it is driven
/// here.
#[test]
fn the_empty_manager_only_offers_to_close() {
    let mut app = App::new();
    app.bg_started("bash_1", "ping x.com", None, true, None);
    app.bg_exited("bash_1", Some(0), false);
    app.open_background_view();
    let texts: Vec<String> = background_view_lines(&app, 60)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert_eq!(texts[1], "  Background");
    assert_eq!(texts[3], "  No background shells running");
    assert_eq!(texts[5], "  Esc to close");
    assert!(
        !texts.iter().any(|l| l.contains("x to stop")),
        "nothing to stop in the empty state: {texts:?}"
    );
}

#[test]
fn both_pages_hug_their_frame() {
    // The title straight under the opening rule, the key hints straight
    // over the closing one — on the list, its empty state, and a shell's
    // details.
    let mut list = App::new();
    list.bg_started("bash_1", "ping x.com", None, true, None);
    list.open_background_view();
    let mut details = App::new();
    details.bg_started("bash_1", "ping x.com", None, true, None);
    details.bg_output("bash_1", "64 bytes from x.com\n");
    details.open_background_view();
    details.background_view = Some(BackgroundView::Details {
        id: "bash_1".to_string(),
    });
    let mut empty = App::new();
    empty.bg_started("bash_1", "ping x.com", None, true, None);
    empty.bg_exited("bash_1", Some(0), false);
    empty.open_background_view();
    for (what, app) in [
        ("the shell list", list),
        ("a shell's details", details),
        ("the empty list", empty),
    ] {
        assert_frame_hugs_content(what, &background_view_lines(&app, 60));
    }
}

#[test]
fn details_of_a_vanished_shell_fall_back_to_the_list() {
    let mut app = App::new();
    app.bg_started("bash_1", "ping x.com", None, true, None);
    // A Details view pointing at an unknown id renders the list instead
    // (bg_exited retargets, so this is the defensive path).
    app.background_view = Some(BackgroundView::Details {
        id: "ghost".to_string(),
    });
    let texts: Vec<String> = background_view_lines(&app, 60).iter().map(plain).collect();
    assert!(texts.iter().any(|l| l.contains("Background")));
    assert!(!texts.iter().any(|l| l.contains("Shell details")));
}

#[test]
fn both_page_titles_wear_the_menus_title_dress() {
    // The band is a walk like `/hooks` and `/mcp`, whose every level
    // headlines in the pages' one title dress — the row that answers "where
    // am I?". `Background` and `Shell details` are this walk's two levels.
    let mut app = App::new();
    app.bg_started("bash_1", "ping x.com", None, true, None);
    app.open_background_view();
    let list = background_view_lines(&app, 60);
    app.background_view = Some(BackgroundView::Details {
        id: "bash_1".to_string(),
    });
    let details = background_view_lines(&app, 60);
    for (lines, title) in [(&list, "Background"), (&details, "Shell details")] {
        assert_eq!(plain(&lines[1]).trim(), title);
        assert!(
            wears_the_title_dress(&lines[1]),
            "{title} wears the title dress the other menus' titles do"
        );
    }
}

#[test]
fn the_launcher_column_and_selection_follow_the_shells() {
    let mut app = App::new();
    app.bg_started("a", "echo 世界", None, false, None);
    app.bg_started("b", "cargo test", None, true, None);
    app.bg_started(
        "c",
        "npm run dev",
        None,
        true,
        Some(crate::background::BgOrigin {
            agent_id: "agent_1".into(),
            agent_type: "explore".into(),
        }),
    );
    app.background_view = Some(BackgroundView::List { selected: 1 });
    with_theme(crate::app::Theme::Latte, || {
        let lines = background_view_lines(&app, 60);
        let mut starts = Vec::new();
        for (row, who) in lines[4..7]
            .iter()
            .zip(["You", "Main agent", "explore agent"])
        {
            let text = plain(row);
            starts.push(cols(
                text.strip_suffix(who).unwrap_or_else(|| panic!("{text:?}")),
            ));
            assert_eq!(row.spans.last().unwrap().style.fg, Some(model_meta_color()));
        }
        assert_eq!(
            starts, [18; 3],
            "align three spaces past the widest command"
        );
        let mut buf = buffer(60, lines.len() as u16);
        render_live(buf.area, &mut buf, &app);
        assert_eq!(buf[(4, 4)].fg, model_id_color());
        assert_eq!(buf[(2, 5)].fg, model_selected_color());
        assert_eq!(buf[(4, 5)].fg, model_selected_color());
        assert!(buf[(4, 5)].modifier.contains(Modifier::BOLD));
        assert!(!cursor_visible(&app));
        assert_eq!(cursor_position(buf.area, &app), (2, 5));
    });
}

#[test]
fn the_list_centres_its_window_and_keeps_the_command_at_narrow_widths() {
    let mut app = App::new();
    for i in 0..10 {
        app.bg_started(
            &format!("b{i}"),
            &format!("sh scripts/build-世界\n--target {i}"),
            None,
            true,
            None,
        );
    }
    app.background_view = Some(BackgroundView::List { selected: 5 });
    let lines: Vec<_> = background_view_lines(&app, 20).iter().map(plain).collect();
    assert_eq!(lines[6], "  ❯ sh scri…target 5");
    assert_eq!(lines[9], "    (6/10)");
    assert_eq!(lines[lines.len() - 2], "  Esc to close");
    assert!(
        lines
            .iter()
            .all(|line| cols(line) <= 20 && !line.contains('\n'))
    );
    let wide = background_view_lines(&app, 80);
    assert!(plain(&wide[6]).contains("build-世界 --target 5"));
}

fn user_shell() -> App {
    let mut app = App::new();
    app.bg_started("ping", "ping -c 50 google.com", None, false, None);
    app.open_background_view();
    app
}

#[test]
fn a_silent_shell_takes_one_output_row_and_offers_only_relevant_keys() {
    let mut app = user_shell();
    let list = background_view_lines(&app, 80);
    assert_eq!(
        plain(&list[list.len() - 2]),
        "  Enter to view · x to stop · Esc to close"
    );
    app.background_view = Some(BackgroundView::Details { id: "ping".into() });
    let lines = background_view_lines(&app, 80);
    assert_eq!(plain(&lines[2]), "  Running… · 0s · Started by you");
    assert_eq!(
        lines
            .iter()
            .filter(|line| plain(line).contains('│'))
            .count(),
        1
    );
    assert!(
        lines
            .iter()
            .any(|line| plain(line).contains("Waiting for output…"))
    );
    let area = Rect::new(0, 0, 80, lines.len() as u16);
    assert_eq!(cursor_position(area, &app).1, area.height - 2);
    app.bg_output("ping", "first\n");
    let first = background_view_lines(&app, 80);
    assert_eq!(first.len(), lines.len());
    assert!(first.iter().any(|line| plain(line).contains(" 1 line ")));
    assert!(!first.iter().any(|line| plain(line).contains("Waiting")));
    app.bg_output("ping", "second\n");
    assert_eq!(background_view_lines(&app, 80).len(), lines.len() + 1);
}

#[test]
fn long_live_rows_keep_their_source_and_measurement_inside_the_box() {
    let mut app = user_shell();
    app.bg_output(
        "ping",
        "64 bytes from host (2404:6800:4017:809::200e): icmp_seq=18 ttl=115 time=12.3 ms\n",
    );
    app.bg_output("ping", "世界👩‍💻世界👩‍💻世界👩‍💻世界👩‍💻世界👩‍💻世界👩‍💻世界👩‍💻世界👩‍💻\n");
    app.background_view = Some(BackgroundView::Details { id: "ping".into() });
    for width in 12..=100 {
        let lines = background_view_lines(&app, width);
        for line in &lines {
            let text = plain(line);
            assert!(cols(&text) <= usize::from(width), "{width}: {text:?}");
            if text.trim_start().starts_with(['╭', '│', '╰']) {
                assert_eq!(cols(&text), usize::from(width) - 2);
            }
        }
        if width == 60 {
            let ping = plain(&lines[7]);
            assert!(
                ping.starts_with("  │ 64 bytes from host")
                    && ping.contains('…')
                    && ping.ends_with("time=12.3 ms │"),
                "{ping}"
            );
        }
        if width == 42 {
            assert_eq!(
                plain(&lines[lines.len() - 2]),
                "  ← to go back · x to stop · Esc to close"
            );
        }
    }
}
