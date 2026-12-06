//! Recording the conversation to a rollout file as it happens — codex's
//! `RolloutRecorder`, sized down to this loop (`docs/sessions/resume.md`).
//!
//! The pure format lives in the library's `session` module; this owns the
//! impurities and one invariant: **the file mirrors `App::history`**. That
//! holds because history only ever appends or truncates, so a single
//! watermark (`recorded`) decides what [`SessionRecorder::sync`] does —
//! append the growth, rewrite on a truncation (the Esc-Esc backtrack), or
//! nothing at all, which is what keeps streaming chunks free of I/O.
//!
//! Two behaviours worth knowing before changing anything here:
//!
//! - **Deferred create.** No file exists until the first history item, so an
//!   idle session leaves nothing on disk — a checkpoint alone must not
//!   materialize one either.
//! - **Failures are swallowed.** Recording must never kill the TUI, so a
//!   failed write advances the watermark anyway and a later rewrite (which
//!   writes the whole history) repairs it.
//! - **One writer per conversation.** The recorder holds the lock on the
//!   conversation it writes (`docs/sessions/session-lock.md`), and records
//!   nothing while the conversation on screen is another process's.

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use alter_zero::app::HistoryItem;
use alter_zero::checkpoint;
use alter_zero::llm::ModelSelection;
use alter_zero::session::{self, RequestUsage, SessionMeta};
use alter_zero::session_lock::{self, Claim, SessionLock};

use super::host::{session_id, utc_stamp};
use super::resume::sessions_root;

/// A rewrite's buffer: a few hundred writes for a session of many
/// megabytes, and below the allocator's mmap threshold, so it comes from the
/// heap and goes back to it.
const ROLLOUT_WRITE_BUFFER: usize = 64 * 1024;

/// Records the conversation to a rollout file as it happens — codex's
/// `RolloutRecorder`, sized down to this loop (see `docs/sessions/resume.md`).
///
/// The pure format lives in [`session`]; this owns the impurities: the root
/// dir from the environment, the local clock for the dated path, the UTC
/// write stamps, and the file appends. `recorded` is the on-disk watermark
/// (the scrollback `committed` pattern): [`sync`] appends history growth,
/// rewrites on a truncation (the Esc-Esc backtrack rewind), and does nothing
/// when the length is unchanged. Every failure is swallowed — recording must
/// never kill the TUI (codex logs and carries on the same way).
///
/// [`sync`]: SessionRecorder::sync
pub(crate) struct SessionRecorder {
    /// The sessions root (`~/.alter-zero/sessions`, or
    /// `ALTER_ZERO_SESSIONS_DIR` — the smoke test points it at a temp dir);
    /// `None` disables recording (no HOME and no override).
    root: Option<PathBuf>,
    /// The active session's file + meta, once anything was recorded — created
    /// lazily on the first item so empty sessions never touch disk (codex's
    /// deferred create). The meta is kept for rewrites.
    active: Option<(PathBuf, SessionMeta)>,
    /// How many history items are already on disk.
    recorded: usize,
    /// An adopted file's last line lost its newline (a torn write): the next
    /// append prefixes one so the first new item isn't glued onto it.
    repair_newline: bool,
    /// The filesystem checkpoints recorded in this session (`docs/sessions/checkpoint.md`)
    /// — an in-memory mirror of the `checkpoint` lines, kept so a truncation
    /// rewrite can re-emit the survivors and a resume can adopt the file's own.
    /// Appended interleaved with the item lines.
    checkpoints: Vec<checkpoint::Checkpoint>,
    /// How many of [`checkpoints`](Self::checkpoints) are already on disk — the
    /// checkpoint twin of `recorded`, so an append only writes the new ones.
    checkpoints_written: usize,
    /// Each model request's usage this conversation recorded
    /// (`docs/sessions/rollout-records.md`), in the order the requests finished —
    /// the `usage` lines' in-memory mirror, held like the checkpoints so a
    /// rewrite can re-place the survivors and a resume can adopt the file's
    /// own. Each knows where it sits ([`RequestUsage::after`]).
    usage: Vec<RequestUsage>,
    /// How many of [`usage`](Self::usage) are already on disk.
    usage_written: usize,
    /// The meta context of a *new* session file: the cwd once at startup, the
    /// model name as of the last [`set_model`](Self::set_model).
    cwd: String,
    model: String,
    /// The session's own model selection (`docs/sessions/session-model.md`) — what
    /// the file's `model` sidecar line records, so a resume brings the
    /// conversation back on it. `None` on the dummy: nothing to restore to.
    selection: Option<ModelSelection>,
    /// What the active file's **newest** `model` line says — `None` while no
    /// file exists or it carries none. The selection's on-disk watermark
    /// (the checkpoint pattern): a selection that differs flushes as a new
    /// line at the next [`sync`](Self::sync), the file's first write carries
    /// it right after the meta, and a rewrite re-emits it.
    written: Option<ModelSelection>,
    /// An adopted file's record the session could **not** honour — the
    /// provider has no key here, or an environment pin outranked it — is
    /// kept as it is rather than overwritten by the fallback: a forced
    /// fallback is not a choice, and the file should still name the model
    /// the conversation was on. Cleared by a `/model` pick
    /// ([`pick_model`](Self::pick_model)) and by `/clear`'s fresh file.
    keep_record: bool,
    /// The id the next file is created with — the conversation's own, held
    /// from the moment the conversation begins rather than minted at the
    /// create, so a hook fired before the first item already names the id
    /// `--resume` will take (`docs/extensions/hooks.md`). The startup id for the first
    /// conversation, a fresh one after each `/clear`.
    next_id: String,
    /// The hooks' view of the conversation (`docs/extensions/hooks.md`): its id and the
    /// rollout path, published on every `active` transition, so a payload's
    /// `session_id` is the `--resume` handle and its `transcript_path` names
    /// the file this conversation is actually recorded to — `None` while no
    /// file exists (deferred create), exactly the contract's nullable field.
    conversation: alter_zero::llm::hooks::ConversationCell,
    /// The `App::history_generation` this recorder last mirrored. The length
    /// watermark alone cannot see a **replacement** — a blocked prompt's
    /// rollback removes the submission *and* records the notice, so
    /// `history.len()` holds still while the content changed, and the file
    /// used to keep the censored prompt and lose the notice (the resume-leak
    /// bug an independent review caught). Any generation change forces a
    /// full rewrite.
    generation: u64,
    /// The lock on the conversation this recorder writes
    /// (`docs/sessions/session-lock.md`): claimed by the create that makes
    /// its file, or handed over by the resume that claimed it, and released
    /// when the recorder moves on to another conversation or drops with the
    /// session. `None` before the first file, while locked out, and when no
    /// lock could be taken — recording then goes on unguarded.
    lock: Option<SessionLock>,
    /// The conversation on screen is open in another app: nothing is
    /// recorded until a fork or a retry that got its lock. What the read-only
    /// view keeps of it.
    locked_out: Option<LockedOut>,
}

/// The conversation on screen while another process writes it
/// (`docs/sessions/session-lock.md`): the file a retry reads again, and its
/// newest `model` record, which a fork restores.
pub(crate) struct LockedOut {
    pub(crate) path: PathBuf,
    pub(crate) model: Option<ModelSelection>,
}

impl SessionRecorder {
    /// `id` is the first conversation's — the session's startup id, so a
    /// fresh session's rollout file, temp tree and hook payloads all share
    /// it until a `/clear` or a `/resume` moves the conversation on.
    pub(crate) fn new(
        model: &str,
        selection: Option<ModelSelection>,
        cwd: &Path,
        id: String,
    ) -> Self {
        Self {
            root: sessions_root(),
            active: None,
            recorded: 0,
            repair_newline: false,
            checkpoints: Vec::new(),
            checkpoints_written: 0,
            usage: Vec::new(),
            usage_written: 0,
            cwd: cwd.display().to_string(),
            model: model.to_string(),
            selection,
            written: None,
            keep_record: false,
            next_id: id,
            conversation: alter_zero::llm::hooks::ConversationCell::default(),
            generation: 0,
            lock: None,
            locked_out: None,
        }
    }

    /// Claim the lock on conversation `id` under this recorder's sessions
    /// root (`docs/sessions/session-lock.md`) — what a `/resume` pick and a
    /// retry ask before they take a file over. Unavailable without a root.
    pub(crate) fn claim(&self, id: &str) -> Claim {
        self.root
            .as_deref()
            .map_or(Claim::Unavailable, |root| session_lock::claim(root, id))
    }

    /// The conversation on screen is another process's, as the read-only
    /// view keeps it — `None` while this recorder may write what is shown.
    pub(crate) fn locked_out(&self) -> Option<&LockedOut> {
        self.locked_out.as_ref()
    }

    /// Record nothing of the conversation on screen: another process holds
    /// its lock (`docs/sessions/session-lock.md`). The recorder stays on a
    /// conversation of its own with no file yet — the launch's, or the one
    /// [`start_new`](Self::start_new) just began — until a
    /// [`fork`](Self::fork) records the snapshot as that conversation, or a
    /// retry that got the lock [`adopt`](Self::adopt)s the file.
    pub(crate) fn lock_out(&mut self, path: PathBuf, model: Option<ModelSelection>) {
        self.locked_out = Some(LockedOut { path, model });
    }

    /// `f` in the open-elsewhere notice: the snapshot on screen becomes this
    /// recorder's own conversation, so the next [`sync`](Self::sync)
    /// creates its file — claiming the conversation's id — and writes the
    /// whole copy into it. `checkpoint` is the tree as the fork found it, at
    /// the copy's end: a backtrack into the forked turns can put the files
    /// back to where the fork began, and none before it restores anything,
    /// those turns' files being the other app's. Returns the snapshot's
    /// newest `model` record, for the session to restore.
    pub(crate) fn fork(
        &mut self,
        checkpoint: Option<checkpoint::Checkpoint>,
    ) -> Option<ModelSelection> {
        let locked_out = self.locked_out.take()?;
        self.checkpoints.clear();
        self.checkpoints_written = 0;
        self.checkpoints.extend(checkpoint);
        locked_out.model
    }

    /// The session's model moved, or something was learned about it — a
    /// Ctrl+T cycle, the capability probe's answer, a resume's own restore
    /// (`docs/sessions/session-model.md`). `model` is the backend's name (the meta
    /// line of the next file `/clear` starts); `selection` is what the
    /// file's next `model` line records, flushed by the next
    /// [`sync`](Self::sync) when it differs from the newest one on disk.
    pub(crate) fn set_model(&mut self, model: &str, selection: Option<ModelSelection>) {
        self.model = model.to_string();
        self.selection = selection;
    }

    /// A `/model` pick — the one change that overrides a kept record
    /// ([`keep_record`](Self::keep_record)): the user chose, so the file
    /// follows the session from here on.
    pub(crate) fn pick_model(&mut self, model: &str, selection: Option<ModelSelection>) {
        self.keep_record = false;
        self.set_model(model, selection);
    }

    /// The selection the file should name: the session's own, unless an
    /// adopted record is being kept.
    fn recorded_selection(&self) -> Option<&ModelSelection> {
        if self.keep_record {
            self.written.as_ref()
        } else {
            self.selection.as_ref()
        }
    }

    /// Whether the file's newest `model` line is out of date.
    fn selection_pending(&self) -> bool {
        let target = self.recorded_selection();
        target.is_some() && target != self.written.as_ref()
    }

    /// Share the conversation with the hook sink (`docs/extensions/hooks.md`): the cell
    /// is re-published on every `active` transition — the lazy create, a
    /// `/clear`'s reset, a `/resume`'s adopt.
    pub(crate) fn with_conversation(
        mut self,
        cell: alter_zero::llm::hooks::ConversationCell,
    ) -> Self {
        self.conversation = cell;
        self.publish_conversation();
        self
    }

    /// Mirror the conversation into the shared cell: the active file's id and
    /// path, or — before the file exists — the id it will be created with.
    fn publish_conversation(&self) {
        if let Ok(mut cell) = self.conversation.write() {
            *cell = match &self.active {
                Some((path, meta)) => alter_zero::llm::hooks::Conversation {
                    id: Some(meta.id.clone()),
                    transcript_path: Some(path.display().to_string()),
                },
                None => alter_zero::llm::hooks::Conversation {
                    id: Some(self.next_id.clone()),
                    transcript_path: None,
                },
            };
        }
    }

    /// Record a filesystem checkpoint against the current conversation length
    /// (`docs/sessions/checkpoint.md`): held in memory now, flushed to the file by the
    /// next [`sync`](Self::sync) (a turn always grows history, so the flush
    /// rides that append — and a session that never grows history never
    /// materializes a file, keeping codex's deferred create).
    pub(crate) fn record_checkpoint(&mut self, checkpoint: checkpoint::Checkpoint) {
        self.checkpoints.push(checkpoint);
    }

    /// Record one model request's usage, where it finished
    /// (`docs/sessions/rollout-records.md`): held now, written by the next
    /// [`sync`](Self::sync) among the items around it. A request always
    /// follows the message that started its turn, so it never creates a file
    /// by itself — and, held like a checkpoint, it would not. With recording
    /// disabled nothing is held: one record per request, never written,
    /// would only grow for as long as the session runs.
    pub(crate) fn record_usage(&mut self, record: RequestUsage) {
        if self.root.is_some() {
            self.usage.push(record);
        }
    }

    /// The checkpoints known this session — the loop reads these to pick the
    /// restore target for an Esc-Esc backtrack (`docs/input/backtrack.md`).
    pub(crate) fn checkpoints(&self) -> &[checkpoint::Checkpoint] {
        &self.checkpoints
    }

    /// The sessions root, for the `/resume` scan.
    pub(crate) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// The file currently being written, if any — excluded from the picker
    /// (the session you're in is not something to "return" to).
    pub(crate) fn active_path(&self) -> Option<&Path> {
        self.active.as_ref().map(|(path, _)| path.as_path())
    }

    /// The active session's id — the `--resume` handle the exit hint prints
    /// (`docs/cli/cli.md`). `None` until anything was recorded (deferred create),
    /// so an empty session advertises nothing.
    pub(crate) fn session_id(&self) -> Option<&str> {
        self.active.as_ref().map(|(_, meta)| meta.id.as_str())
    }

    /// The id this conversation is — or, before its first record, will be —
    /// recorded under: what a headless run announces before its prompt has
    /// created the file (`docs/cli/headless.md`).
    pub(crate) fn conversation_id(&self) -> &str {
        self.session_id().unwrap_or(&self.next_id)
    }

    /// Mirror the file to `history`: append newly finished items (creating
    /// the file + meta line first on the very first one) plus any pending
    /// checkpoint lines (`docs/sessions/checkpoint.md`), rewrite the whole file when
    /// history shrank (the backtrack rewind), no-op when unchanged. History is
    /// append-or-truncate only, so the watermark compare is sound. A checkpoint
    /// alone never creates a file (deferred create).
    pub(crate) fn sync(&mut self, history: &[HistoryItem], generation: u64) {
        // The conversation on screen is another process's: not a line of it
        // (docs/sessions/session-lock.md). The generation is left behind on
        // purpose — a fork records the snapshot by the append below.
        if self.locked_out.is_some() {
            return;
        }
        // A non-append mutation happened (a backtrack, an interrupt-undo, a
        // blocked prompt's pop-and-notice, a `/clear`): re-serialize the
        // whole file. The length compare below cannot see a replacement —
        // `block_prompt` removes the submission and records the notice in
        // one mutation, leaving `history.len()` unchanged — which is exactly
        // why `App::history_generation` exists, and why the recorder keys on
        // it (docs/extensions/hooks.md).
        if generation != self.generation {
            self.generation = generation;
            if self.active.is_some() {
                self.rewrite(history);
                return;
            }
            // No file yet (deferred create, or a `/clear`'s fresh session):
            // nothing to rewrite — `recorded` is 0 whenever `active` is
            // `None`, so the append below records whatever the mutation
            // left, creating the file only when there is an item to write.
        }
        if history.len() < self.recorded {
            self.rewrite(history);
            return;
        }
        let items_grew = history.len() > self.recorded;
        let checkpoints_pending = self.checkpoints.len() > self.checkpoints_written;
        let usage_pending = self.usage.len() > self.usage_written;
        // Nothing new to write — neither items, checkpoints, a request's
        // usage (docs/sessions/rollout-records.md) nor a changed model selection
        // (docs/sessions/session-model.md).
        if !items_grew && !checkpoints_pending && !usage_pending && !self.selection_pending() {
            return;
        }
        // A checkpoint with no file yet (the startup/`/clear` pristine snapshot)
        // must NOT materialize a rollout file — codex's deferred create: an
        // empty session leaves no file. Hold it in memory until a history item
        // creates the file, at which point `append` flushes it alongside. A
        // pending checkpoint with a file that already exists does flush now.
        // A selection alone is held the same way: the create writes it.
        if !items_grew && self.active.is_none() {
            return;
        }
        let fresh = &history[self.recorded..];
        // Advance the watermark whether or not the write lands: a failed
        // append drops those lines (a later rewrite restores them, since it
        // writes the full history) instead of retrying every event.
        self.recorded = history.len();
        self.append(fresh);
    }

    /// `/clear` starts a fresh session (codex's `/new`): the next recorded
    /// item creates a new file; the old file keeps what it had.
    pub(crate) fn start_new(&mut self) {
        self.active = None;
        // The old conversation's lock goes with it, and a new chat from the
        // open-elsewhere notice is this recorder's to write
        // (docs/sessions/session-lock.md).
        self.lock = None;
        self.locked_out = None;
        self.recorded = 0;
        self.repair_newline = false;
        self.checkpoints.clear();
        self.checkpoints_written = 0;
        // …and so do the requests the old one paid for.
        self.usage.clear();
        self.usage_written = 0;
        // The new conversation runs on the session's own model: its file
        // records that at creation, a kept record belonging to the old file.
        self.written = None;
        self.keep_record = false;
        // …and has an id of its own from this moment, so the
        // `SessionStart(clear)` that announces it already names the id its
        // file will carry (docs/extensions/hooks.md).
        self.next_id = session_id();
        self.publish_conversation();
    }

    /// Adopt a resumed session's file: further items append there (codex's
    /// resume-mode open), and a rewrite re-serializes its own meta. `torn`
    /// flags a file whose last line lost its newline — the next append
    /// repairs it first. `checkpoints` are the file's own recorded snapshots
    /// (`docs/sessions/checkpoint.md`), taken over as already-written so later turns
    /// extend the same chain and a backtrack after resuming restores against
    /// them. `model` is the file's newest `model` record and `honoured`
    /// whether the session now runs it (`docs/sessions/session-model.md`): a record
    /// it could not honour is kept rather than overwritten by the fallback,
    /// until a `/model` pick; a file with no record takes the session's
    /// model at the next `sync`. `usage` is the file's own `usage` lines
    /// (`session::parse_usage`, `docs/sessions/rollout-records.md`), taken over as
    /// already written, so a later rewrite keeps each where it sat. `lock`
    /// is the conversation's, which the caller claimed before anything was
    /// swapped (`docs/sessions/session-lock.md`) — `None` when none could be
    /// taken; the previous conversation's is released by the replacement.
    #[allow(clippy::too_many_arguments)] // everything one adopted file carries
    pub(crate) fn adopt(
        &mut self,
        path: PathBuf,
        meta: SessionMeta,
        recorded: usize,
        torn: bool,
        checkpoints: Vec<checkpoint::Checkpoint>,
        usage: Vec<RequestUsage>,
        generation: u64,
        model: Option<ModelSelection>,
        honoured: bool,
        lock: Option<SessionLock>,
    ) {
        self.lock = lock;
        self.locked_out = None;
        self.active = Some((path, meta));
        self.recorded = recorded;
        self.repair_newline = torn;
        self.checkpoints_written = checkpoints.len();
        self.checkpoints = checkpoints;
        self.usage_written = usage.len();
        self.usage = usage;
        self.keep_record = !honoured && model.is_some();
        self.written = model;
        // The load that adopted this file bumped the generation; swallowing
        // it here keeps the next sync on the append path instead of
        // pointlessly rewriting the file that was just read.
        self.generation = generation;
        self.publish_conversation();
    }

    /// Append `items` as rollout lines, materializing the file (date dirs +
    /// meta line) on the first-ever append. Failures are dropped.
    fn append(&mut self, items: &[HistoryItem]) {
        if self.active.is_none() {
            self.active = self.create_session();
            self.publish_conversation();
            // The create wrote the meta line and the model line together.
            if self.active.is_some() {
                self.written = self.recorded_selection().cloned();
            }
        }
        let Some((path, _)) = self.active.as_ref() else {
            return; // recording disabled, or the create failed
        };
        let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(path) else {
            return;
        };
        let stamp = utc_stamp();
        // One buffer, written with one `write_all`, the lines serialized
        // straight into it — never built as a string of their own first and
        // copied in (docs/performance/memory.md).
        let mut text = Vec::new();
        // Terminate an adopted file's torn last line so the first new item
        // starts a line of its own (the junk stays, skipped by the reader).
        if std::mem::take(&mut self.repair_newline) {
            text.push(b'\n');
        }
        // A changed model selection lands BEFORE the items it produced
        // (docs/sessions/session-model.md); the newest line is the one a resume reads.
        if self.selection_pending()
            && let Some(selection) = self.recorded_selection().cloned()
        {
            push_line(&mut text, &session::model_line(&selection, &stamp));
            self.written = Some(selection);
        }
        // The new items, each request's usage among them where it finished
        // (docs/sessions/rollout-records.md). `recorded` already counts `items`.
        let _ = session::write_history_lines(
            &mut text,
            items,
            self.recorded - items.len(),
            &self.usage[self.usage_written..],
            &stamp,
        );
        self.usage_written = self.usage.len();
        // Flush any checkpoints recorded since the last append (docs/sessions/checkpoint.md)
        // — interleaved with the item lines; parsed back by their own reader.
        for checkpoint in &self.checkpoints[self.checkpoints_written..] {
            push_line(&mut text, &session::checkpoint_line(checkpoint, &stamp));
        }
        self.checkpoints_written = self.checkpoints.len();
        let _ = file.write_all(&text);
    }

    /// Create the session file lazily: derive the dated path from the local
    /// clock (codex's layout), create the date dirs, and write the meta line.
    /// `None` when recording is disabled, another process holds the
    /// conversation's id, or any I/O fails.
    fn create_session(&mut self) -> Option<(PathBuf, SessionMeta)> {
        use chrono::{Datelike, Timelike};
        // The conversation's lock first, before its file exists for anyone
        // to find (docs/sessions/session-lock.md) — once: a create whose write
        // failed already holds it. An id another process holds gets no file
        // beside its own; with no lock to take at all, recording goes on
        // unguarded, as it did before there were locks.
        if self.lock.is_none() {
            match self.claim(&self.next_id) {
                Claim::Owned(lock) => self.lock = Some(lock),
                Claim::Busy => return None,
                Claim::Unavailable => {}
            }
        }
        let root = self.root.as_ref()?;
        let now = chrono::Local::now();
        let id = self.next_id.clone();
        let rel = session::rollout_rel_path(
            (now.year(), now.month(), now.day()),
            (now.hour(), now.minute(), now.second()),
            &id,
        );
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent()?).ok()?;
        let meta = SessionMeta {
            id,
            timestamp: utc_stamp(),
            cwd: self.cwd.clone(),
            model: self.model.clone(),
            originator: "alter-zero".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        };
        let mut head = format!("{}\n", session::meta_line(&meta, &meta.timestamp));
        // The session's model, right after the meta (docs/sessions/session-model.md).
        if let Some(selection) = self.recorded_selection() {
            head.push_str(&session::model_line(selection, &meta.timestamp));
            head.push('\n');
        }
        std::fs::write(&path, head).ok()?;
        Some((path, meta))
    }

    /// Rewrite the whole file (meta + every item) — the truncation path: the
    /// Esc-Esc backtrack rewound history, and the file must follow. (This
    /// normalizes the file to what this build parsed — lines a future build
    /// wrote and this one skipped are dropped; see `docs/sessions/resume.md`.)
    fn rewrite(&mut self, history: &[HistoryItem]) {
        self.recorded = history.len();
        self.repair_newline = false;
        // A truncation (backtrack) drops the checkpoints describing the
        // rewound-away future, so the file mirrors the survivors
        // (docs/sessions/checkpoint.md), in lockstep with the in-memory list.
        checkpoint::retain_surviving(&mut self.checkpoints, history.len());
        self.checkpoints_written = self.checkpoints.len();
        // …and the requests of the turns it cut go with them, as those turns'
        // own lines do, while a subagent's billed request stays; every
        // survivor is re-placed where it sat (docs/sessions/rollout-records.md).
        session::retain_usage(&mut self.usage, history.len());
        self.usage_written = self.usage.len();
        let Some((path, meta)) = self.active.clone() else {
            return;
        };
        let stamp = utc_stamp();
        // One model line, right after the meta — the selection the file
        // should name (docs/sessions/session-model.md).
        let selection = self.recorded_selection().cloned();
        // Written as it is serialized, a line at a time through a buffer: the
        // whole file used to be built in memory first — twice, a string of
        // the items copied into the string of the file (docs/performance/memory.md). The
        // same bytes `fs::write` wrote, put in the file's place once whole.
        let _ = write_rollout(&path, |out| {
            write_line(out, &session::meta_line(&meta, &meta.timestamp))?;
            if let Some(selection) = &selection {
                write_line(out, &session::model_line(selection, &stamp))?;
            }
            session::write_history_lines(out, history, 0, &self.usage, &stamp)?;
            for checkpoint in &self.checkpoints {
                write_line(out, &session::checkpoint_line(checkpoint, &stamp))?;
            }
            Ok(())
        });
        self.written = selection;
    }
}

/// Write `line` and its newline to `out`.
fn write_line(out: &mut impl Write, line: &str) -> std::io::Result<()> {
    out.write_all(line.as_bytes())?;
    out.write_all(b"\n")
}

/// Append `line` and its newline to an append's buffer.
fn push_line(text: &mut Vec<u8>, line: &str) {
    text.extend_from_slice(line.as_bytes());
    text.push(b'\n');
}

/// Replace `path` with what `write` writes, through a buffer — without the
/// contents built in memory first. They are written to a file beside it
/// (hidden, so no listing takes it for a rollout) and renamed over it once
/// whole: emptying the file first and streaming into it would leave a
/// conversation cut off for as long as a long one takes to write, and for
/// good if the process were killed meanwhile. A failed write leaves the
/// file as it was and nothing beside it.
fn write_rollout(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<std::fs::File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let beside = path.with_file_name(format!(".{name}.rewrite"));
    let written = std::fs::File::create(&beside).and_then(|file| {
        let mut out = BufWriter::with_capacity(ROLLOUT_WRITE_BUFFER, file);
        write(&mut out)?;
        out.flush()?;
        std::fs::rename(&beside, path)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rewrite that fails part way leaves the file as it was: the new
    /// contents are written beside it and take its place only once whole —
    /// so a kill or a crash during a backtrack's rewrite never leaves a
    /// conversation cut off, and nothing is left beside it.
    #[test]
    fn a_rewrite_that_fails_part_way_leaves_the_file_as_it_was() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout-x.jsonl");
        std::fs::write(&path, "old line\n").expect("write");
        let failed = write_rollout(&path, |out| {
            write_line(out, "new line")?;
            out.flush()?;
            Err(std::io::Error::other("the serializer failed"))
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "old line\n");
        assert_eq!(std::fs::read_dir(dir.path()).expect("list").count(), 1);

        write_rollout(&path, |out| write_line(out, "new line")).expect("rewrites");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "new line\n");
        assert_eq!(std::fs::read_dir(dir.path()).expect("list").count(), 1);
    }
}
