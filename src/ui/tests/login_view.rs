//! The inline `/login` onboarding (`docs/llm/llm.md`).

use super::*;

/// The key step's whole page height for a provider the file describes in no
/// words (see `key_onboarding_lines`); a description block grows it.
const LOGIN_KEY_ROWS: u16 = 7;

/// The row every list step's `❯` filter sits on — top(0) search(1), straight
/// under the rule. Pinned *here* rather than in the theme: it is a claim
/// about the page's shape, which is a thing to test, while the paint finds
/// its own caret seat in the page it just built (`view_prompt_row`).
const LOGIN_SEARCH_ROW: u16 = 1;

/// The row the key step's `❯` field sits on when nothing stands between it
/// and the title — top(0) title(1) gap(2) field(3). A described provider
/// pushes it down, which is the whole reason the seat is found and not
/// counted.
const LOGIN_KEY_INPUT_ROW: u16 = 3;
use crate::ui::login_view::login_key_prompt;
use crate::ui::theme::{DEVICE_CURSOR_ROW, error_color, model_meta_color, model_selected_color};

/// The row the code box's top border lands on, found by content — the page's
/// shape changes with what GitHub has answered, so a pinned row number would
/// test the layout rather than the behaviour.
fn code_box_row(buf: &Buffer, width: u16) -> u16 {
    (0..buf.area.height)
        .find(|y| row(buf, *y, width).contains('╭'))
        .expect("the code box")
}

#[test]
fn model_rows_show_marker_provider_tag_and_active_check() {
    // Selected = row 0, active = row 1 (claude-fable-5).
    let picker = model_picker(three_models(), 0, "anthropic/claude-fable-5");
    let mut buf = buffer(60, 20);
    render_model_picker(buf.area, &mut buf, &picker);
    // First list row (y = 6: rule, title, subtitle, gap, search, gap), the
    // `→` under the search line's `❯`.
    let first = row(&buf, 6, 60);
    assert!(
        first.starts_with("  → anthropic/claude-3-haiku"),
        "{first:?}"
    );
    assert!(first.contains("[openrouter]"), "provider tag: {first:?}");
    // The selected marker is cyan.
    assert_eq!(buf[(2, 6)].fg, model_selected_color());
    // The active model (row 1, y=7) carries the ✓.
    let second = row(&buf, 7, 60);
    assert!(second.contains('✓'), "active model has a check: {second:?}");
}

#[test]
fn counter_notes_more_providers_still_loading() {
    // A partial list (one provider in, another still fetching) shows the
    // list now with a dim "loading more…" hint beside the counter.
    let mut picker = model_picker(three_models(), 0, "x");
    picker.lists.push(ProviderList {
        id: "a0_venice".into(),
        name: "Agent Zero API".into(),
        source: String::new(),
        listed_at: None,
        fetching: true,
        error: None,
    });
    let mut buf = buffer(60, 15);
    render_model_picker(buf.area, &mut buf, &picker);
    let counter = (0..buf.area.height)
        .map(|y| row(&buf, y, 60))
        .find(|line| line.contains("loading more…"))
        .expect("progress while another provider loads");
    assert!(counter.contains("(1/3)"), "{counter:?}");
}

#[test]
fn a_failed_provider_and_its_reason_share_one_row_below_the_counter() {
    let mut picker = model_picker(three_models(), 0, "x");
    picker.lists.push(ProviderList {
        id: "a0_venice".into(),
        name: "Agent Zero API".into(),
        source: String::new(),
        listed_at: None,
        fetching: false,
        error: Some("HTTP 401".into()),
    });
    let lines = crate::ui::model_view::model_view_lines(&picker, 60, 200);
    let rows: Vec<_> = lines.iter().map(plain).collect();
    let counter = rows.iter().position(|s| s.contains("(1/3)")).unwrap();
    let failure = rows
        .iter()
        .position(|s| s.contains("Agent Zero API unavailable — HTTP 401"))
        .expect("provider status with its reason");
    assert!(failure > counter);
    assert!(!rows[counter].contains("Agent Zero API"));
}

#[test]
fn all_failed_picker_shows_one_red_row_per_provider() {
    let mut picker = model_picker(vec![], 0, "x");
    picker.status = ModelLoad::Error(String::new());
    picker.lists = [
        ("openrouter", "OpenRouter", "HTTP 500"),
        ("a0_venice", "Agent Zero API", "HTTP 401"),
    ]
    .map(|(id, name, error)| ProviderList {
        id: id.into(),
        name: name.into(),
        source: String::new(),
        listed_at: None,
        fetching: false,
        error: Some(error.into()),
    })
    .to_vec();
    let mut buf = buffer(60, 7);
    render_model_picker(buf.area, &mut buf, &picker);
    let errors = (0..buf.area.height)
        .filter(|&y| buf[(2, y)].fg == error_color())
        .map(|y| row(&buf, y, 60).trim().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(errors, ["OpenRouter: HTTP 500", "Agent Zero API: HTTP 401"]);
    assert!((0..buf.area.height).any(|y| row(&buf, y, 60).contains("Ctrl+R to try again")));
}

#[test]
fn render_login_provider_step_frames_lists_and_marks_configured() {
    let app = login_app_provider();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    // rule(0) ❯(1) gap(2) rows(3,4) counter(5) gap(6) path(7) nav(8)
    // rule(9).
    let mut buf = buffer(60, 10);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    assert!(row(&buf, 0, 60).starts_with('─'), "top rule");
    // The `❯` filter line, straight under the rule — no heading over it, and
    // no padding row either.
    assert!(row(&buf, LOGIN_SEARCH_ROW, 60).contains('❯'));
    // First provider row (y = LOGIN_SEARCH_ROW + 2 = 3): selected →, the name,
    // and its configured status — and nothing else. The env var it saves under
    // is named by the hint below and by the save toast; repeating it on every
    // row only crowds the list.
    let first = row(&buf, 3, 60);
    assert!(first.starts_with("  → OpenRouter"), "{first:?}");
    assert!(
        !first.contains('[') && !first.contains("OPENROUTER_API_KEY"),
        "the env var does not ride the row: {first:?}"
    );
    assert!(
        first.contains("✔ configured"),
        "a configured provider says so: {first:?}"
    );
    // Together AI (row 1, y=4) has no key — and says *that*, rather than
    // leaving the reader to notice a missing mark.
    assert!(
        row(&buf, 4, 60).contains("◯ unconfigured"),
        "{:?}",
        row(&buf, 4, 60)
    );
    // The hints name the real .env path and the step's own key grammar, the
    // last of them straight over the bottom rule.
    assert!(
        row(&buf, 7, 60).contains("Keys are saved to ~/.alter-zero/.env"),
        "hint: {:?}",
        row(&buf, 7, 60)
    );
    assert!(
        row(&buf, 8, 60).contains("esc back"),
        "{:?}",
        row(&buf, 8, 60)
    );
    assert!(row(&buf, 9, 60).starts_with('─'), "bottom rule");
}

#[test]
fn render_login_key_step_masks_the_entered_key() {
    let mut app = login_app_key();
    // Chose the highlighted provider (OpenRouter) and typed a key.
    app.key_onboarding.as_mut().unwrap().key_input = "sk-secret-1234".into();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    assert_eq!(onboarding.step, KeyStep::Key);
    let mut buf = buffer(60, LOGIN_KEY_ROWS);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    // The cyan title (row 1, straight under the top rule) names the provider.
    assert!(row(&buf, 1, 60).contains("Enter your OpenRouter API key"));
    assert!(
        painted_title_wears_the_dress(&buf, 1),
        "titles wear the theme's gradient"
    );
    // The field is masked: dots, never the plaintext key.
    let field = row(&buf, LOGIN_KEY_INPUT_ROW, 60);
    assert!(field.contains('•'), "masked: {field:?}");
    assert!(
        !field.contains("sk-secret"),
        "no plaintext leaks: {field:?}"
    );
}

#[test]
fn login_key_prompt_avoids_a_doubled_api() {
    // A provider whose name already ends in "API" doesn't gain a second one.
    assert_eq!(
        login_key_prompt("Agent Zero API"),
        "Enter your Agent Zero API key"
    );
    // A normal name still gets the "API key" suffix.
    assert_eq!(
        login_key_prompt("OpenRouter"),
        "Enter your OpenRouter API key"
    );
}

#[test]
fn render_login_key_step_shows_a_placeholder_when_empty() {
    let app = login_app_key();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let mut buf = buffer(60, LOGIN_KEY_ROWS);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    assert!(row(&buf, LOGIN_KEY_INPUT_ROW, 60).contains("paste your API key"));
}

#[test]
fn render_live_shows_the_onboarding_when_open() {
    let app = login_app_provider();
    // Its natural height, like the boundary paints it (the flow is pinned at
    // the region's bottom — the strip above it owns any slack).
    let mut buf = buffer(60, key_onboarding_height(&app, 60, 40).unwrap());
    render_live(buf.area, &mut buf, &app);
    // The onboarding stands in for the composer: top rule, `❯` filter, and
    // the provider list.
    assert!(row(&buf, 0, 60).starts_with('─'), "top rule");
    assert!(row(&buf, LOGIN_SEARCH_ROW, 60).contains('❯'), "filter line");
    assert!(row(&buf, 3, 60).contains("OpenRouter"), "a provider row");
}

#[test]
fn cursor_tracks_the_login_filter_then_the_masked_key() {
    let mut app = login_app_provider();
    app.key_onboarding.as_mut().unwrap().query = "tog".into();
    let area = Rect::new(0, 0, 60, key_onboarding_height(&app, 60, 40).unwrap());
    let (x, y) = cursor_position(area, &app);
    // indent(2) + "❯ "(2) + "tog"(3) = 7 on the filter row.
    assert_eq!((x, y), (7, LOGIN_SEARCH_ROW));
    // Advance to the key step and type: the cursor tracks the mask length.
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.step = KeyStep::Key;
        onboarding.chosen = Some(0);
        onboarding.key_input = "abcd".into();
    }
    let area = Rect::new(0, 0, 60, key_onboarding_height(&app, 60, 40).unwrap());
    let (x, y) = cursor_position(area, &app);
    // indent(2) + "❯ "(2) + 4 mask glyphs = 8 on the key row.
    assert_eq!((x, y), (8, LOGIN_KEY_INPUT_ROW));
}

#[test]
fn model_picker_shows_a_login_hint_when_no_provider_is_configured() {
    let mut app = App::new();
    app.open_model_picker("x");
    app.set_models_needs_login();
    let picker = app.model_picker.as_ref().unwrap();
    let mut buf = buffer(60, 12);
    render_model_picker(buf.area, &mut buf, picker);
    // The list area (row 6, under the header and the search line) points at
    // /login, in cyan (not a red error).
    let list = row(&buf, 6, 60);
    assert!(list.contains("run /login"), "{list:?}");
    assert_eq!(buf[(2, 6)].fg, model_selected_color());
    // No counter or model-name line when there's nothing selectable.
    let text = (0..12)
        .map(|y| row(&buf, y, 60))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!text.contains("(1/"), "no counter: {text}");
    assert!(!text.contains("Model Name"), "no model name: {text}");
}

fn login_app_key() -> App {
    let mut app = login_app_provider();
    // Advance to the masked key step for the highlighted provider (index 0).
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::Key;
    onboarding.chosen = Some(0);
    app
}

// --- the no-match provider page collapses its empty counter (docs/llm/llm.md) ---

#[test]
fn an_unmatched_provider_filter_collapses_to_placeholder_and_hint() {
    // No provider matched: the blank counter collapses into the single gap
    // that carries the placeholder to the hint (the `/model` picker's rule).
    let mut app = login_app_provider();
    app.key_onboarding.as_mut().expect("open").query = "zzz".to_string();
    let onboarding = app.key_onboarding.as_ref().expect("open");
    let texts: Vec<String> = crate::ui::login_view::key_onboarding_lines(onboarding, 78, 200)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let is_rule = |t: &str| !t.is_empty() && t.chars().all(|c| c == '─');
    assert_eq!(texts.len(), 8, "the collapsed page is 8 rows: {texts:?}");
    assert!(is_rule(&texts[0]), "{texts:?}");
    assert!(texts[1].contains('❯'), "{texts:?}");
    assert_eq!(texts[2], "", "{texts:?}");
    assert!(texts[3].contains("No matching providers"), "{texts:?}");
    assert_eq!(texts[4], "", "one gap under the placeholder: {texts:?}");
    assert!(texts[5].contains("Keys are saved"), "the hint: {texts:?}");
    assert!(texts[6].contains("esc back"), "the key hint: {texts:?}");
    assert!(is_rule(&texts[7]), "{texts:?}");
}

#[test]
fn every_login_page_hugs_its_frame() {
    // Each step's first row of content sits straight under the opening rule
    // and its last straight over the closing one — the lists' `❯` filter and
    // hint, the titled pages' title and hint — never a padding row.
    use crate::ui::login_view::key_onboarding_lines;
    let mut no_match = login_app_provider();
    no_match.key_onboarding.as_mut().unwrap().query = "zzz".into();
    let mut waiting = login_app_subscription();
    {
        let onboarding = waiting.key_onboarding.as_mut().unwrap();
        onboarding.step = KeyStep::Device;
        onboarding.device = Some(crate::app::DeviceLogin {
            provider_name: "GitHub Copilot".into(),
            ..Default::default()
        });
    }
    let mut failed = login_app_device();
    failed.fail_device_login("it went wrong");
    for (what, app) in [
        ("the method root", login_app()),
        ("the subscription list", login_app_subscription()),
        ("the provider list", login_app_provider()),
        ("a provider filter matching nothing", no_match),
        ("the sign-in method choice", login_app_signin_method()),
        ("a device page waiting for its code", waiting),
        ("a device page showing its code", login_app_device()),
        ("a failed sign-in", failed),
        ("the key step", login_app_key()),
        ("a described key step", login_app_described()),
    ] {
        let onboarding = app.key_onboarding.as_ref().expect("open");
        assert_frame_hugs_content(what, &key_onboarding_lines(onboarding, 78, 200));
    }
}

#[test]
fn no_login_page_ever_stacks_two_blank_rows() {
    let mut app = login_app_provider();
    for query in ["", "open", "zzz"] {
        app.key_onboarding.as_mut().expect("open").query = query.to_string();
        let onboarding = app.key_onboarding.as_ref().expect("open");
        let texts: Vec<String> = crate::ui::login_view::key_onboarding_lines(onboarding, 78, 200)
            .iter()
            .map(|l| plain(l).trim_end().to_string())
            .collect();
        for pair in texts.windows(2) {
            assert!(
                !(pair[0].is_empty() && pair[1].is_empty()),
                "query {query:?} stacked two blank rows: {texts:?}"
            );
        }
    }
}

#[test]
fn the_env_path_hint_wraps_at_narrow_widths() {
    // "Keys are saved to {path}" names where the secret lives — the path is
    // the tail, so it was the first thing a narrow terminal lost. It sits
    // below the cursor's search row, so wrapping it moves nothing above.
    use crate::ui::login_view::key_onboarding_lines;
    let mut app = login_app_provider();
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.env_path = "~/.config/alter-zero/deeply/nested/credentials.env".into();
    let lines = key_onboarding_lines(onboarding, 40, 200);
    for line in &lines {
        assert!(
            crate::ui::wrap::cols(plain(line).trim_end()) <= 40,
            "no row leaks past the width: {:?}",
            plain(line)
        );
    }
    // A path is one long word, so the wrap hard-breaks it mid-token;
    // stripping spaces reassembles the pieces regardless of where they broke.
    let all = lines
        .iter()
        .map(plain)
        .collect::<Vec<_>>()
        .join("")
        .replace(' ', "");
    assert!(
        all.contains("credentials.env"),
        "the path's tail survives: {lines:#?}"
    );
}

#[test]
fn a_cut_provider_name_ends_with_an_ellipsis() {
    use crate::ui::login_view::key_onboarding_lines;
    let mut app = login_app_provider();
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.providers[0].name = "An Extremely Long Provider Display Name".into();
    let lines = key_onboarding_lines(onboarding, 30, 200);
    // 38 columns of name into a 30-column row: the marker and the ✓ keep
    // their seats and the name shows its cut.
    let row = lines
        .iter()
        .map(plain)
        .find(|l| l.contains("An E"))
        .expect("the provider row");
    assert!(row.contains('…'), "the name marks its cut: {row:?}");
    assert!(
        crate::ui::wrap::cols(row.trim_end()) <= 30,
        "the row still fits the width: {row:?}"
    );
}

// --- the method root and the subscription half (docs/providers/copilot.md) ---

#[test]
fn the_method_root_is_a_titled_question_with_no_filter() {
    // The user's mock: a title, a gap, the three ways in under it with the
    // `→` inset like every picker's, a gap, the hint. No `❯` filter — three
    // rows are a question, not a list to search — and no `(1/3)` counter.
    let app = login_app();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let lines = crate::ui::login_view::key_onboarding_lines(onboarding, 70, 200);
    let texts: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let rule = "─".repeat(70);
    assert_eq!(
        texts,
        [
            rule.as_str(),
            "  Select login method",
            "",
            "  → Sign in with an account",
            "    Sign in with an API key",
            "    Sign in with a local model",
            "",
            "  ↑↓ navigate  enter select  escape/ctrl+c cancel",
            rule.as_str(),
        ]
    );
    assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
}

#[test]
fn the_method_root_hides_the_cursor_like_the_method_choice() {
    // Nothing to type into — the sign-in method choice's rule.
    let app = login_app();
    assert!(!cursor_visible(&app), "a question, not a field");
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let rows = crate::ui::login_view::key_onboarding_lines(onboarding, 70, 200).len() as u16;
    let (_, y) = cursor_position(Rect::new(0, 0, 70, rows), &app);
    assert_eq!(y, DEVICE_CURSOR_ROW, "the title, under the top rule");
}

#[test]
fn a_tiny_terminal_keeps_the_root_question_and_seats_the_cursor_on_its_title() {
    // On a terminal too short for the root page it sheds rows the compact
    // pages' way — the rules, the rows down to the highlighted one, the hint
    // — and never its title, which says what the rows answer. Once the top
    // rule has gone the title is the first row, and the hidden cursor follows
    // it there rather than landing on an answer.
    let app = login_app();
    for height in 1..=12_u16 {
        let texts = login_page_at(&app, 70, height);
        assert!(texts.len() <= usize::from(height), "{height}: {texts:#?}");
        let title = texts
            .iter()
            .position(|t| t == "  Select login method")
            .unwrap_or_else(|| panic!("{height}: the title stays: {texts:#?}"));
        if height >= 2 {
            assert!(
                texts.iter().any(|t| t == "  → Sign in with an account"),
                "{height}: the highlighted way in stays: {texts:#?}"
            );
        }
        let area = Rect::new(0, 0, 70, u16::try_from(texts.len()).expect("rows"));
        let (_, y) = cursor_position(area, &app);
        assert_eq!(usize::from(y), title, "{height}: on the title: {texts:#?}");
    }
}

#[test]
fn a_short_terminal_keeps_the_ways_in_on_screen() {
    // On seven rows the title and the gaps yield before any of the three
    // rows does, and the page still fits whole — nothing flows.
    let app = login_app();
    for height in 1..=12_u16 {
        let texts = login_page_at(&app, 70, height);
        assert!(texts.len() <= usize::from(height), "{height}: {texts:#?}");
        if height >= 2 {
            assert!(
                texts.iter().any(|t| t == "  → Sign in with an account"),
                "{height}: the highlighted row stays: {texts:#?}"
            );
        }
        assert!(
            crate::ui::view_flow(&app, 70, height, 1000).is_none(),
            "{height}: nothing flows"
        );
    }
    let seven = login_page_at(&app, 70, 7);
    for way in ["an account", "an API key", "a local model"] {
        assert!(
            seven
                .iter()
                .any(|t| t.ends_with(&format!("Sign in with {way}"))),
            "seven rows keep all three ways in: {seven:#?}"
        );
    }
}

#[test]
fn the_subscription_step_lists_each_row_under_its_filter() {
    let app = login_app_subscription();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    // rule(0) ❯(1) gap(2) row(3) counter(4) gap(5) hint(6) rule(7).
    let mut buf = buffer(70, 8);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    assert!(row(&buf, LOGIN_SEARCH_ROW, 70).contains('❯'), "the filter");
    let entry = row(&buf, 3, 70);
    assert!(entry.starts_with("  → GitHub Copilot"), "{entry:?}");
    assert!(
        !entry.contains("Sign in with your GitHub account"),
        "the row is the name and its status, not a sentence: {entry:?}"
    );
    assert!(
        entry.contains("✔ configured"),
        "already signed in: {entry:?}"
    );
    assert!(row(&buf, 4, 70).contains("(1/1)"), "the counter");
    assert!(row(&buf, 6, 70).contains("enter sign in"), "the hint");
}

#[test]
fn a_subscription_is_still_findable_by_words_the_row_no_longer_shows() {
    // A query matching only the description finds the row even on a
    // terminal too short to show its detail.
    let mut app = login_app_subscription();
    let onboarding = app.key_onboarding.as_mut().unwrap();
    let described = onboarding.subscriptions[0].description.clone();
    assert!(
        described.contains("GitHub"),
        "the fixture's description: {described:?}"
    );
    onboarding.query = "sign in with your github".to_string();
    assert_eq!(
        onboarding.subscription_matches().len(),
        1,
        "a description-only query still finds its row"
    );
    // And the row it finds still shows none of those words.
    let mut buf = buffer(70, 8);
    render_key_onboarding(buf.area, &mut buf, app.key_onboarding.as_ref().unwrap());
    let entry = row(&buf, 3, 70);
    assert!(entry.contains("GitHub Copilot"), "{entry:?}");
    assert!(!entry.contains("Sign in with your"), "{entry:?}");
}

fn claude_signin() -> App {
    let mut app = login_app_subscription();
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.subscriptions.push(SubscriptionChoice {
        id: "claude_pro_max".into(),
        name: "Claude Pro/Max".into(),
        description:
            "Unofficial sign-in. Anthropic may bill extra usage per token outside plan limits."
                .into(),
        configured: false,
        kinds: vec![SigninKind::BrowserLink],
    });
    onboarding.selected = 1;
    app
}

#[test]
fn the_account_list_wraps_only_the_highlighted_description_below_the_counter() {
    let mut app = claude_signin();
    for width in [42, 90] {
        let rows = login_page_at(&app, width, 40);
        let counter = rows.iter().position(|r| r.contains("(2/2)")).unwrap();
        assert!(rows[counter + 2].starts_with("    Unofficial"), "{rows:?}");
        let text = rows
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("extra usage per token outside plan limits."),
            "{text}"
        );
        assert!(!text.contains("Sign in with your GitHub"), "{text}");
        assert_sheds_to_its_search_line(
            |height| login_page_at(&app, width, height),
            "",
            "→ Claude",
            "enter",
        );
    }
    app.key_onboarding.as_mut().unwrap().selected = 0;
    let text = login_page_at(&app, 90, 40).join("\n");
    assert!(text.contains("Sign in with your GitHub account"), "{text}");
    assert!(!text.contains("Unofficial"), "{text}");
}

#[test]
fn the_browser_link_repeats_the_warning_even_when_the_picker_was_too_short() {
    let mut app = claude_signin();
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::Device;
    onboarding.device = Some(DeviceLogin {
        provider_id: "claude_pro_max".into(),
        provider_name: "Claude Pro/Max".into(),
        kind: SigninKind::BrowserLink,
        ..Default::default()
    });
    app.set_device_code("https://claude.ai/oauth/authorize", "");
    let lines =
        crate::ui::login_view::key_onboarding_lines(app.key_onboarding.as_ref().unwrap(), 42, 10);
    assert_frame_hugs_content("Claude browser sign-in", &lines);
    let text = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
    assert!(text.contains("Unofficial sign-in"), "{text}");
    assert!(text.contains("limits."), "{text}");
    assert!(!text.contains("Sign in with your GitHub"), "{text}");
}

// --- the device-code page (docs/providers/copilot.md) ---

#[test]
fn a_device_link_that_carries_the_code_asks_to_confirm_it_not_enter_it() {
    // xAI's device answer links the page with the code already filled in
    // (`docs/providers/xai.md`): the user lands on it typed, so the page asks them to
    // confirm the code it shows rather than to enter it.
    let mut app = login_app_device();
    app.set_device_code(
        "https://accounts.x.ai/oauth2/device?user_code=ABCD-1234",
        "ABCD-1234",
    );
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let mut buf = buffer(72, 14);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    assert!(
        row(&buf, 4, 72).contains("and confirm this one-time code"),
        "{:?}",
        row(&buf, 4, 72)
    );
    assert!(
        !row(&buf, 4, 72).contains("enter"),
        "{:?}",
        row(&buf, 4, 72)
    );
    // A link without the code keeps the instruction to enter it.
    let plain = login_app_device();
    let mut buf = buffer(72, 14);
    render_key_onboarding(buf.area, &mut buf, plain.key_onboarding.as_ref().unwrap());
    assert!(row(&buf, 4, 72).contains("and enter this one-time code"));
}

#[test]
fn the_device_page_shows_the_url_and_the_code_in_a_box() {
    let app = login_app_device();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    // rule(0) title(1) gap(2) visit(3) enter(4) gap(5) box(6..=8) gap(9)
    // wait(10) gap(11) hint(12) rule(13).
    let mut buf = buffer(72, 14);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    assert!(
        row(&buf, 1, 72).contains("Sign in to GitHub Copilot"),
        "title"
    );
    assert!(
        painted_title_wears_the_dress(&buf, 1),
        "titles wear the theme's gradient"
    );
    assert!(
        row(&buf, 3, 72).contains("Visit https://github.com/login/device"),
        "{:?}",
        row(&buf, 3, 72)
    );
    assert!(row(&buf, 4, 72).contains("and enter this one-time code"));
    // The rounded box, sized to the code (9 glyphs + 2 pad each side = 13).
    let box_row = code_box_row(&buf, 72);
    let top = row(&buf, box_row, 72);
    assert!(top.contains("╭─────────────╮"), "{top:?}");
    let middle = row(&buf, box_row + 1, 72);
    assert!(middle.contains("│  C363-262E  │"), "{middle:?}");
    assert!(row(&buf, box_row + 2, 72).contains("╰─────────────╯"));
    assert!(
        row(&buf, 10, 72).contains("Waiting for approval"),
        "the wait"
    );
    assert!(
        row(&buf, 12, 72).contains("c copy code  esc cancel"),
        "the hint"
    );
    assert!(row(&buf, 13, 72).starts_with('─'), "straight over the rule");
}

#[test]
fn the_device_page_counts_the_code_down() {
    // The remaining time is a boundary clock read, injected per draw — so the
    // page shows whatever the loop last measured, and nothing else.
    let mut app = login_app_device();
    app.set_device_remaining(Some(std::time::Duration::from_secs(851)));
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let lines = crate::ui::login_view::key_onboarding_lines(onboarding, 72, 200);
    let wait = lines
        .iter()
        .map(plain)
        .find(|l| l.contains("Waiting for approval"))
        .expect("the wait row");
    assert!(wait.contains("expires in 14:11"), "{wait:?}");
}

#[test]
fn an_expired_code_says_so_rather_than_counting_zero() {
    let mut app = login_app_device();
    app.set_device_remaining(Some(std::time::Duration::ZERO));
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let wait = crate::ui::login_view::key_onboarding_lines(onboarding, 72, 200)
        .iter()
        .map(plain)
        .find(|l| l.contains("Waiting for approval"))
        .expect("the wait row");
    assert!(wait.contains("code expired"), "{wait:?}");
    assert!(!wait.contains("0:00"), "{wait:?}");
}

#[test]
fn the_countdown_pads_its_seconds_but_not_its_minutes() {
    use crate::ui::login_view::countdown;
    use std::time::Duration;
    assert_eq!(countdown(Duration::from_secs(851)), "14:11");
    assert_eq!(countdown(Duration::from_secs(65)), "1:05");
    assert_eq!(countdown(Duration::from_secs(9)), "0:09");
}

#[test]
fn a_failed_sign_in_replaces_the_wait_with_the_reason_in_red() {
    // The page stays up wearing the failure: closing it on the error would
    // take the explanation away with it.
    let mut app = login_app_device();
    app.fail_device_login("The code expired — press Esc and sign in again.");
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let mut buf = buffer(72, 16);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    let all: String = (0..16)
        .map(|y| row(&buf, y, 72))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("The code expired"), "{all}");
    assert!(!all.contains("Waiting for approval"), "{all}");
    // …and the code box is still there to compare against GitHub's page.
    assert!(all.contains("C363-262E"), "{all}");
    let reason_row = (0..16)
        .find(|y| row(&buf, *y, 72).contains("The code expired"))
        .unwrap();
    assert_eq!(buf[(2, reason_row)].fg, error_color(), "failures are red");
}

#[test]
fn the_device_page_hides_the_hardware_cursor() {
    // It is a wait, not a field — and a kitty cursor trail would streak
    // across it on every countdown tick (the permission prompt's rule).
    let app = login_app_device();
    assert!(!cursor_visible(&app));
    assert!(
        cursor_visible(&login_app_provider()),
        "a list still has a filter"
    );
}

#[test]
fn a_device_page_with_no_code_yet_still_frames_itself() {
    // Between Enter and GitHub's answer there is no URL and no code; the page
    // must keep its shape rather than collapsing and re-growing under the user.
    let mut app = login_app_subscription();
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.step = KeyStep::Device;
        onboarding.device = Some(crate::app::DeviceLogin {
            provider_name: "GitHub Copilot".into(),
            ..Default::default()
        });
    }
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let texts: Vec<String> = crate::ui::login_view::key_onboarding_lines(onboarding, 72, 200)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    assert!(texts[1].contains("Sign in to GitHub Copilot"), "{texts:?}");
    assert!(
        texts.iter().any(|t| t.contains("Requesting a code")),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains('╭')),
        "no empty box: {texts:?}"
    );
}

// --- clickable sign-in links (docs/rendering/links.md) ---

/// The lines of a sign-in page for `kind` carrying `uri`.
fn signin_page(kind: crate::app::SigninKind, uri: &str, width: u16) -> Vec<Line<'static>> {
    let mut app = login_app_subscription();
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.step = KeyStep::Device;
        onboarding.device = Some(crate::app::DeviceLogin {
            provider_name: "P".into(),
            verification_uri: uri.into(),
            status: crate::app::DeviceStatus::Waiting,
            kind,
            ..Default::default()
        });
    }
    let onboarding = app.key_onboarding.as_ref().unwrap();
    crate::ui::login_view::key_onboarding_lines(onboarding, width, 200)
}

/// Every link target carried by any span of `lines`.
fn link_targets(lines: &[Line<'static>]) -> Vec<String> {
    lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .filter_map(|s| crate::links::style_link(&s.style).map(|u| u.to_string()))
        .collect()
}

#[test]
fn the_browser_sign_in_shows_the_bare_url_with_no_verb_in_front_of_it() {
    // The link is the affordance: an "Open" before a clickable URL is a word
    // doing nothing, and it pushed the URL off its own line's start.
    let lines = signin_page(
        crate::app::SigninKind::BrowserLink,
        "https://auth.openai.com/oauth/authorize?client_id=abc",
        72,
    );
    let texts: Vec<String> = lines.iter().map(|l| plain(l).trim().to_string()).collect();
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("https://auth.openai.com/oauth/authorize")),
        "the URL opens its own row: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.starts_with("Open ")),
        "no verb in front of the link: {texts:?}"
    );
}

#[test]
fn a_hard_broken_sign_in_url_opens_the_whole_target_from_every_fragment() {
    // The reason `links` exists at all: a URL wider than the row breaks across
    // display rows, and a terminal's own detection sees only row text — so
    // without the carrier, clicking the second half opens a truncated URL.
    // The page is narrow enough here that the URL must break.
    let url = "https://auth.openai.com/oauth/authorize?response_type=code&client_id=app_EMoamEEZ73f0CkXaXp7hrann&state=xyz";
    let lines = signin_page(crate::app::SigninKind::BrowserLink, url, 48);
    let fragments: Vec<&Span<'static>> = lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .filter(|s| s.content.contains("openai.com") || s.content.contains("client_id"))
        .collect();
    assert!(
        fragments.len() >= 2,
        "the URL must actually wrap for this test to mean anything: {}",
        fragments.len()
    );
    for span in fragments {
        assert_eq!(
            crate::links::style_link(&span.style).as_deref(),
            Some(url),
            "every fragment carries the whole target, not its own row text: {:?}",
            span.content
        );
    }
}

#[test]
fn the_device_pages_url_is_clickable_too_and_keeps_its_dim_dress() {
    // Both sign-in pages get the carrier. The device page's URL stays DIM on
    // purpose (docs/providers/copilot.md: the code in its box is what the eye should
    // land on), so linking it must not repaint it in the chat link colour —
    // the underline is the affordance that it is clickable.
    let lines = signin_page(
        crate::app::SigninKind::DeviceCode,
        "https://github.com/login/device",
        72,
    );
    assert_eq!(
        link_targets(&lines),
        vec!["https://github.com/login/device".to_string()],
        "exactly the one URL on the page is a link"
    );
    let url_span = lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .find(|s| s.content.contains("github.com"))
        .expect("the URL span");
    assert_eq!(url_span.style.fg, Some(model_meta_color()), "still dim");
    assert!(
        url_span.style.add_modifier.contains(Modifier::UNDERLINED),
        "underlined, as a link is"
    );
    // The prose around it is not swept into the link.
    let visit = lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .find(|s| s.content.contains("Visit"))
        .expect("the Visit lead");
    assert!(crate::links::style_link(&visit.style).is_none());
}

#[test]
fn no_device_page_ever_stacks_two_blank_rows() {
    // The suite's own convention (`no_login_page_ever_stacks_two_blank_rows`),
    // applied to the page whose content genuinely comes and goes: before the
    // code lands there is no URL and no box, and reserving their rows anyway
    // left a band of blanks under the title.
    use crate::ui::login_view::key_onboarding_lines;
    let mut app = login_app_subscription();
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.step = KeyStep::Device;
        onboarding.device = Some(crate::app::DeviceLogin {
            provider_name: "GitHub Copilot".into(),
            ..Default::default()
        });
    }
    // Every state the page passes through, in the order it passes through
    // them: requesting the code, showing it, then failing.
    for state in 0..3 {
        match state {
            1 => app.set_device_code("https://github.com/login/device", "C363-262E"),
            2 => app.fail_device_login("it went wrong"),
            _ => {}
        }
        let onboarding = app.key_onboarding.as_ref().unwrap();
        let texts: Vec<String> = key_onboarding_lines(onboarding, 72, 200)
            .iter()
            .map(|l| plain(l).trim_end().to_string())
            .collect();
        for pair in texts.windows(2) {
            assert!(
                !(pair[0].is_empty() && pair[1].is_empty()),
                "state {state} stacked two blank rows: {texts:?}"
            );
        }
    }
}

#[test]
fn the_waiting_page_is_title_status_hint_and_nothing_else() {
    // The exact shape asked for: rule, title, gap, status, gap, hint, rule —
    // no rows held open for a URL and a code box that do not exist yet, and
    // none hugging the rules.
    use crate::ui::login_view::key_onboarding_lines;
    let mut app = login_app_subscription();
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.step = KeyStep::Device;
        onboarding.device = Some(crate::app::DeviceLogin {
            provider_name: "GitHub Copilot".into(),
            ..Default::default()
        });
    }
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let texts: Vec<String> = key_onboarding_lines(onboarding, 72, 200)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let is_rule = |t: &str| !t.is_empty() && t.chars().all(|c| c == '─');
    assert_eq!(texts.len(), 7, "{texts:?}");
    assert!(is_rule(&texts[0]), "{texts:?}");
    assert!(texts[1].contains("Sign in to GitHub Copilot"), "{texts:?}");
    assert_eq!(texts[2], "", "{texts:?}");
    assert!(texts[3].contains("Requesting a code"), "{texts:?}");
    assert_eq!(texts[4], "", "{texts:?}");
    assert!(texts[5].contains("c copy code"), "{texts:?}");
    assert!(is_rule(&texts[6]), "{texts:?}");
}

#[test]
fn the_verification_url_is_dim_so_the_code_is_the_bright_thing() {
    // The code in its box is what gets transcribed; a cyan URL competed with
    // it for the eye. Everything around the box reads as instruction now.
    let app = login_app_device();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let mut buf = buffer(72, 16);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    let visit_row = (0..16)
        .find(|y| row(&buf, *y, 72).contains("Visit https://"))
        .expect("the visit row");
    assert_eq!(buf[(2, visit_row)].fg, model_meta_color(), "the URL is dim");
    // …and the code inside the box stays bright.
    let code_row = code_box_row(&buf, 72) + 1;
    let code_col = row(&buf, code_row, 72).find('C').expect("the code") as u16;
    assert_ne!(
        buf[(code_col, code_row)].fg,
        model_meta_color(),
        "the code itself is not dim"
    );
}

#[test]
fn the_device_pages_hidden_cursor_parks_off_the_code() {
    // The caret is hidden here, but a terminal with a cursor-trail animation
    // (kitty and kin) still animates toward wherever it is *seated* — so the
    // seat must not be the code box. Anything the emulator paints at the
    // cursor would land on the one thing the page exists to be read from.
    // It parks on the frame's first content row instead, where every other
    // `/login` step already puts it.
    let app = login_app_device();
    assert!(!cursor_visible(&app), "the page is a wait, not a field");
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let rows = crate::ui::login_view::key_onboarding_lines(onboarding, 72, 200).len() as u16;
    let area = Rect::new(0, 0, 72, rows);
    let (_, y) = cursor_position(area, &app);
    assert_eq!(y, DEVICE_CURSOR_ROW, "the frame's first content row");
    let mut buf = buffer(72, rows);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    assert_ne!(y, code_box_row(&buf, 72) + 1, "never on the code itself");
}

#[test]
fn the_device_seat_does_not_move_when_the_code_arrives() {
    // The page grows from 7 rows to 14 when GitHub answers. A seat measured
    // from the frame's top is the same screen row across that change, so the
    // trail fires once at most — a seat further down jumps with the growth,
    // and the countdown re-arms a frame every 32ms behind it.
    let mut app = login_app_subscription();
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.step = KeyStep::Device;
        onboarding.device = Some(crate::app::DeviceLogin {
            provider_name: "GitHub Copilot".into(),
            ..Default::default()
        });
    }
    let seat_of = |app: &App| {
        let onboarding = app.key_onboarding.as_ref().unwrap();
        let rows = crate::ui::login_view::key_onboarding_lines(onboarding, 72, 200).len() as u16;
        cursor_position(Rect::new(0, 0, 72, rows.max(1)), app)
    };
    let waiting = seat_of(&app);
    app.set_device_code("https://github.com/login/device", "C363-262E");
    assert_eq!(
        waiting,
        seat_of(&app),
        "the seat holds still across the growth"
    );
}

// --- every list row says whether it is configured (docs/llm/llm.md) ---

/// The foreground of the first span of `line` containing `needle`.
fn span_fg(line: &Line, needle: &str) -> Option<ratatui::style::Color> {
    line.spans
        .iter()
        .find(|s| s.content.contains(needle))
        .and_then(|s| s.style.fg)
}

/// The row of a built `/login` page whose text contains `needle`.
fn page_row(onboarding: &KeyOnboarding, width: u16, needle: &str) -> Line<'static> {
    crate::ui::login_view::key_onboarding_lines(onboarding, width, 200)
        .into_iter()
        .find(|l| plain(l).contains(needle))
        .unwrap_or_else(|| panic!("no row matched {needle:?}"))
}

#[test]
fn a_provider_row_says_whether_its_key_is_configured() {
    // A bare row used to mean "no key yet" — a fact the reader could only get
    // from the *absence* of a ✓ two columns further right. Both states are
    // now spelled out, so the list answers "which of these can I use?" at a
    // glance.
    //
    // **Only the ✔ is coloured.** The mark is the thing worth finding down a
    // list — it wears the green the `/model` picker's ✓ does — while the word
    // beside it is a plain fact and stays dim, so a list of statuses reads as
    // statuses rather than as a column of alerts.
    use crate::ui::theme::{
        LOGIN_CONFIGURED_LABEL, LOGIN_CONFIGURED_MARK, LOGIN_UNCONFIGURED_LABEL,
        LOGIN_UNCONFIGURED_MARK, model_active_color, model_meta_color,
    };
    let app = login_app_provider();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let keyed = page_row(onboarding, 60, "OpenRouter");
    assert_eq!(
        plain(&keyed).trim_end(),
        format!("  → OpenRouter · {LOGIN_CONFIGURED_MARK}{LOGIN_CONFIGURED_LABEL}")
    );
    assert_eq!(
        span_fg(&keyed, LOGIN_CONFIGURED_MARK),
        Some(model_active_color()),
        "the ✔ is green"
    );
    assert_eq!(
        span_fg(&keyed, LOGIN_CONFIGURED_LABEL),
        Some(model_meta_color()),
        "the word beside it is not"
    );

    let bare = page_row(onboarding, 60, "Together AI");
    assert_eq!(
        plain(&bare).trim_end(),
        format!("    Together AI · {LOGIN_UNCONFIGURED_MARK}{LOGIN_UNCONFIGURED_LABEL}")
    );
    // Nothing to find on a row with no key: the ◯ is dim like its word, so the
    // green marks are the only thing standing out down the list.
    assert_eq!(
        span_fg(&bare, LOGIN_UNCONFIGURED_MARK),
        Some(model_meta_color())
    );
    assert_eq!(
        span_fg(&bare, LOGIN_UNCONFIGURED_LABEL),
        Some(model_meta_color())
    );
}

#[test]
fn a_subscription_row_says_whether_it_is_signed_in() {
    use crate::ui::theme::{LOGIN_CONFIGURED_LABEL, LOGIN_CONFIGURED_MARK};
    let app = login_app_subscription();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let row = page_row(onboarding, 70, "GitHub Copilot");
    assert_eq!(
        plain(&row).trim_end(),
        format!("  → GitHub Copilot · {LOGIN_CONFIGURED_MARK}{LOGIN_CONFIGURED_LABEL}")
    );
}

#[test]
fn the_method_root_rows_carry_no_configured_status() {
    // The two ways in are the *question*, not an answer: neither is a thing
    // that can be configured, so neither wears a status.
    let app = login_app();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    for name in [
        "Sign in with an account",
        "Sign in with an API key",
        "Sign in with a local model",
    ] {
        let row = plain(&page_row(onboarding, 70, name));
        assert!(!row.contains("configured"), "{row:?}");
    }
}

// --- the two list steps carry no heading (docs/llm/llm.md) ---

/// A built `/login` page as trailing-trimmed row texts.
fn page_texts(onboarding: &KeyOnboarding, width: u16) -> Vec<String> {
    crate::ui::login_view::key_onboarding_lines(onboarding, width, 200)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

#[test]
fn the_two_list_steps_open_straight_onto_their_filter() {
    // The subscription and provider pages used to repeat the method row that
    // opened them as a cyan heading. It says nothing the hint under the list
    // and the rows themselves don't, and it pushed every row two lines down —
    // so all three lists are one shape now: the rule, then the filter.
    for app in [login_app_subscription(), login_app_provider()] {
        let onboarding = app.key_onboarding.as_ref().unwrap();
        let texts = page_texts(onboarding, 70);
        assert!(
            texts[1].contains('❯'),
            "the filter is the first content row: {texts:?}"
        );
        for heading in ["Sign in with an account", "Sign in with an API key"] {
            assert!(
                !texts.iter().any(|t| t.contains(heading)),
                "no {heading:?} heading: {texts:?}"
            );
        }
    }
    // The root asks its question in words — there its rows *are* the answer
    // set, not a list to filter.
    let app = login_app();
    let texts = page_texts(app.key_onboarding.as_ref().unwrap(), 70);
    assert_eq!(texts[1], "  Select login method", "{texts:?}");
    assert!(texts[3].contains("Sign in with an account"), "{texts:?}");
}

// --- the key step introduces the provider it is asking for (docs/llm/llm.md) ---

/// The flow parked on the key step of a provider that carries a description
/// and the page its keys are created on.
fn login_app_described() -> App {
    let mut app = App::new();
    let choice = ProviderChoice {
        id: "openrouter".into(),
        name: "OpenRouter".into(),
        env_var: "OPENROUTER_API_KEY".into(),
        configured: false,
        description: "One key for models from every major lab, billed from a single balance."
            .into(),
        key_url: "https://openrouter.ai/workspaces/default/keys".into(),
    };
    app.open_key_onboarding(vec![choice], Vec::new(), Vec::new(), "~/.alter-zero/.env");
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::Key;
    onboarding.chosen = Some(0);
    app
}

#[test]
fn the_key_step_describes_the_provider_and_links_its_key_page() {
    // "Enter your OpenRouter API key" tells a reader who already knows what
    // OpenRouter is nothing, and tells everyone else nothing at all — least
    // of all *where* the key they are being asked to paste comes from.
    let app = login_app_described();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let lines = crate::ui::login_view::key_onboarding_lines(onboarding, 70, 200);
    let text = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
    assert!(text.contains("every major lab"), "the description: {text}");
    assert!(
        text.contains("Create a key at https://openrouter.ai/workspaces/default/keys"),
        "the key page: {text}"
    );
    // …and the URL is a real hyperlink, like every other URL this flow shows.
    assert_eq!(
        link_targets(&lines),
        vec!["https://openrouter.ai/workspaces/default/keys".to_string()]
    );
    // The description sits between the title and the field, so the field is
    // still the last thing above the hint.
    let texts = page_texts(onboarding, 70);
    let title = texts.iter().position(|t| t.contains("Enter your")).unwrap();
    let about = texts.iter().position(|t| t.contains("major lab")).unwrap();
    let field = texts.iter().position(|t| t.contains('❯')).unwrap();
    assert!(title < about && about < field, "{texts:?}");
}

#[test]
fn a_narrow_key_page_wraps_the_description_rather_than_cutting_it() {
    // Every row of the block must survive: a description clipped at the width
    // is a sentence that stops mid-word, and a clipped URL is a dead link.
    let app = login_app_described();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let lines = crate::ui::login_view::key_onboarding_lines(onboarding, 40, 200);
    for line in &lines {
        assert!(
            crate::ui::wrap::cols(plain(line).trim_end()) <= 40,
            "no row leaks past the width: {:?}",
            plain(line)
        );
    }
    let joined = lines.iter().map(plain).collect::<Vec<_>>().join(" ");
    assert!(
        joined.contains("single balance."),
        "the description's tail survives: {joined}"
    );
    // A URL is one long word, so the wrap hard-breaks it; stripping spaces
    // reassembles it wherever it broke — and each fragment still carries the
    // whole target (docs/rendering/links.md).
    assert!(
        joined
            .replace(' ', "")
            .contains("openrouter.ai/workspaces/default/keys"),
        "the URL's tail survives: {joined}"
    );
    assert!(
        link_targets(&lines)
            .iter()
            .all(|u| u == "https://openrouter.ai/workspaces/default/keys"),
        "every fragment opens the whole page"
    );
}

#[test]
fn a_provider_with_nothing_to_say_keeps_the_bare_key_page() {
    // The block is omitted whole — never a blank band under the title.
    let app = login_app_key();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let texts = page_texts(onboarding, 70);
    assert_eq!(texts.len(), usize::from(LOGIN_KEY_ROWS), "{texts:?}");
    for pair in texts.windows(2) {
        assert!(
            !(pair[0].is_empty() && pair[1].is_empty()),
            "no stacked blanks: {texts:?}"
        );
    }
}

#[test]
fn the_cursor_follows_the_key_field_below_a_description_block() {
    // The field's row is no longer a constant — a description of any length
    // sits above it — so the seat is found in the page the paint builds.
    let mut app = login_app_described();
    app.key_onboarding.as_mut().unwrap().key_input = "abcd".into();
    let area = Rect::new(0, 0, 70, key_onboarding_height(&app, 70, 40).unwrap());
    let (x, y) = cursor_position(area, &app);
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let field = page_texts(onboarding, 70)
        .iter()
        .position(|t| t.contains('❯'))
        .unwrap() as u16;
    assert_eq!(y, field, "the caret sits on the field row");
    // indent(2) + "❯ "(2) + 4 mask glyphs = 8.
    assert_eq!(x, 8);
}

#[test]
fn a_provider_is_findable_by_the_words_of_its_description() {
    // The provider list filters on the description for the same reason the
    // subscription list does: the row shows a name, and a user hunting for
    // "claude" or "local" is describing what they want, not naming it.
    let app = login_app_described();
    let mut onboarding = app.key_onboarding.clone().unwrap();
    onboarding.query = "major lab".into();
    assert_eq!(onboarding.matches().len(), 1);
}

// --- the sign-in method choice: browser or device code (docs/providers/chatgpt.md) ---

#[test]
fn the_sign_in_method_choice_is_a_titled_two_row_question() {
    // The exact shape: rule(0) title(1) gap(2) rows(3,4) gap(5) hint(6)
    // rule(7). A title, because the two rows answer a question the
    // subscription list did not ask; no `❯` filter and no `(1/2)` counter,
    // because a question with two answers is not searched.
    use crate::ui::login_view::key_onboarding_lines;
    let app = login_app_signin_method();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let lines = key_onboarding_lines(onboarding, 76, 200);
    let texts: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let is_rule = |t: &str| !t.is_empty() && t.chars().all(|c| c == '─');
    assert_eq!(texts.len(), 8, "{texts:?}");
    assert!(is_rule(&texts[0]) && is_rule(&texts[7]), "{texts:?}");
    assert_eq!(texts[1].trim(), "Select ChatGPT Codex login method:");
    assert_eq!(texts[2], "", "{texts:?}");
    assert_eq!(texts[3], "  → Browser login (default)", "{texts:?}");
    assert_eq!(texts[4], "    Device code login (headless)", "{texts:?}");
    assert_eq!(texts[5], "", "{texts:?}");
    assert_eq!(
        texts[6].trim(),
        "↑↓ navigate  enter select  escape/ctrl+c cancel"
    );
    assert!(
        !texts.iter().any(|t| t.contains('❯')),
        "no filter: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("(1/2)")),
        "no counter: {texts:?}"
    );
    // The title wears the pages' title dress, the highlighted row the
    // selection accent, the other row the plain name colour — the root's
    // rows exactly.
    assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
    assert_eq!(span_fg(&lines[3], "Browser"), Some(model_selected_color()));
    assert_ne!(span_fg(&lines[4], "Device"), Some(model_selected_color()));
    assert_eq!(span_fg(&lines[6], "navigate"), Some(model_meta_color()));
}

#[test]
fn the_highlight_follows_the_selection_on_the_method_choice() {
    let mut app = login_app_signin_method();
    app.key_onboarding.as_mut().unwrap().selected = 1;
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let mut buf = buffer(76, 8);
    render_key_onboarding(buf.area, &mut buf, onboarding);
    assert!(
        row(&buf, 3, 76).starts_with("    Browser login (default)"),
        "{:?}",
        row(&buf, 3, 76)
    );
    assert!(
        row(&buf, 4, 76).starts_with("  → Device code login (headless)"),
        "{:?}",
        row(&buf, 4, 76)
    );
}

#[test]
fn the_method_choice_hides_the_cursor_and_parks_it_on_the_title() {
    // A menu with nothing to type into — the device page's rule: a kitty
    // cursor trail would streak across it on every ↑/↓, so the caret hides
    // and its seat parks on the frame's first content row, off the rows.
    let app = login_app_signin_method();
    assert!(!cursor_visible(&app), "a question, not a field");
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let rows = crate::ui::login_view::key_onboarding_lines(onboarding, 76, 200).len() as u16;
    let (_, y) = cursor_position(Rect::new(0, 0, 76, rows), &app);
    assert_eq!(y, DEVICE_CURSOR_ROW, "the title, under the top rule");
}

#[test]
fn a_tiny_terminal_keeps_the_sign_in_method_title_and_seats_the_cursor_on_it() {
    // The choice is the root's shape, so it sheds the root's way — never its
    // title, the highlighted way in from two rows up — and the hidden cursor
    // stays on the title wherever the shed rows leave it.
    let app = login_app_signin_method();
    for height in 1..=10_u16 {
        let texts = login_page_at(&app, 76, height);
        assert!(texts.len() <= usize::from(height), "{height}: {texts:#?}");
        let title = texts
            .iter()
            .position(|t| t == "  Select ChatGPT Codex login method:")
            .unwrap_or_else(|| panic!("{height}: the title stays: {texts:#?}"));
        if height >= 2 {
            assert!(
                texts.iter().any(|t| t == "  → Browser login (default)"),
                "{height}: the highlighted way in stays: {texts:#?}"
            );
        }
        let area = Rect::new(0, 0, 76, u16::try_from(texts.len()).expect("rows"));
        let (_, y) = cursor_position(area, &app);
        assert_eq!(usize::from(y), title, "{height}: on the title: {texts:#?}");
    }
}

#[test]
fn a_long_subscription_name_still_fits_the_method_title() {
    // The title names the row that opened it; a narrow terminal cuts it with
    // an ellipsis rather than spilling past the frame.
    use crate::ui::login_view::key_onboarding_lines;
    let mut app = login_app_signin_method();
    app.key_onboarding.as_mut().unwrap().subscriptions[1].name =
        "A Subscription With A Very Long Name Indeed".into();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let lines = key_onboarding_lines(onboarding, 30, 200);
    let title = plain(&lines[1]);
    assert!(crate::ui::wrap::cols(&title) <= 30, "{title:?}");
    assert!(title.contains('…'), "{title:?}");
}

// --- the compact page: a short terminal keeps the choices on screen ---

/// The `/login` API-key list over seven providers, the first highlighted.
fn seven_providers() -> App {
    let mut app = login_app_provider();
    let onboarding = app.key_onboarding.as_mut().expect("open");
    let template = onboarding.providers[0].clone();
    onboarding.providers = (0..7)
        .map(|i| ProviderChoice {
            id: format!("provider-{i}"),
            name: format!("Provider {i}"),
            env_var: format!("PROVIDER_{i}_API_KEY"),
            ..template.clone()
        })
        .collect();
    app
}

fn login_page_at(app: &App, width: u16, height: u16) -> Vec<String> {
    let onboarding = app.key_onboarding.as_ref().expect("open");
    crate::ui::login_view::key_onboarding_lines(onboarding, width, height)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

#[test]
fn a_short_terminal_keeps_the_provider_choices_on_screen() {
    // The provider list's whole page — seven rows, the counter, the
    // where-keys-are-saved note and the hint — is 15 rows; on 12 it flowed
    // the filter and the highlighted provider into scrollback. The counter
    // and the note yield, and three providers sit between the slots.
    let app = seven_providers();
    assert_eq!(login_page_at(&app, 70, 200).len(), 15, "the whole page");
    let texts = login_page_at(&app, 70, 12);
    let is_rule = |t: &str| !t.is_empty() && t.chars().all(|c| c == '─');
    assert_eq!(texts.len(), 9, "{texts:#?}");
    assert!(is_rule(&texts[0]), "{texts:#?}");
    assert_eq!(
        texts[LOGIN_SEARCH_ROW as usize], "  ❯",
        "the filter: {texts:#?}"
    );
    assert_eq!(texts[2], "", "{texts:#?}");
    assert!(texts[3].starts_with("  → Provider 0"), "{texts:#?}");
    assert!(texts[4].starts_with("    Provider 1"), "{texts:#?}");
    assert!(texts[5].starts_with("    Provider 2"), "{texts:#?}");
    assert_eq!(texts[6], "  ↓ 4 more below", "{texts:#?}");
    assert!(texts[7].contains("esc back"), "the hint: {texts:#?}");
    assert!(is_rule(&texts[8]), "{texts:#?}");
    assert!(
        !texts.iter().any(|t| t.contains("Keys are saved to")),
        "the note yields: {texts:#?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("(1/7)")),
        "no counter: {texts:#?}"
    );
}

#[test]
fn the_compact_provider_window_rides_the_selection() {
    let mut app = seven_providers();
    app.key_onboarding.as_mut().expect("open").selected = 6;
    let texts = login_page_at(&app, 70, 12);
    assert_eq!(texts[2], "  ↑ 4 more above", "{texts:#?}");
    assert!(texts[5].starts_with("  → Provider 6"), "{texts:#?}");
    assert_eq!(texts[6], "", "nothing below the last row: {texts:#?}");
    let whole = u16::try_from(login_page_at(&app, 70, 200).len()).expect("rows");
    let has_note = |texts: &[String]| texts.iter().any(|t| t.contains("Keys are saved to"));
    assert!(
        has_note(&login_page_at(&app, 70, whole)),
        "whole at its own height"
    );
    assert!(
        !has_note(&login_page_at(&app, 70, whole - 1)),
        "compact a row short"
    );
}

#[test]
fn the_cursor_sits_on_the_compact_provider_filter() {
    let app = seven_providers();
    let height = key_onboarding_height(&app, 70, 12).expect("open");
    assert_eq!(height, 9, "the compact page");
    let area = Rect::new(0, 1, 70, height);
    let (_, y) = cursor_position(area, &app);
    assert_eq!(y, 1 + LOGIN_SEARCH_ROW, "on the filter line");
    assert!(
        crate::ui::view_flow(&app, 70, 12, 1000).is_none(),
        "nothing flows"
    );
}

#[test]
fn a_narrow_list_hint_keeps_the_key_that_goes_back() {
    // Whole clauses give way, the move first; the way back never does
    // (docs/architecture/tui-design.md *Hints*).
    let app = seven_providers();
    let hint = |width| {
        let texts = login_page_at(&app, width, 200);
        texts[texts.len() - 2].clone()
    };
    assert_eq!(hint(70), "  ↑↓ navigate  enter select  esc back");
    assert_eq!(hint(30), "  enter select  esc back");
    assert_eq!(hint(20), "  esc back");
}

// --- a terminal shorter than the compact page keeps the filter line ---

#[test]
fn a_tiny_terminal_keeps_the_login_filter_line() {
    let app = login_app_provider();
    assert_sheds_to_its_search_line(
        |height| login_page_at(&app, 70, height),
        "",
        "→ OpenRouter",
        "enter select",
    );
    for height in 1..=10 {
        assert_caret_on_search_line(&app, &login_page_at(&app, 70, height), 70, "");
    }
    let app = seven_providers();
    assert_sheds_to_its_search_line(
        |height| login_page_at(&app, 70, height),
        "",
        "→ Provider 0",
        "esc back",
    );
    for height in 1..=10 {
        assert_caret_on_search_line(&app, &login_page_at(&app, 70, height), 70, "");
    }
    let mut app = seven_providers();
    app.key_onboarding.as_mut().expect("open").query = "zzz".to_string();
    assert_sheds_to_its_search_line(
        |height| login_page_at(&app, 70, height),
        "zzz",
        "No matching providers",
        "esc back",
    );
}

#[test]
fn the_key_fields_caret_follows_the_bottom_anchor() {
    // The key step keeps no ladder — its field already sits at the foot of
    // the page, where the anchor keeps it — so a terminal shorter than the
    // page paints it from a skipped top, and the caret must sit on the
    // painted field rather than on its page row (docs/architecture/view-flow.md).
    let app = login_app_described();
    let onboarding = app.key_onboarding.as_ref().expect("open");
    let page = page_texts(onboarding, 70);
    let field = page
        .iter()
        .position(|t| t.trim_start().starts_with('❯'))
        .expect("the field");
    let height = u16::try_from(page.len() - 2).expect("rows");
    let (_, y) = cursor_position(Rect::new(0, 0, 70, height), &app);
    assert_eq!(usize::from(y), field - 2, "two rows skipped: {page:#?}");
}

// --- the local half: "Sign in with a local model" (docs/providers/local-models.md) ---

/// The `/login` flow on its local server list.
fn login_app_local() -> App {
    let mut app = login_app();
    app.key_onboarding.as_mut().unwrap().step = KeyStep::Local;
    app
}

/// The `/login` flow on `id`'s server page, nothing typed.
fn login_app_server(id: &str) -> App {
    let mut app = login_app_local();
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::Server;
    onboarding.chosen_local = onboarding.locals.iter().position(|l| l.id == id);
    assert!(onboarding.chosen_local.is_some(), "no local server {id:?}");
    onboarding.server = Some(crate::app::ServerPage::default());
    app
}

/// The open server page, to set its state up.
fn server_mut(app: &mut App) -> &mut crate::app::ServerPage {
    app.key_onboarding
        .as_mut()
        .and_then(|o| o.server.as_mut())
        .expect("a server page is open")
}

/// A user's own keyless server, its address fixed by its provider block.
fn fixed_server() -> LocalChoice {
    LocalChoice {
        id: "vllm".into(),
        name: "vLLM".into(),
        configured: true,
        host_env: None,
        host: "http://localhost:8000/v1".into(),
        token_env: "VLLM_API_KEY".into(),
        ..LocalChoice::default()
    }
}

#[test]
fn the_local_list_names_each_server_and_whether_it_is_pointed_at() {
    use crate::ui::theme::{
        LOGIN_CONFIGURED_LABEL, LOGIN_CONFIGURED_MARK, LOGIN_UNCONFIGURED_LABEL,
        LOGIN_UNCONFIGURED_MARK,
    };
    let app = login_app_local();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let texts = page_texts(onboarding, 70);
    assert!(texts[1].contains('❯'), "the filter first: {texts:?}");
    assert_eq!(
        texts[3],
        format!("  → LM Studio · {LOGIN_UNCONFIGURED_MARK}{LOGIN_UNCONFIGURED_LABEL}")
    );
    assert_eq!(
        texts[4],
        format!("    Ollama · {LOGIN_CONFIGURED_MARK}{LOGIN_CONFIGURED_LABEL}")
    );
    assert!(texts.iter().any(|t| t.trim() == "(1/2)"), "{texts:?}");
    let hint = texts.iter().rev().nth(1).unwrap();
    assert!(
        hint.contains("enter connect") && hint.contains("esc back"),
        "{hint:?}"
    );
    // No heading repeating the root's row, like the other two lists.
    assert!(
        !texts
            .iter()
            .any(|t| t.contains("Sign in with a local model")),
        "{texts:?}"
    );
    assert_frame_hugs_content(
        "the local list",
        &crate::ui::login_view::key_onboarding_lines(onboarding, 70, 200),
    );
}

#[test]
fn a_local_filter_matching_nothing_says_so() {
    let mut app = login_app_local();
    app.key_onboarding.as_mut().unwrap().query = "zzz".into();
    let texts = page_texts(app.key_onboarding.as_ref().unwrap(), 70);
    assert!(
        texts.iter().any(|t| t.contains("No matching servers")),
        "{texts:?}"
    );
}

#[test]
fn the_server_page_asks_for_the_address_and_offers_the_one_in_force() {
    let app = login_app_server("lmstudio");
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let lines = crate::ui::login_view::key_onboarding_lines(onboarding, 70, 200);
    let texts = page_texts(onboarding, 70);
    assert_eq!(
        texts[1].trim(),
        "Enter your LM Studio server URL",
        "{texts:?}"
    );
    let joined = texts.join("\n");
    assert!(
        joined.contains("Open models running in LM Studio"),
        "{joined}"
    );
    assert!(
        joined.contains("Install it from https://lmstudio.ai/download"),
        "{joined}"
    );
    assert_eq!(
        link_targets(&lines),
        vec!["https://lmstudio.ai/download".to_string()]
    );
    // The empty field offers the address in force, dim — what an empty
    // Enter tests.
    let field = page_row(onboarding, 70, "❯");
    assert_eq!(plain(&field).trim_end(), "  ❯ http://127.0.0.1:1234");
    assert_eq!(
        span_fg(&field, "http://127.0.0.1:1234"),
        Some(model_meta_color())
    );
    let hint = texts.iter().rev().nth(1).unwrap();
    assert_eq!(hint.trim(), "Enter to test and save · Esc to go back");
    // The about block sits between the title and the field.
    let about = texts
        .iter()
        .position(|t| t.contains("LM Studio on"))
        .unwrap();
    let at = texts.iter().position(|t| t.contains('❯')).unwrap();
    assert!(1 < about && about < at, "{texts:?}");
}

#[test]
fn a_typed_address_shows_as_typed() {
    // A URL typed blind is a URL typed wrong: no mask, the field's own ink.
    let mut app = login_app_server("lmstudio");
    server_mut(&mut app).address = "gpu-box:1234".into();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let field = page_row(onboarding, 70, "❯");
    assert_eq!(plain(&field).trim_end(), "  ❯ gpu-box:1234");
    assert_ne!(span_fg(&field, "gpu-box:1234"), Some(model_meta_color()));
}

#[test]
fn a_running_test_says_so_under_the_field() {
    let mut app = login_app_server("lmstudio");
    server_mut(&mut app).testing = Some(crate::app::ServerTest {
        host: "http://127.0.0.1:1234".into(),
        token: None,
    });
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let texts = page_texts(onboarding, 70);
    let field = texts.iter().position(|t| t.contains('❯')).unwrap();
    assert_eq!(texts[field + 1], "", "{texts:?}");
    assert_eq!(
        texts[field + 2].trim(),
        "Testing the connection…",
        "{texts:?}"
    );
    let hint = texts.iter().rev().nth(1).unwrap();
    assert_eq!(hint.trim(), "Esc to stop the test");
    // The page waits rather than takes input, so the caret hides.
    assert!(!cursor_visible(&app));
}

#[test]
fn a_failed_test_reads_in_red_under_the_field() {
    let mut app = login_app_server("lmstudio");
    let reason = "Nothing is answering at 127.0.0.1:1234 — is LM Studio's server running?";
    server_mut(&mut app).failure = Some(reason.into());
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let texts = page_texts(onboarding, 70);
    let field = texts.iter().position(|t| t.contains('❯')).unwrap();
    let failure = page_row(onboarding, 70, "Nothing is answering");
    // Wrapped into word-sized spans; the first word carries the colour.
    assert_eq!(span_fg(&failure, "Nothing"), Some(error_color()));
    assert!(
        texts[field + 2].starts_with("  Nothing is answering"),
        "under the field: {texts:?}"
    );
    // Wrapped, never cut: the question at its end survives.
    let joined = page_texts(onboarding, 40).join(" ");
    assert!(joined.contains("running?"), "{joined}");
    // The field still takes typing, so the hint is the field's own.
    let hint = texts.iter().rev().nth(1).unwrap();
    assert_eq!(hint.trim(), "Enter to test and save · Esc to go back");
    assert!(cursor_visible(&app));
}

#[test]
fn the_token_step_asks_for_the_token_masked() {
    let mut app = login_app_server("lmstudio");
    server_mut(&mut app).token_for = Some(crate::app::TokenAsk {
        host: "gpu-box:1234".into(),
        reason: "LM Studio at gpu-box:1234 wants an API token.".into(),
    });
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let texts = page_texts(onboarding, 70);
    assert_eq!(
        texts[1].trim(),
        "Enter your LM Studio API token",
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("wants an API token")),
        "the server's ask is the page's subject: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("Install it from")),
        "the install link is the address step's: {texts:?}"
    );
    let empty = page_row(onboarding, 70, "❯");
    assert!(plain(&empty).contains("paste the token, then press Enter"));
    server_mut(&mut app).token = "secret".into();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let field = plain(&page_row(onboarding, 70, "❯"));
    assert_eq!(field.trim_end(), "  ❯ ••••••", "masked: {field:?}");
    assert!(!field.contains("secret"));
}

#[test]
fn a_server_its_block_fixes_shows_its_address_as_the_value() {
    let mut app = login_app_local();
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.locals.push(fixed_server());
        onboarding.step = KeyStep::Server;
        onboarding.chosen_local = Some(2);
        onboarding.server = Some(crate::app::ServerPage::default());
    }
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let field = page_row(onboarding, 70, "❯");
    assert_eq!(plain(&field).trim_end(), "  ❯ http://localhost:8000/v1");
    assert_ne!(
        span_fg(&field, "http://localhost:8000/v1"),
        Some(model_meta_color()),
        "the address itself, not a placeholder"
    );
    let texts = page_texts(onboarding, 70);
    let hint = texts.iter().rev().nth(1).unwrap();
    assert_eq!(hint.trim(), "Enter to test · Esc to go back");
    // Nothing to type, so no caret.
    assert!(!cursor_visible(&app));
}

#[test]
fn the_caret_follows_the_typed_address_then_the_token() {
    let mut app = login_app_server("lmstudio");
    server_mut(&mut app).address = "gpu-box".into();
    let area = Rect::new(0, 0, 70, key_onboarding_height(&app, 70, 40).unwrap());
    let (x, y) = cursor_position(area, &app);
    let field = page_texts(app.key_onboarding.as_ref().unwrap(), 70)
        .iter()
        .position(|t| t.contains('❯'))
        .unwrap() as u16;
    assert_eq!(y, field, "on the field row");
    // indent(2) + "❯ "(2) + "gpu-box"(7) = 11.
    assert_eq!(x, 11);
    assert!(cursor_visible(&app));
    {
        let page = server_mut(&mut app);
        page.token_for = Some(crate::app::TokenAsk {
            host: "gpu-box".into(),
            reason: "LM Studio at gpu-box:1234 wants an API token.".into(),
        });
        page.token = "abc".into();
    }
    let area = Rect::new(0, 0, 70, key_onboarding_height(&app, 70, 40).unwrap());
    let (x, _) = cursor_position(area, &app);
    // One mask glyph per token character.
    assert_eq!(x, 7);
}

#[test]
fn every_server_page_hugs_its_frame_and_never_stacks_blanks() {
    let mut testing = login_app_server("lmstudio");
    server_mut(&mut testing).testing = Some(crate::app::ServerTest::default());
    let mut failed = login_app_server("lmstudio");
    server_mut(&mut failed).failure = Some("it went wrong".into());
    let mut token = login_app_server("lmstudio");
    server_mut(&mut token).token_for = Some(crate::app::TokenAsk {
        host: "h".into(),
        reason: "LM Studio at h wants an API token.".into(),
    });
    let mut bare = login_app_server("lmstudio");
    {
        let onboarding = bare.key_onboarding.as_mut().unwrap();
        onboarding.locals[0].description.clear();
        onboarding.locals[0].install_url.clear();
    }
    for (what, app) in [
        ("the address step", login_app_server("lmstudio")),
        ("a running test", testing),
        ("a failed test", failed),
        ("the token step", token),
        ("a server described in no words", bare),
    ] {
        let onboarding = app.key_onboarding.as_ref().expect("open");
        let lines = crate::ui::login_view::key_onboarding_lines(onboarding, 70, 200);
        assert_frame_hugs_content(what, &lines);
        let texts: Vec<String> = lines
            .iter()
            .map(|l| plain(l).trim_end().to_string())
            .collect();
        for pair in texts.windows(2) {
            assert!(
                !(pair[0].is_empty() && pair[1].is_empty()),
                "{what} stacked two blank rows: {texts:?}"
            );
        }
    }
}

#[test]
fn logout_picker_sheds_to_the_filter_and_confirms_without_showing_secrets() {
    use crate::app::LogoutChoice;
    use crate::llm::{EnvFile, ProvidersFile};
    use crate::ui::login_view::key_onboarding_lines;
    let mut app = App::new();
    let store = EnvFile::parse(
        "OPENROUTER_API_KEY=private-key\nCHATGPT_CODEX_REFRESH_TOKEN=private-token\n",
    );
    let choices = LogoutChoice::from_providers(&ProvidersFile::builtin(), &store, |name| {
        name == "CHATGPT_CODEX_REFRESH_TOKEN"
    });
    app.open_logout(choices, "~/.alter-zero/.env");
    for width in [36, 90] {
        let lines = key_onboarding_lines(app.key_onboarding.as_ref().unwrap(), width, 40);
        assert_frame_hugs_content("logout list", &lines);
        assert!(wears_the_title_dress(&lines[1]));
        let text = login_page_at(&app, width, 40).join("\n");
        assert!(
            text.contains("ChatGPT Codex · OAuth") && text.contains("OpenRouter · API key"),
            "{text}"
        );
        assert!(!text.contains("private-"));
        assert_sheds_to_its_search_line(
            |height| login_page_at(&app, width, height),
            "",
            "→ ChatGPT",
            "enter",
        );
        for height in 1..=25 {
            assert_caret_on_search_line(&app, &login_page_at(&app, width, height), width, "");
        }
    }
    app.key_onboarding.as_mut().unwrap().step = KeyStep::ConfirmLogout { selected: 0 };
    let lines = key_onboarding_lines(app.key_onboarding.as_ref().unwrap(), 78, 40);
    assert_frame_hugs_content("logout confirmation", &lines);
    assert!(wears_the_title_dress(&lines[1]));
    assert!(!cursor_visible(&app));
    let text = login_page_at(&app, 78, 40).join("\n");
    for part in [
        "Sign out of ChatGPT Codex?",
        "❯ 1. Cancel",
        "2. Sign out",
        "CHATGPT_CODEX_REFRESH_TOKEN",
        "shell",
        "~/.alter-zero/.env",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("private-"));
}

#[test]
fn logout_keeps_escape_visible_on_a_narrow_terminal() {
    use crate::app::LogoutChoice;
    use crate::llm::{EnvFile, ProvidersFile};
    let mut app = App::new();
    let store = EnvFile::parse("OPENROUTER_API_KEY=example");
    let choices = LogoutChoice::from_providers(&ProvidersFile::builtin(), &store, |_| false);
    app.open_logout(choices, "~/.alter-zero/.env");
    assert!(login_page_at(&app, 20, 40).join("\n").contains("esc close"));
    app.paste_into_key_onboarding("no-match");
    assert!(
        login_page_at(&app, 40, 30)
            .join("\n")
            .contains("No matching providers")
    );
    let page = app.key_onboarding.as_mut().unwrap();
    page.query.clear();
    page.step = KeyStep::ConfirmLogout { selected: 0 };
    assert!(login_page_at(&app, 20, 40).join("\n").contains("esc back"));
}

#[test]
fn logout_marks_the_credential_in_use_and_warns_before_signing_out_of_it() {
    // docs/providers/logout.md: the row the session's model runs on says
    // so, and its question says what Sign out does to the session.
    use crate::app::LogoutChoice;
    use crate::llm::{EnvFile, ProvidersFile};
    use crate::ui::login_view::key_onboarding_lines;
    let open = |exported: bool| {
        let mut app = App::new();
        let store = EnvFile::parse(
            "OPENROUTER_API_KEY=private-key\nCHATGPT_CODEX_REFRESH_TOKEN=private-token\n",
        );
        let mut choices = LogoutChoice::from_providers(&ProvidersFile::builtin(), &store, |name| {
            exported && name == "OPENROUTER_API_KEY"
        });
        for choice in &mut choices {
            choice.in_use = choice.env_var == "OPENROUTER_API_KEY";
        }
        app.open_logout(choices, "~/.alter-zero/.env");
        app
    };
    let mut app = open(false);
    let list = login_page_at(&app, 90, 40).join("\n");
    assert!(list.contains("OpenRouter · API key · in use"), "{list}");
    assert!(
        list.contains("ChatGPT Codex · OAuth") && !list.contains("OAuth · in use"),
        "{list}"
    );
    // On a narrow row the name gives way; the facts keep their seat.
    for width in [26u16, 36] {
        let rows = login_page_at(&app, width, 40);
        assert!(
            rows.iter()
                .all(|row| crate::ui::wrap::cols(row) <= usize::from(width)),
            "{rows:#?}"
        );
        assert!(
            rows.iter().any(|row| row.ends_with("· API key · in use")),
            "{rows:#?}"
        );
    }
    let confirm = |app: &mut App, selected: usize| {
        let page = app.key_onboarding.as_mut().expect("open");
        page.selected = selected;
        page.step = KeyStep::ConfirmLogout { selected: 0 };
        let lines = key_onboarding_lines(app.key_onboarding.as_ref().expect("open"), 78, 40);
        assert_frame_hugs_content("logout confirmation", &lines);
        login_page_at(app, 78, 40).join("\n")
    };
    let text = confirm(&mut app, 1);
    assert!(
        text.contains("The session runs on it, so it switches to the offline demo."),
        "{text}"
    );
    let text = confirm(&mut app, 0);
    assert!(!text.contains("offline demo"), "not in use: {text}");
    // A shell copy keeps the session signed in: there is no switch to warn of.
    let mut app = open(true);
    let text = confirm(&mut app, 1);
    assert!(
        text.contains("Your shell still supplies OPENROUTER_API_KEY."),
        "{text}"
    );
    assert!(!text.contains("offline demo"), "{text}");
}
