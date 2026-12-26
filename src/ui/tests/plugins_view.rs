//! The inline `/plugins` page's rendering (`docs/extensions/plugins.md` *The
//! `/plugins` page*).

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::app::{PLUGINS_JOB_DELAY, PluginDone, PluginsTab};
use crate::plugins::{
    CatalogMarketplace, CatalogPlugin, ComponentSummary, InstalledState, PluginCatalog,
    PluginFormat, PluginId,
};
use crate::ui::theme::{
    PLUGINS_TRUST_NOTE, ask_chip_current_bg, ask_warning_color, error_color, model_active_color,
    model_meta_color, model_selected_color,
};

const TALL: u16 = 200;

fn plugin(key: &str, installed: Option<bool>) -> CatalogPlugin {
    CatalogPlugin {
        id: PluginId::parse(key).unwrap(),
        display_name: None,
        description: Some(format!("What {key} does")),
        version: Some("1.0.0".to_string()),
        author: None,
        category: None,
        homepage: None,
        keywords: Vec::new(),
        source: "./plugins/x".to_string(),
        unavailable: None,
        format: Some(PluginFormat::ClaudeCode),
        components: Some(ComponentSummary {
            skills: vec!["writing-rules".to_string()],
            commands: vec!["hookify".to_string(), "list".to_string()],
            hooks: vec!["PreToolUse".to_string(), "Stop (2)".to_string()],
            hook_count: 3,
            unused: vec!["LSP servers".to_string()],
            ..ComponentSummary::default()
        }),
        installed: installed.map(|enabled| InstalledState {
            version: Some("1.0.0".to_string()),
            enabled,
            update: false,
            error: None,
            in_place: false,
        }),
        notes: Vec::new(),
        unread: None,
    }
}

fn market(name: &str, git: bool) -> CatalogMarketplace {
    CatalogMarketplace {
        name: name.to_string(),
        source: if git {
            format!("https://example.com/{name}.git")
        } else {
            format!("/srv/{name}")
        },
        git,
        description: Some(format!("The {name} catalog")),
        owner: Some("Team".to_string()),
        revision: git.then(|| "1a2b3c4d5e6f7a8b".to_string()),
        updated_at: Some(1_000),
        root: std::path::PathBuf::from("/m").join(name),
        plugins: 3,
        installed: 1,
        error: None,
        notes: Vec::new(),
        found: None,
    }
}

fn catalog() -> PluginCatalog {
    let mut deploy = plugin("deploy@team", None);
    deploy.description = Some("Ships builds to staging".to_string());
    let mut npm = plugin("npm-thing@team", None);
    npm.unavailable = Some("npm sources are not supported".to_string());
    PluginCatalog {
        marketplaces: vec![market("team", true), market("local", false)],
        plugins: vec![
            plugin("hookify@team", Some(true)),
            plugin("lint@local", Some(false)),
            deploy,
            npm,
        ],
        error: None,
    }
}

/// The page open over `catalog`.
fn open_with(catalog: PluginCatalog) -> App {
    let mut app = App::new();
    app.open_plugins_menu(true, catalog);
    app
}

fn plugins_app() -> App {
    open_with(catalog())
}

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// The page on a terminal `height` rows tall, as trimmed plain rows.
fn page_at(app: &App, width: u16, height: u16) -> Vec<String> {
    crate::ui::plugins_view::plugins_view_lines(app, width, height)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

fn page(app: &App) -> Vec<String> {
    page_at(app, 80, TALL)
}

fn has(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|t| t.contains(needle))
}

/// The rows between the search line and the hint, without the gap on either
/// side of them.
fn body(texts: &[String]) -> &[String] {
    let search = texts
        .iter()
        .position(|t| t.starts_with("  ❯"))
        .expect("the search line");
    &texts[search + 2..texts.len() - 3]
}

/// What stands beside the list: its rows from the column the first of them,
/// the plugin's `title`, opens on.
fn beside(texts: &[String], title: &str) -> Vec<String> {
    let body = body(texts);
    let start = body[0].rfind(title).expect("the title beside the list");
    let column = crate::ui::wrap::cols(&body[0][..start]);
    body.iter()
        .map(|row| row.chars().skip(column).collect())
        .collect()
}

/// The page's hint, over the closing rule.
fn hint(texts: &[String]) -> &str {
    texts.iter().rev().nth(1).expect("the hint")
}

/// Show `tab`, stepping there as ←/→ do.
fn go_to(app: &mut App, tab: &PluginsTab) {
    while app.plugins_menu.as_ref().unwrap().tab != *tab {
        press(app, KeyCode::Right);
    }
}

fn market_tab(name: &str) -> PluginsTab {
    PluginsTab::Marketplace(name.to_string())
}

/// A plugin in every state there is, with descriptions of every length: on,
/// off, on with an update, not loaded, no longer listed, available — read, to
/// be read once installed, bringing nothing — and unavailable.
fn every_state() -> PluginCatalog {
    let words = "Checks every change against the rules a team keeps. ";
    let mut plugins = Vec::new();
    let mut add = |name: &str, installed: Option<bool>, words_of_it: usize| {
        let mut plugin = plugin(&format!("{name}@team"), installed);
        plugin.description = Some(words.repeat(words_of_it).trim_end().to_string());
        plugin.author = Some("The Platform Team".to_string());
        plugins.push(plugin);
        plugins.len() - 1
    };
    add("on", Some(true), 1);
    add("off", Some(false), 9);
    let update = add("update", Some(true), 2);
    let broken = add("broken", Some(true), 1);
    let unlisted = add("unlisted", Some(true), 0);
    add("a-plugin-with-a-name-of-forty-one-columns", None, 4);
    let unread = add("of-its-own", None, 0);
    let nothing = add("nothing", None, 3);
    let npm = add("npm-thing", None, 1);
    plugins[update].installed.as_mut().unwrap().update = true;
    plugins[update].version = Some("1.1.0".to_string());
    plugins[broken].installed.as_mut().unwrap().error =
        Some("not loaded — on@other is on under the same name, `on`; turn one off".to_string());
    plugins[broken].components = None;
    plugins[unlisted].description = None;
    plugins[unlisted].unavailable = Some("its marketplace no longer lists it".to_string());
    plugins[unread].components = None;
    plugins[nothing].components = Some(ComponentSummary::default());
    plugins[npm].components = None;
    plugins[npm].unavailable = Some("npm sources are not supported".to_string());
    PluginCatalog {
        marketplaces: vec![market("team", true), market("local", false)],
        plugins,
        error: None,
    }
}

#[test]
fn the_list_describes_the_highlighted_plugin_beside_its_names() {
    let texts = page(&plugins_app());
    assert_eq!(texts[1], "  Plugins", "{texts:#?}");
    assert_eq!(texts[2], "  1 of 2 on in this directory", "{texts:#?}");
    assert_eq!(
        texts[4], "   All (4)    Installed (2)    team (3)    local (1)    + Add",
        "{texts:#?}"
    );
    assert_eq!(texts[6], EMPTY_NAME_SEARCH, "{texts:#?}");
    let rows = body(&texts);
    assert!(
        rows[0].starts_with("  → hookify     ✔ enabled "),
        "{texts:#?}"
    );
    assert!(
        rows[1].starts_with("    lint        ◯ disabled "),
        "{texts:#?}"
    );
    assert_eq!(rows[2], "    (1/2)", "{texts:#?}");
    // The rows say names and states alone: the highlighted one is described
    // beside them, once.
    assert_eq!(
        beside(&texts, "hookify"),
        [
            "hookify",
            "v1.0.0 · team",
            "",
            "What hookify@team does",
            "",
            "Adds 1 skill · 2 commands · 3 hooks",
        ],
        "{texts:#?}"
    );
    assert_eq!(
        hint(&texts),
        "  ←/→ to switch tabs · Enter to open · Space to disable · Esc to close"
    );
    assert_frame_hugs_content(
        "the list",
        &crate::ui::plugins_view::plugins_view_lines(&plugins_app(), 80, TALL),
    );
}

#[test]
fn a_narrow_terminal_describes_the_highlighted_plugin_under_the_list() {
    let texts = page_at(&plugins_app(), 52, TALL);
    assert_eq!(
        body(&texts),
        [
            "  → hookify     ✔ enabled",
            "    lint        ◯ disabled",
            "    (1/2)",
            "",
            "  hookify",
            "  v1.0.0 · team",
            "",
            "  What hookify@team does",
            "",
            "  Adds 1 skill · 2 commands · 3 hooks",
        ],
        "{texts:#?}"
    );
}

/// The display columns of `row` before `needle`.
fn cols_before(row: &str, needle: &str) -> usize {
    crate::ui::wrap::cols(&row[..row.find(needle).expect(needle)])
}

/// A catalog shaped like the official ones: two marketplaces with long
/// names, a few long plugin names among short ones, and descriptions of
/// every length.
fn official_like() -> PluginCatalog {
    let described = |key: &str, text: &str| {
        let mut plugin = plugin(key, None);
        plugin.description = Some(text.to_string());
        plugin
    };
    PluginCatalog {
        marketplaces: vec![
            market("claude-plugins-official", true),
            market("openai-curated", true),
        ],
        plugins: vec![
            described(
                "42crunch-api-security-testing@claude-plugins-official",
                CRUNCH_DESCRIPTION,
            ),
            described(
                "activecampaign@claude-plugins-official",
                "Marketing automation, CRM and email campaigns from ActiveCampaign.",
            ),
            described(
                "context7@claude-plugins-official",
                "Upstash Context7 MCP server for up-to-date documentation lookup.",
            ),
            described(
                "github@openai-curated",
                "Inspect repositories, triage pull requests and issues, debug CI.",
            ),
            described("sentry@openai-curated", "Errors."),
        ],
        error: None,
    }
}

const CRUNCH_DESCRIPTION: &str = "Automate API security directly in Claude Code with 42Crunch - \
     automatically audit OpenAPI specs, detect vulnerabilities aligned with OWASP API Security \
     risks (including BOLA/BFLA), and apply AI-powered fixes.";

/// The row of `texts` that names `needle`.
fn row_of<'a>(texts: &'a [String], needle: &str) -> &'a str {
    texts
        .iter()
        .find(|t| t.contains(needle))
        .unwrap_or_else(|| panic!("a row naming {needle}: {texts:#?}"))
}

#[test]
fn a_long_description_reads_whole_where_the_list_has_the_rows_for_it() {
    // It was cut twice, on its row and on the one line under the list, and
    // whole only on the plugin's page.
    let mut catalog = official_like();
    for i in 0..9 {
        catalog
            .plugins
            .push(plugin(&format!("filler-{i}@openai-curated"), None));
    }
    let texts = page_at(&open_with(catalog), 88, TALL);
    let card = beside(&texts, "42crunch-api-security-testing");
    let text = card.join(" ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains(CRUNCH_DESCRIPTION), "{texts:#?}");
    // Nine rows of the list beside it, headings among them, and the counter.
    assert_eq!(body(&texts).len(), 10, "{texts:#?}");
    assert!(has(&texts, "(1/14)"), "{texts:#?}");
}

#[test]
fn the_list_page_keeps_one_height_at_every_row() {
    // On the official catalogs the highlighted plugin's description, wrapped
    // whole under the list, set the page's height: ↑/↓ moved its bottom rule
    // from row 30 to 26 to 22 and back, every growth scrolling the
    // conversation above it. Nor may a short description leave its room as
    // blank rows over the hint.
    let mut few = every_state();
    few.plugins.truncate(3);
    for catalog in [every_state(), official_like(), catalog(), few] {
        let tabs = {
            let app = open_with(catalog.clone());
            app.plugins_menu.as_ref().unwrap().tabs()
        };
        for width in [44_u16, 60, 72, 79, 80, 88, 100, 120, 160] {
            for tab in &tabs {
                let mut app = open_with(catalog.clone());
                go_to(&mut app, tab);
                let rows = app.plugins_menu.as_ref().unwrap().row_count();
                let mut height = None;
                for at in 0..rows {
                    let texts = page_at(&app, width, TALL);
                    let what = format!("{tab:?} at {width} columns, row {at}: {texts:#?}");
                    assert_eq!(*height.get_or_insert(texts.len()), texts.len(), "{what}");
                    assert!(
                        texts
                            .windows(2)
                            .all(|pair| !(pair[0].is_empty() && pair[1].is_empty())),
                        "two blank rows stack: {what}"
                    );
                    assert!(
                        texts
                            .iter()
                            .all(|t| crate::ui::wrap::cols(t) <= usize::from(width)),
                        "{what}"
                    );
                    press(&mut app, KeyCode::Down);
                }
            }
        }
    }
}

#[test]
fn a_plugin_with_no_description_says_so() {
    let mut catalog = catalog();
    catalog.plugins[0].description = Some("  ".to_string());
    let texts = page(&open_with(catalog));
    assert_eq!(beside(&texts, "hookify")[3], "No description", "{texts:#?}");
}

#[test]
fn what_is_installed_stands_apart_from_what_is_not() {
    // `+ available` on every row of a marketplace said one thing thirty
    // times over.
    for tab in [PluginsTab::All, market_tab("team")] {
        let mut app = plugins_app();
        go_to(&mut app, &tab);
        let texts = page(&app);
        let rows: Vec<&str> = body(&texts)
            .iter()
            .map(|row| {
                let end = row.char_indices().nth(29).map_or(row.len(), |(at, _)| at);
                row[..end].trim_end()
            })
            .collect();
        let expected: &[&str] = if tab == PluginsTab::All {
            &[
                "  Installed",
                "  → hookify     ✔ enabled",
                "    lint        ◯ disabled",
                "  Not installed",
                "    deploy",
                "    npm-thing   – unavailable",
                "    (1/4)",
            ]
        } else {
            &[
                "  Installed",
                "  → hookify     ✔ enabled",
                "  Not installed",
                "    deploy",
                "    npm-thing   – unavailable",
                "    (1/3)",
            ]
        };
        assert_eq!(rows, expected, "{tab:?}: {texts:#?}");
    }
    // On the tab of the installed ones the heading would say its name again.
    let texts = page(&plugins_app());
    assert!(!has(&texts, "  Installed  "), "{texts:#?}");
    assert!(!has(&texts, "Not installed"), "{texts:#?}");
}

#[test]
fn nothing_moves_the_columns() {
    // Sized for every plugin and every state there is: no tab, search or
    // toggle moves the statuses or what is beside them.
    let seats = |app: &App| {
        let texts = page(app);
        let row = row_of(&texts, "→ on ");
        let mark = if row.contains('✔') { "✔" } else { "◯" };
        let facts = row_of(&texts, "v1.0.0 · team");
        (cols_before(row, mark), cols_before(facts, "v1.0.0"))
    };
    let mut app = open_with(every_state());
    let installed = seats(&app);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(seats(&app), installed, "a toggle");
    press(&mut app, KeyCode::Char('o'));
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(seats(&app), installed, "a search");
    for tab in [PluginsTab::All, market_tab("team")] {
        go_to(&mut app, &tab);
        assert_eq!(seats(&app), installed, "{tab:?}");
    }
}

#[test]
fn a_name_has_the_whole_row_where_no_status_follows_it() {
    // Most of a catalog is not installed, and says so once, in its heading:
    // the seat of the status is the name's.
    let texts = page_at(&open_with(official_like()), 80, TALL);
    assert!(
        row_of(&texts, "→ 42crunch").contains("→ 42crunch-api-security-testing  "),
        "{texts:#?}"
    );
    // Installed, it gives its status the seat, and is whole beside the list.
    let mut catalog = official_like();
    catalog.plugins[0].installed = plugin("x@y", Some(true)).installed;
    let app = open_with(catalog);
    let texts = page_at(&app, 80, TALL);
    assert!(
        row_of(&texts, "→ 42crunch").contains("→ 42crunch-api-security-t…   ✔ enabled"),
        "{texts:#?}"
    );
    assert_eq!(
        beside(&texts, "42crunch-api-security-testing")[0],
        "42crunch-api-security-testing"
    );
    // A wide terminal has the room for more of it.
    let texts = page_at(&app, 120, TALL);
    assert!(
        row_of(&texts, "→ 42crunch").contains("→ 42crunch-api-security-testing   ✔ enabled"),
        "{texts:#?}"
    );
}

#[test]
fn a_narrow_row_keeps_its_mark_and_its_name() {
    let mut app = plugins_app();
    go_to(&mut app, &PluginsTab::All);
    for width in [16_u16, 20, 24] {
        let texts = page_at(&app, width, 8);
        assert!(
            row_of(&texts, "→ hook").contains('✔'),
            "{width}: {texts:#?}"
        );
        assert!(row_of(&texts, "lint").contains('◯'), "{width}: {texts:#?}");
        assert!(has(&texts, "    deploy"), "{width}: {texts:#?}");
    }
}

#[test]
fn the_facts_give_way_whole_beside_a_narrow_list() {
    let mut catalog = every_state();
    catalog.plugins.truncate(1);
    catalog.plugins[0].id = PluginId::parse("on@claude-plugins-official").unwrap();
    let app = open_with(catalog);
    let facts = |width| beside(&page_at(&app, width, TALL), "on")[1].clone();
    assert_eq!(
        facts(120),
        "v1.0.0 · claude-plugins-official · by The Platform Team"
    );
    assert_eq!(facts(66), "v1.0.0 · claude-plugins-official");
}

#[test]
fn the_current_tab_is_a_lit_chip() {
    let app = plugins_app();
    let lines = crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL);
    let strip = lines
        .iter()
        .find(|line| plain(line).contains("+ Add"))
        .expect("the strip");
    let lit: Vec<&str> = strip
        .spans
        .iter()
        .filter(|span| span.style.bg == Some(ask_chip_current_bg()))
        .map(|span| span.content.as_ref())
        .collect();
    assert_eq!(lit, [" Installed (2) "]);
}

#[test]
fn the_tabs_drop_their_counts_before_one_is_hidden() {
    // With both official marketplaces added, 80 columns hid two of the five
    // tabs behind a `›` for the sake of the counts.
    let app = open_with(official_like());
    assert_eq!(
        page_at(&app, 100, TALL)[4],
        "   All (5)    Installed (0)    claude-plugins-official (3)    openai-curated (2)    + Add"
    );
    assert_eq!(
        page_at(&app, 80, TALL)[4],
        "   All    Installed    claude-plugins-official    openai-curated    + Add"
    );
}

#[test]
fn the_tabs_stay_on_one_row_from_tab_to_tab() {
    // A marketplace's own lines stood over the strip, so ←/→ moved the tabs
    // from under the eye.
    let mut catalog = catalog();
    catalog.marketplaces[0].notes = vec!["entry 4 skipped: no name".to_string()];
    let mut app = open_with(catalog);
    for width in [52_u16, 80, 120] {
        for _ in 0..app.plugins_menu.as_ref().unwrap().tabs().len() {
            let texts = page_at(&app, width, TALL);
            assert!(
                texts[4].starts_with("   All") || texts[4].starts_with("  ‹"),
                "{width} columns: {texts:#?}"
            );
            press(&mut app, KeyCode::Right);
        }
    }
}

#[test]
fn a_marketplace_tab_says_how_it_stands_and_where_it_comes_from() {
    let mut catalog = catalog();
    catalog.marketplaces[0].source = "https://github.com/acme/team-plugins.git#stable".to_string();
    let mut app = open_with(catalog);
    go_to(&mut app, &market_tab("team"));
    // No clock yet, no age. A GitHub repository reads as what adds it.
    assert_eq!(
        page(&app)[2],
        "  1 of 3 installed · acme/team-plugins@stable · 1a2b3c4"
    );
    app.set_plugins_clock(std::time::Duration::ZERO, 1_000 + 7_200);
    assert_eq!(
        page(&app)[2],
        "  1 of 3 installed · updated 2h ago · acme/team-plugins@stable · 1a2b3c4"
    );
    // On a narrow terminal the commit goes, then the age, then the address,
    // each whole.
    for (width, line) in [
        (
            64,
            "  1 of 3 installed · updated 2h ago · acme/team-plugins@stable",
        ),
        (52, "  1 of 3 installed · acme/team-plugins@stable"),
        (30, "  1 of 3 installed"),
    ] {
        assert_eq!(page_at(&app, width, TALL)[2], line, "{width} columns");
    }
    // Another host's address drops its scheme; a directory is its path.
    let mut app = plugins_app();
    go_to(&mut app, &market_tab("team"));
    assert_eq!(
        page(&app)[2],
        "  1 of 3 installed · example.com/team · 1a2b3c4"
    );
    go_to(&mut app, &market_tab("local"));
    assert_eq!(page(&app)[2], "  1 of 1 installed · /srv/local");
}

#[test]
fn every_tab_counts_what_it_lists() {
    let mut app = open_with(every_state());
    assert_eq!(
        page(&app)[2],
        "  4 of 5 on in this directory · 1 update available"
    );
    go_to(&mut app, &PluginsTab::All);
    assert_eq!(page(&app)[2], "  5 of 9 installed · 2 marketplaces");
    // A marketplace listing nothing, and nothing to list at all.
    go_to(&mut app, &market_tab("local"));
    assert_eq!(page(&app)[2], "  No plugins · /srv/local");
    let mut app = open_with(PluginCatalog::default());
    for tab in [PluginsTab::All, PluginsTab::Installed] {
        go_to(&mut app, &tab);
        assert_eq!(
            page(&app)[2],
            "  Plugins add skills, agents, hooks and MCP servers"
        );
    }
}

#[test]
fn a_found_marketplaces_tab_says_where_it_was_found_and_offers_no_remove() {
    // Found, not added (docs/config/agents-dir.md): its header says where it was
    // found, and the hint offers no Ctrl+R — there is nothing to remove.
    let mut catalog = catalog();
    let local = &mut catalog.marketplaces[1];
    local.found = Some(crate::plugins::FoundIn::Project);
    local.revision = None;
    local.updated_at = None;
    let mut app = open_with(catalog);
    go_to(&mut app, &market_tab("local"));
    let texts = page(&app);
    assert_eq!(
        texts[2], "  Found in this project, not added · 1 plugin · /srv/local",
        "{texts:#?}"
    );
    assert!(!has(&texts, "Ctrl+R"), "{texts:#?}");
    assert!(!has(&texts, "Ctrl+U"), "{texts:#?}");
}

#[test]
fn a_marketplace_says_why_it_could_not_be_read_or_what_it_skipped() {
    let mut catalog = catalog();
    catalog.marketplaces[1].error = Some("no marketplace.json".to_string());
    catalog
        .plugins
        .retain(|plugin| plugin.id.marketplace == "team");
    catalog.marketplaces[0].notes = vec![
        "entry 4 skipped: `evil`: `ref` `--x` is not a branch or tag name".to_string(),
        "entry 5 skipped: `bad name`: invalid plugin name".to_string(),
    ];
    let mut app = open_with(catalog);
    go_to(&mut app, &market_tab("team"));
    let lines = crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL);
    // Under the tabs, so they stay where they were.
    assert_eq!(
        plain(&lines[6]).trim_end(),
        "  2 entries skipped — `evil`: `ref` `--x` is not a branch or tag name"
    );
    assert_eq!(span_fg(&lines[6], "2 entries"), Some(ask_warning_color()));
    go_to(&mut app, &market_tab("local"));
    let lines = crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL);
    let texts = page(&app);
    assert_eq!(texts[2], "  /srv/local", "no count of what was not read");
    assert_eq!(
        texts[6], "  Couldn't list its plugins: no marketplace.json",
        "{texts:#?}"
    );
    assert_eq!(span_fg(&lines[6], "Couldn't list"), Some(error_color()));
    assert_eq!(body(&texts), ["  No plugins listed"], "{texts:#?}");
}

#[test]
fn toggling_a_plugin_never_moves_the_page() {
    // The flicker: a job line and a gap that came for one frame, then a toast
    // row over the page that pushed it down a row, then took it back up. A
    // slow job is said in the hint's own row now, and what went right not at
    // all — the row shows it.
    let mut app = plugins_app();
    let before = page(&app);
    let hint_row = before
        .iter()
        .position(|t| t.contains("←/→ to switch tabs"))
        .expect("the hint");
    press(&mut app, KeyCode::Char(' '));
    app.set_plugins_clock(std::time::Duration::ZERO, 0);
    let running = page(&app);
    assert_eq!(running.len(), before.len(), "{running:#?}");
    assert!(
        !has(&running, "Disabling"),
        "a quick job says nothing: {running:#?}"
    );
    app.set_plugins_clock(PLUGINS_JOB_DELAY, 0);
    let slow = page(&app);
    assert_eq!(slow.len(), before.len(), "{slow:#?}");
    assert!(
        slow[hint_row].contains("Disabling hookify… (0s · esc to cancel)"),
        "{slow:#?}"
    );
    let round = app.plugins_job_round().unwrap();
    app.finish_plugin_job(
        round,
        Some(catalog()),
        &Ok(PluginDone {
            message: "Disabled hookify in this directory".to_string(),
            marketplace: None,
        }),
    );
    let done = page(&app);
    assert_eq!(done.len(), before.len(), "{done:#?}");
    assert!(done[hint_row].contains("←/→ to switch tabs"), "{done:#?}");
    assert!(!has(&done, "Disabled hookify"), "{done:#?}");
    // On a plugin's own page, the same.
    let mut app = plugins_app();
    press(&mut app, KeyCode::Enter);
    let before = page(&app);
    press(&mut app, KeyCode::Enter);
    app.set_plugins_clock(PLUGINS_JOB_DELAY, 0);
    assert_eq!(page(&app).len(), before.len());
    let round = app.plugins_job_round().unwrap();
    app.finish_plugin_job(
        round,
        Some(catalog()),
        &Ok(PluginDone {
            message: "Disabled hookify in this directory".to_string(),
            marketplace: None,
        }),
    );
    let done = page(&app);
    assert_eq!(done.len(), before.len());
    assert!(!has(&done, "Disabled hookify"), "{done:#?}");
    assert!(has(&done, "Esc to go back"), "{done:#?}");
}

#[test]
fn a_failure_is_said_in_red_on_the_page() {
    let mut app = plugins_app();
    press(&mut app, KeyCode::Char(' '));
    let round = app.plugins_job_round().unwrap();
    app.finish_plugin_job(
        round,
        Some(catalog()),
        &Err("could not save plugins.json".to_string()),
    );
    let lines = crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL);
    let error = lines
        .iter()
        .find(|line| plain(line).contains("could not save plugins.json"))
        .expect("the failure");
    assert_eq!(span_fg(error, "could not save"), Some(error_color()));
    assert_frame_hugs_content("a failure", &lines);
}

#[test]
fn an_update_is_the_rows_status_and_named_beside_it() {
    let mut app = open_with(every_state());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    let lines = crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL);
    let texts = page(&app);
    let row = lines
        .iter()
        .find(|line| plain(line).contains("→ update"))
        .expect("the row");
    assert!(plain(row).contains("▲ update"), "{texts:#?}");
    assert_eq!(span_fg(row, "▲"), Some(ask_warning_color()));
    let card = beside(&texts, "update");
    assert_eq!(card[0], "update", "{texts:#?}");
    assert!(card[1].starts_with("v1.0.0 · team"), "{texts:#?}");
    assert_eq!(card[3], "▲ v1.1.0 is available", "{texts:#?}");
    // Off, it is off: the newer copy is what is said beside it.
    press(&mut app, KeyCode::Char(' '));
    let texts = page(&app);
    assert!(
        row_of(&texts, "→ update").contains("◯ disabled"),
        "{texts:#?}"
    );
    assert!(has(&texts, "▲ v1.1.0 is available"), "{texts:#?}");
}

#[test]
fn a_plugin_that_was_not_loaded_says_why_beside_the_list() {
    // Its page was the only place that said it.
    let mut app = open_with(every_state());
    for _ in 0..3 {
        press(&mut app, KeyCode::Down);
    }
    let lines = crate::ui::plugins_view::plugins_view_lines(&app, 88, TALL);
    let texts = page_at(&app, 88, TALL);
    assert!(
        row_of(&texts, "→ broken").contains("✘ not loaded"),
        "{texts:#?}"
    );
    let text = beside(&texts, "broken").join(" ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        text.contains("Not loaded — on@other is on under the same name, `on`; turn one off"),
        "{texts:#?}"
    );
    let why = lines
        .iter()
        .find(|line| plain(line).contains("Not loaded — on@other"))
        .expect("why");
    assert_eq!(span_fg(why, "Not loaded — on@other"), Some(error_color()));
}

#[test]
fn a_long_reason_takes_the_descriptions_rows_and_not_the_gap() {
    // The words start on one row whichever plugin is highlighted; what a
    // plugin does is still on its page.
    let mut catalog = every_state();
    let broken = catalog.plugins.iter_mut().find(|p| p.id.name == "broken");
    broken.unwrap().installed.as_mut().unwrap().error = Some(
        "/home/me/.config/alter-zero/plugins/installed/team/broken: No such file or directory \
         (os error 2)"
            .to_string(),
    );
    let mut app = open_with(catalog);
    for _ in 0..3 {
        press(&mut app, KeyCode::Down);
    }
    let card = beside(&page_at(&app, 88, TALL), "broken");
    assert_eq!(card[2], "", "{card:#?}");
    assert!(card[3].starts_with("/home/me/"), "{card:#?}");
    assert!(card.last().unwrap().ends_with("(os error 2)"), "{card:#?}");
}

#[test]
fn a_newer_copy_with_no_version_is_a_sentence_of_its_own_beside_the_list() {
    let mut catalog = every_state();
    let update = catalog.plugins.iter_mut().find(|p| p.id.name == "update");
    update.unwrap().version = None;
    let mut app = open_with(catalog);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    let card = beside(&page(&app), "update");
    assert_eq!(card[3], "▲ A newer copy is available", "{card:#?}");
    // On its page it follows a label.
    press(&mut app, KeyCode::Enter);
    let texts = page(&app);
    let row = row_of(&texts, "Update:");
    assert!(row.ends_with("▲ a newer copy is available"), "{texts:#?}");
}

#[test]
fn what_a_plugin_adds_is_cut_after_a_whole_clause() {
    // Never `· 3 h…`, or a `2…` that reads as a number.
    let app = open_with(every_state());
    let card = beside(&page_at(&app, 80, TALL), "on");
    assert_eq!(card.last().unwrap(), "Adds 1 skill · 2 commands…");
    let card = beside(&page_at(&app, 100, TALL), "on");
    assert_eq!(card.last().unwrap(), "Adds 1 skill · 2 commands · 3 hooks");
}

#[test]
fn what_is_not_known_yet_or_cannot_be_had_is_said_beside_the_list() {
    let mut app = open_with(every_state());
    go_to(&mut app, &PluginsTab::All);
    let mut said = |name: &str| {
        press(&mut app, KeyCode::Home);
        while !has(&page(&app), &format!("→ {name}")) {
            press(&mut app, KeyCode::Down);
        }
        let card = beside(&page_at(&app, 100, TALL), name);
        card.into_iter().filter(|row| !row.is_empty()).collect()
    };
    let last = |rows: Vec<String>| rows.last().unwrap().clone();
    assert_eq!(last(said("of-its-own")), "Contents read once installed");
    assert_eq!(last(said("nothing")), "Adds nothing this app loads");
    let npm: Vec<String> = said("npm-thing");
    assert_eq!(npm[2], "Npm sources are not supported", "{npm:#?}");
    let unlisted: Vec<String> = said("unlisted");
    assert_eq!(
        unlisted[2], "Its marketplace no longer lists it",
        "{unlisted:#?}"
    );
}

#[test]
fn the_check_is_green_and_only_the_check() {
    let lines = crate::ui::plugins_view::plugins_view_lines(&plugins_app(), 80, TALL);
    let row = lines
        .iter()
        .find(|line| plain(line).contains("→ hookify"))
        .expect("the row");
    let check = row
        .spans
        .iter()
        .find(|span| span.content == "✔")
        .expect("the check");
    assert_eq!(check.style.fg, Some(model_active_color()));
    let word = row
        .spans
        .iter()
        .find(|span| span.content == "enabled")
        .expect("the word");
    assert_ne!(word.style.fg, Some(model_active_color()));
}

#[test]
fn two_plugins_of_one_name_name_their_marketplaces() {
    let mut catalog = catalog();
    catalog.plugins.push(plugin("lint@team", None));
    let mut app = open_with(catalog);
    go_to(&mut app, &PluginsTab::All);
    let texts = page(&app);
    assert!(has(&texts, "lint@local "), "{texts:#?}");
    assert!(has(&texts, "    lint@team"), "{texts:#?}");
    // A name only one row has stays short.
    assert!(texts.iter().any(|t| t.contains("  deploy")), "{texts:#?}");
    // Each on its own marketplace's tab is the only one of its name.
    go_to(&mut app, &market_tab("local"));
    assert!(has(&page(&app), "→ lint  "), "{:#?}", page(&app));
}

#[test]
fn the_first_frame_already_has_the_rows_and_the_counts() {
    // The catalog is read as the page opens, so its first frame is the page
    // at its own height: no placeholder for the rows to push away.
    let mut app = plugins_app();
    app.set_plugins_clock(std::time::Duration::ZERO, 0);
    let texts = page(&app);
    assert!(!has(&texts, "Reading"), "{texts:#?}");
    assert!(has(&texts, "→ hookify"), "{texts:#?}");
    assert!(has(&texts, "Installed (2)"), "{texts:#?}");
}

#[test]
fn an_empty_tab_names_where_to_go() {
    let mut app = open_with(PluginCatalog {
        marketplaces: vec![market("team", true)],
        plugins: vec![plugin("deploy@team", None)],
        error: None,
    });
    go_to(&mut app, &PluginsTab::Installed);
    let texts = page(&app);
    let first = body(&texts)[0].clone();
    assert!(
        first.starts_with("  No plugins installed yet — find one under All"),
        "{texts:#?}"
    );
    assert_eq!(hint(&texts), "  ←/→ to switch tabs · Esc to close");
    // With no marketplace there is nothing under All to find.
    let mut app = open_with(PluginCatalog::default());
    for tab in [PluginsTab::All, PluginsTab::Installed] {
        go_to(&mut app, &tab);
        let texts = page(&app);
        assert_eq!(
            body(&texts),
            ["  No plugins listed yet — add a marketplace under + Add"],
            "{tab:?}: {texts:#?}"
        );
    }
}

#[test]
fn the_header_says_when_plugins_are_off_or_the_registry_is_broken() {
    let mut app = App::new();
    let broken = PluginCatalog {
        error: Some("plugins.json will not parse (EOF) — fix or remove it".to_string()),
        ..PluginCatalog::default()
    };
    app.open_plugins_menu(false, broken);
    let lines = crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL);
    for needle in [
        "Plugins are off for this session",
        "plugins.json will not parse",
    ] {
        let line = lines
            .iter()
            .find(|line| plain(line).contains(needle))
            .expect(needle);
        assert_eq!(span_fg(line, needle), Some(error_color()), "{needle}");
    }
}

#[test]
fn a_short_terminal_sheds_rows_down_to_the_search_line() {
    let app = plugins_app();
    for width in [52_u16, 80, 120] {
        assert_sheds_to_its_search_line(
            |height| page_at(&app, width, height),
            crate::ui::theme::PLUGINS_SEARCH_PLACEHOLDER,
            "→ hookify",
            "Esc to close",
        );
        for height in 1..=12 {
            assert_caret_on_search_line(&app, &page_at(&app, width, height), width, "");
        }
    }
    // The tabs outlast the title: a page with room for the compact list and
    // the strip, but not the whole header, keeps the strip.
    let compact: Vec<usize> = (1..=30)
        .filter(|h| {
            let texts = page_at(&app, 80, *h);
            has(&texts, "+ Add") && !has(&texts, "on in this directory")
        })
        .map(usize::from)
        .collect();
    assert!(!compact.is_empty(), "a rung keeps only the tab strip");

    let mut app = plugins_app();
    for c in "zzz".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_sheds_to_its_search_line(
        |height| page_at(&app, 80, height),
        "zzz",
        "No matching plugins",
        "Esc to clear",
    );
}

#[test]
fn a_short_terminal_keeps_its_height_at_every_row_too() {
    let mut app = open_with(every_state());
    go_to(&mut app, &PluginsTab::All);
    for width in [60_u16, 88] {
        for height in 10..=30_u16 {
            press(&mut app, KeyCode::Home);
            let first = page_at(&app, width, height).len();
            for _ in 0..9 {
                let texts = page_at(&app, width, height);
                assert_eq!(texts.len(), first, "{width}x{height}: {texts:#?}");
                assert!(texts.len() <= usize::from(height), "{width}x{height}");
                press(&mut app, KeyCode::Down);
            }
        }
    }
}

#[test]
fn the_hint_says_what_the_keys_do_now() {
    let mut app = plugins_app();
    let hint_at = |app: &App, width| hint(&page_at(app, width, TALL)).to_string();
    assert_eq!(
        hint_at(&app, 120),
        "  ↑/↓ to navigate · ←/→ to switch tabs · Enter to open · Space to disable · Esc to close"
    );
    press(&mut app, KeyCode::Down);
    assert!(
        hint_at(&app, 80).contains(" · Space to enable · "),
        "lint is off: {}",
        hint_at(&app, 80)
    );
    // A search leaves one row, and Esc empties the field first.
    for c in "hook".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(
        hint_at(&app, 120),
        "  ←/→ to switch tabs · Enter to open · Space to disable · Esc to clear"
    );
    press(&mut app, KeyCode::Char('z'));
    assert_eq!(hint_at(&app, 120), "  ←/→ to switch tabs · Esc to clear");
    // A marketplace's own keys, Ctrl+U for a git one alone; the way there
    // gives way to them. Ctrl+U reads its list again and touches no plugin,
    // so it never says what `▲ update` says of one.
    let mut app = plugins_app();
    go_to(&mut app, &market_tab("team"));
    assert_eq!(
        hint_at(&app, 88),
        "  Enter to open · Space to disable · Ctrl+U to refresh · Ctrl+R to remove · Esc to close"
    );
    press(&mut app, KeyCode::Down);
    assert_eq!(
        hint_at(&app, 80),
        "  Enter to open · Ctrl+U to refresh · Ctrl+R to remove · Esc to close",
        "deploy is not installed: Space does nothing"
    );
    go_to(&mut app, &market_tab("local"));
    let texts = page_at(&app, 88, TALL);
    assert!(!has(&texts, "Ctrl+U"), "a directory: {texts:#?}");
    assert!(has(&texts, "Ctrl+R to remove"), "{texts:#?}");
}

#[test]
fn the_hint_keeps_its_clauses_whole_on_a_narrow_terminal() {
    for tab in [PluginsTab::Installed, market_tab("team"), PluginsTab::Add] {
        let mut app = plugins_app();
        go_to(&mut app, &tab);
        for width in [20_u16, 40, 52, 64, 80, 120] {
            let texts = page_at(&app, width, TALL);
            let hint = hint(&texts);
            assert!(!hint.ends_with('…'), "{width} columns: {hint:?}");
            assert!(hint.contains("Esc to close"), "{width} columns: {hint:?}");
            assert!(
                crate::ui::wrap::cols(hint) <= usize::from(width),
                "{width}: {hint:?}"
            );
        }
    }
}

#[test]
fn a_detail_pages_hint_keeps_the_way_back_on_a_narrow_terminal() {
    // At 40 columns a plugin's page cut its hint to `… · Enter to select ·
    // E…`: the one key that leaves the page was the one it lost.
    let mut app = plugins_app();
    open_plugin_page(&mut app);
    let mut confirm = plugins_app();
    open_plugin_page(&mut confirm);
    press(&mut confirm, KeyCode::Char('3'));
    assert!(matches!(
        confirm.plugins_menu.as_ref().unwrap().page,
        crate::app::PluginsPage::Confirm(_)
    ));
    for (what, app) in [("a plugin's page", &app), ("the confirmation", &confirm)] {
        for width in [24_u16, 30, 40, 52, 80] {
            let texts = page_at(app, width, TALL);
            let hint = texts
                .iter()
                .rev()
                .nth(1)
                .expect("the hint, over the closing rule");
            assert!(!hint.ends_with('…'), "{what} at {width}: {hint:?}");
            assert!(
                hint.contains("Esc to go back"),
                "{what} at {width}: {hint:?}"
            );
            assert!(
                crate::ui::wrap::cols(hint) <= usize::from(width),
                "{what} at {width}: {hint:?}"
            );
        }
    }
}

#[test]
fn the_caret_follows_the_search() {
    let mut app = plugins_app();
    for c in "hoo".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let texts = page(&app);
    assert_caret_on_search_line(&app, &texts, 80, "hoo");
    assert!(cursor_visible(&app));
}

#[test]
fn the_tab_strip_scrolls_to_keep_the_current_tab_in_view() {
    let mut catalog = catalog();
    for i in 0..8 {
        catalog
            .marketplaces
            .push(market(&format!("market-{i}"), true));
    }
    let mut app = open_with(catalog);
    let strip = |app: &App| page_at(app, 60, TALL)[4].clone();
    let first = strip(&app);
    assert!(first.contains(" Installed "), "{first}");
    assert!(!first.contains('('), "the names before the counts: {first}");
    assert!(first.ends_with('›'), "more to the right: {first}");
    assert!(crate::ui::wrap::cols(&first) <= 60, "{first}");
    for _ in 0..9 {
        press(&mut app, KeyCode::Right);
    }
    let last = strip(&app);
    assert!(last.contains(" market-7 "), "{last}");
    assert!(
        last.trim_start().starts_with('‹'),
        "more to the left: {last}"
    );
}

fn open_plugin_page(app: &mut App) {
    press(app, KeyCode::Enter);
    assert!(matches!(
        app.plugins_menu.as_ref().unwrap().page,
        crate::app::PluginsPage::Plugin(_)
    ));
}

#[test]
fn a_plugins_page_shows_its_facts_over_its_actions() {
    let mut app = plugins_app();
    open_plugin_page(&mut app);
    let texts = page(&app);
    assert_eq!(texts[1], "  hookify", "{texts:#?}");
    // Its state leads the line under its name: on a long description a
    // `Status:` row sat five rows further down.
    assert_eq!(
        texts[2], "  ✔ enabled in this directory · hookify@team · v1.0.0",
        "{texts:#?}"
    );
    assert!(!has(&texts, "Status:"), "{texts:#?}");
    assert!(has(&texts, "What hookify@team does"), "{texts:#?}");
    assert!(has(&texts, "Claude Code plugin"), "{texts:#?}");
    let skills = texts
        .iter()
        .find(|t| t.contains("Skills:"))
        .expect("skills");
    assert!(skills.contains("writing-rules"), "{skills}");
    assert!(has(&texts, "hookify, list"), "{texts:#?}");
    assert!(has(&texts, "PreToolUse, Stop (2)"), "{texts:#?}");
    assert!(has(&texts, "LSP servers"), "{texts:#?}");
    assert!(has(&texts, "❯ 1. Disable in this directory"), "{texts:#?}");
    assert!(has(&texts, "2. Update"), "{texts:#?}");
    assert!(has(&texts, "3. Uninstall"), "{texts:#?}");
    assert!(has(&texts, "4. Back to plugins"), "{texts:#?}");
    assert!(!cursor_visible(&app), "a page of actions hides the cursor");
    assert_frame_hugs_content(
        "a plugin's page",
        &crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL),
    );
}

#[test]
fn the_highlighted_action_is_bold_like_every_numbered_answer() {
    let mut app = plugins_app();
    open_plugin_page(&mut app);
    let mut question = plugins_app();
    open_plugin_page(&mut question);
    press(&mut question, KeyCode::Char('3'));
    for (app, chosen, other) in [
        (&app, "Disable in this directory", "Uninstall"),
        (&question, "Uninstall", "Cancel"),
    ] {
        let lines = crate::ui::plugins_view::plugins_view_lines(app, 80, TALL);
        let label = |label: &str| {
            lines
                .iter()
                .flat_map(|line| line.spans.iter())
                .find(|span| span.content == label)
                .unwrap_or_else(|| panic!("{label}: {lines:#?}"))
                .style
        };
        let lit = label(chosen);
        assert_eq!(lit.fg, Some(model_selected_color()), "{chosen}");
        assert!(lit.add_modifier.contains(Modifier::BOLD), "{chosen}");
        assert!(
            !label(other).add_modifier.contains(Modifier::BOLD),
            "{other}"
        );
    }
}

#[test]
fn a_plugin_loaded_in_place_says_where_from_and_offers_no_update() {
    let mut catalog = catalog();
    let state = catalog.plugins[0].installed.as_mut().unwrap();
    state.in_place = true;
    catalog.plugins[0].source = "/srv/team/plugins/hookify".to_string();
    let mut app = open_with(catalog);
    open_plugin_page(&mut app);
    let texts = page(&app);
    let loads = texts
        .iter()
        .find(|t| t.contains("Loads from:"))
        .expect("where it loads from");
    assert!(loads.contains("/srv/team/plugins/hookify"), "{loads}");
    assert!(!has(&texts, "Update"), "{texts:#?}");
    assert!(has(&texts, "2. Uninstall"), "{texts:#?}");
}

#[test]
fn a_plugin_that_was_not_loaded_says_why() {
    let mut catalog = catalog();
    catalog.plugins[0].installed.as_mut().unwrap().error = Some(
        "not loaded — hookify@other is on under the same name, `hookify`; turn one off".to_string(),
    );
    let mut app = open_with(catalog);
    let texts = page(&app);
    let row = texts.iter().find(|t| t.contains("→ hookify")).expect("row");
    assert!(row.contains("✘ not loaded"), "{row}");
    open_plugin_page(&mut app);
    let texts = page(&app);
    assert!(
        texts[2].starts_with("  ✘ installed, but not loaded · "),
        "{texts:#?}"
    );
    assert!(
        has(&texts, "hookify@other is on under the same name"),
        "{texts:#?}"
    );
    let lines = crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL);
    let why = lines
        .iter()
        .find(|line| plain(line).contains("turn one off"))
        .expect("why");
    assert_eq!(span_fg(why, "turn one off"), Some(error_color()));
}

#[test]
fn only_a_plugin_an_install_would_read_says_so() {
    // An installed copy that would not read, and one nothing can install,
    // both said `Contents: read once it is installed`.
    for at in [0, 3] {
        let mut catalog = catalog();
        catalog.plugins[at].components = None;
        if let Some(state) = catalog.plugins[at].installed.as_mut() {
            state.error = Some("its files are gone".to_string());
        }
        let mut app = open_with(catalog);
        go_to(&mut app, &PluginsTab::All);
        for _ in 0..at {
            press(&mut app, KeyCode::Down);
        }
        open_plugin_page(&mut app);
        let texts = page(&app);
        assert!(!has(&texts, "Contents:"), "row {at}: {texts:#?}");
    }
}

#[test]
fn a_plugin_that_brings_hooks_says_they_wait_for_review() {
    let mut app = plugins_app();
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Down);
    open_plugin_page(&mut app);
    let texts = page(&app);
    assert!(has(&texts, "+ not installed"), "{texts:#?}");
    assert!(has(&texts, "❯ 1. Install"), "{texts:#?}");
    assert!(
        has(&texts, "Plugins can run code on your computer"),
        "{texts:#?}"
    );
    let note: String = texts.join(" ");
    let note: String = note.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(note.contains(PLUGINS_TRUST_NOTE), "{texts:#?}");
}

#[test]
fn a_plugin_whose_contents_are_not_read_yet_warns_all_the_same() {
    // A plugin in a repository of its own is read once it is installed: its
    // page said `read once it is installed` and nothing about what it may
    // run — the one case the user knows least about.
    let mut catalog = catalog();
    catalog.plugins[2].components = None;
    let mut app = open_with(catalog);
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Down);
    open_plugin_page(&mut app);
    let texts = page(&app);
    assert!(has(&texts, "read once it is installed"), "{texts:#?}");
    assert!(
        has(&texts, "Plugins can run code on your computer"),
        "{texts:#?}"
    );
    // One that brings only instructions runs nothing of its own.
    let mut catalog = catalog_with_skills_only_deploy();
    catalog.plugins[2].installed = None;
    let mut app = open_with(catalog);
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Down);
    open_plugin_page(&mut app);
    let texts = page(&app);
    assert!(
        !has(&texts, "Plugins can run code on your computer"),
        "{texts:#?}"
    );
}

/// [`catalog`] with `deploy` bringing one skill and nothing that runs.
fn catalog_with_skills_only_deploy() -> PluginCatalog {
    let mut catalog = catalog();
    catalog.plugins[2].components = Some(ComponentSummary {
        skills: vec!["deploy:ship".to_string()],
        ..ComponentSummary::default()
    });
    catalog
}

#[test]
fn a_plugins_line_under_its_name_breaks_between_its_clauses() {
    // At 60 columns `… · by` ended one row and `42Crunch` opened the next.
    let mut catalog = official_like();
    catalog.plugins[0].author = Some("42Crunch".to_string());
    let mut app = open_with(catalog);
    open_plugin_page(&mut app);
    for width in [40_u16, 60, 80, 120] {
        let texts = page_at(&app, width, TALL);
        assert!(has(&texts, "by 42Crunch"), "{width}: {texts:#?}");
        for row in &texts {
            assert!(
                !row.ends_with(" by") && !row.ends_with('·') && !row.starts_with("  · "),
                "{width} columns: {row:?} in {texts:#?}"
            );
        }
    }
}

#[test]
fn a_plugins_facts_line_up_on_a_column_sized_to_their_labels() {
    // The `/mcp` page's label column, sized for its `Config location:`,
    // left every value of a plugin's page four columns further right than
    // its own labels needed — a wrapped homepage one row longer.
    let mut app = plugins_app();
    open_plugin_page(&mut app);
    let texts = page(&app);
    // The widest label here is `Not used here:`.
    let column = 2 + crate::ui::wrap::cols("Not used here:") + 2;
    assert_eq!(
        cols_before(row_of(&texts, "Format:"), "Claude Code plugin"),
        column,
        "{texts:#?}"
    );
    assert_eq!(
        cols_before(row_of(&texts, "Source:"), "./plugins/x"),
        column,
        "{texts:#?}"
    );
}

#[test]
fn a_source_with_a_repository_links_its_address() {
    let mut catalog = official_like();
    catalog.plugins[0].source =
        "https://github.com/42Crunch-AI/claude-plugins.git · plugins/api-security-testing @ v1.5.5"
            .to_string();
    let mut app = open_with(catalog);
    open_plugin_page(&mut app);
    let lines = crate::ui::plugins_view::plugins_view_lines(&app, 60, TALL);
    let targets: Vec<String> = lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .filter_map(|span| crate::links::style_link(&span.style))
        .map(|target| target.to_string())
        .collect();
    assert!(
        targets
            .iter()
            .any(|target| target == "https://github.com/42Crunch-AI/claude-plugins.git"),
        "the repository is a link, every wrapped piece of it: {targets:#?}"
    );
}

#[test]
fn a_plugin_that_cannot_be_installed_says_why() {
    let mut app = plugins_app();
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::End);
    open_plugin_page(&mut app);
    let texts = page(&app);
    assert!(has(&texts, "– cannot be installed"), "{texts:#?}");
    assert!(has(&texts, "Npm sources are not supported"), "{texts:#?}");
    assert!(has(&texts, "❯ 1. Back to plugins"), "{texts:#?}");
}

#[test]
fn the_hidden_cursor_seats_on_the_highlighted_action() {
    let mut app = plugins_app();
    open_plugin_page(&mut app);
    press(&mut app, KeyCode::Down);
    let width = 80;
    let height = crate::ui::plugins_menu_height(&app, width, TALL).expect("open");
    let area = Rect::new(0, 0, width, height);
    let texts = page(&app);
    let row = texts
        .iter()
        .position(|t| t.contains("❯ 2. Update"))
        .expect("the action");
    assert_eq!(
        cursor_position(area, &app),
        (2, u16::try_from(row).unwrap())
    );
}

#[test]
fn removing_a_marketplace_names_what_it_uninstalls() {
    let mut app = plugins_app();
    press(&mut app, KeyCode::Right);
    app.on_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
    let texts = page(&app);
    assert!(has(&texts, "Remove the team marketplace?"), "{texts:#?}");
    assert!(
        has(
            &texts,
            "It uninstalls the plugins installed from it: hookify."
        ),
        "{texts:#?}"
    );
    // The answer the user just chose is the one Enter gives.
    assert!(has(&texts, "❯ 1. Remove"), "{texts:#?}");
    assert!(has(&texts, "  2. Cancel"), "{texts:#?}");
    assert_frame_hugs_content(
        "the question",
        &crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL),
    );
}

/// [`catalog`] with codex's official marketplace added, on the add tab.
fn on_the_add_tab() -> App {
    let mut catalog = catalog();
    let mut official = market("openai-curated", true);
    official.source = "https://github.com/openai/plugins.git".to_string();
    catalog.marketplaces.push(official);
    let mut app = open_with(catalog);
    go_to(&mut app, &PluginsTab::Add);
    app
}

#[test]
fn the_add_tab_offers_the_official_marketplaces_under_its_field() {
    let app = on_the_add_tab();
    let texts = page(&app);
    assert_eq!(
        texts[2], "  A marketplace is a git repository or a directory that lists plugins",
        "{texts:#?}"
    );
    assert_eq!(
        body(&texts),
        [
            "  → anthropics/claude-plugins-official",
            "    openai/plugins                       ✔ added",
            "    Add a marketplace…",
            "    (1/3)",
            "",
            "  Claude Code's official plugin directory",
            "  github.com/anthropics/claude-plugins-official",
            "",
            "  Adds the claude-plugins-official tab, which lists its plugins",
            "",
            "  Nothing is installed until you pick a plugin",
        ],
        "{texts:#?}"
    );
    assert_eq!(
        hint(&texts),
        "  ↑/↓ to navigate · ←/→ to switch tabs · Enter to add · Esc to close"
    );
    assert!(cursor_visible(&app));
    assert_caret_on_search_line(&app, &texts, 80, "");
    assert_frame_hugs_content(
        "the add tab",
        &crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL),
    );
}

#[test]
fn an_added_marketplace_is_described_by_its_catalog_and_opens_its_tab() {
    let mut app = on_the_add_tab();
    app.set_plugins_clock(std::time::Duration::ZERO, 1_000 + 7_200);
    press(&mut app, KeyCode::Down);
    let texts = page(&app);
    assert_eq!(
        body(&texts)[5..],
        [
            "  Codex's official plugin directory",
            "  No plugins · updated 2h ago · openai/plugins · 1a2b3c4",
            "",
            "  The openai-curated catalog",
            "",
            "  Listed on the openai-curated tab",
        ],
        "{texts:#?}"
    );
    assert!(
        hint(&texts).contains(" · Enter to open · "),
        "it is added already: {texts:#?}"
    );
}

#[test]
fn any_other_source_is_a_row_away_or_typed_in_the_field() {
    let mut app = on_the_add_tab();
    press(&mut app, KeyCode::End);
    let texts = page(&app);
    assert_eq!(
        body(&texts)[5..],
        [
            "  Add a marketplace",
            "  owner/repo, a git URL, or a path to a directory",
            "",
            "  A git repository or a directory holding a plugin marketplace — or a single",
            "  plugin, read as a marketplace of one.",
            "  Pin a branch, tag or commit: owner/repo@ref, or #ref on a git URL",
        ],
        "{texts:#?}"
    );
    assert!(hint(&texts).contains("Enter to open"), "{texts:#?}");
    for c in "acme/tools".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let texts = page(&app);
    assert_caret_on_search_line(&app, &texts, 80, "acme/tools");
    // The typed source is that row now.
    assert_eq!(
        body(&texts),
        [
            "  → acme/tools",
            "    (1/1)",
            "",
            "  acme/tools",
            "  Press Enter to add it",
            "",
            "  A git repository or a directory holding a plugin marketplace — or a single",
            "  plugin, read as a marketplace of one.",
            "  Pin a branch, tag or commit: owner/repo@ref, or #ref on a git URL",
        ],
        "{texts:#?}"
    );
    assert_eq!(
        hint(&texts),
        "  ←/→ to switch tabs · Enter to add · Esc to clear"
    );
}

#[test]
fn the_field_says_what_each_tab_takes_until_it_is_typed_in() {
    let mut app = plugins_app();
    let field = |app: &App| {
        crate::ui::plugins_view::plugins_view_lines(app, 80, TALL)
            .into_iter()
            .find(|line| plain(line).starts_with("  ❯"))
            .expect("the search line")
    };
    // Under the plugins it filters them; on the add tab it takes a source.
    assert_eq!(
        app.plugins_menu.as_ref().unwrap().tab,
        PluginsTab::Installed
    );
    assert_suggests_a_name_search(&field(&app));
    press(&mut app, KeyCode::Left);
    assert_eq!(app.plugins_menu.as_ref().unwrap().tab, PluginsTab::All);
    assert_suggests_a_name_search(&field(&app));
    press(&mut app, KeyCode::Left);
    assert_eq!(app.plugins_menu.as_ref().unwrap().tab, PluginsTab::Add);
    let source = field(&app);
    let words = "Type owner/repo, a git URL or a path";
    assert_eq!(plain(&source), format!("  ❯ {words}"));
    assert_eq!(
        span_fg(&source, words),
        Some(model_meta_color()),
        "{source:?}"
    );
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(plain(&field(&app)), "  ❯ a");
}

#[test]
fn the_other_row_opens_a_field_for_any_source() {
    let mut app = plugins_app();
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Left);
    assert_eq!(app.plugins_menu.as_ref().unwrap().tab, PluginsTab::Add);
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Enter);
    let texts = page(&app);
    assert_eq!(texts[1], "  Add a marketplace", "{texts:#?}");
    assert!(
        has(
            &texts,
            "A git repository or a directory holding a plugin marketplace"
        ),
        "{texts:#?}"
    );
    // An empty field shows what goes in it, the caret at its start.
    let field = texts
        .iter()
        .position(|t| t.starts_with("  ❯"))
        .expect("the field");
    assert_eq!(texts[field], "  ❯ owner/repo", "{texts:#?}");
    assert!(
        has(
            &texts,
            "Use owner/repo, a git URL, or a path to a directory."
        ),
        "{texts:#?}"
    );
    assert!(has(&texts, "Enter to add · Esc to go back"), "{texts:#?}");
    assert!(cursor_visible(&app), "a field shows its caret");
    let width = 80;
    let height = crate::ui::plugins_menu_height(&app, width, TALL).expect("open");
    let area = Rect::new(0, 0, width, height);
    assert_eq!(
        cursor_position(area, &app),
        (4, u16::try_from(field).unwrap())
    );
    assert_frame_hugs_content(
        "the add page",
        &crate::ui::plugins_view::plugins_view_lines(&app, 80, TALL),
    );
    // Typed into, the caret follows the text.
    for c in "acme/tools".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let texts = page(&app);
    assert_eq!(texts[field], "  ❯ acme/tools", "{texts:#?}");
    assert_eq!(
        cursor_position(area, &app),
        (14, u16::try_from(field).unwrap())
    );
}

#[test]
fn the_live_region_shows_the_page_in_place_of_the_composer() {
    let app = plugins_app();
    let width = 80;
    let height = crate::ui::plugins_menu_height(&app, width, 40).expect("open");
    let mut buf = buffer(width, height);
    render_live(buf.area, &mut buf, &app);
    let text: Vec<String> = (0..height).map(|y| row(&buf, y, width)).collect();
    assert!(text.iter().any(|t| t.contains("→ hookify")), "{text:#?}");
    assert!(text.iter().any(|t| t.contains("Plugins")), "{text:#?}");
}
