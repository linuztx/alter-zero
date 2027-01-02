//! The startup banner (`docs/screen/header.md`, `docs/screen/mascot.md`).

use super::*;
use crate::app::Mascot;
use crate::ui::palette::palette;
use crate::ui::theme::{footer_color, header_meta_color};
use crate::ui::wrap::cols;

#[test]
fn transcript_opens_with_the_header_banner() {
    // The Ctrl+O overlay shows the same conversation the inline view
    // holds, and that conversation opens with the startup banner
    // (docs/screen/header.md): the transcript's first rows are the banner plus a
    // blank spacer, then the history walk.
    let app = transcript_fixture();
    let lines = transcript_lines(&app, 80);
    let banner = header_lines(&app, 80);
    assert!(!banner.is_empty());
    let head: Vec<String> = lines.iter().take(banner.len()).map(plain).collect();
    let want: Vec<String> = banner.iter().map(plain).collect();
    assert_eq!(head, want, "the banner tops the transcript");
    assert_eq!(
        plain(&lines[banner.len()]).trim(),
        "",
        "a spacer divides the banner from the conversation"
    );
    let texts: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert!(texts.iter().any(|t| t == "❯ hello"), "{texts:?}");
}

#[test]
fn startup_notice_is_one_dim_indented_row() {
    // The checkpoint pre-flight's `Snapshotting …` line
    // (docs/sessions/checkpoint.md): scrollback chrome committed above the banner,
    // wearing the banner's indent and dim meta colour so the two read as one
    // block; a narrow width truncates rather than wrapping, because the row
    // is a status, not prose.
    let notice = "Snapshotting 326 files (7.9 MB) for checkpoints…";
    let lines = startup_notice_lines(notice, 90);
    assert_eq!(lines.len(), 1);
    assert_eq!(plain(&lines[0]), format!("  {notice}"));
    let narrow = startup_notice_lines(notice, 24);
    assert_eq!(narrow.len(), 1, "truncated, never wrapped");
    assert!(cols(&plain(&narrow[0])) <= 24, "{:?}", plain(&narrow[0]));
    assert!(plain(&narrow[0]).ends_with('…'), "{:?}", plain(&narrow[0]));
}

#[test]
fn header_shows_mascot_title_cwd_and_hint() {
    let text = header_text(&with_session(), 90);
    // The default mascot (crest) draws flush-left.
    assert!(text.contains("▙▄▙▄▟▄▟"), "crest art: {text:?}");
    assert!(text.contains("Alter Zero"), "name: {text:?}");
    assert!(
        text.contains(&format!("(v{})", env!("CARGO_PKG_VERSION"))),
        "version: {text:?}"
    );
    assert!(
        text.contains("~/alter-zero"),
        "cwd from the session: {text:?}"
    );
    assert!(
        text.contains("/ commands  @ files  ? shortcuts"),
        "the hint names the composer's three keys: {text:?}"
    );
    // The retired wordmark tiers, tagline and command-list hint are gone.
    assert!(!text.contains("autonomous ai agent"), "tagline: {text:?}");
    assert!(!text.contains("╗"), "ANSI-Shadow art: {text:?}");
    for retired in ["/login", "/model", "/resume"] {
        assert!(
            !text.contains(retired),
            "the old hint's {retired}: {text:?}"
        );
    }
}

#[test]
fn header_rows_compose_art_beside_the_metadata() {
    // Row for row: `{art padded to the art width}{2-space gap}{meta}` — the
    // metadata column aligned down the block, two columns off the art's
    // right edge (the user's spec). Crest (the default) is 3 rows beside 3
    // metadata rows, so every row pairs.
    let lines = header_lines(&with_session(), 90);
    let crest = Mascot::Crest;
    let art = crest.art();
    let w = crest.art_width();
    let pad = |row: &str| format!("{row}{}", " ".repeat(w - cols(row) + 2));
    assert_eq!(
        plain(&lines[0]),
        format!("{}Alter Zero (v{})", pad(art[0]), env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(plain(&lines[1]), format!("{}~/alter-zero", pad(art[1])));
    assert_eq!(
        plain(&lines[2]),
        format!("{}/ commands  @ files  ? shortcuts", pad(art[2]))
    );
    assert_eq!(lines.len(), art.len());
}

#[test]
fn header_meta_block_seats_lower_beside_a_taller_mascot() {
    // A mascot with more rows than the metadata seats the block **centered,
    // ties resolving downward** — the text sits low rather than hanging off
    // the art's top. A session-less banner is the live case: it carries only
    // the title and the hint (no cwd row), so every 3-row mascot puts them on
    // rows 1–2 with the art's first row standing alone above.
    for mascot in Mascot::ALL {
        let mut app = App::new();
        app.set_mascot(mascot);
        let lines = header_lines(&app, 90);
        let art = mascot.art();
        assert_eq!(
            plain(&lines[0]),
            art[0],
            "{}: row 0 is art alone, unpadded",
            mascot.name()
        );
        assert!(
            plain(&lines[1]).contains("Alter Zero"),
            "{}: title on row 1",
            mascot.name()
        );
        assert!(
            plain(&lines[2]).contains("? shortcuts"),
            "{}: hint on row 2",
            mascot.name()
        );
        assert_eq!(lines.len(), art.len(), "{}", mascot.name());
    }
}

#[test]
fn header_uses_the_selected_mascot() {
    let mut app = with_session();
    app.set_mascot(Mascot::Sprout);
    let text = header_text(&app, 90);
    assert!(text.contains("▝▛▛▀▜▜▘"), "sprout art: {text:?}");
    assert!(!text.contains("▙▄▙▄▟▄▟"), "crest art gone: {text:?}");
    // A three-row mascot beside three metadata rows: no fourth row.
    assert_eq!(header_lines(&app, 90).len(), 3);
}

#[test]
fn header_title_is_bold_name_over_dim_version() {
    let lines = header_lines(&with_session(), 90);
    let name = lines[0]
        .spans
        .iter()
        .find(|s| s.content.contains("Alter Zero"))
        .expect("the name span");
    assert!(
        name.style.add_modifier.contains(Modifier::BOLD),
        "the name is bold"
    );
    let version = lines[0]
        .spans
        .iter()
        .find(|s| s.content.contains("(v"))
        .expect("the version span");
    assert_eq!(
        version.style.fg,
        Some(crate::ui::theme::header_meta_color()),
        "the version is dim"
    );
}

#[test]
fn header_cwd_wears_the_footers_path_dress() {
    // The path reads the same at both ends of the screen: the banner's cwd
    // row dresses it as the footer's workspace row does, the parent folders
    // dim and the directory's name bold in the link blue
    // (docs/screen/header.md, docs/screen/footer.md).
    use ratatui::style::Modifier;
    let app = with_session();
    let lines = header_lines(&app, 90);
    let dress = |spans: &[Span<'_>]| -> Vec<(String, Option<Color>, bool)> {
        spans
            .iter()
            .filter(|s| s.content == "~/" || s.content == "alter-zero")
            .map(|s| {
                let bold = s.style.add_modifier.contains(Modifier::BOLD);
                (s.content.to_string(), s.style.fg, bold)
            })
            .collect()
    };
    let banner = dress(&lines[1].spans);
    let (dim, link) = (Some(footer_color()), Some(palette().link));
    assert_eq!(
        banner,
        [
            ("~/".to_string(), dim, false),
            ("alter-zero".to_string(), link, true)
        ]
    );
    let footer = crate::ui::footer_workspace_line(&app, 90);
    assert_eq!(banner, dress(&footer.spans), "the footer's dress");
}

#[test]
fn header_hint_dresses_its_keys_like_the_shortcuts_band() {
    // Each pair is a key in the accent beside its label in the dim — the
    // `?` band's dress for its own entries (docs/input/shortcuts.md) — so the
    // keys are what the eye finds, and the hint reads as a preview of that
    // band under every theme.
    use crate::ui::theme::{
        HEADER_HINT, header_accent_color, shortcuts_key_color, shortcuts_text_color,
    };
    for theme in crate::app::Theme::ALL {
        with_theme(theme, || {
            let lines = header_lines(&with_session(), 90);
            let hint = &lines[2];
            let span_for = |text: &str| {
                hint.spans
                    .iter()
                    .find(|s| s.content.trim() == text)
                    .unwrap_or_else(|| panic!("{theme:?}: no {text:?} span in {hint:?}"))
            };
            for (key, label) in HEADER_HINT {
                let key = span_for(key);
                assert_eq!(key.style.fg, Some(header_accent_color()), "{theme:?}");
                assert_eq!(key.style.fg, Some(shortcuts_key_color()), "{theme:?}");
                let label = span_for(label);
                assert_eq!(label.style.fg, Some(header_meta_color()), "{theme:?}");
                assert_eq!(label.style.fg, Some(shortcuts_text_color()), "{theme:?}");
            }
        });
    }
}

#[test]
fn header_hint_spaces_its_pairs_like_the_shortcuts_band() {
    // One space joins a key to its label, and the pairs sit the `?` band's
    // narrowest gutter apart (two columns), so spacing alone groups each key
    // with its label and the keys stay the only symbols on the row — no
    // separator glyph between them (docs/screen/header.md).
    use crate::ui::theme::{HEADER_HINT, SHORTCUTS_MIN_GUTTER};
    const {
        assert!(
            SHORTCUTS_MIN_GUTTER > 1,
            "the pairs sit wider apart than a key and its label"
        );
    }
    let pairs: Vec<String> = HEADER_HINT
        .iter()
        .map(|(key, label)| format!("{key} {label}"))
        .collect();
    let want = pairs.join(&" ".repeat(SHORTCUTS_MIN_GUTTER));
    let row = plain(&header_lines(&with_session(), 90)[2]);
    assert!(row.ends_with(&want), "{row:?} ends with {want:?}");
}

#[test]
fn header_hint_keys_open_what_they_name() {
    // The hint is a promise about the composer: from a fresh one, each key
    // it shows opens the band its label names — `/` the command palette,
    // `@` the file picker, `?` the shortcuts band. A key rebound, or a band
    // that stopped opening on it, fails here rather than on the user who
    // pressed what the banner said.
    use crate::ui::theme::HEADER_HINT;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for (key, label) in HEADER_HINT {
        let opened = |app: &App| match *label {
            "commands" => app.command_menu.is_some(),
            "files" => app.file_search.is_some(),
            "shortcuts" => app.shortcuts_open,
            other => panic!("the banner names {other:?}; teach this test what opens it"),
        };
        let mut app = with_session();
        assert!(!opened(&app), "{label} open before {key} was pressed");
        let mut chars = key.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            panic!("the hint key {key:?} is not one keystroke");
        };
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        assert!(opened(&app), "{key} did not open the {label}");
    }
}

#[test]
fn header_mascot_carries_the_banner_gradient() {
    let lines = header_lines(&with_session(), 90);
    // Row 0 starts at column 0 (gradient t=0) → the exact cyan endpoint.
    let first = lines[0].spans.first().expect("an art span");
    assert_eq!(
        first.style.fg,
        Some(crate::ui::theme::header_gradient_start()),
        "the art starts at the accent (Mocha's sky)"
    );
    // Some art cell reaches the block's far edge (t=1) → the exact blue
    // endpoint.
    let has_blue = lines.iter().any(|l| {
        l.spans
            .iter()
            .any(|s| s.style.fg == Some(crate::ui::theme::header_gradient_end()))
    });
    assert!(has_blue, "the art ends at the link blue");
}

#[test]
fn header_art_rows_render_verbatim() {
    // Leading spaces survive (a `\`-continued literal would strip them and
    // shift the glyphs left) — each line's art prefix is the row exactly,
    // whatever rows the centered metadata block lands beside.
    for mascot in Mascot::ALL {
        let mut app = with_session();
        app.set_mascot(mascot);
        let lines = header_lines(&app, 90);
        for (i, art) in mascot.art().iter().enumerate() {
            assert!(
                plain(&lines[i]).starts_with(art),
                "{} art row {i} rendered verbatim: {:?}",
                mascot.name(),
                plain(&lines[i])
            );
        }
    }
}

#[test]
fn header_falls_back_to_a_text_badge_when_very_narrow() {
    let width = 20;
    let lines = header_lines(&with_session(), width);
    let text = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
    assert!(
        !text.contains('█'),
        "no room for the mascot at {width}: {text:?}"
    );
    assert!(text.contains("Alter Zero"), "text badge: {text:?}");
    assert!(
        text.contains(env!("CARGO_PKG_VERSION")),
        "version: {text:?}"
    );
    for line in &lines {
        assert!(
            cols(&plain(line)) <= width as usize,
            "fits {width}: {line:?}"
        );
    }
}

#[test]
fn header_without_a_session_still_shows_mascot_and_version() {
    let text = header_text(&App::new(), 90);
    assert!(text.contains('█'), "art still drawn: {text:?}");
    assert!(
        text.contains(env!("CARGO_PKG_VERSION")),
        "version: {text:?}"
    );
    assert!(
        !text.contains("~/"),
        "no cwd row without a session: {text:?}"
    );
    assert!(
        text.contains("/ commands  @ files  ? shortcuts"),
        "the hint still shows: {text:?}"
    );
}

#[test]
fn header_avoids_the_smoke_reserved_strings() {
    // The banner shares the screen with the smoke suite's structural
    // counters (docs/screen/header.md, smoke Phases 11/16/17): it must never carry
    // these markers, nor a full `─` rule / bare `❯` row.
    for width in [16u16, 24, 50, 90] {
        for mascot in Mascot::ALL {
            let mut app = with_session();
            app.set_mascot(mascot);
            let lines = header_lines(&app, width);
            let text = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
            for banned in [
                "for commands",
                "dummy_model_name",
                "Happy",
                "Done for",
                "esc to interrupt",
                "Conversation interrupted",
            ] {
                assert!(
                    !text.contains(banned),
                    "width {width} {} leaks {banned:?}: {text:?}",
                    mascot.name()
                );
            }
            for line in &lines {
                let row = plain(line);
                let trimmed = row.trim();
                let is_rule = !trimmed.is_empty() && trimmed.chars().all(|c| c == '─');
                assert!(!is_rule, "width {width} drew a rule row: {row:?}");
                assert_ne!(trimmed, "❯", "width {width} drew a bare prompt row");
            }
        }
    }
}

// --- the banner-topped repaint tail (docs/screen/header.md) ---

#[test]
fn banner_tail_restores_the_banner_over_the_rebuilt_tail() {
    // Every purge rebuild reconstructs scrollback from nothing, so the
    // banner unconditionally tops it — banner, spacer, then the tail.
    let out = banner_tail(
        vec![Line::raw("LOGO"), Line::raw("meta")],
        vec![Line::raw("❯ hi"), Line::raw("ok")],
    );
    let texts: Vec<String> = out.iter().map(plain).collect();
    assert_eq!(texts, ["LOGO", "meta", "", "❯ hi", "ok"]);
}

#[test]
fn banner_tail_never_clips() {
    // The banner tops the fresh scrollback whatever the conversation's
    // length (the tail itself is already capped by the rebuild's budget).
    let tail: Vec<Line<'static>> = (0..100).map(|i| Line::raw(format!("r{i}"))).collect();
    let out = banner_tail(vec![Line::raw("LOGO")], tail);
    assert_eq!(out.len(), 102, "banner + spacer + every tail row");
    assert_eq!(plain(&out[0]), "LOGO");
}

// --- the startup header banner (docs/screen/header.md) ---

/// The whole banner as one plain string (rows joined by newlines).
fn header_text(app: &App, width: u16) -> String {
    header_lines(app, width)
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn startup_paragraph_wraps_under_the_banner_indent() {
    // Startup prose is meant to be read in full, so it wraps where the
    // status notice clamps: every row
    // wears the banner's indent and dim meta colour, no row is wider than the
    // terminal, and no word is lost at any width.
    let text = "Alter Zero sends one anonymous ping a day so its users can be counted, never your prompts.";
    let wide = startup_paragraph_lines(text, 120);
    assert_eq!(wide.len(), 1);
    assert_eq!(plain(&wide[0]), format!("  {text}"));
    let narrow = startup_paragraph_lines(text, 40);
    assert!(narrow.len() > 1, "wrapped, never clamped: {narrow:?}");
    for line in &narrow {
        let row = plain(line);
        assert!(row.starts_with("  "), "{row:?}");
        assert!(cols(&row) <= 40, "{row:?}");
        for span in line.spans.iter().filter(|s| !s.content.trim().is_empty()) {
            assert_eq!(span.style.fg, Some(header_meta_color()), "{row:?}");
        }
    }
    let joined = narrow
        .iter()
        .map(|l| plain(l).trim().to_string())
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(joined, text, "every word survives");
    // Even a width too narrow for the indent yields rows, never a panic or
    // an empty result (the render pipeline's extreme-size rule).
    assert!(!startup_paragraph_lines(text, 1).is_empty());
    assert!(!startup_paragraph_lines(text, 0).is_empty());
}

#[test]
fn telemetry_card_keeps_every_disclosure_and_opt_out_character_at_all_widths() {
    let compact = |text: &str| {
        text.chars()
            .filter(|c| !c.is_whitespace() && !"╭╮╰╯─│*`".contains(*c))
            .collect::<String>()
    };
    for changed in [false, true] {
        let expected = compact(&format!("Telemetry{}", crate::telemetry::notice(changed)));
        assert!(telemetry_notice_lines(0, changed).is_empty());
        for width in 1..=160 {
            let lines = telemetry_notice_lines(width, changed);
            let rendered: String = lines.iter().map(plain).collect();
            assert_eq!(
                compact(&rendered),
                expected,
                "lost content at width {width}"
            );
            for line in &lines {
                assert!(
                    line.width() <= usize::from(width),
                    "overflow at {width}: {line:?}"
                );
            }
        }
        let wide = telemetry_notice_lines(120, changed);
        assert!(
            wide.iter().all(|line| line.width() <= 78),
            "bounded reading width"
        );
        assert_eq!(wide.len(), 9, "the card stays compact on a normal terminal");
    }
}

#[test]
fn telemetry_card_uses_the_active_theme_for_title_border_and_commands() {
    use crate::ui::theme::{border_color, header_accent_color, telemetry_text_color};

    for theme in crate::app::Theme::ALL {
        with_theme(theme, || {
            let lines = telemetry_notice_lines(80, false);
            let span_for = |needle: &str| {
                lines
                    .iter()
                    .flat_map(|line| &line.spans)
                    .find(|span| span.content.contains(needle))
                    .unwrap_or_else(|| panic!("missing {needle}"))
            };
            let title = span_for("Telemetry");
            assert_eq!(title.style.fg, Some(header_accent_color()));
            assert!(title.style.add_modifier.contains(Modifier::BOLD));
            assert_eq!(span_for("╭").style.fg, Some(border_color()));
            assert_eq!(span_for("Shares").style.fg, Some(telemetry_text_color()));
            assert!(
                span_for("Never")
                    .style
                    .add_modifier
                    .contains(Modifier::BOLD)
            );
            for command in ["/settings", "ALTER_ZERO_TELEMETRY=0"] {
                assert_eq!(span_for(command).style.fg, Some(header_accent_color()));
            }
        });
    }
}

#[test]
fn update_card_keeps_every_character_at_all_widths_and_shares_the_telemetry_chrome() {
    use crate::update::{DEFAULT_REPO_URL, PackageManager, notice, update_command};

    let compact = |text: &str| {
        text.chars()
            .filter(|c| !c.is_whitespace() && !"╭╮╰╯─│*`".contains(*c))
            .collect::<String>()
    };
    // The card's own command, and the longest a package manager names.
    for command in [
        update_command("alter-zero", None),
        update_command("alter-zero", Some(PackageManager::Npm)),
    ] {
        let expected = compact(&format!(
            "Update available{}",
            notice("0.1.0", "0.2.0", DEFAULT_REPO_URL, &command)
        ));
        assert!(update_notice_lines(0, "0.1.0", "0.2.0", DEFAULT_REPO_URL, &command).is_empty());
        for width in 1..=160 {
            let lines = update_notice_lines(width, "0.1.0", "0.2.0", DEFAULT_REPO_URL, &command);
            let rendered: String = lines.iter().map(plain).collect();
            assert_eq!(
                compact(&rendered),
                expected,
                "lost content at width {width} for {command}"
            );
            for line in &lines {
                assert!(
                    line.width() <= usize::from(width),
                    "overflow at {width}: {line:?}"
                );
            }
        }
    }
    let wide = update_notice_lines(
        120,
        "0.1.0",
        "0.2.0",
        DEFAULT_REPO_URL,
        &update_command("alter-zero", None),
    );
    assert!(
        wide.iter().all(|line| line.width() <= 78),
        "bounded reading width"
    );
    assert_eq!(wide.len(), 7, "the card stays compact on a normal terminal");
    // The same chrome as the telemetry card: one builder, two texts.
    let telemetry = telemetry_notice_lines(120, false);
    assert_eq!(
        plain(&wide[0]).chars().next(),
        plain(&telemetry[0]).chars().next()
    );
    assert_eq!(
        plain(&wide[wide.len() - 1]),
        plain(&telemetry[telemetry.len() - 1])
    );
}

#[test]
fn update_card_uses_the_active_theme_for_title_border_and_commands() {
    use crate::ui::theme::{border_color, header_accent_color, telemetry_text_color};
    use crate::update::DEFAULT_REPO_URL;

    for theme in crate::app::Theme::ALL {
        with_theme(theme, || {
            let lines = update_notice_lines(
                80,
                "0.1.0",
                "0.2.0",
                DEFAULT_REPO_URL,
                &crate::update::update_command("alter-zero", None),
            );
            let span_for = |needle: &str| {
                lines
                    .iter()
                    .flat_map(|line| &line.spans)
                    .find(|span| span.content.contains(needle))
                    .unwrap_or_else(|| panic!("missing {needle}"))
            };
            let title = span_for("Update available");
            assert_eq!(title.style.fg, Some(header_accent_color()));
            assert!(title.style.add_modifier.contains(Modifier::BOLD));
            assert_eq!(span_for("╭").style.fg, Some(border_color()));
            assert_eq!(span_for("running").style.fg, Some(telemetry_text_color()));
            assert!(
                span_for("v0.2.0")
                    .style
                    .add_modifier
                    .contains(Modifier::BOLD),
                "the new version is the one thing to see"
            );
            // The wrapper splits a code span at its space, so the command's
            // second word stands for it; the title's `Update` is capitalised.
            for command in ["update", "/settings", "ALTER_ZERO_UPDATE_CHECK=0"] {
                assert_eq!(span_for(command).style.fg, Some(header_accent_color()));
            }
        });
    }
}

// --- the live banner: the mascot in motion (docs/screen/mascot-animation.md) ---

use crate::app::{MASCOT_GREETING_MS, MascotPose, MascotShine, ShineBand};
use crate::ui::header::header_lines_posed;

/// The seed the animated fixtures run on.
const MOTION_SEED: u64 = 0x5EED;

/// An app whose mascot animates, `at` milliseconds into its timeline.
fn animated(mascot: Mascot, at: u64) -> App {
    let mut app = with_session();
    app.set_mascot(mascot);
    app.seed_mascot_motion(MOTION_SEED);
    app.set_mascot_clock(Duration::from_millis(at));
    app
}

/// The first millisecond of `mascot`'s greeting at which its pose satisfies
/// `wanted` — found on the timeline, so no test spells the script's times.
fn pose_time(mascot: Mascot, wanted: impl Fn(&MascotPose) -> bool) -> u64 {
    (0..MASCOT_GREETING_MS)
        .find(|&at| wanted(&mascot.pose(MOTION_SEED, Duration::from_millis(at))))
        .unwrap_or_else(|| panic!("{}: no such pose in the greeting", mascot.name()))
}

/// When the crest's eyes are shut.
fn crest_blinks_at() -> u64 {
    pose_time(Mascot::Crest, |pose| pose.art[1] == "▝▜█████▛▘")
}

/// A line's cells: each glyph with the colour it is drawn in.
fn cells(line: &Line) -> Vec<(String, Option<Color>)> {
    line.spans
        .iter()
        .flat_map(|span| {
            span.content
                .graphemes(true)
                .map(|g| (g.to_string(), span.style.fg))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The broad sweep `progress` of the way across.
fn sweep(progress: f32) -> MascotShine {
    MascotShine {
        band: ShineBand::Sweep,
        progress,
    }
}

/// How far `color` sits from `other`, summed over the three channels.
fn distance(color: Option<Color>, other: Color) -> u32 {
    let (r, g, b) = rgb_of(color.expect("a coloured cell"));
    let (or, og, ob) = rgb_of(other);
    u32::from(r.abs_diff(or)) + u32::from(g.abs_diff(og)) + u32::from(b.abs_diff(ob))
}

#[test]
fn the_committed_banner_wears_the_rest_pose_whatever_the_clock_says() {
    // `header_lines` is what reaches scrollback, the Ctrl+O transcript and
    // an export. Scrollback cannot be repainted, so a blink committed there
    // would be shut eyes for the rest of the session.
    let app = animated(Mascot::Crest, crest_blinks_at());
    assert_ne!(
        app.banner_pose(),
        MascotPose::rest(Mascot::Crest),
        "the fixture is mid-blink"
    );
    let still = with_session();
    assert_eq!(header_lines(&app, 90), header_lines(&still, 90));
    let mut block = header_lines(&still, 90);
    block.push(Line::default());
    assert_eq!(
        banner_block_lines(&app, 90),
        block,
        "the banner over its spacer"
    );
    assert_eq!(
        banner_tail(header_lines(&still, 90), Vec::new()),
        block,
        "exactly what a rebuild of an empty conversation writes"
    );
}

#[test]
fn the_live_banner_draws_the_pose_beside_unmoved_metadata() {
    let app = animated(Mascot::Crest, crest_blinks_at());
    let frame = banner_frame_lines(&app, 90);
    let rest = banner_block_lines(&app, 90);
    assert_eq!(frame.len(), rest.len(), "a pose never changes the height");
    assert!(
        plain(&frame[1]).starts_with("▝▜█████▛▘  ~/alter-zero"),
        "{:?}",
        plain(&frame[1])
    );
    // Only the eyes' two cells differ, on the one row they sit in.
    for (row, (now, was)) in frame.iter().zip(&rest).enumerate() {
        let changed: Vec<usize> = cells(now)
            .iter()
            .zip(cells(was))
            .enumerate()
            .filter(|(_, (a, b))| **a != *b)
            .map(|(col, _)| col)
            .collect();
        let want: &[usize] = if row == 1 { &[2, 6] } else { &[] };
        assert_eq!(changed, want, "row {row}");
    }
    assert_eq!(frame.last(), Some(&Line::default()), "the spacer row");
}

#[test]
fn no_pose_moves_the_metadata_or_the_banners_shape() {
    // Whatever a frame draws, the title, the cwd and the hint stay on their
    // rows at their column, and the banner keeps its height: the composer
    // under it never shifts for a blink — nor for an entrance, one of
    // whose frames is a block with only a spark in it, nor for a big move,
    // one of whose frames is an empty block.
    for mascot in Mascot::ALL {
        let mut app = with_session();
        app.set_mascot(mascot);
        let rest = header_lines(&app, 90);
        let column = mascot.art_width();
        let big_moves = mascot.big_moves().into_iter().flatten();
        for art in mascot
            .motion_frames()
            .into_iter()
            .chain(mascot.entrance_frames())
            .chain(big_moves.map(|(art, _, _)| art))
        {
            let pose = MascotPose {
                art: art.try_into().expect("three rows"),
                ..MascotPose::rest(mascot)
            };
            let lines = header_lines_posed(&app, mascot, &pose, 90);
            assert_eq!(lines.len(), rest.len(), "{}: {art:?}", mascot.name());
            for (i, (line, was)) in lines.iter().zip(&rest).enumerate() {
                let (now, was) = (cells(line), cells(was));
                assert_eq!(
                    &now[column.min(now.len())..],
                    &was[column.min(was.len())..],
                    "{}: {art:?} row {i}",
                    mascot.name()
                );
                assert!(
                    plain(line).starts_with(art[i]),
                    "{}: {art:?} row {i} drawn verbatim",
                    mascot.name()
                );
            }
        }
    }
}

#[test]
fn a_banner_with_nothing_moving_is_the_committed_banner() {
    // Standing still, the live block is the block scrollback holds — so a
    // frame at rest repaints nothing at all.
    let moving = crest_blinks_at();
    // Not seeded.
    let mut unseeded = with_session();
    unseeded.set_mascot_clock(Duration::from_millis(moving));
    // The row off.
    let mut off = animated(Mascot::Crest, moving);
    off.settings_mut().animate_mascot = false;
    // A conversation under it.
    let mut busy = animated(Mascot::Crest, moving);
    busy.record_user_message("hi");
    // Between clips.
    let rested = animated(Mascot::Crest, 0);
    for (what, app) in [
        ("unseeded", unseeded),
        ("row off", off),
        ("a conversation", busy),
        ("between clips", rested),
    ] {
        assert_eq!(
            banner_frame_lines(&app, 90),
            banner_block_lines(&app, 90),
            "{what}"
        );
    }
}

#[test]
fn a_sweep_lights_the_art_under_its_band_and_nothing_else() {
    use crate::ui::theme::{header_gradient_at, mascot_shine_color};
    let mascot = Mascot::Crest;
    let middle = pose_time(mascot, |pose| pose.shine.is_some_and(|s| s.progress >= 0.5));
    let app = animated(mascot, middle);
    let frame = banner_frame_lines(&app, 90);
    let rest = banner_block_lines(&app, 90);
    // Light only: not a glyph changes.
    let text = |lines: &[Line]| lines.iter().map(plain).collect::<Vec<_>>();
    assert_eq!(text(&frame), text(&rest));
    let width = mascot.art_width();
    let (lit, unlit) = (cells(&frame[1]), cells(&rest[1]));
    // The band is over the art's middle: those cells sit nearer the
    // highlight than their own gradient colour, the far edges do not move…
    let highlight = mascot_shine_color();
    assert!(
        distance(lit[width / 2].1, highlight) < distance(unlit[width / 2].1, highlight) / 2,
        "{lit:?}"
    );
    assert_eq!(lit[0].1, Some(header_gradient_at(0, width)), "{lit:?}");
    // …and the light falls off smoothly to either side of its crest.
    let glow: Vec<u32> = (0..width)
        .map(|col| distance(lit[col].1, header_gradient_at(col, width)))
        .collect();
    let crest = glow.iter().copied().max().unwrap();
    let peak = glow.iter().position(|&g| g == crest).unwrap();
    assert!(glow[..=peak].windows(2).all(|p| p[0] <= p[1]), "{glow:?}");
    assert!(glow[peak..].windows(2).all(|p| p[0] >= p[1]), "{glow:?}");
    // The metadata beside it is untouched.
    assert_eq!(&lit[width..], &unlit[width..]);
}

#[test]
fn a_sweep_is_broad_enough_to_be_seen_crossing() {
    // At its crest the sweep lights a good part of the art at once — five
    // of the nine columns a fifth of the way to the light or more — so the
    // eye follows a band across the mascot, not a cell or two that flicker.
    use crate::ui::theme::{header_gradient_at, mascot_shine_color};
    // The bloom's middle row is inked edge to edge.
    let mascot = Mascot::Bloom;
    let mut app = with_session();
    app.set_mascot(mascot);
    let width = mascot.art_width();
    let pose = MascotPose {
        shine: Some(sweep(0.5)),
        ..MascotPose::rest(mascot)
    };
    let lines = header_lines_posed(&app, mascot, &pose, 90);
    let row = cells(&lines[1]);
    let lit = (0..width)
        .filter(|&col| {
            let base = header_gradient_at(col, width);
            distance(row[col].1, base) * 5 >= distance(Some(mascot_shine_color()), base)
        })
        .count();
    assert!(lit >= 5, "{lit} of {width} columns lit: {row:?}");
}

#[test]
fn a_sweep_leans_like_a_glint() {
    // The band crosses the lower rows a little ahead of the upper ones — a
    // slanted streak, the way light catches a surface, rather than a bar.
    use crate::ui::theme::header_gradient_at;
    let mascot = Mascot::Bloom;
    let middle = pose_time(mascot, |pose| pose.shine.is_some_and(|s| s.progress >= 0.5));
    let frame = banner_frame_lines(&animated(mascot, middle), 90);
    let width = mascot.art_width();
    let brightest = |row: usize| {
        let lit = cells(&frame[row]);
        (0..width.min(lit.len()))
            .filter(|&col| lit[col].0 != " ")
            .max_by_key(|&col| distance(lit[col].1, header_gradient_at(col, width)))
            .unwrap()
    };
    assert!(brightest(1) <= brightest(0), "row 1 trails row 0");
    assert!(brightest(1) < width - 1 && brightest(1) > 0);
}

#[test]
fn a_sweep_enters_and_leaves_the_art_without_a_jump() {
    // The band starts and ends off the art, so the first and last frames of
    // a sweep are the rest colours — no cell pops as the light arrives.
    for mascot in Mascot::ALL {
        let mut app = with_session();
        app.set_mascot(mascot);
        let rest = header_lines(&app, 90);
        let entering = MascotPose {
            shine: Some(sweep(0.0)),
            ..MascotPose::rest(mascot)
        };
        assert_eq!(
            header_lines_posed(&app, mascot, &entering, 90),
            rest,
            "{}",
            mascot.name()
        );
        let leaving = MascotPose {
            shine: Some(sweep(0.999)),
            ..MascotPose::rest(mascot)
        };
        let lines = header_lines_posed(&app, mascot, &leaving, 90);
        for (line, was) in lines.iter().zip(&rest) {
            for (cell, rested) in cells(line).iter().zip(cells(was)) {
                let (Some(_), Some(rested)) = (cell.1, rested.1) else {
                    continue;
                };
                assert!(distance(cell.1, rested) <= 6, "{}: {cell:?}", mascot.name());
            }
        }
    }
}

#[test]
fn a_glow_lifts_every_cell_of_the_art_alike() {
    // A glow is the light swelling through the whole mascot, not crossing
    // it: every cell of the art is lifted the same share of the way toward
    // the highlight, the glyphs and the metadata beside them untouched.
    use crate::ui::theme::{MASCOT_SHINE_MAX_BLEND, header_gradient_at, mascot_shine_color};
    use crate::ui::wrap::lerp_color;
    for mascot in Mascot::ALL {
        let mut app = with_session();
        app.set_mascot(mascot);
        let rest = header_lines(&app, 90);
        let glowing = MascotPose {
            glow: 50,
            ..MascotPose::rest(mascot)
        };
        let lines = header_lines_posed(&app, mascot, &glowing, 90);
        let text = |lines: &[Line]| lines.iter().map(plain).collect::<Vec<_>>();
        assert_eq!(text(&lines), text(&rest), "{}: light only", mascot.name());
        let width = mascot.art_width();
        for (line, was) in lines.iter().zip(&rest) {
            let (now, was) = (cells(line), cells(was));
            for (col, (glyph, color)) in now.iter().enumerate().take(width) {
                if glyph == " " {
                    continue;
                }
                let want = lerp_color(
                    header_gradient_at(col, width),
                    mascot_shine_color(),
                    0.5 * MASCOT_SHINE_MAX_BLEND,
                );
                assert_eq!(*color, Some(want), "{}: column {col}", mascot.name());
            }
            assert_eq!(&now[width.min(now.len())..], &was[width.min(was.len())..]);
        }
    }
}

#[test]
fn the_light_lifts_the_mascot_clear_of_its_own_colour_under_every_theme() {
    // Light is brightness. The banner's light once lifted the art toward
    // the reply text, which under the default theme is about as bright as
    // the cyan end of the gradient: at full strength a lit cell stood
    // 1.05:1 against the colour it had — a change of hue that nobody saw
    // cross the mascot. At the band's crest (a glow at full strength lifts
    // every cell that far) each inked cell now stands clear of its own
    // colour, under every theme.
    use crate::ui::wrap::contrast_ratio;
    for theme in crate::app::Theme::ALL {
        with_theme(theme, || {
            for mascot in Mascot::ALL {
                let mut app = with_session();
                app.set_mascot(mascot);
                let rest = header_lines(&app, 90);
                let lit = MascotPose {
                    glow: 100,
                    ..MascotPose::rest(mascot)
                };
                let lines = header_lines_posed(&app, mascot, &lit, 90);
                let width = mascot.art_width();
                for (line, was) in lines.iter().zip(&rest) {
                    for ((glyph, now), (_, then)) in cells(line).iter().zip(cells(was)).take(width)
                    {
                        if glyph == " " {
                            continue;
                        }
                        let (Some(now), Some(then)) = (*now, then) else {
                            panic!("{theme:?} {}: an uncoloured cell", mascot.name());
                        };
                        match contrast_ratio(now, then) {
                            Some(ratio) => assert!(
                                ratio >= 1.3,
                                "{theme:?} {}: {glyph} lit {ratio:.2}:1 against its own colour",
                                mascot.name()
                            ),
                            // The terminal's own colours have no components
                            // to measure; the light still changes them.
                            None => assert_ne!(now, then, "{theme:?} {}", mascot.name()),
                        }
                    }
                }
            }
        });
    }
}

#[test]
fn a_glint_lights_a_narrow_band_from_its_own_side() {
    // A glint is the sweep's narrow, quick sibling: early on, one entering
    // from the right lights the art's right-hand cells and leaves its left
    // ones as they were — and the other way about from the left — and at
    // its brightest it lights fewer cells of a row than the sweep does.
    use crate::ui::theme::header_gradient_at;
    let mascot = Mascot::Bloom;
    let mut app = with_session();
    app.set_mascot(mascot);
    let width = mascot.art_width();
    let lit = |band: ShineBand, progress: f32| -> Vec<u32> {
        let pose = MascotPose {
            shine: Some(MascotShine { band, progress }),
            ..MascotPose::rest(mascot)
        };
        let lines = header_lines_posed(&app, mascot, &pose, 90);
        let row = cells(&lines[1]);
        (0..width)
            .map(|col| distance(row[col].1, header_gradient_at(col, width)))
            .collect()
    };
    let from_right = lit(ShineBand::GlintFromRight, 0.3);
    assert!(
        from_right[..3].iter().all(|&lift| lift == 0),
        "{from_right:?}"
    );
    assert!(
        from_right[width - 3..].iter().any(|&lift| lift > 0),
        "{from_right:?}"
    );
    let from_left = lit(ShineBand::GlintFromLeft, 0.3);
    assert!(
        from_left[width - 3..].iter().all(|&lift| lift == 0),
        "{from_left:?}"
    );
    assert!(from_left[..3].iter().any(|&lift| lift > 0), "{from_left:?}");
    // Mid-crossing, the glint's band is the narrower of the two.
    let count = |lifts: &[u32]| lifts.iter().filter(|&&lift| lift > 0).count();
    let glint = count(&lit(ShineBand::GlintFromLeft, 0.5));
    let broad = count(&lit(ShineBand::Sweep, 0.5));
    assert!(
        glint > 0 && glint < broad,
        "glint {glint} cells, sweep {broad}"
    );
}

#[test]
fn the_live_banner_looks_toward_the_text_being_typed() {
    // Typing the first message, the mascot turns to it. It stands at the
    // screen's left edge, so a line runs off to its right: its eyes go
    // right as soon as the caret is past it, however short the message.
    let watching = |draft: &str| {
        let mut app = animated(Mascot::Crest, 20_000);
        app.input.insert_str(draft);
        app.set_mascot_clock(Duration::from_millis(20_050));
        (app, 20_050)
    };
    let eyes = |app: &App| {
        let row = plain(&banner_frame_lines(app, 90)[1]);
        row.chars().take(9).collect::<String>()
    };
    let (ahead, right, left) = ("▝▜▄███▄▛▘", "▝▜▙███▙▛▘", "▝▜▟███▟▛▘");
    // The first two characters are still under it: it looks straight ahead.
    assert_eq!(eyes(&watching("h").0), ahead);
    assert_eq!(eyes(&watching("hi").0), ahead);
    // From the third on the caret is past its middle.
    assert_eq!(eyes(&watching("hey").0), right);
    assert_eq!(eyes(&watching("hello there").0), right);
    assert_eq!(eyes(&watching(&"word ".repeat(14)).0), right);
    // It never looks left, at the edge of the screen, where there is
    // nothing: not along a line, not along a wrapped one, not at the
    // start of either.
    let (mut app, mut at) = watching(&"word ".repeat(40));
    loop {
        at += 1;
        app.set_mascot_clock(Duration::from_millis(at));
        let look = eyes(&app);
        // A blink aside, its eyes are ahead or to the right.
        if look.contains('▟') {
            assert_ne!(
                look,
                left,
                "it looked left with the caret at {:?}",
                app.input.cursor()
            );
        }
        if app.input.cursor() == 0 {
            break;
        }
        app.input.move_left();
    }
    // Back at the start of the line the caret is under it again.
    let (mut app, at) = watching("hello there");
    app.input.move_home();
    app.set_mascot_clock(Duration::from_millis(at + 50));
    assert_eq!(eyes(&app), ahead);
}

#[test]
fn glitter_twinkles_scattered_cells_of_the_art() {
    // Glitter is light and nothing else: at each step a scatter of the
    // art's cells twinkles — never a blank cell, never the metadata, never
    // most of the mascot at once — a different scatter the step after, and
    // thinner at its ends than through its middle.
    use crate::app::MASCOT_GLITTER_STEPS;
    use crate::ui::theme::header_gradient_at;
    for mascot in Mascot::ALL {
        let mut app = with_session();
        app.set_mascot(mascot);
        let rest = header_lines(&app, 90);
        let width = mascot.art_width();
        let text = |lines: &[Line]| lines.iter().map(plain).collect::<Vec<_>>();
        // The cells step `step` lights, each with how far it is lifted.
        let lit_at = |step: u32| -> Vec<((usize, usize), u32)> {
            let pose = MascotPose {
                shine: Some(MascotShine {
                    band: ShineBand::Glitter,
                    progress: (step as f32 + 0.5) / MASCOT_GLITTER_STEPS as f32,
                }),
                ..MascotPose::rest(mascot)
            };
            let lines = header_lines_posed(&app, mascot, &pose, 90);
            assert_eq!(text(&lines), text(&rest), "{}: light only", mascot.name());
            let mut lit = Vec::new();
            for (row, (line, was)) in lines.iter().zip(&rest).enumerate() {
                let (now, was) = (cells(line), cells(was));
                assert_eq!(
                    &now[width.min(now.len())..],
                    &was[width.min(was.len())..],
                    "{}: the metadata",
                    mascot.name()
                );
                for (col, (glyph, color)) in now.iter().enumerate().take(width) {
                    // The padding past a short row carries no colour.
                    if color.is_none() {
                        continue;
                    }
                    let lift = distance(*color, header_gradient_at(col, width));
                    if lift > 0 {
                        assert_ne!(glyph, " ", "{}: light on a blank cell", mascot.name());
                        lit.push(((row, col), lift));
                    }
                }
            }
            lit
        };
        let total = |lit: &[((usize, usize), u32)]| lit.iter().map(|(_, lift)| lift).sum::<u32>();
        let inked: usize = rest
            .iter()
            .map(|line| {
                cells(line)
                    .iter()
                    .take(width)
                    .filter(|(glyph, _)| glyph != " ")
                    .count()
            })
            .sum();
        let middle = MASCOT_GLITTER_STEPS / 2;
        let scatter = lit_at(middle);
        assert!(
            scatter.len() >= 2 && scatter.len() < inked,
            "{}: {} of {inked} cells lit",
            mascot.name(),
            scatter.len()
        );
        // The twinkles themselves — the cells at full strength, not the
        // afterglow of the step before — are the lesser part of the mascot.
        let brightest = scatter.iter().map(|(_, lift)| *lift).max().unwrap();
        let twinkles = scatter
            .iter()
            .filter(|(_, lift)| lift * 2 > brightest)
            .count();
        assert!(
            twinkles >= 1 && twinkles * 2 <= inked,
            "{}: {twinkles} of {inked} cells twinkle at once",
            mascot.name()
        );
        assert!(
            scatter.iter().any(|(_, lift)| lift * 2 <= brightest),
            "{}: no afterglow of the step before",
            mascot.name()
        );
        let cells_of = |lit: &[((usize, usize), u32)]| -> Vec<(usize, usize)> {
            lit.iter().map(|(cell, _)| *cell).collect()
        };
        assert_ne!(
            cells_of(&scatter),
            cells_of(&lit_at(middle + 1)),
            "{}: the same scatter twice",
            mascot.name()
        );
        let ends = total(&lit_at(0)) + total(&lit_at(MASCOT_GLITTER_STEPS - 1));
        let through = total(&lit_at(middle - 1)) + total(&scatter) + total(&lit_at(middle + 1));
        assert!(
            ends * 3 < through * 2,
            "{}: as bright at its ends ({ends}) as through its middle ({through})",
            mascot.name()
        );
    }
}

#[test]
fn a_mark_beside_the_mascot_is_drawn_in_the_light() {
    // The `z` of a snore and the `!` of a start are light, not mascot: they
    // wear the highlight, like the gem's sparks.
    use crate::app::MASCOT_LIDS;
    use crate::ui::theme::mascot_shine_color;
    let mascot = Mascot::Crest;
    let mut app = with_session();
    app.set_mascot(mascot);
    let mut seen = std::collections::BTreeSet::new();
    for art in mascot.motion_frames() {
        let pose = MascotPose {
            art: art.try_into().expect("three rows"),
            ..MascotPose::rest(mascot)
        };
        for line in header_lines_posed(&app, mascot, &pose, 90) {
            for (glyph, color) in cells(&line).into_iter().take(mascot.art_width()) {
                // A sleeper's lid is part of the mascot, not a mark beside it.
                if !glyph.trim().is_empty()
                    && !glyph
                        .chars()
                        .all(|c| ('\u{2580}'..='\u{259F}').contains(&c) || MASCOT_LIDS.contains(&c))
                {
                    assert_eq!(color, Some(mascot_shine_color()), "{glyph}");
                    seen.insert(glyph);
                }
            }
        }
    }
    let seen: String = seen.into_iter().collect();
    assert_eq!(seen, "!Zz");
}

#[test]
fn a_sleepers_lid_is_cut_out_of_the_ink() {
    // A closed eye is a thin line where the eye was — and, like the eye, it
    // is a gap in the body, not a mark on it: its cell is inked whole in
    // the colour the body wears at that column, and the line is left in the
    // ground's. So a lid is drawn in reverse; nothing else of the art is.
    use crate::app::MASCOT_LIDS;
    use crate::ui::theme::mascot_shine_color;
    let styled = |line: &Line| -> Vec<(String, Style)> {
        line.spans
            .iter()
            .flat_map(|span| {
                span.content
                    .graphemes(true)
                    .map(|g| (g.to_string(), span.style))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    for mascot in Mascot::ALL {
        let mut app = with_session();
        app.set_mascot(mascot);
        let mut lids = 0;
        for art in mascot.motion_frames() {
            // The same frame, lit: a lid takes the light the body takes.
            for glow in [0, 60] {
                let pose = MascotPose {
                    art: art.try_into().expect("three rows"),
                    glow,
                    ..MascotPose::rest(mascot)
                };
                // …and what the body would wear there, were the eye shut.
                let shut = pose.art.map(|row| -> &'static str {
                    Box::leak(row.replace(MASCOT_LIDS, "█").into_boxed_str())
                });
                let filled = MascotPose { art: shut, ..pose };
                let lines = header_lines_posed(&app, mascot, &pose, 90);
                let inked = header_lines_posed(&app, mascot, &filled, 90);
                for (line, ink) in lines.iter().zip(&inked) {
                    let width = mascot.art_width();
                    for ((glyph, style), (_, body)) in
                        styled(line).into_iter().zip(styled(ink)).take(width)
                    {
                        let lid = glyph.chars().all(|c| MASCOT_LIDS.contains(&c));
                        assert_eq!(
                            style.add_modifier.contains(Modifier::REVERSED),
                            lid,
                            "{}: {glyph:?} in {art:?}",
                            mascot.name()
                        );
                        if lid {
                            assert_eq!(style.fg, body.fg, "{}: {art:?}", mascot.name());
                            assert_ne!(style.fg, Some(mascot_shine_color()), "{}", mascot.name());
                            lids += 1;
                        }
                    }
                }
            }
        }
        // Every mascot with eyes closes them; the stone has none.
        assert_eq!(
            lids > 0,
            mascot != Mascot::Gem,
            "{}: {lids} lids",
            mascot.name()
        );
    }
}

#[test]
fn a_spark_is_drawn_in_the_sweeps_light() {
    // The gem's twinkle is light, not gem: its spark wears the highlight the
    // sweep lifts the art toward, whatever column it opens in.
    use crate::ui::theme::mascot_shine_color;
    let mascot = Mascot::Gem;
    let at = pose_time(mascot, |pose| pose.art[2].contains('✶'));
    let frame = banner_frame_lines(&animated(mascot, at), 90);
    let spark = cells(&frame[2])
        .into_iter()
        .find(|(glyph, _)| glyph == "✶")
        .expect("the open spark");
    assert_eq!(spark.1, Some(mascot_shine_color()));
    // The stone beside it keeps the gradient.
    let stone = cells(&frame[2])
        .into_iter()
        .find(|(glyph, _)| glyph == "▀")
        .expect("the gem's tip");
    assert_ne!(stone.1, Some(mascot_shine_color()));
}

#[test]
fn the_narrow_badge_has_no_art_to_move() {
    // Too narrow for the mascot, the banner is the one-line text badge:
    // nothing on it animates, and nothing is scheduled for it.
    let app = animated(Mascot::Crest, crest_blinks_at());
    assert!(banner_shows_art(&app, 90));
    assert!(!banner_shows_art(&app, 20));
    assert_eq!(banner_frame_lines(&app, 20), banner_block_lines(&app, 20));
    // The breakpoint is the banner's own.
    for width in 0..120u16 {
        let badge = !header_text(&app, width).contains('▛');
        assert_eq!(banner_shows_art(&app, width), !badge, "at {width}");
    }
}
