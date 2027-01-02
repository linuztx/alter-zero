//! The tool-permission gate as the loop sees it (`docs/tools/permissions.md`).
//!
//! A tool call that needs approval raises the inline prompt and its thread
//! **blocks** on [`PermissionGate`] until the user answers. Three things had to
//! travel together for that to work — the gate, the file its rules persist to,
//! and this project's key inside that file — so [`PermissionStore`] holds all
//! three and every method that changes a rule persists it in the same breath.
//! There is no way to grant a rule and forget to save it.
//!
//! Two answers reach past the request that raised them:
//!
//! - **"Don't ask again" sweeps the queue.** Parallel agents all ask before any
//!   one is answered, so a new rule immediately approves the requests already
//!   waiting behind it ([`PermissionStore::approve_covered`]) — else three
//!   agents running the same command ask three times after you said not to.
//! - **An abandoned request must be released.** A prompt dropped without an
//!   answer (Esc, `/clear`) leaves a thread parked forever; a cancelled turn's
//!   thread reaps itself, but a background agent's has nothing to cancel it, so
//!   the loop bottom denies them explicitly
//!   ([`PermissionStore::release_abandoned`]).
//!
//! And the gate learns when a prompt reaches the **screen**
//! ([`PermissionStore::mark_shown`]): a request can queue behind another and
//! be settled there unseen, so the moment someone is actually asked — what a
//! `Notification` hook announces (`docs/extensions/hooks.md`) — is the loop's to say.
//!
//! A session starts in **auto** unless this project saved another mode or
//! `ALTER_ZERO_PERMISSION_MODE` seeds one for the run
//! ([`PermissionsFile::starting_mode`](alter_zero::permission::PermissionsFile::starting_mode)).
//! The seed rides the gate's live rules but never reaches the file: a mode
//! change saves only the mode, a new rule only the allowlist.
//!
//! `ALTER_ZERO_PERMISSIONS=0` starts the session with **no gate**: nothing
//! asks, every tool runs unasked, and the footer shows no mode (a mode with
//! nothing asking would be a lie).

use std::cell::Cell;
use std::path::{Path, PathBuf};

use alter_zero::app::{App, ToastKind};
use alter_zero::permission::{
    PermissionDecision, PermissionGate, PermissionKind, PermissionMode, PermissionRequest,
    PermissionsFile,
};
use alter_zero::ui;

use super::{Session, config};

/// The session's permission gate together with where its rules persist.
pub(crate) struct PermissionStore {
    /// The shared gate every tool thread blocks on — `None` when permissions
    /// are disabled. One gate for the whole session, so "allow all edits" and
    /// "don't ask again for X" stick across turns and across a `/model` rebuild.
    gate: Option<PermissionGate>,
    /// `~/.alter-zero/permissions.json`; `None` disables persistence, and every
    /// session then starts afresh — no rules, and the default mode unless the
    /// run is seeded.
    path: Option<PathBuf>,
    /// This working directory — the file's key, so a rule granted in one
    /// project never leaks into another.
    project: String,
    /// The request whose prompt was last marked shown — so each prompt is
    /// marked once, as it opens.
    shown: Option<String>,
    /// A save of this session's wrote over a `permissions.json` that was no
    /// use ([`take_wrote_over`](Self::take_wrote_over)).
    wrote_over: Cell<bool>,
}

/// The mode a session starts in: the run's seed, `--permission-mode` before
/// `ALTER_ZERO_PERMISSION_MODE`, else the one saved for `project`, else auto.
fn starting_mode(
    saved: &PermissionsFile,
    project: &str,
    seed: Option<PermissionMode>,
) -> PermissionMode {
    saved.starting_mode(project, seed.or_else(config::permission_mode_seed))
}

impl PermissionStore {
    /// Open the store for `cwd`: build the gate (unless
    /// `ALTER_ZERO_PERMISSIONS` is falsy) and seed it with this project's saved
    /// command rules, so "don't ask again" survives a restart in the same
    /// directory, and with the mode the session starts in — the run's seed
    /// (`--permission-mode`, else `ALTER_ZERO_PERMISSION_MODE`), else the
    /// saved mode, else auto. The seed is never saved.
    pub(crate) fn open(cwd: &Path, seed: Option<PermissionMode>) -> Self {
        let store = Self {
            gate: config::permissions_enabled().then(PermissionGate::new),
            path: config::permissions_file_path(),
            project: cwd.display().to_string(),
            shown: None,
            wrote_over: Cell::new(false),
        };
        if let Some(gate) = store.gate.as_ref() {
            let saved = config::load_permissions(store.path.as_deref());
            if let Some(entry) = saved.project(&store.project) {
                let (prefixes, exact) = entry.command_sets();
                gate.seed_commands(prefixes, exact);
                gate.seed_powershell_scripts(entry.allow_powershell_scripts.iter().cloned());
                gate.seed_skills(entry.allow_mcp_skills.clone());
            }
            gate.set_mode(starting_mode(&saved, &store.project, seed));
        }
        store
    }

    /// The mode a launch in `dir` starts in, `seed` its `--permission-mode`:
    /// what a conversation moving there is measured against
    /// (`docs/sessions/cd.md`).
    pub(crate) fn mode_at_launch(
        &self,
        dir: &Path,
        seed: Option<PermissionMode>,
    ) -> PermissionMode {
        let saved = config::load_permissions(self.path.as_deref());
        starting_mode(&saved, &dir.display().to_string(), seed)
    }

    /// The gate to attach to a backend build — `None` when permissions are off,
    /// and every tool then runs unasked.
    pub(crate) fn gate(&self) -> Option<&PermissionGate> {
        self.gate.as_ref()
    }

    /// The mode the footer's right-edge segment shows; `None` hides it entirely
    /// (permissions disabled).
    pub(crate) fn mode(&self) -> Option<PermissionMode> {
        self.gate.as_ref().map(PermissionGate::mode)
    }

    /// Remember `request`'s scope as a standing per-project rule (option 2) and
    /// persist it. Called **before** the decision is posted, so the rule is in
    /// force when [`Self::approve_covered`] asks what it now covers — the tool
    /// thread would only remember once it woke.
    pub(crate) fn remember(&self, request: &PermissionRequest) {
        if let Some(gate) = self.gate.as_ref() {
            gate.remember(request);
            match request.kind {
                // Option 2 on a file prompt *is* the switch to edit mode —
                // the user's own pick, saved like a Shift+Tab.
                PermissionKind::Write | PermissionKind::Edit => self.save_mode(gate.mode()),
                // A rule saves the allowlist alone, never the live mode,
                // which may be the run's seed.
                PermissionKind::Bash | PermissionKind::Mcp => {
                    self.saved(config::save_permission_commands(
                        self.path.as_deref(),
                        &self.project,
                        &gate.rules(),
                    ))
                }
                PermissionKind::PowerShell => {
                    self.saved(config::save_permission_powershell_script(
                        self.path.as_deref(),
                        &self.project,
                        &request.target,
                    ))
                }
                PermissionKind::Skill => {
                    if let Some(skill) = &request.skill {
                        self.saved(config::save_permission_skill(
                            self.path.as_deref(),
                            &self.project,
                            skill,
                        ));
                    }
                }
                // Neither a session's approval nor one read's is a rule —
                // nothing new to save.
                PermissionKind::Session | PermissionKind::Resource | PermissionKind::Tool => {}
            }
        }
    }

    /// Post a decision, waking the tool thread parked on it.
    pub(crate) fn resolve(&self, id: &str, decision: PermissionDecision) {
        if let Some(gate) = self.gate.as_ref() {
            gate.resolve(id, decision);
        }
    }

    /// Switch the session's mode (Shift+Tab, the `/settings` row) and persist
    /// it. The approve seam reads the gate's rules, so the very next
    /// `write`/`edit`/`bash` obeys the new posture.
    pub(crate) fn set_mode(&self, mode: PermissionMode) {
        if let Some(gate) = self.gate.as_ref() {
            gate.set_mode(mode);
            self.save_mode(mode);
        }
    }

    /// Approve every queued request the current rules now cover — the sweep a
    /// new rule or a looser mode owes the prompts already waiting.
    pub(crate) fn approve_covered(&self, app: &mut App) {
        if let Some(gate) = self.gate.as_ref() {
            for id in app.drain_covered_permissions(&|r| gate.allows(r)) {
                gate.resolve(&id, PermissionDecision::Approve);
            }
        }
    }

    /// Deny every request `app` dropped without an answer, so no thread parks
    /// on a decision that is never coming.
    pub(crate) fn release_abandoned(&self, app: &mut App) {
        if let Some(gate) = self.gate.as_ref() {
            for id in app.take_abandoned_permissions() {
                gate.resolve(&id, PermissionDecision::Deny(None));
            }
        }
    }

    /// Tell the gate the open prompt is on screen — once per prompt, as it
    /// opens — which runs what its thread left waiting for that, the
    /// `Notification` hook (`docs/extensions/hooks.md`). The prompt open at the loop
    /// bottom is the one the next frame paints; one opened and settled within
    /// an iteration never reached the screen, and one settled while it queued
    /// never opens at all.
    pub(crate) fn mark_shown(&mut self, app: &App) {
        let open = app.permission().map(|prompt| prompt.request.id.as_str());
        if open == self.shown.as_deref() {
            return;
        }
        self.shown = open.map(str::to_string);
        if let (Some(gate), Some(id)) = (self.gate.as_ref(), open) {
            gate.mark_shown(id);
        }
    }

    /// Drop every pending decision — `/clear`'s fresh slate, whose cancelled
    /// threads reap themselves, so no unclaimed answer may linger for the next
    /// turn.
    pub(crate) fn clear(&self) {
        if let Some(gate) = self.gate.as_ref() {
            gate.clear();
        }
    }

    /// Write a mode the user picked as this project's — only the mode, so the
    /// entry's allowlist stands — read-modify-write and best-effort, like
    /// every write at this boundary.
    fn save_mode(&self, mode: PermissionMode) {
        self.saved(config::save_permission_mode(
            self.path.as_deref(),
            &self.project,
            mode,
        ));
    }

    /// Keep that a save wrote over a file that was no use.
    fn saved(&self, wrote_over: bool) {
        if wrote_over {
            self.wrote_over.set(true);
        }
    }

    /// Whether a save has written over a `permissions.json` that was no use
    /// since the last time this was asked (`docs/screen/warnings.md`).
    pub(crate) fn take_wrote_over(&self) -> bool {
        self.wrote_over.take()
    }
}

impl Session<'_> {
    /// The user answered the inline prompt: post the decision on the gate, waking
    /// the tool thread parked on it. The prompt is already closed and the composer
    /// draft restored (the pure core did that); a queued second request has
    /// already opened. See `docs/tools/permissions.md`.
    pub(crate) fn resolve_permission(
        &mut self,
        request: &PermissionRequest,
        decision: PermissionDecision,
    ) {
        if decision == PermissionDecision::ApproveAlways {
            // Remember the scope BEFORE posting, so the standing rule is in force
            // when the sweep below asks what it now covers (the tool thread would
            // only remember once it woke). Option 2 is a standing, per-project
            // rule: it persists, mirrors an edit prompt's mode switch onto the
            // footer segment, and confirms with a toast.
            self.permissions.remember(request);
            let toast = match request.kind {
                PermissionKind::Bash | PermissionKind::PowerShell | PermissionKind::Mcp => format!(
                    "Won't ask again for {} in this project",
                    ui::permission_remember_label(request)
                ),
                // Held in memory for as long as the session runs, never saved
                // (docs/tools/interactive-shell.md).
                PermissionKind::Session => "Won't ask again for input to this session".to_string(),
                PermissionKind::Skill | PermissionKind::Resource | PermissionKind::Tool => format!(
                    "Won't ask again for {} until its files change",
                    ui::permission_remember_label(request)
                ),
                PermissionKind::Write | PermissionKind::Edit => {
                    self.app.set_permission_mode(Some(PermissionMode::Edit));
                    "Mode: edit — file edits run without asking (shift+tab to switch back)"
                        .to_string()
                }
            };
            self.toast(toast, ToastKind::Info);
        }
        self.permissions.resolve(&request.id, decision);
        // Parallel agents ask before any of them is answered, so "don't ask
        // again" has to reach the requests already queued behind this one — else
        // three agents running the same command ask three times after you said
        // not to.
        self.permissions.approve_covered(&mut self.app);
        self.frame.schedule_frame();
    }

    /// Shift+Tab (from the composer, or on an open bash prompt): `App`'s mode already
    /// advanced — mirror it onto the gate's rules (the approve seam reads them, so
    /// the very next write/edit obeys the new posture), sweep the queued requests
    /// the looser mode now covers (parallel agents' file changes waiting behind a
    /// prompt), and persist this project's entry. See `docs/tools/permissions.md`.
    pub(crate) fn set_permission_mode(&mut self, mode: PermissionMode) {
        self.permissions.set_mode(mode);
        self.permissions.approve_covered(&mut self.app);
        self.toast(
            match mode {
                PermissionMode::Edit => {
                    "Mode: edit — file edits run without asking, commands still ask"
                }
                PermissionMode::Auto => {
                    "Mode: auto — file edits run; a classifier reviews commands and MCP tools"
                }
                PermissionMode::Master => "Mode: master — everything runs without asking",
                PermissionMode::Manual => "Mode: manual — asking before edits and commands",
            },
            ToastKind::Info,
        );
        self.frame.schedule_frame();
    }
}
