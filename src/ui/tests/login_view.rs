//! The inline `/login` onboarding (`docs/llm/llm.md`).

use super::*;

/// The key step's whole page height for a provider the file describes in no
/// words (see `key_onboarding_lines`); a description block grows it.
const LOGIN_KEY_ROWS: u16 = 8;

/// The row every whole list page's `❯` search line sits on — rule(0) title(1)
/// where-it-saves(2) gap(3) search(4), on a width that takes the header in
/// two rows. Pinned *here* rather than in the theme: it is a claim about the
/// page's shape, which is a thing to test, while the paint finds its own
/// caret seat in the page it just built (`view_prompt_row`).
const LOGIN_SEARCH_ROW: u16 = 4;

/// The row a whole list page's first choice sits on, one gap below the
/// search line.
const LOGIN_FIRST_ROW: usize = 6;

/// An empty search line, which says what typing searches (`/skills`' own).
const LOGIN_EMPTY_SEARCH: &str = "  ❯ Search by name or description";

/// The row the key step's `❯` field sits on when nothing stands between it
/// and the header — top(0) title(1) where-it-saves(2) gap(3) field(4). A
/// described provider pushes it down, which is the whole reason the seat is
/// found and not counted.
const LOGIN_KEY_INPUT_ROW: u16 = 4;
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
    assert_eq!(
        row(&buf, LOGIN_KEY_INPUT_ROW, 60).trim_end(),
        "  ❯ Paste your API key, then press Enter"
    );
}

#[test]
fn the_key_page_says_which_variable_the_key_is_saved_under() {
    // The one line a careful reader wants before pasting a secret: the name
    // it goes by, and the file it lands in.
    let rule = "─".repeat(60);
    assert_eq!(
        login_page_at(&login_app_key(), 60, 200),
        [
            rule.as_str(),
            "  Enter your OpenRouter API key",
            "  Saved as OPENROUTER_API_KEY in ~/.alter-zero/.env",
            "",
            "  ❯ Paste your API key, then press Enter",
            "",
            "  Enter to save · Esc to go back",
            rule.as_str(),
        ]
    );
}

#[test]
fn render_live_shows_the_onboarding_when_open() {
    let app = login_app_provider();
    // Its natural height, like the boundary paints it (the flow is pinned at
    // the region's bottom — the strip above it owns any slack).
    let mut buf = buffer(60, key_onboarding_height(&app, 60, 40).unwrap());
    render_live(buf.area, &mut buf, &app);
    // The onboarding stands in for the composer: top rule, `❯` search line,
    // and the provider list.
    assert!(row(&buf, 0, 60).starts_with('─'), "top rule");
    assert!(row(&buf, LOGIN_SEARCH_ROW, 60).contains('❯'), "search line");
    let first = row(&buf, LOGIN_FIRST_ROW as u16, 60);
    assert!(first.contains("OpenRouter"), "a provider row: {first:?}");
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

pub(super) fn login_app_key() -> App {
    let mut app = login_app_provider();
    // Advance to the masked key step for the highlighted provider (index 0).
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::Key;
    onboarding.chosen = Some(0);
    app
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

// --- the questions: the root, and how to sign in to an account that offers
// two ways (docs/llm/llm.md, docs/providers/chatgpt.md) ---

/// The root over three accounts, two of them signed in to, two providers,
/// one with a key, and two servers, neither pointed at.
fn login_app_ways() -> App {
    let mut app = login_app_accounts();
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::Method;
    for local in &mut onboarding.locals {
        local.configured = false;
    }
    app
}

/// Highlight row `selected` of the open step.
fn select(app: &mut App, selected: usize) {
    app.key_onboarding.as_mut().expect("open").selected = selected;
}

#[test]
fn the_root_numbers_its_ways_in_and_says_what_is_behind_each() {
    // The lists' header over numbered answers, each saying how much of it is
    // set up, and a dim row naming what the highlighted one signs in to: the
    // labels alone never said which of the three an account or a key was for.
    let rule = "─".repeat(70);
    let app = login_app_ways();
    assert_eq!(
        login_page_at(&app, 70, 200),
        [
            rule.as_str(),
            "  Select login method",
            "  Connect a model provider for all directories",
            "",
            "  ❯ 1. Sign in with an account      ✔ 2 configured",
            "    2. Sign in with an API key      ✔ 1 configured",
            "    3. Sign in with a local model   ◯ unconfigured",
            "",
            "  Anthropic Console, ChatGPT Codex and GitHub Copilot",
            "",
            "  ↑↓ navigate  enter select  esc close",
            rule.as_str(),
        ]
    );
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let lines = crate::ui::login_view::key_onboarding_lines(onboarding, 70, 200);
    assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
}

#[test]
fn a_question_lights_the_highlighted_answer_and_a_status_only_its_check() {
    use crate::ui::theme::{LOGIN_CONFIGURED_MARK, LOGIN_UNCONFIGURED_MARK, model_active_color};
    let app = login_app_ways();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let highlighted = page_row(onboarding, 70, "Sign in with an account");
    for part in ["❯", "1.", "Sign in with an account"] {
        assert_eq!(
            span_fg(&highlighted, part),
            Some(model_selected_color()),
            "{part}"
        );
    }
    assert_eq!(
        span_fg(&highlighted, LOGIN_CONFIGURED_MARK),
        Some(model_active_color())
    );
    assert_eq!(
        span_fg(&highlighted, "2 configured"),
        Some(model_meta_color())
    );
    let other = page_row(onboarding, 70, "Sign in with a local model");
    assert_ne!(
        span_fg(&other, "Sign in with a local model"),
        Some(model_selected_color())
    );
    for part in [LOGIN_UNCONFIGURED_MARK, "unconfigured"] {
        assert_eq!(span_fg(&other, part), Some(model_meta_color()), "{part}");
    }
    let detail = page_row(onboarding, 70, "Anthropic Console");
    assert_eq!(
        span_fg(&detail, "Anthropic Console"),
        Some(model_meta_color())
    );
}

#[test]
fn the_root_names_as_much_of_the_highlighted_way_in_as_fits() {
    // The names come from the lists themselves and take one row at any
    // width, so moving the highlight never moves the page.
    for (selected, width, detail) in [
        (
            0,
            53,
            "  Anthropic Console, ChatGPT Codex and GitHub Copilot",
        ),
        (0, 52, "  Anthropic Console, ChatGPT Codex and 1 more"),
        (0, 40, "  Anthropic Console and 2 more"),
        (0, 20, "  Anthropic Console…"),
        (1, 70, "  OpenRouter and Together AI"),
        (2, 70, "  LM Studio and Ollama"),
    ] {
        let mut app = login_app_ways();
        let height = login_page_at(&app, width, 200).len();
        select(&mut app, selected);
        let texts = login_page_at(&app, width, 200);
        assert!(texts.iter().any(|t| t == detail), "{detail:?}: {texts:#?}");
        assert_eq!(texts.len(), height, "{detail:?}: {texts:#?}");
    }
}

#[test]
fn a_narrow_root_gives_up_a_status_before_a_way_in() {
    // Seven columns of marker and number and twenty-six of label come first;
    // the status keeps its words from fifty columns, its mark from
    // thirty-five, and the label is cut only when it alone doesn't fit.
    let app = login_app_ways();
    for (width, row) in [
        (50, "    3. Sign in with a local model   ◯ unconfigured"),
        (49, "    3. Sign in with a local model ◯"),
        (35, "    3. Sign in with a local model ◯"),
        (34, "    3. Sign in with a local model"),
        (32, "    3. Sign in with a local mod…"),
    ] {
        let texts = login_page_at(&app, width, 200);
        assert!(texts.iter().any(|t| t == row), "{width}: {texts:#?}");
    }
    // Every status is on one column, whichever form they take.
    let texts = login_page_at(&app, 40, 200);
    let marks: Vec<_> = texts
        .iter()
        .filter_map(|t| col_of(t, "✔").or_else(|| col_of(t, "◯")))
        .collect();
    assert_eq!(marks, [34, 34, 34], "{texts:#?}");
}

#[test]
fn a_way_in_with_nothing_behind_it_says_so() {
    // A provider file that stands alone (docs/providers/user-providers.md)
    // may declare no account at all: neither set up nor waiting to be, and
    // nothing a search failed to match.
    let mut app = login_app_ways();
    app.key_onboarding.as_mut().unwrap().subscriptions.clear();
    let texts = login_page_at(&app, 70, 200);
    for row in [
        "  ❯ 1. Sign in with an account",
        "  None in your provider file",
    ] {
        assert!(texts.iter().any(|t| t == row), "{row:?}: {texts:#?}");
    }
    app.key_onboarding.as_mut().unwrap().step = KeyStep::Subscription;
    let texts = login_page_at(&app, 70, 200);
    assert_eq!(
        texts[LOGIN_FIRST_ROW], "  None in your provider file",
        "{texts:#?}"
    );
    assert_eq!(texts[texts.len() - 2], "  esc back", "{texts:#?}");
}

#[test]
fn the_sign_in_method_choice_is_the_roots_question_about_one_account() {
    // The account's own description under the title, then the two ways in,
    // the highlighted one saying what it will ask for: "headless" is the one
    // word that tells a user on an SSH box which row is theirs, and this
    // row says why.
    let rule = "─".repeat(76);
    let page = |rows: [&str; 2], detail: &str| {
        [
            rule.as_str(),
            "  Select ChatGPT Codex login method",
            "  Sign in with your ChatGPT Plus/Pro account",
            "",
            rows[0],
            rows[1],
            "",
            detail,
            "",
            "  ↑↓ navigate  enter select  esc back",
            rule.as_str(),
        ]
        .map(String::from)
    };
    let mut app = login_app_signin_method();
    assert_eq!(
        login_page_at(&app, 76, 200),
        page(
            [
                "  ❯ 1. Browser login (default)",
                "    2. Device code login (headless)"
            ],
            "  Open a link in a browser on this machine."
        )
    );
    select(&mut app, 1);
    assert_eq!(
        login_page_at(&app, 76, 200),
        page(
            [
                "    1. Browser login (default)",
                "  ❯ 2. Device code login (headless)"
            ],
            "  Enter a one-time code in a browser on any device."
        )
    );
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let lines = crate::ui::login_view::key_onboarding_lines(onboarding, 76, 200);
    assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
}

#[test]
fn an_account_described_in_no_words_leaves_no_blank_under_its_title() {
    let mut app = login_app_signin_method();
    for account in &mut app.key_onboarding.as_mut().unwrap().subscriptions {
        account.description.clear();
    }
    let texts = login_page_at(&app, 76, 200);
    assert_eq!(
        texts[1..4],
        [
            "  Select ChatGPT Codex login method",
            "",
            "  ❯ 1. Browser login (default)"
        ],
        "{texts:#?}"
    );
}

#[test]
fn a_question_hides_the_cursor_on_its_highlighted_answer() {
    // Nothing to type into, so the caret hides — and a kitty cursor trail
    // still animates toward its seat, which is the marker every other menu
    // seats it on.
    for (mut app, answers) in [(login_app_ways(), 3), (login_app_signin_method(), 2)] {
        assert!(!cursor_visible(&app), "a question, not a field");
        for selected in 0..answers {
            select(&mut app, selected);
            let texts = login_page_at(&app, 76, 200);
            let row = texts
                .iter()
                .position(|t| t.starts_with("  ❯ "))
                .expect("the highlighted answer");
            let area = Rect::new(0, 0, 76, u16::try_from(texts.len()).expect("rows"));
            assert_eq!(
                cursor_position(area, &app),
                (2, u16::try_from(row).expect("row")),
                "{texts:#?}"
            );
        }
    }
}

#[test]
fn a_question_keeps_its_title_and_highlighted_answer_at_every_height() {
    // The detail yields first, then the line under the title and the gaps,
    // then the rules, the other answers and the hint. The title says what
    // the answers answer, so it never goes; nothing flows, and the hidden
    // cursor stays on the highlighted answer.
    for (app, width, title, highlighted) in [
        (
            login_app_ways(),
            70,
            "  Select login method",
            "  ❯ 1. Sign in with an account",
        ),
        (
            login_app_signin_method(),
            76,
            "  Select ChatGPT Codex login method",
            "  ❯ 1. Browser login (default)",
        ),
    ] {
        for height in 1..=14_u16 {
            let texts = login_page_at(&app, width, height);
            assert!(texts.len() <= usize::from(height), "{height}: {texts:#?}");
            assert!(texts.iter().any(|t| t == title), "{height}: {texts:#?}");
            assert!(
                height < 3 || texts.iter().any(|t| t.contains("esc ")),
                "{height}: the hint stays: {texts:#?}"
            );
            let row = texts.iter().position(|t| t.starts_with(highlighted));
            assert_eq!(row.is_some(), height >= 2, "{height}: {texts:#?}");
            if let Some(row) = row {
                let area = Rect::new(0, 0, width, u16::try_from(texts.len()).expect("rows"));
                assert_eq!(
                    cursor_position(area, &app),
                    (2, u16::try_from(row).expect("row")),
                    "{height}: {texts:#?}"
                );
            }
            assert!(
                crate::ui::view_flow(&app, width, height, 1000).is_none(),
                "{height}: nothing flows"
            );
        }
    }
}

#[test]
fn a_short_terminal_keeps_all_three_ways_in_down_to_seven_rows() {
    let app = login_app_ways();
    let rule = "─".repeat(70);
    let ways = [
        "  ❯ 1. Sign in with an account      ✔ 2 configured",
        "    2. Sign in with an API key      ✔ 1 configured",
        "    3. Sign in with a local model   ◯ unconfigured",
    ];
    let (rule, hint) = (rule.as_str(), "  ↑↓ navigate  enter select  esc close");
    let without_detail = [
        rule,
        "  Select login method",
        "  Connect a model provider for all directories",
        "",
        ways[0],
        ways[1],
        ways[2],
        "",
        hint,
        rule,
    ];
    for height in [11, 10] {
        assert_eq!(login_page_at(&app, 70, height), without_detail, "{height}");
    }
    assert_eq!(
        login_page_at(&app, 70, 9),
        [
            rule,
            "  Select login method",
            "",
            ways[0],
            ways[1],
            ways[2],
            "",
            hint,
            rule
        ]
    );
    assert_eq!(
        login_page_at(&app, 70, 7),
        [
            rule,
            "  Select login method",
            ways[0],
            ways[1],
            ways[2],
            hint,
            rule
        ]
    );
}

#[test]
fn a_long_account_name_is_cut_in_the_method_title() {
    // A name is the provider file's to choose; one that would spill past the
    // frame is cut with an ellipsis instead.
    let mut app = login_app_signin_method();
    for account in &mut app.key_onboarding.as_mut().unwrap().subscriptions {
        account.name = "An Account With A Very Long Name Indeed".into();
    }
    let texts = login_page_at(&app, 30, 200);
    assert_eq!(texts[1], "  Select An Account With A Ve…", "{texts:#?}");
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
    assert_eq!(texts[5], "  esc cancel", "{texts:?}");
    assert!(is_rule(&texts[6]), "{texts:?}");
}

#[test]
fn the_sign_in_hint_names_only_the_keys_the_page_takes_now() {
    // `c` copies once there is a code or a link, and not one that has
    // failed; Esc stops a sign-in that is under way, and only leaves one that
    // is over.
    use crate::app::{DeviceStatus, SigninKind};
    for (kind, copies) in [
        (SigninKind::DeviceCode, "  c copy code  esc cancel"),
        (SigninKind::BrowserLink, "  c copy link  esc cancel"),
    ] {
        let mut app = login_app_device();
        for (status, delivered, hint) in [
            (DeviceStatus::Starting, false, "  esc cancel"),
            (DeviceStatus::Waiting, true, copies),
            (DeviceStatus::Failed("no".into()), true, "  esc back"),
            (DeviceStatus::Failed("no".into()), false, "  esc back"),
        ] {
            let device = app
                .key_onboarding
                .as_mut()
                .and_then(|o| o.device.as_mut())
                .expect("the sign-in page");
            device.kind = kind;
            device.status = status;
            let (uri, code) = if delivered {
                ("https://github.com/login/device", "C363-262E")
            } else {
                ("", "")
            };
            device.verification_uri = uri.into();
            device.user_code = code.into();
            let texts = login_page_at(&app, 72, 200);
            assert_eq!(texts[texts.len() - 2], hint, "{texts:#?}");
        }
    }
}

#[test]
fn the_code_box_is_lit_while_the_code_is_good() {
    // The boxed pages' box, in the accent while it is what `c` copies and in
    // the frame's colour once the sign-in has failed.
    let mut app = login_app_device();
    let border = |app: &App| {
        let onboarding = app.key_onboarding.as_ref().unwrap();
        span_fg(&page_row(onboarding, 72, "╭"), "╭")
    };
    assert_eq!(border(&app), Some(model_selected_color()));
    app.fail_device_login("The code expired");
    assert_eq!(border(&app), Some(crate::ui::theme::border_color()));
}

#[test]
fn a_narrow_sign_in_page_wraps_the_code_inside_its_box() {
    // A code cut at the edge is a code typed wrong.
    let texts = login_page_at(&login_app_device(), 17, 200);
    assert!(
        texts.iter().all(|t| crate::ui::wrap::cols(t) <= 17),
        "{texts:#?}"
    );
    let boxed: String = texts
        .iter()
        .filter(|t| t.contains('│'))
        .map(|t| t.replace(['│', ' '], ""))
        .collect();
    assert_eq!(boxed, "C363-262E", "{texts:#?}");
    assert!(texts.iter().any(|t| t.contains('╯')), "{texts:#?}");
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

// --- the lists: `/skills`' page over accounts, keys and servers (docs/llm/llm.md) ---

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

/// The display column `needle` starts on in `text`.
fn col_of(text: &str, needle: &str) -> Option<usize> {
    text.find(needle)
        .map(|at| crate::ui::wrap::cols(&text[..at]))
}

/// The account list over three accounts: the first highlighted and not
/// signed in to, the other two signed in.
fn login_app_accounts() -> App {
    let account = |id: &str, name: &str, description: &str, configured| SubscriptionChoice {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        configured,
        kinds: vec![SigninKind::DeviceCode],
    };
    let mut app = App::new();
    app.open_key_onboarding(
        login_choices(),
        vec![
            account(
                "anthropic_console",
                "Anthropic Console",
                "Sign in with your Anthropic account (billed to your API org)",
                false,
            ),
            account(
                "chatgpt_codex",
                "ChatGPT Codex",
                "Sign in with your ChatGPT Plus/Pro account",
                true,
            ),
            account(
                "github_copilot",
                "GitHub Copilot",
                "Sign in with your GitHub account",
                true,
            ),
        ],
        login_locals(),
        "~/.alter-zero/.env",
    );
    app.key_onboarding.as_mut().unwrap().step = KeyStep::Subscription;
    app
}

/// Search the open list for `query`.
fn search(app: &mut App, query: &str) {
    app.key_onboarding.as_mut().expect("open").query = query.to_string();
}

#[test]
fn the_account_list_is_the_skills_page_over_accounts() {
    // What is being chosen over where the choice is saved, the search line
    // saying what it searches, the names with their statuses in one column,
    // and the highlighted account described beside them.
    let rule = "─".repeat(90);
    assert_eq!(
        login_page_at(&login_app_accounts(), 90, 200),
        [
            rule.as_str(),
            "  Select account",
            "  Sign-ins are saved to ~/.alter-zero/.env for all directories",
            "",
            LOGIN_EMPTY_SEARCH,
            "",
            "  → Anthropic Console   ◯ unconfigured    Anthropic Console",
            "    ChatGPT Codex       ✔ configured      Sign in with your Anthropic account (billed to",
            "    GitHub Copilot      ✔ configured      your API org)",
            "    (1/3)",
            "",
            "  ↑↓ navigate  enter sign in  esc back",
            rule.as_str(),
        ]
    );
}

#[test]
fn every_list_is_titled_over_where_its_choice_is_saved() {
    for (app, title, saved, hint) in [
        (
            login_app_accounts(),
            "  Select account",
            "  Sign-ins are saved to ~/.alter-zero/.env for all directories",
            "  ↑↓ navigate  enter sign in  esc back",
        ),
        (
            login_app_provider(),
            "  Select provider",
            "  Keys are saved to ~/.alter-zero/.env for all directories",
            "  ↑↓ navigate  enter select  esc back",
        ),
        (
            login_app_local(),
            "  Select local server",
            "  Addresses are saved to ~/.alter-zero/.env for all directories",
            "  ↑↓ navigate  enter connect  esc back",
        ),
    ] {
        let onboarding = app.key_onboarding.as_ref().unwrap();
        let lines = crate::ui::login_view::key_onboarding_lines(onboarding, 90, 200);
        assert!(wears_the_title_dress(&lines[1]), "{:?}", lines[1]);
        let texts = login_page_at(&app, 90, 200);
        assert_eq!(texts[1], title, "{texts:#?}");
        assert_eq!(texts[2], saved, "{texts:#?}");
        assert_eq!(texts[usize::from(LOGIN_SEARCH_ROW)], LOGIN_EMPTY_SEARCH);
        assert_eq!(texts[texts.len() - 2], hint, "{texts:#?}");
    }
}

#[test]
fn every_status_sits_in_one_column_and_only_the_check_is_coloured() {
    // "Which of these can I use?" is the question a sign-in list is opened
    // to answer, so both answers are spelled out, one under the other. The ✔
    // is what the eye hunts for and wears the green the `/model` picker's
    // does; its word and the whole of the other state are facts, and dim.
    use crate::ui::theme::{LOGIN_CONFIGURED_MARK, LOGIN_UNCONFIGURED_MARK, model_active_color};
    let app = login_app_accounts();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let signed_out = page_row(onboarding, 90, "→ Anthropic Console");
    let signed_in = page_row(onboarding, 90, "GitHub Copilot");
    assert_eq!(col_of(&plain(&signed_out), "◯ unconfigured"), Some(24));
    assert_eq!(col_of(&plain(&signed_in), "✔ configured"), Some(24));
    assert_eq!(
        span_fg(&signed_in, LOGIN_CONFIGURED_MARK),
        Some(model_active_color())
    );
    assert_eq!(span_fg(&signed_in, "configured"), Some(model_meta_color()));
    assert_eq!(
        span_fg(&signed_out, LOGIN_UNCONFIGURED_MARK),
        Some(model_meta_color())
    );
    assert_eq!(
        span_fg(&signed_out, "unconfigured"),
        Some(model_meta_color())
    );
}

#[test]
fn searching_a_list_never_moves_its_columns() {
    // The status and the description are seated by the whole list, not by
    // the names a search leaves on screen.
    let mut app = login_app_accounts();
    let columns = |app: &App, name: &str, mark: &str| {
        let texts = login_page_at(app, 90, 200);
        let row = &texts[LOGIN_FIRST_ROW];
        assert!(row.starts_with(&format!("  → {name}")), "{texts:#?}");
        let described = row.rfind(name).expect("described beside the list");
        (
            col_of(row, mark).expect("a status"),
            crate::ui::wrap::cols(&row[..described]),
        )
    };
    let all = columns(&app, "Anthropic Console", "◯");
    search(&mut app, "copilot");
    assert_eq!(columns(&app, "GitHub Copilot", "✔"), all);
}

#[test]
fn the_highlighted_choice_is_described_beside_the_list_or_under_it() {
    // The description is where a provider file cautions about an unofficial
    // sign-in, so it is read before Enter rather than never.
    let mut app = login_app_accounts();
    app.key_onboarding.as_mut().unwrap().selected = 2;
    let wide = login_page_at(&app, 90, 200);
    assert!(
        wide[LOGIN_FIRST_ROW].ends_with("    GitHub Copilot"),
        "{wide:#?}"
    );
    assert!(
        wide[LOGIN_FIRST_ROW + 1].ends_with("    Sign in with your GitHub account"),
        "{wide:#?}"
    );
    assert!(
        wide[LOGIN_FIRST_ROW + 2].starts_with("  → GitHub Copilot"),
        "{wide:#?}"
    );
    let narrow = login_page_at(&app, 60, 200);
    let counter = narrow
        .iter()
        .position(|t| t == "    (3/3)")
        .expect("the counter");
    assert_eq!(
        narrow[counter + 1..counter + 4],
        ["", "  GitHub Copilot", "  Sign in with your GitHub account"],
        "{narrow:#?}"
    );
}

#[test]
fn a_cramped_list_keeps_recognizable_names_and_its_marks() {
    // Too narrow for the words, the mark alone says it, and the name keeps
    // the room; either way a cut name shows its cut.
    let texts = login_page_at(&login_app_accounts(), 20, 200);
    for row in ["  → Anthropic Con… ◯", "    ChatGPT Codex  ✔"] {
        assert!(texts.iter().any(|t| t == row), "{row:?}: {texts:#?}");
    }
    let mut app = login_app_provider();
    app.key_onboarding.as_mut().unwrap().providers[0].name =
        "An Extremely Long Provider Display Name".into();
    let texts = login_page_at(&app, 30, 200);
    assert!(
        texts.iter().any(|t| t == "  → An Extre…   ✔ configured"),
        "{texts:#?}"
    );
}

#[test]
fn an_empty_search_line_says_what_it_searches_behind_the_caret() {
    let app = login_app_provider();
    let onboarding = app.key_onboarding.as_ref().unwrap();
    let suggestion = page_row(onboarding, 60, "Search by name");
    assert_eq!(plain(&suggestion), LOGIN_EMPTY_SEARCH);
    assert_eq!(
        span_fg(&suggestion, "Search by name"),
        Some(model_meta_color())
    );
    let rows = key_onboarding_height(&app, 60, 40).unwrap();
    assert_eq!(
        cursor_position(Rect::new(0, 0, 60, rows), &app),
        (4, LOGIN_SEARCH_ROW)
    );
}

#[test]
fn a_long_search_shows_its_end_with_the_caret_after_it() {
    // Four columns for the prompt, five for the query, one for the caret:
    // two whole wide characters of its tail fit (`/skills`' own rule).
    let mut app = login_app_provider();
    search(&mut app, "too-long界界界");
    let texts = login_page_at(&app, 10, 200);
    let row = texts
        .iter()
        .position(|t| t == "  ❯ 界界")
        .unwrap_or_else(|| panic!("the query's tail: {texts:#?}"));
    let area = Rect::new(0, 0, 10, u16::try_from(texts.len()).expect("rows"));
    assert_eq!(
        cursor_position(area, &app),
        (8, u16::try_from(row).expect("row"))
    );
}

#[test]
fn the_list_hint_names_only_what_each_key_does_now() {
    // Esc clears a search before it goes back, a lone match has nowhere to
    // move, and Enter does nothing with none. Too narrow, whole clauses give
    // way from the front and Esc's never does.
    let mut app = login_app_accounts();
    for (query, width, hint) in [
        ("", 90, "  ↑↓ navigate  enter sign in  esc back"),
        ("c", 90, "  ↑↓ navigate  enter sign in  esc clear search"),
        ("copilot", 90, "  enter sign in  esc clear search"),
        ("zzz", 90, "  esc clear search"),
        ("", 30, "  enter sign in  esc back"),
        ("", 20, "  esc back"),
    ] {
        search(&mut app, query);
        let texts = login_page_at(&app, width, 200);
        assert_eq!(
            texts[texts.len() - 2],
            hint,
            "width {width}, query {query:?}"
        );
    }
}

#[test]
fn a_search_matching_nothing_says_so_and_how_to_undo_it() {
    let rule = "─".repeat(78);
    for (mut app, title, saved, placeholder) in [
        (
            login_app_accounts(),
            "  Select account",
            "  Sign-ins are saved to ~/.alter-zero/.env for all directories",
            "  No matching accounts",
        ),
        (
            login_app_provider(),
            "  Select provider",
            "  Keys are saved to ~/.alter-zero/.env for all directories",
            "  No matching providers",
        ),
        (
            login_app_local(),
            "  Select local server",
            "  Addresses are saved to ~/.alter-zero/.env for all directories",
            "  No matching servers",
        ),
    ] {
        search(&mut app, "zzz");
        assert_eq!(
            login_page_at(&app, 78, 200),
            [
                rule.as_str(),
                title,
                saved,
                "",
                "  ❯ zzz",
                "",
                placeholder,
                "",
                "  esc clear search",
                rule.as_str(),
            ]
        );
    }
}

#[test]
fn an_account_is_findable_by_the_words_of_its_description() {
    let mut app = login_app_accounts();
    search(&mut app, "plus/pro");
    let texts = login_page_at(&app, 90, 200);
    assert!(
        texts[LOGIN_FIRST_ROW].starts_with("  → ChatGPT Codex"),
        "{texts:#?}"
    );
    assert!(
        texts[LOGIN_FIRST_ROW + 1].starts_with("    (1/1)"),
        "{texts:#?}"
    );
}

#[test]
fn a_long_env_path_wraps_under_the_title() {
    // Where a secret is kept is never cut: the path is the end of its line,
    // so a narrow terminal would lose exactly that.
    let mut app = login_app_provider();
    app.key_onboarding.as_mut().unwrap().env_path =
        "~/.config/alter-zero/deeply/nested/credentials.env".into();
    let texts = login_page_at(&app, 40, 200);
    assert!(
        texts.iter().all(|t| crate::ui::wrap::cols(t) <= 40),
        "{texts:#?}"
    );
    // A path is one long word, so the wrap breaks it wherever the row ends;
    // without the spaces the pieces read as one again.
    let all = texts.concat().replace(' ', "");
    assert!(
        all.contains("~/.config/alter-zero/deeply/nested/credentials.env"),
        "{texts:#?}"
    );
}

/// A built `/login` page as trailing-trimmed row texts.
fn page_texts(onboarding: &KeyOnboarding, width: u16) -> Vec<String> {
    crate::ui::login_view::key_onboarding_lines(onboarding, width, 200)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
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
            description: format!("What provider {i} serves."),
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

/// The caret of an open list waits ahead of `suggestion`, on the search line
/// wherever the page `width` by `height` left it.
fn assert_caret_ahead_of(app: &App, width: u16, height: u16, suggestion: &str) {
    let texts = login_page_at(app, width, height);
    let row = texts
        .iter()
        .position(|t| t == suggestion)
        .unwrap_or_else(|| panic!("{height} rows: the search line: {texts:#?}"));
    let area = Rect::new(0, 0, width, u16::try_from(texts.len()).expect("rows"));
    assert_eq!(
        cursor_position(area, app),
        (4, u16::try_from(row).expect("row")),
        "{height} rows: {texts:#?}"
    );
}

#[test]
fn a_short_terminal_keeps_the_provider_choices_on_screen() {
    // Whole, the page is seventeen rows here. A row short, the description
    // and the counter yield and three providers sit between the overflow
    // slots; below twelve rows the header yields too. Bottom-anchored, it
    // would flow the search line and the highlighted provider into
    // scrollback instead.
    let app = seven_providers();
    let rule = "─".repeat(90);
    let whole = login_page_at(&app, 90, 200);
    assert_eq!(whole.len(), 17, "{whole:#?}");
    assert_eq!(login_page_at(&app, 90, 17), whole);
    let compact = [
        LOGIN_EMPTY_SEARCH,
        "",
        "  → Provider 0   ✔ configured",
        "    Provider 1   ✔ configured",
        "    Provider 2   ✔ configured",
        "  ↓ 4 more below",
        "  ↑↓ navigate  enter select  esc back",
        rule.as_str(),
    ];
    let mut with_header = vec![
        rule.as_str(),
        "  Select provider",
        "  Keys are saved to ~/.alter-zero/.env for all directories",
        "",
    ];
    with_header.extend(compact);
    assert_eq!(login_page_at(&app, 90, 16), with_header);
    assert_eq!(login_page_at(&app, 90, 12), with_header);
    let mut bare = vec![rule.as_str()];
    bare.extend(compact);
    assert_eq!(login_page_at(&app, 90, 11), bare);
}

#[test]
fn a_description_under_the_list_is_cut_to_one_row_before_the_list_shrinks() {
    let mut app = seven_providers();
    app.key_onboarding.as_mut().expect("open").providers[0].description =
        "One key for hundreds of models from every major lab, billed from a single balance.".into();
    let whole = login_page_at(&app, 60, 200);
    let short = login_page_at(&app, 60, u16::try_from(whole.len()).expect("rows") - 1);
    assert_eq!(short.len(), whole.len() - 1, "{short:#?}");
    let cut = short
        .iter()
        .find(|t| t.contains("One key for hundreds"))
        .expect("the description");
    assert!(cut.ends_with('…'), "{cut:?}");
    let rows = short.iter().filter(|t| t.contains("configured")).count();
    assert_eq!(rows, 7, "every provider stays: {short:#?}");
}

#[test]
fn the_compact_provider_window_rides_the_selection() {
    let mut app = seven_providers();
    app.key_onboarding.as_mut().expect("open").selected = 6;
    let texts = login_page_at(&app, 90, 11);
    assert_eq!(texts[2], "  ↑ 4 more above", "{texts:#?}");
    assert!(texts[5].starts_with("  → Provider 6"), "{texts:#?}");
    assert_eq!(texts[6], "", "nothing below the last row: {texts:#?}");
}

#[test]
fn a_provider_of_the_users_own_shows_beside_the_shipped_seven() {
    // `providers.toml` ships seven keyed providers: one added to them
    // (docs/providers/user-providers.md) must not scroll one away, and only
    // a list longer than that opens windowed.
    let mut app = seven_providers();
    let mut another = |name: &str| {
        let onboarding = app.key_onboarding.as_mut().expect("open");
        let mut own = onboarding.providers[0].clone();
        own.id = name.to_ascii_lowercase();
        own.name = name.into();
        onboarding.providers.push(own);
        login_page_at(&app, 90, 40)
    };
    let shown = |texts: &[String]| texts.iter().filter(|t| t.contains("configured")).count();
    let eight = another("Zeta");
    assert_eq!(shown(&eight), 8, "{eight:#?}");
    let nine = another("Zulu");
    assert_eq!(shown(&nine), 8, "a ninth scrolls: {nine:#?}");
    assert!(
        nine.iter().any(|t| t == "    (1/9)"),
        "the counter says how many there are: {nine:#?}"
    );
}

#[test]
fn a_list_keeps_its_search_line_and_caret_at_every_height() {
    let mut app = seven_providers();
    for width in [40, 90] {
        assert_sheds_to_its_search_line(
            |height| login_page_at(&app, width, height),
            "Search by name or description",
            "→ Provider 0",
            "esc back",
        );
        for height in 1..=30 {
            assert_caret_ahead_of(&app, width, height, LOGIN_EMPTY_SEARCH);
            assert!(
                crate::ui::view_flow(&app, width, height, 1000).is_none(),
                "{height} rows: nothing flows"
            );
        }
    }
    search(&mut app, "zzz");
    assert_sheds_to_its_search_line(
        |height| login_page_at(&app, 70, height),
        "zzz",
        "No matching providers",
        "esc clear search",
    );
    for height in 1..=12 {
        assert_caret_on_search_line(&app, &login_page_at(&app, 70, height), 70, "zzz");
    }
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
pub(super) fn login_app_local() -> App {
    let mut app = login_app();
    app.key_onboarding.as_mut().unwrap().step = KeyStep::Local;
    app
}

/// The `/login` flow on `id`'s server page, nothing typed.
pub(super) fn login_app_server(id: &str) -> App {
    let mut app = login_app_local();
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::Server;
    onboarding.chosen_local = onboarding.locals.iter().position(|l| l.id == id);
    assert!(onboarding.chosen_local.is_some(), "no local server {id:?}");
    onboarding.server = Some(crate::app::ServerPage::default());
    app
}

/// The open server page, to set its state up.
pub(super) fn server_mut(app: &mut App) -> &mut crate::app::ServerPage {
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
fn the_server_page_says_which_variable_each_answer_is_saved_under() {
    let mut app = login_app_server("lmstudio");
    let second = |app: &App| login_page_at(app, 70, 200)[2].clone();
    assert_eq!(
        second(&app),
        "  Saved as LMSTUDIO_HOST in ~/.alter-zero/.env"
    );
    server_mut(&mut app).token_for = Some(crate::app::TokenAsk {
        host: "gpu-box:1234".into(),
        reason: "LM Studio at gpu-box:1234 wants an API token.".into(),
    });
    assert_eq!(
        second(&app),
        "  Saved as LM_API_TOKEN in ~/.alter-zero/.env"
    );
    // An address the provider block fixes is saved nowhere.
    let mut fixed = login_app_local();
    let onboarding = fixed.key_onboarding.as_mut().unwrap();
    onboarding.locals.push(fixed_server());
    onboarding.step = KeyStep::Server;
    onboarding.chosen_local = Some(2);
    onboarding.server = Some(crate::app::ServerPage::default());
    assert!(
        !login_page_at(&fixed, 70, 200)
            .iter()
            .any(|t| t.contains("Saved as")),
        "nothing to save"
    );
}

#[test]
fn a_narrow_form_hint_keeps_the_key_that_goes_back() {
    // Whole clauses give way from the front, as under the lists: never a
    // hint that ends on "Esc to go ba…".
    for (app, width, hint) in [
        (login_app_key(), 32, "  Enter to save · Esc to go back"),
        (login_app_key(), 31, "  Esc to go back"),
        (
            login_app_server("lmstudio"),
            41,
            "  Enter to test and save · Esc to go back",
        ),
        (login_app_server("lmstudio"), 40, "  Esc to go back"),
    ] {
        let texts = login_page_at(&app, width, 200);
        assert_eq!(texts[texts.len() - 2], hint, "{width}: {texts:#?}");
    }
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
    assert_eq!(
        plain(&empty).trim_end(),
        "  ❯ Paste the token, then press Enter"
    );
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
fn a_long_key_address_or_token_keeps_its_end_at_the_caret() {
    // An API key is longer than most terminals are wide: its dots ran to the
    // last column with the caret on the last of them, and an address lost
    // the end being typed.
    let mut key = login_app_provider();
    key.key_onboarding.as_mut().unwrap().step = KeyStep::Key;
    type_into(&mut key, LONG_TEXT);
    assert_field_ends_at_its_caret("the key", &key, "•••••");
    let mut address = login_app_server("lmstudio");
    type_into(&mut address, LONG_TEXT);
    assert_field_ends_at_its_caret("the address", &address, "-6789");
    let mut token = login_app_server("lmstudio");
    server_mut(&mut token).token_for = Some(crate::app::TokenAsk {
        host: "gpu-box".into(),
        reason: "LM Studio at gpu-box:1234 wants an API token.".into(),
    });
    type_into(&mut token, LONG_TEXT);
    assert_field_ends_at_its_caret("the token", &token, "•••••");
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
            text.contains("→ ChatGPT Codex   OAuth") && text.contains("OpenRouter      API key"),
            "{text}"
        );
        assert!(!text.contains("private-"));
        let suggestion = "Search by name or variable";
        assert_sheds_to_its_search_line(
            |height| login_page_at(&app, width, height),
            suggestion,
            "→ ChatGPT",
            "enter",
        );
        for height in 1..=25 {
            assert_caret_ahead_of(&app, width, height, &format!("  ❯ {suggestion}"));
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
fn logout_says_where_the_highlighted_sign_in_is_saved() {
    // docs/providers/logout.md: a variable's name alone doesn't say what it
    // is, so the detail words it as the key page does.
    use crate::app::LogoutChoice;
    use crate::llm::{EnvFile, ProvidersFile};
    let mut app = App::new();
    let store = EnvFile::parse(
        "GITHUB_COPILOT_TOKEN=private-token\nOPENROUTER_API_KEY=private-key\n\
         CHATGPT_CODEX_REFRESH_TOKEN=private-new\nOPENAI_CHATGPT_REFRESH_TOKEN=private-old\n",
    );
    let choices = LogoutChoice::from_providers(&ProvidersFile::builtin(), &store, |name| {
        matches!(name, "OPENROUTER_API_KEY" | "XAI_GROK_REFRESH_TOKEN")
    });
    app.open_logout(choices, "~/.alter-zero/.env");
    for (row, name, detail) in [
        (
            0,
            "ChatGPT Codex",
            "Saved as CHATGPT_CODEX_REFRESH_TOKEN, OPENAI_CHATGPT_REFRESH_TOKEN in \
             ~/.alter-zero/.env",
        ),
        (
            1,
            "GitHub Copilot",
            "Saved as GITHUB_COPILOT_TOKEN in ~/.alter-zero/.env",
        ),
        // What the shell supplies stays the news: signing out can't end it.
        (
            2,
            "OpenRouter",
            "Your shell still supplies OPENROUTER_API_KEY.",
        ),
        (
            3,
            "xAI Grok",
            "To sign out, unset XAI_GROK_REFRESH_TOKEN in your shell and restart.",
        ),
    ] {
        app.key_onboarding.as_mut().expect("open").selected = row;
        // Beside the list on a wide terminal, under it on a narrow one.
        let wide = login_page_at(&app, 160, 40);
        assert!(
            wide.iter()
                .any(|line| line.ends_with(&format!("   {detail}"))),
            "{name}: {wide:#?}"
        );
        let narrow = login_page_at(&app, 50, 40);
        let title = narrow
            .iter()
            .position(|line| line == &format!("  {name}"))
            .unwrap_or_else(|| panic!("{name} is not described: {narrow:#?}"));
        let told = narrow[title + 1..]
            .iter()
            .take_while(|line| !line.is_empty())
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(told, detail, "{narrow:#?}");
        assert!(!wide.join("\n").contains("private-"), "{wide:#?}");
    }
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
    app.on_paste("no-match");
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
    assert!(list.contains("OpenRouter      API key · in use"), "{list}");
    assert!(
        list.contains("ChatGPT Codex   OAuth") && !list.contains("OAuth · in use"),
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
            rows.iter().any(|row| row.ends_with("   API key · in use")),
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
