//! What `/plugins` shows, and what a session takes from the plugins it has
//! on (`docs/extensions/plugins.md`): two reads of the store, both made at the boundary
//! on the loop — the catalog while the page is open, kept to what its rows
//! need so it takes milliseconds, a plugin's contents when the page shows
//! them; the loaded plugins at startup and after every change.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::hooks::HooksFile;
use crate::skills::SkillMetadata;
use crate::subagents::AgentDefinition;

use super::components::{
    ComponentSummary, PackageError, PluginHooks, PluginPackage, read_manifest, read_plugin,
};
use super::found::{FoundIn, FoundMarketplace, same_dir};
use super::id::{PluginId, validate_name};
use super::manifest::{PluginFormat, PluginManifest};
use super::marketplace::{Marketplace, MarketplaceEntry, PluginSource, check_reserved};
use super::mcp::{AGENT_PLUGIN_MCP_FILE, LEGACY_MCP_FILE, PluginServer};
use super::registry::{InstalledRecord, MarketplaceRecord, MarketplaceSource, Registry};
use super::store::{CatalogCache, PluginStore, update_available};

/// An installed plugin's state, as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledState {
    /// The exact installation a project toggle would change, shared with
    /// the queued job instead of looking up a possibly replaced copy by id.
    pub record: Arc<InstalledRecord>,
    /// The version installed.
    pub version: Option<String>,
    /// On in the directory the page was opened in.
    pub enabled: bool,
    /// Its marketplace now has a newer copy.
    pub update: bool,
    /// Why its installed copy could not be read — or why a session does not
    /// load it — when one of those is so.
    pub error: Option<String>,
    /// It loads in place from its marketplace's directory: always current,
    /// nothing to update.
    pub in_place: bool,
}

/// One plugin, as `/plugins` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogPlugin {
    pub id: PluginId,
    pub display_name: Option<String>,
    pub description: Option<String>,
    /// The version its marketplace offers.
    pub version: Option<String>,
    pub author: Option<String>,
    pub category: Option<String>,
    pub homepage: Option<String>,
    pub keywords: Vec<String>,
    /// Where it is fetched from, in one line.
    pub source: String,
    /// Why it cannot be installed, when it cannot.
    pub unavailable: Option<String>,
    /// Its format, once its files have been read.
    pub format: Option<PluginFormat>,
    /// What it adds, once its files have been read — before it is installed
    /// too, for a plugin kept in its marketplace.
    pub components: Option<ComponentSummary>,
    pub installed: Option<InstalledState>,
    /// What reading it said that did not cost it.
    pub notes: Vec<String>,
    /// Where what it adds is read from, until it is: a plugin kept in its
    /// marketplace and not installed, whose row needed only its manifest
    /// ([`read_contents`]).
    pub unread: Option<Box<UnreadPlugin>>,
}

/// A plugin the catalog listed from its manifest alone: its folder, and the
/// marketplace entry that stands in for a manifest it does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadPlugin {
    pub root: PathBuf,
    pub entry: MarketplaceEntry,
}

impl CatalogPlugin {
    /// The name people see: the display name, else the plugin's own.
    #[must_use]
    pub fn title(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.id.name)
    }

    /// Is it installed and on in this directory?
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.installed.as_ref().is_some_and(|state| state.enabled)
    }

    /// Are what it adds still to be read ([`read_contents`])?
    #[must_use]
    pub fn unread(&self) -> bool {
        self.unread.is_some()
    }
}

/// One added marketplace, as `/plugins` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogMarketplace {
    /// The source and identity a queued operation acts on, never parsed
    /// back out of its display label. A found directory has no addition id.
    pub record: Arc<MarketplaceRecord>,
    pub name: String,
    /// Where it comes from, in one line.
    pub source: String,
    /// A git repository — one an update fetches.
    pub git: bool,
    pub description: Option<String>,
    pub owner: Option<String>,
    /// The commit its checkout is at.
    pub revision: Option<String>,
    /// When it was added or last updated, in Unix seconds.
    pub updated_at: Option<i64>,
    /// Where its files are.
    pub root: PathBuf,
    /// How many plugins it lists.
    pub plugins: usize,
    /// How many of them are installed.
    pub installed: usize,
    /// Why its catalog could not be read, when it could not.
    pub error: Option<String>,
    /// The entries it lists that were skipped, and why.
    pub notes: Vec<String>,
    /// Where it was found, for one nobody added (`docs/config/agents-dir.md`):
    /// listed, never installed, until a plugin it offers is installed —
    /// which adds it.
    pub found: Option<FoundIn>,
}

/// Everything `/plugins` shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginCatalog {
    pub marketplaces: Vec<CatalogMarketplace>,
    /// Installed plugins first, then by name.
    pub plugins: Vec<CatalogPlugin>,
    /// Why `plugins.json` could not be read, when it could not.
    pub error: Option<String>,
}

impl PluginCatalog {
    /// How many plugins are installed.
    #[must_use]
    pub fn installed_count(&self) -> usize {
        self.plugins
            .iter()
            .filter(|p| p.installed.is_some())
            .count()
    }
}

/// Read the catalog `/plugins` shows: every added marketplace's plugins,
/// then those of the marketplaces `found` without being added
/// (`docs/config/agents-dir.md`), what is installed, and what is on in the
/// directory `project`.
#[must_use]
pub fn build_catalog(
    store: &PluginStore,
    project: &str,
    found: &[FoundMarketplace],
) -> PluginCatalog {
    let registry = match store.registry() {
        Ok(registry) => registry,
        Err(error) => {
            return PluginCatalog {
                error: Some(error),
                ..PluginCatalog::default()
            };
        }
    };
    let lister = Lister {
        store,
        registry: &registry,
        project,
    };
    let mut catalog = PluginCatalog::default();
    let mut names: Vec<(PluginId, String)> = Vec::new();
    for (name, read) in store.catalogs(&registry) {
        let record = &registry.marketplaces[&name];
        let mut market = CatalogMarketplace {
            name: name.clone(),
            record: Arc::new(record.clone()),
            source: record.source.label(),
            git: record.source.is_git(),
            description: None,
            owner: None,
            revision: record.revision.clone(),
            updated_at: record.updated_at,
            root: store.marketplace_root(&name, record),
            plugins: 0,
            installed: registry.plugins_of(&name).len(),
            error: None,
            notes: Vec::new(),
            found: None,
        };
        match read {
            Err(error) => market.error = Some(error),
            Ok((root, listing)) => {
                lister.list(&mut market, &root, &listing, &mut catalog, &mut names);
            }
        }
        catalog.marketplaces.push(market);
    }
    for found in found {
        // A found directory that is an added marketplace is that one.
        if catalog
            .marketplaces
            .iter()
            .any(|market| !market.git && same_dir(&market.root, &found.root))
        {
            continue;
        }
        let mut market = CatalogMarketplace {
            name: found.found_in.label().to_string(),
            record: Arc::new(MarketplaceRecord {
                addition_id: None,
                source: MarketplaceSource::Local {
                    path: found.root.display().to_string(),
                },
                revision: None,
                updated_at: None,
            }),
            source: found.root.display().to_string(),
            git: false,
            description: None,
            owner: None,
            revision: None,
            updated_at: None,
            root: found.root.clone(),
            plugins: 0,
            installed: 0,
            error: None,
            notes: Vec::new(),
            found: Some(found.found_in),
        };
        match usable(found, &catalog.marketplaces) {
            Err(error) => market.error = Some(error),
            Ok(listing) => {
                market.name.clone_from(&listing.name);
                market.installed = registry.plugins_of(&listing.name).len();
                lister.list(&mut market, &found.root, listing, &mut catalog, &mut names);
            }
        }
        catalog.marketplaces.push(market);
    }
    // An installed plugin its marketplace no longer lists — or whose
    // marketplace is gone — is still installed, and still listed.
    for id in registry.installed() {
        if catalog.plugins.iter().any(|plugin| plugin.id == id) {
            continue;
        }
        let mut plugin = CatalogPlugin {
            display_name: None,
            description: None,
            version: None,
            author: None,
            category: None,
            homepage: None,
            keywords: Vec::new(),
            source: format!("marketplace `{}` no longer lists it", id.marketplace),
            unavailable: Some("its marketplace no longer lists it".to_string()),
            format: None,
            components: None,
            installed: None,
            notes: Vec::new(),
            unread: None,
            id,
        };
        if let Some(namespace) = fill_installed(store, &registry, project, &mut plugin, None, false)
        {
            names.push((plugin.id.clone(), namespace));
        }
        catalog.plugins.push(plugin);
    }
    mark_shadowed(&mut catalog.plugins, names);
    catalog.plugins.sort_by(|a, b| {
        b.installed
            .is_some()
            .cmp(&a.installed.is_some())
            .then_with(|| a.title().to_lowercase().cmp(&b.title().to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    catalog
}

/// What listing a marketplace's plugins reads against: the store, its
/// registry, and the directory whose on/off state the rows show.
struct Lister<'a> {
    store: &'a PluginStore,
    registry: &'a Registry,
    project: &'a str,
}

impl Lister<'_> {
    /// List the plugins of `listing` — the catalog of `market`, whose
    /// entries' paths resolve from `root` — into `catalog`, filling in
    /// `market`'s own facts, and note each installed one's namespace in
    /// `names`.
    fn list(
        &self,
        market: &mut CatalogMarketplace,
        root: &Path,
        listing: &Marketplace,
        catalog: &mut PluginCatalog,
        names: &mut Vec<(PluginId, String)>,
    ) {
        market.description.clone_from(&listing.description);
        market.owner.clone_from(&listing.owner);
        market.plugins = listing.plugins.len();
        market.notes.clone_from(&listing.notes);
        for entry in &listing.plugins {
            let Ok(id) = PluginId::new(&entry.name, &market.name) else {
                continue;
            };
            let mut plugin = CatalogPlugin {
                display_name: entry.display_name.clone(),
                description: entry.description.clone(),
                version: entry.version.clone(),
                author: entry.author.clone(),
                category: entry.category.clone(),
                homepage: entry.homepage.clone(),
                keywords: entry.keywords.clone(),
                source: entry.source.label(),
                unavailable: entry.source.installable().err(),
                format: None,
                components: None,
                installed: None,
                notes: Vec::new(),
                unread: None,
                id,
            };
            match self.registry.plugins.get(&plugin.id.key()) {
                Some(record) => {
                    let update = update_available(record, entry, root);
                    if let Some(namespace) = fill_installed(
                        self.store,
                        self.registry,
                        self.project,
                        &mut plugin,
                        Some(entry),
                        update,
                    ) {
                        names.push((plugin.id.clone(), namespace));
                    }
                }
                None => {
                    // A plugin kept in its marketplace can be read before it
                    // is installed, so the page says what it adds — and what
                    // it runs — before it is chosen. Here only its manifest,
                    // for the row: what it adds is most of the reading, and
                    // the page shows it for one plugin at a time.
                    if let PluginSource::Local { path } = &entry.source {
                        let folder = root.join(path);
                        match read_manifest(&folder, Some(entry)) {
                            Ok((manifest, _)) => {
                                plugin.format = Some(manifest.format);
                                plugin.notes.clone_from(&manifest.notes);
                                // The copy read here is the one an install
                                // takes, so its version is the one on offer.
                                fill_from(&mut plugin, &manifest, true);
                                plugin.unread = Some(Box::new(UnreadPlugin {
                                    root: folder,
                                    entry: entry.clone(),
                                }));
                            }
                            Err(reason) => plugin.unavailable = Some(reason),
                        }
                    }
                }
            }
            catalog.plugins.push(plugin);
        }
    }
}

/// The catalog of `found` when it can be offered under its own name — or
/// why it cannot: it will not read, its name is not one a marketplace may
/// have or is reserved, or a marketplace `listed` already has it (one the
/// user added, or the home folder's). Plugin ids are `plugin@marketplace`,
/// so a second marketplace of one name would offer its own copy of a plugin
/// installed from the first (`docs/config/agents-dir.md`).
fn usable<'a>(
    found: &'a FoundMarketplace,
    listed: &[CatalogMarketplace],
) -> Result<&'a Marketplace, String> {
    let listing = found.catalog.as_ref().map_err(Clone::clone)?;
    let name = &listing.name;
    validate_name(name).map_err(|reason| format!("invalid marketplace name `{name}`: {reason}"))?;
    check_reserved(
        name,
        &MarketplaceSource::Local {
            path: found.root.display().to_string(),
        },
    )?;
    if let Some(taken) = listed.iter().find(|market| market.name == *name) {
        return Err(match taken.found {
            Some(found_in) => format!("named `{name}`, like the marketplace {}", found_in.phrase()),
            None => format!(
                "named `{name}`, like the marketplace added from {} — remove that one to offer \
                 this one",
                taken.source
            ),
        });
    }
    Ok(listing)
}

/// An installed plugin's state and what its installed copy holds.
fn fill_installed(
    store: &PluginStore,
    registry: &Registry,
    project: &str,
    plugin: &mut CatalogPlugin,
    entry: Option<&MarketplaceEntry>,
    update: bool,
) -> Option<String> {
    let key = plugin.id.key();
    let record = registry.plugins.get(&key)?;
    let in_place = record.root.is_some();
    let mut state = InstalledState {
        record: Arc::new(record.clone()),
        version: record.version.clone(),
        enabled: registry.is_enabled(project, &key),
        update,
        error: None,
        in_place,
    };
    let root = store.plugin_root(&plugin.id, record);
    let data = store.layout.data_dir(&plugin.id);
    let mut namespace = None;
    // One loaded in place reads as a session reads it: its entry is the
    // manifest of a directory that has none.
    let fallback = entry.filter(|_| in_place);
    match read_plugin(&plugin.id, &root, &data, fallback) {
        Ok(package) => {
            describe(plugin, &package);
            // The installed copy's version is the installed one, never the
            // one on offer — which is what an update compares against.
            fill_from_manifest(plugin, &package, false);
            if in_place {
                // In place, what is loaded is what the folder says now.
                state.version = package
                    .manifest
                    .version
                    .clone()
                    .or_else(|| entry.and_then(|entry| entry.version.clone()))
                    .or(state.version);
            }
            if state.enabled {
                namespace = Some(package.namespace().to_string());
            }
        }
        Err(error) => state.error = Some(error),
    }
    plugin.installed = Some(state);
    namespace
}

/// Mark every enabled plugin a session does not load because an earlier one
/// (in id order, [`load_enabled`]'s) is on under the same name.
fn mark_shadowed(plugins: &mut [CatalogPlugin], mut names: Vec<(PluginId, String)>) {
    names.sort();
    let mut first: Vec<(&str, &PluginId)> = Vec::new();
    for (id, namespace) in &names {
        match first.iter().find(|(name, _)| name == namespace) {
            Some((_, earlier)) => {
                let message = shadowed_message(earlier, namespace);
                if let Some(state) = plugins
                    .iter_mut()
                    .find(|plugin| plugin.id == *id)
                    .and_then(|plugin| plugin.installed.as_mut())
                {
                    state.error = Some(message);
                }
            }
            None => first.push((namespace, id)),
        }
    }
}

/// Why a plugin is not loaded when `earlier` is on under its `namespace`.
fn shadowed_message(earlier: &PluginId, namespace: &str) -> String {
    format!("not loaded — {earlier} is on under the same name, `{namespace}`; turn one off")
}

/// What a read copy says about itself fills what the marketplace entry did
/// not — and, for the copy an install would take (`offered`), its version.
fn fill_from_manifest(plugin: &mut CatalogPlugin, package: &PluginPackage, offered: bool) {
    fill_from(plugin, &package.manifest, offered);
}

/// [`fill_from_manifest`] from the manifest alone.
fn fill_from(plugin: &mut CatalogPlugin, manifest: &PluginManifest, offered: bool) {
    let fill = |field: &mut Option<String>, value: &Option<String>| {
        if field.is_none() {
            field.clone_from(value);
        }
    };
    fill(&mut plugin.display_name, &manifest.display_name);
    fill(&mut plugin.description, &manifest.description);
    fill(&mut plugin.author, &manifest.author);
    fill(&mut plugin.homepage, &manifest.homepage);
    if offered {
        fill(&mut plugin.version, &manifest.version);
    }
}

/// Copy what a read package holds onto its catalog row.
fn describe(plugin: &mut CatalogPlugin, package: &PluginPackage) {
    plugin.format = Some(package.manifest.format);
    plugin.components = Some(package.components.summary());
    plugin.notes.clone_from(&package.manifest.notes);
    plugin
        .notes
        .extend(package.components.notes.iter().cloned());
}

/// Read what `plugin` adds, when the catalog left it to be read — the page
/// asks as it shows the plugin: its contents, its format and what reading it
/// said, or why it cannot be installed after all. A plugin already read, or
/// with nothing to read, is left as it is.
pub fn read_contents(store: &PluginStore, plugin: &mut CatalogPlugin) {
    let Some(unread) = plugin.unread.take() else {
        return;
    };
    let data = store.layout.data_dir(&plugin.id);
    match read_plugin(&plugin.id, &unread.root, &data, Some(&unread.entry)) {
        Ok(package) => {
            describe(plugin, &package);
            fill_from_manifest(plugin, &package, true);
        }
        Err(reason) => plugin.unavailable = Some(reason),
    }
}

/// One MCP server a plugin adds, with where it is declared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedServer {
    /// The plugin's id.
    pub plugin: String,
    pub server: PluginServer,
    /// The file it is reviewed and shown under: the plugin's MCP file.
    pub source: PathBuf,
}

/// What a session takes from the plugins it has on.
#[derive(Debug, Clone, Default)]
pub struct LoadedPlugins {
    pub packages: Vec<PluginPackage>,
    /// Plugins that could not be read, by id, with why.
    pub errors: Vec<String>,
}

impl LoadedPlugins {
    /// A runtime reload follows a successful write. Unlike a first launch,
    /// absence of its registry is not an empty installation list.
    ///
    /// # Errors
    /// The registry or an enabled package is unavailable. Use
    /// [`PluginRefresh::read`] to reconcile partial reads with resident state.
    pub fn reload(store: &PluginStore, project: &str) -> Result<Self, String> {
        Self::for_chat(store, project, true)
    }

    /// Load one snapshot for a new resident chat under its shared store lock.
    /// With no known installations, a missing file can simply mean first use.
    ///
    /// # Errors
    /// A registry error or an unavailable package prevents startup. A
    /// readable but invalid definition remains a per-package diagnostic.
    pub fn for_chat(store: &PluginStore, project: &str, known_store: bool) -> Result<Self, String> {
        let registry = if known_store {
            store.published_registry()?
        } else {
            store.registry()?
        };
        load_registry(store, project, registry).complete()
    }

    /// Without a readable registry, a committed disable, removal or update
    /// only proves that the exact previously selected copies must stop.
    pub fn withdraw(
        &mut self,
        affected: &std::collections::BTreeMap<String, Arc<InstalledRecord>>,
    ) -> bool {
        let before = self.packages.len();
        self.packages.retain(|package| {
            affected
                .get(&package.id.key())
                .is_none_or(|old| Some(old) != package.installation())
        });
        self.packages.len() != before
    }

    /// While a writer owns the package tree, the atomic registry can still
    /// revoke an installation, never authorize loading a new one. Return
    /// whether the caller needs to withdraw anything from its registries.
    pub fn retain_enabled(&mut self, registry: &Registry, project: &str) -> bool {
        let before = self.packages.len();
        self.packages.retain(|package| {
            let key = package.id.key();
            registry.plugins.get(&key).is_some_and(|current| {
                package.installation.as_deref() == Some(current)
                    && registry.is_enabled(project, &key)
            })
        });
        self.packages.len() != before
    }

    /// Every skill the plugins add — commands included — in plugin order.
    #[must_use]
    pub fn skills(&self) -> Vec<SkillMetadata> {
        self.packages
            .iter()
            .flat_map(|package| package.components.skills.iter().cloned())
            .collect()
    }

    /// Every subagent type the plugins add.
    #[must_use]
    pub fn agents(&self) -> Vec<AgentDefinition> {
        self.packages
            .iter()
            .flat_map(|package| package.components.agents.iter().cloned())
            .collect()
    }

    /// Every hooks source the plugins add, each stamped with its file and
    /// its plugin's directories.
    #[must_use]
    pub fn hooks(&self) -> Vec<PluginHooks> {
        self.packages
            .iter()
            .flat_map(|package| package.components.hooks.iter().cloned())
            .collect()
    }

    /// Every hooks file merged into one — what `/hooks` and the runner see
    /// of the plugins, before trust.
    #[must_use]
    pub fn merged_hooks(&self) -> HooksFile {
        self.hooks()
            .iter()
            .fold(HooksFile::default(), |merged, hooks| {
                merged.merged(&hooks.file)
            })
    }

    /// Every MCP server the plugins add.
    #[must_use]
    pub fn servers(&self) -> Vec<LoadedServer> {
        self.packages
            .iter()
            .flat_map(|package| {
                let file = match package.manifest.format {
                    PluginFormat::AgentPlugin => AGENT_PLUGIN_MCP_FILE,
                    PluginFormat::Codex | PluginFormat::ClaudeCode => LEGACY_MCP_FILE,
                };
                let source = package.root.join(file);
                package
                    .components
                    .servers
                    .iter()
                    .map(move |server| LoadedServer {
                        plugin: package.id.key(),
                        server: server.clone(),
                        source: source.clone(),
                    })
            })
            .collect()
    }
}

/// Read every installed plugin that is on in the directory `project`. Each
/// one's data directory is made here when it has servers to start in it.
#[must_use]
pub fn load_enabled(store: &PluginStore, project: &str) -> LoadedPlugins {
    match store.registry() {
        Ok(registry) => load_registry(store, project, registry).loaded,
        Err(error) => LoadedPlugins {
            errors: vec![error],
            ..LoadedPlugins::default()
        },
    }
}

/// A committed read may be incomplete even though the registry parsed.
/// Preserve the exact unavailable installations, not a second registry.
#[derive(Debug, Clone, Default)]
pub struct PluginRefresh {
    loaded: LoadedPlugins,
    missing: Vec<(PluginId, Arc<InstalledRecord>, usize)>,
}

impl PluginRefresh {
    fn complete(self) -> Result<LoadedPlugins, String> {
        if let Some((_, _, index)) = self.missing.first() {
            return Err(self.loaded.errors[*index].clone());
        }
        Ok(self.loaded)
    }

    /// Read all enabled packages under the shared lock, leaving transient
    /// failures pending while other changes take effect.
    ///
    /// # Errors
    /// The published registry is unavailable or invalid.
    pub fn read(store: &PluginStore, project: &str) -> Result<Self, String> {
        Ok(load_registry(store, project, store.published_registry()?))
    }

    /// A successful registry read is not enough to finish these jobs.
    #[must_use]
    pub fn needs_retry(&self) -> bool {
        !self.missing.is_empty()
    }

    /// An in-place edit may need a review even without an install job.
    #[must_use]
    pub fn missing_local(&self) -> bool {
        self.missing
            .iter()
            .any(|(_, record, _)| record.root.is_some())
    }

    /// Is this exact job still waiting on a package read?
    #[must_use]
    pub fn waiting_on(&self, id: &PluginId, record: &InstalledRecord) -> bool {
        self.missing
            .iter()
            .any(|(key, installed, _)| key == id && installed.as_ref() == record)
    }

    /// Carry forward only this resident's previously loaded copy of an
    /// unreadable package. Never supply a sibling's cached capabilities.
    #[must_use]
    pub fn for_resident(mut self, previous: &LoadedPlugins) -> LoadedPlugins {
        for (id, record, _) in self.missing {
            if let Some(old) = previous
                .packages
                .iter()
                .find(|p| p.id == id && p.installation() == Some(&record))
            {
                // Registry::installed orders the full `name@market` key,
                // not the two fields of PluginId independently.
                let key = id.key();
                let index = self.loaded.packages.partition_point(|p| p.id.key() < key);
                if self.loaded.packages[..index]
                    .iter()
                    .any(|p| p.namespace() == old.namespace())
                {
                    continue;
                }
                self.loaded
                    .packages
                    .retain(|p| p.namespace() != old.namespace());
                self.loaded.packages.insert(index, old.clone());
            }
        }
        self.loaded
    }
}

fn load_registry(store: &PluginStore, project: &str, mut registry: Registry) -> PluginRefresh {
    let mut snapshot = PluginRefresh::default();
    let loaded = &mut snapshot.loaded;
    let mut cache = CatalogCache::default();
    for id in registry.installed() {
        let key = id.key();
        if !registry.is_enabled(project, &key) {
            continue;
        }
        let data = store.layout.data_dir(&id);
        match store.read_installed(&registry, &id, &mut cache) {
            Ok(mut package) => {
                // Everything a plugin adds is named after it, so a second of
                // one name would share every name with the first.
                if let Some(first) = loaded
                    .packages
                    .iter()
                    .find(|loaded| loaded.namespace() == package.namespace())
                {
                    loaded.errors.push(format!(
                        "{id}: {}",
                        shadowed_message(&first.id, package.namespace())
                    ));
                    continue;
                }
                if !package.components.servers.is_empty() {
                    let _ = std::fs::create_dir_all(&data);
                }
                // The registry is local to this load; share the record
                // across chats without copying its strings on every clone.
                package.installation = registry.plugins.remove(&key).map(Arc::new);
                loaded.packages.push(package);
            }
            Err(error) => {
                if matches!(error, PackageError::Unavailable(_))
                    && let Some(record) = registry.plugins.remove(&key)
                {
                    snapshot
                        .missing
                        .push((id.clone(), Arc::new(record), loaded.errors.len()));
                }
                loaded.errors.push(format!("{id}: {}", error.message()));
            }
        }
    }
    snapshot
}
