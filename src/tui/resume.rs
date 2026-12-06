//! Finding recorded sessions on disk: the `/resume` picker's listing and the
//! `--resume {id}` / `--continue` lookups (`docs/sessions/resume.md`, `docs/cli/cli.md`).
//!
//! The sessions root is a dated tree of rollout files
//! (`{root}/YYYY/MM/DD/rollout-*.jsonl`), and the only hard problem here is
//! **cost**: a listing must stay cheap however many sessions have piled up.
//! So the scan is layered — a readdir-only walk newest-first
//! ([`RESUME_WALK_CAP`] paths), an mtime sort, then head reads of only the
//! newest [`RESUME_SCAN_CAP`] candidates, each bounded by
//! [`RESUME_HEAD_LINES`]/[`RESUME_HEAD_BYTES`]. Nothing reads a whole file:
//! that happens once, when a session is actually chosen.
//!
//! The choice is made here too ([`Session::resume_session`]): it claims the
//! conversation's lock before anything else, and a conversation another
//! process holds opens read-only (`docs/sessions/session-lock.md`).
//!
//! Eligibility is codex's — a session lists only if its head yields both a
//! meta line and a first user message to preview, so a conversation that was
//! never typed into never shows up.
//!
//! The format and the picker's own display logic are pure and live in the
//! library's `session` module; this is the filesystem half.

use std::path::{Path, PathBuf};

use alter_zero::app::{CHECKPOINT_RESTORED_NOTICE, ToastKind};
use alter_zero::checkpoint;
use alter_zero::cli;
use alter_zero::session::{self, Rollout, SessionSummary};
use alter_zero::session_lock::{Claim, SessionLock};

use super::Session;

/// How many candidate paths the `/resume` walk will collect before stopping —
/// codex's `MAX_SCAN_FILES` runaway bound (readdir only; cheap).
pub(crate) const RESUME_WALK_CAP: usize = 10_000;

/// How many of the newest-modified candidates get their heads read per
/// `/resume` open — the expensive per-file work (codex pages at 25 with the
/// same 10k scan bound; ours loads one capped page).
pub(crate) const RESUME_SCAN_CAP: usize = 200;

/// How many lines of a rollout file's head the scan reads while hunting for
/// the meta line + first-user-message preview — codex's 10-line head extended
/// by a 200-line user-message hunt.
pub(crate) const RESUME_HEAD_LINES: usize = 210;

/// A byte ceiling on the head read so a pathological no-newline file stays
/// bounded — generous, so a large pasted first message (expanded back to its
/// full text on send) still yields its preview. A line cut at the ceiling
/// fails to parse and is skipped — safe by construction.
pub(crate) const RESUME_HEAD_BYTES: u64 = 2 * 1024 * 1024;

/// Scan the sessions root for resumable rollout files, newest-modified first
/// (codex's Updated sort): walk the `YYYY/MM/DD` date dirs newest-first,
/// head-read each `rollout-*.jsonl` for its meta line and first-user-message
/// preview — files without both never list (codex's eligibility) — and stop
/// considering files past [`RESUME_SCAN_CAP`]. `exclude` is the recorder's
/// active file. Ages are humanized here and frozen (codex freezes its
/// reference when the picker opens).
pub(crate) fn list_sessions(root: Option<&Path>, exclude: Option<&Path>) -> Vec<SessionSummary> {
    let Some(root) = root else {
        return Vec::new();
    };
    let files = rollout_candidates(root);

    // Order by mtime (newest-modified first — a resumed old session floats
    // back to the top, codex's Updated sort) BEFORE capping the expensive
    // head reads, so the cap can't cut a recently-touched old file.
    let mut stamped: Vec<(std::time::SystemTime, PathBuf)> = files
        .into_iter()
        .filter(|path| exclude.is_none_or(|active| active != path))
        .map(|path| {
            let modified = std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (modified, path)
        })
        .collect();
    stamped.sort_by(|a, b| b.0.cmp(&a.0));
    stamped.truncate(RESUME_SCAN_CAP);

    let now = std::time::SystemTime::now();
    let mut sessions = Vec::new();
    for (modified, path) in stamped {
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        // Eligibility (codex's): a parseable meta line AND a user message to
        // preview, both within the head window — scanned a line at a time,
        // parsing only the records that can answer and stopping once both
        // have (docs/sessions/resume.md), where the whole head used to be read and
        // parsed into history for each of the files.
        let Some((meta, preview)) = session::scan_head(
            std::io::BufReader::new(file),
            RESUME_HEAD_LINES,
            RESUME_HEAD_BYTES,
        ) else {
            continue;
        };
        let updated_secs = now.duration_since(modified).map_or(0, |age| age.as_secs());
        // The Created sort key comes from the meta line's session-start
        // stamp; a foreign/unparseable stamp falls back to the mtime so the
        // row still sorts sanely under either key.
        let created_secs = chrono::DateTime::parse_from_rfc3339(&meta.timestamp)
            .ok()
            .map_or(updated_secs, |created| {
                let age = chrono::Utc::now() - created.with_timezone(&chrono::Utc);
                u64::try_from(age.num_seconds()).unwrap_or(0)
            });
        sessions.push(SessionSummary {
            path,
            updated_secs,
            created_secs,
            cwd: meta.cwd,
            preview,
        });
    }
    sessions
}

/// Candidate rollout paths under `root`, newest-first by the date layout
/// (year desc / month desc / day desc / filename desc — the name embeds the
/// stamp), so the [`RESUME_WALK_CAP`] runaway bound keeps the newest files if
/// it ever bites. Readdir only — no file contents are touched. Shared by the
/// `/resume` listing and the CLI id finder (`docs/cli/cli.md`).
fn rollout_candidates(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    'walk: for year in numeric_dirs_desc(root) {
        for month in numeric_dirs_desc(&year) {
            for day in numeric_dirs_desc(&month) {
                let mut names: Vec<PathBuf> = std::fs::read_dir(&day)
                    .map(|entries| {
                        entries
                            .flatten()
                            .map(|entry| entry.path())
                            .filter(|path| {
                                path.file_name().and_then(|name| name.to_str()).is_some_and(
                                    |name| name.starts_with("rollout-") && name.ends_with(".jsonl"),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                names.sort();
                names.reverse();
                files.extend(names);
                if files.len() >= RESUME_WALK_CAP {
                    files.truncate(RESUME_WALK_CAP);
                    break 'walk;
                }
            }
        }
    }
    files
}

/// Resolve `--resume {id}` to a rollout path (`docs/cli/cli.md`), or say why
/// not — [`resolve_cli`] prints it and exits 1. Accepts, in
/// order: an existing **path** (the sessions dir is plain files), an exact
/// rollout **filename**, an exact **id** (the filename segment
/// [`session::rollout_file_id`] extracts — the exit hint prints it), then a
/// **unique id prefix**; several prefix matches are ambiguous, an error
/// rather than a guess.
pub(crate) fn find_session_by_id(root: Option<&Path>, id: &str) -> Result<PathBuf, String> {
    let as_path = Path::new(id);
    if as_path.is_file() {
        return Ok(as_path.to_path_buf());
    }
    let Some(root) = root else {
        return Err("No sessions directory (set HOME or ALTER_ZERO_SESSIONS_DIR)".to_string());
    };
    let mut exact = Vec::new();
    let mut prefixed = Vec::new();
    for path in rollout_candidates(root) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name == id {
            exact.push(path);
            continue;
        }
        let Some(file_id) = session::rollout_file_id(name) else {
            continue;
        };
        if file_id == id {
            exact.push(path);
        } else if file_id.starts_with(id) {
            prefixed.push(path);
        }
    }
    let mut matches = if exact.is_empty() { prefixed } else { exact };
    match matches.len() {
        1 => Ok(matches.remove(0)),
        0 => Err(format!(
            "No session found for id: {id}\nPick one interactively with: {} --resume",
            cli::bin_name(std::env::args().next().as_deref()),
        )),
        n => Err(format!("Ambiguous session id: {id} matches {n} sessions")),
    }
}

/// What a take-over of a rollout did ([`Session::take_over_rollout`]), for
/// the toasts raised once the conversation is repainted.
pub(crate) struct Resumed {
    /// The working tree went back to the conversation's final checkpoint.
    restored: bool,
    /// Why the conversation's model could not be resumed on.
    failure: Option<String>,
}

/// Read + parse the rollout at `path` in one pass, a line at a time — the
/// transcript and every sidecar together, the file never held whole
/// (`docs/performance/memory.md`). `None` for a file that cannot be read, is
/// not UTF-8, or is not a session file.
pub(crate) fn read_rollout(path: &Path) -> Option<Rollout> {
    std::fs::File::open(path)
        .ok()
        .and_then(|file| session::parse_rollout(std::io::BufReader::new(file)).ok())
        .flatten()
}

/// The sessions root: `ALTER_ZERO_SESSIONS_DIR`, else `{config_home}/sessions`
/// — `~/.alter-zero/sessions` by default, and *inside* a moved
/// `ALTER_ZERO_CONFIG_DIR`, the way the checkpoints root resolves
/// (`config::checkpoints_root`); `None` disables recording (no HOME and no
/// override). Shared by the [`SessionRecorder`] and the CLI resolution in
/// `main` (`docs/cli/cli.md`). It used to fall back to `$HOME` regardless of the
/// config home, so every session the smoke suite recorded behind its throwaway
/// config dir landed in the developer's own `/resume` picker.
pub(crate) fn sessions_root() -> Option<PathBuf> {
    sessions_root_from(
        std::env::var_os("ALTER_ZERO_SESSIONS_DIR").map(PathBuf::from),
        super::config::config_home(),
    )
}

/// The pure half of [`sessions_root`]: the override wins, else the config
/// home's `sessions/`, else nothing.
fn sessions_root_from(
    override_dir: Option<PathBuf>,
    config_home: Option<PathBuf>,
) -> Option<PathBuf> {
    override_dir.or_else(|| config_home.map(|home| home.join("sessions")))
}

/// The numerically-named subdirectories of `dir`, sorted descending — the
/// `YYYY`/`MM`/`DD` walk visits newest first (codex's listing walk).
fn numeric_dirs_desc(dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| {
                    let number: u32 = entry.file_name().to_str()?.parse().ok()?;
                    entry
                        .file_type()
                        .ok()?
                        .is_dir()
                        .then(|| (number, entry.path()))
                })
                .collect()
        })
        .unwrap_or_default();
    dirs.sort_by(|a, b| b.0.cmp(&a.0));
    dirs.into_iter().map(|(_, path)| path).collect()
}

// ===== the loop's `/resume` + backtrack arms =====

impl Session<'_> {
    /// `/resume` from an idle composer (`docs/sessions/resume.md`): scan the sessions dir
    /// here at the boundary — excluding the file being written — then swap to the
    /// picker on the alternate screen, painted at once (the Ctrl+O
    /// no-black-flash pattern).
    pub(crate) fn open_resume_picker(&mut self) -> std::io::Result<()> {
        let sessions = list_sessions(self.recorder.root(), self.recorder.active_path());
        // The picker's cwd seeds its default Cwd filter — the same display
        // formatting the recorder writes into each session's meta line.
        let cwd = self.cwd.display().to_string();
        self.app.open_resume_picker(sessions, cwd);
        self.term.enter_overlay()?;
        self.draw_resume_picker()
    }

    /// Esc/Ctrl+C dismissed the picker: the view is already back on the
    /// conversation — leave the overlay and catch up, the Ctrl+O return.
    pub(crate) fn close_resume_picker(&mut self) -> std::io::Result<()> {
        // A bare `--resume` boot held its `SessionStart` for the pick; with
        // none made, the fresh conversation it lands in is the one that
        // begins, so its `startup` fires now, in the background
        // (docs/extensions/hooks.md). A no-op when nothing is queued — a picker opened
        // mid-session closes on a conversation that already began.
        self.models.fire_session_start();
        self.term.exit_overlay()?;
        self.overlay_return_repaint()
    }

    /// Enter on a picker row: read + parse the rollout here (the I/O). Success
    /// swaps the conversation and adopts the file for further recording;
    /// failure leaves the current conversation unharmed under a red notice
    /// (codex). A conversation another process holds opens read-only, the
    /// conversation left ending all the same (`docs/sessions/session-lock.md`).
    /// Either way the overlay closes and the inline view catches up.
    pub(crate) fn resume_session(&mut self, path: std::path::PathBuf) -> std::io::Result<()> {
        let Some(rollout) = read_rollout(&path) else {
            self.app.close_resume_picker();
            self.term.exit_overlay()?;
            self.overlay_return_repaint()?;
            self.commit_error_notice(&format!("Failed to load session: {}", path.display()));
            return Ok(());
        };
        // Whose conversation it is, asked before anything is swapped — the
        // hooks, the working tree, the recorder (docs/sessions/session-lock.md).
        let resumed = match self.recorder.claim(&rollout.meta.id) {
            Claim::Busy => {
                // The conversation left ends — SessionEnd(resume), as for any
                // switch — and a fresh one of this session's own backs the
                // read-only view: its file, if it ever gets one, is a fork's.
                self.models.end_conversation("resume");
                self.recorder.start_new();
                self.models.begin_conversation("clear");
                self.show_read_only(path, rollout);
                None
            }
            Claim::Owned(lock) => Some(self.take_over_rollout(path, rollout, Some(lock))),
            Claim::Unavailable => Some(self.take_over_rollout(path, rollout, None)),
        };
        self.term.exit_overlay()?;
        // A resumed session REPLACES the whole conversation: purge-rebuild
        // (like /clear) so the loaded history fills scrollback — a plain
        // catch-up would leave the old chat above it, and the resumed
        // session's earlier turns were never committed in this run. An open
        // agent session view closes: the user picked a conversation, so the
        // main screen is what they land on (the roster keeps its agents). A
        // resize that landed under the picker is consumed by the purge.
        self.overlay_resized = false;
        self.app.close_agent_view();
        self.repaint_conversation()?;
        if let Some(resumed) = resumed {
            self.toast_resumed(resumed);
        }
        Ok(())
    }

    /// Make `rollout`, read from `path`, the conversation this session
    /// records — a `/resume` pick's whole swap, and a retry's that got the
    /// lock (`docs/sessions/session-lock.md`). `lock` is the conversation's,
    /// claimed by the caller; `None` when none could be taken. The caller
    /// repaints, then raises what [`Resumed`] says.
    pub(crate) fn take_over_rollout(
        &mut self,
        path: std::path::PathBuf,
        rollout: Rollout,
        lock: Option<SessionLock>,
    ) -> Resumed {
        let Rollout {
            meta,
            items,
            checkpoints: session_checkpoints,
            usage,
            model: recorded_model,
            torn,
        } = rollout;
        let count = items.len();
        // The conversation being replaced ends for the hooks — SessionEnd
        // (resume), Claude Code's reason for a switch — before anything of it
        // is swapped out, so the event names it (docs/extensions/hooks.md).
        self.models.end_conversation("resume");
        // The code-reset side of resume (docs/sessions/checkpoint.md): restore the cwd to
        // the session's *final* checkpoint so the files match the transcript
        // being loaded. Back up the current tree first (recoverable via the
        // store's reflog); an unknown commit (a session from a different cwd) or
        // no checkpoints leave the code untouched.
        let restored = self.restore_final_checkpoint(&session_checkpoints);
        // The loaded pictures — a paste's size, a file gone since the session
        // was recorded — are looked for by the caller's purge rebuild, which
        // is what lays the history out (`docs/rendering/images.md`).
        self.app.load_session(items);
        // The checklist came back with the conversation (the last task
        // record's snapshot) — the shared registry follows, so the model's
        // next `tasklist` sees the resumed tasks (docs/tools/task-tools.md).
        self.sync_task_registry();
        // The model side of the resume (docs/sessions/session-model.md): the
        // conversation comes back on the model its file records — before the
        // recorder adopts the file, which is told whether that record is
        // what the session now runs.
        let model = self.restore_session_model(recorded_model.as_ref());
        // A file whose last line lost its newline (a torn write) must not have
        // the next append glued onto it — the recorder prefixes the repair. The
        // parsed checkpoints are adopted too so later turns extend the same chain
        // and a backtrack restores against them.
        self.recorder.adopt(
            path,
            meta,
            count,
            torn,
            session_checkpoints,
            // Each request's usage line stays where it sat
            // (docs/sessions/rollout-records.md).
            usage,
            self.app.history_generation(),
            recorded_model,
            model.honoured,
            lock,
        );
        self.record_session_model(false);
        // …and the resumed one begins: SessionStart(resume), in the background
        // now that the recorder names its id (docs/extensions/hooks.md).
        self.models.begin_conversation("resume");
        Resumed {
            restored,
            failure: model.failure,
        }
    }

    /// Say what a take-over did, once the conversation is repainted: the
    /// checkpoint restore, then — last, so the actionable failure outranks
    /// the confirmation — a model the session could not resume on.
    pub(crate) fn toast_resumed(&mut self, resumed: Resumed) {
        if resumed.restored {
            self.toast(CHECKPOINT_RESTORED_NOTICE, ToastKind::Info);
        }
        if let Some(failure) = resumed.failure {
            self.toast(failure, ToastKind::Error);
        }
    }

    /// Restore the working directory to the latest checkpoint at or before
    /// `history_len` — the Esc-Esc backtrack's code reset, against the chain this
    /// session recorded (`docs/sessions/checkpoint.md`). The current tree is snapshotted
    /// first, so the rewind is recoverable through the store's reflog. `false`
    /// when there is nothing to restore to.
    pub(crate) fn restore_checkpoint_at(&self, history_len: usize) -> bool {
        self.restore_to(
            checkpoint::restore_target(self.recorder.checkpoints(), history_len),
            "before backtrack restore",
        )
    }

    /// Restore the working directory to a loaded session's **final** checkpoint —
    /// the `/resume` code reset, against the chain parsed out of that file.
    pub(crate) fn restore_final_checkpoint(&self, checkpoints: &[checkpoint::Checkpoint]) -> bool {
        self.restore_to(
            checkpoint::restore_target(checkpoints, usize::MAX),
            "before resume restore",
        )
    }

    /// Back up the current tree under `label`, then restore `target`. A missing
    /// target, an unknown commit, or a disabled store all leave the working
    /// directory untouched.
    fn restore_to(&self, target: Option<&str>, label: &str) -> bool {
        match target {
            Some(commit) => {
                let commit = commit.to_string();
                let _ = self.checkpoints.snapshot(label);
                self.checkpoints.restore(&commit).unwrap_or(false)
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_root_follows_the_config_home_when_nothing_overrides_it() {
        // A moved `ALTER_ZERO_CONFIG_DIR` takes its rollouts with it, the way
        // the checkpoints root already does: recording into `$HOME/.alter-zero`
        // behind a redirected config home is how the smoke suite's throwaway
        // sessions leaked into the developer's own `/resume` picker.
        let home = PathBuf::from("/cfg-home");
        assert_eq!(
            sessions_root_from(None, Some(home.clone())),
            Some(home.join("sessions"))
        );
    }

    #[test]
    fn sessions_root_override_outranks_the_config_home() {
        assert_eq!(
            sessions_root_from(
                Some(PathBuf::from("/elsewhere")),
                Some(PathBuf::from("/cfg-home"))
            ),
            Some(PathBuf::from("/elsewhere"))
        );
    }

    #[test]
    fn sessions_root_is_none_without_an_override_or_a_config_home() {
        assert_eq!(sessions_root_from(None, None), None);
    }
}
