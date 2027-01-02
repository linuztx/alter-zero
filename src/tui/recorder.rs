//! Recording the conversation to a rollout file as it happens — codex's
//! `RolloutRecorder`, sized down to this loop (`docs/sessions/resume.md`),
//! moving it on to a file of its own at a `/fork`
//! (`docs/sessions/fork.md`), and putting it away at an `/archive`
//! (`docs/sessions/archive.md`).
//!
//! The pure format lives in the library's `session` module; this owns the
//! impurities and one invariant: **the file mirrors `App::history`**. That
//! holds because history only ever appends or truncates, so a single
//! watermark (`recorded`) decides what [`SessionRecorder::sync`] does —
//! append the growth, rewrite on a truncation (the Esc-Esc backtrack), or
//! nothing at all, which is what keeps streaming chunks free of I/O.
//!
//! Behaviours worth knowing before changing anything here:
//!
//! - **Deferred create.** No file exists until the first history item, so an
//!   idle session leaves nothing on disk — a checkpoint alone must not
//!   materialize one either.
//! - **A failure stops nothing, and is not the end of it.** Recording must
//!   never kill the TUI, so a failed write is kept as why
//!   ([`SessionRecorder::failure`]), which the session says in a warning
//!   (`docs/screen/warnings.md`). An append lands whole or not at all: what
//!   it couldn't write stays to be written, with the next item, once
//!   [`RETRY_AFTER`] has passed, or at once where the conversation is about
//!   to be let go ([`SessionRecorder::retry_now`]).
//! - **One writer per conversation.** The recorder holds the conversation's
//!   lock with its file (`docs/sessions/session-lock.md`): from before a new
//!   file is created, or as a resume hands it over, until `/clear`, another
//!   conversation or a quit's last record lets it go. A conversation another
//!   process holds is shown read-only, and nothing is written while it is.
//! - **The title stays in reach.** Whatever write carries the thread title
//!   ends with it, and the write that would leave it further than
//!   `session::TITLE_REACH` from the end writes it again: the `/resume`
//!   listing reads only a file's tail for it (`docs/screen/thread-title.md`).
//! - **Goals belong to the conversation.** A changed goal appends a snapshot
//!   or a clear even when the transcript stays still. A rewrite keeps only
//!   the current goal (`docs/slash-commands/goal.md`).
//! - **So do its finished background shells.** Each is appended once, as it
//!   ends, and a rewrite keeps those still listed, a backtrack's included: a
//!   shell ran whatever is rewound (`docs/tools/background.md`).
//! - **And the tasks MCP servers go on with for it.** Each is appended as it
//!   begins, so that even a crash leaves the next resume something to ask
//!   after, and is over once it is listed with the finished shells
//!   (`docs/extensions/mcp-tasks.md`).

use std::borrow::{Borrow, Cow};
use std::collections::VecDeque;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alter_zero::app::{BackgroundShell, HistoryItem};
use alter_zero::checkpoint;
use alter_zero::goal::Goal;
use alter_zero::llm::ModelSelection;
use alter_zero::llm::mcp::McpTaskTicket;
use alter_zero::session::{self, RequestUsage, SessionMeta};

use super::host::{session_id, utc_stamp};
use super::resume::sessions_root;
use super::session_lock::{self, SessionLock};

/// A rewrite's buffer: a few hundred writes for a session of many
/// megabytes, and below the allocator's mmap threshold, so it comes from the
/// heap and goes back to it.
const ROLLOUT_WRITE_BUFFER: usize = 64 * 1024;

/// How long a write that failed waits for another try while nothing new has
/// come to record: the loop asks after every event.
const RETRY_AFTER: Duration = Duration::from_secs(10);

/// The last write, which failed.
struct Failure {
    /// The system's words for it.
    reason: String,
    /// The history it was to record, by its length and generation: while
    /// that stands still, the next try waits.
    history: (usize, u64),
    /// When the next try is due; `None` for now.
    due: Option<Instant>,
    /// The file is not what was last recorded in it, so only writing it
    /// whole puts it right: a rewrite failed, or the file is gone.
    whole: bool,
}

/// How far the file had got before an append, which puts it all back when it
/// fails: what it was to write is still to be written.
struct Marks {
    recorded: usize,
    repair_newline: bool,
    written: Option<ModelSelection>,
    usage_written: usize,
    checkpoints_written: usize,
    tasks_written: usize,
    shells_pending: usize,
    goal_pending: bool,
    title_written: Option<String>,
    title_reach: u64,
}

/// Records the conversation to a rollout file as it happens — codex's
/// `RolloutRecorder`, sized down to this loop (see `docs/sessions/resume.md`).
///
/// The pure format lives in [`session`]; this owns the impurities: the root
/// dir from the environment, the local clock for the dated path, the UTC
/// write stamps, and the file appends. `recorded` is the on-disk watermark
/// (the scrollback `committed` pattern): [`sync`] appends history growth,
/// rewrites on a truncation (the Esc-Esc backtrack rewind), and does nothing
/// when the length is unchanged. No failure stops the session — recording
/// must never kill the TUI (codex logs and carries on the same way) — and
/// [`failure`](SessionRecorder::failure) says there is one.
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
    /// The lock on the active conversation (`docs/sessions/session-lock.md`):
    /// taken before a new file is created, handed over by a resume, and let
    /// go with the conversation — so no other alter-zero writes it meanwhile.
    /// `None` where no lock can be taken, which leaves the conversation
    /// unguarded rather than unrecorded.
    lock: Option<SessionLock>,
    /// The conversation shown **read-only** — another process holds it — by
    /// its file: nothing is written while this is set, and a retry or a fork
    /// re-reads the file it names.
    read_only: Option<PathBuf>,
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
    /// The background shells that have ended in this conversation, as the ↓
    /// manager lists them, newest first (`docs/tools/background.md`) — the
    /// `background_shell` lines' in-memory mirror, held like the checkpoints
    /// so a rewrite can write them again and a fork can take them along.
    shells: VecDeque<BackgroundShell>,
    /// How many of [`shells`](Self::shells), from the newest, are not on disk
    /// yet.
    shells_pending: usize,
    /// The tasks MCP servers go on with for this conversation
    /// (`docs/extensions/mcp-tasks.md`), in the order they began: what the
    /// file has an `mcp_task` line for and no end of, held like the shells.
    tasks: Vec<McpTaskTicket>,
    /// How many of [`tasks`](Self::tasks) are already on disk.
    tasks_written: usize,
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
    /// The conversation's thread title (`docs/screen/thread-title.md`) — what
    /// the file's `thread_title` sidecar line records, so a resume brings
    /// the name back. `None` while the conversation has none.
    title: Option<String>,
    /// What the active file's **newest** `thread_title` line says — the
    /// title's on-disk watermark, the model selection's pattern: a title
    /// that differs is written at the next [`sync`](Self::sync), and a
    /// rewrite re-emits it. Whatever write carries it ends with it.
    title_written: Option<String>,
    /// How far from the active file's end its newest `thread_title` line
    /// starts, in bytes, counted as each write lands: kept within
    /// `session::TITLE_REACH` by writing the title again at the end of the
    /// write that would pass it ([`end_with_title`](Self::end_with_title)),
    /// so the `/resume` listing finds the name in the file's tail
    /// (`docs/screen/thread-title.md`). 0 while the file has no title.
    title_reach: u64,
    /// The current goal, kept for rewrites and forks.
    goal: Option<Goal>,
    /// The next append must record a change, including a clear.
    goal_pending: bool,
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
    /// The id of the conversation the next file is a copy of
    /// (`SessionMeta::forked_from`, `docs/sessions/fork.md`): set as a fork
    /// starts its conversation, written into the meta of the file it
    /// creates, and cleared by [`start_new`](Self::start_new), since a
    /// `/clear`'s fresh conversation is no copy.
    forked_from: Option<String>,
    /// The link a resumed conversation was opened through, when it was one:
    /// `active` names the file it leads to, and `/archive` moves the link
    /// where the `/resume` listing shows it (`docs/sessions/archive.md`).
    opened_through: Option<PathBuf>,
    /// Why the last write failed ([`failure`](Self::failure)); `None` while
    /// the file is whole.
    failed: Option<Failure>,
    /// Where the conversation's file goes, once it has been tried: a create
    /// that failed is tried again at the same place.
    reserved: Option<PathBuf>,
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
            lock: None,
            read_only: None,
            recorded: 0,
            repair_newline: false,
            checkpoints: Vec::new(),
            checkpoints_written: 0,
            usage: Vec::new(),
            usage_written: 0,
            shells: VecDeque::new(),
            shells_pending: 0,
            tasks: Vec::new(),
            tasks_written: 0,
            cwd: cwd.display().to_string(),
            model: model.to_string(),
            selection,
            written: None,
            keep_record: false,
            title: None,
            title_written: None,
            title_reach: 0,
            goal: None,
            goal_pending: false,
            next_id: id,
            conversation: alter_zero::llm::hooks::ConversationCell::default(),
            generation: 0,
            forked_from: None,
            opened_through: None,
            failed: None,
            reserved: None,
        }
    }

    /// Where the conversation was to be saved and why it isn't, while it
    /// isn't.
    pub(crate) fn failure(&self) -> Option<(&Path, &str)> {
        let reason = self.failed.as_ref().map(|failed| failed.reason.as_str());
        self.root.as_deref().zip(reason)
    }

    /// How long until a write that failed is worth another try; nothing while
    /// the file is whole. The loop is woken for it, since a file nobody is
    /// typing at is saved no less.
    pub(crate) fn retry_in(&self) -> Option<Duration> {
        let failed = self.failed.as_ref()?;
        let now = Instant::now();
        Some(
            failed
                .due
                .map_or(Duration::ZERO, |due| due.saturating_duration_since(now)),
        )
    }

    /// The next [`sync`](Self::sync) tries again whatever the wait: the
    /// conversation is about to be let go, and there is no later.
    pub(crate) fn retry_now(&mut self) {
        if let Some(failed) = &mut self.failed {
            failed.due = None;
        }
    }

    /// Keep why a write of `history` failed.
    fn fail(&mut self, error: &std::io::Error, history: (usize, u64), whole: bool) {
        self.failed = Some(Failure {
            reason: error.to_string(),
            history,
            due: Some(Instant::now() + RETRY_AFTER),
            whole,
        });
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

    /// The conversation's thread title as it is now
    /// (`docs/screen/thread-title.md`), handed over before every sync: one
    /// that differs from the newest on disk is appended by the next
    /// [`sync`](Self::sync), and a rewrite writes it whatever it is — a
    /// title taken back with its message included. A title alone never
    /// creates a file: the message that asked for it always has. A compare
    /// when nothing changed, so the loop's every turn allocates nothing.
    pub(crate) fn set_title(&mut self, title: Option<&str>) {
        if self.title.as_deref() != title {
            self.title = title.map(str::to_string);
        }
    }

    /// Whether the file's newest `thread_title` line is out of date. A title
    /// gone to none waits for the rewrite that takes its message away.
    fn title_pending(&self) -> bool {
        self.title.is_some() && self.title != self.title_written
    }

    /// Mirror the conversation's goal at each sync. An unchanged goal costs
    /// just a comparison. A clear before the first write needs no record.
    pub(crate) fn set_goal(&mut self, goal: Option<&Goal>) {
        if self.goal.as_ref() != goal && goal.is_none_or(Goal::is_valid) {
            self.goal = goal.cloned();
            self.goal_pending = goal.is_some() || self.active.is_some();
        }
    }

    /// The background shells that have ended, as the ↓ manager lists them
    /// (`docs/tools/background.md`), handed over before every sync: the next
    /// [`sync`](Self::sync) appends those that ended since the last. Just a
    /// comparison when none has. With recording disabled nothing is held, as
    /// for a request's usage ([`record_usage`](Self::record_usage)). Among
    /// them are the tasks that are over ([`open_task`](Self::open_task)).
    pub(crate) fn set_shells(&mut self, listed: &VecDeque<BackgroundShell>) {
        if self.root.is_none() {
            return;
        }
        let newest = self.shells.front().map(|shell| &shell.id);
        let known = listed.iter().position(|shell| Some(&shell.id) == newest);
        let ended = known.unwrap_or(listed.len());
        if ended > 0 {
            self.shells.clone_from(listed);
            self.shells_pending += ended;
            let over =
                |task: &McpTaskTicket| listed.iter().take(ended).any(|end| end.id == task.id);
            let written = &self.tasks[..self.tasks_written];
            self.tasks_written -= written.iter().filter(|task| over(task)).count();
            self.tasks.retain(|task| !over(task));
        }
    }

    /// An MCP server goes on with a task for this conversation
    /// (`docs/extensions/mcp-tasks.md`): the next [`sync`](Self::sync)
    /// appends it. Not one the file has already, taken up again by a resume.
    pub(crate) fn open_task(&mut self, ticket: McpTaskTicket) {
        if self.root.is_some() && self.tasks.iter().all(|task| task.id != ticket.id) {
            self.tasks.push(ticket);
        }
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
        // Another process's conversation, shown: never written
        // (docs/sessions/session-lock.md).
        if self.read_only.is_some() {
            return;
        }
        // The last write failed: another try at the same thing waits its
        // turn, and one of the whole file waits whatever has come since, for
        // that takes as long as the conversation is.
        if let Some(failed) = &self.failed {
            let waiting = self.retry_in().is_some_and(|wait| !wait.is_zero());
            if waiting && (failed.whole || failed.history == (history.len(), generation)) {
                return;
            }
            if failed.whole && self.active.is_some() {
                self.generation = generation;
                self.rewrite(history);
                return;
            }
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
        // usage (docs/sessions/rollout-records.md), a finished background
        // shell (docs/tools/background.md), an MCP server's task
        // (docs/extensions/mcp-tasks.md), a changed model selection
        // (docs/sessions/session-model.md), title (docs/screen/thread-title.md)
        // or goal (docs/slash-commands/goal.md).
        if !items_grew
            && !checkpoints_pending
            && !usage_pending
            && self.shells_pending == 0
            && self.tasks.len() == self.tasks_written
            && !self.selection_pending()
            && !self.title_pending()
            && !self.goal_pending
        {
            // …so nothing a failed write left out either: it was taken back.
            self.failed = None;
            return;
        }
        // A checkpoint with no file yet (the startup/`/clear` pristine snapshot)
        // must NOT materialize a rollout file — codex's deferred create: an
        // empty session leaves no file. Hold it in memory until a history item
        // creates the file, at which point `append` flushes it alongside. A
        // pending checkpoint with a file that already exists does flush now.
        // A selection alone is held the same way: the create writes it.
        if !items_grew && self.active.is_none() {
            self.failed = None;
            return;
        }
        self.append(&history[self.recorded..]);
        // The file went away under it: it is written again, and its folder
        // made, now rather than after the wait.
        if self.failed.as_ref().is_some_and(|failed| failed.whole) {
            self.rewrite(history);
        }
    }

    /// [`sync`](Self::sync) for a write no use of the conversation brought
    /// about: the recap of one its user has left
    /// (`docs/slash-commands/recap.md`), or the shells a quit stops
    /// (`docs/tools/background.md`). The file keeps the time it had, for
    /// that is when the conversation was last used: `--continue` and
    /// `/resume` go by it (`docs/sessions/resume.md`), and must not take one
    /// left open for the one worked in since.
    pub(crate) fn sync_unasked(&mut self, history: &[HistoryItem], generation: u64) {
        let used = self
            .active_path()
            .and_then(|path| std::fs::metadata(path).ok())
            .and_then(|meta| meta.modified().ok());
        self.sync(history, generation);
        if let (Some(used), Some(path)) = (used, self.active_path())
            && let Ok(file) = std::fs::OpenOptions::new().append(true).open(path)
        {
            let _ = file.set_modified(used);
        }
    }

    /// `/clear` starts a fresh session (codex's `/new`): the next recorded
    /// item creates a new file; the old file keeps what it had, and its lock
    /// is let go. A fork of a conversation shown read-only starts the same
    /// way: its first sync writes the whole history shown to the new file.
    pub(crate) fn start_new(&mut self) {
        self.active = None;
        // The old conversation is let go: another alter-zero may take it now.
        self.lock = None;
        self.read_only = None;
        self.recorded = 0;
        self.repair_newline = false;
        self.checkpoints.clear();
        self.checkpoints_written = 0;
        // …and so do the requests the old one paid for, and the shells that
        // ended in it.
        self.usage.clear();
        self.usage_written = 0;
        self.shells.clear();
        self.shells_pending = 0;
        self.tasks.clear();
        self.tasks_written = 0;
        // The new conversation runs on the session's own model: its file
        // records that at creation, a kept record belonging to the old file.
        self.written = None;
        self.keep_record = false;
        // …and has no name until its first message is answered
        // (docs/screen/thread-title.md).
        self.title = None;
        self.title_written = None;
        self.title_reach = 0;
        self.goal = None;
        self.goal_pending = false;
        // It is no copy of anything, unless the fork starting it says so.
        self.forked_from = None;
        self.opened_through = None;
        // …nor has any write of it failed.
        self.failed = None;
        self.reserved = None;
        // …and has an id of its own from this moment, so the
        // `SessionStart(clear)` that announces it already names the id its
        // file will carry (docs/extensions/hooks.md).
        self.next_id = session_id();
        self.publish_conversation();
    }

    /// A fork starts its conversation (`docs/sessions/fork.md`): a new one,
    /// as [`start_new`](Self::start_new) starts it, whose file names
    /// `forked_from`, the conversation it is a copy of, in its meta.
    pub(crate) fn start_fork(&mut self, forked_from: Option<String>) {
        self.start_new();
        self.forked_from = forked_from;
    }

    /// Show the conversation at `path` — held by another alter-zero —
    /// read-only (`docs/sessions/session-lock.md`): the conversation this
    /// recorder had is let go as a `/clear` lets it go, and nothing is written
    /// until a resume adopts a conversation or a fork starts one.
    pub(crate) fn open_read_only(&mut self, path: PathBuf) {
        self.start_new();
        self.read_only = Some(path);
    }

    /// The quit's: let the conversation go once its last record is written,
    /// so another alter-zero's R takes it without waiting out the hooks and
    /// teardown that follow (`docs/sessions/session-lock.md`). The lock is
    /// held exactly while this process may write the file, so the file is
    /// not written again: it is shown, as a read-only one is. The
    /// conversation stays active, so [`Self::session_id`] still names it for
    /// the exit hint.
    pub(crate) fn let_go(&mut self) {
        self.lock = None;
        self.read_only = self.active.as_ref().map(|(path, _)| path.clone());
    }

    /// `/archive` (`docs/sessions/archive.md`): put the conversation this
    /// recorder writes away in the sessions root's `archived/` folder
    /// ([`archive_held_session`](super::resume::archive_held_session)),
    /// under the lock it already holds, and stop writing it as a quit's
    /// [`let_go`](Self::let_go) does: the conversation stays named, at its
    /// new path, so the `SessionEnd` that follows names the file where it
    /// now is, and nothing lands in it — or recreates the file it left —
    /// before [`start_new`](Self::start_new) begins the next. Its new path,
    /// or why it stayed: refused while the conversation is shown read-only
    /// (another app holds it), before anything of it was saved, and when the
    /// move fails, the recorder going on as it was.
    pub(crate) fn archive(&mut self) -> Result<PathBuf, String> {
        if self.read_only.is_some() {
            return Err("Can't archive: this conversation is open in another app".to_string());
        }
        // Put away now, it would be put away short, and its screen cleared.
        if let Some(failed) = &self.failed {
            return Err(format!(
                "Can't archive: this conversation isn't being saved: {}",
                failed.reason
            ));
        }
        let (Some(root), Some((path, _))) = (self.root.as_deref(), self.active.as_mut()) else {
            return Err("Can't archive: this conversation was never saved".to_string());
        };
        // Opened through a link in the sessions folders, the conversation is
        // listed as the link, so the link moves, as Ctrl+A moves it, and the
        // file it leads to stays where it is.
        let entry = match &self.opened_through {
            Some(link) if super::resume::in_sessions_root(root, link) => link.as_path(),
            _ => path.as_path(),
        };
        let to = super::resume::archive_held_session(root, entry)?;
        *path = session_lock::rollout_file(&to);
        // The lock guarded the file where it was; this process writes it no
        // more, so it lets the conversation go.
        self.lock = None;
        self.read_only = Some(to.clone());
        self.publish_conversation();
        Ok(to)
    }

    /// The file of the conversation shown read-only, while one is.
    pub(crate) fn read_only_path(&self) -> Option<&Path> {
        self.read_only.as_deref()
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
    /// already written, so a later rewrite keeps each where it sat. `title`
    /// is the file's newest `thread_title` record
    /// (`docs/screen/thread-title.md`), the conversation's name already, not
    /// written again until it changes — or until the file's next write would
    /// leave it out of the listing's reach, which `title_reach` says how
    /// near it is to (`session::Rollout::title_reach`). The file's goal, its
    /// finished shells and the tasks it has open are already recorded. `lock`
    /// is the conversation's, taken before its file was read
    /// (`docs/sessions/session-lock.md`).
    pub(crate) fn adopt(
        &mut self,
        path: PathBuf,
        rollout: session::Rollout,
        recorded: usize,
        generation: u64,
        honoured: bool,
        lock: Option<SessionLock>,
    ) {
        let session::Rollout {
            meta,
            checkpoints,
            usage,
            model,
            title,
            title_reach,
            goal,
            shells,
            tasks,
            torn,
            ..
        } = rollout;
        // The file the lock guards, never a symlink to it: a rewrite renames
        // over the path it writes (docs/sessions/session-lock.md).
        let file = session_lock::rollout_file(&path);
        self.opened_through = (file != path).then_some(path);
        self.active = Some((file, meta));
        // Taken before the file was read; the conversation left is let go
        // only now that the new one is held.
        self.lock = lock;
        self.read_only = None;
        self.failed = None;
        self.reserved = None;
        self.recorded = recorded;
        self.repair_newline = torn;
        self.checkpoints_written = checkpoints.len();
        self.checkpoints = checkpoints;
        self.usage_written = usage.len();
        self.usage = usage;
        self.shells = shells.into_iter().rev().collect();
        self.shells_pending = 0;
        self.tasks_written = tasks.len();
        self.tasks = tasks;
        self.keep_record = !honoured && model.is_some();
        self.written = model;
        self.title.clone_from(&title);
        self.title_written = title;
        self.title_reach = title_reach;
        self.goal = goal;
        self.goal_pending = false;
        // The load that adopted this file bumped the generation; swallowing
        // it here keeps the next sync on the append path instead of
        // pointlessly rewriting the file that was just read.
        self.generation = generation;
        self.publish_conversation();
    }

    /// A newly submitted goal needs a transcript path for its opening hook.
    /// Leave the message and goal off disk until the hook allows them, even
    /// if the session is closed mid-hook (docs/slash-commands/goal.md).
    pub(crate) fn prepare_goal_submission(&mut self) {
        if self.active.is_none() && self.read_only.is_none() {
            self.append(&[]);
        }
    }

    /// Append `items`, the next of the history, as rollout lines, with
    /// everything else there is to write — materializing the file (date dirs
    /// and meta line) on the first-ever append. All of it lands or none does:
    /// what a failed append was to write is still to be written.
    fn append(&mut self, items: &[HistoryItem]) {
        let history = (self.recorded + items.len(), self.generation);
        if self.active.is_none() {
            match self.create_session() {
                Ok(created) => self.active = created,
                Err(error) => return self.fail(&error, history, false),
            }
            self.publish_conversation();
            // The create wrote the meta line and the model line together;
            // the title ends this first write, below.
            if self.active.is_some() {
                self.written = self.recorded_selection().cloned();
            }
        }
        let Some((path, _)) = self.active.clone() else {
            // Recording is disabled: what there is counts as recorded.
            self.recorded += items.len();
            return;
        };
        let marks = self.marks();
        self.recorded += items.len();
        let text = self.appended(items);
        match append_or_undo(&path, |file| file.write_all(&text)) {
            Ok(()) => self.failed = None,
            Err(AppendError { error, undone }) => {
                self.reset(marks);
                self.fail(&error, history, !undone);
            }
        }
    }

    /// How far the file has got.
    fn marks(&self) -> Marks {
        Marks {
            recorded: self.recorded,
            repair_newline: self.repair_newline,
            written: self.written.clone(),
            usage_written: self.usage_written,
            checkpoints_written: self.checkpoints_written,
            tasks_written: self.tasks_written,
            shells_pending: self.shells_pending,
            goal_pending: self.goal_pending,
            title_written: self.title_written.clone(),
            title_reach: self.title_reach,
        }
    }

    /// Back to where the file had got.
    fn reset(&mut self, marks: Marks) {
        self.recorded = marks.recorded;
        self.repair_newline = marks.repair_newline;
        self.written = marks.written;
        self.usage_written = marks.usage_written;
        self.checkpoints_written = marks.checkpoints_written;
        self.tasks_written = marks.tasks_written;
        self.shells_pending = marks.shells_pending;
        self.goal_pending = marks.goal_pending;
        self.title_written = marks.title_written;
        self.title_reach = marks.title_reach;
    }

    /// An append's text: `items`, which `recorded` already counts, and every
    /// other record the file has yet to get, each counted as written.
    fn appended(&mut self, items: &[HistoryItem]) -> Vec<u8> {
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
        // …the tasks MCP servers have gone on with since
        // (docs/extensions/mcp-tasks.md)…
        for task in &self.tasks[self.tasks_written..] {
            push_line(&mut text, &session::mcp_task_line(task, &stamp));
        }
        self.tasks_written = self.tasks.len();
        // …and the background shells that have ended since, in that order
        // (docs/tools/background.md).
        for shell in self.shells.iter().take(self.shells_pending).rev() {
            push_line(&mut text, &session::background_shell_line(shell, &stamp));
        }
        self.shells_pending = 0;
        if self.goal_pending {
            push_line(&mut text, &session::goal_line(self.goal.as_ref(), &stamp));
            self.goal_pending = false;
        }
        // A changed title last, after the message that asked for it — or the
        // same one again, when this write would leave it out of the
        // listing's reach (docs/screen/thread-title.md).
        self.end_with_title(&mut text, &stamp);
        text
    }

    /// End an append's `text` with the title when it is due: when it
    /// changed, or when `text` would leave the newest title line on disk
    /// further than `session::TITLE_REACH` from the end — the next write
    /// would leave it further still, and the `/resume` listing reads only
    /// that much of a file's tail (`docs/screen/thread-title.md`). The
    /// distance is counted either way. A title gone to none writes nothing:
    /// the rewrite that takes its message away follows.
    fn end_with_title(&mut self, text: &mut Vec<u8>, stamp: &str) {
        let reach = self.title_reach + text.len() as u64;
        let due =
            self.title_pending() || (self.title_written.is_some() && reach > session::TITLE_REACH);
        match self.title.clone().filter(|_| due) {
            Some(title) => {
                let line = session::thread_title_line(&title, stamp);
                push_line(text, &line);
                self.title_reach = line.len() as u64 + 1;
                self.title_written = Some(title);
            }
            None => self.title_reach = reach,
        }
    }

    /// Create the session file lazily: derive the dated path from the local
    /// clock (codex's layout), create the date dirs, take the conversation's
    /// lock, and write the meta line. `None` when recording is disabled.
    fn create_session(&mut self) -> std::io::Result<Option<(PathBuf, SessionMeta)>> {
        use chrono::{Datelike, Timelike};
        let Some(root) = self.root.as_ref() else {
            return Ok(None);
        };
        let id = self.next_id.clone();
        // One try after another goes to the same place, or each would leave
        // a lock file of its own.
        let path = self.reserved.clone().unwrap_or_else(|| {
            let now = chrono::Local::now();
            root.join(session::rollout_rel_path(
                (now.year(), now.month(), now.day()),
                (now.hour(), now.minute(), now.second()),
                &id,
            ))
        });
        self.reserved = Some(path.clone());
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Held before the file exists (docs/sessions/session-lock.md), so no
        // picker can take the conversation between its creation and its first
        // message. A fresh id is never held elsewhere — but were one, writing
        // would truncate the other process's file, so nothing is written.
        let lock = session_lock::acquire(&path)
            .map_err(|_| std::io::Error::other("another app is writing it"))?;
        let meta = SessionMeta {
            id,
            timestamp: utc_stamp(),
            cwd: self.cwd.clone(),
            model: self.model.clone(),
            originator: "alter-zero".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            forked_from: self.forked_from.clone(),
            // The checkout the conversation begins in, read now that it
            // does (docs/sessions/resume.md): a few small reads, once a file.
            git: super::git_info::checkout(Path::new(&self.cwd)).map(|checkout| {
                session::SessionGit {
                    branch: checkout.branch,
                    repo: Some(checkout.repo.display().to_string()),
                }
            }),
        };
        let mut head = format!("{}\n", session::meta_line(&meta, &meta.timestamp));
        // The session's model, right after the meta (docs/sessions/session-model.md).
        // A title it has already — a fork's, or one that answered before
        // the first item was written — is not here: the first append ends
        // with it, where the listing reads (docs/screen/thread-title.md).
        if let Some(selection) = self.recorded_selection() {
            head.push_str(&session::model_line(selection, &meta.timestamp));
            head.push('\n');
        }
        if let Err(error) = std::fs::write(&path, head) {
            // A full disk makes the file and then has no room for a word of
            // it: an empty one would be listed by nothing and left for good.
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        self.lock = lock;
        Ok(Some((path, meta)))
    }

    /// `/fork` (`docs/sessions/fork.md`): leave the conversation's file whole,
    /// as it stands at the fork, and go on recording the conversation to a
    /// file of its own under a new id. The original is synced first, its
    /// pictures given files of its own (`own`, [`Self::part_pictures`]),
    /// and its lock let go, so a `/resume` can take it back. Call it after
    /// the hooks' `SessionEnd`, which names the original.
    ///
    /// The fork carries what the conversation carries: its checkpoint chain
    /// — history indices are unchanged, so a backtrack in the fork still
    /// restores the tree to a turn before it — the background shells that
    /// ended in it, still listed on the screen it keeps, the tasks MCP
    /// servers go on with for it, and a model record the session could not
    /// honour ([`keep_record`](Self::keep_record)): it is the same
    /// conversation. The usage lines stay the original's, whose requests they
    /// were (`docs/sessions/rollout-records.md`); copied, each would count
    /// twice. The fork's file is written at once, not at the next turn, so
    /// the `SessionStart` that announces it names its transcript, and its
    /// meta names the original ([`start_fork`](Self::start_fork)).
    pub(crate) fn fork(
        &mut self,
        history: &[HistoryItem],
        generation: u64,
        own: impl FnMut(&Path) -> Option<PathBuf>,
    ) {
        self.retry_now();
        self.sync(history, generation);
        self.part_pictures(history, own);
        let original = self.session_id().map(str::to_string);
        let checkpoints = std::mem::take(&mut self.checkpoints);
        let shells = std::mem::take(&mut self.shells);
        let tasks = std::mem::take(&mut self.tasks);
        let kept = if self.keep_record {
            self.written.take()
        } else {
            None
        };
        let title = self.title.take();
        let goal = self.goal.take();
        self.start_fork(original);
        self.checkpoints = checkpoints;
        self.shells_pending = shells.len();
        self.shells = shells;
        self.tasks = tasks;
        self.keep_record = kept.is_some();
        self.written = kept;
        // The copy goes by the same name (docs/screen/thread-title.md).
        self.title = title;
        // Its goal counters come with it even though the original keeps
        // the per-request usage records (docs/sessions/rollout-records.md).
        self.goal = goal;
        self.goal_pending = self.goal.is_some();
        self.sync(history, generation);
    }

    /// The model the conversation's file names — what a resume of it would
    /// come back on (`docs/sessions/session-model.md`): the session's own,
    /// or the record it could not honour and kept. A switch to another
    /// directory carries the conversation on with it
    /// (`docs/sessions/worktree.md`).
    pub(crate) fn conversation_model(&self) -> Option<ModelSelection> {
        self.recorded_selection().cloned()
    }

    /// Point the conversation's file at pictures of its own, before a fork
    /// carries the conversation on (`docs/sessions/fork.md`). Each conversation
    /// deletes the pasted pictures its rewinds and edits let go of
    /// (`docs/input/image-paste.md`), so the two must not share a file. The
    /// history on screen — the fork — keeps the files it names: their paths
    /// ride in the model's prompt (`paste::annotate_image_placeholders`), and
    /// renaming them would cost the fork its cached prefix. So each picture
    /// the file names is given a new name by `own` (`clipboard::own_image`'s
    /// hard link), and the file is rewritten to name it; one `own` can't
    /// place keeps its path. Only the messages that carry a picture are
    /// copied for the rewrite, and a conversation with none isn't rewritten.
    fn part_pictures(
        &mut self,
        history: &[HistoryItem],
        mut own: impl FnMut(&Path) -> Option<PathBuf>,
    ) {
        let pictured = |item: &HistoryItem| matches!(item, HistoryItem::Message(message) if !message.images.is_empty());
        if self.read_only.is_some() || self.active.is_none() || !history.iter().any(pictured) {
            return;
        }
        let parted = history.iter().map(|item| match item {
            HistoryItem::Message(message) if !message.images.is_empty() => {
                let mut message = message.clone();
                for path in &mut message.images {
                    if let Some(owned) = own(path) {
                        *path = owned;
                    }
                }
                Cow::Owned(HistoryItem::Message(message))
            }
            item => Cow::Borrowed(item),
        });
        self.rewrite_items(history.len(), parted);
    }

    /// Rewrite the whole file (meta + every item) — the truncation path: the
    /// Esc-Esc backtrack rewound history, and the file must follow. (This
    /// normalizes the file to what this build parsed — lines a future build
    /// wrote and this one skipped are dropped; see `docs/sessions/resume.md`.)
    fn rewrite(&mut self, history: &[HistoryItem]) {
        self.rewrite_items(history.len(), history);
    }

    /// [`rewrite`](Self::rewrite) the file from `items`: the `len` items of
    /// history as the file should record them — the history itself, or a
    /// fork's original with its pictures renamed
    /// ([`part_pictures`](Self::part_pictures)).
    fn rewrite_items<I>(&mut self, len: usize, items: I)
    where
        I: IntoIterator,
        I::Item: Borrow<HistoryItem>,
    {
        self.recorded = len;
        self.repair_newline = false;
        // A truncation (backtrack) drops the checkpoints describing the
        // rewound-away future, so the file mirrors the survivors
        // (docs/sessions/checkpoint.md), in lockstep with the in-memory list.
        checkpoint::retain_surviving(&mut self.checkpoints, len);
        self.checkpoints_written = self.checkpoints.len();
        // …and the requests of the turns it cut go with them, as those turns'
        // own lines do, while a subagent's billed request stays; every
        // survivor is re-placed where it sat (docs/sessions/rollout-records.md).
        session::retain_usage(&mut self.usage, len);
        self.usage_written = self.usage.len();
        let Some((path, meta)) = self.active.clone() else {
            return;
        };
        let stamp = utc_stamp();
        // One model line, right after the meta — the selection the file
        // should name (docs/sessions/session-model.md).
        let selection = self.recorded_selection().cloned();
        // …and the title the conversation has now, last, where the listing
        // reads it (docs/screen/thread-title.md).
        let title_line = self
            .title
            .as_ref()
            .map(|title| session::thread_title_line(title, &stamp));
        // Written as it is serialized, a line at a time through a buffer: the
        // whole file used to be built in memory first — twice, a string of
        // the items copied into the string of the file (docs/performance/memory.md). The
        // same bytes `fs::write` wrote, put in the file's place once whole.
        self.remake_folder(&path);
        let written = write_rollout(&path, |out| {
            write_line(out, &session::meta_line(&meta, &meta.timestamp))?;
            if let Some(selection) = &selection {
                write_line(out, &session::model_line(selection, &stamp))?;
            }
            session::write_history_lines(out, items, 0, &self.usage, &stamp)?;
            for checkpoint in &self.checkpoints {
                write_line(out, &session::checkpoint_line(checkpoint, &stamp))?;
            }
            for task in &self.tasks {
                write_line(out, &session::mcp_task_line(task, &stamp))?;
            }
            for shell in self.shells.iter().rev() {
                write_line(out, &session::background_shell_line(shell, &stamp))?;
            }
            if self.goal.is_some() {
                write_line(out, &session::goal_line(self.goal.as_ref(), &stamp))?;
            }
            if let Some(line) = &title_line {
                write_line(out, line)?;
            }
            Ok(())
        });
        self.written = selection;
        self.shells_pending = 0;
        self.tasks_written = self.tasks.len();
        self.goal_pending = false;
        self.title_reach = title_line.map_or(0, |line| line.len() as u64 + 1);
        self.title_written.clone_from(&self.title);
        match written {
            Ok(()) => self.failed = None,
            Err(error) => self.fail(&error, (len, self.generation), true),
        }
    }

    /// Make the folder of the conversation's file again where it went away
    /// under the session, and hold the conversation again, whose lock went
    /// with it. One that can't be made fails the write that follows.
    fn remake_folder(&mut self, path: &Path) {
        let Some(folder) = path.parent().filter(|folder| !folder.exists()) else {
            return;
        };
        if std::fs::create_dir_all(folder).is_ok() {
            self.lock = session_lock::acquire(path).ok().flatten();
        }
    }
}

/// An append that failed.
#[derive(Debug)]
struct AppendError {
    error: std::io::Error,
    /// Whether the file is as it was: what it wrote of itself is taken back.
    undone: bool,
}

/// Append to the file at `path` what `write` writes, all of it or nothing.
fn append_or_undo(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<(), AppendError> {
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .map_err(|error| AppendError {
            // Nothing was written, and nothing is there to have been.
            undone: error.kind() != std::io::ErrorKind::NotFound,
            error,
        })?;
    let before = file.metadata().map(|meta| meta.len());
    write(&mut file).map_err(|error| AppendError {
        undone: before
            .and_then(|len| {
                // Opened again to write: a handle that only appends can't cut
                // a file short on Windows.
                let file = std::fs::OpenOptions::new().write(true).open(path)?;
                file.set_len(len)
            })
            .is_ok(),
        error,
    })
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

    use alter_zero::app::{Message, Role};
    use alter_zero::llm::mcp::McpTaskTicket;

    use crate::tui::session_lock::{self, OpenElsewhere};

    /// A recorder writing under `root`, where `ALTER_ZERO_SESSIONS_DIR` would
    /// point it.
    fn recorder(root: &Path) -> SessionRecorder {
        let mut recorder = SessionRecorder::new("dummy", None, Path::new("/w"), "id-1".into());
        recorder.root = Some(root.to_path_buf());
        recorder
    }

    fn message(text: &str) -> HistoryItem {
        HistoryItem::Message(Message {
            role: Role::User,
            text: text.into(),
            timestamp: String::new(),
            images: Vec::new(),
            queued: false,
        })
    }

    fn empty_rollout(id: &str) -> session::Rollout {
        let line = session::meta_line(&meta(id), "t");
        session::parse_rollout(format!("{line}\n").as_bytes())
            .expect("read")
            .expect("a rollout")
    }

    fn meta(id: &str) -> SessionMeta {
        SessionMeta {
            id: id.into(),
            timestamp: "2026-12-06T10:00:00.000Z".into(),
            cwd: "/w".into(),
            model: "dummy".into(),
            originator: "alter-zero".into(),
            version: "0.1.0".into(),
            forked_from: None,
            git: None,
        }
    }

    /// Whether another process would find the conversation at `rollout` held.
    fn held(rollout: &Path) -> bool {
        matches!(session_lock::acquire(rollout), Err(OpenElsewhere))
    }

    /// Every rollout file under `root`, sorted — the lock files left out.
    fn rollouts(root: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut dirs = vec![root.to_path_buf()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).expect("list").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if entry.file_name().to_string_lossy().starts_with("rollout-") {
                    found.push(path);
                }
            }
        }
        found.sort();
        found
    }

    /// The picker shows a conversation's branch and keeps to one repository
    /// with what its first line says of the checkout it began in
    /// (`docs/sessions/resume.md`).
    #[test]
    fn a_conversation_records_the_git_checkout_it_began_in() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join(".git")).expect("git dir");
        std::fs::write(repo.join(".git").join("HEAD"), "ref: refs/heads/main\n").expect("HEAD");
        let mut recorder = SessionRecorder::new("dummy", None, &repo, "id-1".into());
        recorder.root = Some(dir.path().join("sessions"));
        recorder.sync(&[message("hi")], 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        let text = std::fs::read_to_string(path).expect("read");
        let (meta, _) = session::parse_session(&text).expect("a session file");
        let repo_dir = repo.join(".git").canonicalize().expect("canonical");
        assert_eq!(
            meta.git,
            Some(session::SessionGit {
                branch: Some("main".into()),
                repo: Some(repo_dir.display().to_string()),
            })
        );
    }

    /// A conversation that can't be written says so, and the first write
    /// that works writes all of it (`docs/screen/warnings.md`): what was said
    /// while the disk was full must not be missing from the file for good.
    #[test]
    fn a_failed_write_is_kept_as_why_and_made_up_for() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("sessions");
        // No directory can be made under a file, whoever asks.
        std::fs::write(&root, "in the way").expect("a file");
        let mut recorder = recorder(&root);
        let mut history = vec![message("one")];
        recorder.sync(&history, 0);
        assert!(recorder.failure().is_some(), "the create failed");
        assert_eq!(recorder.active_path(), None);
        history.push(message("two"));
        recorder.sync(&history, 0);
        assert!(recorder.failure().is_some(), "and failed again");

        std::fs::remove_file(&root).expect("out of the way");
        recorder.sync(&history, 0);
        assert!(
            recorder.failure().is_some(),
            "nothing new, so the next try waits"
        );
        history.push(message("three"));
        recorder.sync(&history, 0);
        assert_eq!(recorder.failure(), None);
        let path = recorder.active_path().expect("created").to_path_buf();
        let said = |path: &Path| {
            let text = std::fs::read_to_string(path).expect("read");
            let (_, items) = session::parse_session(&text).expect("a session file");
            items.len()
        };
        assert_eq!(said(&path), 3, "all of it, not only what came after");

        // The same for a file that goes away under it.
        std::fs::remove_file(&path).expect("gone");
        std::fs::create_dir(&path).expect("a directory in its place");
        history.push(message("four"));
        recorder.sync(&history, 0);
        assert!(recorder.failure().is_some());
        std::fs::remove_dir(&path).expect("out of the way");
        history.push(message("five"));
        recorder.sync(&history, 0);
        assert_eq!(recorder.failure(), None);
        assert_eq!(said(&path), 5);
    }

    /// How many items the rollout at `path` holds.
    fn said(path: &Path) -> usize {
        let text = std::fs::read_to_string(path).expect("read");
        let (_, items) = session::parse_session(&text).expect("a session file");
        items.len()
    }

    /// Put a directory where `path` is, keeping the file aside: every write
    /// to it fails until [`unblock`].
    fn block(path: &Path) -> PathBuf {
        let aside = path.with_extension("aside");
        std::fs::rename(path, &aside).expect("aside");
        std::fs::create_dir(path).expect("a directory in its place");
        aside
    }

    fn unblock(path: &Path, aside: &Path) {
        std::fs::remove_dir(path).expect("out of the way");
        std::fs::rename(aside, path).expect("back");
    }

    /// A full disk lets the folder and the lock file be made and refuses the
    /// rest. Each try of one conversation is the same one: same reason, same
    /// place, nothing left behind, and never its own lock in its way.
    #[test]
    fn a_create_that_fails_is_tried_again_at_the_same_place() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let path = dir.path().join("rollout-2026-12-06T10-00-00-id-1.jsonl");
        std::fs::create_dir(&path).expect("a directory in the way");
        recorder.reserved = Some(path.clone());
        let mut history = vec![message("one")];
        recorder.sync(&history, 0);
        let why = recorder.failure().expect("it failed").1.to_string();
        history.push(message("two"));
        recorder.sync(&history, 0);
        assert_eq!(recorder.failure().map(|(_, why)| why), Some(why.as_str()));
        assert!(!held(&path), "nothing is held that was never made");

        std::fs::remove_dir(&path).expect("out of the way");
        history.push(message("three"));
        recorder.sync(&history, 0);
        assert_eq!(recorder.failure(), None);
        assert_eq!(
            rollouts(dir.path()),
            std::slice::from_ref(&path),
            "one file, its own"
        );
        assert_eq!(said(&path), 3);
        assert!(held(&path));
    }

    /// `/dev/full` is a disk with no room left.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_leaves_no_empty_file_behind() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let path = dir.path().join("rollout-2026-12-06T10-00-00-id-1.jsonl");
        std::os::unix::fs::symlink("/dev/full", &path).expect("a full disk");
        recorder.reserved = Some(path.clone());
        recorder.sync(&[message("one")], 0);
        assert!(
            recorder
                .failure()
                .is_some_and(|(_, why)| why.contains("No space")),
            "{:?}",
            recorder.failure()
        );
        assert!(rollouts(dir.path()).is_empty());
    }

    /// The file a goal's opening hook is given must not stand for what a
    /// failed write left unsaved.
    #[test]
    fn a_goal_that_makes_the_file_leaves_nothing_said_before_it_out() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("sessions");
        std::fs::write(&root, "in the way").expect("a file");
        let mut recorder = recorder(&root);
        let mut history = vec![message("one"), message("two")];
        recorder.sync(&history, 0);
        assert!(recorder.failure().is_some());
        std::fs::remove_file(&root).expect("out of the way");
        recorder.prepare_goal_submission();
        history.push(message("the goal"));
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        assert_eq!(said(&path), 3);
    }

    /// What can't be appended stays to be appended: making up for it needs
    /// room for what is missing, not for a second copy of the conversation,
    /// and lines a newer build wrote stay where they are.
    #[test]
    fn what_a_failed_append_missed_is_appended_once_it_can_be() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let mut history = vec![message("one")];
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        let mut text = std::fs::read_to_string(&path).expect("read");
        text.push_str("{\"type\":\"from_a_newer_build\"}\n");
        std::fs::write(&path, text).expect("write");

        recorder.set_title(Some("A title"));
        let aside = block(&path);
        history.push(message("two"));
        recorder.sync(&history, 0);
        history.push(message("three"));
        recorder.sync(&history, 0);
        assert!(recorder.failure().is_some());
        unblock(&path, &aside);
        history.push(message("four"));
        recorder.sync(&history, 0);
        assert_eq!(recorder.failure(), None);
        assert_eq!(said(&path), 4);
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(
            text.contains("from_a_newer_build"),
            "appended, not rewritten"
        );
        assert!(text.contains("A title"), "with all that was to go with it");
    }

    /// Half a line would be glued to the next one.
    #[test]
    fn an_append_cut_off_half_way_is_taken_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout-x.jsonl");
        std::fs::write(&path, "whole\n").expect("write");
        let half = append_or_undo(&path, |file| {
            file.write_all(b"ha")?;
            Err(std::io::Error::other("no room"))
        });
        let half = half.expect_err("failed");
        assert_eq!(half.error.to_string(), "no room");
        assert!(half.undone);
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "whole\n");
        append_or_undo(&path, |file| file.write_all(b"next\n")).expect("room again");
        assert_eq!(
            std::fs::read_to_string(&path).expect("read"),
            "whole\nnext\n"
        );
    }

    /// The last chance to save doesn't wait out the time between tries.
    #[test]
    fn a_retry_asked_for_does_not_wait() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let mut history = vec![message("one")];
        recorder.sync(&history, 0);
        assert_eq!(recorder.retry_in(), None);
        let path = recorder.active_path().expect("created").to_path_buf();
        let aside = block(&path);
        history.push(message("two"));
        recorder.sync(&history, 0);
        let wait = recorder.retry_in().expect("a try is due");
        assert!(wait <= RETRY_AFTER && wait > Duration::ZERO, "{wait:?}");

        // Put away now, it would be put away short.
        let why = recorder.archive().expect_err("not all of it is saved");
        assert!(why.starts_with("Can't archive: "), "{why}");

        unblock(&path, &aside);
        recorder.sync(&history, 0);
        assert!(recorder.failure().is_some(), "it waits by itself");
        recorder.retry_now();
        recorder.sync(&history, 0);
        assert_eq!(recorder.failure(), None);
        assert_eq!(said(&path), 2);
    }

    /// A fork is a last chance too: the original is let go.
    #[test]
    fn a_fork_saves_the_original_whole_first() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let mut history = vec![message("one")];
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        let aside = block(&path);
        history.push(message("two"));
        recorder.sync(&history, 0);
        unblock(&path, &aside);
        recorder.fork(&history, 0, |_| None);
        assert_eq!(said(&path), 2, "the original");
        assert_eq!(said(recorder.active_path().expect("the copy")), 2);
    }

    /// The sessions folder deleted under the app is made again, and the
    /// conversation with it, held as before.
    #[test]
    fn a_conversation_whose_folder_went_is_written_again_whole() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("sessions");
        let mut recorder = recorder(&root);
        let mut history = vec![message("one")];
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        std::fs::remove_dir_all(&root).expect("gone");
        history.push(message("two"));
        recorder.sync(&history, 0);
        assert_eq!(recorder.failure(), None);
        assert_eq!(said(&path), 2);
        assert!(held(&path), "its lock went with the folder");
    }

    /// A first message taken back leaves nothing to save.
    #[test]
    fn nothing_is_unsaved_once_what_was_is_taken_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("sessions");
        std::fs::write(&root, "in the way").expect("a file");
        let mut recorder = recorder(&root);
        recorder.sync(&[message("one")], 0);
        assert!(recorder.failure().is_some());
        recorder.sync(&[], 1);
        assert_eq!(recorder.failure(), None);
        std::fs::remove_file(&root).expect("out of the way");
        recorder.sync(&[], 1);
        assert_eq!(recorder.active_path(), None, "and makes no file");
    }

    /// A conversation is held from its first record, before anything could
    /// list its file, until a `/clear` moves the recorder on
    /// (`docs/sessions/session-lock.md`).
    #[test]
    fn a_new_conversation_is_held_from_its_first_record_until_a_clear() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.sync(&[message("hi")], 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        assert!(held(&path), "held from its first record");
        recorder.start_new();
        assert!(!held(&path), "a /clear lets it go");
    }

    /// A quit lets its conversation go once the last record is written,
    /// before the hooks and teardown that follow it, so another alter-zero's
    /// R takes it at once. Its file is not written again, and the exit hint
    /// still names it.
    #[test]
    fn a_quit_lets_its_conversation_go_once_its_last_record_is_written() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.sync(&[message("hi")], 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        let written = std::fs::read_to_string(&path).expect("read");
        recorder.let_go();
        assert!(!held(&path), "let go");
        assert_eq!(recorder.session_id(), Some("id-1"), "the exit hint's id");
        recorder.sync(&[message("hi"), message("late")], 0);
        let after = std::fs::read_to_string(&path).expect("read");
        assert_eq!(after, written, "nothing written after");
    }

    /// A resume hands the recorder the lock it took before reading the file;
    /// the conversation it leaves is let go.
    #[test]
    fn adopting_a_conversation_holds_it_and_lets_the_last_one_go() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (a, b) = (
            dir.path().join("rollout-a.jsonl"),
            dir.path().join("rollout-b.jsonl"),
        );
        std::fs::write(&a, "").expect("write");
        std::fs::write(&b, "").expect("write");
        let mut recorder = recorder(dir.path());
        for (path, id) in [(&a, "a"), (&b, "b")] {
            let lock = session_lock::acquire(path).expect("free");
            assert!(lock.is_some(), "this filesystem locks");
            recorder.adopt(path.clone(), empty_rollout(id), 0, 0, true, lock);
            assert!(held(path), "{id} is held");
        }
        assert!(!held(&a), "the conversation it left is let go");
    }

    /// `--resume` takes any path to a rollout, a symlink's included. The
    /// conversation is recorded in the file the link leads to, the one its
    /// lock guards: a rewrite renames a new file over the path it writes,
    /// and over the link it would put a file no lock guards in the link's
    /// place, and leave the conversation's own file behind.
    #[cfg(unix)]
    #[test]
    fn a_conversation_resumed_through_a_symlink_is_rewritten_where_its_lock_is() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("rollout-x.jsonl");
        std::fs::write(&file, "").expect("write");
        let link = dir.path().join("pinned.jsonl");
        std::os::unix::fs::symlink(&file, &link).expect("symlink");
        let lock = session_lock::acquire(&link).expect("free");
        assert!(lock.is_some(), "this filesystem locks");
        let mut recorder = recorder(dir.path());
        recorder.adopt(link.clone(), empty_rollout("x"), 0, 0, true, lock);
        recorder.sync(&[message("one"), message("two")], 0);
        // A backtrack: the history shrinks, and the file is rewritten.
        recorder.sync(&[message("one")], 1);

        assert!(held(&link), "the path it was resumed by is still held");
        let link_meta = std::fs::symlink_metadata(&link).expect("the link");
        assert!(link_meta.file_type().is_symlink(), "the link is a link");
        let rollout = session::parse_rollout(std::io::BufReader::new(
            std::fs::File::open(&file).expect("open"),
        ))
        .expect("read")
        .expect("a rollout");
        assert_eq!(rollout.items.len(), 1, "the rewrite reached the file");
        assert_eq!(recorder.active_path(), Some(file.as_path()));
    }

    #[test]
    fn an_archived_conversation_moves_and_is_named_where_it_went() {
        // `/archive` (docs/sessions/archive.md): the file goes to the
        // archive, and the recorder names it there, so the `SessionEnd` that
        // follows points at the file where it now is.
        let dir = tempfile::tempdir().expect("tempdir");
        let cell = alter_zero::llm::hooks::ConversationCell::default();
        let mut recorder = recorder(dir.path()).with_conversation(cell.clone());
        recorder.sync(&[message("hi")], 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        let text = std::fs::read_to_string(&path).expect("recorded");
        let to = recorder.archive().expect("archived");
        let name = path.file_name().expect("a name");
        assert_eq!(to, dir.path().join("archived").join(name));
        assert!(!path.exists(), "gone from its dated folder");
        assert_eq!(std::fs::read_to_string(&to).expect("moved"), text);
        assert_eq!(recorder.active_path(), Some(to.as_path()));
        let published = cell.read().expect("the cell").clone();
        assert_eq!(published.transcript_path, Some(to.display().to_string()));
        assert_eq!(published.id.as_deref(), recorder.session_id());
        assert!(!held(&to), "the conversation is let go");
    }

    #[test]
    fn an_archived_conversation_is_written_no_more() {
        // Between the move and the next conversation nothing may land in the
        // archived file — and nothing may recreate the one it left.
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.sync(&[message("hi")], 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        let to = recorder.archive().expect("archived");
        let text = std::fs::read_to_string(&to).expect("moved");
        recorder.sync(&[message("hi"), message("late")], 0);
        recorder.sync(&[], 1);
        assert_eq!(std::fs::read_to_string(&to).expect("kept"), text);
        assert!(!path.exists(), "nothing recreated the file it left");
        // The next conversation records a file of its own.
        recorder.start_new();
        recorder.sync(&[message("next")], 2);
        let next = recorder.active_path().expect("created").to_path_buf();
        assert_ne!(next, to);
        assert_eq!(rollouts(dir.path()), {
            let mut both = vec![next, to];
            both.sort();
            both
        });
    }

    #[test]
    fn a_conversation_another_app_holds_is_not_archived() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout-x.jsonl");
        std::fs::write(&path, "theirs\n").expect("write");
        let mut recorder = recorder(dir.path());
        recorder.open_read_only(path.clone());
        let why = recorder.archive().expect_err("refused");
        assert_eq!(
            why,
            "Can't archive: this conversation is open in another app"
        );
        assert!(path.exists());
        assert_eq!(recorder.read_only_path(), Some(path.as_path()));
    }

    #[test]
    fn a_conversation_never_saved_is_not_archived() {
        // Nothing recorded yet, or recording off (no sessions root): there
        // is no file to put away.
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let why = recorder.archive().expect_err("refused");
        assert_eq!(why, "Can't archive: this conversation was never saved");
        let mut off = recorder;
        off.root = None;
        assert_eq!(
            off.archive().expect_err("refused"),
            "Can't archive: this conversation was never saved"
        );
        assert!(rollouts(dir.path()).is_empty());
    }

    #[test]
    fn a_failed_archive_leaves_the_conversation_recording_where_it_was() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.sync(&[message("hi")], 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        // A file of the same name is already archived: the move is refused.
        let taken = dir
            .path()
            .join("archived")
            .join(path.file_name().expect("a name"));
        std::fs::create_dir_all(taken.parent().expect("a folder")).expect("folder");
        std::fs::write(&taken, "other\n").expect("write");
        let why = recorder.archive().expect_err("refused");
        assert!(why.starts_with("Can't archive:"), "{why}");
        assert_eq!(recorder.active_path(), Some(path.as_path()));
        assert!(held(&path), "still this process's");
        recorder.sync(&[message("hi"), message("more")], 0);
        let text = std::fs::read_to_string(&path).expect("kept");
        assert!(text.contains("more"), "it records on where it was");
        assert_eq!(std::fs::read_to_string(&taken).expect("kept"), "other\n");
    }

    /// A conversation opened through a link in the sessions folders is
    /// listed as the link, so `/archive` moves the link, as the picker's
    /// Ctrl+A does, and the file it leads to stays where it is; a relative
    /// link, which the move would break, stays too.
    #[cfg(unix)]
    #[test]
    fn a_conversation_opened_through_a_link_archives_the_link() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("sessions");
        let rel = session::rollout_rel_path((2026, 12, 6), (10, 0, 0), "x");
        let name = rel.file_name().expect("a name");
        let file = dir.path().join("kept").join(name);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("folder");
        std::fs::write(&file, "").expect("write");
        let link = root.join(&rel);
        std::fs::create_dir_all(link.parent().expect("a folder")).expect("folder");
        // Up from the dated folder (`YYYY/MM/DD`) and the root, then down.
        let up = Path::new("../../../..").join("kept").join(name);
        std::os::unix::fs::symlink(&up, &link).expect("symlink");
        let lock = session_lock::acquire(&link).expect("free");
        let mut recorder = recorder(&root);
        recorder.adopt(link.clone(), empty_rollout("x"), 0, 0, true, lock);
        let refused = recorder.archive().expect_err("a relative link");
        assert!(refused.contains("relative link"), "{refused}");
        assert!(file.exists(), "the file stays where it is");
        std::fs::remove_file(&link).expect("unlink");
        std::os::unix::fs::symlink(&file, &link).expect("symlink");
        let to = recorder.archive().expect("archived");
        assert_eq!(to, root.join("archived").join(name));
        let moved = std::fs::symlink_metadata(&to).expect("moved");
        assert!(moved.file_type().is_symlink(), "the link moved");
        assert!(file.exists(), "the file stays where it is");
        assert_eq!(recorder.active_path(), Some(file.as_path()));
    }

    /// The link is known by where it sits, however its path was spelled:
    /// opened through another name for the sessions folder (`--resume` with
    /// a path through a linked folder), the link still moves.
    #[cfg(unix)]
    #[test]
    fn a_link_opened_by_another_spelling_of_its_folder_archives_the_link() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("sessions");
        let rel = session::rollout_rel_path((2026, 12, 6), (10, 0, 0), "x");
        let name = rel.file_name().expect("a name");
        let file = dir.path().join("kept").join(name);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("folder");
        std::fs::write(&file, "").expect("write");
        let link = root.join(&rel);
        std::fs::create_dir_all(link.parent().expect("a folder")).expect("folder");
        std::os::unix::fs::symlink(&file, &link).expect("symlink");
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&root, &alias).expect("symlink");
        let opened = alias.join(&rel);
        let lock = session_lock::acquire(&opened).expect("free");
        let mut recorder = recorder(&root);
        recorder.adopt(opened, empty_rollout("x"), 0, 0, true, lock);
        let to = recorder.archive().expect("archived");
        assert_eq!(to, root.join("archived").join(name));
        let moved = std::fs::symlink_metadata(&to).expect("moved");
        assert!(moved.file_type().is_symlink(), "the link moved");
        assert!(file.exists(), "the file stays where it is");
    }

    /// A link kept outside the sessions folders is the user's own, not what
    /// the listing shows: `/archive` moves the conversation's file, as it
    /// does a file opened by its path, and leaves the link alone.
    #[cfg(unix)]
    #[test]
    fn a_conversation_opened_through_a_link_elsewhere_archives_its_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("sessions");
        let rel = session::rollout_rel_path((2026, 12, 6), (10, 0, 0), "x");
        let file = root.join(&rel);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("folder");
        std::fs::write(&file, "").expect("write");
        let pin = dir.path().join("pinned.jsonl");
        std::os::unix::fs::symlink(&file, &pin).expect("symlink");
        let lock = session_lock::acquire(&pin).expect("free");
        let mut recorder = recorder(&root);
        recorder.adopt(pin.clone(), empty_rollout("x"), 0, 0, true, lock);
        let to = recorder.archive().expect("archived");
        assert_eq!(
            to,
            root.join("archived").join(rel.file_name().expect("a name"))
        );
        assert!(std::fs::symlink_metadata(&to).expect("moved").is_file());
        assert!(std::fs::symlink_metadata(&pin).is_ok(), "the link stays");
    }

    /// A conversation another process holds is shown, never written: no
    /// append to its file, no file of its own, and no id for the exit hint.
    #[test]
    fn a_conversation_shown_read_only_is_never_written() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout-x.jsonl");
        std::fs::write(&path, "theirs\n").expect("write");
        let mut recorder = recorder(dir.path());
        recorder.open_read_only(path.clone());
        assert_eq!(recorder.read_only_path(), Some(path.as_path()));
        recorder.sync(&[message("one"), message("two")], 1);
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "theirs\n");
        assert_eq!(rollouts(dir.path()), std::slice::from_ref(&path));
        assert_eq!(recorder.session_id(), None);
        assert!(!held(&path), "showing it takes no lock");
    }

    /// `f` on the notice: the recorder starts a conversation of its own, whose
    /// first sync writes the whole history shown to a new file, held, and the
    /// original keeps its owner's lines.
    #[test]
    fn a_fork_writes_the_shown_conversation_to_a_file_of_its_own() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original = dir.path().join("rollout-x.jsonl");
        std::fs::write(&original, "theirs\n").expect("write");
        let mut recorder = recorder(dir.path());
        recorder.open_read_only(original.clone());
        let history = [message("one"), message("two")];
        recorder.sync(&history, 1);
        recorder.start_new();
        assert_eq!(recorder.read_only_path(), None);
        recorder.sync(&history, 1);
        let fork = recorder
            .active_path()
            .expect("the fork's file")
            .to_path_buf();
        assert_eq!(rollouts(dir.path()).len(), 2, "the original and the fork");
        assert_eq!(
            std::fs::read_to_string(&original).expect("read"),
            "theirs\n"
        );
        let file = std::fs::File::open(&fork).expect("open");
        let rollout = session::parse_rollout(std::io::BufReader::new(file))
            .expect("read")
            .expect("a rollout");
        assert_eq!(rollout.items.len(), 2, "the whole history shown");
        assert!(held(&fork), "the fork is this process's");
    }

    // --- the thread title (docs/screen/thread-title.md) ---

    /// How many `thread_title` lines the file at `path` holds.
    fn title_lines(path: &Path) -> usize {
        std::fs::read_to_string(path)
            .expect("read")
            .lines()
            .filter(|line| line.contains("\"type\":\"thread_title\""))
            .count()
    }

    /// The last line of the file at `path`.
    fn last_line(path: &Path) -> String {
        let text = std::fs::read_to_string(path).expect("read");
        text.lines().last().unwrap_or_default().to_string()
    }

    /// Whether `line` is a title record naming `title`.
    fn names(line: &str, title: &str) -> bool {
        line.contains("\"type\":\"thread_title\"")
            && line.contains(&format!("\"title\":\"{title}\""))
    }

    /// Whatever write carries the title ends with it — a new file's first
    /// write, an append, a rewrite — so the `/resume` listing finds it in
    /// the file's tail (docs/screen/thread-title.md).
    #[test]
    fn a_title_is_the_last_line_of_the_write_that_carries_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let history = [
            message("say hello"),
            message("now a haiku"),
            message("about rust"),
        ];
        recorder.set_title(Some("Say hello"));
        recorder.sync(&history[..1], 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        assert!(
            names(&last_line(&path), "Say hello"),
            "a new file's first write"
        );
        recorder.set_title(Some("Haiku about Rust"));
        recorder.sync(&history, 0);
        assert!(
            names(&last_line(&path), "Haiku about Rust"),
            "an append's, after the items it writes"
        );
        recorder.sync(&history[..2], 1);
        assert!(names(&last_line(&path), "Haiku about Rust"), "a rewrite's");
        assert_eq!(title_lines(&path), 1, "the rewrite wrote it once");
    }

    /// The newest title line never starts further from the end than
    /// `session::TITLE_REACH`: the write that would leave it further back
    /// ends with it again — and no write before that one does.
    #[test]
    fn the_newest_title_is_kept_within_reach_of_the_end() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.set_title(Some("Say hello"));
        let mut history = vec![message("say hello")];
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        // A message a quarter of the reach long: three leave the title in
        // reach, the fourth would not.
        let quarter = usize::try_from(session::TITLE_REACH / 4).expect("a small reach");
        for _ in 0..3 {
            history.push(message(&"x".repeat(quarter)));
            recorder.sync(&history, 0);
        }
        assert_eq!(title_lines(&path), 1, "in reach: written once");
        history.push(message(&"x".repeat(quarter)));
        recorder.sync(&history, 0);
        assert_eq!(title_lines(&path), 2, "out of reach: written again");
        assert!(names(&last_line(&path), "Say hello"), "at the end");
        for _ in 0..9 {
            history.push(message(&"x".repeat(quarter)));
            recorder.sync(&history, 0);
            let reach = read_back(&path).title_reach;
            assert!(reach <= session::TITLE_REACH, "{reach} bytes from the end");
            assert_eq!(
                crate::tui::resume::read_title(&path).as_deref(),
                Some("Say hello"),
                "the listing's tail read finds it"
            );
        }
        assert_eq!(read_back(&path).title.as_deref(), Some("Say hello"));
    }

    /// A resumed file whose newest title lies further back than the reach —
    /// one written before the reach was kept — gets it again with its next
    /// write, which the resume's own read measured.
    #[test]
    fn an_adopted_title_out_of_reach_is_written_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout-x.jsonl");
        let far = "x".repeat(usize::try_from(session::TITLE_REACH).expect("a small reach"));
        let text = [
            session::meta_line(&meta("x"), "t"),
            session::item_line(&message("one"), "t"),
            session::thread_title_line("Say hello", "t"),
            session::item_line(&message(&far), "t"),
        ]
        .join("\n");
        std::fs::write(&path, format!("{text}\n")).expect("write");
        let rollout = read_back(&path);
        assert!(rollout.title_reach > session::TITLE_REACH, "out of reach");
        let mut recorder = recorder(dir.path());
        let count = rollout.items.len();
        recorder.adopt(path.clone(), rollout, count, 0, true, None);
        recorder.set_title(Some("Say hello"));
        let history = [message("one"), message(&far), message("two")];
        recorder.sync(&history, 0);
        assert_eq!(title_lines(&path), 2, "written again");
        assert!(names(&last_line(&path), "Say hello"), "at the end");
        assert!(read_back(&path).title_reach <= session::TITLE_REACH);
    }

    /// Whatever a conversation writes — short messages and long ones, its
    /// title kept or changed, a rewind, a fork, a `/clear` — the tail the
    /// `/resume` listing reads names it as it is now, and names nothing
    /// before it has a title (docs/screen/thread-title.md).
    #[test]
    fn the_files_tail_always_names_the_conversation() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = |bound: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % bound
        };
        let mut history: Vec<HistoryItem> = Vec::new();
        let mut generation = 0;
        let mut title: Option<String> = None;
        for step in 0..300 {
            match next(40) {
                0 | 1 => title = Some(format!("Title {step}")),
                2 if history.len() > 1 => {
                    history.truncate(history.len() / 2);
                    generation += 1;
                }
                3 => recorder.fork(&history, generation, |_| None),
                4 => {
                    recorder.start_new();
                    history.clear();
                    title = None;
                    generation += 1;
                }
                _ => {
                    let bytes = next(session::TITLE_REACH / 2);
                    history.push(message(&"x".repeat(usize::try_from(bytes).expect("small"))));
                }
            }
            recorder.set_title(title.as_deref());
            recorder.sync(&history, generation);
            if let Some(path) = recorder.active_path() {
                assert_eq!(crate::tui::resume::read_title(path), title, "step {step}");
            }
        }
    }

    /// A title is appended once it changes, not written again while it is
    /// within the listing's reach, and never creates a file on its own: the
    /// message that asked for it always has.
    #[test]
    fn a_title_is_recorded_after_the_message_that_asked_for_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.set_title(Some("Say hello"));
        recorder.sync(&[], 0);
        assert!(
            rollouts(dir.path()).is_empty(),
            "a title alone never creates a file"
        );
        let history = [message("say hello")];
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        assert_eq!(read_back(&path).title.as_deref(), Some("Say hello"));
        recorder.set_title(Some("World chess champion"));
        recorder.sync(&history, 0);
        assert_eq!(
            read_back(&path).title.as_deref(),
            Some("World chess champion"),
            "appended: the newest wins"
        );
        recorder.sync(&history, 0);
        recorder.set_title(Some("World chess champion"));
        recorder.sync(&history, 0);
        assert_eq!(title_lines(&path), 2, "an unchanged title is written once");
    }

    /// A message taken back — an undo, a refused prompt — takes its title
    /// with it, and the rewrite that erases the message writes the title the
    /// conversation has now: the one before it, or none.
    #[test]
    fn a_rewrite_records_the_title_the_conversation_has_now() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let history = [message("who is the champ"), message("now a haiku")];
        recorder.set_title(Some("World chess champion"));
        recorder.sync(&history[..1], 0);
        recorder.set_title(Some("Haiku about Rust"));
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        assert_eq!(read_back(&path).title.as_deref(), Some("Haiku about Rust"));
        recorder.set_title(Some("World chess champion"));
        recorder.sync(&history[..1], 1);
        assert_eq!(
            read_back(&path).title.as_deref(),
            Some("World chess champion")
        );
        assert_eq!(title_lines(&path), 1, "the undone title left the file");
        recorder.set_title(None);
        recorder.sync(&[], 2);
        assert_eq!(read_back(&path).title, None, "untitled again");
    }

    /// A `/clear`'s conversation starts without one.
    #[test]
    fn a_clear_starts_untitled() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.set_title(Some("Say hello"));
        recorder.sync(&[message("one")], 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        recorder.start_new();
        recorder.sync(&[message("fresh")], 1);
        let fresh = recorder.active_path().expect("a new file").to_path_buf();
        assert_ne!(fresh, path);
        assert_eq!(read_back(&fresh).title, None, "untitled");
        assert_eq!(read_back(&path).title.as_deref(), Some("Say hello"));
    }

    /// A resumed file's title is the conversation's already: it is not
    /// written again until it changes.
    #[test]
    fn an_adopted_title_is_not_written_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout-x.jsonl");
        let text = [
            session::meta_line(&meta("x"), "t"),
            session::item_line(&message("one"), "t"),
            session::thread_title_line("Say hello", "t"),
        ]
        .join("\n");
        std::fs::write(&path, format!("{text}\n")).expect("write");
        let rollout = read_back(&path);
        let mut recorder = recorder(dir.path());
        let count = rollout.items.len();
        recorder.adopt(path.clone(), rollout, count, 0, true, None);
        recorder.set_title(Some("Say hello"));
        let history = [message("one"), message("two")];
        recorder.sync(&history, 0);
        assert_eq!(title_lines(&path), 1, "the file's own title stands");
        recorder.set_title(Some("World chess champion"));
        recorder.sync(&history, 0);
        assert_eq!(
            read_back(&path).title.as_deref(),
            Some("World chess champion")
        );
    }

    /// `/fork`: the copy is the same conversation, under the same name, in a
    /// file of its own — the name last, after the history it copies, where
    /// the `/resume` listing reads it.
    #[test]
    fn a_fork_carries_the_title_into_its_own_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let history = [message("one")];
        recorder.set_title(Some("Say hello"));
        recorder.sync(&history, 0);
        let original = recorder.active_path().expect("created").to_path_buf();
        recorder.fork(&history, 0, |_| None);
        let fork = recorder.active_path().expect("the fork's").to_path_buf();
        assert_ne!(fork, original);
        assert_eq!(read_back(&fork).title.as_deref(), Some("Say hello"));
        assert_eq!(title_lines(&fork), 1);
        assert!(names(&last_line(&fork), "Say hello"), "after the history");
        assert_eq!(read_back(&original).title.as_deref(), Some("Say hello"));
    }

    #[test]
    fn goal_changes_append_once_even_with_no_new_history() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let mut goal = Goal::new("Review the patch".into());
        recorder.set_goal(Some(&goal));
        recorder.sync(&[], 0);
        assert!(recorder.active_path().is_none(), "deferred create");

        let history = [message("Review")];
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        assert_eq!(read_back(&path).goal.as_ref(), Some(&goal));
        let original = std::fs::read(&path).expect("read");
        recorder.set_goal(Some(&goal));
        recorder.sync(&history, 0);
        recorder.set_goal(Some(&Goal::new(" ".into())));
        recorder.sync(&history, 0);
        assert_eq!(std::fs::read(&path).expect("read"), original);

        goal.status = alter_zero::goal::GoalStatus::Paused;
        goal.objective = "Review the final patch".into();
        goal.tokens_used = 42;
        recorder.set_goal(Some(&goal));
        recorder.sync(&history, 0);
        assert_eq!(read_back(&path).goal, Some(goal));
        recorder.set_goal(None);
        recorder.sync(&history, 0);
        let cleared = std::fs::read(&path).expect("read");
        assert!(cleared.starts_with(&original), "appended to the same file");
        assert!(last_line(&path).contains("\"type\":\"goal_cleared\""));
        assert_eq!(read_back(&path).goal, None);
        recorder.set_goal(None);
        recorder.sync(&history, 0);
        assert_eq!(std::fs::read(&path).expect("read"), cleared);
        recorder.sync(&history, 1);
        assert_eq!(read_back(&path).goal, None, "a rewrite cannot undo a clear");
    }

    #[test]
    fn a_resumed_goal_survives_rewrites_and_forks_independently() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut goal = Goal::new("Review".into());
        goal.tokens_used = 95;
        goal.time_used_ms = 814;
        goal.token_budget = Some(500);
        let history = [message("Review"), message("also check docs")];
        let mut first = recorder(dir.path());
        first.set_goal(Some(&goal));
        first.set_title(Some("Review"));
        first.sync(&history, 0);
        let path = first.active_path().expect("created").to_path_buf();
        drop(first);

        let mut resumed = recorder(dir.path());
        let lock = session_lock::acquire(&path).expect("free");
        let rollout = read_back(&path);
        let saved = std::fs::read(&path).expect("read");
        resumed.adopt(path.clone(), rollout, history.len(), 1, true, lock);
        resumed.set_goal(Some(&goal));
        resumed.sync(&history, 1);
        assert_eq!(std::fs::read(&path).expect("read"), saved);

        let kept = &history[..1];
        resumed.sync(kept, 2);
        assert_eq!(read_back(&path).goal.as_ref(), Some(&goal));
        assert!(names(&last_line(&path), "Review"));
        resumed.fork(kept, 2, |_| None);
        let fork = resumed.active_path().expect("fork").to_path_buf();
        assert_ne!(path, fork);
        assert_eq!(read_back(&fork).goal.as_ref(), Some(&goal));
        assert!(names(&last_line(&fork), "Review"));
        let mut edited = goal.clone();
        edited.objective = "Review docs".into();
        resumed.set_goal(Some(&edited));
        resumed.sync(kept, 2);
        assert_eq!(read_back(&fork).goal, Some(edited));
        assert_eq!(read_back(&path).goal, Some(goal));

        resumed.start_new();
        resumed.sync(&[message("new")], 3);
        assert_eq!(read_back(resumed.active_path().expect("new")).goal, None);
    }

    // --- finished background shells (docs/tools/background.md) ---

    /// The ↓ manager's finished shells, newest first: one for each of `ids`.
    fn listed(ids: &[&str]) -> VecDeque<BackgroundShell> {
        let shell = |id: &&str| BackgroundShell {
            id: (*id).into(),
            kind: alter_zero::app::BgKind::Shell,
            command: "make".into(),
            description: None,
            from_model: false,
            origin: None,
            output: "built".into(),
            output_trimmed: false,
            is_screen: false,
            most_lines: 1,
            runtime: std::time::Duration::from_secs(5),
            ended: Some(alter_zero::app::ShellEnd {
                code: Some(0),
                killed: false,
                at: None,
            }),
        };
        ids.iter().map(shell).collect()
    }

    /// The shells the file at `path` names, in the order they ended.
    fn shell_ids(path: &Path) -> Vec<String> {
        let shells = read_back(path).shells;
        shells.into_iter().map(|shell| shell.id).collect()
    }

    /// A shell that ended is written by the next sync, once, whether or not
    /// the history has grown. Alone it creates no file.
    #[test]
    fn a_finished_shell_is_appended_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.set_shells(&listed(&["a"]));
        recorder.sync(&[], 0);
        assert!(recorder.active_path().is_none(), "deferred create");

        let history = [message("build it")];
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        assert_eq!(shell_ids(&path), ["a"]);
        let written = std::fs::read(&path).expect("read");
        recorder.set_shells(&listed(&["a"]));
        recorder.sync(&history, 0);
        assert_eq!(std::fs::read(&path).expect("read"), written, "none ended");

        recorder.set_shells(&listed(&["c", "b", "a"]));
        recorder.sync(&history, 0);
        assert_eq!(shell_ids(&path), ["a", "b", "c"], "as they ended");
        let grown = std::fs::read(&path).expect("read");
        assert!(grown.starts_with(&written), "appended to the same file");
    }

    /// The list lets its oldest go as another ends. Its line stays until a
    /// rewrite, which writes what is listed.
    #[test]
    fn a_rewrite_writes_the_shells_that_are_listed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let history = [message("one"), message("two")];
        recorder.set_shells(&listed(&["b", "a"]));
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        recorder.set_shells(&listed(&["c", "b"]));
        recorder.sync(&history, 0);
        assert_eq!(shell_ids(&path), ["a", "b", "c"]);
        recorder.sync(&history[..1], 1);
        assert_eq!(shell_ids(&path), ["b", "c"], "a rewind keeps the list");
        recorder.set_shells(&listed(&["d", "c"]));
        recorder.sync(&history[..1], 1);
        assert_eq!(shell_ids(&path), ["b", "c", "d"]);
    }

    /// A fork's file has the list too, since the conversation on screen
    /// goes on; a `/clear`'s conversation starts with none.
    #[test]
    fn a_fork_carries_the_finished_shells_and_a_clear_does_not() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let history = [message("one")];
        recorder.set_shells(&listed(&["b", "a"]));
        recorder.sync(&history, 0);
        let original = recorder.active_path().expect("created").to_path_buf();
        recorder.fork(&history, 0, |_| None);
        let fork = recorder.active_path().expect("the fork's").to_path_buf();
        assert_ne!(fork, original);
        assert_eq!(shell_ids(&fork), ["a", "b"]);
        assert_eq!(shell_ids(&original), ["a", "b"], "the original's stay");

        recorder.start_new();
        recorder.set_shells(&VecDeque::new());
        recorder.sync(&[message("fresh")], 1);
        let fresh = recorder.active_path().expect("a new file");
        assert!(shell_ids(fresh).is_empty());
    }

    /// A resumed file's shells are on disk already.
    #[test]
    fn an_adopted_shell_is_not_written_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let history = [message("one")];
        let mut first = recorder(dir.path());
        first.set_shells(&listed(&["b", "a"]));
        first.sync(&history, 0);
        let path = first.active_path().expect("created").to_path_buf();
        drop(first);

        let saved = std::fs::read(&path).expect("read");
        let mut resumed = recorder(dir.path());
        let lock = session_lock::acquire(&path).expect("free");
        resumed.adopt(path.clone(), read_back(&path), 1, 1, true, lock);
        resumed.set_shells(&listed(&["b", "a"]));
        resumed.sync(&history, 1);
        assert_eq!(std::fs::read(&path).expect("read"), saved);
        resumed.set_shells(&listed(&["c", "b", "a"]));
        resumed.sync(&history, 1);
        assert_eq!(shell_ids(&path), ["a", "b", "c"]);
    }

    // --- the tasks MCP servers go on with (docs/extensions/mcp-tasks.md) ---

    fn ticket(id: &str) -> McpTaskTicket {
        McpTaskTicket {
            id: id.into(),
            server: "docs".into(),
            tool: "render".into(),
            task: format!("t-{id}"),
            connection: "sha256:ab".into(),
            created_at: None,
            started_at: 1_700_000_000,
        }
    }

    /// The tasks the file at `path` has no end of, in the order they began.
    fn task_ids(path: &Path) -> Vec<String> {
        let tasks = read_back(path).tasks;
        tasks.into_iter().map(|task| task.id).collect()
    }

    /// A task is written by the next sync, once, and is over with the shell
    /// it is listed as. Alone it creates no file.
    #[test]
    fn a_task_is_on_file_while_it_runs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.open_task(ticket("a"));
        recorder.sync(&[], 0);
        assert!(recorder.active_path().is_none(), "deferred create");

        let history = [message("render it"), message("and then?")];
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        assert_eq!(read_back(&path).tasks, [ticket("a")]);
        let written = std::fs::read(&path).expect("read");
        recorder.open_task(ticket("a"));
        recorder.sync(&history, 0);
        assert_eq!(
            std::fs::read(&path).expect("read"),
            written,
            "taken up again"
        );

        recorder.open_task(ticket("b"));
        recorder.sync(&history, 0);
        assert_eq!(task_ids(&path), ["a", "b"]);
        let grown = std::fs::read(&path).expect("read");
        assert!(grown.starts_with(&written), "appended to the same file");

        recorder.set_shells(&listed(&["a"]));
        recorder.sync(&history, 0);
        assert_eq!(task_ids(&path), ["b"]);
        // One that begins and ends between two writes leaves only its end,
        // and the next is written as ever.
        recorder.open_task(ticket("c"));
        recorder.open_task(ticket("d"));
        recorder.set_shells(&listed(&["c", "a"]));
        recorder.sync(&history, 0);
        assert_eq!(task_ids(&path), ["b", "d"]);
        assert_eq!(shell_ids(&path), ["a", "c"]);
    }

    /// A rewind changes nothing of what a server does, and neither does the
    /// rewrite that follows it.
    #[test]
    fn a_rewrite_keeps_the_tasks_that_run() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let history = [message("one"), message("two")];
        recorder.open_task(ticket("a"));
        recorder.open_task(ticket("b"));
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("created").to_path_buf();
        recorder.set_shells(&listed(&["a"]));
        recorder.sync(&history[..1], 1);
        assert_eq!(read_back(&path).tasks, [ticket("b")]);
        recorder.open_task(ticket("c"));
        recorder.sync(&history[..1], 1);
        assert_eq!(task_ids(&path), ["b", "c"]);
        let lines = std::fs::read_to_string(&path).expect("read");
        assert_eq!(
            lines.matches("\"mcp_task\"").count(),
            2,
            "each once: {lines}"
        );
    }

    /// The conversation on screen goes on in a fork, and its tasks with it;
    /// the original hears of them when it is taken up. A `/clear` stops them.
    #[test]
    fn a_fork_carries_the_tasks_and_a_clear_does_not() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let history = [message("one")];
        recorder.open_task(ticket("a"));
        recorder.sync(&history, 0);
        let original = recorder.active_path().expect("created").to_path_buf();
        recorder.fork(&history, 0, |_| None);
        let fork = recorder.active_path().expect("the fork's").to_path_buf();
        assert_ne!(fork, original);
        assert_eq!(task_ids(&fork), ["a"]);
        assert_eq!(task_ids(&original), ["a"]);

        recorder.start_new();
        recorder.sync(&[message("fresh")], 1);
        let fresh = recorder.active_path().expect("a new file");
        assert!(task_ids(fresh).is_empty());
    }

    /// A resumed file's tasks are on disk already, and end as any do.
    #[test]
    fn an_adopted_task_is_not_written_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let history = [message("one"), message("two")];
        let mut first = recorder(dir.path());
        first.open_task(ticket("a"));
        first.sync(&history, 0);
        let path = first.active_path().expect("created").to_path_buf();
        drop(first);

        let saved = std::fs::read(&path).expect("read");
        let mut resumed = recorder(dir.path());
        let lock = session_lock::acquire(&path).expect("free");
        resumed.adopt(path.clone(), read_back(&path), 2, 1, true, lock);
        resumed.open_task(ticket("a"));
        resumed.sync(&history, 1);
        assert_eq!(std::fs::read(&path).expect("read"), saved);
        resumed.sync(&history[..1], 2);
        assert_eq!(task_ids(&path), ["a"], "a rewrite keeps it");
        resumed.set_shells(&listed(&["a"]));
        resumed.sync(&history[..1], 2);
        assert!(task_ids(&path).is_empty());
    }

    /// A recap nobody asked for lands in a conversation its user has left
    /// (`docs/slash-commands/recap.md`), and by then they may have worked in
    /// another. That one must stay the newest: `--continue` and `/resume` go
    /// by a file's time (`docs/sessions/resume.md`).
    #[test]
    fn a_recap_nobody_asked_for_leaves_its_conversation_as_old_as_it_was() {
        let dir = tempfile::tempdir().expect("tempdir");
        let modified = |path: &Path| {
            std::fs::metadata(path)
                .and_then(|meta| meta.modified())
                .expect("a time")
        };
        let recap = || {
            HistoryItem::Recap(alter_zero::recap::Recap {
                summary: "The parser is done.".into(),
                next_action: None,
                timestamp: String::new(),
                secs: 0,
            })
        };
        let mut recorder = recorder(dir.path());
        let mut history = vec![message("port the parser")];
        recorder.sync(&history, 0);
        let path = recorder.active_path().expect("a file").to_path_buf();
        let left = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|file| file.set_modified(left))
            .expect("the time its user left it");

        history.push(recap());
        recorder.sync_unasked(&history, 0);
        assert_eq!(read_back(&path).items.last(), Some(&recap()), "it is kept");
        assert_eq!(modified(&path), left);

        // Whatever the user does next is a use like any other.
        history.push(message("go on"));
        recorder.sync(&history, 0);
        assert!(modified(&path) > left);

        // With nothing recorded there is no file to keep the time of.
        let mut empty = self::recorder(dir.path());
        empty.sync_unasked(&[], 0);
        assert_eq!(empty.active_path(), None);
    }

    /// Read the rollout at `path` back as a resume would.
    fn read_back(path: &Path) -> session::Rollout {
        let file = std::fs::File::open(path).expect("open");
        session::parse_rollout(std::io::BufReader::new(file))
            .expect("read")
            .expect("a rollout")
    }

    fn picture_message(text: &str, picture: &str) -> HistoryItem {
        HistoryItem::Message(Message {
            role: Role::User,
            text: text.into(),
            timestamp: String::new(),
            images: vec![PathBuf::from(picture)],
            queued: false,
        })
    }

    /// `/fork` (`docs/sessions/fork.md`): the original is left whole, as it
    /// stood at the fork, and let go, so `/resume` can bring it back; the
    /// conversation goes on in a file of its own under a new id, written at
    /// once so the hooks that announce it name it, with the checkpoint chain
    /// a backtrack in it restores against. The requests already paid for stay
    /// the original's.
    #[test]
    fn a_fork_leaves_the_original_whole_and_goes_on_in_a_file_of_its_own() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.sync(&[message("one")], 0);
        let original = recorder.active_path().expect("created").to_path_buf();
        let original_id = recorder.session_id().expect("its id").to_string();
        recorder.record_checkpoint(checkpoint::Checkpoint {
            after: 1,
            commit: "c1".into(),
        });
        recorder.record_usage(RequestUsage {
            after: 1,
            usage: alter_zero::stream::TokenUsage::default(),
            agent: None,
            compact: false,
        });
        let history = [message("one"), message("two")];
        recorder.fork(&history, 0, |_| None);

        assert!(!held(&original), "the original is let go");
        let left = read_back(&original);
        assert_eq!(left.items.len(), 2, "the original, whole at the fork");
        assert_eq!(left.usage.len(), 1, "its requests stay with it");
        assert_eq!(left.meta.forked_from, None, "the original is no copy");

        let fork = recorder.active_path().expect("written now").to_path_buf();
        assert_ne!(fork, original);
        assert!(held(&fork), "the fork is this process's");
        assert_ne!(recorder.session_id(), Some("id-1"), "an id of its own");
        let carried = read_back(&fork);
        assert_eq!(carried.items, left.items, "the conversation, carried on");
        assert_eq!(carried.checkpoints, left.checkpoints, "the chain, too");
        assert_eq!(recorder.checkpoints().len(), 1);
        assert!(carried.usage.is_empty(), "no request billed twice");
        assert_eq!(
            carried.meta.forked_from,
            Some(original_id),
            "the fork names the conversation it copies"
        );
        assert_eq!(rollouts(dir.path()).len(), 2);
    }

    /// `f`'s fork names the conversation it copies too
    /// (`docs/sessions/fork.md`), and the `/clear` after it starts a
    /// conversation that is no copy of anything.
    #[test]
    fn a_forks_file_names_the_conversation_it_copies() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        recorder.start_fork(Some("original-id".into()));
        recorder.sync(&[message("one")], 0);
        let fork = recorder
            .active_path()
            .expect("the fork's file")
            .to_path_buf();
        assert_eq!(
            read_back(&fork).meta.forked_from.as_deref(),
            Some("original-id")
        );
        recorder.start_new();
        recorder.sync(&[message("fresh")], 1);
        let fresh = recorder.active_path().expect("the new file").to_path_buf();
        assert_ne!(fresh, fork);
        assert_eq!(
            read_back(&fresh).meta.forked_from,
            None,
            "a /clear is no fork"
        );
    }

    /// Each conversation deletes the pictures its rewinds and edits let go
    /// of (`docs/input/image-paste.md`), so a fork's two must not share a
    /// file. The original's file is pointed at files of its own; the fork
    /// keeps the ones the history on screen names, which ride in the model's
    /// cached prompt. A picture that can't be given a file keeps its path.
    #[test]
    fn a_forks_original_names_pictures_of_its_own_and_the_fork_keeps_the_shown_ones() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = recorder(dir.path());
        let history = [
            picture_message("[Image #1]", "/paste/1.png"),
            picture_message("[Image #1]", "/paste/gone.png"),
            message("no picture"),
        ];
        recorder.sync(&history, 0);
        let original = recorder.active_path().expect("created").to_path_buf();
        recorder.fork(&history, 0, |path| {
            (path != Path::new("/paste/gone.png")).then(|| PathBuf::from("/paste/2.png"))
        });
        let images = |rollout: &session::Rollout| -> Vec<Vec<PathBuf>> {
            rollout
                .items
                .iter()
                .map(|item| match item {
                    HistoryItem::Message(message) => message.images.clone(),
                    _ => Vec::new(),
                })
                .collect()
        };
        assert_eq!(
            images(&read_back(&original)),
            [
                vec![PathBuf::from("/paste/2.png")],
                vec![PathBuf::from("/paste/gone.png")],
                Vec::new(),
            ],
        );
        let fork = recorder.active_path().expect("the fork").to_path_buf();
        assert_eq!(
            images(&read_back(&fork)),
            [
                vec![PathBuf::from("/paste/1.png")],
                vec![PathBuf::from("/paste/gone.png")],
                Vec::new(),
            ],
        );
    }

    /// A conversation resumed on a fallback keeps naming the model it was
    /// on (`keep_record`, `docs/sessions/session-model.md`); its fork is the
    /// same conversation, so it names that model too, not the fallback.
    #[test]
    fn a_fork_keeps_the_model_record_its_conversation_kept() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout-a.jsonl");
        std::fs::write(&path, "").expect("write");
        let chosen = ModelSelection {
            provider: "openrouter".into(),
            model: "chosen".into(),
            thinking: None,
            vision: None,
            context: None,
            speed: None,
        };
        let fallback = ModelSelection {
            model: "fallback".into(),
            ..chosen.clone()
        };
        let mut recorder = recorder(dir.path());
        recorder.set_model("fallback", Some(fallback));
        let lock = session_lock::acquire(&path).expect("free");
        let mut rollout = empty_rollout("a");
        rollout.model = Some(chosen.clone());
        recorder.adopt(path, rollout, 0, 0, false, lock);
        recorder.fork(&[message("one")], 0, |_| None);
        let fork = recorder.active_path().expect("the fork").to_path_buf();
        assert_eq!(read_back(&fork).model, Some(chosen));
    }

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
