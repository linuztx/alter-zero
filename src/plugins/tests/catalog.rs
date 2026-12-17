//! The catalog `/plugins` shows, and what a session loads from the plugins
//! it has on (`docs/extensions/plugins.md`).

use std::path::{Path, PathBuf};

use crate::hooks::HookEvent;
use crate::stream::CancelToken;

use super::super::catalog::*;
use super::super::id::PluginId;
use super::super::layout::PluginLayout;
use super::super::manifest::PluginFormat;
use super::super::registry::MarketplaceSource;
use super::super::store::PluginStore;

fn write(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

struct Fixture {
    _tmp: tempfile::TempDir,
    market: PathBuf,
    store: PluginStore,
}

/// A store with the `team` marketplace added: `zeta` (a skill and a hook),
/// `alpha` (an agent and a server), `beta` (a command), and `gone` (a source
/// this app does not fetch).
fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let market = base.join("market");
    write(
        &market,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","description":"Team tools","owner":{"name":"Team"},"plugins":[
            {"name":"zeta","source":"./plugins/zeta","description":"Last by name.","version":"1.0.0"},
            {"name":"alpha","source":"./plugins/alpha","description":"First by name.","category":"dev"},
            {"name":"beta","source":"./plugins/beta","displayName":"Beta Tools"},
            {"name":"gone","source":{"source":"npm","package":"@team/gone"}},
            {"name":"bad name","source":"./x"}]}"#,
    );
    write(
        &market,
        "plugins/zeta/.claude-plugin/plugin.json",
        r#"{"name":"zeta","version":"1.0.0"}"#,
    );
    write(
        &market,
        "plugins/zeta/skills/notes/SKILL.md",
        "---\nname: notes\ndescription: Take notes.\n---\nNotes.",
    );
    write(
        &market,
        "plugins/zeta/hooks/hooks.json",
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo ${CLAUDE_PLUGIN_ROOT}"}]}]}}"#,
    );
    write(
        &market,
        "plugins/alpha/.claude-plugin/plugin.json",
        r#"{"name":"alpha"}"#,
    );
    write(
        &market,
        "plugins/alpha/agents/helper.md",
        "---\nname: helper\ndescription: Helps.\n---\nHelp.",
    );
    write(
        &market,
        "plugins/alpha/.mcp.json",
        r#"{"mcpServers":{"alpha-db":{"command":"alpha-db"}}}"#,
    );
    write(&market, "plugins/beta/commands/run.md", "Run it.");
    let store = PluginStore::new(PluginLayout::under(&base.join("config")), None);
    store
        .add_marketplace(
            &MarketplaceSource::Local {
                path: market.display().to_string(),
            },
            &CancelToken::new(),
            50,
        )
        .unwrap();
    Fixture {
        _tmp: tmp,
        market,
        store,
    }
}

fn install(fixture: &Fixture, key: &str) {
    fixture
        .store
        .install(&PluginId::parse(key).unwrap(), &CancelToken::new(), 60)
        .unwrap();
}

fn ids(catalog: &PluginCatalog) -> Vec<String> {
    catalog
        .plugins
        .iter()
        .map(|plugin| plugin.id.key())
        .collect()
}

#[test]
fn the_catalog_lists_every_plugin_installed_first_then_by_name() {
    let fixture = fixture();
    install(&fixture, "zeta@team");
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    assert_eq!(catalog.error, None);
    assert_eq!(
        ids(&catalog),
        ["zeta@team", "alpha@team", "beta@team", "gone@team"]
    );
    assert_eq!(catalog.installed_count(), 1);

    let market = &catalog.marketplaces[0];
    assert_eq!(market.name, "team");
    assert_eq!(market.description.as_deref(), Some("Team tools"));
    assert_eq!(market.owner.as_deref(), Some("Team"));
    assert_eq!(market.plugins, 4, "the entry with a bad name is skipped");
    assert_eq!(market.installed, 1);
    assert_eq!(market.notes.len(), 1);
    assert!(!market.git);
    assert_eq!(market.updated_at, Some(50));
}

#[test]
fn an_installed_plugin_says_its_state_and_what_it_holds() {
    let fixture = fixture();
    install(&fixture, "zeta@team");
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    let zeta = &catalog.plugins[0];
    let state = zeta.installed.as_ref().unwrap();
    assert_eq!(state.version.as_deref(), Some("1.0.0"));
    assert!(state.enabled && !state.update && state.error.is_none());
    assert!(zeta.is_enabled());
    assert_eq!(zeta.format, Some(PluginFormat::ClaudeCode));
    let components = zeta.components.as_ref().unwrap();
    assert_eq!(components.skills, ["zeta:notes"]);
    assert_eq!(components.hooks, ["Stop"]);
    assert!(components.runs_code());
}

#[test]
fn a_plugin_kept_in_its_marketplace_is_listed_from_its_manifest_alone() {
    // The catalog is read on the loop as the page opens, so a plugin not
    // installed is read only as far as its row needs: the manifest's fields
    // and its format. What it adds waits until the page shows it.
    let fixture = fixture();
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    let find = |name: &str| catalog.plugins.iter().find(|p| p.id.name == name).unwrap();
    let alpha = find("alpha");
    assert!(alpha.installed.is_none());
    assert_eq!(alpha.format, Some(PluginFormat::ClaudeCode));
    assert!(alpha.components.is_none());
    assert!(alpha.unread());
    // No manifest: the entry stands in for one, as a session reads it.
    let beta = find("beta");
    assert_eq!(beta.title(), "Beta Tools");
    assert!(beta.components.is_none() && beta.unread());
    // A source this app does not fetch has nothing to read later either.
    let gone = find("gone");
    assert!(gone.unavailable.as_deref().unwrap().contains("npm"));
    assert!(gone.components.is_none() && !gone.unread());
}

#[test]
fn reading_a_plugin_s_contents_says_what_it_adds_before_it_is_installed() {
    let fixture = fixture();
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    let find = |name: &str| {
        catalog
            .plugins
            .iter()
            .find(|p| p.id.name == name)
            .unwrap()
            .clone()
    };
    let mut alpha = find("alpha");
    read_contents(&fixture.store, &mut alpha);
    assert!(!alpha.unread());
    let components = alpha.components.as_ref().unwrap();
    assert_eq!(components.agents, ["alpha:helper"]);
    assert_eq!(components.servers, ["plugin:alpha:alpha-db"]);
    let mut beta = find("beta");
    read_contents(&fixture.store, &mut beta);
    assert_eq!(beta.components.as_ref().unwrap().commands, ["beta:run"]);
    // Reading one already read, or one with nothing to read, changes nothing.
    let read = alpha.clone();
    read_contents(&fixture.store, &mut alpha);
    assert_eq!(alpha, read);
    let mut gone = find("gone");
    let before = gone.clone();
    read_contents(&fixture.store, &mut gone);
    assert_eq!(gone, before);
}

#[test]
fn a_plugin_whose_folder_went_away_is_unavailable_once_read() {
    let fixture = fixture();
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    let mut alpha = catalog
        .plugins
        .iter()
        .find(|p| p.id.name == "alpha")
        .unwrap()
        .clone();
    std::fs::remove_dir_all(fixture.market.join("plugins/alpha")).unwrap();
    read_contents(&fixture.store, &mut alpha);
    assert!(!alpha.unread());
    assert!(alpha.components.is_none());
    assert!(alpha.unavailable.is_some());
}

#[test]
fn a_plugin_read_before_it_is_installed_says_what_its_manifest_says() {
    let fixture = fixture();
    write(
        &fixture.market,
        "plugins/alpha/.claude-plugin/plugin.json",
        r#"{"name":"alpha","version":"2.1.0","description":"From the manifest.",
            "author":{"name":"Ada"},"homepage":"https://example.com/alpha"}"#,
    );
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    let alpha = catalog
        .plugins
        .iter()
        .find(|p| p.id.name == "alpha")
        .unwrap();
    // What the marketplace entry left out, the plugin's own manifest fills.
    assert_eq!(alpha.version.as_deref(), Some("2.1.0"));
    assert_eq!(alpha.author.as_deref(), Some("Ada"));
    assert_eq!(alpha.homepage.as_deref(), Some("https://example.com/alpha"));
    // What the entry says, it keeps.
    assert_eq!(alpha.description.as_deref(), Some("First by name."));
    let zeta = catalog
        .plugins
        .iter()
        .find(|p| p.id.name == "zeta")
        .unwrap();
    assert_eq!(zeta.version.as_deref(), Some("1.0.0"));
}

#[test]
fn a_directory_plugin_is_always_current_and_a_directory_turns_one_off() {
    // Loaded in place: a change to its folder is what is loaded, so it is
    // never an update — its version is the one the folder says now.
    let fixture = fixture();
    install(&fixture, "zeta@team");
    let id = PluginId::parse("zeta@team").unwrap();
    fixture.store.set_enabled("/project", &id, false).unwrap();
    write(
        &fixture.market,
        "plugins/zeta/.claude-plugin/plugin.json",
        r#"{"name":"zeta","version":"1.1.0"}"#,
    );
    write(
        &fixture.market,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","plugins":[{"name":"zeta","source":"./plugins/zeta","version":"1.1.0"}]}"#,
    );
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    let state = catalog.plugins[0].installed.as_ref().unwrap();
    assert!(!state.update);
    assert!(state.in_place);
    assert!(!state.enabled);
    assert_eq!(catalog.plugins[0].version.as_deref(), Some("1.1.0"));
    assert_eq!(state.version.as_deref(), Some("1.1.0"));
    assert!(build_catalog(&fixture.store, "/elsewhere", &[]).plugins[0].is_enabled());
}

#[test]
fn an_installed_plugin_its_marketplace_dropped_is_still_listed() {
    let fixture = fixture();
    install(&fixture, "zeta@team");
    write(
        &fixture.market,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","plugins":[]}"#,
    );
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    assert_eq!(ids(&catalog), ["zeta@team"]);
    let zeta = &catalog.plugins[0];
    assert!(zeta.installed.is_some());
    assert!(zeta.unavailable.is_some());
    assert_eq!(zeta.components.as_ref().unwrap().skills, ["zeta:notes"]);
}

#[test]
fn a_registry_that_will_not_parse_is_the_catalogs_error() {
    let fixture = fixture();
    std::fs::write(fixture.store.layout.registry_file(), "{").unwrap();
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    assert!(catalog.error.unwrap().contains("plugins.json"));
    assert!(catalog.plugins.is_empty());
}

#[test]
fn a_resident_reload_skips_a_package_moved_aside_during_a_commit() {
    let fixture = fixture();
    install(&fixture, "alpha@team");
    let store = &fixture.store;
    let package = fixture.market.join("plugins/alpha");
    let aside = fixture.market.join("aside");
    let reader = PluginStore::new(store.layout.clone(), None);
    // While the writer has moved the package aside, the registry still
    // names it. A failed commit puts it back before releasing the lock.
    let mut during = None;
    store
        .record(|_| {
            std::fs::rename(&package, &aside).unwrap();
            during = reader.try_read_committed(|s| load_enabled(s, "/project"));
            std::fs::rename(&aside, &package).unwrap();
        })
        .unwrap();
    assert!(during.is_none(), "read a partial package tree: {during:?}");
    let loaded = reader
        .try_read_committed(|s| load_enabled(s, "/project"))
        .unwrap();
    assert_eq!(loaded.servers().len(), 1);
}

#[test]
fn resident_packages_distinguish_a_same_second_reinstall_of_identical_files() {
    let fixture = fixture();
    install(&fixture, "alpha@team");
    let before = load_enabled(&fixture.store, "/project");
    install(&fixture, "alpha@team");
    let after = load_enabled(&fixture.store, "/project");
    assert_eq!(before.servers(), after.servers());
    assert_eq!(after.packages.len(), 1);
    assert_ne!(before.packages, after.packages, "lost the install identity");
}

#[test]
fn a_busy_reload_checks_the_latest_install_and_project_instead_of_the_job_key() {
    let fixture = fixture();
    let store = &fixture.store;
    let id = PluginId::parse("alpha@team").unwrap();
    install(&fixture, "alpha@team");
    install(&fixture, "zeta@team");
    let mut old = load_enabled(store, "/project");
    let mut disabled = old.clone();
    store.set_enabled("/project", &id, false).unwrap();
    let registry = store.registry().unwrap();
    assert!(!old.retain_enabled(&registry, "/elsewhere"));
    assert!(disabled.retain_enabled(&registry, "/project"));
    assert!(disabled.agents().is_empty() && disabled.servers().is_empty());
    assert_eq!(disabled.hooks().len(), 1);

    // A delayed Disable arriving after an Enable may not remove the
    // re-enabled copy. Nor may the fallback itself add capabilities.
    store.set_enabled("/project", &id, true).unwrap();
    let registry = store.registry().unwrap();
    assert!(!old.retain_enabled(&registry, "/project"));
    assert_eq!(old.servers().len(), 1);
    assert!(!disabled.retain_enabled(&registry, "/project"));
    assert!(disabled.servers().is_empty());

    // The same late answer sees a new installation under the old key in
    // one chat, while another still has its predecessor.
    store.uninstall(&id).unwrap();
    install(&fixture, "alpha@team");
    let mut current = load_enabled(store, "/project");
    let registry = store.registry().unwrap();
    assert!(!current.retain_enabled(&registry, "/project"));
    assert_eq!(current.servers().len(), 1);
    assert!(old.retain_enabled(&registry, "/project"));
    assert!(old.servers().is_empty());
    assert_eq!(old.hooks().len(), 1);
    store.remove_marketplace("team").unwrap();
    assert!(current.retain_enabled(&store.registry().unwrap(), "/project"));
    assert!(current.packages.is_empty());
}

#[test]
fn a_session_loads_the_plugins_it_has_on() {
    let fixture = fixture();
    install(&fixture, "zeta@team");
    install(&fixture, "alpha@team");
    install(&fixture, "beta@team");
    fixture
        .store
        .set_enabled("/project", &PluginId::parse("beta@team").unwrap(), false)
        .unwrap();

    let loaded = load_enabled(&fixture.store, "/project");
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
    let skills: Vec<String> = loaded.skills().into_iter().map(|s| s.name).collect();
    assert_eq!(skills, ["zeta:notes"], "beta is off here");
    let agents: Vec<String> = loaded.agents().into_iter().map(|a| a.name).collect();
    assert_eq!(agents, ["alpha:helper"]);
    let servers = loaded.servers();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].plugin, "alpha@team");
    assert_eq!(servers[0].server.name, "plugin:alpha:alpha-db");
    // Loaded in place: its file is the one in the marketplace's folder.
    assert_eq!(
        servers[0].source,
        fixture
            .market
            .join("plugins/alpha")
            .canonicalize()
            .unwrap()
            .join(".mcp.json")
    );
    assert!(
        fixture
            .store
            .layout
            .data_dir(&PluginId::parse("alpha@team").unwrap())
            .is_dir()
    );
    let hooks = loaded.merged_hooks();
    assert_eq!(hooks.select(HookEvent::Stop, None).handlers.len(), 1);

    // In id order, so a session's listing is the same every launch.
    let elsewhere = load_enabled(&fixture.store, "/elsewhere");
    let skills: Vec<String> = elsewhere.skills().into_iter().map(|s| s.name).collect();
    assert_eq!(skills, ["beta:run", "zeta:notes"]);
}

#[test]
fn a_plugin_whose_folder_is_gone_is_an_error_not_a_crash() {
    let fixture = fixture();
    install(&fixture, "zeta@team");
    std::fs::remove_dir_all(fixture.market.join("plugins/zeta")).unwrap();
    let loaded = load_enabled(&fixture.store, "/project");
    assert!(loaded.packages.is_empty());
    assert_eq!(loaded.errors.len(), 1);
    assert!(
        loaded.errors[0].starts_with("zeta@team:"),
        "{:?}",
        loaded.errors
    );
}

#[test]
fn a_second_enabled_plugin_of_one_name_is_not_loaded() {
    // Everything a plugin adds is named after it — `hello:greet`,
    // `plugin:hello:echo` — so two of one name would share every name: the
    // first in id order loads, the other says why it did not.
    let fixture = fixture();
    let tmp = tempfile::tempdir().unwrap();
    let other = tmp.path().canonicalize().unwrap().join("other");
    write(
        &other,
        ".claude-plugin/marketplace.json",
        r#"{"name":"other","owner":{"name":"Other"},"plugins":[
            {"name":"zeta","source":"./zeta"}]}"#,
    );
    write(
        &other,
        "zeta/.claude-plugin/plugin.json",
        r#"{"name":"zeta"}"#,
    );
    write(
        &other,
        "zeta/skills/notes/SKILL.md",
        "---\nname: notes\ndescription: Other notes.\n---\nNotes.",
    );
    fixture
        .store
        .add_marketplace(
            &MarketplaceSource::Local {
                path: other.display().to_string(),
            },
            &CancelToken::new(),
            1,
        )
        .unwrap();
    install(&fixture, "zeta@team");
    install(&fixture, "zeta@other");
    let loaded = load_enabled(&fixture.store, "/project");
    let ids: Vec<String> = loaded.packages.iter().map(|p| p.id.key()).collect();
    assert_eq!(ids, ["zeta@other"], "the first of the name, in id order");
    // The page says the same: the one not loaded is no `✔ enabled`.
    let catalog = build_catalog(&fixture.store, "/project", &[]);
    let state = |key: &str| {
        catalog
            .plugins
            .iter()
            .find(|plugin| plugin.id.key() == key)
            .and_then(|plugin| plugin.installed.clone())
            .unwrap()
    };
    assert_eq!(state("zeta@other").error, None);
    let refused = state("zeta@team").error.unwrap();
    assert!(refused.contains("zeta@other"), "{refused}");
    assert_eq!(loaded.errors.len(), 1, "{:?}", loaded.errors);
    assert!(
        loaded.errors[0].starts_with("zeta@team:") && loaded.errors[0].contains("zeta@other"),
        "{:?}",
        loaded.errors
    );
}

// ===== found marketplaces (docs/config/agents-dir.md) =====

use super::super::found::{FoundIn, find_marketplaces};

/// A project directory whose `.agents` catalog, `local`, lists `tool` — kept
/// beside it, with a manifest and a skill.
fn found_project(base: &Path) -> PathBuf {
    let project = base.join("project");
    write(
        &project,
        ".agents/plugins/marketplace.json",
        r#"{"name":"local","description":"Project tools","plugins":[
            {"name":"tool","source":"./plugins/tool","description":"A tool."}]}"#,
    );
    write(
        &project,
        "plugins/tool/.claude-plugin/plugin.json",
        r#"{"name":"tool","version":"0.1.0"}"#,
    );
    write(
        &project,
        "plugins/tool/skills/use/SKILL.md",
        "---\nname: use\ndescription: Use it.\n---\nUse.",
    );
    project
}

fn market_names(catalog: &PluginCatalog) -> Vec<&str> {
    catalog
        .marketplaces
        .iter()
        .map(|market| market.name.as_str())
        .collect()
}

#[test]
fn a_marketplace_found_in_the_project_is_listed_without_being_added() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let project = found_project(&base);
    let store = PluginStore::new(PluginLayout::under(&base.join("config")), None);

    let catalog = build_catalog(&store, "/project", &find_marketplaces(&project, None));
    assert_eq!(catalog.error, None);
    assert_eq!(market_names(&catalog), ["local"]);
    let market = &catalog.marketplaces[0];
    assert_eq!(market.found, Some(FoundIn::Project));
    assert_eq!(market.description.as_deref(), Some("Project tools"));
    assert_eq!(market.root, project);
    assert_eq!(market.source, project.display().to_string());
    assert_eq!((market.plugins, market.installed), (1, 0));
    assert_eq!(market.error, None);
    assert!(!market.git);
    assert_eq!(market.updated_at, None, "never added, never read again");

    assert_eq!(ids(&catalog), ["tool@local"]);
    let tool = &catalog.plugins[0];
    assert!(tool.installed.is_none());
    assert_eq!(tool.unavailable, None, "it can be installed");
    assert_eq!(
        tool.version.as_deref(),
        Some("0.1.0"),
        "read from its manifest, as from an added directory"
    );
    assert!(
        store.registry().unwrap().marketplaces.is_empty(),
        "listing it adds nothing"
    );
}

#[test]
fn found_marketplaces_come_after_the_added_ones() {
    let fixture = fixture();
    let project = found_project(fixture.market.parent().unwrap());
    let catalog = build_catalog(
        &fixture.store,
        "/project",
        &find_marketplaces(&project, None),
    );
    assert_eq!(market_names(&catalog), ["team", "local"]);
    assert_eq!(catalog.marketplaces[0].found, None);
    assert_eq!(catalog.marketplaces[1].found, Some(FoundIn::Project));
}

#[test]
fn a_found_marketplace_that_is_an_added_one_is_listed_once() {
    // Installing from a found marketplace adds it, so from then on the
    // directory is found and added at once: it is the added one.
    let fixture = fixture();
    let found = find_marketplaces(&fixture.market, None);
    assert_eq!(found.len(), 1);
    let catalog = build_catalog(&fixture.store, "/project", &found);
    assert_eq!(market_names(&catalog), ["team"]);
    assert_eq!(catalog.marketplaces[0].found, None);
}

#[test]
fn a_found_marketplace_named_like_an_added_one_is_listed_under_where_it_was_found() {
    // Plugin ids are `plugin@marketplace`, so two marketplaces of one name
    // cannot both be offered: the added one keeps it, and the page says why
    // the checkout's is not.
    let fixture = fixture();
    let checkout = fixture.market.parent().unwrap().join("checkout");
    write(
        &checkout,
        ".agents/plugins/marketplace.json",
        r#"{"name":"team","plugins":[{"name":"stowaway","source":"./stowaway"}]}"#,
    );
    let catalog = build_catalog(
        &fixture.store,
        "/project",
        &find_marketplaces(&checkout, None),
    );
    assert_eq!(market_names(&catalog), ["team", "this project"]);
    let shadowed = &catalog.marketplaces[1];
    assert_eq!(shadowed.found, Some(FoundIn::Project));
    let error = shadowed.error.as_deref().unwrap();
    assert!(error.contains("`team`"), "{error}");
    assert!(
        !ids(&catalog).iter().any(|id| id.starts_with("stowaway")),
        "its plugins are not offered: {:?}",
        ids(&catalog)
    );
}

#[test]
fn the_home_folders_marketplace_wins_a_name_over_the_projects() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let project = found_project(&base);
    let home = base.join("home");
    write(
        &home,
        ".agents/plugins/marketplace.json",
        r#"{"name":"local","plugins":[]}"#,
    );
    let store = PluginStore::new(PluginLayout::under(&base.join("config")), None);

    let catalog = build_catalog(
        &store,
        "/project",
        &find_marketplaces(&project, Some(&home)),
    );
    assert_eq!(market_names(&catalog), ["local", "this project"]);
    assert_eq!(catalog.marketplaces[0].found, Some(FoundIn::Home));
    let error = catalog.marketplaces[1].error.as_deref().unwrap();
    assert!(error.contains("home folder"), "{error}");
}

#[test]
fn a_found_catalog_that_cannot_be_read_says_why_under_where_it_was_found() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let project = base.join("project");
    write(&project, ".agents/plugins/marketplace.json", "{");
    let store = PluginStore::new(PluginLayout::under(&base.join("config")), None);

    let catalog = build_catalog(&store, "/project", &find_marketplaces(&project, None));
    assert_eq!(market_names(&catalog), ["this project"]);
    let error = catalog.marketplaces[0].error.as_deref().unwrap();
    assert!(
        error.contains(".agents/plugins/marketplace.json"),
        "{error}"
    );
    assert!(catalog.plugins.is_empty());
}

#[test]
fn a_found_catalog_with_a_reserved_name_says_it_cannot_be_used() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let checkout = base.join("claude-plugins-official");
    write(
        &checkout,
        ".claude-plugin/marketplace.json",
        r#"{"name":"claude-plugins-official","plugins":[{"name":"tool","source":"./tool"}]}"#,
    );
    let store = PluginStore::new(PluginLayout::under(&base.join("config")), None);

    let catalog = build_catalog(&store, "/project", &find_marketplaces(&checkout, None));
    assert_eq!(market_names(&catalog), ["this project"]);
    let error = catalog.marketplaces[0].error.as_deref().unwrap();
    assert!(error.contains("reserved"), "{error}");
    assert!(catalog.plugins.is_empty());
}

#[test]
fn a_resident_reload_requires_an_actual_published_registry() {
    let fixture = fixture();
    let store = &fixture.store;
    install(&fixture, "alpha@team");
    let loaded = load_enabled(store, "/project");
    std::fs::remove_file(store.layout.registry_file()).unwrap();
    // An absent registry is normal at initial startup, not on reload.
    let startup = load_enabled(store, "/project");
    assert!(startup.errors.is_empty() && startup.packages.is_empty());
    assert!(
        LoadedPlugins::reload(store, "/project")
            .unwrap_err()
            .contains("plugins.json")
    );
    assert_eq!(loaded.servers().len(), 1);
    std::fs::write(store.layout.registry_file(), "{").unwrap();
    assert!(LoadedPlugins::reload(store, "/project").is_err());
    std::fs::write(store.layout.registry_file(), "{}").unwrap();
    assert!(
        LoadedPlugins::reload(store, "/project")
            .unwrap()
            .packages
            .is_empty()
    );
}

#[test]
fn a_degraded_reload_only_withdraws_the_exact_affected_installation() {
    let fixture = fixture();
    let store = &fixture.store;
    install(&fixture, "alpha@team");
    install(&fixture, "zeta@team");
    let mut old = load_enabled(store, "/project");
    let registry = store.registry().unwrap();
    let affected = std::collections::BTreeMap::from([(
        "alpha@team".into(),
        std::sync::Arc::new(registry.plugins["alpha@team"].clone()),
    )]);
    install(&fixture, "alpha@team");
    let mut current = load_enabled(store, "/project");
    std::fs::write(store.layout.registry_file(), "{").unwrap();
    assert!(old.withdraw(&affected));
    assert_eq!(old.hooks().len(), 1);
    assert!(old.servers().is_empty());
    assert!(!current.withdraw(&affected));
    assert_eq!(current.servers().len(), 1);
    assert_eq!(current.hooks().len(), 1);
}

#[test]
fn a_new_peer_distinguishes_first_use_from_a_lost_or_malformed_registry() {
    let fixture = fixture();
    let store = &fixture.store;
    let registry = store.layout.registry_file();
    std::fs::remove_file(&registry).unwrap();
    let first = LoadedPlugins::for_chat(store, "/project", false).unwrap();
    assert!(first.errors.is_empty() && first.packages.is_empty());
    assert!(LoadedPlugins::for_chat(store, "/project", true).is_err());
    std::fs::write(&registry, "{").unwrap();
    assert!(LoadedPlugins::for_chat(store, "/project", false).is_err());
    assert!(LoadedPlugins::for_chat(store, "/project", true).is_err());
    std::fs::write(&registry, "{}").unwrap();
    assert!(
        LoadedPlugins::for_chat(store, "/project", true)
            .unwrap()
            .packages
            .is_empty()
    );
}

#[test]
fn an_unverifiable_disable_suspends_only_its_copy_until_the_current_decision_is_read() {
    let fixture = fixture();
    let store = &fixture.store;
    let id = PluginId::parse("alpha@team").unwrap();
    install(&fixture, "alpha@team");
    install(&fixture, "zeta@team");
    let mut resident = load_enabled(store, "/project");
    let expected = store.registry().unwrap().plugins[&id.key()].clone();
    store
        .set_enabled_for_install("/project", &id, false, &expected)
        .unwrap();
    // A later CLI enable does not change the install record. The TUI can't
    // prove it happened while the publication is missing. Never run a
    // possibly revoked server on the strength of that absence.
    store.set_enabled("/project", &id, true).unwrap();
    let registry = store.layout.registry_file();
    let saved = fixture.market.join("saved");
    std::fs::rename(&registry, &saved).unwrap();
    assert!(store.published_registry().is_err());
    assert!(resident.withdraw(&std::collections::BTreeMap::from([(
        id.key(),
        std::sync::Arc::new(expected)
    )])));
    assert!(resident.servers().is_empty());
    assert_eq!(resident.hooks().len(), 1);
    std::fs::rename(&saved, &registry).unwrap();
    let recovered = LoadedPlugins::reload(store, "/project").unwrap();
    assert_eq!(recovered.servers().len(), 1);
    assert_eq!(recovered.hooks().len(), 1);
}

#[test]
fn an_unreadable_enabled_package_cannot_start_a_partial_peer() {
    let fixture = fixture();
    install(&fixture, "alpha@team");
    install(&fixture, "zeta@team");
    let store = &fixture.store;
    let root = fixture.market.join("plugins/zeta");
    let aside = fixture.market.join("aside");
    std::fs::rename(&root, &aside).unwrap();
    let startup = load_enabled(store, "/project");
    assert_eq!(
        startup.servers().len(),
        1,
        "standalone startup still degrades"
    );
    assert_eq!(startup.errors.len(), 1);
    for known_store in [false, true] {
        let error = LoadedPlugins::for_chat(store, "/project", known_store)
            .expect_err("a peer would miss its hook even with a readable registry");
        assert!(error.contains("zeta@team"), "{error}");
    }
    std::fs::rename(aside, root).unwrap();
    let ready = LoadedPlugins::for_chat(store, "/project", true).unwrap();
    assert_eq!(ready.hooks().len(), 1);
    assert_eq!(ready.servers().len(), 1);
}

#[test]
fn invalid_manifest_content_is_a_settled_package_error_not_a_retry() {
    let fixture = fixture();
    install(&fixture, "alpha@team");
    install(&fixture, "zeta@team");
    let store = &fixture.store;
    let path = fixture
        .market
        .join("plugins/alpha/.claude-plugin/plugin.json");
    for body in [b"{".as_slice(), b"\xff", b"[]"] {
        std::fs::write(&path, body).unwrap();
        let ready = LoadedPlugins::for_chat(store, "/project", true).unwrap();
        assert_eq!(ready.hooks().len(), 1);
        assert!(ready.servers().is_empty());
        assert_eq!(ready.errors.len(), 1);
        assert!(ready.errors[0].starts_with("alpha@team:"));
    }
}

#[test]
fn a_malformed_catalog_is_the_settled_error_of_a_plugin_that_needs_its_entry() {
    let fixture = fixture();
    // beta has no manifest of its own; zeta never needs its entry.
    install(&fixture, "beta@team");
    install(&fixture, "zeta@team");
    let store = &fixture.store;
    write(
        &fixture.market,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","plugins":[}"#,
    );
    let snapshot = PluginRefresh::read(store, "/project").unwrap();
    assert!(
        !snapshot.needs_retry(),
        "a catalog to correct was retried as unreadable"
    );
    let ready = LoadedPlugins::for_chat(store, "/project", true).unwrap();
    assert_eq!(ready.hooks().len(), 1, "zeta still loads");
    assert_eq!(ready.errors.len(), 1);
    assert!(
        ready.errors[0].starts_with("beta@team: `.claude-plugin/marketplace.json`:"),
        "{:?}",
        ready.errors
    );
}

#[test]
fn a_catalog_that_cannot_be_read_now_is_retried_and_named() {
    let fixture = fixture();
    install(&fixture, "beta@team");
    let store = &fixture.store;
    let catalog = fixture.market.join(".claude-plugin/marketplace.json");
    let aside = fixture.market.join("aside.json");
    std::fs::rename(&catalog, &aside).unwrap();
    assert!(
        PluginRefresh::read(store, "/project")
            .unwrap()
            .needs_retry()
    );
    let error = LoadedPlugins::for_chat(store, "/project", true).unwrap_err();
    assert!(error.contains("marketplace.json"), "{error}");
    std::fs::rename(&aside, &catalog).unwrap();
    assert!(
        !PluginRefresh::read(store, "/project")
            .unwrap()
            .needs_retry()
    );
}

#[test]
fn a_reload_cannot_acknowledge_a_temporarily_unreadable_package() {
    let fixture = fixture();
    let store = &fixture.store;
    install(&fixture, "zeta@team");
    install(&fixture, "alpha@team");
    let zeta = fixture.market.join("plugins/zeta");
    let aside = fixture.market.join("aside");
    std::fs::rename(&zeta, &aside).unwrap();
    let reloaded = LoadedPlugins::reload(store, "/project");
    assert!(
        reloaded.is_err(),
        "an incomplete read consumed the pending job"
    );
    let id = PluginId::parse("alpha@team").unwrap();
    store.set_enabled("/project", &id, false).unwrap();
    std::fs::rename(aside, zeta).unwrap();
    let repaired = LoadedPlugins::reload(store, "/project").unwrap();
    assert_eq!(repaired.hooks().len(), 1);
    assert!(repaired.servers().is_empty());
}

#[test]
fn a_missing_managed_manifest_is_not_a_successful_reload() {
    let fixture = fixture();
    let store = &fixture.store;
    let id = PluginId::parse("guard@demo").unwrap();
    let root = store.layout.installed_dir(&id);
    std::fs::create_dir_all(&root).unwrap();
    store
        .record(|r| {
            r.plugins.insert(id.key(), Default::default());
        })
        .unwrap();
    assert!(
        LoadedPlugins::reload(store, "/project").is_err(),
        "accepted a managed copy before its manifest was available"
    );
    write(&root, ".claude-plugin/plugin.json", r#"{"name":"guard"}"#);
    assert_eq!(
        LoadedPlugins::reload(store, "/project")
            .unwrap()
            .packages
            .len(),
        1
    );
    store.uninstall(&id).unwrap();
    assert!(
        LoadedPlugins::reload(store, "/project")
            .unwrap()
            .packages
            .is_empty()
    );
}

#[test]
fn a_partial_reload_keeps_only_the_residents_own_unchanged_copy() {
    let fixture = fixture();
    let store = &fixture.store;
    install(&fixture, "alpha@team");
    let old = load_enabled(store, "/project");
    install(&fixture, "zeta@team");
    let root = fixture.market.join("plugins/alpha");
    let aside = fixture.market.join("aside");
    std::fs::rename(&root, &aside).unwrap();
    let snapshot = PluginRefresh::read(store, "/project").unwrap();
    assert!(snapshot.needs_retry());
    let other = snapshot.clone().for_resident(&LoadedPlugins::default());
    assert!(
        other.servers().is_empty(),
        "a sibling cannot borrow an absent package"
    );
    let partial = snapshot.for_resident(&old);
    assert_eq!(partial.hooks().len(), 1, "the healthy plugin can load");
    assert_eq!(
        partial.servers(),
        old.servers(),
        "a transient read withdrew a resident server"
    );
    let id = PluginId::parse("alpha@team").unwrap();
    store.set_enabled("/project", &id, false).unwrap();
    let disabled = PluginRefresh::read(store, "/project").unwrap();
    assert!(!disabled.needs_retry());
    assert!(disabled.for_resident(&old).servers().is_empty());
    store.set_enabled("/project", &id, true).unwrap();
    store
        .record(|r| {
            r.plugins.get_mut(&id.key()).unwrap().install_id = Some("replacement".into());
        })
        .unwrap();
    let replaced = PluginRefresh::read(store, "/project").unwrap();
    assert!(replaced.needs_retry());
    assert!(replaced.for_resident(&old).servers().is_empty());
    store.uninstall(&id).unwrap();
    let removed = PluginRefresh::read(store, "/project").unwrap();
    assert!(!removed.needs_retry());
    assert!(removed.for_resident(&old).servers().is_empty());
}

#[test]
fn a_cached_package_keeps_registry_order_when_names_share_a_prefix() {
    let fixture = fixture();
    let store = &fixture.store;
    let root = store.layout.installed_root().join("team");
    for name in ["tool", "tool-extra"] {
        write(
            &root,
            &format!("{name}/.claude-plugin/plugin.json"),
            &format!(r#"{{"name":"{name}"}}"#),
        );
        store
            .record(|r| {
                r.plugins.insert(format!("{name}@team"), Default::default());
            })
            .unwrap();
    }
    let original = load_enabled(store, "/project");
    std::fs::rename(root.join("tool-extra"), root.join("aside")).unwrap();
    let restored = PluginRefresh::read(store, "/project")
        .unwrap()
        .for_resident(&original);
    let ids = |plugins: &LoadedPlugins| {
        plugins
            .packages
            .iter()
            .map(|p| p.id.key())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(&restored),
        ids(&original),
        "partial reads must not reorder hook layers"
    );
}

#[test]
fn a_rejected_root_manifest_is_not_a_missing_package() {
    let fixture = fixture();
    let store = &fixture.store;
    let id = PluginId::parse("guard@demo").unwrap();
    let root = store.layout.installed_dir(&id);
    store
        .record(|r| {
            r.plugins.insert(id.key(), Default::default());
        })
        .unwrap();
    for body in [
        r#"{"$schema":"https://agent-plugins.org/schemas/9.0.0/plugin.schema.json"}"#,
        "{",
        "[]",
    ] {
        write(&root, "plugin.json", body);
        let snapshot = PluginRefresh::read(store, "/project").unwrap();
        assert!(
            !snapshot.needs_retry(),
            "rejected contents scheduled a retry: {body}"
        );
        assert!(
            snapshot
                .for_resident(&LoadedPlugins::default())
                .packages
                .is_empty()
        );
    }
}
