//! The `/plugins` page's state machine (`docs/extensions/plugins.md`).

use super::*;
use crate::app::{
    AddRow, PluginAction, PluginDone, PluginOp, PluginsConfirm, PluginsPage, PluginsTab,
    plugin_actions,
};
use crate::plugins::{
    CatalogMarketplace, CatalogPlugin, ComponentSummary, InstalledState, PluginCatalog, PluginId,
};

fn plugin(key: &str, installed: Option<bool>) -> CatalogPlugin {
    CatalogPlugin {
        id: PluginId::parse(key).unwrap(),
        display_name: None,
        description: Some(format!("The {key} plugin.")),
        version: Some("1.0.0".to_string()),
        author: None,
        category: None,
        homepage: None,
        keywords: vec!["tools".to_string()],
        source: "./plugins/x".to_string(),
        unavailable: None,
        format: None,
        components: Some(ComponentSummary::default()),
        installed: installed.map(|enabled| InstalledState {
            record: Default::default(),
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
    use crate::plugins::{MarketplaceRecord, MarketplaceSource};
    CatalogMarketplace {
        name: name.to_string(),
        record: std::sync::Arc::new(MarketplaceRecord {
            addition_id: None,
            source: if git {
                MarketplaceSource::Git {
                    url: format!("https://example.com/{name}.git"),
                    ref_name: None,
                }
            } else {
                MarketplaceSource::Local {
                    path: format!("/srv/{name}"),
                }
            },
            revision: None,
            updated_at: None,
        }),
        source: format!("https://example.com/{name}.git"),
        git,
        description: None,
        owner: None,
        revision: None,
        updated_at: None,
        root: std::path::PathBuf::from("/m").join(name),
        plugins: 2,
        installed: 1,
        error: None,
        notes: Vec::new(),
        found: None,
    }
}

fn catalog() -> PluginCatalog {
    PluginCatalog {
        marketplaces: vec![market("team", true), market("local", false)],
        plugins: vec![
            plugin("hookify@team", Some(true)),
            plugin("lint@local", Some(false)),
            plugin("deploy@team", None),
            plugin("zeta@team", None),
        ],
        error: None,
    }
}

fn tab(name: &str) -> PluginsTab {
    PluginsTab::Marketplace(name.to_string())
}

/// An app with the page open on `catalog()`.
fn plugins_app() -> App {
    let mut app = App::new();
    app.open_plugins_menu(true, catalog());
    app
}

fn menu(app: &App) -> &crate::app::PluginsMenu {
    app.plugins_menu.as_ref().expect("the page is open")
}

fn rows(app: &App) -> Vec<String> {
    menu(app).plugin_rows().iter().map(|p| p.id.key()).collect()
}

/// The op the action asks for, finished with `catalog`.
fn finish(
    app: &mut App,
    action: Action,
    catalog: PluginCatalog,
    outcome: Result<PluginDone, String>,
) -> PluginOp {
    let Action::PluginOp { op, round } = action else {
        panic!("{action:?}");
    };
    assert!(app.finish_plugin_job(round, Some(catalog), &outcome));
    op
}

#[test]
fn the_palette_lists_plugins_and_it_opens_the_page_through_the_loop() {
    assert!(COMMANDS.iter().any(|c| c.name == "plugins"));
    let mut app = App::new();
    type_str(&mut app, "/plugins");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenPluginsMenu);
}

#[test]
fn the_tabs_are_all_installed_each_marketplace_and_add() {
    // codex's `/plugins`: every plugin, the installed ones, a tab per
    // marketplace in the catalog's order, and the tab that adds one.
    let app = plugins_app();
    assert_eq!(
        menu(&app).tabs(),
        [
            PluginsTab::All,
            PluginsTab::Installed,
            tab("team"),
            tab("local"),
            PluginsTab::Add
        ]
    );
    // Nothing added: the fixed tabs alone.
    let mut app = App::new();
    app.open_plugins_menu(true, PluginCatalog::default());
    assert_eq!(
        menu(&app).tabs(),
        [PluginsTab::All, PluginsTab::Installed, PluginsTab::Add]
    );
}

#[test]
fn the_page_opens_on_its_catalog_on_the_tab_with_something_on_it() {
    // The boundary reads the catalog as the page opens, so the first frame
    // has its rows: no job runs, and nothing waits to push them in.
    let mut app = App::new();
    app.open_plugins_menu(true, catalog());
    assert_eq!(menu(&app).catalog, catalog());
    assert!(menu(&app).job.is_none());
    assert_eq!(app.plugins_job_round(), None);
    assert_eq!(menu(&app).tab, PluginsTab::Installed);
    assert_eq!(rows(&app), ["hookify@team", "lint@local"]);

    // Nothing installed: everything there is.
    let mut app = App::new();
    let mut fresh = catalog();
    fresh.plugins.iter_mut().for_each(|p| p.installed = None);
    app.open_plugins_menu(true, fresh);
    assert_eq!(menu(&app).tab, PluginsTab::All);

    // Nothing at all: where a marketplace is added.
    let mut app = App::new();
    app.open_plugins_menu(true, PluginCatalog::default());
    assert_eq!(menu(&app).tab, PluginsTab::Add);
}

#[test]
fn a_closed_page_keeps_nothing_of_its_catalog() {
    // Nothing about plugins stays in memory while the page is closed: the
    // next open shows what the boundary reads then, and only that.
    let mut app = plugins_app();
    app.close_plugins_menu();
    assert!(app.plugins_menu.is_none());
    app.open_plugins_menu(true, PluginCatalog::default());
    assert_eq!(menu(&app).catalog, PluginCatalog::default());
    assert_eq!(menu(&app).tab, PluginsTab::Add);
}

#[test]
fn a_late_answer_is_dropped() {
    let mut app = plugins_app();
    let Action::PluginOp { round: first, .. } = app.on_key(key(KeyCode::Char(' '))) else {
        panic!("Space asks to turn the plugin off");
    };
    app.close_plugins_menu();
    app.open_plugins_menu(true, catalog());
    assert!(!app.finish_plugin_job(first, Some(catalog()), &Ok(PluginDone::default())));
    let Action::PluginOp { round: second, .. } = app.on_key(key(KeyCode::Char(' '))) else {
        panic!("Space asks to turn the plugin off");
    };
    assert_ne!(first, second);
    assert!(app.finish_plugin_job(second, Some(catalog()), &Ok(PluginDone::default())));
    assert!(!app.finish_plugin_job(second, Some(catalog()), &Ok(PluginDone::default())));
    app.close_plugins_menu();
    assert!(!app.finish_plugin_job(second, Some(catalog()), &Ok(PluginDone::default())));
}

#[test]
fn the_page_asks_for_a_plugin_s_contents_as_it_shows_it() {
    // A plugin the catalog listed from its manifest alone is read when the
    // page shows what it adds: highlighted in the list, or its own page.
    let unread = |key: &str| {
        let mut p = plugin(key, None);
        p.components = None;
        p.unread = Some(Box::new(crate::plugins::UnreadPlugin {
            root: std::path::PathBuf::from("/m/team/plugins").join(key),
            entry: crate::plugins::MarketplaceEntry {
                name: key.split('@').next().unwrap().to_string(),
                source: crate::plugins::PluginSource::Local {
                    path: "./x".to_string(),
                },
                display_name: None,
                description: None,
                version: None,
                author: None,
                category: None,
                homepage: None,
                keywords: Vec::new(),
                manifest_fields: None,
            },
        }));
        p
    };
    let mut fresh = catalog();
    fresh.plugins[2] = unread("deploy@team");
    fresh.plugins[3] = unread("zeta@team");
    let mut app = App::new();
    app.open_plugins_menu(true, fresh);
    // The Installed tab's rows are read already.
    assert_eq!(app.plugin_to_read(), None);
    app.on_key(key(KeyCode::Left));
    assert_eq!(menu(&app).tab, PluginsTab::All);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(rows(&app)[menu(&app).selected], "deploy@team");
    let asked = app.plugin_to_read().cloned().expect("the highlighted row");
    assert_eq!(asked.id.key(), "deploy@team");
    // The boundary reads it and hands it back; the row keeps what was read.
    let mut read = asked;
    read.unread = None;
    read.components = Some(ComponentSummary {
        skills: vec!["deploy:ship".to_string()],
        ..ComponentSummary::default()
    });
    app.supply_plugin_contents(read.clone());
    assert_eq!(app.plugin_to_read(), None);
    assert_eq!(menu(&app).plugin(&read.id), Some(&read));
    // The next row down, on its own page.
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter));
    assert!(matches!(&menu(&app).page, PluginsPage::Plugin(id) if id.key() == "zeta@team"));
    assert_eq!(
        app.plugin_to_read().map(|p| p.id.key()).as_deref(),
        Some("zeta@team")
    );
    // A plugin no longer in the catalog is not put back.
    let mut stray = plugin("stray@team", None);
    stray.unread = None;
    app.supply_plugin_contents(stray.clone());
    assert_eq!(menu(&app).plugin(&stray.id), None);
    // Nothing is asked on the add tab, or with the page closed.
    app.close_plugins_menu();
    assert_eq!(app.plugin_to_read(), None);
}

#[test]
fn tabs_move_with_the_arrows_and_tab_and_clear_the_search() {
    let mut app = plugins_app();
    type_str(&mut app, "hook");
    app.on_key(key(KeyCode::Right));
    assert_eq!(menu(&app).tab, tab("team"));
    assert_eq!(menu(&app).query, "");
    assert_eq!(rows(&app), ["hookify@team", "deploy@team", "zeta@team"]);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(menu(&app).tab, tab("local"));
    assert_eq!(rows(&app), ["lint@local"]);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(menu(&app).tab, PluginsTab::Add);
    app.on_key(key(KeyCode::Right));
    assert_eq!(menu(&app).tab, PluginsTab::All, "wrapping");
    assert_eq!(
        rows(&app),
        ["hookify@team", "lint@local", "deploy@team", "zeta@team"]
    );
    app.on_key(key(KeyCode::BackTab));
    assert_eq!(menu(&app).tab, PluginsTab::Add);
    app.on_key(key(KeyCode::Left));
    assert_eq!(menu(&app).tab, tab("local"));
}

#[test]
fn the_search_matches_names_marketplaces_descriptions_and_keywords() {
    let mut app = App::new();
    let mut fresh = catalog();
    fresh.plugins[2].description = Some("Ships builds to staging".to_string());
    fresh.plugins[3].keywords = vec!["kubernetes".to_string()];
    app.open_plugins_menu(true, fresh);
    app.on_key(key(KeyCode::Left));
    assert_eq!(menu(&app).tab, PluginsTab::All);
    type_str(&mut app, "LOCAL");
    assert_eq!(rows(&app), ["lint@local"]);
    app.on_key(key(KeyCode::Esc));
    assert_eq!(menu(&app).query, "", "Esc clears the search first");
    type_str(&mut app, "staging");
    assert_eq!(rows(&app), ["deploy@team"]);
    // Space is the toggle key, never part of a search.
    app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(menu(&app).query, "staging");
    for _ in 0.."staging".len() {
        app.on_key(key(KeyCode::Backspace));
    }
    type_str(&mut app, "kubernetes");
    assert_eq!(rows(&app), ["zeta@team"]);
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::ClosePluginsMenu);
    assert!(app.plugins_menu.is_none());
}

#[test]
fn queued_toggles_are_bound_to_the_exact_install_on_the_displayed_row() {
    use crate::plugins::{PluginLayout, PluginStore, build_catalog};
    let dir = tempfile::tempdir().unwrap();
    let store = PluginStore::new(PluginLayout::under(dir.path()), None);
    let toggle = |digest: &str, detail: bool| {
        let mut app = App::new();
        store
            .record(|registry| {
                registry
                    .plugins
                    .entry("pear@demo".into())
                    .or_default()
                    .digest = Some(digest.into());
            })
            .unwrap();
        app.open_plugins_menu(true, build_catalog(&store, "/p", &[]));
        if detail {
            app.on_key(key(KeyCode::Enter));
        }
        let press = if detail {
            KeyCode::Enter
        } else {
            KeyCode::Char(' ')
        };
        let Action::PluginOp { op, .. } = app.on_shared_key(key(press)) else {
            panic!("expected a toggle");
        };
        assert_eq!(&menu(&app).job.as_ref().unwrap().op, &op);
        op
    };
    for detail in [false, true] {
        assert_ne!(toggle("old", detail), toggle("replacement", detail));
    }
}

#[test]
fn space_turns_an_installed_plugin_on_or_off_at_once() {
    let mut app = plugins_app();
    let action = app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(
        action,
        Action::PluginOp {
            op: PluginOp::SetEnabled {
                id: PluginId::parse("hookify@team").unwrap(),
                expected: Default::default(),
                enabled: false
            },
            round: app.plugins_job_round().unwrap()
        }
    );
    // The row answers before the write does.
    assert!(!menu(&app).plugin_rows()[0].is_enabled());
    assert_eq!(menu(&app).job.as_ref().unwrap().label, "Disabling hookify…");
    // A second op waits for it.
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert!(
        matches!(app.on_key(key(KeyCode::Char(' '))), Action::Toast(text) if text.contains("Disabling hookify"))
    );
}

#[test]
fn incomplete_cleanup_is_reported_without_undoing_a_successful_job() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Char('3')));
    let action = app.on_key(key(KeyCode::Enter));
    let mut after = catalog();
    after.plugins.remove(0);
    let warning = "Cleanup incomplete — check /plugins/staging/replaced-abc/old";
    finish(
        &mut app,
        action,
        after,
        Ok(PluginDone {
            message: "Uninstalled hookify".into(),
            cleanup_warning: Some(warning.into()),
            ..Default::default()
        }),
    );
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert!(!rows(&app).contains(&"hookify@team".to_string()));
    assert_eq!(menu(&app).error.as_deref(), Some(warning));
    app.on_key(key(KeyCode::Down));
    assert!(menu(&app).error.is_none());
}

#[test]
fn a_failure_is_said_on_the_page_until_the_next_key() {
    // What went right shows on the page itself — the row, the page's state
    // line, the new marketplace's tab — so only a failure is said, and never
    // in a toast row over the page, which would move it down a row and back.
    let mut app = plugins_app();
    let action = app.on_key(key(KeyCode::Char(' ')));
    let Action::PluginOp { round, .. } = action else {
        panic!("{action:?}");
    };
    app.finish_plugin_job(round, Some(catalog()), &Err("disk full".to_string()));
    assert_eq!(menu(&app).error.as_deref(), Some("disk full"));
    app.on_key(key(KeyCode::Up));
    assert_eq!(menu(&app).error, None);
}

#[test]
fn space_on_a_plugin_that_is_not_installed_does_nothing() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Down));
    assert_eq!(rows(&app)[menu(&app).selected], "deploy@team");
    assert_eq!(app.on_key(key(KeyCode::Char(' '))), Action::None);
    assert!(menu(&app).job.is_none());
}

#[test]
fn esc_stops_a_running_job_before_anything_else() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CancelPluginJob);
    assert!(app.plugins_menu.is_some());
    let round = app.plugins_job_round().unwrap();
    app.finish_plugin_job(round, Some(catalog()), &Err("cancelled".to_string()));
    assert_eq!(menu(&app).error.as_deref(), Some("cancelled"));
    assert_eq!(app.on_key(ctrl('c')), Action::ClosePluginsMenu);
}

#[test]
fn a_plugin_page_offers_what_its_state_affords() {
    let installed = plugin("a@m", Some(true));
    assert_eq!(
        plugin_actions(&installed),
        [
            PluginAction::Disable,
            PluginAction::Update,
            PluginAction::Uninstall,
            PluginAction::Back
        ]
    );
    let off = plugin("a@m", Some(false));
    assert_eq!(plugin_actions(&off)[0], PluginAction::Enable);
    let available = plugin("a@m", None);
    assert_eq!(
        plugin_actions(&available),
        [PluginAction::Install, PluginAction::Back]
    );
    let mut unavailable = plugin("a@m", None);
    unavailable.unavailable = Some("npm sources are not supported".to_string());
    assert_eq!(plugin_actions(&unavailable), [PluginAction::Back]);
    let mut orphan = plugin("a@m", Some(true));
    orphan.unavailable = Some("its marketplace no longer lists it".to_string());
    assert!(!plugin_actions(&orphan).contains(&PluginAction::Update));
    // Loaded in place, it is always current: nothing to update.
    let mut in_place = plugin("a@m", Some(true));
    in_place.installed.as_mut().unwrap().in_place = true;
    assert!(!plugin_actions(&in_place).contains(&PluginAction::Update));
}

#[test]
fn a_job_answer_cannot_retarget_an_open_confirmation() {
    let mut app = plugins_app();
    let Action::PluginOp { round, .. } = app.on_key(key(KeyCode::Char(' '))) else {
        panic!("expected a toggle");
    };
    app.on_key(key(KeyCode::Right));
    app.on_key(ctrl('r'));
    let mut changed = catalog();
    changed.plugins.push(plugin("new@team", Some(true)));
    app.finish_plugin_job(round, Some(changed), &Ok(PluginDone::default()));
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
}

#[test]
fn queued_writes_capture_the_install_and_marketplace_seen_on_the_page() {
    let action = |catalog: PluginCatalog, keys: &[KeyEvent]| {
        let mut app = App::new();
        app.open_plugins_menu(true, catalog);
        let mut result = Action::None;
        for press in keys {
            result = app.on_key(*press);
        }
        let Action::PluginOp { op, .. } = result else {
            panic!("expected a worker, got {result:?}")
        };
        op
    };
    let enter = key(KeyCode::Enter);
    let tab = key(KeyCode::Right);
    let remove = [tab, ctrl('r'), enter];
    let mut replaced = catalog();
    let state = replaced.plugins[0].installed.as_mut().unwrap();
    std::sync::Arc::make_mut(&mut state.record).installed_at = Some(200);
    for keys in [
        &[enter, key(KeyCode::Char('2'))][..],
        &[enter, key(KeyCode::Char('3')), enter],
        &remove,
    ] {
        assert_ne!(
            action(catalog(), keys),
            action(replaced.clone(), keys),
            "{keys:?}"
        );
    }
    let mut extra = catalog();
    extra.plugins.push(plugin("new@team", Some(true)));
    assert_ne!(action(catalog(), &remove), action(extra, &remove));
    let mut moved = catalog();
    std::sync::Arc::make_mut(&mut moved.marketplaces[0].record).revision = Some("new".into());
    for keys in [
        &[tab, ctrl('u')][..],
        &remove,
        &[tab, key(KeyCode::Down), enter, enter],
    ] {
        assert_ne!(
            action(catalog(), keys),
            action(moved.clone(), keys),
            "{keys:?}"
        );
    }
}

#[test]
fn installing_from_a_plugins_page_stays_on_it() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter));
    let deploy = PluginId::parse("deploy@team").unwrap();
    assert_eq!(menu(&app).page, PluginsPage::Plugin(deploy.clone()));
    let action = app.on_key(key(KeyCode::Enter));
    assert_eq!(menu(&app).job.as_ref().unwrap().label, "Installing deploy…");
    let mut after = catalog();
    after.plugins[2].installed = Some(InstalledState {
        record: Default::default(),
        version: Some("1.0.0".to_string()),
        enabled: true,
        update: false,
        error: None,
        in_place: false,
    });
    let op = finish(
        &mut app,
        action,
        after,
        Ok(PluginDone {
            message: "Installed".into(),
            ..Default::default()
        }),
    );
    assert!(matches!(op, PluginOp::Install {id, expected:None, ..} if id == deploy));
    assert_eq!(menu(&app).page, PluginsPage::Plugin(deploy));
    // Its actions are an installed plugin's now; Esc goes back to its row.
    assert_eq!(app.on_key(key(KeyCode::Char('9'))), Action::None);
    app.on_key(key(KeyCode::Esc));
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(rows(&app)[menu(&app).selected], "deploy@team");
}

#[test]
fn back_from_a_plugins_page_lands_on_its_row_wherever_the_list_moved_it() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Left));
    assert_eq!(menu(&app).tab, PluginsTab::All);
    // deploy is the third row of All.
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter));
    let action = app.on_key(key(KeyCode::Enter));
    // Installed, it sorts with the installed ones — first.
    let mut after = catalog();
    let mut deploy = after.plugins.remove(2);
    deploy.installed = Some(InstalledState {
        record: Default::default(),
        version: Some("1.0.0".to_string()),
        enabled: true,
        update: false,
        error: None,
        in_place: false,
    });
    after.plugins.insert(0, deploy);
    finish(&mut app, action, after, Ok(PluginDone::default()));
    app.on_key(key(KeyCode::Esc));
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(rows(&app)[menu(&app).selected], "deploy@team");
}

#[test]
fn updating_an_installed_plugin_says_so() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Enter));
    let action = app.on_key(key(KeyCode::Char('2')));
    assert!(matches!(
        action,
        Action::PluginOp {
            op: PluginOp::Install {
                expected: Some(_),
                ..
            },
            ..
        }
    ));
    assert_eq!(menu(&app).job.as_ref().unwrap().label, "Updating hookify…");
}

#[test]
fn uninstalling_asks_first_with_uninstall_highlighted() {
    // The question is the safeguard: once asked, Enter answers it — no
    // arrow key to reach the action the user just chose.
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Enter));
    let hookify = PluginId::parse("hookify@team").unwrap();
    assert_eq!(app.on_key(key(KeyCode::Char('3'))), Action::None);
    assert_eq!(
        menu(&app).page,
        PluginsPage::Confirm(PluginsConfirm::Uninstall(hookify.clone()))
    );
    assert_eq!(menu(&app).selected, 0, "Uninstall is highlighted");
    // Esc, or Cancel, goes back.
    app.on_key(key(KeyCode::Esc));
    assert_eq!(menu(&app).page, PluginsPage::Plugin(hookify.clone()));
    app.on_key(key(KeyCode::Char('3')));
    app.on_key(key(KeyCode::Char('2')));
    assert_eq!(menu(&app).page, PluginsPage::Plugin(hookify.clone()));
    app.on_key(key(KeyCode::Char('3')));
    let action = app.on_key(key(KeyCode::Enter));
    assert!(
        matches!(action, Action::PluginOp { op: PluginOp::Uninstall {ref id, ..}, .. } if *id == hookify)
    );
    assert_eq!(menu(&app).page, PluginsPage::Plugin(hookify));
}

fn assert_account_change_is_local(app: &mut App, press: KeyEvent, expected: PluginOp) {
    let before = menu(app).clone();
    assert_eq!(
        app.on_shared_key(press),
        Action::Toast("Make account-wide changes in the original terminal".into())
    );
    assert_eq!(menu(app).page, before.page);
    assert_eq!(menu(app).tab, before.tab);
    assert_eq!(menu(app).selected, before.selected);
    assert_eq!(menu(app).query, before.query);
    assert_eq!(menu(app).input, before.input);
    assert!(app.plugins_job_round().is_none());
    assert_eq!(
        app.on_key(press),
        Action::PluginOp {
            op: expected,
            round: 1
        }
    );
    assert_eq!(
        app.on_shared_key(key(KeyCode::Esc)),
        Action::CancelPluginJob
    );
}

#[test]
fn a_joined_keyboard_can_browse_but_not_install_a_plugin() {
    let mut app = plugins_app();
    for code in [KeyCode::Right, KeyCode::Down, KeyCode::Enter] {
        app.on_shared_key(key(code));
    }
    assert_account_change_is_local(
        &mut app,
        key(KeyCode::Enter),
        PluginOp::Install {
            id: PluginId::parse("deploy@team").unwrap(),
            expected: None,
            market: market("team", true).record,
            found: false,
        },
    );
}

#[test]
fn a_joined_digit_cannot_replace_a_shared_plugin_or_move_the_highlight() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Enter));
    assert_account_change_is_local(
        &mut app,
        key(KeyCode::Char('2')),
        PluginOp::Install {
            id: PluginId::parse("hookify@team").unwrap(),
            expected: Some(Default::default()),
            market: market("team", true).record,
            found: false,
        },
    );
}

#[test]
fn only_the_original_keyboard_can_update_a_marketplace() {
    let mut app = plugins_app();
    app.on_shared_key(key(KeyCode::Right));
    assert_account_change_is_local(
        &mut app,
        ctrl('u'),
        PluginOp::UpdateMarketplace {
            name: "team".into(),
            expected: market("team", true).record,
        },
    );
}

#[test]
fn only_the_original_keyboard_can_add_a_suggested_or_typed_marketplace() {
    assert_account_change_is_local(
        &mut add_tab(),
        key(KeyCode::Enter),
        PluginOp::AddMarketplace("anthropics/claude-plugins-official".into()),
    );
    for use_field in [false, true] {
        let mut app = add_tab();
        if use_field {
            app.on_shared_key(key(KeyCode::End));
            app.on_shared_key(key(KeyCode::Enter));
            assert_eq!(menu(&app).page, PluginsPage::Add);
        }
        app.on_paste("acme/tools");
        assert_account_change_is_local(
            &mut app,
            key(KeyCode::Enter),
            PluginOp::AddMarketplace("acme/tools".into()),
        );
    }
}

#[test]
fn a_joined_keyboard_cannot_confirm_a_plugin_uninstall() {
    let mut app = plugins_app();
    app.on_shared_key(key(KeyCode::Enter));
    app.on_shared_key(key(KeyCode::Char('3')));
    let id = PluginId::parse("hookify@team").unwrap();
    assert_only_original_can_remove(
        &mut app,
        PluginOp::Uninstall {
            id,
            expected: Default::default(),
        },
    );
}

#[test]
fn a_joined_keyboard_cannot_confirm_removing_a_marketplace_and_its_plugins() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Right));
    app.on_key(ctrl('r'));
    assert_only_original_can_remove(
        &mut app,
        PluginOp::RemoveMarketplace {
            name: "team".into(),
            expected: market("team", true).record,
            members: [("hookify@team".into(), Default::default())].into(),
        },
    );
}

fn assert_only_original_can_remove(app: &mut App, expected: PluginOp) {
    let page = menu(app).page.clone();
    assert!(matches!(page, PluginsPage::Confirm(_)));
    for (selected, code) in [(0, KeyCode::Enter), (1, KeyCode::Char('1'))] {
        assert_eq!(menu(app).selected, selected);
        assert_eq!(
            app.on_shared_key(key(code)),
            Action::Toast("Confirm removal in the original terminal".into())
        );
        assert_eq!(menu(app).page, page);
        assert_eq!(menu(app).selected, selected, "don't move Cancel to Remove");
        assert!(app.plugins_job_round().is_none());
        app.on_shared_key(key(KeyCode::Down));
    }
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::PluginOp { op, .. } if op == expected
    ));
}

#[test]
fn a_joined_keyboard_can_cancel_removal_and_toggle_the_plugin_here() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Char('3')));
    assert_eq!(app.on_shared_key(key(KeyCode::Char('2'))), Action::None);
    assert!(matches!(menu(&app).page, PluginsPage::Plugin(_)));
    assert!(matches!(
        app.on_shared_key(key(KeyCode::Enter)),
        Action::PluginOp {
            op: PluginOp::SetEnabled { enabled: false, .. },
            ..
        }
    ));
}

#[test]
fn a_sibling_catalog_refresh_preserves_the_query_but_not_a_stale_removal() {
    let mut app = plugins_app();
    type_str(&mut app, "hook");
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Char('3')));
    assert!(matches!(menu(&app).page, PluginsPage::Confirm(_)));
    let mut next = catalog();
    next.plugins.remove(0);
    app.refresh_plugin_catalog(next);
    assert_eq!(menu(&app).query, "hook");
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.plugins_job_round(), None);
}

#[test]
fn a_sibling_catalog_refresh_cannot_complete_an_unrelated_job() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Char(' ')));
    let job = menu(&app).job.clone().unwrap();
    let mut next = catalog();
    next.plugins[1].installed.as_mut().unwrap().enabled = true;
    app.refresh_plugin_catalog(next);
    assert_eq!(menu(&app).job.as_ref(), Some(&job));
    assert!(menu(&app).plugin_rows()[1].is_enabled());
}

#[test]
fn a_page_whose_plugin_is_gone_comes_back_to_the_list() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Char('3')));
    let action = app.on_key(key(KeyCode::Char('1')));
    let mut after = catalog();
    after.plugins.remove(0);
    finish(&mut app, action, after, Ok(PluginDone::default()));
    assert_eq!(menu(&app).page, PluginsPage::List);
}

#[test]
fn a_marketplace_tab_updates_with_ctrl_u_and_removes_with_ctrl_r() {
    // codex's keys, on the marketplace's own tab.
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Right));
    assert_eq!(menu(&app).tab, tab("team"));
    let action = app.on_key(ctrl('u'));
    assert!(
        matches!(action, Action::PluginOp { op: PluginOp::UpdateMarketplace {ref name, ..}, .. } if name == "team"),
        "{action:?}"
    );

    let mut app = plugins_app();
    app.on_key(key(KeyCode::Right));
    assert_eq!(app.on_key(ctrl('r')), Action::None);
    assert_eq!(
        menu(&app).page,
        PluginsPage::Confirm(PluginsConfirm::RemoveMarketplace {
            name: "team".to_string(),
            plugins: vec!["hookify".to_string()],
        })
    );
    assert_eq!(menu(&app).selected, 0, "Remove is highlighted");
    // Esc, or Cancel, comes back to the tab.
    app.on_key(key(KeyCode::Esc));
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(menu(&app).tab, tab("team"));
    app.on_key(ctrl('r'));
    app.on_key(key(KeyCode::Char('2')));
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(menu(&app).tab, tab("team"));
    app.on_key(ctrl('r'));
    let action = app.on_key(key(KeyCode::Enter));
    let mut after = catalog();
    after.marketplaces.remove(0);
    after.plugins.retain(|p| p.id.marketplace != "team");
    let op = finish(&mut app, action, after, Ok(PluginDone::default()));
    assert!(matches!(op, PluginOp::RemoveMarketplace {name, ..} if name == "team"));
    // Its tab is gone: the page lands on All.
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(menu(&app).tab, PluginsTab::All);
}

#[test]
fn a_found_marketplace_has_nothing_to_remove() {
    // A marketplace found in the project, never added (docs/config/agents-dir.md):
    // Ctrl+R says so, rather than asking to remove what was never added.
    let mut found = catalog();
    found.marketplaces[1].found = Some(crate::plugins::FoundIn::Project);
    let mut app = App::new();
    app.open_plugins_menu(true, found);
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Right));
    assert_eq!(menu(&app).tab, tab("local"));
    let action = app.on_key(ctrl('r'));
    assert!(
        matches!(&action, Action::Toast(text)
            if text.contains("nothing to remove") && text.contains("this project")),
        "{action:?}"
    );
    assert_eq!(menu(&app).page, PluginsPage::List);
}

#[test]
fn a_directory_marketplace_has_nothing_to_update() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Right));
    assert_eq!(menu(&app).tab, tab("local"));
    assert!(
        matches!(app.on_key(ctrl('u')), Action::Toast(text) if text.contains("always current"))
    );
    assert!(menu(&app).job.is_none());
    // Neither key means anything on a tab that is no marketplace's.
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Right));
    assert_eq!(menu(&app).tab, PluginsTab::All);
    assert_eq!(app.on_key(ctrl('r')), Action::None);
    assert_eq!(menu(&app).page, PluginsPage::List);
}

/// The add tab of a fresh page.
fn add_tab() -> App {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Left));
    assert_eq!(menu(&app).tab, PluginsTab::Add);
    app
}

fn add_rows(app: &App) -> Vec<String> {
    menu(app)
        .add_rows()
        .iter()
        .map(|row| match row {
            AddRow::Typed(source) => format!("typed:{source}"),
            AddRow::Suggestion(suggestion) => suggestion.source.to_string(),
            AddRow::Other => "other".to_string(),
        })
        .collect()
}

#[test]
fn the_add_tab_offers_the_official_marketplaces_and_any_other() {
    // Claude Code's and codex's own catalogs are one Enter away — nobody
    // types `owner/repo` to get them — and the row under them says any
    // other source can be added too.
    let mut app = add_tab();
    assert_eq!(
        add_rows(&app),
        [
            "anthropics/claude-plugins-official",
            "openai/plugins",
            "other"
        ]
    );
    let action = app.on_key(key(KeyCode::Enter));
    assert!(
        matches!(action, Action::PluginOp { op: PluginOp::AddMarketplace(ref source), .. }
            if source == "anthropics/claude-plugins-official"),
        "{action:?}"
    );
    let mut app = add_tab();
    app.on_key(key(KeyCode::Down));
    let action = app.on_key(key(KeyCode::Enter));
    assert!(
        matches!(action, Action::PluginOp { op: PluginOp::AddMarketplace(ref source), .. }
            if source == "openai/plugins"),
        "{action:?}"
    );
}

#[test]
fn a_suggestion_already_added_opens_its_tab() {
    let mut catalog = catalog();
    let mut official = market("claude-plugins-official", true);
    official.source = "https://github.com/anthropics/claude-plugins-official.git".to_string();
    catalog.marketplaces.push(official);
    let mut app = App::new();
    app.open_plugins_menu(true, catalog);
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Left));
    assert_eq!(menu(&app).tab, PluginsTab::Add);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(menu(&app).tab, tab("claude-plugins-official"));
}

#[test]
fn a_typed_source_is_added_and_lands_on_its_tab() {
    let mut app = add_tab();
    // Space types here: a directory's path may hold one.
    type_str(&mut app, "/srv/my plugins");
    assert_eq!(menu(&app).query, "/srv/my plugins");
    assert_eq!(add_rows(&app), ["typed:/srv/my plugins"]);
    // A source that names a suggestion's owner shows the suggestion too.
    let mut app = add_tab();
    type_str(&mut app, "openai");
    assert_eq!(add_rows(&app), ["typed:openai", "openai/plugins"]);
    // Pasted, then added; a failure says why and keeps what was typed.
    let mut app = add_tab();
    app.on_paste("  acme/tools\n");
    assert_eq!(menu(&app).query, "acme/tools");
    let action = app.on_key(key(KeyCode::Enter));
    let Action::PluginOp { op, round } = action else {
        panic!("{action:?}");
    };
    assert_eq!(op, PluginOp::AddMarketplace("acme/tools".to_string()));
    app.finish_plugin_job(round, None, &Err("not a marketplace".to_string()));
    assert_eq!(menu(&app).tab, PluginsTab::Add);
    assert_eq!(menu(&app).query, "acme/tools");
    assert_eq!(menu(&app).error.as_deref(), Some("not a marketplace"));
    // Editing clears it; Ctrl+U empties the field; a success lands on the
    // new marketplace's tab.
    app.on_key(key(KeyCode::Backspace));
    assert!(menu(&app).error.is_none());
    app.on_key(ctrl('u'));
    assert_eq!(menu(&app).query, "");
    type_str(&mut app, "acme/team");
    let action = app.on_key(key(KeyCode::Enter));
    finish(
        &mut app,
        action,
        catalog(),
        Ok(PluginDone {
            message: "Added team — 3 plugins".into(),
            marketplace: Some("team".to_string()),
            ..Default::default()
        }),
    );
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(menu(&app).tab, tab("team"));
    assert_eq!(menu(&app).query, "");
}

const ADD_WARNING: &str = "Cleanup incomplete — check /plugins/staging/old";

fn adding_team(use_field: bool) -> (App, u64) {
    let mut app = App::new();
    app.open_plugins_menu(true, PluginCatalog::default());
    if use_field {
        app.on_key(key(KeyCode::End));
        app.on_key(key(KeyCode::Enter));
    }
    app.on_paste("acme/team");
    let Action::PluginOp { op, round } = app.on_key(key(KeyCode::Enter)) else {
        panic!("expected an add");
    };
    assert_eq!(op, PluginOp::AddMarketplace("acme/team".into()));
    (app, round)
}

fn finish_team_add(app: &mut App, round: u64, catalog: Option<PluginCatalog>) {
    let done = PluginDone {
        message: "Added team".into(),
        marketplace: Some("team".into()),
        cleanup_warning: Some(ADD_WARNING.into()),
    };
    assert!(app.finish_plugin_job(round, catalog, &Ok(done)));
}

#[test]
fn a_deferred_add_follows_the_fresh_catalog_without_replaying_the_job() {
    for use_field in [false, true] {
        let (mut app, round) = adding_team(use_field);
        // Another writer holds the lock. The job answers now; the read comes later.
        finish_team_add(&mut app, round, None);
        assert_eq!(app.plugins_job_round(), None);
        assert_eq!(menu(&app).error.as_deref(), Some(ADD_WARNING));
        assert!(menu(&app).cleanup_incomplete);
        assert!(menu(&app).tabs().contains(&menu(&app).tab));

        app.refresh_plugin_catalog(catalog());
        assert_eq!(menu(&app).tab, tab("team"));
        assert_eq!(menu(&app).page, PluginsPage::List);
        assert_eq!(menu(&app).selected, 0);
        assert_eq!(menu(&app).query, "");
        assert!(menu(&app).input.is_empty());
        assert_eq!(menu(&app).error.as_deref(), Some(ADD_WARNING));
        app.on_key(key(KeyCode::Down));
        app.refresh_plugin_catalog(catalog());
        assert_eq!(menu(&app).selected, 1);
        assert!(menu(&app).error.is_none());
        assert!(!menu(&app).cleanup_incomplete);
    }
}

#[test]
fn a_sibling_read_and_keys_that_do_not_move_or_edit_still_follow_the_add() {
    let (mut app, round) = adding_team(true);
    app.refresh_plugin_catalog(PluginCatalog::default());
    assert!(matches!(
        app.on_shared_key(key(KeyCode::Enter)),
        Action::Toast(_)
    ));
    finish_team_add(&mut app, round, None);
    app.on_key(key(KeyCode::End)); // Already at the end; dismiss just the warning.
    app.refresh_plugin_catalog(catalog());
    assert_eq!(menu(&app).tab, tab("team"));
    assert!(menu(&app).error.is_none());
}

#[test]
fn a_deferred_add_removed_before_the_read_cannot_claim_a_later_tab() {
    let (mut app, round) = adding_team(false);
    // A sibling saw the add first, but the next writer removes it.
    app.refresh_plugin_catalog(catalog());
    finish_team_add(&mut app, round, None);
    app.refresh_plugin_catalog(PluginCatalog::default());
    assert_eq!(menu(&app).tab, PluginsTab::All);
    app.refresh_plugin_catalog(catalog());
    assert_eq!(menu(&app).tab, PluginsTab::All);
}

#[test]
fn navigating_during_an_add_wins_over_both_immediate_and_deferred_catalogs() {
    for deferred in [false, true] {
        let (mut app, round) = adding_team(false);
        app.refresh_plugin_catalog(catalog());
        app.on_key(key(KeyCode::Right)); // All
        app.on_key(key(KeyCode::Enter));
        let page = menu(&app).page.clone();
        assert!(matches!(page, PluginsPage::Plugin(_)));
        finish_team_add(&mut app, round, (!deferred).then(catalog));
        if deferred {
            app.refresh_plugin_catalog(catalog());
        }
        assert_eq!(menu(&app).page, page);
        assert_eq!(menu(&app).tab, PluginsTab::All);
        assert_eq!(menu(&app).error.as_deref(), Some(ADD_WARNING));
    }
}

#[test]
fn a_deferred_add_yields_to_typing_pasting_or_leaving_and_returning() {
    for use_field in [false, true] {
        let (mut app, round) = adding_team(use_field);
        finish_team_add(&mut app, round, None);
        if use_field {
            app.on_paste("-next");
        } else {
            type_str(&mut app, "-next");
        }
        app.refresh_plugin_catalog(catalog());
        assert_eq!(menu(&app).tab, PluginsTab::Add);
        if use_field {
            assert_eq!(menu(&app).page, PluginsPage::Add);
            assert_eq!(menu(&app).input.text(), "acme/team-next");
        } else {
            assert_eq!(menu(&app).query, "acme/team-next");
        }
        assert!(menu(&app).error.is_none());
    }

    let (mut app, round) = adding_team(false);
    finish_team_add(&mut app, round, None);
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Left));
    app.refresh_plugin_catalog(catalog());
    assert_eq!(menu(&app).tab, PluginsTab::Add);
}

#[test]
fn a_deferred_add_belongs_to_neither_a_new_job_nor_a_reopened_page() {
    for reopen in [false, true] {
        let (mut app, round) = adding_team(false);
        finish_team_add(&mut app, round, None);
        if reopen {
            app.close_plugins_menu();
            app.open_plugins_menu(true, PluginCatalog::default());
        } else {
            assert!(matches!(
                app.on_key(key(KeyCode::Enter)),
                Action::PluginOp { .. }
            ));
        }
        let job = app.plugins_job_round();
        app.refresh_plugin_catalog(catalog());
        assert_eq!(menu(&app).tab, PluginsTab::Add);
        assert_eq!(app.plugins_job_round(), job);
        assert!(menu(&app).error.is_none());
    }
}

#[test]
fn the_other_row_opens_a_field_for_any_source() {
    let mut app = add_tab();
    app.on_key(key(KeyCode::End));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(menu(&app).page, PluginsPage::Add);
    assert_eq!(menu(&app).input.text(), "");
    // Space types here: a directory's path may hold one.
    type_str(&mut app, "/srv/my plugins");
    assert_eq!(menu(&app).input.text(), "/srv/my plugins");
    // Esc goes back to the row it came from.
    app.on_key(key(KeyCode::Esc));
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(menu(&app).tab, PluginsTab::Add);
    assert_eq!(menu(&app).add_rows()[menu(&app).selected], AddRow::Other);

    // Pasted, then added — a failure says why and keeps what was typed.
    let mut app = add_tab();
    app.on_key(key(KeyCode::End));
    app.on_key(key(KeyCode::Enter));
    app.on_paste("acme/tools\n");
    assert_eq!(menu(&app).input.text(), "acme/tools");
    let action = app.on_key(key(KeyCode::Enter));
    let Action::PluginOp { op, round } = action else {
        panic!("{action:?}");
    };
    assert_eq!(op, PluginOp::AddMarketplace("acme/tools".to_string()));
    app.finish_plugin_job(round, None, &Err("not a marketplace".to_string()));
    assert_eq!(menu(&app).page, PluginsPage::Add);
    assert_eq!(menu(&app).input.text(), "acme/tools");
    assert_eq!(menu(&app).error.as_deref(), Some("not a marketplace"));
    // Editing clears it; Ctrl+U empties the field; Enter on an empty one
    // asks for nothing.
    app.on_key(key(KeyCode::Backspace));
    assert!(menu(&app).error.is_none());
    app.on_key(ctrl('u'));
    assert_eq!(menu(&app).input.text(), "");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    // A success lands on the new marketplace's tab, the field emptied.
    type_str(&mut app, "acme/team");
    let action = app.on_key(key(KeyCode::Enter));
    finish(
        &mut app,
        action,
        catalog(),
        Ok(PluginDone {
            message: String::new(),
            marketplace: Some("team".to_string()),
            ..Default::default()
        }),
    );
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(menu(&app).tab, tab("team"));
    assert_eq!(menu(&app).input.text(), "");
}

#[test]
fn the_ctrl_b_hint_hides_while_the_page_is_up() {
    let mut app = plugins_app();
    app.set_command_elapsed(Some(std::time::Duration::from_secs(9)));
    assert_eq!(app.background_hint_elapsed(), None);
    app.close_plugins_menu();
    assert_eq!(
        app.background_hint_elapsed(),
        Some(std::time::Duration::from_secs(9))
    );
}

#[test]
fn a_local_marketplace_update_cannot_move_back_to_uninstall() {
    let mut app = App::new();
    let mut missing = catalog();
    missing.plugins[0].unavailable = Some("its marketplace no longer lists it".into());
    app.open_plugins_menu(true, missing);
    app.on_key(key(KeyCode::Right));
    let update = app.on_key(ctrl('u'));
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::End));
    assert!(matches!(menu(&app).page, PluginsPage::Plugin(_)));
    finish(&mut app, update, catalog(), Ok(PluginDone::default()));
    app.on_key(key(KeyCode::Enter));
    assert_eq!(menu(&app).page, PluginsPage::List);
}

#[test]
fn a_sibling_catalog_refresh_keeps_back_when_update_reappears() {
    let mut app = App::new();
    let mut missing = catalog();
    missing.plugins[0].unavailable = Some("its marketplace no longer lists it".into());
    app.open_plugins_menu(true, missing);
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::End)); // Back, immediately after Uninstall.
    let mut restored = catalog();
    restored.plugins.swap(0, 1);
    app.refresh_plugin_catalog(restored);
    app.on_key(key(KeyCode::Enter));
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert_eq!(
        menu(&app).highlighted_plugin().unwrap().id.key(),
        "hookify@team"
    );
    app.refresh_plugin_catalog(catalog());
    assert_eq!(menu(&app).selected, 0, "the list still follows the plugin");
}

#[test]
fn a_sibling_catalog_refresh_falls_back_to_back_when_update_disappears() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Down)); // Update, not the Uninstall moving into its seat.
    let mut missing = catalog();
    missing.plugins[0].unavailable = Some("its marketplace no longer lists it".into());
    app.refresh_plugin_catalog(missing);
    app.on_key(key(KeyCode::Enter));
    assert_eq!(menu(&app).page, PluginsPage::List);
    assert!(app.plugins_job_round().is_none());
}

#[test]
fn a_sibling_catalog_refresh_follows_uninstall_when_update_disappears() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::End));
    app.on_key(key(KeyCode::Up)); // Uninstall.
    let mut missing = catalog();
    missing.plugins[0].unavailable = Some("its marketplace no longer lists it".into());
    app.refresh_plugin_catalog(missing);
    app.on_key(key(KeyCode::Enter));
    assert!(matches!(menu(&app).page, PluginsPage::Confirm(_)));
}

#[test]
fn a_repeat_read_of_an_unchanged_catalog_keeps_the_confirmation_open() {
    let mut app = plugins_app();
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Char('3')));
    let confirmation = menu(&app).page.clone();
    assert!(matches!(confirmation, PluginsPage::Confirm(_)));
    // A read retry in another package must not close this question.
    app.refresh_plugin_catalog(menu(&app).catalog.clone());
    assert_eq!(menu(&app).page, confirmation);
    let mut replacement = catalog();
    let copy = &mut replacement.plugins[0].installed.as_mut().unwrap().record;
    std::sync::Arc::make_mut(copy).install_id = Some("new".into());
    app.refresh_plugin_catalog(replacement);
    assert_eq!(menu(&app).page, PluginsPage::List);
}
