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
use std::time::{Duration, Instant};

use alter_zero::app::{PLUGINS_JOB_DELAY, PluginDone, PluginOp, ToastKind};
use alter_zero::llm::mcp::McpHold;
use alter_zero::mcp::{McpScope, McpServerEntry};
use alter_zero::plugins::{
    FoundMarketplace, LoadedPlugins, PluginCatalog, PluginStore, build_catalog, find_marketplaces,
    load_enabled, parse_marketplace_source, read_contents, with_project_dir,
};
use alter_zero::stream::CancelToken;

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
pub(crate) struct PluginResult {
    // None after the originating page's session has been retired. Its
    // round cannot satisfy or cancel an unrelated page in the new owner.
    round: Option<u64>,
    outcome: Result<PluginDone, String>,
    // None for catalog-only results. A refresh after contention carries
    // no retirements: never replay a removal against a newer installation.
    reload: Option<Vec<String>>,
    // A lock error, as distinct from contention, ends a deferred read.
    refresh_error: Option<String>,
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
/// `project` is the
/// session's directory, where found marketplaces and relative sources are
/// read; `key` is the per-directory key a plugin is turned on or off under
/// (`Session::started_in`).
fn run_op(
    store: &PluginStore,
    op: &PluginOp,
    project: &Path,
    key: &str,
    cancel: &CancelToken,
) -> Result<PluginDone, String> {
    let now = host::unix_secs_signed();
    let done = |message: String, cleanup_warning| PluginDone {
        message,
        marketplace: None,
        cleanup_warning,
    };
    match op {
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
    }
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
            let _ = tx.send(PluginResult {
                round: Some(round),
                refresh_error: None,
                outcome: Err(no_store()),
                reload: None,
            });
            return;
        };
        let cancel = CancelToken::new();
        self.plugin_cancel = Some(cancel.clone());
        let project = self.cwd.clone();
        let key = self.started_in.display().to_string();
        std::thread::spawn(move || {
            let outcome = run_op(&store, &op, &project, &key, &cancel);
            // Only a successful change can retire installed code. Keep
            // just its affected keys, not a catalog or a staged package.
            let reload = match op {
                _ if outcome.is_err() => None,
                PluginOp::Install { id, expected, .. } => {
                    Some(expected.map(|_| id.key()).into_iter().collect())
                }
                PluginOp::SetEnabled { enabled: true, .. } => Some(Vec::new()),
                PluginOp::SetEnabled { id, .. } | PluginOp::Uninstall { id, .. } => {
                    Some(vec![id.key()])
                }
                PluginOp::RemoveMarketplace { members, .. } => Some(members.into_keys().collect()),
                PluginOp::AddMarketplace(_) | PluginOp::UpdateMarketplace { .. } => None,
            };
            let _ = tx.send(PluginResult {
                round: Some(round),
                refresh_error: None,
                outcome,
                reload,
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
                result.round = None;
                if tx.send(result).is_err() {
                    break;
                }
            }
        });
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
        let refresh_peers =
            result.outcome.is_ok() && peers.iter().any(|peer| peer.app.plugins_menu.is_some());
        let need_catalog = self.app.plugins_menu.is_some() || refresh_peers;
        let reload = result.reload.is_some();
        let read = || {
            let catalog = need_catalog.then(|| self.read_plugin_catalog());
            let loaded = reload.then(|| load_plugins(self.plugin_store.as_ref(), &self.started_in));
            (catalog, loaded)
        };
        let (catalog, loaded) = if let Some(store) = &self.plugin_store
            && (need_catalog || reload)
        {
            if let Some(snapshot) = store.try_read_committed(|_| read()) {
                snapshot
            } else if let Some(error) = &result.refresh_error {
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
                // A sibling may be halfway through placement. Enforce
                // committed revocations now without reading that tree or
                // publishing one chat's older packages over another's.
                let store = store.clone();
                if let Some(retired) = &result.reload
                    && !retired.is_empty()
                {
                    for chat in
                        std::iter::once(&mut *self).chain(peers.iter_mut().map(|p| &mut **p))
                    {
                        let packages = &mut chat.plugins.packages;
                        let before = packages.len();
                        packages.retain(|p| !retired.contains(&p.id.key()));
                        if packages.len() != before {
                            chat.reload_plugins(false);
                        }
                    }
                }
                // Complete this job exactly once, including any cleanup
                // warning. The worker only signals a new shared read, not
                // another completion or a snapshot that could go stale.
                let tx = self.plugin_tx.clone();
                std::thread::spawn(move || {
                    let refresh_error = store.wait_for_commit().err();
                    let _ = tx.send(PluginResult {
                        round: None,
                        outcome: Ok(PluginDone::default()),
                        reload: reload.then(Vec::new),
                        refresh_error,
                    });
                });
                (None, None)
            }
        } else {
            read()
        };
        let PluginResult { round, outcome, .. } = result;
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
        if let Some(loaded) = loaded {
            self.plugins = loaded;
            self.reload_plugins(true);
            // Share packages, never private reviews or MCP transports.
            for peer in peers {
                peer.plugins.clone_from(&self.plugins);
                peer.reload_plugins(false);
            }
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

    /// Take what is installed and on now into the running session
    /// (`docs/extensions/plugins.md`): the plugins read again; their hooks and servers
    /// handed to the trust layer and from there to the runner and the MCP
    /// manager — a server gone is stopped, one new is held for the review —
    /// their skills and agents re-listed; and, when something that runs
    /// waits for a decision, the review asked at once.
    fn reload_plugins(&mut self, initiating: bool) {
        // The same name can now refer to a different command. Compare the
        // review's exact keys (including source and server fingerprint),
        // not the labels or which kinds of page were already pending.
        let before = initiating.then(|| self.review_pages(true, true));
        // An open page says it on the plugin's own row (`✘ not loaded`): a
        // toast over the page would move it.
        if initiating && self.app.plugins_menu.is_none() {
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
        if let Some(before) = before {
            let mut pages = self.review_pages(true, true);
            for page in &mut pages {
                page.sections.retain_mut(|section| {
                    section.items.retain(|item| {
                        !before
                            .iter()
                            .flat_map(|p| p.items())
                            .any(|prior| prior.key == item.key)
                    });
                    !section.items.is_empty()
                });
            }
            self.app.open_requested_review(pages);
        }
    }
}
