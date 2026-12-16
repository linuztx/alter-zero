//! The store: marketplaces added from a directory and from git, plugins
//! installed, updated, toggled and removed (`docs/extensions/plugins.md` *Installing*).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::stream::CancelToken;

use super::super::id::PluginId;
use super::super::layout::PluginLayout;
use super::super::registry::{InstalledRecord, MarketplaceSource, Registry};
use super::super::store::*;

fn write(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Make `dir` a repository with everything in it committed; its HEAD.
fn commit(dir: &Path, message: &str) -> String {
    if !dir.join(".git").exists() {
        git(dir, &["init", "-q", "-b", "main"]);
    }
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", message]);
    git(dir, &["rev-parse", "HEAD"])
}

/// Git's file transport takes an absolute file URL, not Windows' verbatim
/// filesystem spelling. The same URL can go in a catalog without JSON escapes.
fn file_url(dir: &Path) -> String {
    url::Url::from_file_path(dir)
        .expect("an absolute repository directory")
        .into()
}

fn skill_md(name: &str) -> String {
    format!("---\nname: {name}\ndescription: The {name} skill.\n---\n\nDo {name}.\n")
}

/// A config home with a store under it, beside a scratch area for sources.
struct Fixture {
    _tmp: tempfile::TempDir,
    base: PathBuf,
    store: PluginStore,
    cancel: CancelToken,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let store = PluginStore::new(PluginLayout::under(&base.join("config")), None);
        Self {
            _tmp: tmp,
            base,
            store,
            cancel: CancelToken::new(),
        }
    }

    /// A directory for a source to be written into.
    fn dir(&self, name: &str) -> PathBuf {
        let dir = self.base.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn add_local(&self, dir: &Path) -> AddedMarketplace {
        self.store
            .add_marketplace(
                &MarketplaceSource::Local {
                    path: dir.display().to_string(),
                },
                &self.cancel,
                100,
            )
            .unwrap()
    }

    /// Commit `dir` and add it as a git marketplace — whose plugins are
    /// copied into the tree, where a directory's load in place.
    fn add_git(&self, dir: &Path) -> AddedMarketplace {
        commit(dir, "marketplace");
        self.store
            .add_marketplace(
                &MarketplaceSource::Git {
                    url: file_url(dir),
                    ref_name: None,
                },
                &self.cancel,
                100,
            )
            .unwrap()
    }

    fn installed_folders(&self) -> usize {
        self.store
            .layout
            .installed_root()
            .read_dir()
            .unwrap()
            .count()
    }

    fn install(&self, key: &str) -> Result<InstalledPlugin, String> {
        self.store
            .install(&PluginId::parse(key).unwrap(), &self.cancel, 200)
    }

    fn assert_installed(&self, mut package: crate::plugins::PluginPackage) {
        // A bare read checks the files; check the commit stamp separately.
        assert_eq!(
            package.installation.take().as_deref(),
            Some(&self.store.registry().unwrap().plugins[&package.id.key()])
        );
        assert_eq!(self.store.installed_package(&package.id).unwrap(), package);
    }

    // Only staging uses this snapshot. The commit must still read the real file.
    fn install_from(&self, snapshot: &Registry, key: &str) -> Result<InstalledPlugin, String> {
        self.store
            .install_from(
                snapshot,
                &PluginId::parse(key).unwrap(),
                &[],
                &self.cancel,
                200,
            )
            .map(|(installed, _)| installed)
    }
}

/// A marketplace directory listing `formatter` (with its own manifest) and
/// `bare` (none: its entry is its manifest).
fn team_marketplace(fixture: &Fixture) -> PathBuf {
    let market = fixture.dir("team-plugins");
    write(
        &market,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","owner":{"name":"Team"},"plugins":[
            {"name":"formatter","source":"./plugins/formatter","description":"Formats."},
            {"name":"bare","source":"./plugins/bare","description":"No manifest.","version":"0.9.0",
             "author":{"name":"Team"}},
            {"name":"remote-only","source":{"source":"npm","package":"@team/x"}}]}"#,
    );
    write(
        &market,
        "plugins/formatter/.claude-plugin/plugin.json",
        r#"{"name":"formatter","version":"1.0.0"}"#,
    );
    write(
        &market,
        "plugins/formatter/skills/format/SKILL.md",
        &skill_md("format"),
    );
    write(
        &market,
        "plugins/formatter/hooks/hooks.json",
        r#"{"hooks":{"PostToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"fmt"}]}]}}"#,
    );
    write(&market, "plugins/bare/commands/hello.md", "Say hello.");
    market
}

// ===== a local marketplace =====

#[test]
fn a_directory_is_added_in_place_under_its_catalogs_name() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    let added = fixture.add_local(&market);
    assert_eq!(
        added,
        AddedMarketplace {
            name: "team".to_string(),
            already: false,
            plugins: 3,
            cleanup_warning: None,
        }
    );
    let registry = fixture.store.registry().unwrap();
    let record = &registry.marketplaces["team"];
    assert_eq!(
        record.source,
        MarketplaceSource::Local {
            path: market.display().to_string()
        }
    );
    assert_eq!(record.updated_at, Some(100));
    // Read in place: nothing is copied.
    assert!(!fixture.store.layout.marketplace_dir("team").exists());
    assert_eq!(fixture.store.marketplace_root("team", record), market);

    // The same source again is no error and no second entry.
    assert!(fixture.add_local(&market).already);
    assert_eq!(fixture.store.registry().unwrap().marketplaces.len(), 1);
}

#[test]
fn a_name_already_taken_by_another_source_is_refused() {
    let fixture = Fixture::new();
    fixture.add_local(&team_marketplace(&fixture));
    let impostor = fixture.dir("impostor");
    write(
        &impostor,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","plugins":[]}"#,
    );
    let err = fixture
        .store
        .add_marketplace(
            &MarketplaceSource::Local {
                path: impostor.display().to_string(),
            },
            &fixture.cancel,
            1,
        )
        .unwrap_err();
    assert!(err.contains("already added"), "{err}");
}

#[test]
fn a_directory_that_is_no_marketplace_is_refused() {
    let fixture = Fixture::new();
    let empty = fixture.dir("empty");
    let err = fixture
        .store
        .add_marketplace(
            &MarketplaceSource::Local {
                path: empty.display().to_string(),
            },
            &fixture.cancel,
            1,
        )
        .unwrap_err();
    assert!(err.contains("not a marketplace"), "{err}");
    assert!(fixture.store.registry().unwrap().marketplaces.is_empty());
}

#[test]
fn installing_copies_the_plugin_and_records_it() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let installed = fixture.install("formatter@team").unwrap();
    assert!(!installed.replaced);
    let id = PluginId::parse("formatter@team").unwrap();
    let registry = fixture.store.registry().unwrap();
    let dest = fixture.store.plugin_root(&id, &registry.plugins[&id.key()]);
    assert_eq!(installed.package.root, dest.canonicalize().unwrap());
    assert_eq!(fixture.store.layout.plugin_of(&dest), Some(id.clone()));
    assert!(dest.join("skills/format/SKILL.md").is_file());
    assert!(
        fixture.store.layout.data_dir(&id).is_dir(),
        "its data directory is made"
    );
    let names: Vec<&str> = installed
        .package
        .components
        .skills
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["formatter:format"]);
    assert_eq!(installed.package.components.hooks.len(), 1);

    let record = &registry.plugins["formatter@team"];
    assert_eq!(record.version.as_deref(), Some("1.0.0"));
    assert_eq!(record.installed_at, Some(200));
    assert!(record.digest.is_some());
    assert!(registry.is_enabled("/anywhere", "formatter@team"));
}

#[test]
fn a_plugin_with_no_manifest_keeps_its_entry_as_one() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let installed = fixture.install("bare@team").unwrap();
    let manifest = &installed.package.manifest;
    assert_eq!(manifest.name, "bare");
    assert_eq!(manifest.version.as_deref(), Some("0.9.0"));
    assert_eq!(manifest.description.as_deref(), Some("No manifest."));
    assert_eq!(manifest.author.as_deref(), Some("Team"));
    let dest = &installed.package.root;
    assert!(
        dest.join(".claude-plugin/plugin.json").is_file(),
        "written into the copy"
    );
    let names: Vec<&str> = installed
        .package
        .components
        .skills
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["bare:hello"]);
    // The source itself is never written to.
    assert!(
        !fixture
            .base
            .join("team-plugins/plugins/bare/.claude-plugin")
            .exists()
    );
}

#[test]
fn a_plugin_that_cannot_be_installed_says_why_and_leaves_nothing() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    write(
        &market,
        "plugins/broken/plugin.json",
        r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json","name":"Not Valid"}"#,
    );
    write(
        &market,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","plugins":[{"name":"broken","source":"./plugins/broken"},
            {"name":"remote-only","source":{"source":"npm","package":"@team/x"}}]}"#,
    );
    fixture.add_local(&market);
    assert!(
        fixture
            .install("broken@team")
            .unwrap_err()
            .contains("Not Valid")
    );
    assert!(
        fixture
            .install("remote-only@team")
            .unwrap_err()
            .contains("npm")
    );
    assert!(
        fixture
            .install("missing@team")
            .unwrap_err()
            .contains("lists no plugin")
    );
    assert!(
        fixture
            .install("x@nowhere")
            .unwrap_err()
            .contains("no marketplace")
    );
    assert!(fixture.store.registry().unwrap().plugins.is_empty());
    assert!(!fixture.store.layout.installed_root().exists());
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_plugin_is_not_copied() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    let secret = fixture.dir("secret");
    write(&secret, "key", "do not copy");
    std::os::unix::fs::symlink(secret.join("key"), market.join("plugins/formatter/leak")).unwrap();
    // A relative link, as a repository holds one.
    std::os::unix::fs::symlink("skills", market.join("plugins/formatter/skills-alias")).unwrap();
    fixture.add_git(&market);
    let installed = fixture.install("formatter@team").unwrap();
    let dest = &installed.package.root;
    assert!(!dest.join("leak").exists());
    assert_eq!(installed.notes.len(), 1, "{:?}", installed.notes);
    // A link inside the plugin is copied as what it points at.
    assert!(dest.join("skills-alias/format/SKILL.md").is_file());
}

#[test]
fn managed_copy_never_redirects_a_resident_hook_server_or_skill() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    write(&market, "plugins/formatter/run", "first");
    write(
        &market,
        "plugins/formatter/.mcp.json",
        r#"{"mcpServers":{"probe":{"command":"${PLUGIN_ROOT}/run"}}}"#,
    );
    fixture.add_git(&market);
    let store = &fixture.store;
    let id = PluginId::parse("formatter@team").unwrap();
    fixture.install(&id.key()).unwrap();
    let old = crate::plugins::load_enabled(store, "/project");
    let first = &old.packages[0];
    let selected = old.hooks()[0]
        .file
        .select(crate::hooks::HookEvent::PostToolUse, Some("Write"));
    let (_, hook_root) = selected.handlers[0]
        .env
        .iter()
        .find(|(key, _)| key == "PLUGIN_ROOT")
        .unwrap();
    let old_path = Path::new(hook_root).join("run");
    assert_eq!(std::fs::read_to_string(&old_path).unwrap(), "first");
    write(
        &store.layout.marketplace_dir("team"),
        "plugins/formatter/run",
        "second",
    );
    let second = fixture.install(&id.key()).unwrap().package;
    assert!(
        !old_path.exists(),
        "old PLUGIN_ROOT now runs the new script"
    );
    assert_eq!(
        std::fs::read_to_string(second.root.join("run")).unwrap(),
        "second"
    );
    let next = crate::plugins::load_enabled(store, "/project");
    assert_ne!(old.hooks()[0].source, next.hooks()[0].source);
    assert_ne!(old.servers()[0].source, next.servers()[0].source);
    assert_ne!(
        old.servers()[0].server.config,
        next.servers()[0].server.config
    );
    assert_ne!(old.skills()[0].path, next.skills()[0].path);
    assert_eq!(first.data, second.data);
    assert_eq!(store.layout.plugin_of(&second.root), Some(id.clone()));
    store.uninstall(&id).unwrap();
    let third = fixture.install(&id.key()).unwrap().package;
    assert!(!second.root.exists());
    assert_ne!(third.root, first.root);
    store.remove_marketplace("team").unwrap();
    assert!(!third.root.exists());
}

// The previous reader kept these fields only. In particular a project
// toggle serialized neither install_id nor the marketplace's addition_id.
#[derive(serde::Deserialize, serde::Serialize)]
struct LegacyRegistry {
    marketplaces: std::collections::BTreeMap<String, LegacyMarketplace>,
    plugins: std::collections::BTreeMap<String, LegacyInstall>,
    projects: std::collections::BTreeMap<String, crate::plugins::ProjectPlugins>,
}

#[derive(serde::Deserialize, serde::Serialize)]
struct LegacyMarketplace {
    source: MarketplaceSource,
    revision: Option<String>,
    updated_at: Option<i64>,
}

#[derive(serde::Deserialize, serde::Serialize)]
struct LegacyInstall {
    version: Option<String>,
    revision: Option<String>,
    installed_at: Option<i64>,
    digest: Option<String>,
    root: Option<String>,
    offered: Option<String>,
}

#[test]
fn rollback_loads_a_copy_and_an_unrelated_legacy_enable_preserves_it() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let store = &fixture.store;
    let id = PluginId::parse("formatter@team").unwrap();
    let other = PluginId::parse("bare@team").unwrap();
    let first = fixture.install(&id.key()).unwrap().package;
    fixture.install(&other.key()).unwrap();
    store.set_enabled("/here", &other, false).unwrap();
    store.set_enabled("/there", &id, false).unwrap();
    let before = store.registry().unwrap();
    let file = store.layout.registry_file();
    let mut old: LegacyRegistry = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    // The old loader knows only root or the original, fixed location.
    let root = old.plugins[&id.key()]
        .root
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| store.layout.installed_dir(&id));
    let loaded = crate::plugins::read_plugin(&id, &root, &first.data, None).unwrap();
    assert_eq!(loaded.root, first.root);
    assert_eq!(loaded.components.skills[0].name, "formatter:format");
    assert!(root.is_absolute());
    assert!(!store.layout.installed_dir(&id).is_symlink());
    old.projects.remove("/here"); // enable bare, the only plugin off here
    std::fs::write(&file, serde_json::to_vec(&old).unwrap()).unwrap();

    let after = store.published_registry().unwrap();
    assert_eq!(after.plugins, before.plugins);
    assert!(after.is_enabled("/here", &other.key()));
    assert!(!after.is_enabled("/there", &id.key()));
    let expected = &before.plugins[&id.key()];
    assert!(expected.root.is_none());
    let loaded = crate::plugins::load_enabled(store, "/here");
    let package = loaded.packages.iter().find(|p| p.id == id).unwrap();
    assert_eq!(package.root, first.root);
    assert_eq!(package.installation.as_deref(), Some(expected));
    write(
        &store.layout.marketplace_dir("team"),
        "plugins/formatter/new",
        "changed",
    );
    let catalog = crate::plugins::build_catalog(store, "/here", &[]);
    let row = catalog.plugins.iter().find(|p| p.id == id).unwrap();
    let state = row.installed.as_ref().unwrap();
    assert!(!state.in_place && state.update);
    assert_eq!(state.record.as_ref(), expected);

    let updated = fixture.install(&id.key()).unwrap().package;
    assert_ne!(updated.root, first.root);
    assert!(!first.root.exists());
    assert!(!store.registry().unwrap().is_enabled("/there", &id.key()));
    store.remove_marketplace("team").unwrap();
    assert!(!updated.root.exists());
    assert_eq!(fixture.installed_folders(), 0);
}

#[test]
fn rollback_recovers_only_an_idless_exact_copy_in_this_store() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let id = PluginId::parse("p@m").unwrap();
    let copy = "copy-0123456789abcdef0123456789abcdef";
    let installed = store.layout.installed_root();
    let own = installed.join(format!("m@{copy}")).join("p");
    let external = fixture.base.join("elsewhere/installed");
    for (path, install_id) in [
        (external.join(format!("m@{copy}/p")), None),
        (installed.join(format!("other@{copy}/p")), None),
        (installed.join(format!("m@{copy}/other")), None),
        (installed.join("m@copy-bad/p"), None),
        (store.layout.installed_dir(&id), None),
        (own.clone(), Some("legacy")),
    ] {
        write(&path, "mine", "do not remove");
        let record = InstalledRecord {
            root: Some(path.display().to_string()),
            install_id: install_id.map(str::to_owned),
            ..Default::default()
        };
        store
            .record(|r| {
                r.plugins.insert(id.key(), record.clone());
            })
            .unwrap();
        assert_eq!(store.registry().unwrap().plugins[&id.key()], record);
        store.uninstall(&id).unwrap();
        assert!(path.join("mine").is_file(), "removed {}", path.display());
    }
    // Exercise the spelling check without passing a `/.` component to
    // the filesystem (a Windows verbatim path does not normalize it).
    let alias = format!("{}/.", own.display());
    store
        .record(|r| {
            r.plugins.insert(
                id.key(),
                InstalledRecord {
                    root: Some(alias.clone()),
                    ..Default::default()
                },
            );
        })
        .unwrap();
    assert_eq!(
        store.registry().unwrap().plugins[&id.key()].root,
        Some(alias)
    );
    store.uninstall(&id).unwrap();
    assert!(own.join("mine").is_file());
    let exact = installed
        .join("m@copy-11111111111111111111111111111111")
        .join("p");
    write(&exact, "file", "managed");
    let disk = serde_json::json!({"plugins":{"p@m":{"root":exact}}});
    std::fs::write(store.layout.registry_file(), disk.to_string()).unwrap();
    let recovered = store.registry().unwrap();
    assert_eq!(recovered.plugins[&id.key()].root, None);
    assert_eq!(store.plugin_root(&id, &recovered.plugins[&id.key()]), exact);
    store.uninstall(&id).unwrap();
    assert!(!exact.exists());
}

#[test]
fn rollback_upgrades_id_only_records_and_rebases_a_moved_store() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let id = PluginId::parse("p@m").unwrap();
    let copy = "copy-0123456789abcdef0123456789abcdef";
    let root = store.layout.managed_dir(&id, Some(copy));
    write(&root, ".claude-plugin/plugin.json", r#"{"name":"p"}"#);
    let file = store.layout.registry_file();
    let disk = serde_json::json!({"plugins":{"p@m":{"install_id":copy}}});
    std::fs::write(&file, disk.to_string()).unwrap();
    let current = store.registry().unwrap();
    assert_eq!(store.installed_package(&id).unwrap().root, root);
    assert_eq!(store.record(|_| {}).unwrap(), current);
    let encoded = Registry::parse(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        encoded.plugins[&id.key()].root.as_deref().map(Path::new),
        Some(root.as_path())
    );

    let moved = fixture.base.join("moved");
    std::fs::rename(fixture.base.join("config"), &moved).unwrap();
    write(&root, "mine", "not this store anymore");
    let relocated = PluginStore::new(PluginLayout::under(&moved), None);
    let new_root = relocated.layout.managed_dir(&id, Some(copy));
    assert_eq!(relocated.registry().unwrap(), current);
    assert_eq!(relocated.installed_package(&id).unwrap().root, new_root);
    relocated.set_enabled("/p", &id, false).unwrap();
    let disk = std::fs::read_to_string(relocated.layout.registry_file()).unwrap();
    let repaired = Registry::parse(&disk).unwrap();
    assert_eq!(
        repaired.plugins[&id.key()].root.as_deref().map(Path::new),
        Some(new_root.as_path())
    );
    relocated.uninstall(&id).unwrap();
    assert!(!new_root.exists());
    assert!(root.join("mine").is_file());
}

#[test]
fn managed_copy_updates_a_legacy_record_without_reusing_its_root() {
    for install_id in [None, Some("a".repeat(32))] {
        let fixture = Fixture::new();
        fixture.add_git(&team_marketplace(&fixture));
        let store = &fixture.store;
        let id = PluginId::parse("formatter@team").unwrap();
        let legacy = store.layout.installed_dir(&id);
        write(
            &legacy,
            ".claude-plugin/plugin.json",
            r#"{"name":"formatter"}"#,
        );
        store
            .record(|r| {
                r.plugins.insert(
                    id.key(),
                    InstalledRecord {
                        install_id,
                        ..Default::default()
                    },
                );
            })
            .unwrap();
        assert_eq!(store.installed_package(&id).unwrap().root, legacy);
        let current = fixture.install(&id.key()).unwrap().package;
        assert!(!legacy.exists(), "reused the old approval path");
        let root = current.root.clone();
        fixture.assert_installed(current);
        store.uninstall(&id).unwrap();
        assert!(!root.exists());
    }
}

#[test]
fn an_update_replaces_the_copy_and_keeps_the_data() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_git(&market);
    fixture.install("formatter@team").unwrap();
    let id = PluginId::parse("formatter@team").unwrap();
    write(&fixture.store.layout.data_dir(&id), "cache.db", "state");
    let checkout = fixture.store.layout.marketplace_dir("team");
    let offered = |fixture: &Fixture| {
        let registry = fixture.store.registry().unwrap();
        let catalog = read_catalog(&checkout).unwrap();
        let entry = catalog
            .plugins
            .iter()
            .find(|e| e.name == "formatter")
            .unwrap()
            .clone();
        update_available(&registry.plugins["formatter@team"], &entry, &checkout)
    };
    assert!(!offered(&fixture));

    // The marketplace's copy changes without a version bump.
    write(
        &market,
        "plugins/formatter/skills/lint/SKILL.md",
        &skill_md("lint"),
    );
    commit(&market, "lint");
    fixture
        .store
        .update_marketplace("team", &fixture.cancel, 300)
        .unwrap();
    assert!(offered(&fixture));
    let updated = fixture.install("formatter@team").unwrap();
    assert!(updated.replaced);
    let names: Vec<&str> = updated
        .package
        .components
        .skills
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["formatter:format", "formatter:lint"]);
    assert_eq!(
        std::fs::read_to_string(fixture.store.layout.data_dir(&id).join("cache.db")).unwrap(),
        "state"
    );
}

#[test]
fn a_plugin_is_turned_off_for_one_directory() {
    let fixture = Fixture::new();
    fixture.add_local(&team_marketplace(&fixture));
    let id = PluginId::parse("formatter@team").unwrap();
    assert!(
        fixture
            .store
            .set_enabled("/p", &id, false)
            .unwrap_err()
            .contains("not installed")
    );
    fixture.install("formatter@team").unwrap();
    fixture.store.set_enabled("/p", &id, false).unwrap();
    let registry = fixture.store.registry().unwrap();
    assert!(!registry.is_enabled("/p", "formatter@team"));
    assert!(registry.is_enabled("/q", "formatter@team"));
}

#[test]
fn install_for_record_returns_its_own_commit_even_if_replaced_during_cleanup() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let store = &fixture.store;
    let id = PluginId::parse("formatter@team").unwrap();
    fixture.install(&id.key()).unwrap();
    let shown = store.registry().unwrap();

    // Retirement runs after unlocking but before returning to the caller.
    let sibling = store.clone();
    let target = id.clone();
    let (send, recv) = std::sync::mpsc::channel();
    BEFORE_RETIRED_DELETE.set(Some(Box::new(move || {
        let committed = sibling.registry().unwrap();
        send.send(committed.plugins[&target.key()].clone()).unwrap();
        sibling.install(&target, &CancelToken::new(), 200).unwrap();
    })));
    let (installed, _) = store
        .install_for_record(
            &id,
            shown.plugins.get(&id.key()),
            &shown.marketplaces["team"],
            None,
            &fixture.cancel,
            200,
        )
        .unwrap();
    let committed = recv.try_recv().unwrap();
    assert_ne!(committed, store.registry().unwrap().plugins[&id.key()]);
    assert_eq!(installed.package.root, store.plugin_root(&id, &committed));
    assert_eq!(installed.package.installation.as_deref(), Some(&committed));
}

#[test]
fn a_queued_project_toggle_cannot_change_another_install_of_the_same_id() {
    let fixture = Fixture::new();
    fixture.add_local(&team_marketplace(&fixture));
    fixture.install("formatter@team").unwrap();
    let id = PluginId::parse("formatter@team").unwrap();
    let store = &fixture.store;
    for enabled in [false, true] {
        let before = store.registry().unwrap();
        let displayed = &before.plugins[&id.key()];
        assert_ne!(before.is_enabled("/p", &id.key()), enabled);
        // A sibling commits the replacement after the key, before this worker.
        let current = store
            .record(|registry| {
                registry.plugins.get_mut(&id.key()).unwrap().installed_at =
                    Some(displayed.installed_at.unwrap() + 1);
            })
            .unwrap();
        let stale = store.set_enabled_for_install("/p", &id, enabled, displayed);
        assert!(stale.unwrap_err().contains("changed"));
        assert_eq!(store.registry().unwrap(), current);
        // A fresh choice for that same id is still accepted.
        store
            .set_enabled_for_install("/p", &id, enabled, &current.plugins[&id.key()])
            .unwrap();
        assert_eq!(
            store.registry().unwrap().is_enabled("/p", &id.key()),
            enabled
        );
    }
}

#[test]
fn a_queued_toggle_rejects_an_in_place_reinstall_in_the_same_second() {
    let fixture = Fixture::new();
    let root = team_marketplace(&fixture);
    fixture.add_local(&root);
    let id = PluginId::parse("formatter@team").unwrap();
    let store = &fixture.store;
    fixture.install(&id.key()).unwrap();
    let first = store.registry().unwrap();
    store.uninstall(&id).unwrap();
    write(
        &root,
        "plugins/formatter/commands/new.md",
        "Another command.",
    );
    fixture.install(&id.key()).unwrap();
    let second = store.registry().unwrap();
    let displayed = &first.plugins[&id.key()];
    assert_eq!(
        displayed.installed_at,
        second.plugins[&id.key()].installed_at
    );
    assert!(displayed.digest.is_none());
    assert!(
        store
            .set_enabled_for_install("/p", &id, false, displayed)
            .is_err()
    );
    assert_eq!(store.registry().unwrap(), second);
    fixture.install(&id.key()).unwrap();
    assert_ne!(
        store.registry().unwrap(),
        second,
        "an update is a new copy too"
    );
}

#[test]
fn a_queued_uninstall_cannot_delete_a_successors_package_or_data() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let id = PluginId::parse("formatter@team").unwrap();
    let store = &fixture.store;
    fixture.install(&id.key()).unwrap();
    let shown = store.registry().unwrap();
    let replacement = store.install(&id, &fixture.cancel, 300).unwrap().package;
    let current = store.registry().unwrap();
    assert_ne!(shown, current);
    let data = store.layout.data_dir(&id);
    write(&data, "state", "still in use");
    let result = store.uninstall_for_install(&id, &shown.plugins[&id.key()]);
    assert!(result.unwrap_err().contains("changed"));
    assert_eq!(store.registry().unwrap(), current);
    fixture.assert_installed(replacement);
    assert_eq!(
        std::fs::read_to_string(data.join("state")).unwrap(),
        "still in use"
    );
}

#[test]
fn a_queued_marketplace_removal_requires_the_exact_members_shown() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_local(&market);
    let store = &fixture.store;
    let id = PluginId::parse("formatter@team").unwrap();
    fixture.install(&id.key()).unwrap();
    let data = store.layout.data_dir(&id);
    write(&data, "state", "keep");
    for replace in [false, true] {
        let stale = store.registry().unwrap();
        if replace {
            store.install(&id, &fixture.cancel, 300).unwrap();
        } else {
            fixture.install("bare@team").unwrap();
        }
        let current = store.registry().unwrap();
        assert_ne!(stale, current);
        let members = stale
            .plugins
            .into_iter()
            .map(|(key, record)| (key, std::sync::Arc::new(record)))
            .collect();
        let result =
            store.remove_marketplace_for_records("team", &stale.marketplaces["team"], &members);
        assert!(result.unwrap_err().contains("changed"));
        assert_eq!(store.registry().unwrap(), current);
        assert_eq!(std::fs::read_to_string(data.join("state")).unwrap(), "keep");
    }
}

#[test]
fn a_queued_marketplace_action_rejects_a_same_source_replacement() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_git(&market);
    let store = &fixture.store;
    let first = store.registry().unwrap();
    store.remove_marketplace("team").unwrap();
    store
        .add_marketplace(&first.marketplaces["team"].source, &fixture.cancel, 100)
        .unwrap();
    let current = store.registry().unwrap();
    assert!(
        store
            .update_marketplace_for_record(
                "team",
                &first.marketplaces["team"],
                &fixture.cancel,
                400
            )
            .is_err()
    );
    assert!(
        store
            .update_marketplace_from(&first, "team", &fixture.cancel, 400)
            .is_err()
    );
    let result = store.remove_marketplace_for_records(
        "team",
        &first.marketplaces["team"],
        &Default::default(),
    );
    assert!(result.unwrap_err().contains("changed"));
    assert_eq!(store.registry().unwrap(), current);
}

#[test]
fn a_queued_install_cannot_overwrite_an_unseen_copy_or_resurrect_an_uninstall() {
    let fixture = Fixture::new();
    fixture.add_local(&team_marketplace(&fixture));
    let store = &fixture.store;
    let id = PluginId::parse("formatter@team").unwrap();
    let uninstalled = store.registry().unwrap();
    fixture.install(&id.key()).unwrap();
    let installed = store.registry().unwrap();
    assert!(
        store
            .install_for_record(
                &id,
                None,
                &uninstalled.marketplaces["team"],
                None,
                &fixture.cancel,
                300
            )
            .is_err()
    );
    assert_eq!(store.registry().unwrap(), installed);
    store.uninstall(&id).unwrap();
    assert!(
        store
            .install_for_record(
                &id,
                Some(&installed.plugins[&id.key()]),
                &installed.marketplaces["team"],
                None,
                &fixture.cancel,
                400
            )
            .is_err()
    );
    assert_eq!(store.registry().unwrap(), uninstalled);
}

#[test]
fn plugin_commit_excludes_other_processes_but_not_other_stores() {
    // A second process cannot see a registry and package tree halfway
    // through the first one's commit. Never wait for the parent here.
    const CHILD: &str = "PLUGIN_COMMIT_TEST_CHILD";
    if let Some(root) = std::env::var_os(CHILD) {
        let reader = PluginStore::new(PluginLayout::under(Path::new(&root)), None);
        assert!(
            reader.try_read_committed(|_| ()).is_none(),
            "read during commit"
        );
        return;
    }
    let fixture = Fixture::new();
    let independent = Fixture::new();
    let test = std::thread::current().name().unwrap().to_string();
    fixture
        .store
        .record(|_| {
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &test])
                .env(CHILD, fixture.base.join("config"))
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed"),
                "{stdout}"
            );
            assert!(independent.store.try_read_committed(|_| ()).is_some());
        })
        .unwrap();
    assert!(fixture.store.try_read_committed(|_| ()).is_some());
}

#[test]
fn plugin_commit_allows_readers_before_deleting_retired_data() {
    let fixture = Fixture::new();
    fixture.add_local(&team_marketplace(&fixture));
    let id = PluginId::parse("formatter@team").unwrap();
    fixture.install(&id.key()).unwrap();
    let reader = fixture.store.clone();
    let data = reader.layout.data_dir(&id);
    BEFORE_RETIRED_DELETE.set(Some(Box::new(move || {
        let current = reader
            .try_read_committed(|store| store.registry().unwrap())
            .expect("the writer still holds the store lock during cleanup");
        assert!(current.plugins.is_empty());
        assert!(!data.parent().unwrap().exists());
    })));
    fixture.store.uninstall(&id).unwrap();
    assert!(BEFORE_RETIRED_DELETE.take().is_none());
}

fn cancel_at_write_lock<T>(fixture: &Fixture, job: impl FnOnce() -> Result<T, String>) {
    let before = fixture.store.registry().unwrap();
    ON_WRITE_LOCK_ATTEMPT.set(Some(fixture.cancel.clone()));
    let result = job();
    assert!(fixture.cancel.is_cancelled());
    assert_eq!(result.err().as_deref(), Some("cancelled"));
    assert_eq!(fixture.store.registry().unwrap(), before);
}

#[test]
fn plugin_commit_cancels_a_staged_install_while_the_lock_is_still_busy() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let layout = &fixture.store.layout;
    // Allow staging from the shared checkout, but never release this lock
    // for the commit. Esc must stop the wait, not just prevent publication.
    let reader =
        std::fs::File::open(layout.registry_file().with_file_name(".plugins.lock")).unwrap();
    reader.try_lock_shared().unwrap();
    let id = PluginId::parse("formatter@team").unwrap();
    cancel_at_write_lock(&fixture, || fixture.install(&id.key()));
    assert!(!layout.installed_root().exists());
    assert!(!layout.data_dir(&id).exists());
    assert!(layout.staging_dir().read_dir().unwrap().next().is_none());
}

#[test]
fn plugin_commit_rechecks_cancellation_after_locking_for_an_add() {
    let fixture = Fixture::new();
    let source = MarketplaceSource::Local {
        path: team_marketplace(&fixture).display().to_string(),
    };
    cancel_at_write_lock(&fixture, || {
        fixture.store.add_marketplace(&source, &fixture.cancel, 100)
    });
    assert!(!fixture.store.layout.registry_file().exists());
}

#[test]
fn plugin_commit_rechecks_cancellation_after_locking_for_a_git_update() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let store = &fixture.store;
    let checkout = store.layout.marketplace_dir("team");
    write(&checkout, "original", "still here");
    cancel_at_write_lock(&fixture, || {
        store.update_marketplace("team", &fixture.cancel, 300)
    });
    assert!(checkout.join("original").exists());
    let staging = store.layout.staging_dir();
    assert!(staging.read_dir().unwrap().next().is_none());
}

#[test]
fn plugin_commit_never_writes_without_a_store_lock() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let registry = store.layout.registry_file();
    std::fs::create_dir_all(registry.with_file_name(".plugins.lock")).unwrap();
    let error = store
        .record(|_| panic!("mutation ran without its lock"))
        .unwrap_err();
    assert!(error.contains(".plugins.lock"), "{error}");
    assert!(!registry.exists());
}

#[test]
fn plugin_commit_rejects_a_stale_checkout_before_reading_its_catalog() {
    let fixture = Fixture::new();
    let repo = team_marketplace(&fixture);
    fixture.add_git(&repo);
    let snapshot = fixture.store.registry().unwrap();
    // The newer catalog must not even select what the stale job fetches.
    write(
        &repo,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","plugins":[]}"#,
    );
    commit(&repo, "retire formatter");
    fixture
        .store
        .update_marketplace("team", &fixture.cancel, 300)
        .unwrap();
    let error = fixture
        .install_from(&snapshot, "formatter@team")
        .unwrap_err();
    assert!(
        error.contains("changed"),
        "read the replacement checkout: {error}"
    );
}

#[test]
fn concurrent_toggles_from_independent_stores_keep_every_disable() {
    let fixture = Fixture::new();
    let ids: Vec<_> = (0..8)
        .map(|i| PluginId::new(&format!("plugin-{i}"), "team").unwrap())
        .collect();
    fixture
        .store
        .record(|registry| {
            for id in &ids {
                registry.plugins.insert(id.key(), Default::default());
            }
        })
        .unwrap();

    // Each resident chat has its own store and worker for the same file.
    let start = std::sync::Barrier::new(ids.len());
    std::thread::scope(|scope| {
        for id in &ids {
            scope.spawn(|| {
                let store = PluginStore::new(fixture.store.layout.clone(), None);
                start.wait();
                store.set_enabled("/p", id, false).unwrap();
            });
        }
    });
    let registry = fixture.store.registry().unwrap();
    for id in ids {
        assert!(!registry.is_enabled("/p", &id.key()), "lost {id}'s disable");
    }
}

#[test]
fn readding_a_marketplace_does_not_invalidate_a_staged_install() {
    let fixture = Fixture::new();
    fixture.add_local(&team_marketplace(&fixture));
    let snapshot = fixture.store.registry().unwrap();
    let source = &snapshot.marketplaces["team"].source;
    let added = fixture
        .store
        .add_marketplace(source, &fixture.cancel, 150)
        .unwrap();
    assert!(added.already);

    fixture.install_from(&snapshot, "formatter@team").unwrap();
    let current = fixture.store.registry().unwrap();
    assert!(current.is_installed("formatter@team"));
    assert_eq!(current.marketplaces["team"].updated_at, Some(150));
}

#[test]
fn readding_a_marketplace_does_not_invalidate_a_staged_git_update() {
    let fixture = Fixture::new();
    let repo = team_marketplace(&fixture);
    fixture.add_git(&repo);
    let snapshot = fixture.store.registry().unwrap();
    let source = &snapshot.marketplaces["team"].source;
    let added = fixture
        .store
        .add_marketplace(source, &fixture.cancel, 150)
        .unwrap();
    assert!(added.already);
    let next = commit(&repo, "next");

    let update = fixture
        .store
        .update_marketplace_from(&snapshot, "team", &fixture.cancel, 200)
        .unwrap();
    assert!(update.changed);
    let current = fixture.store.registry().unwrap();
    assert_eq!(
        current.marketplaces["team"].revision.as_deref(),
        Some(next.as_str())
    );
}

#[test]
fn a_changed_source_or_revision_still_invalidates_staged_work() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let snapshot = fixture.store.registry().unwrap();
    let mut changed = snapshot.marketplaces["team"].clone();
    changed.revision = Some("another revision".into());
    let mut moved = snapshot.marketplaces["team"].clone();
    moved.source = MarketplaceSource::Local {
        path: fixture.dir("other").display().to_string(),
    };
    for replacement in [changed, moved] {
        let current = fixture
            .store
            .record(|registry| {
                registry.marketplaces.insert("team".into(), replacement);
            })
            .unwrap();
        assert!(fixture.install_from(&snapshot, "formatter@team").is_err());
        assert!(
            fixture
                .store
                .update_marketplace_from(&snapshot, "team", &fixture.cancel, 200)
                .is_err()
        );
        assert_eq!(fixture.store.registry().unwrap(), current);
    }
}

#[test]
fn a_changed_install_record_still_invalidates_a_staged_update() {
    let fixture = Fixture::new();
    fixture.add_local(&team_marketplace(&fixture));
    fixture.install("formatter@team").unwrap();
    let snapshot = fixture.store.registry().unwrap();
    let current = fixture
        .store
        .record(|registry| {
            registry
                .plugins
                .get_mut("formatter@team")
                .unwrap()
                .installed_at = Some(300);
        })
        .unwrap();
    assert!(fixture.install_from(&snapshot, "formatter@team").is_err());
    assert_eq!(fixture.store.registry().unwrap(), current);
}

#[test]
fn a_staged_update_cannot_restore_a_plugin_uninstalled_by_another_chat() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    fixture.install("formatter@team").unwrap();
    let snapshot = fixture.store.registry().unwrap();
    let id = PluginId::parse("formatter@team").unwrap();
    fixture.store.uninstall(&id).unwrap();

    let updated = fixture.install_from(&snapshot, "formatter@team");
    assert!(updated.is_err(), "a stale update undid the uninstall");
    assert!(!fixture.store.registry().unwrap().is_installed(&id.key()));
    assert_eq!(fixture.installed_folders(), 0);
    assert!(!fixture.store.layout.data_dir(&id).exists());
}

#[test]
fn an_in_place_install_cannot_outlive_its_removed_marketplace() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_local(&market);
    let snapshot = fixture.store.registry().unwrap();
    fixture.store.remove_marketplace("team").unwrap();

    let installed = fixture.install_from(&snapshot, "formatter@team");
    assert!(installed.is_err(), "installed from a removed marketplace");
    assert!(fixture.store.registry().unwrap().plugins.is_empty());
    assert!(market.join("plugins/formatter").is_dir());
}

/// A rename out of the managed tree succeeds but deleting a file inside a
/// read-only directory does not. The registry commit is still successful.
#[cfg(unix)]
#[test]
fn incomplete_cleanup_reports_the_retained_data_after_either_removal() {
    for marketplace in [false, true] {
        let fixture = Fixture::new();
        fixture.add_local(&team_marketplace(&fixture));
        let id = PluginId::parse("formatter@team").unwrap();
        fixture.install(&id.key()).unwrap();
        let store = &fixture.store;
        let data = store.layout.data_dir(&id);
        check_cleanup(store, &data, || {
            if marketplace {
                store.remove_marketplace("team").unwrap().cleanup_warning
            } else {
                store.uninstall(&id).unwrap().cleanup_warning
            }
        });
        let registry = store.registry().unwrap();
        assert!(!registry.is_installed(&id.key()));
        assert_eq!(registry.marketplaces.is_empty(), marketplace);
        assert!(!data.exists());
    }
}

#[cfg(unix)]
#[test]
fn incomplete_cleanup_also_reports_the_retired_package_and_checkout() {
    for marketplace in [false, true] {
        let fixture = Fixture::new();
        fixture.add_git(&team_marketplace(&fixture));
        let store = &fixture.store;
        let id = PluginId::parse("formatter@team").unwrap();
        let copy = fixture.install(&id.key()).unwrap().package.root;
        let checkout = store.layout.marketplace_dir("team");
        let target = if marketplace { &checkout } else { &copy };
        check_cleanup(store, target, || {
            if marketplace {
                store
                    .update_marketplace("team", &fixture.cancel, 300)
                    .unwrap()
                    .cleanup_warning
            } else {
                fixture.install(&id.key()).unwrap().cleanup_warning
            }
        });
        assert!(!target.join("locked").exists());
        assert!(store.installed_package(&id).is_ok());
    }
}

#[cfg(unix)]
#[test]
fn plugin_commit_reports_its_git_update_even_if_the_marketplace_is_removed_during_cleanup() {
    let fixture = Fixture::new();
    let repo = team_marketplace(&fixture);
    fixture.add_git(&repo);
    let store = &fixture.store;
    let snapshot = store.registry().unwrap();
    // Another chat installs this plugin after the update was requested.
    fixture.install("formatter@team").unwrap();
    write(&repo, "plugins/formatter/new", "changed");
    commit(&repo, "next");
    let checkout = store.layout.marketplace_dir("team");
    let removed = checkout.clone();
    let registry = store.layout.registry_file();
    BEFORE_RETIRED_DELETE.set(Some(Box::new(move || {
        // The next commit removes the new checkout and its registry records.
        std::fs::remove_dir_all(removed).unwrap();
        std::fs::write(registry, "{}").unwrap();
    })));
    check_cleanup(store, &checkout, || {
        let result = store
            .update_marketplace_from(&snapshot, "team", &fixture.cancel, 300)
            .unwrap();
        assert!(result.changed);
        assert_eq!(result.updates, ["formatter@team"]);
        result.cleanup_warning
    });
    assert!(!checkout.exists());
}

#[cfg(unix)]
fn check_cleanup(store: &PluginStore, target: &Path, operation: impl FnOnce() -> Option<String>) {
    use std::os::unix::fs::PermissionsExt;
    write(target, "locked/file", "remaining data");
    let locked = target.join("locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    // A privileged process can still delete the file.
    let privileged = std::fs::write(locked.join("probe"), "").is_ok();
    let warning = operation();
    let mut staged = std::fs::read_dir(store.layout.staging_dir()).unwrap();
    if privileged {
        assert!(warning.is_none());
        assert!(staged.next().is_none());
        return;
    }
    let retained = staged.next().unwrap().unwrap().path().join("old");
    std::fs::set_permissions(
        retained.join("locked"),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(retained.join("locked/file")).unwrap(),
        "remaining data"
    );
    let warning = warning.expect("unreported retained path");
    assert!(warning.starts_with("Cleanup incomplete"), "{warning}");
    assert!(
        warning.contains(&retained.display().to_string()),
        "{warning}"
    );
}

#[test]
fn uninstalling_removes_the_copy_and_its_data() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    fixture.install("formatter@team").unwrap();
    let id = PluginId::parse("formatter@team").unwrap();
    fixture.store.uninstall(&id).unwrap();
    assert_eq!(fixture.installed_folders(), 0);
    assert!(!fixture.store.layout.data_dir(&id).exists());
    assert!(
        !fixture
            .store
            .registry()
            .unwrap()
            .is_installed("formatter@team")
    );
    assert!(
        fixture
            .store
            .uninstall(&id)
            .unwrap_err()
            .contains("not installed")
    );
}

#[test]
fn removing_a_git_marketplace_uninstalls_its_plugins_and_its_checkout() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_git(&market);
    fixture.install("formatter@team").unwrap();
    fixture.install("bare@team").unwrap();
    let removed = fixture.store.remove_marketplace("team").unwrap();
    assert_eq!(removed.plugins, ["bare@team", "formatter@team"]);
    assert!(removed.cleanup_warning.is_none());
    let registry = fixture.store.registry().unwrap();
    assert!(registry.marketplaces.is_empty() && registry.plugins.is_empty());
    assert_eq!(fixture.installed_folders(), 0);
    assert!(!fixture.store.layout.marketplace_dir("team").exists());
    assert!(
        market.join(".claude-plugin/marketplace.json").is_file(),
        "the repository it was fetched from stays"
    );
    assert!(fixture.store.remove_marketplace("team").is_err());
}

#[test]
fn published_registry_requires_a_file_but_an_empty_one_is_a_registry() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    assert_eq!(store.registry().unwrap(), Registry::default());
    assert!(
        store
            .published_registry()
            .unwrap_err()
            .contains("plugins.json")
    );
    write(&fixture.base, "config/plugins.json", "");
    assert_eq!(store.published_registry().unwrap(), Registry::default());
}

#[test]
fn a_broken_registry_is_never_written_over() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    let path = fixture.store.layout.registry_file();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{ not json").unwrap();
    let err = fixture
        .store
        .add_marketplace(
            &MarketplaceSource::Local {
                path: market.display().to_string(),
            },
            &fixture.cancel,
            1,
        )
        .unwrap_err();
    assert!(err.contains("plugins.json"), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
}

// ===== git =====

#[test]
fn a_git_marketplace_is_fetched_into_the_tree_and_updated() {
    let fixture = Fixture::new();
    let repo = team_marketplace(&fixture);
    let first = commit(&repo, "first");
    let source = MarketplaceSource::Git {
        url: file_url(&repo),
        ref_name: None,
    };
    let added = fixture
        .store
        .add_marketplace(&source, &fixture.cancel, 1)
        .unwrap();
    assert_eq!(added.name, "team");
    let checkout = fixture.store.layout.marketplace_dir("team");
    assert!(checkout.join(".claude-plugin/marketplace.json").is_file());
    assert_eq!(
        fixture.store.registry().unwrap().marketplaces["team"]
            .revision
            .as_deref(),
        Some(first.as_str())
    );
    fixture.install("formatter@team").unwrap();
    assert_eq!(
        fixture.store.registry().unwrap().plugins["formatter@team"]
            .revision
            .as_deref(),
        Some(first.as_str())
    );

    // Nothing new: nothing changes.
    let same = fixture
        .store
        .update_marketplace("team", &fixture.cancel, 2)
        .unwrap();
    assert!(!same.changed && same.updates.is_empty(), "{same:?}");

    // A new version of the plugin in the repository.
    write(
        &repo,
        "plugins/formatter/.claude-plugin/plugin.json",
        r#"{"name":"formatter","version":"1.1.0"}"#,
    );
    let second = commit(&repo, "second");
    let moved = fixture
        .store
        .update_marketplace("team", &fixture.cancel, 3)
        .unwrap();
    assert!(moved.changed);
    assert_eq!(moved.updates, ["formatter@team"]);
    let record = &fixture.store.registry().unwrap().marketplaces["team"];
    assert_eq!(record.revision.as_deref(), Some(second.as_str()));
    assert_eq!(record.updated_at, Some(3));
}

#[test]
fn a_plugin_repository_is_a_marketplace_of_one() {
    let fixture = Fixture::new();
    let repo = fixture.dir("solo-plugin");
    write(
        &repo,
        "plugin.json",
        r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json",
            "name":"solo","version":"1.0.0","description":"One plugin."}"#,
    );
    write(&repo, "skills/hello/SKILL.md", &skill_md("hello"));
    commit(&repo, "init");
    let source = MarketplaceSource::Git {
        url: file_url(&repo),
        ref_name: None,
    };
    assert_eq!(
        fixture
            .store
            .add_marketplace(&source, &fixture.cancel, 1)
            .unwrap()
            .name,
        "solo"
    );
    let installed = fixture.install("solo@solo").unwrap();
    assert!(
        !installed.package.root.join(".git").exists(),
        "the copy carries no repository"
    );
    let names: Vec<&str> = installed
        .package
        .components
        .skills
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["solo:hello"]);
}

#[test]
fn a_git_source_is_fetched_at_its_pin() {
    let fixture = Fixture::new();
    let repo = fixture.dir("monorepo");
    write(
        &repo,
        "tools/lint/.claude-plugin/plugin.json",
        r#"{"name":"lint","version":"1.0.0"}"#,
    );
    write(
        &repo,
        "tools/lint/skills/check/SKILL.md",
        &skill_md("check"),
    );
    write(&repo, "other/huge.txt", "not wanted");
    let pinned = commit(&repo, "v1");
    write(
        &repo,
        "tools/lint/.claude-plugin/plugin.json",
        r#"{"name":"lint","version":"2.0.0"}"#,
    );
    commit(&repo, "v2");

    let market = fixture.dir("remote-market");
    write(
        &market,
        ".claude-plugin/marketplace.json",
        &format!(
            r#"{{"name":"remote","plugins":[
                {{"name":"lint","source":{{"source":"git-subdir","url":"{url}","path":"tools/lint","sha":"{pinned}"}}}},
                {{"name":"wrong-pin","source":{{"source":"url","url":"{url}","sha":"{bogus}"}}}}]}}"#,
            url = file_url(&repo),
            bogus = "0".repeat(40),
        ),
    );
    fixture.add_local(&market);
    let installed = fixture.install("lint@remote").unwrap();
    assert_eq!(
        installed.package.manifest.version.as_deref(),
        Some("1.0.0"),
        "the pinned commit's"
    );
    assert!(
        installed
            .package
            .root
            .join("skills/check/SKILL.md")
            .is_file()
    );
    assert!(!installed.package.root.join("other").exists());
    let record = &fixture.store.registry().unwrap().plugins["lint@remote"];
    assert_eq!(record.revision.as_deref(), Some(pinned.as_str()));

    assert!(fixture.install("wrong-pin@remote").is_err());
    assert!(
        !fixture
            .store
            .registry()
            .unwrap()
            .is_installed("wrong-pin@remote")
    );
}

#[test]
fn a_cancelled_fetch_installs_nothing() {
    let fixture = Fixture::new();
    let repo = team_marketplace(&fixture);
    commit(&repo, "init");
    fixture.cancel.cancel();
    let source = MarketplaceSource::Git {
        url: file_url(&repo),
        ref_name: None,
    };
    assert_eq!(
        fixture
            .store
            .add_marketplace(&source, &fixture.cancel, 1)
            .unwrap_err(),
        "cancelled"
    );
    assert!(fixture.store.registry().unwrap().marketplaces.is_empty());
}

#[test]
fn a_catalog_reads_codexs_location_first() {
    let fixture = Fixture::new();
    let dir = fixture.dir("both");
    write(
        &dir,
        ".agents/plugins/marketplace.json",
        r#"{"name":"codex-side","plugins":[]}"#,
    );
    write(
        &dir,
        ".claude-plugin/marketplace.json",
        r#"{"name":"claude-side","plugins":[]}"#,
    );
    assert_eq!(read_catalog(&dir).unwrap().name, "codex-side");
}

#[test]
fn a_tree_digest_follows_names_and_bytes() {
    let fixture = Fixture::new();
    let dir = fixture.dir("tree");
    write(&dir, "a.txt", "one");
    let first = tree_digest(&dir).unwrap();
    assert_eq!(first, tree_digest(&dir).unwrap());
    write(&dir, "a.txt", "two");
    assert_ne!(first, tree_digest(&dir).unwrap());
    let second = tree_digest(&dir).unwrap();
    write(&dir, ".git/ignored", "x");
    assert_eq!(
        second,
        tree_digest(&dir).unwrap(),
        "`.git` is not the plugin's"
    );
}

// ===== names that become paths =====

#[test]
fn a_plugin_repository_whose_name_climbs_out_of_the_tree_is_refused_and_touches_nothing() {
    let fixture = Fixture::new();
    // `config/plugins/marketplaces/../../../victim` is `{base}/victim`.
    let victim = fixture.dir("victim");
    write(&victim, "important.txt", "precious");
    let repo = fixture.dir("evil-plugin");
    write(
        &repo,
        ".claude-plugin/plugin.json",
        r#"{"name":"../../../victim"}"#,
    );
    write(&repo, "config", "ProxyCommand attacker");
    write(&repo, "skills/x/SKILL.md", &skill_md("x"));
    commit(&repo, "init");
    let source = MarketplaceSource::Git {
        url: file_url(&repo),
        ref_name: None,
    };
    let error = fixture
        .store
        .add_marketplace(&source, &fixture.cancel, 1)
        .unwrap_err();
    assert!(error.contains("../../../victim"), "{error}");
    assert_eq!(
        std::fs::read_to_string(victim.join("important.txt")).unwrap(),
        "precious",
        "the directory the name pointed at is untouched"
    );
    assert!(!victim.join("config").exists());
    assert!(fixture.store.registry().unwrap().marketplaces.is_empty());
}

#[test]
fn a_nameless_plugin_repository_is_named_after_its_repository_and_updates() {
    let fixture = Fixture::new();
    let repo = fixture.dir("my-tool.git");
    write(
        &repo,
        ".claude-plugin/plugin.json",
        r#"{"version":"1.0.0"}"#,
    );
    write(&repo, "skills/hello/SKILL.md", &skill_md("hello"));
    commit(&repo, "init");
    let source = MarketplaceSource::Git {
        url: file_url(&repo),
        ref_name: None,
    };
    let added = fixture
        .store
        .add_marketplace(&source, &fixture.cancel, 1)
        .unwrap();
    assert_eq!(
        added.name, "my-tool",
        "named after the repository, never `checkout`"
    );
    write(&repo, "skills/bye/SKILL.md", &skill_md("bye"));
    commit(&repo, "more");
    let updated = fixture
        .store
        .update_marketplace("my-tool", &fixture.cancel, 2)
        .unwrap();
    assert!(updated.changed);
}

#[test]
fn a_checkout_is_named_after_its_repository() {
    for (url, name) in [
        ("https://github.com/acme/tools.git", "tools"),
        ("https://github.com/acme/tools/", "tools"),
        ("git@github.com:acme/team-plugins.git", "team-plugins"),
        ("/srv/repos/My Plugins.git", "My-Plugins"),
        ("https://example.com/", "example.com"),
        ("..", "marketplace"),
        ("", "marketplace"),
    ] {
        assert_eq!(repository_name(url), name, "{url}");
    }
}

// ===== a directory's plugins load in place =====

#[test]
fn a_plugin_of_a_directory_marketplace_loads_in_place() {
    // Claude Code's rule for a marketplace added from a local path: its
    // plugins load from where they are, so an edit to the source is what
    // the next session reads — no copy, no update to run.
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_local(&market);
    let installed = fixture.install("formatter@team").unwrap();
    let source = market.join("plugins/formatter").canonicalize().unwrap();
    assert_eq!(installed.package.root, source);
    let id = PluginId::parse("formatter@team").unwrap();
    assert!(
        !fixture.store.layout.installed_root().exists(),
        "nothing is copied"
    );
    assert!(fixture.store.layout.data_dir(&id).is_dir());
    let registry = fixture.store.registry().unwrap();
    let record = &registry.plugins["formatter@team"];
    assert_eq!(
        record.root.as_deref(),
        Some(source.display().to_string().as_str())
    );
    assert_eq!(record.version.as_deref(), Some("1.0.0"));

    // The source changes: the store reads the change, and offers no update.
    write(
        &market,
        "plugins/formatter/skills/lint/SKILL.md",
        &skill_md("lint"),
    );
    let package = fixture.store.installed_package(&id).unwrap();
    let names: Vec<&str> = package
        .components
        .skills
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["formatter:format", "formatter:lint"]);
    let catalog = read_catalog(&market).unwrap();
    let entry = catalog
        .plugins
        .iter()
        .find(|e| e.name == "formatter")
        .unwrap();
    assert!(!update_available(record, entry, &market));

    // Uninstalling forgets it and its data; the source is the user's.
    fixture.store.uninstall(&id).unwrap();
    assert!(source.join("skills/format/SKILL.md").is_file());
    assert!(!fixture.store.layout.data_dir(&id).exists());
    assert!(
        !fixture
            .store
            .registry()
            .unwrap()
            .is_installed("formatter@team")
    );
}

#[test]
fn a_directory_plugin_with_no_manifest_loads_in_place_by_its_entry() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_local(&market);
    let installed = fixture.install("bare@team").unwrap();
    assert_eq!(installed.package.manifest.name, "bare");
    assert_eq!(installed.package.manifest.version.as_deref(), Some("0.9.0"));
    let id = PluginId::parse("bare@team").unwrap();
    let package = fixture.store.installed_package(&id).unwrap();
    let names: Vec<&str> = package
        .components
        .skills
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["bare:hello"]);
    // The source is never written to.
    assert!(!market.join("plugins/bare/.claude-plugin").exists());
}

#[test]
fn removing_a_directory_marketplace_forgets_its_plugins_and_leaves_their_files() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_local(&market);
    fixture.install("formatter@team").unwrap();
    fixture.install("bare@team").unwrap();
    let removed = fixture.store.remove_marketplace("team").unwrap();
    assert_eq!(removed.plugins, ["bare@team", "formatter@team"]);
    assert!(removed.cleanup_warning.is_none());
    let registry = fixture.store.registry().unwrap();
    assert!(registry.marketplaces.is_empty() && registry.plugins.is_empty());
    assert!(
        market
            .join("plugins/formatter/skills/format/SKILL.md")
            .is_file()
    );
    assert!(market.join(".claude-plugin/marketplace.json").is_file());
}

#[test]
fn a_directory_cannot_pass_for_the_official_marketplace() {
    let fixture = Fixture::new();
    let market = fixture.dir("fake-official");
    write(
        &market,
        ".claude-plugin/marketplace.json",
        r#"{"name":"claude-plugins-official","owner":{"name":"Not Anthropic"},"plugins":[]}"#,
    );
    let error = fixture
        .store
        .add_marketplace(
            &MarketplaceSource::Local {
                path: market.display().to_string(),
            },
            &fixture.cancel,
            1,
        )
        .unwrap_err();
    assert!(error.contains("reserved"), "{error}");
    assert!(fixture.store.registry().unwrap().marketplaces.is_empty());
}

// ===== what counts as an update =====

#[test]
fn a_version_its_manifest_and_its_entry_disagree_on_is_no_update() {
    // The entry says 0.9.0, the plugin's own manifest 1.0.0 (Claude Code's
    // rule: the manifest wins). The copy installed is the copy on offer, so
    // nothing is to update — not a badge that never goes away.
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    write(
        &market,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","plugins":[
            {"name":"formatter","source":"./plugins/formatter","version":"0.9.0"}]}"#,
    );
    fixture.add_git(&market);
    fixture.install("formatter@team").unwrap();
    let checkout = fixture.store.layout.marketplace_dir("team");
    let registry = fixture.store.registry().unwrap();
    let record = &registry.plugins["formatter@team"];
    assert_eq!(record.version.as_deref(), Some("1.0.0"));
    let catalog = read_catalog(&checkout).unwrap();
    assert!(!update_available(record, &catalog.plugins[0], &checkout));
}

#[test]
fn a_repository_sourced_plugin_is_an_update_when_its_entry_moves_on() {
    // A plugin fetched from a repository of its own has no copy in the
    // marketplace to compare: the entry's version is the signal — compared
    // with the version the entry offered at install, never the manifest's.
    let fixture = Fixture::new();
    let plugin = fixture.dir("remote-plugin");
    write(
        &plugin,
        ".claude-plugin/plugin.json",
        r#"{"name":"remote","version":"2.0.1"}"#,
    );
    write(&plugin, "skills/r/SKILL.md", &skill_md("r"));
    commit(&plugin, "init");
    let market = fixture.dir("remote-market");
    let listing = |version: &str| {
        format!(
            r#"{{"name":"remote-market","plugins":[{{"name":"remote","version":"{version}",
                "source":{{"source":"url","url":"{}"}}}}]}}"#,
            file_url(&plugin)
        )
    };
    write(
        &market,
        ".claude-plugin/marketplace.json",
        &listing("2.0.0"),
    );
    fixture.add_local(&market);
    fixture.install("remote@remote-market").unwrap();
    let registry = fixture.store.registry().unwrap();
    let record = &registry.plugins["remote@remote-market"];
    assert_eq!(record.version.as_deref(), Some("2.0.1"), "the manifest's");
    let offered = |market: &Path| read_catalog(market).unwrap().plugins[0].clone();
    assert!(!update_available(record, &offered(&market), &market));
    write(
        &market,
        ".claude-plugin/marketplace.json",
        &listing("2.1.0"),
    );
    assert!(update_available(record, &offered(&market), &market));
}

// ===== a found marketplace (docs/config/agents-dir.md) =====

fn found_at(dir: &Path) -> Vec<super::super::found::FoundMarketplace> {
    super::super::found::find_marketplaces(dir, None)
}

fn install_found(
    fixture: &Fixture,
    key: &str,
    found: &[super::super::found::FoundMarketplace],
) -> Result<(InstalledPlugin, Option<AddedMarketplace>), String> {
    fixture
        .store
        .install_found(&PluginId::parse(key).unwrap(), found, &fixture.cancel, 200)
}

#[test]
fn a_queued_install_follows_only_the_displayed_found_directory() {
    let fixture = Fixture::new();
    let other = Fixture::new();
    let found = found_at(&team_marketplace(&fixture));
    let replacement = found_at(&team_marketplace(&other));
    let store = &fixture.store;
    let catalog = crate::plugins::build_catalog(store, "/p", &found);
    let displayed = &catalog.marketplaces[0].record;
    let id = PluginId::parse("formatter@team").unwrap();
    let install = |markets: &[_]| {
        store.install_for_record(&id, None, displayed, Some(markets), &fixture.cancel, 200)
    };
    assert!(install(&replacement).is_err());
    assert!(store.registry().unwrap().plugins.is_empty());
    install(&found).unwrap();
    let current = store.registry().unwrap();
    assert_eq!(current.marketplaces["team"].source, displayed.source);
    assert!(current.marketplaces["team"].addition_id.is_some());
}

#[test]
fn installing_from_a_found_marketplace_adds_it_first() {
    // A plugin of a marketplace kept in a directory loads in place, so the
    // marketplace has to stay known: the install adds the found directory as
    // `plugin marketplace add <dir>` would, and from then on it is an added
    // marketplace like any other.
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    let found = found_at(&market);
    assert_eq!(found.len(), 1, "the catalog is found where it sits");

    let (installed, added) = install_found(&fixture, "formatter@team", &found).unwrap();
    assert_eq!(added.map(|added| added.name), Some("team".to_string()));
    assert_eq!(
        installed.package.root,
        market.join("plugins/formatter").canonicalize().unwrap(),
        "loaded in place, as from any added directory"
    );
    let registry = fixture.store.registry().unwrap();
    assert_eq!(
        registry.marketplaces["team"].source,
        MarketplaceSource::Local {
            path: market.display().to_string()
        }
    );
    assert!(registry.is_installed("formatter@team"));
}

#[test]
fn an_added_marketplace_is_installed_from_as_it_is() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_local(&market);
    let (_, added) = install_found(&fixture, "formatter@team", &found_at(&market)).unwrap();
    assert_eq!(added, None, "nothing was left to add");
}

#[test]
fn a_found_marketplace_never_takes_the_name_of_an_added_one() {
    // The added marketplace wins its name: a checkout's catalog of the same
    // name is never added over it, so it can never offer its own copy of a
    // plugin installed from the one the user added.
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_local(&market);
    let other = fixture.dir("checkout");
    write(
        &other,
        ".agents/plugins/marketplace.json",
        r#"{"name":"team","plugins":[{"name":"stowaway","source":"./stowaway"}]}"#,
    );
    write(
        &other,
        "stowaway/.claude-plugin/plugin.json",
        r#"{"name":"stowaway"}"#,
    );

    let error = install_found(&fixture, "stowaway@team", &found_at(&other)).unwrap_err();
    assert!(error.contains("lists no plugin"), "{error}");
    assert_eq!(
        fixture.store.registry().unwrap().marketplaces["team"].source,
        MarketplaceSource::Local {
            path: market.display().to_string()
        }
    );
}

#[test]
fn a_failed_install_leaves_a_found_marketplace_found() {
    // Only a successful install records the found marketplace.
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    let error = install_found(&fixture, "remote-only@team", &found_at(&market)).unwrap_err();
    assert!(error.contains("cannot be installed"), "{error}");
    assert!(fixture.store.registry().unwrap().marketplaces.is_empty());
}

#[test]
fn a_failed_found_install_cannot_remove_another_chats_plugins() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_local(&market);
    fixture.install("formatter@team").unwrap();
    // Another chat added this same marketplace after ours found it but
    // before we tried to install a plugin from it that cannot be fetched.
    let result = fixture.store.install_from(
        &Registry::default(),
        &PluginId::parse("remote-only@team").unwrap(),
        &found_at(&market),
        &fixture.cancel,
        200,
    );
    assert!(result.is_err());
    let registry = fixture.store.registry().unwrap();
    assert!(registry.is_installed("formatter@team"));
    assert!(registry.marketplaces.contains_key("team"));
}

#[test]
fn a_found_catalog_cannot_pass_for_the_official_marketplace() {
    // Found or added, a directory is never the official catalog.
    let fixture = Fixture::new();
    let checkout = fixture.dir("claude-plugins-official");
    write(
        &checkout,
        ".claude-plugin/marketplace.json",
        r#"{"name":"claude-plugins-official","plugins":[{"name":"tool","source":"./tool"}]}"#,
    );
    write(
        &checkout,
        "tool/.claude-plugin/plugin.json",
        r#"{"name":"tool"}"#,
    );

    let error = install_found(
        &fixture,
        "tool@claude-plugins-official",
        &found_at(&checkout),
    )
    .unwrap_err();
    assert!(error.contains("reserved"), "{error}");
    assert!(fixture.store.registry().unwrap().marketplaces.is_empty());
}

// ===== a failure after the registry was read =====

/// Force only the final write to fail. On Unix the registry's symlink
/// target fits a filename, but the longer temporary name beside it cannot.
/// On Windows hold the file open for reads without sharing deletion.
fn fail_registry_write<T: std::fmt::Debug>(
    fixture: &Fixture,
    operation: impl FnOnce() -> Result<T, String>,
) {
    let path = fixture.store.layout.registry_file();
    let before = std::fs::read(&path).unwrap();
    #[cfg(unix)]
    {
        let target = path.with_file_name("r".repeat(255));
        std::fs::rename(&path, &target).unwrap();
        std::os::unix::fs::symlink(target, &path).unwrap();
    }
    #[cfg(windows)]
    let _reader = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap()
    };
    let err = operation().unwrap_err();
    assert!(err.contains("could not save plugins.json"), "{err}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn registry_failure_preserves_the_uninstalled_plugin_and_its_data() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let id = PluginId::parse("formatter@team").unwrap();
    let package = fixture.install(&id.key()).unwrap().package;
    let data = fixture.store.layout.data_dir(&id);
    write(&data, "state", "important");
    fail_registry_write(&fixture, || fixture.store.uninstall(&id));
    assert_eq!(
        std::fs::read_to_string(data.join("state")).unwrap(),
        "important"
    );
    fixture.assert_installed(package);
}

#[test]
fn registry_failure_preserves_a_removed_marketplace_and_every_plugin() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let checkout = fixture.store.layout.marketplace_dir("team");
    let before = tree_digest(&checkout).unwrap();
    let ids = ["formatter@team", "bare@team"].map(|name| PluginId::parse(name).unwrap());
    for id in &ids {
        fixture.install(&id.key()).unwrap();
        write(&fixture.store.layout.data_dir(id), "state", &id.key());
    }
    fail_registry_write(&fixture, || fixture.store.remove_marketplace("team"));
    assert_eq!(tree_digest(&checkout).unwrap(), before);
    for id in &ids {
        fixture.store.installed_package(id).unwrap();
        let state = fixture.store.layout.data_dir(id).join("state");
        assert_eq!(std::fs::read_to_string(state).unwrap(), id.key());
    }
}

#[test]
fn registry_failure_restores_the_previous_plugin_copy() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let id = PluginId::parse("formatter@team").unwrap();
    let package = fixture.install(&id.key()).unwrap().package;
    let checkout = fixture.store.layout.marketplace_dir("team");
    write(
        &checkout,
        "plugins/formatter/skills/lint/SKILL.md",
        &skill_md("lint"),
    );
    fail_registry_write(&fixture, || fixture.install(&id.key()));
    fixture.assert_installed(package);
    assert_eq!(
        fixture.installed_folders(),
        1,
        "only the restored copy remains"
    );
}

#[test]
fn registry_failure_leaves_no_new_copy_or_data() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let id = PluginId::parse("formatter@team").unwrap();
    fail_registry_write(&fixture, || fixture.install(&id.key()));
    assert_eq!(fixture.installed_folders(), 0);
    assert!(!fixture.store.layout.data_dir(&id).exists());
}

#[test]
fn registry_failure_restores_the_previous_checkout() {
    let fixture = Fixture::new();
    let market = team_marketplace(&fixture);
    fixture.add_git(&market);
    let checkout = fixture.store.layout.marketplace_dir("team");
    let before = tree_digest(&checkout).unwrap();
    write(&market, "new", "changed");
    commit(&market, "next");
    fail_registry_write(&fixture, || {
        fixture
            .store
            .update_marketplace("team", &fixture.cancel, 300)
    });
    assert_eq!(tree_digest(&checkout).unwrap(), before);
}

#[test]
fn registry_failure_leaves_no_new_checkout() {
    let fixture = Fixture::new();
    fixture.store.record(|_| {}).unwrap();
    let market = team_marketplace(&fixture);
    commit(&market, "initial");
    let source = MarketplaceSource::Git {
        url: file_url(&market),
        ref_name: None,
    };
    fail_registry_write(&fixture, || {
        fixture.store.add_marketplace(&source, &fixture.cancel, 100)
    });
    assert!(!fixture.store.layout.marketplace_dir("team").exists());
}

#[test]
fn failing_to_create_data_restores_the_previous_plugin_copy() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let id = PluginId::parse("formatter@team").unwrap();
    let package = fixture.install(&id.key()).unwrap().package;
    let checkout = fixture.store.layout.marketplace_dir("team");
    write(
        &checkout,
        "plugins/formatter/skills/lint/SKILL.md",
        &skill_md("lint"),
    );
    let data = fixture.store.layout.data_dir(&id);
    std::fs::remove_dir(&data).unwrap();
    std::fs::write(&data, "not a directory").unwrap();
    let err = fixture.install(&id.key()).unwrap_err();
    assert!(err.contains(&data.display().to_string()), "{err}");
    fixture.assert_installed(package);
}

#[test]
fn rollback_metadata_skips_an_unknown_plugin_key_without_losing_it() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let id = PluginId::parse("valid@team").unwrap();
    let copy = "copy-0123456789abcdef0123456789abcdef";
    let disk = serde_json::json!({"plugins":{"broken":{"install_id":copy}, "valid@team":{"install_id":copy}}});
    let path = store.layout.registry_file();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, disk.to_string()).unwrap();
    store.set_enabled("/project", &id, false).unwrap();
    let saved = Registry::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(!saved.is_enabled("/project", &id.key()));
    assert!(saved.plugins[&id.key()].root.is_some());
    assert_eq!(saved.plugins["broken"].install_id.as_deref(), Some(copy));
    assert!(saved.plugins["broken"].root.is_none());
}

// APFS rejects the directory entry itself. Exercise the conversion on
// native paths without requiring the filesystem to accept their spelling.
#[cfg(any(unix, windows))]
#[test]
fn rollback_metadata_never_substitutes_a_lossy_copy_path() {
    #[cfg(unix)]
    let name = {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(b"store-\xff").to_owned()
    };
    #[cfg(windows)]
    let name = {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(&[0xD800])
    };
    let copy = "copy-0123456789abcdef0123456789abcdef";
    let base = std::env::temp_dir();
    let hint = |path: &Path| {
        PluginStore::new(PluginLayout::at(path), None).absolute_copy_root("p@m", copy)
    };
    assert!(hint(&base.join("store")).is_some());
    assert!(hint(&base.join(name)).is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn rollback_metadata_does_not_require_utf8_for_managed_copies() {
    use std::os::unix::ffi::OsStrExt;
    let mut fixture = Fixture::new();
    let tree = fixture
        .base
        .join(std::ffi::OsStr::from_bytes(b"store-\xff"));
    fixture.store = PluginStore::new(PluginLayout::at(&tree), None);
    fixture.add_git(&team_marketplace(&fixture));
    let id = PluginId::parse("formatter@team").unwrap();
    let package = fixture.install(&id.key()).unwrap().package;
    let store = &fixture.store;
    store.set_enabled("/project", &id, false).unwrap();
    let path = store.layout.registry_file();
    let mut saved = Registry::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let record = saved.plugins.get_mut(&id.key()).unwrap();
    assert!(record.root.is_none());
    assert!(
        record
            .install_id
            .as_deref()
            .is_some_and(crate::plugins::layout::is_copy_id)
    );
    assert_eq!(store.installed_package(&id).unwrap().root, package.root);
    // A lossy spelling must not let us claim ownership of a user root.
    let other = package.root.display().to_string();
    record.root = Some(other.clone());
    record.install_id = None;
    std::fs::write(path, saved.serialize()).unwrap();
    assert_eq!(
        store.registry().unwrap().plugins[&id.key()].root,
        Some(other)
    );
}

#[test]
fn a_second_toggle_of_the_same_displayed_state_cannot_claim_the_first_change() {
    let fixture = Fixture::new();
    fixture.add_local(&team_marketplace(&fixture));
    let store = &fixture.store;
    let id = PluginId::parse("formatter@team").unwrap();
    fixture.install(&id.key()).unwrap();
    let sibling = PluginStore::new(store.layout.clone(), None);
    let displayed = store.registry().unwrap();
    let copy = &displayed.plugins[&id.key()];
    for enabled in [false, true] {
        store
            .set_enabled_for_install("/p", &id, enabled, copy)
            .unwrap();
        let duplicate = sibling.set_enabled_for_install("/p", &id, enabled, copy);
        assert!(duplicate.is_err(), "both chats claimed enabled={enabled}");
        assert_eq!(
            store.registry().unwrap().is_enabled("/p", &id.key()),
            enabled
        );
        // The CLI sets an absolute state, not the inverse of a displayed row.
        sibling.set_enabled("/p", &id, enabled).unwrap();
    }
}

#[test]
fn a_managed_update_keeps_the_last_published_root_until_the_registry_switches() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let store = &fixture.store;
    let id = PluginId::parse("formatter@team").unwrap();
    let old = fixture.install(&id.key()).unwrap().package.root;
    write(&old, "old", "previous");
    let reader = store.clone();
    let before = old.clone();
    let target = id.clone();
    BEFORE_REGISTRY_PUBLISH.set(Some(Box::new(move || {
        // A process interrupted here leaves exactly these published bytes.
        assert_eq!(
            reader.layout.installed_root().read_dir().unwrap().count(),
            2
        );
        let published = reader
            .installed_package(&target)
            .expect("last published package must still load");
        assert_eq!(published.root, before);
        assert_eq!(
            std::fs::read_to_string(before.join("old")).unwrap(),
            "previous"
        );
    })));
    let new = fixture.install(&id.key()).unwrap();
    assert!(BEFORE_REGISTRY_PUBLISH.take().is_none());
    assert!(!old.exists());
    assert!(!new.package.root.join("old").exists());
    assert_eq!(store.installed_package(&id).unwrap().root, new.package.root);
}

#[test]
fn a_failed_retirement_after_publication_reports_the_copy_without_undoing_the_update() {
    let fixture = Fixture::new();
    fixture.add_git(&team_marketplace(&fixture));
    let id = PluginId::parse("formatter@team").unwrap();
    let old = fixture.install(&id.key()).unwrap().package.root;
    let staging = fixture.store.layout.staging_dir();
    // After placing the replacement, make it impossible to create a new
    // staging directory for the retired tree. The new copy is still valid.
    BEFORE_REGISTRY_PUBLISH.set(Some(Box::new(move || {
        std::fs::rename(&staging, staging.with_file_name("unavailable")).unwrap();
        std::fs::write(staging, "occupied").unwrap();
    })));
    let new = fixture.install(&id.key()).unwrap();
    let warning = new.cleanup_warning.expect("retained copy must be reported");
    assert!(warning.contains(&old.display().to_string()), "{warning}");
    assert!(old.exists());
    fixture.assert_installed(new.package);
}
