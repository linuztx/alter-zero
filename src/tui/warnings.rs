//! What isn't working, at the boundary (`docs/screen/warnings.md`): each part
//! of the session hands its state to [`Session::report`] whenever it has
//! looked, and the cell for what is new is committed here.
//!
//! The list, the wording and the page are the library's
//! (`alter_zero::warnings`, `App::set_warnings`). What lives here is where
//! each fact is read: the files at startup and again as a turn starts, the
//! MCP servers as their events land, the recorder and the model at the loop
//! bottom. A headless run has no screen, so what it finds goes to stderr as
//! it is found.

use std::path::Path;
use std::time::Instant;

use alter_zero::app::ToastKind;
use alter_zero::checkpoint::CheckpointRefusal;
use alter_zero::frontmatter::FileError;
use alter_zero::headless as core;
use alter_zero::mcp::McpServerSnapshot;
use alter_zero::project_doc;
use alter_zero::ui;
use alter_zero::warnings::{self, Area, ConfigFile, FileFault, Loaded, Warning};
use ratatui::text::Line;

use super::{Session, config, host};

/// What the launch read and couldn't use, held until there is a session to
/// say it (`Session::report_startup`).
#[derive(Default)]
pub(crate) struct StartupFaults {
    /// The app's own files, looked at before anything writes one of them.
    pub(crate) config: Vec<(ConfigFile, FileFault)>,
    pub(crate) hooks: Option<FileFault>,
    pub(crate) trust: Option<FileFault>,
    /// `secrets.json`, which would not load.
    pub(crate) secrets: bool,
    pub(crate) providers: Vec<String>,
    pub(crate) skills: Vec<FileError>,
    pub(crate) agents: Vec<FileError>,
    /// The app's own skills and agent types it couldn't write, which only a
    /// launch tries.
    pub(crate) builtins: Vec<FileError>,
}

/// The files of the app's own choices, each with its area and where it is.
fn config_files() -> [(ConfigFile, Area, Option<std::path::PathBuf>); 3] {
    [
        (
            ConfigFile::Selection,
            Area::Selection,
            config::settings_file_path(),
        ),
        (
            ConfigFile::Settings,
            Area::Settings,
            config::settings_json_path(),
        ),
        (
            ConfigFile::Permissions,
            Area::Permissions,
            config::permissions_file_path(),
        ),
    ]
}

/// Which of those files hold something their readers take for nothing.
pub(crate) fn config_faults() -> Vec<(ConfigFile, FileFault)> {
    config_files()
        .into_iter()
        .filter_map(|(file, _, path)| Some((file, config::config_fault(file, &path?)?)))
        .collect()
}

impl Session<'_> {
    /// What is wrong with `area` now, in place of what it last said; nothing
    /// once it works. The footer's count and an open `/warnings` page follow
    /// at the next draw, and the cell for what is new at the next loop bottom
    /// that can take one ([`flush_warnings`](Self::flush_warnings)).
    pub(crate) fn report(&mut self, area: Area, warnings: Vec<Warning>) {
        if !self.app.set_warnings(area, warnings) {
            return;
        }
        if self.headless {
            for news in self.app.take_warning_news() {
                super::headless::write(&[core::warning(&news.in_full())]);
            }
            return;
        }
        self.frame.schedule_frame();
    }

    /// Whether `area` last said something is wrong with it.
    fn is_warned(&self, area: Area) -> bool {
        !self.app.warnings().of(area).is_empty()
    }

    /// Everything the launch found wrong, before the first frame, so the
    /// footer counts it from the start. What the MCP servers come to lands
    /// as their events do.
    pub(crate) fn report_startup(&mut self, faults: StartupFaults) {
        let home = host::home_dir();
        let home = home.as_deref();
        for (file, area, path) in config_files() {
            let fault = faults.config.iter().find(|(which, _)| *which == file);
            if let Some(((_, fault), path)) = fault.zip(path) {
                self.report(
                    area,
                    vec![warnings::config_warning(file, &path, home, fault)],
                );
            }
        }
        if let Some((fault, path)) = faults.hooks.zip(config::user_hooks_path()) {
            self.report(
                Area::Hooks,
                vec![warnings::hooks_warning(&path, home, &fault)],
            );
        }
        if let Some((fault, path)) = faults.trust.zip(config::trust_json_path()) {
            self.report(
                Area::Trust,
                vec![warnings::trust_warning(&path, home, &fault)],
            );
        }
        let project_hooks = self
            .trust
            .project_hooks_fault()
            .map(|(path, fault)| warnings::project_hooks_warning(path, home, &fault));
        self.report(Area::ProjectHooks, project_hooks.into_iter().collect());
        if faults.secrets {
            self.sync_secrets_warning();
        }
        self.report_provider_warnings(&faults.providers);
        self.report_skill_errors(&faults.skills);
        self.report_agent_errors(&faults.agents);
        let builtins = warnings::builtins_warning(&faults.builtins, home);
        self.report(Area::Builtins, builtins.into_iter().collect());
        self.report_plugin_errors();
        self.report_mcp_config();
        self.sync_doc_budget();
    }

    /// Look again at what can be put right from outside while the session
    /// runs: the files that were no use at the launch, and the project's
    /// guides. As a turn starts, and as the `/warnings` page opens.
    pub(crate) fn recheck_warnings(&mut self) {
        let home = host::home_dir();
        let home = home.as_deref();
        for (file, area, path) in config_files() {
            self.recheck_file(area, path.as_deref(), |path| {
                let fault = config::config_fault(file, path)?;
                Some(warnings::config_warning(file, path, home, &fault))
            });
        }
        self.recheck_file(Area::Hooks, config::user_hooks_path().as_deref(), |path| {
            let (_, fault) = config::load_hooks(Some(path));
            Some(warnings::hooks_warning(path, home, &fault?))
        });
        self.recheck_file(Area::Trust, config::trust_json_path().as_deref(), |path| {
            let (_, fault) = config::load_trust_file(Some(path));
            Some(warnings::trust_warning(path, home, &fault?))
        });
        let project = self
            .trust
            .project_hooks_fault()
            .map(|(path, _)| path.to_path_buf());
        self.recheck_file(Area::ProjectHooks, project.as_deref(), |path| {
            let (_, fault) = config::load_hooks(Some(path));
            Some(warnings::project_hooks_warning(path, home, &fault?))
        });
        self.sync_doc_budget();
    }

    /// Look again at a file only a launch reads, if it was no use then — one
    /// that broke since was read whole. Put right, it still takes a restart;
    /// gone, it leaves nothing to put right.
    fn recheck_file(
        &mut self,
        area: Area,
        path: Option<&Path>,
        broken: impl FnOnce(&Path) -> Option<Warning>,
    ) {
        if !self.is_warned(area) {
            return;
        }
        let home = host::home_dir();
        let now = path.filter(|path| path.exists()).map(|path| {
            broken(path).unwrap_or_else(|| warnings::restart_warning(path, home.as_deref()))
        });
        self.report(area, now.into_iter().collect());
    }

    /// `/warnings`: the page is open already, over what was known. Look
    /// again at everything that can have been put right since, as `/skills`
    /// walks its roots when it opens.
    pub(crate) fn open_warnings_page(&mut self) {
        self.recheck_warnings();
        self.rescan_skills();
        self.rescan_agents();
        self.rescan_mcp();
        if self.is_warned(Area::Secrets) {
            // What is still wrong with it is on the page that is open.
            let _ = self.reload_secrets();
        }
        if self.is_warned(Area::Providers) {
            let issues = self.models.reload_providers();
            self.report_provider_warnings(&issues);
        }
    }

    /// Enter on a file's warning: its path onto the clipboard.
    pub(crate) fn copy_warning_path(&mut self, path: &str) {
        match self.copy_text(path) {
            Ok(()) => self.toast(format!("Copied {path} to clipboard"), ToastKind::Info),
            Err(reason) => self.toast(format!("Copy failed: {reason}"), ToastKind::Error),
        }
    }

    /// Enter on a server's warning: `/mcp`, on that server's page.
    pub(crate) fn open_mcp_server(&mut self, name: &str) {
        self.open_mcp_menu();
        self.app.show_mcp_server(name);
    }

    /// The skills that couldn't be loaded, whichever walk found them.
    pub(crate) fn report_skill_errors(&mut self, errors: &[FileError]) {
        let home = host::home_dir();
        self.report(
            Area::Skills,
            warnings::load_warnings(Loaded::Skill, errors, home.as_deref()),
        );
    }

    /// The agent definitions that couldn't be, likewise.
    pub(crate) fn report_agent_errors(&mut self, errors: &[FileError]) {
        let home = host::home_dir();
        self.report(
            Area::Agents,
            warnings::load_warnings(Loaded::Agent, errors, home.as_deref()),
        );
    }

    /// What is wrong with `providers.toml`, as of its last read.
    pub(crate) fn report_provider_warnings(&mut self, issues: &[String]) {
        let home = host::home_dir();
        self.report(
            Area::Providers,
            warnings::provider_warnings(issues, home.as_deref()),
        );
    }

    /// The plugins that couldn't be read.
    pub(crate) fn report_plugin_errors(&mut self) {
        let warnings = warnings::plugin_warnings(&self.plugins.errors);
        self.report(Area::Plugins, warnings);
    }

    /// What is wrong in the `mcp.json` files: nothing while MCP is off, when
    /// no server is meant to run.
    pub(crate) fn report_mcp_config(&mut self) {
        let errors = if self.mcp.is_active() {
            self.mcp.config_errors()
        } else {
            Vec::new()
        };
        let home = host::home_dir();
        self.report(
            Area::McpFiles,
            warnings::mcp_config_warnings(&errors, home.as_deref()),
        );
    }

    /// The servers that aren't serving. A headless run names them itself,
    /// once they have settled (`Session::report_mcp_unavailable`).
    pub(crate) fn report_mcp_servers(&mut self, servers: &[McpServerSnapshot]) {
        if self.headless {
            return;
        }
        let warnings = warnings::mcp_warnings(servers, &self.app.warnings().of(Area::Mcp));
        self.report(Area::Mcp, warnings);
    }

    /// Whether `secrets.json` can be used, as the disk has it now.
    pub(crate) fn sync_secrets_warning(&mut self) {
        let home = host::home_dir();
        // One that broke under the session leaves it what it had read.
        let kept = !self.secrets.is_empty();
        let fault = config::secrets_json_path().and_then(|path| {
            let fault = config::file_fault(&path, |text| {
                alter_zero::secrets::parse_secrets_file(text)
                    .map(drop)
                    .map_err(|error| error.to_string())
            })?;
            Some(warnings::secrets_warning(
                &path,
                home.as_deref(),
                &fault,
                kept,
            ))
        });
        self.report(Area::Secrets, fault.into_iter().collect());
    }

    /// Whether the project's guides fit what is read of them.
    pub(crate) fn sync_doc_budget(&mut self) {
        let home = host::home_dir();
        let over = self
            .app
            .settings()
            .project_docs
            .then(|| project_doc::doc_overrun(&self.cwd))
            .flatten()
            .map(|over| warnings::doc_budget_warning(&over, home.as_deref()));
        self.report(Area::Instructions, over.into_iter().collect());
    }

    /// The store turned itself off. Too big a project is a warning, since
    /// something can be done about it; a directory checkpoints never run in
    /// (the home directory, `/tmp`) is said once, in a toast. So is either in
    /// a headless run, which has nothing to rewind.
    pub(crate) fn report_checkpoint_refusal(&mut self, refusal: &CheckpointRefusal) {
        match warnings::checkpoints_warning(refusal).filter(|_| !self.headless) {
            Some(warning) => self.report(Area::Checkpoints, vec![warning]),
            None => self.toast(refusal.to_string(), ToastKind::Info),
        }
    }

    /// The loop bottom's share: what is known here and cheap to ask, then the
    /// cell for whatever is new.
    pub(crate) fn sync_warnings(&mut self) {
        self.sync_live_warnings();
        self.flush_warnings();
    }

    /// What is wrong with the conversation's own file and with the model, and
    /// the app's own files it has written over since. A screen laid out
    /// afresh asks first too: it shows what is *still* wrong.
    pub(crate) fn sync_live_warnings(&mut self) {
        // Nothing to say and nothing to take back, nearly always.
        if self.recorder.failure().is_some() || self.is_warned(Area::Recording) {
            let home = host::home_dir();
            let unsaved = self.recorder.failure().map(|(folder, reason)| {
                warnings::recording_warning(folder, home.as_deref(), reason)
            });
            self.report(Area::Recording, unsaved.into_iter().collect());
        }
        // A headless run refuses to start without its model.
        let missing = self.models.no_model();
        if !self.headless && (missing.is_some() || self.is_warned(Area::Model)) {
            let model = missing
                .map(|(provider, model, why)| warnings::model_warning(provider, model, &why));
            self.report(Area::Model, model.into_iter().collect());
        }
        if self.models.take_wrote_over() {
            self.report(Area::Selection, Vec::new());
        }
        if self.permissions.take_wrote_over() {
            self.report(Area::Permissions, Vec::new());
        }
    }

    /// Save what a failed write left out before the conversation is let go —
    /// a quit, `/archive` — whatever the wait between tries: there is no
    /// later.
    pub(crate) fn save_before_leaving(&mut self) {
        self.recorder.retry_now();
        self.sync_rollout();
    }

    /// Commit the cell for what has gone wrong since the last one. Chrome,
    /// like the banner, and never `history`: the model is not told, and a
    /// rebuilt screen shows what is still wrong under its banner
    /// (`Session::reflow_transcript`).
    ///
    /// It waits for a place to land (`App::warnings_can_be_said`) and, for a
    /// few seconds, for the servers still connecting, so a launch says it all
    /// at once. What has been put right meanwhile is never said at all.
    fn flush_warnings(&mut self) {
        if self.headless || !self.app.warnings().has_news() {
            self.warnings_since = None;
            return;
        }
        let since = *self.warnings_since.get_or_insert_with(Instant::now);
        if !self.app.warnings_can_be_said() || !self.commits_allowed() {
            return;
        }
        let connecting = self.mcp.is_active() && self.mcp.is_settling(false);
        if let Some(wait) = warnings::gather_for(since.elapsed(), connecting) {
            // Whichever comes first: a server's event, or this frame.
            self.frame.schedule_frame_in(wait);
            return;
        }
        self.warnings_since = None;
        // A server settles a moment before its event says so, and the cell
        // would go without it: a second one right under the first.
        if self.mcp.is_active() {
            self.report_mcp_servers(&self.mcp.snapshot());
        }
        let news = self.app.take_warning_news();
        let width = self.term.screen().width;
        self.term.insert_before(ui::warning_lines(&news, width));
        self.term.insert_before(vec![Line::default()]);
        self.frame.schedule_frame();
    }
}
