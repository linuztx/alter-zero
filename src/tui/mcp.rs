//! The `/mcp` manager's boundary half (`docs/extensions/mcp.md`): building the
//! [`McpManager`] from the config files at bootstrap, opening the menu over
//! its snapshot, applying the menu's typed operations, and folding the MCP
//! event channel's reports back into the app.

use std::collections::BTreeSet;
use std::path::Path;

use alter_zero::app::{McpOp, ToastKind};
use alter_zero::llm::mcp::{AuthError, EnteredClient, McpEvent, McpHold, McpSources};
use alter_zero::mcp::{self, ElicitAnswer};

use super::Session;
use super::{config, host};

/// `c` on the page a server sends the user to — the sign-in page's
/// `Copied authorization URL` sibling.
pub(crate) const LINK_COPIED_NOTICE: &str = "Copied the link to clipboard";

/// Gather everything the manager is built from: the user file parsed here,
/// the project files taken from the bootstrap-read project layer, scopes
/// merged approval-aware (`docs/config/config-review.md`) — an enabled project
/// server shadows the user's, one waiting for the review or declined is
/// listed but held — plus this project's disabled set, the token-store path,
/// and the timeout knobs. Pure parse/merge over boundary reads. Without a
/// project layer (`ALTER_ZERO_PROJECT_CONFIG` off) no project file
/// contributes at all. Keep a digest of the same read so the first
/// interactive turn can skip merging an unchanged file too.
pub(crate) fn load_mcp_sources(
    cwd: &Path,
    project: &str,
    trust: &super::trust::TrustState,
    plugins: &alter_zero::plugins::LoadedPlugins,
    providers: &alter_zero::llm::ProvidersFile,
) -> (McpSources, Option<String>) {
    let project = project.to_string();
    let user_path = config::mcp_user_file_path();
    let user_contents = user_path
        .as_deref()
        .and_then(|path| std::fs::read_to_string(path).ok());
    let user_file = user_contents.as_deref().map(mcp::parse_mcp_file);
    let disabled = user_contents
        .as_deref()
        .map(|contents| mcp::parse_disabled(contents, &project))
        .unwrap_or_default();
    let declarations = merge_declarations(cwd, trust, plugins, user_path.as_deref(), user_file);
    // The era cache is retired — a connect re-derives the verdict every
    // time now, so the file only ever misleads (`docs/extensions/mcp.md`).
    config::remove_retired_mcp_era_cache();
    // Every provider's key variable — what a project's remote server may not
    // have expanded into its URL or headers. The launch's own read of
    // `providers.toml`, handed in (docs/performance/startup.md).
    let protected_env = providers
        .providers
        .keys()
        .map(|id| config::key_env_name(providers, id))
        .collect();
    let sources = McpSources {
        disabled,
        project,
        user_file: user_path,
        auth_path: config::mcp_auth_path(),
        cwd: Some(cwd.to_path_buf()),
        // This binary, for the tier that detaches a stdio server where no
        // `setsid` binary exists (`docs/tools/tty-detach.md`) — the shells' helper.
        detach_helper: std::env::current_exe().ok(),
        startup_timeout: config::mcp_startup_timeout(),
        tool_timeout: config::mcp_tool_timeout(),
        protected_env,
        ..declarations
    };
    (sources, user_contents.as_deref().and_then(revision))
}

/// A missing file and the CLI's empty-file read are the same revision.
fn revision(contents: &str) -> Option<String> {
    (!contents.is_empty()).then(|| alter_zero::trust::fingerprint(contents.as_bytes()))
}

/// The same approval-aware merge at startup and on reload. Only the
/// personal file is fresh. A checkout cannot change what was reviewed.
fn merge_declarations(
    cwd: &Path,
    trust: &super::trust::TrustState,
    plugins: &alter_zero::plugins::LoadedPlugins,
    user_path: Option<&Path>,
    user_file: Option<mcp::McpFile>,
) -> McpSources {
    let home = host::home_dir();
    let user_display = user_path
        .map(|path| alter_zero::ui::display_cwd(path, home.as_deref()))
        .unwrap_or_else(|| "~/.alter-zero/mcp.json".to_string());
    // Where each project server stands with the review, and so which of
    // each file's servers may run.
    let reviews = trust.server_reviews();
    let approved = |path: &Path| -> BTreeSet<String> {
        let source = path.display().to_string();
        reviews
            .iter()
            .filter(|review| review.source == source && review.trust.approved())
            .map(|review| review.name.clone())
            .collect()
    };
    // The project files: `(parse, display path, enabled names)` per file
    // that parsed, plus its parse errors for the toast.
    let mut errors = Vec::new();
    let scoped = |file: Option<&super::trust::ProjectFile<mcp::McpFile>>,
                  errors: &mut Vec<String>| {
        let file = file?;
        let display = alter_zero::ui::display_cwd(&file.path, home.as_deref());
        match &file.parsed {
            Ok(parsed) => {
                errors.extend(
                    parsed
                        .errors
                        .iter()
                        .map(|error| format!("{display}: {error}")),
                );
                Some((parsed.clone(), display, approved(&file.path)))
            }
            Err(error) => {
                errors.push(format!("{display}: {error}"));
                None
            }
        }
    };
    let layer = trust.project.as_ref();
    let alter = scoped(layer.and_then(|l| l.mcp_alter.as_ref()), &mut errors);
    let compat = scoped(layer.and_then(|l| l.mcp_compat.as_ref()), &mut errors);
    if let Some(file) = user_file.as_ref() {
        errors.extend(
            file.errors
                .iter()
                .map(|error| format!("{user_display}: {error}")),
        );
    }
    let (mut entries, held_names) = mcp::merge_project_scopes(
        alter
            .as_ref()
            .map(|(file, display, enabled)| (file, display.as_str(), enabled)),
        compat
            .as_ref()
            .map(|(file, display, enabled)| (file, display.as_str(), enabled)),
        user_file.as_ref().map(|file| (file, user_display.as_str())),
    );
    // A held server waits for the review when it is new or changed, and is
    // disabled when the user said so.
    let mut held: std::collections::BTreeMap<String, McpHold> = held_names
        .into_iter()
        .map(|name| {
            let review = reviews
                .iter()
                .any(|r| r.name == name && r.trust.needs_review());
            let hold = if review {
                McpHold::Review
            } else {
                McpHold::Declined
            };
            (name, hold)
        })
        .collect();
    // The enabled plugins' servers (`docs/extensions/plugins.md`), after every
    // configured one — a name the user or the project already uses stays
    // theirs — each held until the review has passed it.
    let (plugin_entries, plugin_held) = super::plugins::plugin_mcp_entries(trust, plugins, cwd);
    for entry in plugin_entries {
        if entries.iter().any(|taken| taken.name == entry.name) {
            errors.push(format!(
                "{}: the MCP server `{}` is not started — the name is already in use",
                entry.config_path, entry.name
            ));
            continue;
        }
        if let Some(hold) = plugin_held.get(&entry.name) {
            held.insert(entry.name.clone(), *hold);
        }
        entries.push(entry);
    }
    McpSources {
        entries,
        errors,
        held,
        ..Default::default()
    }
}

impl Session<'_> {
    /// Like the skills rescan, at the two places that need fresh data.
    /// Skip the merge on unchanged bytes, including repeat errors. Never
    /// change the declarations under a decision already on screen.
    pub(crate) fn rescan_mcp(&mut self) {
        if self.headless || self.app.config_review.is_some() {
            return;
        }
        let Some(path) = config::mcp_user_file_path() else {
            return;
        };
        let read = super::mcp_cli::read_user_file(&path);
        let current = match &read {
            Ok(text) => revision(text),
            Err(error) => Some(error.clone()),
        };
        if self.mcp_revision != current {
            self.mcp_revision = current;
            let before = self.mcp.config_errors();
            let updated = read.and_then(|text| {
                let file = mcp::McpFile::parse(&text)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                let mut sources = merge_declarations(
                    &self.cwd,
                    &self.trust,
                    &self.plugins,
                    Some(&path),
                    Some(file),
                );
                sources.disabled =
                    mcp::parse_disabled(&text, &self.started_in.display().to_string());
                Ok(sources)
            });
            self.mcp.refresh_servers(updated);
            self.sync_setting_availability();
            // As for a /mcp operation, the manager posts Changed. A
            // submitted prompt also checks for it before spawning.
            if self.mcp.config_errors() != before {
                self.report_mcp_errors();
            }
        }
        if self.mcp.is_active() && !self.mcp.user_reviews().is_empty() {
            self.open_servers_review();
        }
    }

    /// `/mcp`: open the manager over the live snapshot — the
    /// `open_skills_menu` injection seam. It opens with MCP off too (the
    /// `/settings` **MCP** row), the `/hooks` and `/skills` rule: the list
    /// says so, and each server's own switch still moves.
    pub(crate) fn open_mcp_menu(&mut self) {
        self.rescan_mcp();
        let snapshot = self.mcp.snapshot();
        self.app.open_mcp_menu(snapshot);
    }

    /// The `/settings` **MCP** row (`docs/extensions/mcp.md`): connect every enabled
    /// server, or stop them all — each keeps its own `/mcp` switch either
    /// way. The offered tools and the servers' instructions follow at once
    /// (`sync_mcp` rebuilds the next turn's backend when the set moved;
    /// servers that connect later rebuild it as their events land), and
    /// turned on over project servers that wait for the startup review, the
    /// review asks now — the **Hooks** row's rule (`docs/config/config-review.md`).
    pub(crate) fn apply_mcp_setting(&mut self, on: bool) {
        self.mcp.set_active(on);
        self.sync_mcp();
        if on {
            self.open_servers_review();
        }
    }

    /// Take what the MCP servers offer now: the tools the next request
    /// carries, the skills that join the ones found here
    /// (`docs/extensions/mcp-skills.md`), and the listings that name either.
    pub(crate) fn sync_mcp(&mut self) {
        self.models.refresh_mcp();
        if self.skill_registry.set_served(self.mcp.served_skills()) {
            // A server's can be the session's first skill, which gives the
            // **Skills** row something to turn off and the tool a use. The
            // row's availability goes first, as in `rescan_skills`.
            self.sync_setting_availability();
            self.models.refresh_skills();
        }
        self.sync_listings();
    }

    /// Apply one `/mcp` operation against the live manager. Connection work
    /// runs on the manager's worker threads — nothing here blocks the loop.
    pub(crate) fn apply_mcp_op(&mut self, op: McpOp) {
        let manager = self.mcp.clone();
        match op {
            McpOp::Reconnect { server } => manager.reconnect(&server),
            McpOp::SetDisabled { server, disabled } => {
                let state = if disabled { "disabled" } else { "enabled" };
                // A project server's on/off is the review's decision, kept in
                // trust.json (`docs/config/config-review.md`); a user server's is the
                // user file's per-directory set.
                if !self.set_project_server(&server, !disabled)
                    && let Err(error) = manager.set_disabled(&server, disabled)
                {
                    self.toast(
                        format!("{server} {state} for this session only — {error}"),
                        ToastKind::Error,
                    );
                    return;
                }
                self.toast(format!("{server} {state}"), ToastKind::Info);
            }
            McpOp::Authenticate { server } => manager.authenticate(&server),
            McpOp::ClearAuth { server } => match manager.clear_auth(&server) {
                Ok(()) => self.toast(
                    format!("Cleared authentication for {server}"),
                    ToastKind::Info,
                ),
                Err(error) => self.toast(
                    format!("Couldn't clear authentication for {server}: {error}"),
                    ToastKind::Error,
                ),
            },
            McpOp::CancelAuth => manager.cancel_auth(),
            McpOp::CopyAuthUrl { url } => self.copy_for_mcp(&url, "Copied authorization URL"),
            McpOp::SubmitAuthUrl { text } => manager.submit_auth_paste(&text),
            // The client form, submitted: kept with the tokens, then the
            // sign-in again — a client that can't be kept comes back as a
            // failed sign-in on the page (`docs/extensions/mcp.md`).
            McpOp::SaveAuthClient {
                server,
                issuer,
                client_id,
                client_secret,
                keep_secret,
                callback_port,
            } => manager.save_client(
                &server,
                &EnteredClient {
                    issuer,
                    client_id,
                    client_secret: client_secret.map(|secret| secret.expose().to_string()),
                    keep_secret,
                    callback_port,
                },
            ),
            // The form over the client on hand, once a worker has found the
            // server's authorization server (`docs/extensions/mcp.md`).
            McpOp::LookUpAuthClient { server } => manager.look_up_client(&server),
            McpOp::ForgetAuthClient { server } => match manager.forget_client(&server) {
                Ok(()) => self.toast(
                    format!("Forgot the OAuth client for {server}"),
                    ToastKind::Info,
                ),
                Err(error) => self.toast(
                    format!("Couldn't forget the OAuth client for {server}: {error}"),
                    ToastKind::Error,
                ),
            },
        }
    }

    /// Copy `text` for an `/mcp` page, saying `done` — the `/copy` seam
    /// (`Session::copy_text`, `docs/slash-commands/copy.md`), so the copy reaches a
    /// terminal at the far end of SSH or tmux too.
    pub(crate) fn copy_for_mcp(&mut self, text: &str, done: &str) {
        match self.copy_text(text) {
            Ok(()) => self.toast(done, ToastKind::Info),
            Err(_) => self.toast("Copy failed", ToastKind::Error),
        }
    }

    /// One MCP event off the channel: re-inject the snapshot (the open menu
    /// re-clamps in place), fold auth progress into the auth page, and
    /// re-attach the backend when the offered tool set flipped. What a
    /// server asks the user changes none of that: it opens and closes its
    /// modal alone (`docs/extensions/mcp-elicitation.md`). Nor do the tasks
    /// it runs, which go with the background shells (`super::background`).
    pub(crate) fn on_mcp_event(&mut self, event: McpEvent) {
        match event {
            McpEvent::Changed => {}
            McpEvent::Question(question) => {
                self.app.open_elicit(question);
                return self.frame.schedule_frame();
            }
            McpEvent::Withdrawn(id) => {
                self.app.withdraw_elicit(id);
                return self.frame.schedule_frame();
            }
            // The server saw the user finish on its page, which answers the
            // question that sent them there.
            McpEvent::PageDone { server, page } => {
                for question in self.app.finish_elicit_page(&server, &page) {
                    question.answer(ElicitAnswer::Accept(None));
                }
                return self.frame.schedule_frame();
            }
            McpEvent::TaskStarted(start) => return self.on_task_started(start),
            McpEvent::TaskNews { id, message } => return self.on_task_news(&id, &message),
            McpEvent::TaskEnded { id, end } => return self.on_task_ended(&id, &end),
            McpEvent::AuthUrl { server, url } => {
                self.app.set_mcp_auth_url(&server, &url);
            }
            McpEvent::AuthPasteRejected { server, reason } => {
                self.app.reject_mcp_auth_paste(&server, &reason);
            }
            McpEvent::AuthNeedsClient { server, request } => {
                // The open auth page becomes the client form; a page the
                // user already left is told in a toast, in the flow's words
                // for where no page can ask.
                if !self.app.ask_mcp_client(&server, &request) {
                    self.toast(
                        format!("{server}: {}", AuthError::NeedsClient(Box::new(request))),
                        ToastKind::Error,
                    );
                }
            }
            // The lookup's answer: the form, on the page that asked. A page
            // the user has left called the lookup off — nothing to say.
            McpEvent::ClientForm { server, request } => {
                self.app.ask_mcp_client(&server, &request);
            }
            McpEvent::AuthDone { server, ok, detail } => {
                // A failure the open auth page took stays there, whole; only
                // what it did not take — a success, or a page the user
                // already left — is a toast.
                if !self.app.finish_mcp_auth(&server, ok, &detail) {
                    let (text, kind) = if ok {
                        (detail, ToastKind::Info)
                    } else {
                        (format!("{server}: {detail}"), ToastKind::Error)
                    };
                    self.toast(text, kind);
                }
            }
        }
        self.app.update_mcp_snapshot(self.mcp.snapshot());
        // The offered tool set may have flipped (a server connected, failed,
        // was disabled) — re-attach the backend only when it really did (the
        // `refresh_skills` pattern) — and with it the servers' instructions
        // and skills the reminder carries.
        self.sync_mcp();
        self.frame.schedule_frame();
    }

    /// Say that an `mcp.json` entry could not be parsed — at startup, and
    /// again when the `/settings` **MCP** row turns MCP on — the hooks-file
    /// rule: a server that vanishes must never do it quietly
    /// (`docs/extensions/mcp.md`). Nothing while MCP is off, when no server is meant to
    /// run.
    pub(crate) fn report_mcp_errors(&mut self) {
        if !self.mcp.is_active() {
            return;
        }
        let errors = self.mcp.config_errors();
        if let Some(first) = errors.first() {
            let extra = errors.len().saturating_sub(1);
            let text = if extra > 0 {
                format!("MCP config: {first} (+{extra} more)")
            } else {
                format!("MCP config: {first}")
            };
            self.toast(text, ToastKind::Error);
        }
    }
}
