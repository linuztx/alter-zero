//! Plugins at the boundary (`docs/extensions/plugins.md`): reading what the enabled
//! plugins add to the session, reading what the `/plugins` page shows,
//! running its operations on a worker, and taking a change into the running
//! session.
//!
//! The pure side owns the page and its rounds ([`App::open_plugins_menu`],
//! [`App::finish_plugin_job`]); the store's operations
//! ([`PluginStore`]) are pure of the session too. What this module adds is
//! what neither can do: the reads the page shows — the catalog as it opens
//! and as a job lands, a plugin's contents as the page shows it, all on the
//! loop and only while it is open, so nothing about plugins is read at
//! startup or kept once it closes — the thread an install clones on, the
//! token Esc stops it with, the clock the page counts it on — and, after
//! anything that changes what is installed or on, the reload that hands the
//! session's skills, agents, hooks and MCP servers the new set, asking the
//! review about whatever runs and has not been looked at yet.
//!
//! [`App::open_plugins_menu`]: alter_zero::app::App::open_plugins_menu
//! [`App::finish_plugin_job`]: alter_zero::app::App::finish_plugin_job

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use alter_zero::app::{PLUGINS_JOB_DELAY, PluginDone, PluginOp, ReviewKey, ToastKind};
use alter_zero::llm::mcp::McpHold;
use alter_zero::mcp::{McpScope, McpServerEntry};
use alter_zero::plugins::{
    FoundMarketplace, InstalledRecord, LoadedPlugins, PluginCatalog, PluginId, PluginPackage,
    PluginRefresh, PluginStore, build_catalog, find_marketplaces, load_enabled,
    parse_marketplace_source, read_contents, with_project_dir,
};
use alter_zero::stream::CancelToken;
use alter_zero::wake::Bell;
use notify::event::{MetadataKind, ModifyKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher, WatcherKind};
use tokio::sync::mpsc::{UnboundedSender, WeakUnboundedSender};

use super::Session;
use super::config;
use super::host;
use super::trust::TrustState;

/// A finished operation: the round it was asked under, what it did — and
/// whether it may have changed what the session loads, so the reload runs
/// even when the page that asked has closed. No catalog: what the page
/// shows next is read on the loop as this lands, never on the worker, whose
/// thread's heap would keep what the read once held (`docs/performance/memory.md`).
#[derive(Debug)]
pub(crate) enum PluginResult {
    Job {
        // None after the originating page's session has been retired.
        round: Option<u64>,
        outcome: Result<JobDone, String>,
    },
    // Only a request for a fresh shared read, never another job answer.
    Refresh(CancelToken, Result<(), String>),
    PageChanged,
}

#[derive(Debug)]
pub(crate) struct JobDone {
    notice: PluginDone,
    reload: Option<Reload>,
    // If the registry cannot be read, only this job's confirmed previous
    // installations can be withdrawn. Never replay this list on a retry.
    withdrawn: BTreeMap<String, Arc<InstalledRecord>>,
}

/// The originating session's channel identifies it even across focus swaps.
/// Unlike the read's target it never follows a retired chat to its successor.
#[derive(Debug)]
pub(crate) struct Reload {
    owner: WeakUnboundedSender<PluginResult>,
    // Includes the managed root's generation and distinguishes even
    // two installs of the same user-owned directory.
    loaded: Option<(PluginId, Arc<InstalledRecord>)>,
}

impl Reload {
    fn is_from(&self, chat: &Session<'_>) -> bool {
        self.owner
            .upgrade()
            .is_some_and(|tx| tx.same_channel(&chat.plugin_tx))
    }
}

// Cleanup runs outside the commit lock. Results need not arrive in
// publication order, so deduplicate only the same installation.
fn remember_reload(jobs: &mut Vec<Reload>, change: Reload) {
    jobs.retain(|old| old.loaded != change.loaded);
    jobs.insert(0, change);
}

/// Route each new definition to the job that loaded its package, not the
/// chat that happened to read it. A stale copy must not claim its replacement.
fn review_owner<'a>(
    jobs: &'a [Reload],
    loaded: &LoadedPlugins,
    key: &ReviewKey,
    previous: &[PluginPackage],
) -> Option<&'a Reload> {
    let package = loaded.packages.iter().find(|package| match key {
        ReviewKey::Hook { source, .. } => package
            .components
            .hooks
            .iter()
            .any(|hooks| hooks.source == Path::new(source)),
        ReviewKey::Server { source, name, .. } => {
            Path::new(source).parent() == Some(&package.root)
                && package
                    .components
                    .servers
                    .iter()
                    .any(|server| server.name == *name)
        }
    })?;
    let record = package.installation()?;
    // An unrelated operation can reveal an edit to a directory already
    // loaded in place, never claim a newly adopted package or managed copy.
    let mut owner = jobs.first().filter(|_| {
        record.root.is_some()
            && previous
                .iter()
                .any(|old| old.id == package.id && old.installation() == Some(record))
    });
    for job in jobs {
        if let Some((id, installed)) = &job.loaded
            && id == &package.id
        {
            if installed == record {
                return Some(job);
            }
            owner = None;
        }
    }
    owner
}

/// At most one outstanding read per project. A broken lock may never be
/// repaired: don't keep a chat (or a retiring chat's forwarder) alive for it.
pub(super) struct PendingRefresh {
    // Only incomplete installations keep a claim after a partial read.
    reloads: Vec<Reload>,
    packages_pending: bool,
    reported: bool,
    token: CancelToken,
    bell: Bell,
    target: Arc<Mutex<WeakUnboundedSender<PluginResult>>>,
}

impl Drop for PendingRefresh {
    fn drop(&mut self) {
        self.token.cancel();
    }
}

impl PendingRefresh {
    pub(super) fn has_runtime_change(&self) -> bool {
        self.packages_pending || !self.reloads.is_empty()
    }

    fn retarget(&self, tx: &UnboundedSender<PluginResult>) {
        *self.target.lock().unwrap_or_else(PoisonError::into_inner) = tx.downgrade();
    }

    /// Keep only claims for the exact installations still missing. Leave
    /// the channel on the current answer for the one-time error notice,
    /// but never ask for trust on the strength of a cached definition.
    fn keep_unread(&mut self, partial: &PluginRefresh, jobs: &mut [Reload]) {
        self.packages_pending = true;
        // An unrelated change can also expose an edit to a local folder.
        // review_owner still checks the previous installation and keys.
        if partial.missing_local()
            && let Some(first) = jobs.first()
        {
            self.reloads.push(Reload {
                owner: first.owner.clone(),
                loaded: None,
            });
        }
        for job in jobs {
            if let Some((id, record)) = &job.loaded
                && partial.waiting_on(id, record)
            {
                self.reloads.push(Reload {
                    owner: job.owner.clone(),
                    loaded: job.loaded.take(),
                });
            }
        }
    }

    fn start(store: PluginStore, reloads: Vec<Reload>, tx: &UnboundedSender<PluginResult>) -> Self {
        let token = CancelToken::new();
        let bell = Bell::new();
        let target = Arc::new(Mutex::new(tx.downgrade()));
        let pending = Self {
            reloads,
            packages_pending: false,
            reported: false,
            token: token.clone(),
            bell: bell.clone(),
            target: Arc::clone(&target),
        };
        std::thread::spawn(move || {
            let _stop = token.wake_on_cancel(&bell.waker());
            let mut retry = Duration::from_millis(250);
            let probe = || {
                store
                    .wait_for_commit()
                    .and_then(|()| store.published_registry().map(drop))
            };
            while !token.is_cancelled() {
                // A writer may be in another process. Wait in the OS, not
                // on the event loop, even after a repair into a busy file.
                let mut result = probe();
                // Subscribe before rechecking, including after the path of
                // a broken symlink changes. Never keep a watch at rest.
                let watch = if result.is_err() {
                    let watch = watch_store(&store, bell.clone());
                    result = probe();
                    watch
                } else {
                    None
                };
                // Retargeting and publication must agree on the receiver.
                // Don't exit on a send to a chat that's just retired.
                {
                    let destination = target.lock().unwrap_or_else(PoisonError::into_inner);
                    let Some(tx) = destination.upgrade() else {
                        break;
                    };
                    if token.is_cancelled()
                        || tx
                            .send(PluginResult::Refresh(token.clone(), result))
                            .is_err()
                    {
                        break;
                    }
                }
                // A successful registry probe does not mean the loop could
                // read every enabled package. Adoption drops the wait and
                // rings this bell; only a still-incomplete read retries.
                if bell.wait(Some(retry)) {
                    retry = Duration::from_millis(250);
                } else {
                    retry = (retry * 2).min(Duration::from_secs(30));
                }
                drop(watch);
            }
        });
        pending
    }
}

/// Watch the registry, the actual lock, and their link targets. Watching
/// the parent also catches atomic replacement. The watch accelerates
/// recovery; the failed read also backs off in case of a missed event.
fn watch_store(store: &PluginStore, bell: Bell) -> Option<RecommendedWatcher> {
    if matches!(RecommendedWatcher::kind(), WatcherKind::PollWatcher) {
        return None;
    }
    let registry = store.layout.registry_file();
    let lock = registry
        .canonicalize()
        .unwrap_or_else(|_| registry.clone())
        .with_file_name(".plugins.lock");
    let mut paths = std::collections::BTreeSet::new();
    for mut path in [registry, lock] {
        loop {
            let parent = path.parent()?.canonicalize().ok()?;
            path = parent.join(path.file_name()?);
            if !paths.insert(path.clone()) || paths.len() > 32 {
                return None;
            }
            if !path.is_symlink() {
                break;
            }
            path = parent.join(path.read_link().ok()?);
        }
    }
    let dirs: std::collections::BTreeSet<_> = paths
        .iter()
        .filter_map(|p| p.parent().map(Path::to_owned))
        .collect();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
        let Ok(event) = result else {
            bell.ring();
            return;
        };
        let access = matches!(
            event.kind,
            EventKind::Access(_)
                | EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime))
        );
        if event.need_rescan() || (!access && event.paths.iter().any(|p| paths.contains(p))) {
            bell.ring();
        }
    })
    .ok()?;
    for dir in dirs {
        watcher.watch(&dir, RecursiveMode::NonRecursive).ok()?;
    }
    Some(watcher)
}

/// What the page says with no config home to keep plugins in.
fn no_store() -> String {
    format!(
        "No config home — set {} or ALTER_ZERO_CONFIG_DIR to keep plugins",
        host::HOME_ENV
    )
}

/// How often the page is redrawn while a job runs, so its clock moves with
/// no other event.
const PLUGIN_JOB_TICK: Duration = Duration::from_secs(1);

/// The plugins on in `project`, read from `store` — none when there is no
/// store or `ALTER_ZERO_PLUGINS` turned them off for the run.
pub(crate) fn load_plugins(store: Option<&PluginStore>, project: &Path) -> LoadedPlugins {
    match store {
        Some(store) if config::plugins_enabled() => {
            load_enabled(store, &project.display().to_string())
        }
        _ => LoadedPlugins::default(),
    }
}

/// The marketplaces found for `project` without being added — the home
/// folder's and the project's `.agents/plugins/marketplace.json`
/// (`docs/config/agents-dir.md`). Read only while the page is open or a job runs,
/// never at startup: the catalogs are the page's to read.
pub(crate) fn found_marketplaces(project: &Path) -> Vec<FoundMarketplace> {
    let home = host::home_dir();
    find_marketplaces(project, home.as_deref())
}

/// The enabled plugins' MCP servers as the manager takes them — each in the
/// plugin scope, shown under its plugin's MCP file — and the ones the review
/// holds: a server never decided on, or changed since, waits for it; one the
/// user turned down stays off.
pub(crate) fn plugin_mcp_entries(
    trust: &TrustState,
    loaded: &LoadedPlugins,
    project: &Path,
) -> (Vec<McpServerEntry>, BTreeMap<String, McpHold>) {
    let reviews = trust.server_reviews();
    let home = host::home_dir();
    let mut entries = Vec::new();
    let mut held = BTreeMap::new();
    for server in loaded.servers() {
        let source = server.source.display().to_string();
        let name = server.server.name;
        let review = reviews
            .iter()
            .find(|review| review.source == source && review.name == name);
        match review.map(|review| &review.trust) {
            Some(trust) if trust.approved() => {}
            Some(trust) if !trust.needs_review() => {
                held.insert(name.clone(), McpHold::Declined);
            }
            _ => {
                held.insert(name.clone(), McpHold::Review);
            }
        }
        // `${CLAUDE_PROJECT_DIR}` is the session's directory (Claude Code's
        // rule) — never in an Agent Plugin's entry, which expands nothing
        // but its two plugin variables.
        let config = if server.server.literal {
            server.server.config
        } else {
            with_project_dir(server.server.config, project)
        };
        entries.push(McpServerEntry {
            name,
            config,
            scope: McpScope::Plugin,
            config_path: alter_zero::ui::display_cwd(&server.source, home.as_deref()),
            literal: server.server.literal,
        });
    }
    (entries, held)
}

/// `{n} {noun}`, the noun plural for anything but one.
fn counted(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("{n} {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// Run `op` against `store` — on the worker — and say what it did.
/// `project` is where found marketplaces and relative sources are read;
/// `key` is the per-directory key a plugin is turned on or off under
/// (`Session::started_in`).
fn run_op(
    store: &PluginStore,
    op: &PluginOp,
    project: &Path,
    key: &str,
    cancel: &CancelToken,
    tx: &UnboundedSender<PluginResult>,
) -> Result<JobDone, String> {
    let now = host::unix_secs_signed();
    let mut loaded = None;
    let done = |message: String, cleanup_warning| PluginDone {
        message,
        marketplace: None,
        cleanup_warning,
    };
    let result = match op {
        PluginOp::Install {
            id,
            expected,
            market,
            found,
        } => {
            // Install and record a found marketplace together. Look it up
            // only for unknown names (`docs/config/agents-dir.md`), so an
            // ordinary install reads no other catalog on this thread
            // (`docs/performance/memory.md`).
            let found = found.then(|| found_marketplaces(project));
            store
                .install_for_record(
                    id,
                    expected.as_deref(),
                    market,
                    found.as_deref(),
                    cancel,
                    now,
                )
                .map(|(installed, added)| {
                    let verb = if installed.replaced {
                        "Updated"
                    } else {
                        "Installed"
                    };
                    let message = match added {
                        Some(added) => format!("{verb} {} — added {}", id.name, added.name),
                        None => format!("{verb} {}", id.name),
                    };
                    loaded = installed
                        .package
                        .installation()
                        .map(|record| (id.clone(), Arc::clone(record)));
                    done(message, installed.cleanup_warning)
                })
        }
        PluginOp::Uninstall { id, expected } => store
            .uninstall_for_install(id, expected)
            .map(|removed| done(format!("Uninstalled {}", id.name), removed.cleanup_warning)),
        PluginOp::SetEnabled {
            id,
            enabled,
            expected,
        } => store
            .set_enabled_for_install(key, id, *enabled, expected)
            .map(|()| {
                if *enabled {
                    loaded = Some((id.clone(), Arc::clone(expected)));
                }
                let state = if *enabled { "Enabled" } else { "Disabled" };
                done(format!("{state} {} in this directory", id.name), None)
            }),
        PluginOp::AddMarketplace(text) => {
            let home = host::home_dir();
            parse_marketplace_source(text, project, home.as_deref())
                .and_then(|source| store.add_marketplace(&source, cancel, now))
                .map(|added| PluginDone {
                    message: if added.already {
                        format!("{} is already added — read again", added.name)
                    } else {
                        format!(
                            "Added {} — {}",
                            added.name,
                            counted(added.plugins, "plugin")
                        )
                    },
                    marketplace: Some(added.name),
                    cleanup_warning: added.cleanup_warning,
                })
        }
        PluginOp::UpdateMarketplace { name, expected } => store
            .update_marketplace_for_record(name, expected, cancel, now)
            .map(|updated| {
                let message = match updated.updates.len() {
                    0 if updated.changed => format!("Updated {}", updated.name),
                    0 => format!("{} is up to date", updated.name),
                    n => format!(
                        "Updated {} — {} to update: {}",
                        updated.name,
                        counted(n, "plugin"),
                        updated.updates.join(", ")
                    ),
                };
                done(message, updated.cleanup_warning)
            }),
        PluginOp::RemoveMarketplace {
            name,
            expected,
            members,
        } => store
            .remove_marketplace_for_records(name, expected, members)
            .map(|removed| {
                let message = if removed.plugins.is_empty() {
                    format!("Removed {name}")
                } else {
                    format!(
                        "Removed {name} and uninstalled {}",
                        counted(removed.plugins.len(), "plugin")
                    )
                };
                done(message, removed.cleanup_warning)
            }),
    }?;
    let mut withdrawn = BTreeMap::new();
    match op {
        PluginOp::Uninstall { id, expected }
        | PluginOp::Install {
            id,
            expected: Some(expected),
            ..
        }
        | PluginOp::SetEnabled {
            id,
            enabled: false,
            expected,
        } => {
            withdrawn.insert(id.key(), Arc::clone(expected));
        }
        PluginOp::RemoveMarketplace { members, .. } => withdrawn.clone_from(members),
        _ => {}
    }
    let reload = !matches!(
        op,
        PluginOp::AddMarketplace(_) | PluginOp::UpdateMarketplace { .. }
    );
    Ok(JobDone {
        notice: result,
        reload: reload.then(|| Reload {
            owner: tx.downgrade(),
            loaded,
        }),
        withdrawn,
    })
}

impl<'t> Session<'t> {
    /// `/plugins`: read the catalog on the loop and open the page on it, so
    /// its first frame has its rows. A few milliseconds even over the two
    /// official catalogs: the read takes what the rows need and leaves what
    /// a plugin adds until the page shows it (`read_shown_plugin`).
    pub(crate) fn open_plugins_menu(&mut self) {
        self.cancel_plugin_job();
        self.plugin_job_started = None;
        let catalog = self.read_plugin_catalog();
        self.app
            .open_plugins_menu(config::plugins_enabled(), catalog);
        // The missed read may belong to a parked chat. Only the event
        // handler sees all peers; an explicit visit works without notify.
        let _ = self.plugin_tx.send(PluginResult::PageChanged);
    }

    pub(crate) fn close_plugins_menu(&mut self) {
        self.cancel_plugin_job();
        // A catalog-only wait is useful only while some page needs it.
        let _ = self.plugin_tx.send(PluginResult::PageChanged);
    }

    /// The catalog as it is on disk now — or, with no config home, one that
    /// says why there is none.
    fn read_plugin_catalog(&self) -> PluginCatalog {
        match &self.plugin_store {
            Some(store) => build_catalog(
                store,
                &self.started_in.display().to_string(),
                &found_marketplaces(&self.cwd),
            ),
            None => PluginCatalog {
                error: Some(no_store()),
                ..PluginCatalog::default()
            },
        }
    }

    /// What the plugin the page shows adds, read before the frame that
    /// shows it — the highlighted row's facts, a plugin's own page — when
    /// the catalog left it to be read: one plugin's files, a fraction of a
    /// millisecond.
    fn read_shown_plugin(&mut self) {
        let Some(mut plugin) = self.app.plugin_to_read().cloned() else {
            return;
        };
        match &self.plugin_store {
            Some(store) => read_contents(store, &mut plugin),
            None => plugin.unread = None,
        }
        self.app.supply_plugin_contents(plugin);
    }

    /// Run the page's operation `op` under `round` on a worker — one at a
    /// time: the page refuses a second while one runs. The worker answers
    /// with what the operation did and nothing it read: the catalog the page
    /// shows next is read on the loop as the answer lands.
    pub(crate) fn run_plugin_op(&mut self, op: PluginOp, round: u64) {
        self.cancel_plugin_job();
        self.plugin_job_started = Some(Instant::now());
        let tx = self.plugin_tx.clone();
        let Some(store) = self.plugin_store.clone() else {
            let _ = tx.send(PluginResult::Job {
                round: Some(round),
                outcome: Err(no_store()),
            });
            return;
        };
        let cancel = CancelToken::new();
        self.plugin_cancel = Some(cancel.clone());
        let project = self.cwd.clone();
        let key = self.started_in.display().to_string();
        std::thread::spawn(move || {
            let outcome = run_op(&store, &op, &project, &key, &cancel, &tx);
            let _ = tx.send(PluginResult::Job {
                round: Some(round),
                outcome,
            });
        });
        self.frame.schedule_frame();
    }

    /// Stop the job running — Esc on the page, the page closing, the app
    /// quitting. A clone or a fetch is killed; the worker still answers, so
    /// an open page learns its job ended.
    pub(crate) fn cancel_plugin_job(&mut self) {
        if let Some(cancel) = self.plugin_cancel.take() {
            cancel.cancel();
        }
    }

    /// Only a locked `/resume` followed by a switch can retire a session
    /// with outstanding plugin results. Forward them until its last worker
    /// drops the sender. The forwarding sender itself keeps this chat live.
    pub(super) fn inherit_plugin_results(
        &self,
        mut results: tokio::sync::mpsc::UnboundedReceiver<PluginResult>,
    ) {
        let tx = self.plugin_tx.clone();
        tokio::spawn(async move {
            while let Some(mut result) = results.recv().await {
                if let PluginResult::Job { round, .. } = &mut result {
                    *round = None;
                }
                if tx.send(result).is_err() {
                    break;
                }
            }
        });
    }

    /// Retarget the wait itself, not just results already en route. Ring
    /// again in case the last wake went to the old queue during retirement.
    pub(super) fn inherit_plugin_refresh(&mut self, pending: Option<PendingRefresh>) {
        if let Some(pending) = pending {
            pending.retarget(&self.plugin_tx);
            pending.bell.ring();
            self.plugin_refresh = Some(pending);
        }
    }

    /// A job answered: hand it to the page — which takes it only while it is
    /// still the job the page waits on, with the catalog read again here,
    /// whatever the job left on disk, cancelled or not; shows what changed in
    /// its rows and says a failure in red — and take any change into the
    /// session. What a page that has closed did not take is a toast instead,
    /// the one place left to say what it did: never one over the page, which
    /// would move it (docs/extensions/plugins.md *No flicker*).
    pub(super) fn on_plugin_result<'a>(
        &mut self,
        result: PluginResult,
        others: impl Iterator<Item = &'a mut Self>,
    ) where
        't: 'a,
    {
        let mut peers: Vec<_> = others
            .filter(|peer| peer.started_in == self.started_in)
            .collect();
        let mut reloads = Vec::new();
        let retrying_packages = matches!(&result, PluginResult::Refresh(..))
            && self
                .plugin_refresh
                .as_ref()
                .is_some_and(|p| p.packages_pending);
        let mut withdrawn = BTreeMap::new();
        let (round, outcome, reload, refresh_error) = match result {
            PluginResult::PageChanged => {
                let open = self.app.plugins_menu.is_some();
                let any_open = open || peers.iter().any(|peer| peer.app.plugins_menu.is_some());
                for chat in std::iter::once(&mut *self).chain(peers.iter_mut().map(|p| &mut **p)) {
                    if !any_open {
                        chat.plugin_refresh.take_if(|p| !p.has_runtime_change());
                    } else if open && let Some(pending) = &chat.plugin_refresh {
                        pending.bell.ring();
                    }
                }
                return;
            }
            PluginResult::Job { round, outcome } => {
                let outcome = outcome.map(|done| {
                    reloads.extend(done.reload);
                    withdrawn = done.withdrawn;
                    done.notice
                });
                (round, outcome, !reloads.is_empty(), None)
            }
            PluginResult::Refresh(token, result) => {
                let Some(pending) = self.plugin_refresh.as_ref().filter(|p| p.token == token)
                else {
                    return;
                };
                (
                    None,
                    Ok(PluginDone::default()),
                    pending.has_runtime_change(),
                    result.err(),
                )
            }
        };
        let refresh_peers =
            outcome.is_ok() && peers.iter().any(|peer| peer.app.plugins_menu.is_some());
        let need_catalog = self.app.plugins_menu.is_some() || refresh_peers;
        let (catalog, loaded) = if let Some(store) = &self.plugin_store
            && (need_catalog || reload)
        {
            let project = self.started_in.display().to_string();
            let snapshot = store.try_read_committed(|store| {
                let loaded = if reload && config::plugins_enabled() {
                    Some(PluginRefresh::read(store, &project)?)
                } else {
                    None
                };
                let catalog = need_catalog.then(|| self.read_plugin_catalog());
                Ok::<_, String>((catalog, loaded))
            });
            if let Some(Ok((catalog, loaded))) = snapshot {
                // A later commit may satisfy an older read. Preserve the
                // same worker (and its backoff) across package failures.
                let mut pending = None;
                if outcome.is_ok() {
                    for slot in std::iter::once(&mut self.plugin_refresh)
                        .chain(peers.iter_mut().map(|p| &mut p.plugin_refresh))
                    {
                        if let Some(mut wait) = slot.take_if(|p| reload || !p.has_runtime_change())
                        {
                            reloads.append(&mut wait.reloads);
                            pending = Some(wait);
                        }
                    }
                }
                if let Some(partial) = loaded.as_ref().filter(|p| p.needs_retry()) {
                    let mut wait = pending.unwrap_or_else(|| {
                        PendingRefresh::start(store.clone(), Vec::new(), &self.plugin_tx)
                    });
                    wait.keep_unread(partial, &mut reloads);
                    wait.retarget(&self.plugin_tx);
                    self.plugin_refresh = Some(wait);
                }
                (catalog, loaded)
            } else if let Some(error) = refresh_error {
                let pending = self.plugin_refresh.as_mut().expect("matched refresh");
                if pending.reported {
                    return;
                }
                pending.reported = true;
                let message = format!("Couldn't reload plugins — {error}");
                if self.app.plugins_menu.is_none() {
                    self.toast(message.clone(), ToastKind::Error);
                }
                let catalog = need_catalog.then(|| PluginCatalog {
                    error: Some(message),
                    ..PluginCatalog::default()
                });
                (catalog, None)
            } else {
                if let Some(pending) = self.plugin_refresh.as_mut().or_else(|| {
                    peers
                        .iter_mut()
                        .find_map(|peer| peer.plugin_refresh.as_mut())
                }) {
                    if let Some(change) = reloads.pop() {
                        remember_reload(&mut pending.reloads, change);
                    }
                    // The writer may have won again after waking the worker.
                    pending.bell.ring();
                } else {
                    self.plugin_refresh = Some(PendingRefresh::start(
                        store.clone(),
                        std::mem::take(&mut reloads),
                        &self.plugin_tx,
                    ));
                }
                // No committed read yet. Withdraw known changes immediately,
                // never load code from a tree in transition. A failed read
                // is not evidence that every installed package disappeared.
                if reload {
                    let registry = store.published_registry();
                    for chat in
                        std::iter::once(&mut *self).chain(peers.iter_mut().map(|p| &mut **p))
                    {
                        let changed = match &registry {
                            Ok(registry) => chat.plugins.retain_enabled(registry, &project),
                            Err(_) => chat.plugins.withdraw(&withdrawn),
                        };
                        if changed {
                            chat.reload_plugins(&[], &[]);
                        }
                    }
                }
                (None, None)
            }
        } else {
            (need_catalog.then(|| self.read_plugin_catalog()), None)
        };
        // A peer's open page gets the catalog but never this job's round.
        if refresh_peers && let Some(catalog) = &catalog {
            for peer in peers.iter_mut().filter(|p| p.app.plugins_menu.is_some()) {
                peer.app.refresh_plugin_catalog(catalog.clone());
                peer.frame.schedule_frame();
            }
        }
        let taken = if let Some(round) = round
            && self.app.plugins_job_round() == Some(round)
        {
            self.plugin_cancel = None;
            self.plugin_job_started = None;
            self.app.finish_plugin_job(round, catalog, &outcome)
        } else {
            if round.is_some() && self.app.plugins_job_round().is_none() {
                self.plugin_cancel = None;
                self.plugin_job_started = None;
            }
            if outcome.is_ok()
                && self.app.plugins_menu.is_some()
                && let Some(catalog) = catalog
            {
                self.app.refresh_plugin_catalog(catalog);
            }
            false
        };
        if !taken {
            match &outcome {
                Ok(done) if done.cleanup_warning.is_none() && !done.message.is_empty() => {
                    self.toast(done.message.clone(), ToastKind::Info);
                }
                Err(error) => self.toast(error.clone(), ToastKind::Error),
                _ => {}
            }
        }
        if let Some(snapshot) = loaded {
            // Share fresh packages, not another chat's fallback or grants.
            for peer in peers {
                peer.adopt_plugins(snapshot.clone(), &reloads, retrying_packages);
            }
            self.adopt_plugins(snapshot, &reloads, retrying_packages);
        }
        // Cleanup failed after commit. Keep the actionable path visible
        // even when the page closed and the reload raised another toast.
        if !taken
            && let Ok(done) = outcome
            && let Some(warning) = done.cleanup_warning
        {
            self.toast(warning, ToastKind::Error);
        }
        self.frame.schedule_frame();
    }

    /// The page's clocks, every draw: how long its job has run, and the wall
    /// clock its ages count from — and, while a job runs, a frame the moment
    /// it has run long enough to be said (`PLUGINS_JOB_DELAY`), then one a
    /// second so the count moves on a page nothing else redraws. First, what
    /// the plugin it shows adds, when that is still to be read.
    pub(crate) fn tick_plugins_page(&mut self) {
        if self.app.plugins_menu.is_none() {
            return;
        }
        self.read_shown_plugin();
        let elapsed = self
            .plugin_job_started
            .map_or(Duration::ZERO, |start| start.elapsed());
        self.app
            .set_plugins_clock(elapsed, host::unix_secs_signed());
        if self.app.plugins_job_round().is_some() && !self.app.view.is_overlay() {
            let next = PLUGINS_JOB_DELAY
                .checked_sub(elapsed)
                .filter(|wait| !wait.is_zero())
                .unwrap_or(PLUGIN_JOB_TICK);
            self.frame.schedule_frame_in(next);
        }
    }

    /// The plugins that could not be read, as one red toast — the first,
    /// and how many more (the agent files' rule).
    pub(crate) fn report_plugin_errors(&mut self) {
        let Some(first) = self.plugins.errors.first() else {
            return;
        };
        let more = self.plugins.errors.len() - 1;
        let tail = if more > 0 {
            format!(" (+{more} more)")
        } else {
            String::new()
        };
        self.toast(
            format!("Plugin not loaded: {first}{tail}"),
            ToastKind::Error,
        );
    }

    fn adopt_plugins(&mut self, snapshot: PluginRefresh, jobs: &[Reload], retrying: bool) {
        let loaded = snapshot.for_resident(&self.plugins);
        if retrying
            && jobs.iter().all(|job| job.loaded.is_none())
            && loaded.packages == self.plugins.packages
            && loaded.errors == self.plugins.errors
        {
            return;
        }
        let previous = std::mem::replace(&mut self.plugins, loaded);
        self.reload_plugins(jobs, &previous.packages);
    }

    /// Take what is installed and on now into the running session
    /// (`docs/extensions/plugins.md`): the plugins read again; their hooks and servers
    /// handed to the trust layer and from there to the runner and the MCP
    /// manager — a server gone is stopped, one new is held for the review —
    /// their skills and agents re-listed; and, when something that runs
    /// waits for a decision, the review asked at once.
    fn reload_plugins(&mut self, reloads: &[Reload], previous: &[PluginPackage]) {
        let initiating = reloads.iter().any(|job| job.is_from(self));
        let in_place = initiating
            && previous
                .iter()
                .any(|p| p.installation().is_some_and(|r| r.root.is_some()));
        let before = in_place.then(|| self.review_pages(true, true));
        // An open page says it on the plugin's own row (`✘ not loaded`): a
        // toast over the page would move it.
        if reloads.first().is_some_and(|job| job.is_from(self)) && self.app.plugins_menu.is_none() {
            self.report_plugin_errors();
        }
        self.trust.set_plugins(&self.plugins);
        if self.app.hooks_menu.is_some() {
            // A removed plugin can change the meaning of a detail index.
            self.open_hooks_menu();
        }
        self.models.set_hooks_file(self.trust.runner_hooks());
        let (entries, held) = plugin_mcp_entries(&self.trust, &self.plugins, &self.cwd);
        let refused = self.mcp.set_plugin_servers(entries, held);
        // Terminal input has priority over the manager's Changed event.
        // Don't leave an Enable action or a form on a retired definition.
        if self.app.mcp_menu.is_some() {
            self.app.update_mcp_snapshot(self.mcp.snapshot());
        }
        for name in refused {
            self.toast(
                format!(
                    "The plugin MCP server `{name}` is not started — the name is already in use"
                ),
                ToastKind::Error,
            );
        }
        self.rescan_skills();
        if let Some(menu) = &mut self.app.skills_menu {
            menu.skills = self.skill_registry.snapshot();
            menu.selected = 0;
        }
        self.rescan_agents();
        self.models.refresh_mcp();
        self.sync_listings();
        self.sync_setting_availability();
        self.frame.schedule_frame();
        let mut pages = self.review_pages(true, true);
        self.trust.retain_offers(&pages);
        if !initiating {
            return;
        }
        for page in &mut pages {
            page.sections.retain_mut(|section| {
                section.items.retain(|item| {
                    if !self.trust.needs_review(&item.key) {
                        return false;
                    }
                    let edited = before.as_ref().is_some_and(|pages| {
                        !pages
                            .iter()
                            .flat_map(|p| p.items())
                            .any(|prior| prior.key == item.key)
                    });
                    review_owner(
                        reloads,
                        &self.plugins,
                        &item.key,
                        if edited { previous } else { &[] },
                    )
                    .is_some_and(|job| job.is_from(self))
                });
                !section.items.is_empty()
            });
        }
        self.offer_review(pages, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alter_zero::plugins::PluginLayout;

    #[test]
    fn a_late_completion_cannot_discard_another_copys_claim() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let id = PluginId::parse("second@demo").unwrap();
        let mut jobs = Vec::new();
        for root in ["second", "first", "first"] {
            remember_reload(
                &mut jobs,
                Reload {
                    owner: tx.downgrade(),
                    loaded: Some((
                        id.clone(),
                        Arc::new(InstalledRecord {
                            install_id: Some(root.into()),
                            ..Default::default()
                        }),
                    )),
                },
            );
        }
        assert_eq!(
            jobs.len(),
            2,
            "the late result discarded the current owner's claim"
        );
    }

    #[test]
    fn adoption_before_the_owners_result_does_not_count_as_a_review() {
        let (_tmp, loaded, page) = server_fixture(false);
        let mut trust = TrustState::default();
        trust.set_plugins(&loaded);
        // A peer's read installed the package here with no request for a
        // decision. Its keys already occur in this chat's pending pages.
        let prior = vec![page];
        let key = &prior[0].items().next().unwrap().key;
        trust.retain_offers(&prior);
        assert!(
            trust.needs_review(key),
            "the peer's read suppressed the owner's review"
        );
        trust.remember_offers(&prior);
        trust.set_plugins(&loaded);
        trust.retain_offers(&prior);
        assert!(!trust.needs_review(key), "repeating a dismissed offer");
        trust.retain_offers(&[]);
        assert!(trust.needs_review(key));
    }

    #[test]
    fn an_existing_local_plugin_cannot_claim_a_new_local_plugins_review() {
        let (_tmp, loaded, page) = server_fixture(true);
        let key = &page.items().next().unwrap().key;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let other = Reload {
            owner: tx.downgrade(),
            loaded: None,
        };
        // Another in-place plugin was already loaded, not this one.
        let jobs = [other];
        assert!(
            review_owner(&jobs, &loaded, key, &[]).is_none(),
            "new package treated as an edit"
        );
        assert!(review_owner(&jobs, &loaded, key, &loaded.packages).is_some());
    }

    fn server_fixture(
        local: bool,
    ) -> (
        tempfile::TempDir,
        LoadedPlugins,
        alter_zero::app::ReviewPage,
    ) {
        let tmp = tempfile::tempdir().unwrap();
        let store = PluginStore::new(PluginLayout::under(tmp.path()), None);
        let id = PluginId::parse("second@demo").unwrap();
        let root = store.layout.installed_dir(&id);
        std::fs::create_dir_all(root.join(".claude-plugin")).unwrap();
        std::fs::write(
            root.join(".claude-plugin/plugin.json"),
            r#"{"name":"second"}"#,
        )
        .unwrap();
        std::fs::write(
            root.join(".mcp.json"),
            r#"{"mcpServers":{"probe":{"command":"sh"}}}"#,
        )
        .unwrap();
        store
            .record(|registry| {
                registry.plugins.insert(
                    id.key(),
                    InstalledRecord {
                        root: local.then(|| root.display().to_string()),
                        ..Default::default()
                    },
                );
            })
            .unwrap();
        let loaded = load_enabled(&store, "/example");
        let mut trust = TrustState::default();
        trust.set_plugins(&loaded);
        let page = trust
            .mcp_page(&["plugin:second:probe".into()], None)
            .unwrap();
        (tmp, loaded, page)
    }

    #[test]
    fn an_unrelated_reload_cannot_claim_a_managed_plugins_pending_review() {
        let (_tmp, loaded, page) = server_fixture(false);
        let key = &page.items().next().unwrap().key;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let first = Reload {
            owner: tx.downgrade(),
            loaded: None,
        };
        assert!(
            review_owner(&[first], &loaded, key, &loaded.packages).is_none(),
            "an unrelated change claimed the managed server"
        );
    }
}
