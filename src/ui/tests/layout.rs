//! Live-region geometry: height, re-pin, and the cursor seat
//! (`docs/architecture/design.md`).

use super::*;

/// The `/login` key step's whole page: top rule, prompt, where the key is
/// saved, gap, input, gap, hint, bottom rule — pinned here so a builder change
/// that adds or drops a row fails a height test (`key_onboarding_lines`).
const LOGIN_KEY_ROWS: u16 = 8;
use crate::hooks::{HooksFile, HooksOverview};
use crate::ui::layout::live_layout;
use crate::ui::theme::{
    GAP_ROWS, HOOKS_DETAIL_HINT, INPUT_CHROME_ROWS, LIVE_MIN_HEIGHT, MCP_LIST_HINT,
    MCP_SERVER_HINT, MENU_MAX_ROWS, MODEL_INDENT, STATUS_GAP_ROWS, STATUS_ROWS,
};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[test]
fn preview_rows_reports_the_injected_stream_preview_height() {
    // Only the boundary's StreamRender knows the multi-row preview's height,
    // so it injects the count (`set_stream_preview_rows`, the
    // set_status_times pattern) and `preview_rows` reserves it — 1 (the
    // single-row preview) until a draw injects otherwise, 0 when idle.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("| a | b |\n|---|---|\n| 1 | 2 |");
    assert_eq!(preview_rows(&app, 40), 1, "default: the single-row preview");
    app.set_stream_preview_rows(5);
    assert_eq!(preview_rows(&app, 40), 5, "the injected height is reserved");
    app.finish_stream();
    app.end_turn(1);
    assert_eq!(
        preview_rows(&app, 40),
        0,
        "idle reserves nothing, however stale the injected count"
    );
}

#[test]
fn stream_preview_max_rows_leaves_room_for_the_chrome() {
    // The cap the boundary passes to `preview`: the screen minus everything
    // else the live region owes — here the preview's own gap, the status line
    // and its gap, and the box.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("hi");
    assert_eq!(
        stream_preview_max_rows(&app, 40, 24),
        usize::from(24 - GAP_ROWS - STATUS_ROWS - STATUS_GAP_ROWS - LIVE_MIN_HEIGHT)
    );
    // A terminal too small to hold the chrome at all previews nothing rather
    // than reserving rows it does not have.
    assert_eq!(stream_preview_max_rows(&app, 40, 4), 0);
}

#[test]
fn cursor_sits_after_the_prompt_and_input() {
    // Idle (the only time the cursor shows): the box fills the area, so on a
    // 40x4 area the text row sits at row 1, flush-left (no side border).
    // Empty input → cursor right after "❯ ".
    let mut app = App::new();
    assert_eq!(cursor_position(Rect::new(0, 0, 40, 4), &app), (2, 1));
    app.input = TextArea::from_text("hi");
    assert_eq!(cursor_position(Rect::new(0, 0, 40, 4), &app), (4, 1));
}

#[test]
fn a_window_too_narrow_for_the_text_keeps_the_caret_at_its_edge() {
    let mut app = App::new();
    app.on_paste("界");
    for width in 1..=5 {
        let area = Rect::new(5, 9, width, 3);
        assert_eq!(cursor_position(area, &app), (area.right() - 1, 10));
    }
}

// --- growing input box: height + re-pin geometry ---

#[test]
fn live_height_is_minimal_for_short_input() {
    // Idle, empty or one-line input → a one-row box framed by two rules
    // (no preview strip) = LIVE_MIN_HEIGHT (3).
    assert_eq!(LIVE_MIN_HEIGHT, 3);
    assert_eq!(
        live_height(&TextArea::from_text(""), 40, 24, false, 0, 0, 0, 0, 0, 0, 0),
        LIVE_MIN_HEIGHT
    );
    assert_eq!(
        live_height(
            &TextArea::from_text("hi"),
            40,
            24,
            false,
            0,
            0,
            0,
            0,
            0,
            0,
            0
        ),
        LIVE_MIN_HEIGHT
    );
}

#[test]
fn live_height_adds_the_streaming_strip_above_the_box() {
    // While streaming, the live region gains a preview row, a blank gap row,
    // the live status row, and a blank gap below it (1 preview + GAP_ROWS
    // + STATUS_ROWS + STATUS_GAP_ROWS = 4) above whatever the idle box would be.
    for input in ["", "hi", "a\nb\nc"] {
        let ta = TextArea::from_text(input);
        assert_eq!(
            live_height(&ta, 40, 24, true, 1, 0, 0, 0, 0, 0, 0),
            live_height(&ta, 40, 24, false, 0, 0, 0, 0, 0, 0, 0) + 4,
            "streaming adds the preview + gap + status + gap rows for {input:?}"
        );
    }
}

#[test]
fn live_height_grows_one_row_per_wrapped_input_line() {
    // Idle, three explicit lines → the box has three text rows, so the live
    // region is 2 (two rules) + 3 = 5 rows tall.
    assert_eq!(
        live_height(
            &TextArea::from_text("a\nb\nc"),
            40,
            24,
            false,
            0,
            0,
            0,
            0,
            0,
            0,
            0
        ),
        5
    );
}

#[test]
fn live_height_grows_when_a_long_line_soft_wraps() {
    // No explicit newline: a line longer than the field width wraps and the
    // box still grows. field width = 10 - 2 (the prompt) - 1 (the caret's
    // column, docs/input/textarea.md) = 7, so 16 columns take three rows → 5.
    assert_eq!(
        live_height(
            &TextArea::from_text("abcdefghijklmnop"),
            10,
            24,
            false,
            0,
            0,
            0,
            0,
            0,
            0,
            0
        ),
        5
    );
}

#[test]
fn live_height_is_clamped_to_the_terminal_height() {
    let many = TextArea::from_text(&"a\n".repeat(50));
    assert_eq!(
        live_height(&many, 40, 10, false, 0, 0, 0, 0, 0, 0, 0),
        10,
        "never taller than the screen"
    );
}

#[test]
fn repin_keeps_the_box_top_anchored_growing_downward() {
    // Room below: grow in place, top fixed, no scroll, nothing to clear.
    assert_eq!(
        repin(3, 4, 6, 24),
        Repin {
            scroll_up: 0,
            top: 3,
            clear_below: 0
        }
    );
    // Unchanged height that already fits is a no-op.
    assert_eq!(
        repin(10, 5, 5, 24),
        Repin {
            scroll_up: 0,
            top: 10,
            clear_below: 0
        }
    );
}

#[test]
fn repin_clears_below_on_a_shrink_and_leaves_the_top_put() {
    // Shrinking pulls the bottom up; the two vacated rows below get blanked.
    assert_eq!(
        repin(3, 6, 4, 24),
        Repin {
            scroll_up: 0,
            top: 3,
            clear_below: 2
        }
    );
}

#[test]
fn repin_scrolls_up_only_when_the_box_overflows_the_bottom() {
    // At the bottom (top 20 + new height 6 = 26 > 24): scroll up 2 and pin.
    assert_eq!(
        repin(20, 4, 6, 24),
        Repin {
            scroll_up: 2,
            top: 18,
            clear_below: 0
        }
    );
}

#[test]
fn modal_rebuild_fires_when_a_pinned_prompt_would_seat_short_of_the_bottom() {
    // Back-to-back prompts of different heights: the tall body-capped prompt
    // (painted flush at the bottom, rows 4..40) was answered, its resolved
    // cell queued (14 pending rows), and a short prompt opened in its place —
    // the flush would seat the region at 4+14, ending at 4+14+16 = 34 of 40.
    // The scrolls that pinned it to the bottom are one-way, so that frame
    // strands the open prompt above a band of blank rows until it is
    // answered (the reported bug). The draw must purge-rebuild NOW, not wait
    // for the close.
    assert!(modal_needs_rebuild(true, false, 40, 4, 14, 16, 40));
    // …whether or not a one-way move was already noted, and equally with
    // nothing pending (the separate-frame ordering: the cell committed and
    // flushed before the next prompt opened — a pure repin shrink).
    assert!(modal_needs_rebuild(true, true, 40, 4, 14, 16, 40));
    assert!(modal_needs_rebuild(true, false, 40, 19, 0, 16, 40));
}

#[test]
fn modal_rebuild_waits_while_the_open_prompt_stays_seated_at_the_bottom() {
    // Same frame → the ordinary diff paint; taller → the ordinary repin,
    // whose scroll keeps the region flush at the bottom by itself.
    assert!(!modal_needs_rebuild(true, true, 40, 4, 0, 36, 40));
    assert!(!modal_needs_rebuild(true, true, 40, 4, 0, 39, 40));
    // A flush whose own scroll plan re-seats the region flush (4+14+25 ≥ 40)
    // needs no rebuild either — the paint lands it at the bottom.
    assert!(!modal_needs_rebuild(true, true, 40, 4, 14, 25, 40));
}

#[test]
fn modal_rebuild_skips_a_prompt_floating_above_the_bottom() {
    // A floating region (a short conversation — the painted frame never
    // reached the screen bottom) shrinks over rows that are already blank:
    // no visible gap, and skipping the rebuild keeps the user's own terminal
    // scrollback unpurged.
    assert!(!modal_needs_rebuild(true, false, 22, 2, 0, 12, 40));
    assert!(!modal_needs_rebuild(true, true, 22, 2, 0, 12, 40));
}

#[test]
fn modal_rebuild_on_close_still_follows_the_one_way_note() {
    // No prompt open: the note alone decides, exactly as before — a close
    // after a one-way move purges, an unmoved close shrinks in place.
    assert!(modal_needs_rebuild(false, true, 40, 4, 0, 8, 40));
    assert!(!modal_needs_rebuild(false, false, 22, 2, 0, 8, 40));
    // The geometry is irrelevant at the close: even a plan that reaches the
    // bottom rebuilds after the note (it stands for what already moved).
    assert!(modal_needs_rebuild(false, true, 40, 30, 0, 10, 40));
}

#[test]
fn region_is_modal_only_while_a_permission_prompt_is_open() {
    // The one inline view whose close needs the purge rebuild — its growth
    // scrolls chat into real scrollback one-way (docs/tools/permissions.md); every
    // other band/picker shrinks back over rows it never scrolled.
    let mut app = App::new();
    assert!(!region_is_modal(&app));
    app.open_permission(crate::permission::PermissionRequest {
        id: "perm_0".to_string(),
        kind: crate::permission::PermissionKind::Write,
        target: "hello.py".to_string(),
        body: "1 print(\"hi\")".to_string(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    });
    assert!(region_is_modal(&app));
}

#[test]
fn restore_cursor_row_follows_the_box_down_the_screen() {
    // Box one row above the bottom → prompt on the last row, still no gap.
    assert_eq!(restore_cursor_row(20, 3, 24), Some(23));
}

#[test]
fn restore_cursor_row_is_none_when_the_box_occupies_the_last_row() {
    // No room below (top 21 + height 3 = 24): caller scrolls up one instead.
    assert_eq!(restore_cursor_row(21, 3, 24), None);
}

#[test]
fn cursor_row_sits_on_the_rendered_prompt_row() {
    // render_live and cursor_position both derive their geometry from
    // input_box, so the hardware cursor lands on exactly the row where the
    // prompt is drawn — they cannot drift apart.
    let area = Rect::new(0, 0, 40, LIVE_MIN_HEIGHT);
    let mut app = App::new();
    app.input = TextArea::from_text("x");
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, &app);
    let (_, cy) = cursor_position(area, &app);
    let rendered: String = (0..area.width).map(|x| buf[(x, cy)].symbol()).collect();
    assert!(
        rendered.contains('❯'),
        "cursor row carries the prompt glyph"
    );
}

#[test]
fn cursor_row_sits_on_the_prompt_row_while_a_turn_streams() {
    // Codex keeps the composer focused while a task runs — typing mid-turn
    // edits the draft (Enter queues it), so the cursor must land on the
    // box's prompt row even with the streaming strip *and* a queued
    // message stacked above it, not on a strip row.
    let mut app = App::new();
    app.begin_stream();
    app.queued.push_back(batch(&["world"]));
    app.input = TextArea::from_text("x");
    let q = queued_rows(&app, 40);
    let h = live_height(&app.input, 40, 24, true, 1, 0, q, 0, 0, 0, 0);
    let area = Rect::new(0, 0, 40, h);
    let mut buf = buffer(40, h);
    render_live(area, &mut buf, &app);
    let (cx, cy) = cursor_position(area, &app);
    let rendered = row(&buf, cy, 40);
    assert!(
        rendered.starts_with("❯ x"),
        "cursor row carries the box prompt, not the strip: {rendered:?}"
    );
    assert_eq!(cx, 3, "right after the typed text");
}

#[test]
fn live_height_adds_the_command_menu_band() {
    let closed = live_height(
        &TextArea::from_text("hi"),
        40,
        24,
        false,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    );
    let open = live_height(
        &TextArea::from_text("/"),
        40,
        24,
        false,
        0,
        0,
        0,
        0,
        MENU_MAX_ROWS,
        0,
        0,
    );
    assert_eq!(open, closed + MENU_MAX_ROWS, "the menu band adds its rows");
}

#[test]
fn live_height_grows_with_the_queue() {
    let mut app = App::new();
    app.begin_stream();
    let without = live_height(&app.input, 40, 24, true, 1, 0, 0, 0, 0, 0, 0);
    app.queued.push_back(batch(&["world"]));
    let q = queued_rows(&app, 40);
    let with = live_height(&app.input, 40, 24, true, 1, 0, q, 0, 0, 0, 0);
    assert_eq!(with, without + q, "the queue grows the region by its rows");
    assert_eq!(q, 1, "one short queued message is one row");
}

#[test]
fn live_height_adds_the_footer_row() {
    let ta = TextArea::from_text("hi");
    assert_eq!(
        live_height(&ta, 40, 24, false, 0, 0, 0, 0, 0, 1, 0),
        live_height(&ta, 40, 24, false, 0, 0, 0, 0, 0, 0, 0) + 1,
        "the footer adds its row at the very bottom"
    );
}

#[test]
fn live_height_reserves_exactly_one_row_for_the_toast() {
    let mut app = App::new();
    let without = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, 0, 0);
    app.show_toast("hi", ToastKind::Info);
    let with = live_height(
        &app.input,
        60,
        24,
        false,
        0,
        0,
        0,
        toast_rows(&app),
        0,
        0,
        0,
    );
    assert_eq!(with, without + 1, "the toast adds exactly one row");
}

#[test]
fn render_pipeline_survives_extreme_terminal_sizes() {
    // codex clamps every wrap width (`.max(1)` and friends) so narrow or
    // short terminals degrade gracefully instead of panicking; this locks
    // the same property over our whole pure pipeline — the live region,
    // the cursor, the scrollback commits, the resize repaint tail, and the
    // Ctrl+O overlay — at every awkward size, wide CJK/emoji included.
    // (The terminal half of a real resize is smoke-covered: Phase 17.)
    let widths = [0u16, 1, 2, 3, 4, 5, 8, 13, 34, 80, 120];
    let heights = [1u16, 2, 3, 4, 5, 8, 12, 24, 48];
    for (state, app) in &size_sweep_apps() {
        for &w in &widths {
            for &h in &heights {
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // mirror main.rs::draw
                    let band = band_rows(app, w);
                    let lh = live_height(
                        &app.input,
                        w,
                        h,
                        strip_has_status(app),
                        preview_rows(app, w),
                        0,
                        queued_rows(app, w),
                        0,
                        band,
                        footer_rows(app, band),
                        0,
                    );
                    let area = Rect::new(0, 0, w, lh.clamp(1, h.max(1)));
                    let mut buf = Buffer::empty(area);
                    render_live(area, &mut buf, app);
                    let _ = cursor_position(area, app);
                    // mirror main.rs::repaint_conversation
                    let _ = repaint_lines(
                        &app.history,
                        w,
                        usize::from(h),
                        &PathDisplay::VERBATIM,
                        true,
                    );
                    // mirror the streaming commit path
                    if let Some(text) = app.streaming_text() {
                        let mut render = StreamRender::new();
                        let _ = render.commit(text, w);
                        let _ = render.finish(text, w);
                    }
                    // mirror the Ctrl+O overlay
                    let screen = Rect::new(0, 0, w, h);
                    let mut overlay = Buffer::empty(screen);
                    render_tool_view(screen, &mut overlay, app, &transcript_page(app, w));
                    let _ = tool_view_max_scroll(app, w, h);
                }));
                assert!(
                    run.is_ok(),
                    "render pipeline panicked: state={state} width={w} height={h}"
                );
            }
        }
    }
}

#[test]
fn the_search_cursor_clamps_inside_a_narrow_terminal() {
    let app = searching(&["git status"], "a very very long query indeed");
    let h = live_height(&app.input, 20, 24, false, 0, 0, 0, 0, 0, 1, 0);
    let area = Rect::new(0, 0, 20, h);
    let (x, _) = cursor_position(area, &app);
    assert!(x < 20, "clamped inside the width (codex clamps the same)");
}

#[test]
fn a_long_history_search_keeps_its_end_at_the_caret() {
    // Ctrl+R's row under the box: a query longer than it ran past the edge,
    // the caret pinned in the last column.
    for (what, history) in [("a match", LONG_TEXT), ("no match", "git status")] {
        let app = searching(&[history], LONG_TEXT);
        for width in [24_u16, 40, 87] {
            let (field, x) = painted_caret_row(&app, width);
            let before: String = field.chars().take(usize::from(x)).collect();
            assert!(
                before.ends_with("89"),
                "{what} at {width}: the caret at {x}: {field:?}"
            );
            assert!(x + 1 < width, "{what} at {width}: {field:?}");
        }
    }
}

/// The row the caret stands on in the live region of a `width`-column
/// terminal, and its column there.
fn painted_caret_row(app: &App, width: u16) -> (String, u16) {
    let area = Rect::new(0, 0, width, 40);
    let mut buf = buffer(width, area.height);
    render_live(area, &mut buf, app);
    let (x, y) = cursor_position(area, app);
    (row(&buf, y, width), x)
}

#[test]
fn every_search_line_keeps_the_end_of_a_long_query_at_its_caret() {
    // `/model` and `/skills` scrolled a query wider than its row. The others
    // cut it at the terminal's edge, with the caret on the last character
    // that fitted and everything typed after it out of sight.
    type Open = fn(&mut App);
    let pickers: [(&str, Open); 6] = [
        ("/model", |app| {
            app.open_model_picker("x");
            app.set_models(three_models());
        }),
        ("/settings", App::open_settings),
        ("/theme", App::open_theme_picker),
        ("/mascot", App::open_mascot_picker),
        ("/spinner", App::open_spinner_picker),
        ("/plugins", |app| {
            app.open_plugins_menu(true, crate::plugins::PluginCatalog::default());
        }),
    ];
    for (what, open) in pickers {
        let mut app = App::new();
        open(&mut app);
        type_into(&mut app, LONG_TEXT);
        assert_field_ends_at_its_caret(what, &app, "-6789");
    }
    for (what, mut app) in [
        ("/login's providers", login_app_provider()),
        ("/login's subscriptions", login_app_subscription()),
    ] {
        type_into(&mut app, LONG_TEXT);
        assert_field_ends_at_its_caret(what, &app, "-6789");
    }
}

/// Every field the app takes text in, empty, on the page it belongs to. A
/// new one joins this list.
fn empty_fields() -> Vec<(&'static str, App)> {
    use super::{ask_view, login_view, mcp_view, permission_view, secrets_view};
    use crate::app::{GoalPage, PluginsPage, TokenAsk};
    use crate::permission::PermissionKind;
    use KeyCode::{Char, Enter, Tab};

    let opened = |open: fn(&mut App)| {
        let mut app = App::new();
        open(&mut app);
        app
    };
    let press = |mut app: App, keys: &[KeyCode]| {
        for &code in keys {
            app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        }
        app
    };
    let asked = |question, key| {
        let mut app = App::new();
        ask_view::open(&mut app, vec![question]);
        press(app, &[Char(key)])
    };
    let mut token = login_view::login_app_server("lmstudio");
    login_view::server_mut(&mut token).token_for = Some(TokenAsk {
        host: "gpu-box".into(),
        reason: "It wants an API token.".into(),
    });
    let client = || mcp_view::client_form_app(&mcp_view::client_request());
    let write = permission_view::request(PermissionKind::Write, "hello.py", "+hi");
    vec![
        ("the message", App::new()),
        ("a goal", opened(|app| app.goal_page = Some(GoalPage::Edit))),
        (
            "Ctrl+R",
            opened(|app| {
                app.on_key(KeyEvent::new(Char('r'), KeyModifiers::CONTROL));
            }),
        ),
        (
            "/model",
            opened(|app| {
                app.open_model_picker("x");
                app.set_models(three_models());
            }),
        ),
        ("/settings", opened(App::open_settings)),
        (
            "/skills",
            opened(|app| {
                app.open_skills_menu(Vec::new(), Default::default(), true, Vec::new());
            }),
        ),
        ("/theme", opened(App::open_theme_picker)),
        ("/mascot", opened(App::open_mascot_picker)),
        ("/spinner", opened(App::open_spinner_picker)),
        (
            "/plugins",
            opened(|app| app.open_plugins_menu(true, Default::default())),
        ),
        (
            "a marketplace",
            opened(|app| {
                app.open_plugins_menu(true, Default::default());
                app.plugins_menu.as_mut().expect("open").page = PluginsPage::Add;
            }),
        ),
        ("/login's accounts", login_app_subscription()),
        ("/login's providers", login_app_provider()),
        ("/login's servers", login_view::login_app_local()),
        ("an API key", login_view::login_app_key()),
        ("an address", login_view::login_app_server("lmstudio")),
        ("an access token", token),
        (
            "/logout",
            opened(|app| app.open_logout(Vec::new(), "~/.alter-zero/.env")),
        ),
        (
            "a redirect URL",
            press(mcp_view::mcp_app(), &[Enter, Enter]),
        ),
        ("an OAuth client's id", client()),
        ("an OAuth client's next field", press(client(), &[Tab])),
        ("an OAuth client's last field", press(client(), &[Tab, Tab])),
        (
            "a secret's name",
            press(secrets_view::form_with("", ""), &[Tab, Tab]),
        ),
        ("a secret's value", secrets_view::form_with("KEY", "")),
        (
            "a secret's context",
            press(secrets_view::form_with("KEY", ""), &[Tab]),
        ),
        ("an answer", asked(ask_view::coffee_question(), '4')),
        ("a note", asked(ask_view::preview_question(), 'n')),
        ("feedback", press(permission_view::app_with(write), &[Tab])),
    ]
}

#[test]
fn every_field_keeps_its_caret_off_the_edge() {
    // The row that is exactly full is the one that goes wrong, so the text
    // goes in a character at a time (`docs/input/textarea.md` *The edge of
    // the field*). Under 26 columns a note has no room beside its preview.
    let widths = [26_u16, 40, 87];
    for (what, mut app) in empty_fields() {
        for (i, c) in LONG_TEXT.char_indices() {
            app.on_paste(&c.to_string());
            assert!(cursor_visible(&app), "{what} is typed into");
            for width in widths {
                let (x, _) = cursor_position(Rect::new(0, 0, width, 40), &app);
                assert!(x + 1 < width, "{what} at {width}, {} typed", i + 1);
            }
        }
        for width in widths {
            let (field, x) = painted_caret_row(&app, width);
            let under = field.chars().nth(usize::from(x));
            assert_eq!(under, Some(' '), "{what} at {width}: {field:?}");
        }
    }
}

#[test]
fn all_failed_picker_height_covers_each_error_row() {
    let mut app = App::new();
    app.open_model_picker("x");
    let load = |id: &str, name: &str| crate::app::ProviderLoad {
        id: id.into(),
        name: name.into(),
        source: String::new(),
        listed_at: None,
        models: Vec::new(),
        fetch: true,
    };
    app.begin_model_round(vec![
        load("openrouter", "OpenRouter"),
        load("a0_venice", "Agent Zero API"),
    ]);
    app.finish_model_fetch("openrouter", Err("HTTP 500".into()), 0);
    app.finish_model_fetch("a0_venice", Err("HTTP 401".into()), 0);
    // The placeholder page's chrome — rule, title, subtitle, gap, search,
    // gap, gap, hint, rule (9) — plus two error rows.
    assert_eq!(model_picker_height(&app, 74, 40), Some(11));
}

#[test]
fn model_picker_height_covers_the_chrome_plus_list() {
    let mut app = App::new();
    app.open_model_picker("a");
    app.set_models(three_models());
    // 12 chrome rows + 3 list rows.
    assert_eq!(model_picker_height(&app, 74, 40), Some(15));
    // A terminal shorter than the page gets the rung that fits it
    // (`compact_page`): on 8 rows, the 7-row page without the overflow pair.
    assert_eq!(model_picker_height(&app, 74, 8), Some(7));
    // A placeholder state (still loading — no models) drops the counter +
    // name detail rows: 9 collapsed chrome + 1 placeholder row = 10.
    app.open_model_picker("a");
    assert_eq!(model_picker_height(&app, 74, 40), Some(10));
    // None when the picker is closed.
    app.close_model_picker();
    assert_eq!(model_picker_height(&app, 74, 40), None);
}

#[test]
fn key_onboarding_height_covers_both_steps() {
    let mut app = login_app_provider();
    // Provider step: 10 chrome (the title and where a key is saved
    // included) + 2 provider rows.
    assert_eq!(key_onboarding_height(&app, 74, 40), Some(12));
    // Clamped to the terminal height.
    assert_eq!(key_onboarding_height(&app, 74, 6), Some(6));
    // Key step: a fixed height.
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::Key;
    onboarding.chosen = Some(0);
    assert_eq!(key_onboarding_height(&app, 74, 40), Some(LOGIN_KEY_ROWS));
    // None when closed.
    app.close_key_onboarding();
    assert_eq!(key_onboarding_height(&app, 74, 40), None);
}

#[test]
fn the_model_picker_reserves_the_running_tool_strip_above_it() {
    // The user report: opening `/model` mid-turn hid the spinner status line
    // and the running tool's live cell — the picker took the *whole* region,
    // though it only ever replaces the composer. It now follows the ↓ manager
    // band's rule (docs/tools/background.md): the strip keeps its rows above the
    // picker's own frame.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "Bash",
        "for i in $(seq 1 100); do echo $i; sleep 1; done",
        None,
    );
    app.open_model_picker("a");
    app.set_models(three_models());
    let preview = preview_rows(&app, 74);
    assert!(preview > 0, "the running tool previews mid-turn");
    let strip = preview + GAP_ROWS + STATUS_ROWS + STATUS_GAP_ROWS;
    // 12 chrome rows + 3 list rows, over the strip.
    assert_eq!(
        model_picker_height(&app, 74, 40),
        Some(strip + 15),
        "the picker keeps the streaming strip above its own frame"
    );
    // A queued follow-up and a toast ride the strip too — the same rows the
    // composer path reserves.
    app.queued.push_back(batch(&["and then this"]));
    app.show_toast("Switched model to kimi-k3", ToastKind::Info);
    let extra = queued_rows(&app, 74) + toast_rows(&app);
    assert!(extra > 0);
    assert_eq!(model_picker_height(&app, 74, 40), Some(strip + extra + 15));
    // Clamped to the terminal height like every region.
    assert_eq!(model_picker_height(&app, 74, 8), Some(8));
    // Idle again (turn over, tool resolved, toast/queue gone), the picker is
    // alone — the old geometry, no stray strip rows.
    app.queued.clear();
    app.clear_toast();
    app.end_tool("done", true);
    app.finish_stream();
    app.end_turn(1);
    assert_eq!(model_picker_height(&app, 74, 40), Some(15));
}

#[test]
fn the_login_flow_reserves_the_strip_above_it() {
    // `/login` opens mid-turn for the same reason `/model` does, so it keeps
    // the same strip above itself — here a streaming reply's preview row.
    let mut app = login_app_provider();
    app.begin_stream();
    app.push_chunk("let me look that up");
    let preview = preview_rows(&app, 74);
    assert_eq!(preview, 1, "a streaming reply previews its last row");
    let strip = preview + GAP_ROWS + STATUS_ROWS + STATUS_GAP_ROWS;
    // Provider step: 10 chrome + 2 provider rows, over the strip.
    assert_eq!(key_onboarding_height(&app, 74, 40), Some(strip + 12));
    // The key step is a fixed height — over the same strip.
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::Key;
    onboarding.chosen = Some(0);
    assert_eq!(
        key_onboarding_height(&app, 74, 40),
        Some(strip + LOGIN_KEY_ROWS)
    );
    // Clamped to the terminal height like every region.
    assert_eq!(key_onboarding_height(&app, 74, 6), Some(6));
    // Idle, the flow is alone.
    app.finish_stream();
    app.end_turn(1);
    assert_eq!(key_onboarding_height(&app, 74, 40), Some(LOGIN_KEY_ROWS));
}

#[test]
fn a_squeezed_region_keeps_the_picker_whole_and_drops_strip_rows() {
    // The band's rule for a terminal too short to fit both: the view the user
    // is typing into keeps its full height and the strip above it is squeezed
    // (the `Length`/`Min(0)` split in `view_split`) — never the other way
    // round, which would cut the picker's search line off the bottom.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "sleep 100", None);
    app.open_model_picker("a");
    app.set_models(three_models());
    let picker = 15; // 12 chrome + 3 list rows
    let search_row = 4; // rule, title, subtitle, gap, then the search line
    let term = 16; // shorter than the strip (4) + picker (15) would want…
    app.queued.push_back(batch(&["a queued follow-up"]));
    assert!(
        model_picker_height(&app, 60, 40).unwrap() > term,
        "the unclamped region really is taller than this terminal"
    );
    let h = model_picker_height(&app, 60, term).unwrap();
    assert_eq!(h, term, "clamped to the terminal");
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let rows: Vec<String> = (0..h).map(|y| row(&buf, y, 60)).collect();
    assert!(
        rows[usize::from(h - picker)].starts_with('─'),
        "the picker's top rule sits {picker} rows up from the bottom: {rows:?}"
    );
    assert!(
        rows[usize::from(h - picker) + search_row].contains('❯'),
        "…so its search line is on screen: {rows:?}"
    );
    assert!(
        rows.last().unwrap().starts_with('─'),
        "…and its bottom rule is the region's last row: {rows:?}"
    );
}

#[test]
fn a_squeezed_pickers_strip_drops_preview_rows_not_the_status_line() {
    // The other half of that squeeze: what the strip does with the rows it
    // was left. A tall forming table asked for all of them and the status
    // line — painted below the preview slot — fell off the bottom of its own
    // strip. `render_strip_above` fits the preview into the rows `view_split`
    // actually left, the same order `preview_budget` enforces in the
    // composer's region (docs/rendering/table-streaming.md).
    let mut app = forming_table(30);
    app.set_status_times(Duration::from_secs(9), None);
    app.open_model_picker("a");
    app.set_models(three_models());
    let (width, term) = (60u16, 20u16);
    let h = model_picker_height(&app, width, term).unwrap();
    assert_eq!(h, term, "the region really is clamped to the terminal");
    let mut buf = buffer(width, h);
    let preview: Vec<Line<'static>> = (0..30)
        .map(|i| Line::from(format!("table row {i}")))
        .collect();
    app.set_stream_preview_rows(30);
    render_live_with_preview(buf.area, &mut buf, &app, Some(&preview));
    let rows: Vec<String> = (0..h).map(|y| row(&buf, y, width)).collect();
    assert!(
        rows.iter().any(|r| r.contains("Hatching…")),
        "the turn's status line survives the squeeze: {rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.contains("table row 29")),
        "…and the preview tail-follows into what is left: {rows:?}"
    );
}

#[test]
fn live_height_saturates_instead_of_overflowing_u16() {
    // A recalled multi-megabyte paste (tens of thousands of wrapped rows)
    // plus the same text queued mid-turn used to overflow the u16 row sum
    // and panic in dev builds (overflow checks on).
    let input = TextArea::from_text(&"x".repeat(170_000));
    let h = live_height(&input, 10, 24, true, 0, 0, 60_000, 0, 0, 1, 0);
    assert_eq!(h, 24, "clamped to the terminal height");
}

#[test]
fn the_manager_list_shows_title_count_rows_and_hints() {
    let mut app = App::new();
    for (i, cmd) in [
        "ping -c 100 x.com",
        "ping -c 100 facebook.com",
        "ping -c 100 google.com",
    ]
    .iter()
    .enumerate()
    {
        app.bg_started(&format!("bash_{}", i + 1), cmd, None, true, None);
    }
    app.open_background_view();
    let texts: Vec<String> = background_view_lines(&app, 74)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert_eq!(texts[0], "─".repeat(74), "top rule");
    assert_eq!(texts[1], "  Background");
    assert_eq!(texts[2], "  3 active shells");
    assert_eq!(texts[3], "");
    assert_eq!(texts[4], "  ❯ ping -c 100 x.com (running)");
    assert_eq!(texts[5], "    ping -c 100 facebook.com (running)");
    assert_eq!(texts[6], "    ping -c 100 google.com (running)");
    assert_eq!(texts[7], "");
    assert_eq!(
        texts[8],
        "  ↑/↓ to select · Enter to view · x to stop · Esc to close"
    );
    assert_eq!(texts[9], "─".repeat(74), "bottom rule");
    assert_eq!(texts.len(), 10);
    // The height helper reserves exactly the painted rows.
    assert_eq!(background_view_height(&app, 74, 40), Some(10));
}

#[test]
fn the_manager_details_page_shows_fields_and_the_output_box() {
    let mut app = App::new();
    app.bg_started("bash_1", "ping -c 120 x.com", None, true, None);
    for i in 1..=12 {
        app.bg_output("bash_1", &format!("64 bytes from x.com seq={i}\n"));
    }
    app.set_background_runtime("bash_1", Duration::from_secs(3));
    app.background_view = Some(BackgroundView::Details {
        id: "bash_1".to_string(),
    });
    let texts: Vec<String> = background_view_lines(&app, 74)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert_eq!(texts[1], "  Shell details");
    assert_eq!(texts[3], "  Status:   running");
    assert_eq!(texts[4], "  Runtime:  3s");
    assert_eq!(texts[5], "  Command:  ping -c 120 x.com");
    assert_eq!(texts[7], "  Output:");
    assert!(texts[8].starts_with("  ╭") && texts[8].ends_with('╮'));
    // The box tails the LAST rows: seq=3..=12 fill its 10 interior rows.
    assert!(
        texts[9].contains("seq=3"),
        "tails the newest lines: {texts:?}"
    );
    assert!(texts[18].contains("seq=12"));
    assert!(texts[19].starts_with("  ╰") && texts[19].ends_with('╯'));
    assert_eq!(texts[20], "  Showing 10 lines");
    assert_eq!(texts[21], "");
    assert_eq!(
        texts[22],
        "  ← to go back · Esc/Enter/Space to close · x to stop"
    );
    assert_eq!(texts[23], "─".repeat(74), "the hints close the page");
    assert_eq!(
        background_view_height(&app, 74, 40),
        Some(texts.len() as u16)
    );
}

#[test]
fn the_details_page_humanizes_the_runtime_and_wraps_the_command() {
    // The user-report fixes (docs/tools/background.md): a long-lived shell's
    // Runtime reads `2m 3s` (never a bare `123s`), and a long command WRAPS
    // under the value column instead of truncating away — the height helper
    // counting the wrapped rows at the real width.
    let mut app = App::new();
    let long_cmd = "for i in $(seq 1 100); do echo tick $i; sleep 1; done \
                    && echo all done at the end";
    app.bg_started("b1", long_cmd, None, true, None);
    app.set_background_runtime("b1", Duration::from_secs(123));
    app.background_view = Some(BackgroundView::Details {
        id: "b1".to_string(),
    });
    let texts: Vec<String> = background_view_lines(&app, 60)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert!(texts.iter().any(|t| t == "  Runtime:  2m 3s"), "{texts:?}");
    let cmd_row = texts
        .iter()
        .position(|t| t.starts_with("  Command:  for i in"))
        .expect("the command field leads its first row");
    assert!(
        texts[cmd_row + 1].starts_with("            "),
        "continuations align under the value column: {:?}",
        texts[cmd_row + 1]
    );
    let joined: String = texts.join(" ");
    assert!(
        joined.contains("all done at the end"),
        "the tail of the command survives — nothing truncated: {texts:?}"
    );
    assert_eq!(
        background_view_height(&app, 60, 40),
        Some(texts.len() as u16),
        "the reserved height counts the wrapped rows"
    );
}

#[test]
fn the_details_page_names_a_subagent_launcher() {
    // A shell a subagent launched shows where it came from — the `From:`
    // field (docs/agents/agent-tool.md).
    let mut app = App::new();
    app.bg_started(
        "b1",
        "sleep 60",
        None,
        true,
        Some(crate::background::BgOrigin {
            agent_id: "a1".into(),
            agent_type: "general-purpose".into(),
        }),
    );
    app.background_view = Some(BackgroundView::Details {
        id: "b1".to_string(),
    });
    let texts: Vec<String> = background_view_lines(&app, 74)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert!(
        texts
            .iter()
            .any(|t| t == "  From:     general-purpose agent"),
        "{texts:?}"
    );
}

#[test]
fn the_manager_band_reserves_the_running_tool_strip_above_it() {
    // The user report (docs/tools/background.md): opening the ↓ manager while a
    // foreground tool ran swallowed its live cell — the band replaced the
    // whole region, streaming strip included. The reserved height now keeps
    // the strip's rows (the running cell + gap + status + gap) above the
    // band's own lines, exactly what the composer path reserves.
    let mut app = App::new();
    app.bg_started("bash_1", "sleep 100", None, true, None);
    app.begin_stream();
    app.start_tool(
        "Bash",
        "for i in $(seq 1 100); do echo $i; sleep 1; done",
        None,
    );
    app.open_background_view();
    let band = background_view_lines(&app, 74).len() as u16;
    let preview = preview_rows(&app, 74);
    assert!(preview > 0, "the running tool previews mid-turn");
    let strip = preview + GAP_ROWS + STATUS_ROWS + STATUS_GAP_ROWS;
    assert_eq!(
        background_view_height(&app, 74, 40),
        Some(strip + band),
        "the band keeps the streaming strip above its own lines"
    );
    // Clamped to the terminal height like every region.
    assert_eq!(background_view_height(&app, 74, 8), Some(8));
    // Idle again (turn over, tool resolved), the band is alone — the old
    // geometry, no stray strip rows.
    app.end_tool("done", true);
    app.finish_stream();
    app.end_turn(1);
    assert_eq!(background_view_height(&app, 74, 40), Some(band));
}

// --- terminal-size sweep ---

/// Mixed-width stress text: prose, wide CJK, emoji, and an unbreakable
/// over-long token, so the sweep hits every wrap branch.
const SWEEP_TEXT: &str = "The quick brown fox 世界你好 mixes wide CJK with \
    emoji 🎉🎊 and averyveryverylongunbreakabletokenthatmusthardbreak too.";

/// One busy `App` per live-region feature, so the sweep exercises every
/// width-dependent render path on top of a shared finished history
/// (messages, a tool call, a summary, the session footer).
fn size_sweep_apps() -> Vec<(&'static str, App)> {
    let base = || {
        let mut app = App::new();
        app.set_session_info("dummy_model_name", "~/repo/some/longish/path");
        app.record_user_message("first message with CJK 世界 and emoji 🎉");
        app.record_system_message("help text\nwith a second line");
        app.begin_stream();
        app.push_chunk("text before the tool call. ");
        app.start_tool("read_file", "src/app.rs with a long argument string", None);
        app.end_tool(SWEEP_TEXT, true);
        app.push_chunk(SWEEP_TEXT);
        app.finish_stream();
        app.end_turn(3);
        app
    };
    let streaming = || {
        let mut app = base();
        app.begin_stream();
        app.push_chunk(SWEEP_TEXT);
        app.set_status_times(Duration::from_secs(7), None);
        app
    };
    let tool = {
        let mut app = base();
        app.begin_stream();
        app.push_chunk("before tool ");
        app.start_tool("write_file", SWEEP_TEXT, None);
        app.set_status_times(Duration::from_secs(7), Some(Duration::from_secs(2)));
        app
    };
    let queued = {
        let mut app = streaming();
        app.queued.push_back(batch(&["queued one with CJK 世界"]));
        app
    };
    let menu = {
        let mut app = base();
        app.input = TextArea::from_text("/");
        app.command_menu = Some(crate::app::CommandMenu { selected: 0 });
        app
    };
    let shortcuts = {
        let mut app = base();
        app.shortcuts_open = true;
        app
    };
    let draft = {
        let mut app = base();
        app.input = TextArea::from_text(&format!("{SWEEP_TEXT}\n{SWEEP_TEXT}"));
        app
    };
    let file_picker = {
        // An open `@` picker whose query matches characters deep enough in
        // a long mixed-width path that tiny widths truncate past them, so
        // `file_menu_row`'s truncate + match-span grouping is swept too. The
        // band works out what to bold from the query, which matches the long
        // path at bytes 0, 1, 2, 23, 26, 42, 52 and 57 — `s`, `r`, `c`, `世`,
        // `界`, `🎉`, `a` and `l`, the last five past a narrow truncation —
        // while the composer keeps a plain `@src`, as the sweep always had.
        let long = "src/some/deeply/nested/世界 with spaces/🎉emoji/averylongfilename.rs";
        let mut app = base();
        app.input = TextArea::from_text("@src");
        app.file_search = Some(FileSearch {
            selected: 0,
            query: "src世界🎉al".into(),
            matches: vec![
                FileMatch {
                    path: "src/app.rs".into(),
                    score: 10,
                },
                FileMatch {
                    path: long.into(),
                    score: 5,
                },
            ],
            waiting: false,
            truncated: false,
        });
        app
    };
    vec![
        ("idle", base()),
        ("streaming", streaming()),
        ("tool", tool),
        ("queued", queued),
        ("menu", menu),
        ("shortcuts", shortcuts),
        ("draft", draft),
        ("file_picker", file_picker),
    ]
}

/// An `/mcp` server page whose `Command:` wraps over far more rows than the
/// terminals used here, so its action rows — and the `❯` the hidden cursor
/// seats on — sit at the bottom-anchored page's end.
fn tall_mcp_server_app() -> App {
    let mut app = App::new();
    app.open_mcp_menu(vec![crate::mcp::McpServerSnapshot {
        name: "fixture".to_string(),
        scope: crate::mcp::McpScope::User,
        config_path: "~/.alter-zero/mcp.json".to_string(),
        config: crate::mcp::McpServerConfig::Stdio {
            command: "npx".to_string(),
            args: (0..60).map(|i| format!("--flag-{i}")).collect(),
            env: Default::default(),
            cwd: None,
        },
        status: crate::mcp::McpServerStatus::Connected,
        auth: None,
        identity: None,
        excluded: Vec::new(),
        kept_client: None,
        prompts: Vec::new(),
        prompts_error: None,
        tools: Vec::new(),
    }]);
    app.mcp_menu.as_mut().unwrap().page = crate::app::McpPage::Server;
    app
}

#[test]
fn the_menu_cursor_seat_follows_a_bottom_anchored_body() {
    // An `/mcp` server page taller than the region bottom-anchors
    // (docs/architecture/view-flow.md): the actions — and the `❯` the hidden cursor seats
    // on — sit near the page's end, inside the painted tail. The seat must
    // subtract the same skipped rows the paint does, instead of falling back
    // to the far corner because the marker's *page* row is past the region.
    let app = tall_mcp_server_app();
    let (width, height) = (60u16, 20u16);
    let lines = crate::ui::mcp_view_lines(&app, width);
    let skip = lines.len() - usize::from(height);
    assert!(skip > 0, "the review overflows the region");
    let marker_at = lines
        .iter()
        .position(|l| {
            l.spans
                .iter()
                .any(|s| s.content.as_ref() == crate::ui::theme::HOOKS_MARKER)
        })
        .expect("an action row carries the ❯");
    assert!(marker_at >= skip, "the marker sits inside the painted tail");
    let area = Rect::new(0, 0, width, height);
    let (x, y) = cursor_position(area, &app);
    assert_eq!(
        (x, y),
        (2, (marker_at - skip) as u16),
        "the seat lands on the painted ❯ row"
    );
}

#[test]
fn a_marker_less_menu_page_seats_the_cursor_after_its_closing_hint() {
    // `/mcp` with nothing configured lists no rows, so there is no `❯` for
    // the hidden cursor to seat on — and the fallback used to be the far
    // corner: the last cell of the bottom rule, where a kitty cursor
    // animation flew to nowhere on every open (the reported bug). The
    // overlays' rule applies instead (`overlay_cursor_seat` — Ctrl+O,
    // Ctrl+D, `/resume`): the cell just past the page's last **text**, the
    // closing hint, never the framing rule under it.
    let width = 76u16;
    let mut app = App::new();
    app.open_mcp_menu(vec![]);
    let height = crate::ui::mcp_menu_height(&app, width, 60).unwrap();
    let mut buf = buffer(width, height);
    render_mcp_menu(buf.area, &mut buf, &app);
    assert!(
        (0..height).all(|y| !row(&buf, y, width).trim_start().starts_with('❯')),
        "the empty list wears no marker"
    );
    let hint_row = (0..height)
        .find(|&y| row(&buf, y, width).contains(MCP_LIST_HINT))
        .expect("the closing hint row");
    assert!(
        row(&buf, height - 1, width).starts_with('─'),
        "the bottom rule closes the page"
    );
    let after_hint = (cols(MODEL_INDENT) + cols(MCP_LIST_HINT)) as u16;
    assert_eq!(
        cursor_position(buf.area, &app),
        (after_hint, hint_row),
        "the seat is the cell just past the hint, not the rule's corner"
    );

    // A `/hooks` event with nothing configured is the same marker-less
    // shape — its empty-state page closes on the bare Esc hint — same seat.
    let mut app = App::new();
    app.open_hooks_menu(HooksOverview::from_file(&HooksFile::default()), None, true);
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)); // the first event
    let height = crate::ui::hooks_menu_height(&app, width, 60).unwrap();
    let mut buf = buffer(width, height);
    render_hooks_menu(buf.area, &mut buf, &app);
    assert!(
        (0..height).all(|y| !row(&buf, y, width).trim_start().starts_with('❯')),
        "nothing configured, nothing highlighted"
    );
    let hint_row = (0..height)
        .find(|&y| row(&buf, y, width).contains(HOOKS_DETAIL_HINT))
        .expect("the hookless page closes on its Esc hint");
    let after_hint = (cols(MODEL_INDENT) + cols(HOOKS_DETAIL_HINT)) as u16;
    assert_eq!(cursor_position(buf.area, &app), (after_hint, hint_row));
}

#[test]
fn a_menu_whose_marker_scrolled_off_seats_on_the_painted_hint_before_the_corner() {
    // The bottom anchor can scroll the highlighted `❯` into the flowed top
    // while the closing hint still paints: the seat then takes the hint —
    // the marker-less rule, one fallback for both cases — and only a region
    // too short to paint even the hint keeps the far corner.
    let app = tall_mcp_server_app();
    let width = 60u16;
    let lines = crate::ui::mcp_view_lines(&app, width);
    let marker_at = lines
        .iter()
        .position(|l| {
            l.spans
                .iter()
                .any(|s| s.content.as_ref() == crate::ui::theme::HOOKS_MARKER)
        })
        .expect("an action row carries the ❯");
    let hint_at = lines
        .iter()
        .rposition(|l| plain(l).contains(MCP_SERVER_HINT))
        .expect("the closing hint row");
    assert!(marker_at < hint_at, "the actions sit above the hint");
    // A region holding exactly the hint and what follows it: the `❯` is in
    // the flowed top, the hint is the painted body's first row.
    let height = u16::try_from(lines.len() - hint_at).unwrap();
    let area = Rect::new(0, 0, width, height);
    let after_hint = (cols(MODEL_INDENT) + cols(MCP_SERVER_HINT)) as u16;
    assert_eq!(
        cursor_position(area, &app),
        (after_hint, 0),
        "the painted hint, not the corner"
    );
    // Only the bottom rule on screen: nothing left to seat on but the corner.
    let area = Rect::new(0, 0, width, 1);
    assert_eq!(
        cursor_position(area, &app),
        (width - 1, 0),
        "the corner is the last resort"
    );
}

// --- the overlay cursor seat (Ctrl+O / Ctrl+D, docs/rendering/tool-view-performance.md) ---

#[test]
fn overlay_cursor_seat_sits_just_after_the_last_glyph() {
    // The overlays never *show* the cursor, but a terminal with a cursor-move
    // animation still animates toward wherever it is seated — and a
    // full-screen cell paint used to leave it at the blank bottom-right
    // corner. The seat is the cell just past the frame's last non-blank
    // glyph, so the jump lands on text.
    let mut buf = buffer(20, 4);
    buf.set_string(0, 0, "title", Style::default());
    buf.set_string(0, 2, " q/esc to quit", Style::default());
    assert_eq!(overlay_cursor_seat(&buf), (14, 2));
}

#[test]
fn overlay_cursor_seat_clamps_inside_the_frame() {
    // A row that runs to the edge keeps the seat on its last column…
    let mut buf = buffer(6, 2);
    buf.set_string(0, 1, "abcdef", Style::default());
    assert_eq!(overlay_cursor_seat(&buf), (5, 1));
    // …and an empty frame parks it at the origin.
    assert_eq!(overlay_cursor_seat(&buffer(6, 2)), (0, 0));
}

#[test]
fn overlay_cursor_seat_steps_over_a_wide_glyph() {
    // A trailing emoji covers two columns; the seat lands after both, never
    // on the shadow cell.
    let mut buf = buffer(10, 1);
    buf.set_string(0, 0, "a🔥", Style::default());
    assert_eq!(overlay_cursor_seat(&buf), (3, 0));
}

#[test]
fn the_transcript_overlay_seats_the_cursor_after_its_quit_hint() {
    // The Ctrl+O pager's last text is the closing " q/esc/ctrl+o to quit"
    // hint — the seat sits right after "quit" (the user-visible fix: the
    // cursor animation jumps into that text, not to nowhere).
    let app = App::new();
    let area = Rect::new(0, 0, 60, 12);
    let mut buf = Buffer::empty(area);
    let page = transcript_page(&app, 60);
    render_tool_view(area, &mut buf, &app, &page);
    let (x, y) = overlay_cursor_seat(&buf);
    let hint = " q/esc/ctrl+o to quit";
    assert!(
        row(&buf, y, 60).starts_with(hint),
        "the seat row is the closing hint: {:?}",
        row(&buf, y, 60)
    );
    assert_eq!(usize::from(x), hint.len(), "the seat sits right after it");
}

#[test]
fn the_context_overlay_seats_the_cursor_after_its_quit_hint() {
    // Ctrl+D is the pager's sibling: same chrome, its own closing hint —
    // which also carries the Tab page-flip hint, Tab being the classifier
    // page's only discovery affordance (`docs/tools/permissions.md`).
    let app = App::new();
    let area = Rect::new(0, 0, 60, 12);
    let mut buf = Buffer::empty(area);
    render_context_view(area, &mut buf, &app, &context_body(&app, 60));
    let (x, y) = overlay_cursor_seat(&buf);
    let hint = " q/esc/ctrl+d to quit   tab for classifier context";
    assert_eq!(
        row(&buf, y, 60).trim_end(),
        hint,
        "the seat row is the closing hint"
    );
    assert_eq!(usize::from(x), hint.len(), "the seat sits right after it");
}

// --- the preview slot yields: the composer is never squeezed out
// (docs/rendering/table-streaming.md "The preview slot is budgeted") ---

/// A streaming turn whose frontier previews `rows` tall — a forming table,
/// the shape the reported bug needs.
fn forming_table(rows: u16) -> App {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("| a | b |\n|---|---|\n| 1 | 2 |");
    app.set_stream_preview_rows(rows);
    app
}

#[test]
fn the_preview_budget_pays_the_band_before_the_preview() {
    // The reported bug: the cap the boundary hands `StreamRender::preview`
    // counted a FIXED chrome allowance, so it always spent the region's whole
    // slack on the forming table. Opening the palette then asked for rows the
    // terminal did not have and the box was squeezed out. The budget is what
    // the region has left once every other row it owes is paid — so the
    // palette's rows come off it.
    let mut app = forming_table(30);
    let (width, height) = (51, 24);
    let bare = preview_budget(&app, width, height);
    app.input = TextArea::from_text("/");
    app.command_menu = Some(crate::app::CommandMenu { selected: 0 });
    let band = band_rows(&app, width);
    assert!(band > 0, "the palette is open");
    assert_eq!(
        preview_budget(&app, width, height),
        bare - band,
        "every band row comes off the preview's budget"
    );
    assert_eq!(
        stream_preview_max_rows(&app, width, height),
        usize::from(preview_budget(&app, width, height)),
        "the boundary's cap IS the budget — it never renders rows the strip \
         cannot reserve"
    );
}

#[test]
fn a_forming_table_under_the_palette_keeps_the_composer() {
    // End to end over the pure geometry: a tall forming table with the
    // palette open on a small terminal. Pre-fix the region's rows all went to
    // the strip — `input.height == 0`, the textarea gone from the screen
    // until the turn ended — and the palette was clipped short too.
    let mut app = forming_table(30);
    let (width, height) = (51u16, 24u16);
    app.input = TextArea::from_text("/");
    app.command_menu = Some(crate::app::CommandMenu { selected: 0 });
    let band = band_rows(&app, width);
    let footer = footer_rows(&app, band);
    let preview = fitted_preview_rows(&app, width, height);
    let region = live_height(
        &app.input,
        width,
        height,
        strip_has_status(&app),
        preview,
        task_rows(&app, width),
        queued_rows(&app, width),
        toast_rows(&app),
        band,
        footer,
        agent_list_rows(&app),
    );
    let [strip, input, band_area, _, _] = live_layout(
        Rect::new(0, 0, width, region),
        strip_has_status(&app),
        preview,
        task_rows(&app, width),
        queued_rows(&app, width),
        toast_rows(&app),
        band,
        footer,
        agent_list_rows(&app),
    );
    assert_eq!(
        input.height,
        INPUT_CHROME_ROWS + 1,
        "the box keeps its two rules and its text row"
    );
    assert_eq!(
        band_area.height, band,
        "the palette shows every row it built"
    );
    assert!(preview > 0, "the table still previews: {preview}");
    assert_eq!(
        strip.height,
        preview + GAP_ROWS + STATUS_ROWS + STATUS_GAP_ROWS,
        "the strip took exactly the rows left over"
    );
    assert_eq!(
        strip.height + input.height + band_area.height,
        height,
        "and the region fills the terminal"
    );
}

#[test]
fn a_tall_tool_queue_yields_to_the_composer_too() {
    // The same class with no table in sight: a big parallel batch previews
    // every call's cell (`preview_tool_lines`, uncapped — only the boundary's
    // streaming cap ever bounded a preview). On a small terminal that walked
    // the box off the screen exactly as the forming table did.
    let mut app = verbose_app();
    app.begin_stream();
    let batch: Vec<crate::stream::ToolCallSummary> = (1..=9)
        .map(|i| crate::stream::ToolCallSummary {
            name: "Bash".to_string(),
            args: format!("sleep {i}"),
        })
        .collect();
    app.start_tool_batch(&batch);
    let (width, height) = (51u16, 24u16);
    let want = preview_rows(&app, width);
    assert!(
        want > height,
        "the batch really does want more rows than the terminal has: {want}"
    );
    let preview = fitted_preview_rows(&app, width, height);
    let [_, input, _, _, _] = live_layout(
        Rect::new(0, 0, width, height),
        strip_has_status(&app),
        preview,
        0,
        0,
        0,
        0,
        footer_rows(&app, 0),
        0,
    );
    assert_eq!(
        input.height,
        INPUT_CHROME_ROWS + 1,
        "the box survives a batch taller than the screen"
    );
}

#[test]
fn live_layout_never_evicts_the_box() {
    // The backstop under the budget: whatever the chrome asks for, the box
    // keeps its floor (`LIVE_MIN_HEIGHT`) whenever the region has the rows —
    // a palette taller than a tiny terminal used to take them all.
    for height in LIVE_MIN_HEIGHT..24 {
        // A frame asking for far more than any of these terminals has: a
        // 40-row preview over a 3-row checklist and 5 queued rows, a toast, an
        // 8-row band, the footer, and a two-agent roster.
        let [strip, input, band, footer, agent] =
            live_layout(Rect::new(0, 0, 51, height), true, 40, 3, 5, 1, 8, 1, 2);
        assert_eq!(
            input.height, LIVE_MIN_HEIGHT,
            "the box keeps its floor at height {height}"
        );
        assert_eq!(
            strip.height + input.height + band.height + footer.height + agent.height,
            height,
            "and the rows still add up at height {height}"
        );
    }
}
