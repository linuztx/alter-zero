//! The footer row, the toast, and the queued-message rows
//! (`docs/screen/footer.md`, `docs/screen/toast.md`, `docs/input/queue.md`).

use super::*;
use crate::app::Theme;
use crate::ui::footer::queued_builds;
use crate::ui::layout::live_layout;
use crate::ui::layout::strip_rows;
use crate::ui::palette::{palette, with_theme};
use crate::ui::theme::{
    FOOTER_BRANCH_SEPARATOR, FOOTER_CWD_MARK, FOOTER_GAUGE_CELLS, FOOTER_GAUGE_EMPTY,
    FOOTER_GAUGE_FILLED, FOOTER_INDENT, FOOTER_MODE_MARK, FOOTER_MODEL_MARK, FOOTER_ROWS,
    SEARCH_PROMPT, context_usage_full_color, context_usage_warn_color, error_color,
    footer_branch_color, footer_color, footer_cwd_color, footer_focus_bg, footer_focus_fg,
    footer_gauge_fill_color, footer_mode_color, footer_model_color, footer_qualifier_color,
    search_query_color, shell_mode_color, status_thinking_color, toast_color, toast_error_color,
};
use crate::ui::wrap::cols;

// --- live-region layout: single source of truth ---

#[test]
fn live_layout_splits_the_area_into_the_strip_box_band_and_footer() {
    // The strip takes its rows (preview + gap while streaming, none when
    // idle); the band takes its fixed rows below the box; the footer the
    // very last rows; the input box takes everything left — the four always
    // tile the whole area, at the minimum height and beyond, streaming or
    // not, band open or closed, footer shown or not.
    for streaming in [false, true] {
        // 0 = no preview; 1 = a single-row preview; 2 = a running backend
        // tool's multi-row cell (wrapped header + `⎿ Running…`).
        for preview_rows in [0u16, 1, 2] {
            for band_rows in [0, 3] {
                // None, an occupant's one row alone, and the session's two.
                for footer_rows in [0, 1, FOOTER_ROWS] {
                    // The smallest height still fits the tallest strip (a
                    // 2-row preview cell → 2 + gap + status + gap = 5) +
                    // the box (LIVE_MIN_HEIGHT) + band (3) + footer (2) = 13.
                    // Below that the split holds the box's floor back and the
                    // strip gives way instead — `live_layout_never_evicts_the_box`.
                    for h in [LIVE_MIN_HEIGHT + 10, LIVE_MIN_HEIGHT + 11, 24] {
                        let [strip, input, band, footer, _] = live_layout(
                            Rect::new(0, 0, 40, h),
                            streaming,
                            preview_rows,
                            0,
                            0,
                            0,
                            band_rows,
                            footer_rows,
                            0,
                        );
                        assert_eq!(
                            strip.height + input.height + band.height + footer.height,
                            h,
                            "sub-areas tile the area"
                        );
                        assert_eq!(strip.height, strip_rows(streaming, preview_rows, 0));
                        assert_eq!(band.height, band_rows);
                        assert_eq!(footer.height, footer_rows);
                        assert!(input.height >= LIVE_MIN_HEIGHT, "the box keeps its floor");
                    }
                }
            }
        }
    }
}

// --- the permission-mode segment (docs/tools/permissions.md) ---

#[test]
fn the_footer_pins_the_permission_mode_at_the_workspace_rows_right_edge() {
    // The mode gets its own zone flush at the workspace row's right edge —
    // the transcript separator's right-aligned percentage, not another
    // segment — so however long the cwd and branch grow, truncation eats
    // the left content and never the one segment with a safety meaning.
    // With permissions disabled (no mode injected) the row keeps its
    // shape: nothing asks, so a mode would be a lie.
    let mut app = App::new();
    app.set_session_info("kimi-k3", "~/Codes/rust/project/alter-zero");
    let text = plain(&footer_workspace_line(&app, 120));
    assert!(
        !text.contains("manual"),
        "no mode injected → no segment: {text}"
    );
    app.set_permission_mode(Some(crate::permission::PermissionMode::Manual));
    assert!(
        !plain(&footer_model_line(&app, 120)).contains("manual"),
        "the mode sits under the gauge, not beside the model"
    );
    let line = footer_workspace_line(&app, 120);
    let text = plain(&line);
    assert!(
        text.starts_with("  ▸ ~/Codes/rust/project/alter-zero"),
        "the left chain keeps its shape: {text}"
    );
    assert!(text.ends_with("manual"), "{text}");
    assert_eq!(cols(&text), 120, "flush at the right edge: {text:?}");
    // Manual asks before everything, so it needs no signal: dim, like the
    // separators (only master is coloured — see below).
    let mode_span = line.spans.last().expect("the mode span");
    assert_eq!(mode_span.content, "manual");
    assert_eq!(mode_span.style.fg, Some(footer_color()));
    // Every mode of the Shift+Tab cycle renders its label there — auto and
    // master included (docs/tools/permissions.md).
    for (mode, label) in [
        (crate::permission::PermissionMode::Edit, "edit"),
        (crate::permission::PermissionMode::Auto, "auto"),
        (crate::permission::PermissionMode::Master, "master"),
    ] {
        app.set_permission_mode(Some(mode));
        let text = plain(&footer_workspace_line(&app, 120));
        assert!(text.ends_with(label), "{text}");
        assert_eq!(cols(&text), 120);
    }
}

#[test]
fn each_permission_mode_warms_with_what_it_runs_unasked() {
    // docs/tools/permissions.md: the more a mode lets the agent do without asking,
    // the warmer its label — manual (asks before everything) dim with the
    // rest of the row, edit (file changes unasked) the theme's link blue,
    // auto (the classifier approves commands) the caution amber, master
    // (asks nothing) the error red, Claude Code's bypass-permissions dress.
    use crate::permission::PermissionMode;
    let mut app = App::new();
    app.set_session_info("kimi-k3", "~/x");
    for (mode, color) in [
        (PermissionMode::Manual, footer_color()),
        (PermissionMode::Edit, palette().link),
        (PermissionMode::Auto, palette().warning),
        (PermissionMode::Master, error_color()),
    ] {
        app.set_permission_mode(Some(mode));
        let line = footer_workspace_line(&app, 80);
        let span = line.spans.last().expect("the mode span");
        assert_eq!(span.content, mode.label());
        assert_eq!(span.style.fg, Some(color), "{mode:?}");
    }
    // Every theme paints the four apart, so the mode reads at a glance.
    let modes = [
        PermissionMode::Manual,
        PermissionMode::Edit,
        PermissionMode::Auto,
        PermissionMode::Master,
    ];
    for theme in Theme::ALL {
        with_theme(theme, || {
            for (i, a) in modes.iter().enumerate() {
                for b in &modes[i + 1..] {
                    assert_ne!(
                        footer_mode_color(*a),
                        footer_mode_color(*b),
                        "{theme:?}: {a:?} and {b:?} share a colour"
                    );
                }
            }
        });
    }
}

#[test]
fn every_permission_mode_leads_with_the_mode_mark() {
    // `⏵⏵` says a permission mode follows, as ` ⎇ ` says a branch does: every
    // mode leads with it, manual included, one space before the name and in
    // the mode's own colour, so the segment reads as the mode whichever it
    // is, and the colour says how much runs unasked.
    use crate::permission::PermissionMode;
    assert_eq!(FOOTER_MODE_MARK, "⏵⏵");
    assert_eq!(cols(FOOTER_MODE_MARK), 2, "a column a triangle");
    let mut app = with_session();
    for mode in [
        PermissionMode::Manual,
        PermissionMode::Edit,
        PermissionMode::Auto,
        PermissionMode::Master,
    ] {
        app.set_permission_mode(Some(mode));
        let line = footer_workspace_line(&app, 60);
        let text = plain(&line);
        let pinned = format!("  {FOOTER_MODE_MARK} {}", mode.label());
        assert!(text.ends_with(&pinned), "{mode:?}: {text}");
        assert_eq!(cols(&text), 60, "flush at the right edge: {text:?}");
        let mark = line
            .spans
            .iter()
            .find(|span| span.content.contains(FOOTER_MODE_MARK))
            .unwrap_or_else(|| panic!("{mode:?}: the mark's span in {line:?}"));
        assert_eq!(
            mark.style.fg,
            Some(footer_mode_color(mode)),
            "{mode:?}: the mark wears the mode's colour"
        );
    }
}

#[test]
fn a_narrow_footer_truncates_the_left_content_never_the_mode() {
    // The reservation comes off the left chain's budget, so the cwd gets the
    // `…` cut — in its middle, keeping its root and the directory the
    // session is in — while the right-edge mode survives whole, a gap still
    // between them.
    let mut app = App::new();
    app.set_session_info(
        "a-rather-long-model-name",
        "~/a/deeply/nested/working/directory",
    );
    app.set_permission_mode(Some(crate::permission::PermissionMode::Edit));
    let text = plain(&footer_workspace_line(&app, 32));
    assert_eq!(cols(&text), 32, "{text:?}");
    assert!(
        text.ends_with(&format!("  {FOOTER_MODE_MARK} edit")),
        "the mode survives whole, its mark too: {text}"
    );
    assert!(
        text.starts_with("  ▸ ~/a/deep…/directory  "),
        "the path gave way in its middle: {text}"
    );
}

// --- the git branch on the workspace row (docs/screen/footer.md) ---

#[test]
fn the_workspace_row_names_the_branch_after_the_cwd() {
    // `{cwd} ⎇ {branch}`: the branch the checkout is on follows the path it
    // is checked out at, the `⎇` and the branch dim like the row's other
    // punctuation, behind the directory's bold blue name — and no branch
    // (outside a checkout, a detached HEAD) leaves the cwd alone, with no
    // dangling mark.
    let mut app = with_session();
    assert_eq!(plain(&footer_workspace_line(&app, 60)), "  ▸ ~/alter-zero");
    app.set_git_branch(Some("feat/two-row-footer".to_string()));
    let line = footer_workspace_line(&app, 60);
    assert_eq!(plain(&line), "  ▸ ~/alter-zero ⎇ feat/two-row-footer");
    assert_eq!(FOOTER_BRANCH_SEPARATOR, " ⎇ ");
    let span = |text: &str| {
        line.spans
            .iter()
            .find(|span| span.content == text)
            .unwrap_or_else(|| panic!("the {text:?} span: {line:?}"))
            .style
            .fg
    };
    assert_eq!(span("alter-zero"), Some(footer_cwd_color()));
    assert_eq!(span(FOOTER_BRANCH_SEPARATOR), Some(footer_color()));
    assert_eq!(span("feat/two-row-footer"), Some(footer_branch_color()));
    assert_eq!(footer_branch_color(), footer_color());
    app.set_git_branch(None);
    assert_eq!(plain(&footer_workspace_line(&app, 60)), "  ▸ ~/alter-zero");
}

/// The workspace row's spans after the indent and the `▸ `, each as its
/// text, colour and whether it is bold.
fn path_dress(line: &Line<'_>) -> Vec<(String, Option<Color>, bool)> {
    use ratatui::style::Modifier;
    line.spans
        .iter()
        .skip(3)
        .map(|span| {
            let bold = span.style.add_modifier.contains(Modifier::BOLD);
            (span.content.to_string(), span.style.fg, bold)
        })
        .collect()
}

#[test]
fn the_path_dims_its_parent_folders_and_bolds_its_name_in_the_link_blue() {
    // `▸ ~/Codes/rust/alter-zero ⎇ main`: the parent folders are context,
    // dim like the row's punctuation; the directory's name, the part the
    // eye looks for, is bold in the link blue, which the `▸` before it
    // wears too; the branch is dim like the `⎇` (docs/screen/footer.md
    // *Colour*). Green and red stay the colours of how something ended.
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/Codes/rust/alter-zero");
    app.set_git_branch(Some("main".to_string()));
    for theme in Theme::ALL {
        with_theme(theme, || {
            let line = footer_workspace_line(&app, 80);
            assert_eq!(plain(&line), "  ▸ ~/Codes/rust/alter-zero ⎇ main");
            let (link, dim) = (palette().link, footer_color());
            assert_eq!(line.spans[1].content, FOOTER_CWD_MARK, "{theme:?}");
            assert_eq!(line.spans[1].style.fg, Some(link), "{theme:?}");
            assert_eq!(
                path_dress(&line),
                [
                    ("~/Codes/rust/".to_string(), Some(dim), false),
                    ("alter-zero".to_string(), Some(link), true),
                    (FOOTER_BRANCH_SEPARATOR.to_string(), Some(dim), false),
                    ("main".to_string(), Some(dim), false),
                ],
                "{theme:?}"
            );
            assert_ne!(link, dim, "{theme:?}: the name stands out");
            assert_ne!(link, palette().success, "{theme:?}: green is an ending");
            assert_ne!(link, palette().error, "{theme:?}: red is an ending");
        });
    }
}

#[test]
fn a_cut_path_keeps_its_cut_dim_and_its_name_bold_and_blue() {
    // Cut in its middle, the path gives up the folders between its root and
    // its name: the `…` and what is left of them stay dim, the name bold and
    // blue. A cut that reaches into the name leaves its `…` dim all the same.
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/Codes/rust/alter-zero");
    app.set_git_branch(Some("main".to_string()));
    let (link, dim) = (palette().link, footer_color());
    let line = footer_workspace_line(&app, 30);
    assert_eq!(plain(&line), "  ▸ ~/Codes…/alter-zero ⎇ main");
    assert_eq!(
        path_dress(&line)[..2],
        [
            ("~/Codes…/".to_string(), Some(dim), false),
            ("alter-zero".to_string(), Some(link), true),
        ]
    );
    let line = footer_workspace_line(&app, 17);
    assert_eq!(plain(&line), "  ▸ …-zero ⎇ main");
    assert_eq!(
        path_dress(&line)[..2],
        [
            ("…".to_string(), Some(dim), false),
            ("-zero".to_string(), Some(link), true),
        ]
    );
}

#[test]
fn a_path_with_no_parent_folder_is_all_name() {
    // Home itself, the root and a folder at the root: what follows the
    // last `/` is the name, and a path that is only a name is all bold blue.
    let (link, dim) = (Some(palette().link), Some(footer_color()));
    for (cwd, dress) in [
        ("~", vec![("~", link, true)]),
        ("/", vec![("/", link, true)]),
        ("/srv", vec![("/", dim, false), ("srv", link, true)]),
    ] {
        let mut app = App::new();
        app.set_session_info("dummy_model_name", cwd);
        let line = footer_workspace_line(&app, 40);
        assert_eq!(plain(&line), format!("  ▸ {cwd}"));
        let dress: Vec<_> = dress
            .into_iter()
            .map(|(text, fg, bold)| (text.to_string(), fg, bold))
            .collect();
        assert_eq!(path_dress(&line), dress, "{cwd:?}");
    }
}

#[test]
fn the_path_splits_at_the_platforms_own_separator() {
    // `display_cwd` joins a path with the platform's separator, a `\` on
    // native Windows, so the dress splits at the last of those: the folders
    // dim on every platform. On Unix a `\` is an ordinary character of a
    // name, never a split.
    let sep = std::path::MAIN_SEPARATOR;
    let (link, dim) = (Some(palette().link), Some(footer_color()));
    let mut app = App::new();
    app.set_session_info("dummy_model_name", format!("~{sep}src{sep}alter-zero"));
    assert_eq!(
        path_dress(&footer_workspace_line(&app, 60)),
        [
            (format!("~{sep}src{sep}"), dim, false),
            ("alter-zero".to_string(), link, true)
        ]
    );
    #[cfg(unix)]
    {
        app.set_session_info("dummy_model_name", r"~/odd\name");
        assert_eq!(
            path_dress(&footer_workspace_line(&app, 60)),
            [
                ("~/".to_string(), dim, false),
                (r"odd\name".to_string(), link, true)
            ]
        );
    }
}

#[test]
fn a_mark_that_combines_with_the_last_separator_stays_on_screen() {
    // A name that opens on a combining mark (`/tmp/a/\u{301}b`) shares one
    // grapheme with the `/` before it. Split between the two, the mark would
    // open the name's span alone, and the painted row drops a zero-width
    // grapheme it can't seat: the split comes after the whole grapheme.
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "/tmp/a/\u{301}b");
    let line = footer_workspace_line(&app, 40);
    let mut buf = Buffer::empty(Rect::new(0, 0, 40, 1));
    Paragraph::new(line.clone()).render(buf.area, &mut buf);
    assert_eq!(row(&buf, 0, 40).trim_end(), "  ▸ /tmp/a/\u{301}b");
    let (link, dim) = (Some(palette().link), Some(footer_color()));
    assert_eq!(
        path_dress(&line),
        [
            ("/tmp/a/\u{301}".to_string(), dim, false),
            ("b".to_string(), link, true)
        ]
    );
}

#[test]
fn the_mode_stays_whole_beside_a_branch_too_long_for_the_row() {
    let mut app = with_session();
    app.set_git_branch(Some(
        "feature/an-extraordinarily-long-branch-name-for-a-footer".to_string(),
    ));
    app.set_permission_mode(Some(crate::permission::PermissionMode::Master));
    let text = plain(&footer_workspace_line(&app, 50));
    assert_eq!(cols(&text), 50, "{text:?}");
    assert!(
        text.ends_with(&format!("  {FOOTER_MODE_MARK} master")),
        "the mode survives whole, its mark too: {text}"
    );
    assert!(
        text.starts_with("  ▸ ~/alter-zero ⎇ feature/"),
        "the short path stays whole and the long branch gives way: {text}"
    );
    assert!(text.contains('…'), "the cut says so: {text}");
}

#[test]
fn a_narrow_workspace_row_shares_its_room_between_the_path_and_the_branch() {
    // When `{cwd} ⎇ {branch}` overflows, neither name eats the other: each
    // keeps at least half the room, the shorter one whole. Both give way in
    // their middle: the path keeps its root and its name, the branch its
    // kind of work and the suffix that sets it apart.
    let mut app = App::new();
    app.set_session_info("model", "~/Codes/rust/alter-zero");
    app.set_git_branch(Some("feat/two-row-footer".to_string()));
    // Room for 30 columns of names: the 23-column path and 19-column branch
    // can't both stay whole, so each gets 15 — half of what the mark leaves.
    let text = plain(&footer_workspace_line(&app, 37));
    assert_eq!(text, "  ▸ ~/C…/alter-zero ⎇ feat/tw…-footer");
    // A short path keeps all of itself and hands the rest to the branch.
    app.set_session_info("model", "~/x");
    let text = plain(&footer_workspace_line(&app, 32));
    assert_eq!(text, "  ▸ ~/x ⎇ feat/two-row-footer");
    let text = plain(&footer_workspace_line(&app, 22));
    assert_eq!(text, "  ▸ ~/x ⎇ feat/…footer");
    // Siblings that share a long prefix stay apart: the tail survives.
    app.set_git_branch(Some("linuztx/feature-footer-cleanup-1234".to_string()));
    let text = plain(&footer_workspace_line(&app, 27));
    assert_eq!(text, "  ▸ ~/x ⎇ linuztx/…nup-1234");
}

#[test]
fn a_cut_inside_the_directory_name_keeps_a_literal_ellipsis_bold() {
    // Only the `…` the cut inserts is dim: one the name itself holds is part
    // of the name and stays bold beside it.
    let mut app = App::new();
    app.set_session_info("model", "/ab…cdefgh");
    let (link, dim) = (Some(palette().link), Some(footer_color()));
    assert_eq!(
        path_dress(&footer_workspace_line(&app, 12)),
        [
            ("…".to_string(), dim, false),
            ("…cdefgh".to_string(), link, true),
        ]
    );
}

#[test]
fn workspace_cuts_keep_whole_graphemes_and_fit_tiny_widths() {
    // A wide name, a combining accent and a joined emoji are kept or given
    // up whole at every width, and the row is never wider than the terminal.
    let mut app = App::new();
    app.set_session_info("model", "~/projects/界");
    app.set_git_branch(Some("e\u{301}x/branch-👩‍💻".into()));
    let at = |width| plain(&footer_workspace_line(&app, width));
    assert_eq!(at(18), "  ▸ ~/…/界 ⎇ e\u{301}x…👩‍💻");
    // A wide ending takes both its columns or none.
    assert_eq!(at(15), "  ▸ …/界 ⎇ e\u{301}…👩‍💻");
    assert_eq!(at(14), "  ▸ …/界 ⎇ e\u{301}…");
    // Too narrow for the root beside the name: the name keeps what fits.
    assert_eq!(at(8), "  ▸ …/界");
    assert_eq!(at(7), "  ▸ …界");
    assert_eq!(at(5), "  ▸ …");
    assert_eq!(at(4), "  ▸ ");
    for width in 1..=40 {
        let text = at(width);
        assert!(cols(&text) <= usize::from(width), "{width}: {text:?}");
        assert!(!text.contains('👩') || text.ends_with("👩‍💻"), "{text:?}");
        assert!(
            !text.contains('x') || text.contains("e\u{301}x"),
            "{text:?}"
        );
    }
}

// --- the footer context gauge (docs/context/compact.md) ---

/// An app on `model` at `~/x` whose context holds `input` tokens of a
/// `window`-token window — what the boundary injects and the first usage
/// frame reports.
fn gauged(model: &str, input: u64, window: u64) -> App {
    let mut app = App::new();
    app.set_session_info(model, "~/x");
    app.set_context_window(Some(window));
    app.begin_stream();
    app.apply_usage(&crate::stream::TokenUsage {
        input,
        output: 10,
        cached: 0,
        cache_write: 0,
        ..crate::stream::TokenUsage::default()
    });
    app
}

#[test]
fn the_footer_shows_the_context_gauge_when_the_window_is_known() {
    // Pinned at the model row's right edge, as the mode is under it: the
    // share as a bar, then the counts and the whole percent.
    let app = gauged("some-model", 18_000, 300_000);
    let text = plain(&footer_model_line(&app, 120));
    assert!(text.ends_with("▰▱▱▱▱▱▱▱ 18k/300k (6%)"), "{text}");
    assert_eq!(cols(&text), 120, "flush at the right edge: {text:?}");
    assert!(text.starts_with("  ◆ some-model "), "{text}");
    assert!(
        !plain(&footer_workspace_line(&app, 120)).contains('%'),
        "the gauge sits beside the model, not the path"
    );
}

#[test]
fn the_footer_gauge_humanizes_the_used_tokens_beside_the_window() {
    // The numerator is the live context size, humanized like the window
    // (`1.3k/160k`) — the raw count the percentage alone hid.
    let app = gauged("deepseek-v3.2", 1_250, 160_000);
    let text = plain(&footer_model_line(&app, 120));
    assert!(text.ends_with(" 1.3k/160k (1%)"), "{text}");
}

#[test]
fn the_gauges_counts_keep_a_tenth_only_under_ten_thousand() {
    // Bare under a thousand, a tenth under ten thousand, where it is a real
    // share of the count, and whole from there: `23.7k/258.4k` reads
    // `24k/258k`. A million keeps its tenth, where the whole number would
    // misstate a window by up to half of it, and what rounds up to a thousand
    // thousands is `1M`, never `1000k` (docs/screen/footer.md).
    let counts = |used: u64, window: u64| {
        let text = plain(&footer_model_line(&gauged("kimi-k3", used, window), 120));
        let (_, counts) = text.rsplit_once("▱ ").expect("the bar's hollow end");
        counts
            .split_once(' ')
            .expect("the counts, then the percent")
            .0
            .to_string()
    };
    assert_eq!(counts(850, 475_000), "850/475k");
    assert_eq!(counts(999, 258_500), "999/259k");
    assert_eq!(counts(1_000, 999_499), "1k/999k");
    assert_eq!(counts(4_500, 475_000), "4.5k/475k");
    assert_eq!(counts(9_949, 32_768), "9.9k/33k");
    assert_eq!(counts(9_950, 32_768), "10k/33k");
    assert_eq!(counts(8_000, 8_192), "8k/8.2k");
    assert_eq!(counts(10_499, 32_768), "10k/33k");
    assert_eq!(counts(10_500, 258_400), "11k/258k");
    assert_eq!(counts(28_000, 258_400), "28k/258k");
    assert_eq!(counts(64_900, 999_500), "65k/1M");
    assert_eq!(counts(150_000, 1_048_576), "150k/1M");
    assert_eq!(counts(150_000, 1_200_000), "150k/1.2M");
}

#[test]
fn the_footer_gauge_shows_a_small_context_bare() {
    // Under a thousand the formatter stays bare (`842`), so a fresh
    // session reads `842/160k` rather than `0.8k/160k` — and a share under
    // half a percent says `<1%`, never `0%`.
    let app = gauged("deepseek-v3.2", 842, 160_000);
    let text = plain(&footer_model_line(&app, 120));
    assert!(text.ends_with(" 842/160k (1%)"), "{text}");
    let app = gauged("deepseek-v3.2", 600, 1_000_000);
    let text = plain(&footer_model_line(&app, 120));
    assert!(text.ends_with(" 600/1M (<1%)"), "{text}");
}

#[test]
fn the_footer_omits_the_gauge_without_a_window() {
    let mut app = App::new();
    app.set_session_info("some-model", "~/x");
    let text = plain(&footer_model_line(&app, 120));
    assert_eq!(text, "  ◆ some-model", "no window, no gauge: {text:?}");
}

#[test]
fn the_gauge_draws_the_share_as_a_bar_of_filled_and_empty_cells() {
    // Eight cells, the share's filled ones solid and the rest hollow — a
    // shape that reads without colour — filled in the gauge's fill ink and
    // empty in the row's dim (`docs/screen/footer.md`).
    assert_eq!(FOOTER_GAUGE_CELLS, 8);
    assert_eq!((FOOTER_GAUGE_FILLED, FOOTER_GAUGE_EMPTY), ("▰", "▱"));
    assert_eq!(cols(FOOTER_GAUGE_FILLED), 1);
    assert_eq!(cols(FOOTER_GAUGE_EMPTY), 1);
    for (input, bar) in [
        (0, "▱▱▱▱▱▱▱▱"),
        (1_000, "▰▱▱▱▱▱▱▱"),
        (50_000, "▰▰▰▰▱▱▱▱"),
        (60_000, "▰▰▰▰▰▱▱▱"),
        (99_900, "▰▰▰▰▰▰▰▱"),
        (100_000, "▰▰▰▰▰▰▰▰"),
    ] {
        let app = gauged("m", input, 100_000);
        let text = plain(&footer_model_line(&app, 80));
        assert!(text.contains(&format!("{bar} ")), "{input}: {text}");
    }
    let app = gauged("m", 50_000, 100_000);
    let line = footer_model_line(&app, 80);
    let filled = line
        .spans
        .iter()
        .find(|span| span.content == "▰▰▰▰")
        .expect("the filled cells");
    let empty = line
        .spans
        .iter()
        .find(|span| span.content == "▱▱▱▱")
        .expect("the empty cells");
    assert_eq!(
        filled.style.fg,
        Some(footer_gauge_fill_color(50_000, 100_000, None))
    );
    assert_eq!(empty.style.fg, Some(footer_color()));
}

#[test]
fn the_gauge_rests_uncoloured_and_its_fill_reads_apart_from_the_track() {
    // While there is room the gauge carries no hue — a gauge in colour is a
    // gauge saying compaction is near — yet its filled cells stand out from
    // the dim empty ones in every theme, so the bar reads at a glance.
    for theme in Theme::ALL {
        with_theme(theme, || {
            let rest = footer_gauge_fill_color(10, 100, Some(90));
            assert_ne!(rest, footer_color(), "{theme:?}");
            for hue in [
                palette().success,
                palette().warning,
                palette().error,
                palette().accent,
            ] {
                assert_ne!(rest, hue, "{theme:?}: a resting gauge wears no hue");
            }
        });
    }
}

#[test]
fn the_footer_gauge_turns_amber_then_red_as_the_window_fills() {
    // The `/context` page's share rule, shared (docs/context/context-usage.md): the
    // gauge rests on the footer's dim while there is room, turns amber from
    // 75% and red from the auto-compact threshold — so the footer itself
    // says compaction is near. The bar's filled cells warm with the words.
    for (input, color) in [
        (10_000, footer_color()),
        (80_000, context_usage_warn_color()),
        (95_000, context_usage_full_color()),
    ] {
        let app = gauged("some-model", input, 100_000);
        let line = footer_model_line(&app, 120);
        let gauge = line
            .spans
            .iter()
            .find(|s| s.content.contains('%'))
            .expect("the gauge segment");
        assert_eq!(gauge.style.fg, Some(color), "{input} of 100k: {gauge:?}");
        let filled = line
            .spans
            .iter()
            .find(|s| s.content.starts_with(FOOTER_GAUGE_FILLED))
            .expect("the bar's filled cells");
        let fill = footer_gauge_fill_color(input, 100_000, app.context_usage_threshold());
        assert_eq!(filled.style.fg, Some(fill), "{input} of 100k");
        if input >= 80_000 {
            assert_eq!(fill, color, "past 75% the bar and the words warm together");
        }
    }
}

#[test]
fn a_narrow_model_row_sheds_the_gauges_counts_then_its_bar_before_cutting_the_model() {
    // A row too narrow gives up whole clauses in a fixed order: the counts
    // first (the bar and the percent say the same share), then the bar —
    // and only once the gauge is down to its percent does the model's name
    // give way to a `…`, behind a `◆` that never does.
    let app = gauged("kimi-k3", 18_000, 300_000);
    let at = |width: u16| plain(&footer_model_line(&app, width));
    assert_eq!(at(35), "  ◆ kimi-k3  ▰▱▱▱▱▱▱▱ 18k/300k (6%)");
    assert_eq!(at(34), format!("  ◆ kimi-k3{}▰▱▱▱▱▱▱▱ 6%", " ".repeat(12)));
    assert_eq!(at(24), "  ◆ kimi-k3  ▰▱▱▱▱▱▱▱ 6%");
    assert_eq!(at(23), format!("  ◆ kimi-k3{}6%", " ".repeat(10)));
    assert_eq!(at(15), "  ◆ kimi-k3  6%");
    assert_eq!(at(14), "  ◆ kimi-…  6%");
    for width in 1..40 {
        assert!(
            cols(&at(width)) <= usize::from(width),
            "{width}: {:?}",
            at(width)
        );
    }
}

#[test]
fn an_agent_session_view_gauges_that_agents_own_context() {
    // The reported bug (docs/agents/agent-context-gauge.md): inside a subagent's
    // session view the footer read `23.7k/1M` — the LEAD's context — under a
    // roster row saying the agent itself was at 64.9k. The gauge follows the
    // screen: the viewed agent's own context, against its window.
    let mut app = App::new();
    app.set_session_info("kimi-k3", "~");
    app.set_context_window(Some(1_000_000));
    app.begin_stream();
    app.apply_usage(&crate::stream::TokenUsage {
        input: 23_700,
        output: 700,
        ..crate::stream::TokenUsage::default()
    });
    app.start_agent_group(
        false,
        &[spec("a1", "Look up linuztx GitHub profile", false)],
    );
    app.apply_agent_event(
        "a1",
        &crate::stream::StreamEvent::Usage(crate::stream::TokenUsage {
            input: 64_900,
            output: 900,
            ..crate::stream::TokenUsage::default()
        }),
    );
    let main = plain(&footer_model_line(&app, 120));
    assert!(main.ends_with(" 24k/1M (2%)"), "{main}");
    app.set_agent_context_window(Some(1_000_000));
    app.open_agent_view("a1");
    let view = plain(&footer_model_line(&app, 120));
    assert!(view.ends_with(" 65k/1M (6%)"), "the agent's own: {view}");
    assert!(!view.contains("24k"), "never the lead's: {view}");
    // Back in the main view the lead's gauge is back.
    app.close_agent_view();
    let back = plain(&footer_model_line(&app, 120));
    assert!(back.ends_with(" 24k/1M (2%)"), "{back}");
}

#[test]
fn an_agent_pinned_to_another_model_names_it_in_its_views_footer() {
    // A type whose definition pins `model:` runs on that model
    // (`docs/agents/subagents.md`), so its view's footer names it; an inheriting
    // type keeps the session's name.
    // The session's thinking mode goes with the session's model: the launch
    // drops it beside the model it replaces, so the footer must not claim it.
    use crate::llm::{ReasoningEffort, ReasoningSupport, ThinkingMode};
    let mut app = App::new();
    app.set_session_info("kimi-k3", "~");
    app.set_thinking(Some((
        ReasoningSupport {
            efforts: vec![ReasoningEffort::Medium],
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        },
        ThinkingMode::Effort(ReasoningEffort::Medium),
    )));
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Review the diff", false)]);
    app.set_agent_model(Some("deepseek-v3.2".to_string()));
    app.open_agent_view("a1");
    let view_line = footer_model_line(&app, 120);
    let pinned = view_line
        .spans
        .iter()
        .find(|s| s.content == "deepseek-v3.2")
        .expect("the pinned model's span");
    assert_eq!(
        pinned.style.fg,
        Some(footer_model_color()),
        "the pinned model wears the model colour"
    );
    let view = plain(&view_line);
    assert_eq!(view, "  ◆ deepseek-v3.2", "{view}");
    assert!(
        !view.contains("medium"),
        "no mode beside a pinned model: {view}"
    );
    app.set_agent_model(None);
    let inherit = plain(&footer_model_line(&app, 120));
    assert_eq!(inherit, "  ◆ kimi-k3 medium", "{inherit}");
    // The workspace row is the session's whoever is on screen: an agent
    // works in the session's checkout.
    assert_eq!(plain(&footer_workspace_line(&app, 120)), "  ▸ ~");
}

// --- message queue (docs/input/queue.md) ---

#[test]
fn steered_messages_show_above_the_box_until_the_turn_takes_them() {
    // A message handed to the running turn reads exactly like a queued one —
    // it is pending either way; what differs is which turn it belongs to.
    let mut app = App::new();
    app.steered.push_back("also check the tests".into());
    assert_eq!(queued_rows(&app, 40), 1);
    assert!(
        plain(&queued_lines(&app, 40)[0]).contains("❯ also check the tests"),
        "the user-message style, inset"
    );
}

#[test]
fn steered_messages_lead_the_follow_up_turns() {
    // They belong to the turn already running, so they are what happens next
    // — a Tab follow-up comes after, divided by the usual blank row.
    let mut app = App::new();
    app.steered.push_back("now".into());
    app.queued.push_back(batch(&["later"]));
    let rows: Vec<String> = queued_lines(&app, 40).iter().map(plain).collect();
    assert_eq!(rows.len(), 3, "one each + the divider");
    assert!(rows[0].contains("❯ now"), "{rows:?}");
    assert!(rows[1].trim().is_empty(), "{rows:?}");
    assert!(rows[2].contains("❯ later"), "{rows:?}");
}

#[test]
fn an_agent_session_view_shows_that_agents_own_queue() {
    // The agent view shows the agent's world (docs/agents/agent-tool.md): its own
    // pending messages, never the main session's follow-ups.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Fetch Manila weather", false)]);
    app.queued.push_back(batch(&["a main follow-up"]));
    app.queue_agent_chat("a1", "also check Manila");
    app.open_agent_view("a1");
    let rows: Vec<String> = queued_lines(&app, 40).iter().map(plain).collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].contains("❯ also check Manila"), "{rows:?}");
    assert_eq!(queued_rows(&app, 40), 1);
}

#[test]
fn an_agent_session_view_shows_its_steered_rows_over_its_follow_ups() {
    // The main view's shape one level down: what the running loop reads next
    // leads, the Tab follow-ups come after, a blank row dividing each turn
    // (docs/input/queue.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Fetch Manila weather", false)]);
    app.queued.push_back(batch(&["a main follow-up"]));
    app.queue_agent_chat("a1", "now");
    app.open_agent_view("a1");
    app.queue_agent_followup("later");
    let rows: Vec<String> = queued_lines(&app, 40).iter().map(plain).collect();
    assert_eq!(rows.len(), 3, "one each + the divider: {rows:?}");
    assert!(rows[0].contains("\u{276f} now"), "{rows:?}");
    assert!(rows[1].trim().is_empty(), "{rows:?}");
    assert!(rows[2].contains("\u{276f} later"), "{rows:?}");
    assert_eq!(queued_rows(&app, 40), 3);
}

#[test]
fn an_agent_session_view_with_nothing_queued_reserves_no_rows() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Fetch Manila weather", false)]);
    app.queued.push_back(batch(&["a main follow-up"]));
    app.steered.push_back("and a steered one".into());
    app.open_agent_view("a1");
    assert_eq!(queued_rows(&app, 40), 0, "the main session's stay off it");
}

#[test]
fn the_pending_rows_are_built_once_per_frame_not_once_per_caller() {
    // `queued_lines` is reached six or seven times a draw — `live_height`,
    // `preview_budget`, `cursor_position`, `render_live`'s own layout and its
    // paint — and each build word-wraps and styles the WHOLE backlog. With
    // the frame chain re-arming every 32 ms that was ~200 full re-renders a
    // second for rows that never changed: "pressing Tab with a message again
    // and again lags the TUI" (`docs/input/queue.md`). The memo makes the repeats
    // free, and a real change still rebuilds.
    let mut app = App::new();
    app.begin_stream();
    for i in 0..20 {
        app.queued
            .push_back(batch(&[&format!("queued message number {i}")]));
    }
    let before = queued_builds();
    let rows = queued_rows(&app, 40);
    for _ in 0..6 {
        assert_eq!(queued_rows(&app, 40), rows);
    }
    let lines = queued_lines(&app, 40);
    assert_eq!(lines.len(), usize::from(rows), "rows and lines agree");
    assert_eq!(
        queued_builds() - before,
        1,
        "one build served every caller of the frame"
    );
    // A queued message is a change; so is a resize.
    app.queued.push_back(batch(&["one more"]));
    assert_eq!(
        queued_rows(&app, 40),
        rows + 2,
        "the new entry + its divider"
    );
    assert_eq!(queued_builds() - before, 2, "the change rebuilt");
    let _ = queued_lines(&app, 30);
    assert_eq!(queued_builds() - before, 3, "a new width rebuilt");
}

#[test]
fn the_memo_follows_the_agent_session_view() {
    // Same queues, a different conversation on screen: the memo must not
    // serve the main session's rows into an agent view (or the reverse).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Fetch Manila weather", false)]);
    app.queued.push_back(batch(&["a main follow-up"]));
    app.queue_agent_chat("a1", "an agent one");
    let main_rows: Vec<String> = queued_lines(&app, 40).iter().map(plain).collect();
    app.open_agent_view("a1");
    let agent_rows: Vec<String> = queued_lines(&app, 40).iter().map(plain).collect();
    app.close_agent_view();
    let back: Vec<String> = queued_lines(&app, 40).iter().map(plain).collect();
    assert!(main_rows[0].contains("a main follow-up"), "{main_rows:?}");
    assert!(agent_rows[0].contains("an agent one"), "{agent_rows:?}");
    assert_eq!(back, main_rows, "the return serves the main rows again");
}

#[test]
fn queued_rows_is_zero_empty_and_counts_the_queue() {
    let mut app = App::new();
    assert_eq!(queued_rows(&app, 40), 0);
    app.queued.push_back(batch(&["a", "b"]));
    assert_eq!(queued_rows(&app, 40), 2, "one short message per row");
}

#[test]
fn queued_rows_counts_the_blank_between_batches() {
    // Two single-message batches occupy three rows — a blank divides them.
    let mut app = App::new();
    app.queued.push_back(batch(&["a"]));
    app.queued.push_back(batch(&["b"]));
    assert_eq!(queued_rows(&app, 40), 3);
}

#[test]
fn queued_lines_separate_batches_with_a_blank_row() {
    // Tab-opened batches read as separate turns: a blank row sits between
    // each batch, grouping the follow-ups apart from the first queue.
    let mut app = App::new();
    app.queued.push_back(batch(&["first"]));
    app.queued.push_back(batch(&["later"]));
    let lines = queued_lines(&app, 40);
    assert_eq!(lines.len(), 3, "two single-message batches + one separator");
    assert!(
        plain(&lines[0]).contains("❯ first"),
        "{:?}",
        plain(&lines[0])
    );
    assert_eq!(
        plain(&lines[1]).trim(),
        "",
        "a blank separator row divides the batches"
    );
    assert!(
        plain(&lines[2]).contains("❯ later"),
        "{:?}",
        plain(&lines[2])
    );
}

#[test]
fn queued_lines_render_a_shell_entry_with_the_red_bang_prompt() {
    // A queued !command renders like the exec cell it becomes: the red `! `
    // Role::Shell header (not the ❯ user bullet), inset two columns.
    let mut app = App::new();
    app.queued.push_back(QueuedTurn::Shell("ls -la".into()));
    let lines = queued_lines(&app, 40);
    let expected = message_lines(Role::Shell, "ls -la", 38); // 40 minus the indent
    assert_eq!(lines.len(), expected.len());
    assert!(
        plain(&lines[0]).contains("! ls -la"),
        "the red shell prompt, not ❯: {:?}",
        plain(&lines[0])
    );
    assert_eq!(
        lines[0].spans[0].content.as_ref(),
        "  ",
        "inset two columns, the indent outside the dark block"
    );
}

#[test]
fn queued_lines_divide_a_text_batch_and_a_shell_entry() {
    // A text batch and a shell entry are separate turns: a blank row divides
    // them, the text keeping its ❯ bullet and the command its red `! `.
    let mut app = App::new();
    app.queued.push_back(batch(&["hello"]));
    app.queued.push_back(QueuedTurn::Shell("ls".into()));
    let lines = queued_lines(&app, 40);
    assert_eq!(lines.len(), 3, "message + blank divider + shell");
    assert!(
        plain(&lines[0]).contains("❯ hello"),
        "{:?}",
        plain(&lines[0])
    );
    assert_eq!(plain(&lines[1]).trim(), "", "a blank divider");
    assert!(plain(&lines[2]).contains("! ls"), "{:?}", plain(&lines[2]));
}

#[test]
fn queued_rows_count_wrapped_lines() {
    // A queued message wraps like a user message, so a long one is >1 row.
    let mut app = App::new();
    app.queued
        .push_back(batch(&["one two three four five six seven eight"]));
    assert!(queued_rows(&app, 16) >= 2, "a long queued message wraps");
}

#[test]
fn queued_rows_are_uncapped_every_message_counts() {
    // No display cap (codex shows the whole backlog): ten queued messages
    // are ten rows.
    let mut app = App::new();
    app.queued.push_back(QueuedTurn::Messages {
        messages: (0..10).map(|i| format!("m{i}").as_str().into()).collect(),
        images: Vec::new(),
    });
    assert_eq!(queued_rows(&app, 40), 10);
}

#[test]
fn queued_lines_indent_two_columns_and_keep_the_user_style() {
    // The queue is inset two columns from the strip's left edge; past the
    // indent each message is exactly a user message (❯ bullet, dark
    // background) wrapped to the remaining width — and the indent itself
    // stays *outside* the dark block.
    let mut app = App::new();
    app.queued.push_back(batch(&["world"]));
    let lines = queued_lines(&app, 40);
    let expected = message_lines(Role::User, "world", 38); // 40 minus the indent
    assert_eq!(lines.len(), expected.len());
    assert_eq!(plain(&lines[0]), format!("  {}", plain(&expected[0])));
    let indent = &lines[0].spans[0];
    assert_eq!(indent.content.as_ref(), "  ");
    assert_eq!(
        indent.style.bg, None,
        "the indent sits outside the dark block"
    );
    assert!(
        lines[0].spans[1..].iter().all(|s| s.style.bg.is_some()),
        "past the indent the user-message background holds: {lines:?}"
    );
}

#[test]
fn queued_lines_list_every_message_with_the_user_bullet() {
    let mut app = App::new();
    app.queued.push_back(batch(&["world", "again"]));
    let all: String = queued_lines(&app, 40)
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("  ❯ world"), "{all:?}");
    assert!(all.contains("  ❯ again"), "{all:?}");
}

#[test]
fn queued_lines_wrap_a_long_message_across_rows() {
    let mut app = App::new();
    app.queued
        .push_back(batch(&["alpha beta gamma delta epsilon"]));
    let lines = queued_lines(&app, 18);
    assert!(lines.len() >= 2, "a long queued message wraps: {lines:?}");
    assert!(
        lines.iter().all(|l| plain(l).starts_with("  ")),
        "wrapped continuation rows carry the indent too: {lines:?}"
    );
}

#[test]
fn queued_lines_list_the_whole_backlog_uncapped() {
    let mut app = App::new();
    app.queued.push_back(QueuedTurn::Messages {
        messages: (0..10).map(|i| format!("m{i}").as_str().into()).collect(),
        images: Vec::new(),
    });
    let lines = queued_lines(&app, 40);
    assert_eq!(lines.len(), 10, "every queued message shows");
    assert!(plain(&lines[9]).contains("❯ m9"), "{:?}", plain(&lines[9]));
}

#[test]
fn footer_rows_is_zero_without_session_info_and_two_with_it() {
    assert_eq!(footer_rows(&App::new(), 0), 0, "no session info → no row");
    assert_eq!(FOOTER_ROWS, 2, "the model row over the workspace row");
    assert_eq!(footer_rows(&with_session(), 0), FOOTER_ROWS);
}

#[test]
fn footer_rows_yields_to_an_open_band() {
    // codex's popups / shortcut overlay take the footer's place; our
    // palette and `?` shortcuts band displace both rows the same way.
    assert_eq!(footer_rows(&with_session(), 3), 0);
}

#[test]
fn the_footers_lines_are_as_many_as_the_rows_it_reserves() {
    // One builder for the slot, whose length is the slot's height — so the
    // rows `live_height` reserves and the rows `render_live` paints cannot
    // disagree in any state: bare, with session info, and under each of the
    // occupants that take the model row's place.
    let mut states = vec![App::new(), with_session()];
    for session in [false, true] {
        let mut search = searching(&["git status"], "git");
        let mut shell = shelling("ls");
        let mut primed = App::new();
        primed.backtrack.primed = true;
        if session {
            for app in [&mut search, &mut shell, &mut primed] {
                app.set_session_info("dummy_model_name", "~/alter-zero");
            }
        }
        states.extend([search, shell, primed]);
    }
    for app in &states {
        for width in [1, 20, 80] {
            assert_eq!(
                footer_lines(app, width).len(),
                usize::from(footer_rows(app, 0)),
                "{width} columns"
            );
        }
    }
}

#[test]
fn an_occupant_takes_the_model_row_and_leaves_the_workspace_row() {
    // The Ctrl+R line, the `Shell mode` hint, the Esc-Esc hint and the
    // roster's hints take the row under the box; the cwd, branch and mode
    // stay under them, so opening one never changes the region's height.
    let mut app = shelling("ls");
    app.set_session_info("dummy_model_name", "~/alter-zero");
    app.set_git_branch(Some("main".to_string()));
    let lines: Vec<String> = footer_lines(&app, 60).iter().map(plain).collect();
    assert_eq!(lines, ["  Shell mode", "  ▸ ~/alter-zero ⎇ main"]);
    assert_eq!(footer_rows(&app, 0), FOOTER_ROWS);
}

#[test]
fn the_footer_names_the_model_in_the_accent_and_the_cwd_in_the_link_blue() {
    let app = with_session();
    let line = footer_model_line(&app, 60);
    assert_eq!(plain(&line), "  ◆ dummy_model_name");
    // codex's status line with theme colours on: the model in the accent;
    // the directory's name in the link blue, not codex's green, which says
    // how something ended; each behind its row's mark in the same colour,
    // the indent unstyled (docs/screen/footer.md).
    let fg = |line: &Line<'static>, text: &str| {
        line.spans
            .iter()
            .find(|span| span.content == text)
            .unwrap_or_else(|| panic!("the {text:?} span: {line:?}"))
            .style
            .fg
    };
    assert_eq!(line.spans[0].style.fg, None);
    assert_eq!(fg(&line, FOOTER_MODEL_MARK), Some(footer_model_color()));
    assert_eq!(fg(&line, "dummy_model_name"), Some(footer_model_color()));
    let line = footer_workspace_line(&app, 60);
    assert_eq!(plain(&line), "  ▸ ~/alter-zero");
    assert_eq!(line.spans[0].style.fg, None);
    assert_eq!(fg(&line, FOOTER_CWD_MARK), Some(footer_cwd_color()));
    assert_eq!(fg(&line, "alter-zero"), Some(footer_cwd_color()));
    // Every theme paints the two apart from each other and from the dim.
    for theme in Theme::ALL {
        with_theme(theme, || {
            assert_ne!(footer_model_color(), footer_color(), "{theme:?}");
            assert_ne!(footer_cwd_color(), footer_color(), "{theme:?}");
            assert_ne!(footer_model_color(), footer_cwd_color(), "{theme:?}");
        });
    }
}

#[test]
fn each_footer_row_leads_with_its_mark_in_its_first_names_colour() {
    // The model row leads with `◆` and the workspace row with `▸`, one
    // space before the row's first name and in that name's colour: each
    // row's bullet, as a cell's `●` wears the colour of what it is
    // (`docs/screen/footer.md`).
    let mut app = with_session();
    app.set_git_branch(Some("main".to_string()));
    app.set_permission_mode(Some(crate::permission::PermissionMode::Auto));
    let model = footer_model_line(&app, 60);
    assert_eq!(plain(&model), "  ◆ dummy_model_name");
    let workspace = footer_workspace_line(&app, 60);
    let text = plain(&workspace);
    assert!(text.starts_with("  ▸ ~/alter-zero ⎇ main "), "{text:?}");
    assert!(text.ends_with("  ⏵⏵ auto"), "{text:?}");
    assert_eq!(cols(&text), 60, "{text:?}");
    for (line, mark, colour) in [
        (&model, "◆", footer_model_color()),
        (&workspace, "▸", footer_cwd_color()),
    ] {
        // The indent, then the mark in its row's colour, then one space.
        assert_eq!(line.spans[1].content, mark, "{line:?}");
        assert_eq!(line.spans[1].style.fg, Some(colour), "{line:?}");
        assert_eq!(line.spans[2].content, " ", "{line:?}");
        assert_eq!(cols(mark), 1, "{mark:?}");
    }
    assert_eq!((FOOTER_MODEL_MARK, FOOTER_CWD_MARK), ("◆", "▸"));
}

#[test]
fn a_narrow_footer_cuts_the_names_behind_each_rows_mark_never_the_mark() {
    // The mark is the row's bullet, not a clause to shed: a row too narrow
    // for its names cuts them behind it — the model from its end, the path
    // in its middle — and leaves the mark whole (`docs/screen/footer.md`).
    let mut app = with_session();
    app.set_git_branch(Some("main".to_string()));
    app.set_permission_mode(Some(crate::permission::PermissionMode::Master));
    assert_eq!(plain(&footer_model_line(&app, 14)), "  ◆ dummy_mod…");
    // `  ▸ ~/alter-zero ⎇ main`, the gap and `⏵⏵ master`: 23 + 2 + 9.
    assert_eq!(
        plain(&footer_workspace_line(&app, 34)),
        "  ▸ ~/alter-zero ⎇ main  ⏵⏵ master"
    );
    assert_eq!(
        plain(&footer_workspace_line(&app, 33)),
        "  ▸ …alter-zero ⎇ main  ⏵⏵ master"
    );
}

#[test]
fn the_model_row_truncates_with_an_ellipsis_when_narrow() {
    let line = footer_model_line(&with_session(), 14);
    let text = plain(&line);
    assert_eq!(text, "  ◆ dummy_mod…", "the cut is visible, the head kept");
}

#[test]
fn the_model_row_shows_the_thinking_mode_beside_the_model() {
    // A reasoning-capable model carries its mode right after the model
    // name — `{model} {mode}` — so the current thinking level is always
    // visible (docs/llm/reasoning.md).
    use crate::llm::{ReasoningEffort, ReasoningSupport, ThinkingMode};
    let mut app = with_session();
    app.set_thinking(Some((
        ReasoningSupport {
            efforts: vec![ReasoningEffort::Medium],
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        },
        ThinkingMode::Effort(ReasoningEffort::Medium),
    )));
    let line = footer_model_line(&app, 60);
    assert_eq!(plain(&line), "  ◆ dummy_model_name medium");
    // The mode wears the status line's thinking colour, so the effort and
    // the `Thinking for` clause it buys read as one fact.
    let mode = line
        .spans
        .iter()
        .find(|s| s.content == " medium")
        .expect("the mode span");
    assert_eq!(mode.style.fg, Some(footer_qualifier_color()));
    assert_eq!(footer_qualifier_color(), status_thinking_color());
    let model = line
        .spans
        .iter()
        .find(|s| s.content == "dummy_model_name")
        .expect("the model span");
    assert_eq!(model.style.fg, Some(footer_model_color()));
    // Off is a mode too — the user must see thinking is disabled.
    app.thinking.as_mut().unwrap().mode = ThinkingMode::Off;
    assert_eq!(
        plain(&footer_model_line(&app, 60)),
        "  ◆ dummy_model_name off"
    );
}

#[test]
fn the_model_row_names_the_provider_dim_after_the_modes() {
    // `◆ gpt-6.1-terra high fast (chatgpt-codex)`: the model, then what
    // Ctrl+T and /fast turn, then whose model it is, in dim parentheses,
    // hyphenated as `/model`'s tags are (docs/screen/footer.md).
    use crate::llm::{ReasoningEffort, ReasoningSupport, ServiceTier, SpeedState, ThinkingMode};
    let mut app = with_session();
    app.set_session_info("gpt-6.1-terra", "~/alter-zero");
    app.set_model_provider(Some("chatgpt_codex".into()));
    assert_eq!(
        plain(&footer_model_line(&app, 80)),
        "  ◆ gpt-6.1-terra (chatgpt-codex)"
    );
    app.set_thinking(Some((
        ReasoningSupport {
            efforts: vec![ReasoningEffort::High],
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        },
        ThinkingMode::Effort(ReasoningEffort::High),
    )));
    let fast = ServiceTier::new("priority", "Fast", "1.5x speed, increased usage");
    app.set_speed(SpeedState::new(vec![fast], Some("priority".to_string())));
    for theme in Theme::ALL {
        with_theme(theme, || {
            let line = footer_model_line(&app, 80);
            assert_eq!(plain(&line), "  ◆ gpt-6.1-terra high fast (chatgpt-codex)");
            let dress: Vec<_> = line.spans[3..]
                .iter()
                .map(|span| (span.content.as_ref(), span.style.fg))
                .collect();
            assert_eq!(
                dress,
                [
                    ("gpt-6.1-terra", Some(footer_model_color())),
                    (" high", Some(footer_qualifier_color())),
                    (" fast", Some(footer_qualifier_color())),
                    (" (chatgpt-codex)", Some(footer_color())),
                ],
                "{theme:?}"
            );
        });
    }
    // What runs comes after whose model it is.
    app.bg_started("bash_1", "ping x.com", None, true, None);
    assert_eq!(
        plain(&footer_model_line(&app, 80)),
        "  ◆ gpt-6.1-terra high fast (chatgpt-codex) · 1 shell"
    );
}

#[test]
fn a_paused_speed_tier_says_so_in_dim() {
    // Refused for a limit, requests go at standard speed until the pause is
    // over (docs/llm/fast-mode.md): the word drops the colour that claims
    // the speed and says why, and takes it back by itself.
    use crate::llm::{SpeedState, fast_mode};
    let mut app = with_session();
    app.set_session_info("claude-opus-5-5", "~/alter-zero");
    app.set_model_provider(Some("anthropic".into()));
    app.set_speed(SpeedState::new(
        fast_mode::tiers("claude-opus-5-5"),
        Some("fast".to_string()),
    ));
    let tier_of = |app: &App| {
        let line = footer_model_line(app, 80);
        let span = line.spans[4].clone();
        (plain(&line), span.content.to_string(), span.style.fg)
    };
    for theme in Theme::ALL {
        with_theme(theme, || {
            app.set_speed_paused(true);
            assert_eq!(
                tier_of(&app),
                (
                    "  ◆ claude-opus-5-5 fast paused (anthropic)".to_string(),
                    " fast paused".to_string(),
                    Some(footer_color())
                ),
                "{theme:?}"
            );
            app.set_speed_paused(false);
            assert_eq!(
                tier_of(&app),
                (
                    "  ◆ claude-opus-5-5 fast (anthropic)".to_string(),
                    " fast".to_string(),
                    Some(footer_qualifier_color())
                ),
                "{theme:?}"
            );
        });
    }
    // Off, there is no word for a pause to be said of.
    app.speed.as_mut().unwrap().toggle("fast");
    app.set_speed_paused(true);
    assert_eq!(
        plain(&footer_model_line(&app, 80)),
        "  ◆ claude-opus-5-5 (anthropic)"
    );
}

#[test]
fn a_narrow_model_row_gives_up_the_provider_before_anything_else() {
    // The provider only changes with the model, so it takes the columns the
    // row has left: where it doesn't fit whole beside the whole gauge it
    // goes whole, and the row reads as it would without one — the counts,
    // the bar, then the name give way as before.
    let mut app = gauged("kimi-k3", 18_000, 300_000);
    app.set_model_provider(Some("moonshot".into()));
    let at = |width: u16| plain(&footer_model_line(&app, width));
    assert_eq!(at(46), "  ◆ kimi-k3 (moonshot)  ▰▱▱▱▱▱▱▱ 18k/300k (6%)");
    assert_eq!(
        at(45),
        format!("  ◆ kimi-k3{}▰▱▱▱▱▱▱▱ 18k/300k (6%)", " ".repeat(12))
    );
    let bare = gauged("kimi-k3", 18_000, 300_000);
    for width in 1..=45 {
        assert_eq!(at(width), plain(&footer_model_line(&bare, width)));
    }
    // With no gauge to keep whole it is the row's own width that decides.
    let mut app = with_session();
    app.set_model_provider(Some("local".into()));
    let whole = "  ◆ dummy_model_name (local)";
    assert_eq!(plain(&footer_model_line(&app, 28)), whole);
    assert_eq!(cols(whole), 28);
    assert_eq!(plain(&footer_model_line(&app, 27)), "  ◆ dummy_model_name");
}

#[test]
fn the_running_counts_follow_the_provider_and_outlast_it() {
    // The ↓ manager's count is what the row's user acts on: a row with no
    // room for both keeps the count.
    let mut app = App::new();
    app.set_session_info("kimi-k3", "~/repo");
    app.set_model_provider(Some("moonshot".into()));
    app.bg_started("bash_1", "ping x.com", None, true, None);
    let whole = "  ◆ kimi-k3 (moonshot) · 1 shell";
    assert_eq!(plain(&footer_model_line(&app, 32)), whole);
    assert_eq!(cols(whole), 32);
    assert_eq!(plain(&footer_model_line(&app, 31)), "  ◆ kimi-k3 · 1 shell");
}

#[test]
fn a_pinned_agent_model_keeps_the_sessions_provider() {
    // A type pinned to another model runs it on the session's provider, and
    // so is still named with it (docs/agents/agent-context-gauge.md).
    let mut app = App::new();
    app.set_session_info("kimi-k3", "~");
    app.set_model_provider(Some("moonshot".into()));
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Review the diff", false)]);
    app.set_agent_model(Some("deepseek-v3.2".to_string()));
    app.open_agent_view("a1");
    assert_eq!(
        plain(&footer_model_line(&app, 80)),
        "  ◆ deepseek-v3.2 (moonshot)"
    );
    app.set_agent_model(None);
    assert_eq!(
        plain(&footer_model_line(&app, 80)),
        "  ◆ kimi-k3 (moonshot)"
    );
}

#[test]
fn display_cwd_relativizes_home_to_a_tilde() {
    let home = native_path("/home/user");
    let home = Path::new(&home);
    let cwd = home.join("code").join("tui");
    assert_eq!(display_cwd(home, Some(home)), "~");
    assert_eq!(
        display_cwd(&cwd, Some(home)),
        if cfg!(windows) {
            r"~\code\tui"
        } else {
            "~/code/tui"
        }
    );
}

#[test]
fn display_cwd_outside_home_or_without_one_stays_absolute() {
    let home = Path::new("/home/user");
    assert_eq!(
        display_cwd(Path::new("/etc/nginx"), Some(home)),
        "/etc/nginx"
    );
    assert_eq!(display_cwd(Path::new("/srv/app"), None), "/srv/app");
    assert_eq!(
        display_cwd(Path::new("/home/username"), Some(home)),
        "/home/username",
        "component-wise, not a string prefix"
    );
}

#[test]
fn display_cwd_relates_nothing_to_a_home_that_is_not_absolute() {
    // `$HOME` set but empty arrives as `Some("")`, and an empty prefix strips
    // from every path: the footer, the startup review's headings and the
    // `/hooks` Source row all read `~//home/user/code` from it. A relative
    // home names no directory either.
    for home in ["", "home/user"] {
        assert_eq!(
            display_cwd(Path::new("/home/user/code"), Some(Path::new(home))),
            "/home/user/code",
            "HOME={home:?}"
        );
    }
}

#[test]
fn the_footer_stays_while_a_turn_streams() {
    let mut app = with_session();
    app.set_git_branch(Some("main".to_string()));
    app.begin_stream();
    app.push_chunk("hello");
    let h = live_height(&app.input, 60, 24, true, 1, 0, 0, 0, 0, FOOTER_ROWS, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    assert_eq!(
        row(&buf, h - 2, 60).trim_end(),
        "  ◆ dummy_model_name",
        "the footer is ambient — present mid-turn too"
    );
    assert_eq!(
        row(&buf, h - 1, 60).trim_end(),
        "  ▸ ~/alter-zero ⎇ main",
        "the workspace row under the model row, on the region's last row"
    );
}

// --- the transient toast (docs/screen/toast.md) ---

#[test]
fn toast_rows_is_zero_without_a_toast_and_one_with_it() {
    let mut app = App::new();
    assert_eq!(toast_rows(&app), 0);
    app.show_toast("Copied last message to clipboard", ToastKind::Info);
    assert_eq!(toast_rows(&app), 1);
}

#[test]
fn toast_line_colors_info_dim_and_error_red() {
    let mut app = App::new();
    app.show_toast("ok", ToastKind::Info);
    assert_eq!(toast_line(&app, 40).spans[1].style.fg, Some(toast_color()));
    app.show_toast("bad", ToastKind::Error);
    assert_eq!(
        toast_line(&app, 40).spans[1].style.fg,
        Some(toast_error_color())
    );
    assert_ne!(
        toast_line(&app, 40).spans[1].style.fg,
        Some(error_color()),
        "an error toast is quieter than the error bullet"
    );
}

#[test]
fn toast_line_truncates_with_an_ellipsis_when_narrow() {
    let mut app = App::new();
    app.show_toast(
        "a very long toast message that overflows the width",
        ToastKind::Info,
    );
    let text = plain(&toast_line(&app, 12));
    assert!(text.ends_with('…'), "truncated: {text:?}");
    assert!(cols(&text) <= 12, "fits the width: {text:?}");
}

#[test]
fn the_cursor_stays_put_when_the_footer_shows() {
    // The footer is reserved *below* the box, so injecting session info
    // must not move the cursor.
    let mut app = App::new();
    app.input = TextArea::from_text("hi");
    let bare_h = live_height(&app.input, 40, 24, false, 0, 0, 0, 0, 0, 0, 0);
    let bare = cursor_position(Rect::new(0, 0, 40, bare_h), &app);
    app.set_session_info("dummy_model_name", "~/alter-zero");
    let footer_h = live_height(&app.input, 40, 24, false, 0, 0, 0, 0, 0, FOOTER_ROWS, 0);
    let with_footer = cursor_position(Rect::new(0, 0, 40, footer_h), &app);
    assert_eq!(with_footer, bare, "cursor unchanged by the footer rows");
}

#[test]
fn search_rows_take_the_footer_slot_even_without_session_info() {
    let app = searching(&[], "");
    assert_eq!(
        footer_rows(&app, 0),
        1,
        "the search line must show even when no session info is injected"
    );
}

#[test]
fn the_search_line_displaces_the_model_row() {
    let mut app = searching(&["git status"], "git");
    app.set_session_info("dummy_model_name", "~/alter-zero");
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, FOOTER_ROWS, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let first = row(&buf, h - 2, 60);
    assert!(
        first.starts_with("  reverse-i-search: git"),
        "the query line sits in the footer's first row: {first:?}"
    );
    let rows: Vec<String> = (0..h).map(|y| row(&buf, y, 60)).collect();
    assert!(
        rows.iter().all(|row| !row.contains("dummy_model_name")),
        "the model row is displaced: {rows:#?}"
    );
    assert_eq!(row(&buf, h - 1, 60).trim_end(), "  ▸ ~/alter-zero");
}

#[test]
fn the_search_line_shows_accept_hints_on_a_match() {
    let line = search_line(
        searching(&["git status"], "git")
            .history_search
            .as_ref()
            .unwrap(),
        80,
    );
    let text = plain(&line);
    assert_eq!(text, "  reverse-i-search: git  enter accept · esc cancel");
    // The query is cyan and the hint keys are cyan+bold, the rest dim
    // (codex's history_search_footer_line styling).
    let query = &line.spans[2];
    assert_eq!(query.content.as_ref(), "git");
    assert_eq!(query.style.fg, Some(search_query_color()));
    let enter = line
        .spans
        .iter()
        .find(|s| s.content.as_ref() == "enter")
        .expect("enter key span");
    assert_eq!(enter.style.fg, Some(search_query_color()));
    assert!(enter.style.add_modifier.contains(Modifier::BOLD));
}

#[test]
fn the_search_line_shows_no_match_in_red() {
    let line = search_line(
        searching(&["git status"], "zzz")
            .history_search
            .as_ref()
            .unwrap(),
        80,
    );
    assert_eq!(plain(&line), "  reverse-i-search: zzz  no match");
    let no_match = line.spans.last().unwrap();
    assert_eq!(no_match.style.fg, Some(error_color()));
}

#[test]
fn the_search_line_is_bare_while_idle() {
    let line = search_line(
        searching(&["git status"], "")
            .history_search
            .as_ref()
            .unwrap(),
        80,
    );
    assert_eq!(plain(&line), "  reverse-i-search: ");
}

#[test]
fn the_cursor_sits_at_the_end_of_the_query_in_the_search_line() {
    let mut app = searching(&["git status"], "git");
    for footer in [1, FOOTER_ROWS] {
        let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, footer, 0);
        let area = Rect::new(0, 0, 60, h);
        let (x, y) = cursor_position(area, &app);
        assert_eq!(
            y,
            h - footer,
            "on the footer's first row, not in the textarea"
        );
        let expected = cols(FOOTER_INDENT) + cols(SEARCH_PROMPT) + cols("git");
        assert_eq!(x as usize, expected);
        app.set_session_info("dummy_model_name", "~/alter-zero");
    }
}

#[test]
fn shell_mode_takes_the_footer_slot_even_without_session_info() {
    assert_eq!(
        footer_rows(&shelling("ls"), 0),
        1,
        "the Shell mode hint shows even with no session info"
    );
    assert_eq!(footer_rows(&App::new(), 0), 0, "not in shell mode");
}

#[test]
fn the_shell_mode_line_displaces_the_model_row() {
    let mut app = shelling("ls -la");
    app.set_session_info("dummy_model_name", "~/alter-zero");
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, FOOTER_ROWS, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    let first = row(&buf, h - 2, 60);
    assert!(
        first.starts_with("  Shell mode"),
        "the hint shows: {first:?}"
    );
    assert!(
        !first.contains("dummy_model_name"),
        "the model row is displaced: {first:?}"
    );
    assert_eq!(
        row(&buf, h - 1, 60).trim_end(),
        "  ▸ ~/alter-zero",
        "the cwd the command runs in stays under the hint"
    );
}

#[test]
fn the_shell_mode_line_is_red() {
    let line = shell_mode_line();
    assert_eq!(plain(&line), "  Shell mode");
    let label = line.spans.last().unwrap();
    assert_eq!(label.content.as_ref(), "Shell mode");
    assert_eq!(label.style.fg, Some(shell_mode_color()));
}

#[test]
fn shell_mode_swaps_the_composer_prompt_for_a_red_bang() {
    // The absorbed `!` renders back as the prompt: `! pwd`, not `❯ pwd`.
    let app = shelling("pwd");
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, 1, 0);
    let mut buf = buffer(60, h);
    render_live(buf.area, &mut buf, &app);
    assert_eq!(row(&buf, 1, 60).trim_end(), "! pwd");
    assert_eq!(
        buf[(0, 1)].fg,
        shell_mode_color(),
        "the bang prompt is red, the shell accent"
    );
}

#[test]
fn the_cursor_stays_in_the_box_in_shell_mode() {
    // Unlike the Ctrl+R search (which owns the footer cursor), shell mode
    // keeps the cursor on the composer's command line.
    let app = shelling("ls");
    let h = live_height(&app.input, 60, 24, false, 0, 0, 0, 0, 0, 1, 0);
    let area = Rect::new(0, 0, 60, h);
    let (_, y) = cursor_position(area, &app);
    assert!(y < h - 1, "cursor is in the box, not on the footer row");
}

#[test]
fn footer_rows_reserves_the_slot_while_primed() {
    // Like the Ctrl+R search line, the hint shows even with no session
    // info injected — the slot exists whenever the gesture is armed.
    let mut app = App::new();
    assert_eq!(footer_rows(&app, 0), 0);
    app.backtrack.primed = true;
    assert_eq!(footer_rows(&app, 0), 1);
    // With session info the hint takes the model row and the workspace
    // row stays: the slot keeps its two rows.
    app.set_session_info("dummy_model_name", "~/alter-zero");
    assert_eq!(footer_rows(&app, 0), FOOTER_ROWS);
}

#[test]
fn backtrack_hint_line_names_the_second_esc() {
    let line = backtrack_hint_line();
    assert_eq!(
        plain(&line),
        format!("{FOOTER_INDENT}esc again to edit previous message"),
    );
    // Spans: indent, the bold-cyan key, the dim label (the search-hint
    // styling).
    assert_eq!(line.spans[1].style.fg, Some(search_query_color()));
    assert!(line.spans[1].style.add_modifier.contains(Modifier::BOLD));
    assert_eq!(line.spans[2].style.fg, Some(footer_color()));
}

#[test]
fn the_model_row_appends_the_running_shell_count() {
    let mut app = App::new();
    app.set_session_info("kimi-k2", "~/repo");
    assert_eq!(plain(&footer_model_line(&app, 80)), "  ◆ kimi-k2");
    app.bg_started("bash_1", "ping x.com", None, true, None);
    assert_eq!(plain(&footer_model_line(&app, 80)), "  ◆ kimi-k2 · 1 shell");
    app.bg_started("bash_2", "ping y.com", None, true, None);
    assert_eq!(
        plain(&footer_model_line(&app, 80)),
        "  ◆ kimi-k2 · 2 shells"
    );
    // The count sits with the model, ahead of a gauge pinned right.
    app.set_context_window(Some(100_000));
    let text = plain(&footer_model_line(&app, 80));
    assert!(text.starts_with("  ◆ kimi-k2 · 2 shells  "), "{text}");
    assert!(text.ends_with(" 0/100k (0%)"), "{text}");
}

#[test]
fn the_model_row_counts_only_the_shells_that_run() {
    // `1 shell` says that something is running. A conversation keeps its
    // finished shells to the end, so a count of those would never leave the
    // row, and the list they are on opens from this one.
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = App::new();
    app.set_session_info("kimi-k2", "~/repo");
    let row = |app: &App| plain(&footer_model_line(app, 80));
    for id in ["bash_1", "bash_2"] {
        app.bg_started(id, "ping x.com", None, true, None);
    }
    app.bg_exited("bash_1", Some(0), false);
    assert_eq!(row(&app), "  ◆ kimi-k2 · 1 shell");
    // The last one takes the count with it, lit or not…
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    app.bg_exited("bash_2", Some(1), false);
    assert_eq!(row(&app), "  ◆ kimi-k2");
    // …and ↓ does not bring one up.
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    assert_eq!(row(&app), "  ◆ kimi-k2");
    app.bg_started("bash_3", "npm run dev", None, true, None);
    assert_eq!(row(&app), "  ◆ kimi-k2 · 1 shell");
}

#[test]
fn the_model_row_counts_the_servers_tasks_beside_the_shells() {
    // A call an MCP server keeps as a task runs in the background too
    // (docs/extensions/mcp-tasks.md), and ↓ leads to it the same way.
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = App::new();
    app.set_session_info("kimi-k2", "~/repo");
    let row = |app: &App| plain(&footer_model_line(app, 80));
    app.mcp_task_started("m1", "docs - render", None);
    assert_eq!(row(&app), "  ◆ kimi-k2 · 1 MCP task");
    app.mcp_task_started("m2", "docs - index", None);
    assert_eq!(row(&app), "  ◆ kimi-k2 · 2 MCP tasks");
    app.bg_started("bash_1", "npm run dev", None, true, None);
    assert_eq!(row(&app), "  ◆ kimi-k2 · 1 shell · 2 MCP tasks");
    // One indicator for one list: ↓ lights all of it.
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    assert!(app.background_focused());
    let lit: String = footer_model_line(&app, 80)
        .spans
        .iter()
        .filter(|span| span.style.bg == Some(footer_focus_bg()))
        .map(|span| span.content.as_ref())
        .collect();
    assert_eq!(lit, "1 shell · 2 MCP tasks");
}

#[test]
fn the_focused_footer_shell_count_lights_up_on_cyan() {
    let mut app = App::new();
    app.set_session_info("kimi-k2", "~/repo");
    app.bg_started("bash_1", "ping x.com", None, true, None);
    let shell_span = |line: &Line<'static>| {
        line.spans
            .iter()
            .find(|s| s.content.contains("shell"))
            .expect("the footer carries a shell segment")
            .clone()
    };
    let idle = shell_span(&footer_model_line(&app, 80));
    assert_eq!(idle.style.bg, None, "unfocused it stays dim like the rest");
    assert_eq!(idle.style.fg, Some(footer_color()));
    // ↓ focuses the indicator: only that segment lights up — the model and
    // gauge segments keep their text and their own styling.
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let focused = footer_model_line(&app, 80);
    assert_eq!(
        plain(&focused),
        "  ◆ kimi-k2 · 1 shell",
        "the other footer segments stay put"
    );
    let lit = shell_span(&focused);
    assert_eq!(lit.style.bg, Some(footer_focus_bg()));
    assert_eq!(lit.style.fg, Some(footer_focus_fg()));
    assert!(
        focused
            .spans
            .iter()
            .filter(|s| !s.content.contains("shell"))
            .all(|s| s.style.bg.is_none()),
        "nothing else is highlighted"
    );
}

#[test]
fn the_roster_selection_marks_rows_and_swaps_the_footer_hint() {
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/repo");
    app.begin_stream();
    app.start_agent_group(
        false,
        &[crate::stream::AgentSpec {
            id: "a1".into(),
            description: "Fetch Warsaw".into(),
            agent_type: "general-purpose".into(),
            prompt: "warsaw?".into(),
            background: false,
            call_id: None,
            arguments: None,
        }],
    );
    // ↓ opens the selection on `● main`.
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let texts: Vec<String> = agent_list_lines(&app, 100).iter().map(plain).collect();
    assert!(texts[1].starts_with("❯ ● main"), "{}", texts[1]);
    assert_eq!(
        plain(&agent_hint_line(&app)),
        "  ↑/↓ to select · Enter to view"
    );
    assert_eq!(
        footer_rows(&app, 0),
        FOOTER_ROWS,
        "the hint takes the model row's place"
    );
    assert_eq!(
        plain(&footer_lines(&app, 100)[0]),
        "  ↑/↓ to select · Enter to view"
    );
    // ↓ moves onto the agent row; the hint gains the stop key.
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let texts: Vec<String> = agent_list_lines(&app, 100).iter().map(plain).collect();
    assert!(texts[2].starts_with("❯ ◯ "), "{}", texts[2]);
    assert_eq!(plain(&agent_hint_line(&app)), "  Enter to view · x to stop");
    // Once that agent has settled (here: the user's own `x`), the same key
    // means something else — the red row is cleared, not stopped again.
    app.stop_agent("a1");
    assert_eq!(
        plain(&agent_hint_line(&app)),
        "  Enter to view · x to clear"
    );
}

// --- the `!` shell mode + its exec cell (docs/input/shell-command.md) ---

/// An app in shell mode with `command` typed (the bang absorbed into the
/// mode flag, codex-style — the textarea holds just the command).
fn shelling(command: &str) -> App {
    let mut app = App::new();
    app.shell_mode = true;
    app.input = TextArea::from_text(command);
    app
}

#[test]
fn the_queued_memo_rebuilds_when_the_theme_changes() {
    // The pending rows are styled user bubbles, so the memo's fingerprint
    // carries the active theme: a `/theme` switch repaints them rather than
    // serving rows in the old palette (`docs/rendering/theme.md`).
    use crate::app::Theme;
    use crate::ui::palette::{palette_of, with_theme};
    let mut app = App::new();
    app.queued.push_back(batch(&["also check the tests"]));
    // The bubble's ground rides the content spans (the indent stays bare).
    let ground = |app: &App| queued_lines(app, 40)[0].spans[1].style.bg;
    assert_eq!(ground(&app), Some(palette_of(Theme::Mocha).user_bg));
    assert_eq!(
        with_theme(Theme::Latte, || ground(&app)),
        Some(palette_of(Theme::Latte).user_bg),
        "the bubble repainted on Latte's pale ground"
    );
    assert_eq!(
        ground(&app),
        Some(palette_of(Theme::Mocha).user_bg),
        "…and back"
    );
}

#[test]
fn the_model_row_shows_persistent_mode_in_the_levels_place() {
    // The row says what the next request carries, and in persistent mode it
    // carries no level (docs/llm/persistent-mode.md).
    use crate::llm::{ReasoningEffort, ReasoningSupport, ServiceTier, SpeedState, ThinkingMode};
    let mut app = with_session();
    app.set_thinking(Some((
        ReasoningSupport {
            efforts: vec![ReasoningEffort::High],
            can_disable: true,
            can_persist: Some(true),
            ..ReasoningSupport::default()
        },
        ThinkingMode::Effort(ReasoningEffort::High),
    )));
    let fast = ServiceTier::new("priority", "Fast", "1.5x speed, increased usage");
    app.set_speed(SpeedState::new(vec![fast], Some("priority".to_string())));
    app.set_persistent(true);
    let line = footer_model_line(&app, 60);
    assert_eq!(plain(&line), "  ◆ dummy_model_name persistent fast");
    let word = line
        .spans
        .iter()
        .find(|s| s.content == " persistent")
        .expect("the mode's span");
    assert_eq!(word.style.fg, Some(footer_qualifier_color()));
    // Put aside for want of tools, or off, it leaves the level to the request.
    let at_the_level = "  ◆ dummy_model_name high fast";
    app.settings_mut().tools = false;
    assert_eq!(plain(&footer_model_line(&app, 60)), at_the_level);
    app.settings_mut().tools = true;
    app.set_persistent(false);
    assert_eq!(plain(&footer_model_line(&app, 60)), at_the_level);
}

#[test]
fn an_agents_view_shows_the_level_it_runs_at_not_the_leads_mode() {
    // Persistent mode and a ChatGPT model's `ultra` are the main
    // conversation's alone, so a type that inherits the session's model runs
    // at the level behind the one, and at what a request asks for at the
    // other (docs/llm/persistent-mode.md, docs/llm/ultra.md).
    use crate::llm::{ReasoningEffort, ReasoningSupport, ThinkingMode};
    for (level, persistent, lead, agent) in [
        (ReasoningEffort::Medium, true, "persistent", "medium"),
        (ReasoningEffort::Ultra, false, "ultra", "xhigh"),
        (ReasoningEffort::Medium, false, "medium", "medium"),
    ] {
        let mut app = App::new();
        app.set_session_info("gpt-6.3-astra", "~");
        app.set_thinking(Some((
            ReasoningSupport {
                efforts: vec![ReasoningEffort::Medium, ReasoningEffort::Ultra],
                can_persist: Some(true),
                ultra_effort: Some(ReasoningEffort::XHigh),
                ..ReasoningSupport::default()
            },
            ThinkingMode::Effort(level),
        )));
        app.set_persistent(persistent);
        app.begin_stream();
        app.start_agent_group(false, &[spec("a1", "Review the diff", false)]);
        let row = |app: &App| plain(&footer_model_line(app, 120));
        assert_eq!(row(&app), format!("  ◆ gpt-6.3-astra {lead}"));
        app.open_agent_view("a1");
        assert_eq!(row(&app), format!("  ◆ gpt-6.3-astra {agent}"));
    }
}

#[test]
fn the_model_row_shows_the_speed_tier_beside_the_thinking_mode() {
    // A selected speed tier wears its name right after the thinking mode —
    // `{model} {mode} {tier}` — so fast mode is always visible
    // (docs/llm/fast-mode.md); standard shows nothing.
    use crate::llm::{ReasoningEffort, ReasoningSupport, ServiceTier, SpeedState, ThinkingMode};
    let mut app = with_session();
    app.set_thinking(Some((
        ReasoningSupport {
            efforts: vec![ReasoningEffort::Medium],
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        },
        ThinkingMode::Effort(ReasoningEffort::Medium),
    )));
    let fast = ServiceTier::new("priority", "Fast", "1.5x speed, increased usage");
    app.set_speed(SpeedState::new(vec![fast], None));
    assert_eq!(
        plain(&footer_model_line(&app, 60)),
        "  ◆ dummy_model_name medium",
        "standard: no tier word"
    );
    app.speed.as_mut().unwrap().toggle("priority");
    let line = footer_model_line(&app, 60);
    assert_eq!(plain(&line), "  ◆ dummy_model_name medium fast");
    // Both qualifiers — what Ctrl+T and the tier's command turn — wear one
    // colour beside the model's.
    for word in [" medium", " fast"] {
        let span = line
            .spans
            .iter()
            .find(|s| s.content == word)
            .expect("a qualifier span");
        assert_eq!(span.style.fg, Some(footer_qualifier_color()), "{word:?}");
    }
    // Without a thinking mode the tier still follows the model name.
    app.set_thinking(None);
    assert_eq!(
        plain(&footer_model_line(&app, 60)),
        "  ◆ dummy_model_name fast"
    );
    // Whatever tier a record lists wears its own name there — the word is
    // the selection's label, so a new tier needs nothing of the footer.
    let ultrafast = ServiceTier::new("ultrafast", "Ultrafast", "The fastest available responses.");
    app.set_speed(SpeedState::new(
        vec![
            ServiceTier::new("priority", "Fast", "1.5x speed, increased usage"),
            ultrafast,
        ],
        Some("ultrafast".to_string()),
    ));
    assert_eq!(
        plain(&footer_model_line(&app, 60)),
        "  ◆ dummy_model_name ultrafast"
    );
}
