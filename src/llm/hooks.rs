//! Running the user's lifecycle hooks — the boundary half (`docs/extensions/hooks.md`).
//!
//! The pure half ([`crate::hooks`]) decides *which* handlers an event selects,
//! *what* JSON they are fed, and *how* their answers combine. This module owns
//! the only part that touches the world: spawning each handler, writing the
//! payload to its stdin, waiting against a deadline while the turn's
//! [`CancelToken`] stays answerable, and capturing what came back.
//!
//! Two things here are load-bearing and easy to get wrong:
//!
//! 1. **A blocking hook must poll the cancel token.** These run on the
//!    backend's own OS thread, where blocking is normal — the permission gate
//!    parks there on a `Condvar` today — but only because every such park
//!    re-checks cancellation. A hook runner that waited without that would
//!    silently break Esc for as long as the hook took. The wait loop below
//!    polls on `POLL_INTERVAL`, the same 20 ms cadence `llm::exec` uses.
//! 2. **A hook child is detached from the terminal like every other.** It
//!    goes through [`crate::subprocess::spawn_shell_with`], so a hook that
//!    tries to read `/dev/tty` (a stray `sudo`) fails fast instead of printing
//!    over the live region and fighting the event loop for the keyboard.
//!
//! The [`HookSink`] trait at the bottom is the seam the agent loop sees. Every
//! method defaults to doing nothing, so [`NoHooks`] costs nothing, tests need
//! no fixture, and **adding an event is one defaulted method plus one call
//! site** rather than a wider `run_agent` signature.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::hooks::{
    CommandHook, HOOK_OUTPUT_MAX_BYTES, HookBlock, HookContext, HookEvent, HookOrigin, HookOutcome,
    HookPermission, HookReport, HookRun, HookSaid, HooksFile, NO_REASON, ParsedHook, RanHook,
    hook_label, merge, parse_run, truncate_output,
};
use crate::stream::CancelToken;
use crate::subprocess;

use super::tools::{ToolCallRequest, ToolOutcome};

/// How often the wait loop wakes to re-check the deadline and the turn's
/// cancel flag — `llm::exec`'s `BASH_POLL_INTERVAL`, for the same reason:
/// short enough that Esc reaps promptly, long enough not to spin.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The whole `SessionEnd` event's hard time budget: quitting (or `/clear`)
/// must never hang on a hook — Claude Code defaults this event to 1.5 s and
/// codex clamps it to 3 s, against the 600 s every other event gets.
const SESSION_END_BUDGET: Duration = Duration::from_secs(2);

/// How long a hook's output pipes may stay open once its process exited —
/// time for the readers to take the last bytes, not for a process the hook
/// left running holding them, which would hold the event (and the turn) for
/// as long as it lives ([`PipeCapture::finish`]).
const PIPE_DRAIN_GRACE: Duration = Duration::from_secs(1);

/// Keep a handler's own timeout and its drain grace within the same event
/// deadline, without rounding a sub-second remainder or adding an unbounded
/// configured timeout to an `Instant`.
fn wait_budget(now: Instant, limit: Duration, until: Option<Instant>) -> Duration {
    until.map_or(limit, |end| limit.min(end.saturating_duration_since(now)))
}

/// The project-root variable a hook script reads. The `CLAUDE_PROJECT_DIR`
/// alias is set beside it deliberately: the point of implementing Claude
/// Code's contract is that a script written for it works here unchanged, and
/// finding the project root is the first thing such a script does.
const PROJECT_DIR_VARS: &[&str] = &["ALTER_ZERO_PROJECT_DIR", "CLAUDE_PROJECT_DIR"];

/// What the agent loop does about a `PreToolUse` verdict.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreToolVerdict {
    /// Refuse the call, naming the hook that did. [`block_texts`] words it
    /// twice — for the cell, the event, the hook and its `hooks.json` named
    /// from the user's home; for the model, the same with the file's
    /// absolute path and what to do — the
    /// [`crate::permission::Approval::Reject`] split.
    pub blocked: Option<HookBlock>,
    /// Skip the permission gate for this call (`permissionDecision: "allow"`).
    pub pre_approved: bool,
    /// Put it to the user even if a standing rule would have allowed it
    /// (`permissionDecision: "ask"`).
    pub force_ask: bool,
    /// A rewritten `tool_input`, as JSON object text.
    pub updated_input: Option<String>,
    /// Appended to what the model reads back from the call.
    pub context: Option<String>,
    /// A dim `⎿` row for the user, and the record of why this happened.
    pub note: Option<String>,
}

/// What the agent loop does about a `PostToolUse` verdict. The call already
/// ran, so there is nothing to refuse — only things to say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PostToolVerdict {
    /// Appended to what the model reads back from the call.
    pub context: Option<String>,
    /// A dim `⎿` row for the user, and the record.
    pub note: Option<String>,
}

impl PostToolVerdict {
    /// Nothing to do downstream.
    #[must_use]
    pub fn is_quiet(&self) -> bool {
        self.context.is_none() && self.note.is_none()
    }
}

/// What a `UserPromptSubmit` hook said about the prompt (`docs/extensions/hooks.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptVerdict {
    /// Refuse the prompt: the turn never reaches the model, the submission
    /// rolls back, the reason is the red notice. (`continue: false` maps
    /// here too — codex's reading; the prompt is never recorded.)
    pub blocked: Option<String>,
    /// `additionalContext` entries, in handler order — injected **even on a
    /// block**, both references' rule.
    pub contexts: Vec<String>,
    /// The hooks' cell (`docs/extensions/hooks.md` *The hook-run cell*) — `None` when
    /// they said nothing it would show. A block is the red notice's, never a
    /// row here.
    pub report: Option<HookReport>,
}

/// What the `Stop` / `SubagentStop` hooks decided (`docs/extensions/hooks.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StopVerdict {
    /// Keep going, on this feedback — [`stop_feedback_texts`] words the
    /// next user message. `None` lets the turn end: nothing blocked, or a
    /// hook answered `continue: false`, which outranks a block.
    pub block: Option<HookBlock>,
    /// The hooks' cell — `None` when they said nothing it would show.
    pub report: Option<HookReport>,
}

/// What an event whose hooks hand the model context returned
/// (`SessionStart`, `SubagentStart`, `PreCompact`): the contexts, in handler
/// order, and the hooks' cell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookContexts {
    pub contexts: Vec<String>,
    /// `None` when the hooks said nothing the cell would show.
    pub report: Option<HookReport>,
}

/// What a `PermissionRequest` hook decided in the user's stead, if anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookPermissionVerdict {
    /// Run it; `note` records that a hook — not the user — said so.
    Allow { note: String },
    /// Refuse it, with the cell text and the model-facing text.
    Deny { display: String, result: String },
}

/// `StopFailure`'s `error` — Claude Code's error types, read off what the
/// backend reported (`docs/extensions/hooks.md`). Also the event's matcher, so a hook
/// can select `rate_limit` alone. A failure this app classifies no further
/// is `unknown`, the reference's own catch-all.
#[must_use]
pub fn stop_failure_kind(error: &super::LlmError) -> &'static str {
    use super::LlmError;
    match error {
        LlmError::Api { status, .. } => match status {
            429 => "rate_limit",
            529 => "overloaded",
            401 | 403 => "authentication_failed",
            402 => "billing_error",
            404 => "model_not_found",
            400..=499 => "invalid_request",
            _ => "server_error",
        },
        LlmError::Http(_) | LlmError::Unreachable { .. } => "server_error",
        LlmError::Decode(_) | LlmError::Cancelled => "unknown",
    }
}

/// The `Notification` title a permission prompt raises — Claude Code's.
const PERMISSION_PROMPT_TITLE: &str = "Permission needed";

/// The seam the agent loop and the approval gate consult.
///
/// Every method defaults to "nothing happened", which is why [`NoHooks`] is a
/// unit struct and why no existing test needed touching. A new event is a new
/// defaulted method plus its one call site — if a later change makes that
/// untrue, the change is wrong (`docs/extensions/hooks.md`).
pub trait HookSink: Send + Sync + std::fmt::Debug {
    /// Before a call is put to the permission gate.
    fn pre_tool_use(&self, _call: &ToolCallRequest, _cancel: &CancelToken) -> PreToolVerdict {
        PreToolVerdict::default()
    }

    /// After a call ran, with the outcome it produced.
    fn post_tool_use(
        &self,
        _call: &ToolCallRequest,
        _outcome: &ToolOutcome,
        _cancel: &CancelToken,
    ) -> PostToolVerdict {
        PostToolVerdict::default()
    }

    /// After a call ran and **failed** — `PostToolUse`'s twin, with the same
    /// answers (Claude Code's `PostToolUseFailure`; `PostToolUse` is fired
    /// for successes only).
    fn post_tool_use_failure(
        &self,
        _call: &ToolCallRequest,
        _outcome: &ToolOutcome,
        _cancel: &CancelToken,
    ) -> PostToolVerdict {
        PostToolVerdict::default()
    }

    /// Instead of asking the user. `None` falls through to whatever would
    /// have happened anyway — the classifier, then the prompt.
    fn permission_request(
        &self,
        _call: &ToolCallRequest,
        _cancel: &CancelToken,
    ) -> Option<HookPermissionVerdict> {
        None
    }

    /// A permission prompt for `call` is being raised: what to run once it
    /// is **on screen** — Claude Code's `Notification` with
    /// `notification_type` `permission_prompt`, the moment a human is
    /// actually being asked (which `PermissionRequest`, consulted before the
    /// classifier, cannot say). The gate runs the job when the loop opens
    /// the prompt ([`PermissionGate::on_shown`]), and never for one settled
    /// while it queued behind another. Observation only, and it must not
    /// hold the prompt up: the job runs on the loop's thread, so the command
    /// sink hands the hook to its notification lane and returns at once.
    ///
    /// [`PermissionGate::on_shown`]: crate::permission::PermissionGate::on_shown
    fn permission_prompt(
        &self,
        _call: &ToolCallRequest,
        _cancel: &CancelToken,
    ) -> Option<crate::permission::OnShown> {
        None
    }

    /// A subagent was launched; the returned contexts are extra context for
    /// **that** agent's own conversation, and the report the hooks' cell on
    /// its own transcript (`docs/extensions/hooks.md` *The hook-run cell*).
    ///
    /// Takes the agent's own [`CancelToken`], like every other blocking method
    /// here: an Esc while a subagent is starting must reap its hook rather
    /// than wait the handler's timeout out.
    fn subagent_start(
        &self,
        _agent_id: &str,
        _agent_type: &str,
        _cancel: &CancelToken,
    ) -> HookContexts {
        HookContexts::default()
    }

    /// The model finished answering — `Stop` for the lead sink,
    /// `SubagentStop` for a [`for_subagent`](Self::for_subagent)-tagged one
    /// (Claude Code chooses the event the same way, by the presence of an
    /// agent id). Fired by `run_agent` at the point the turn would complete
    /// — never on a cancel, an error, a compact turn or a `!` shell.
    ///
    /// A [`block`](StopVerdict::block) makes the agent keep going, its next
    /// user message the feedback as [`stop_feedback_texts`] words it; the
    /// [`report`](StopVerdict::report) is the hooks' cell, whether or not
    /// they blocked (`docs/extensions/hooks.md` *The hook-run cell*).
    /// `stop_hook_active` is true on the second and later firings within one
    /// turn — the loop guard's flag, which the hook itself checks to avoid
    /// looping forever (the engine never refuses a re-block; that is Claude
    /// Code's exact posture, and Esc stays the stop button).
    fn stop(
        &self,
        _stop_hook_active: bool,
        _last_message: &str,
        _cancel: &CancelToken,
    ) -> StopVerdict {
        StopVerdict::default()
    }

    /// The turn ended on an error instead of an answer — Claude Code's
    /// `StopFailure`: `error` the [`stop_failure_kind`] (also the matcher),
    /// `details` the text the conversation shows. Fired by `run_agent` just
    /// before it reports the error; the session's turn only — a subagent's
    /// failed round is not the session's turn ending. Its output decides
    /// nothing; the returned report is the cell for what the hooks still
    /// said — a `systemMessage`, a hook that broke — or `None`.
    fn stop_failure(
        &self,
        _error: &str,
        _details: &str,
        _cancel: &CancelToken,
    ) -> Option<HookReport> {
        None
    }

    /// The `SessionStart` context for the turn about to run, at its top on
    /// the backend thread. The boundary fires the event itself, in the
    /// background as it crosses `startup` / `resume` / `clear`
    /// ([`CommandHooks::fire_session_start`]) — never blocking the first
    /// paint, the checkpoint probe's lesson — so this waits for those hooks
    /// and takes what they returned, then runs any source still queued (one
    /// crossed while hooks were off or no real backend existed). Returns the
    /// hooks' `additionalContext` strings and their cell; the matcher gates
    /// on the source.
    fn session_start(&self, _cancel: &CancelToken) -> HookContexts {
        HookContexts::default()
    }

    /// The user submitted `prompt` — fired right after the SessionStart
    /// drain, before the first request. Never fired for a loop-initiated
    /// turn (a background completion's follow-up), a `/compact`
    /// summarization, a subagent's prompt, or a `!` command — none of those
    /// is a user prompt (Claude Code's bash-mode skips it too).
    fn user_prompt_submit(&self, _prompt: &str, _cancel: &CancelToken) -> PromptVerdict {
        PromptVerdict::default()
    }

    /// A view of this sink that reports its calls as coming from a subagent,
    /// so `agent_id` / `agent_type` reach every payload it builds. `None` —
    /// the default — means there is nothing to re-tag and the caller keeps
    /// the sink it has. Object-safe on purpose: the backend holds an
    /// `Arc<dyn HookSink>` and must be able to call this through it.
    fn for_subagent(&self, _agent_id: &str, _agent_type: &str) -> Option<Arc<dyn HookSink>> {
        None
    }

    /// The conversation is closing (`reason`: `clear` — a `/clear` starting
    /// a fresh one — `resume`, a `/resume` switching to another, or
    /// `prompt_input_exit`, a quit; Claude Code's values). Envelope-only,
    /// output ignored, and **bounded**: quitting must never hang on a hook,
    /// so the whole event runs under a hard budget (Claude Code caps it at
    /// 1.5 s, codex clamps to 3 s; ours is `SESSION_END_BUDGET`, 2 s). No
    /// cancel token — the session is past cancellation.
    fn session_end(&self, _reason: &str) {}

    /// The event name [`turn_start`] stamps on this sink's prompt-time
    /// context — `UserPromptSubmit` everywhere except the compact wrapper,
    /// whose "prompt" hook is really `PreCompact` (`docs/extensions/hooks.md`).
    fn prompt_hook_label(&self) -> &'static str {
        "UserPromptSubmit"
    }

    /// The user's home directory, which the cell of a call this sink's
    /// hooks refuse names the hook's `hooks.json` from
    /// (`~/.alter-zero/hooks.json`) — the spelling the startup review and
    /// the `/hooks` menu give the same file — while the model keeps the
    /// absolute path ([`block_texts`], `docs/extensions/hooks.md` *What the user
    /// sees*). `None`, the default — a sink nobody told — names the file as
    /// recorded.
    fn home(&self) -> Option<&Path> {
        None
    }
}

/// The no-op sink: what a session with hooks disabled (or an embedder that
/// built the backend directly) uses. Costs one vtable dispatch per call site
/// and nothing else.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoHooks;

impl HookSink for NoHooks {}

/// The compact turn's sink (`docs/extensions/hooks.md`): the summarization spawn maps
/// the turn lifecycle onto the compact events — its "prompt" hook is
/// `PreCompact` (whose context strings become extra summarization
/// instructions) and its completion is `PostCompact`. Everything else stays
/// quiet: the compact backend is tools-free, drains no session sources, and
/// never fires `Stop` (the wrapper's `stop` **is** PostCompact and never
/// blocks — a summarization must not be continued by a hook).
#[derive(Debug)]
pub struct CompactHooks {
    inner: CommandHooks,
    /// `manual` or `auto` — the payload's `trigger`, and its matcher.
    trigger: &'static str,
}

impl CompactHooks {
    #[must_use]
    pub fn new(inner: CommandHooks, auto: bool) -> Self {
        Self {
            inner,
            trigger: if auto { "auto" } else { "manual" },
        }
    }
}

impl HookSink for CompactHooks {
    fn user_prompt_submit(&self, _prompt: &str, cancel: &CancelToken) -> PromptVerdict {
        let HookContexts { contexts, report } = self.inner.pre_compact(self.trigger, "", cancel);
        PromptVerdict {
            blocked: None,
            contexts,
            report,
        }
    }

    fn stop(
        &self,
        _stop_hook_active: bool,
        last_message: &str,
        cancel: &CancelToken,
    ) -> StopVerdict {
        StopVerdict {
            block: None,
            report: self.inner.post_compact(self.trigger, last_message, cancel),
        }
    }

    fn prompt_hook_label(&self) -> &'static str {
        "PreCompact"
    }
}

/// The conversation the recorder is writing, as the payloads report it
/// (`docs/extensions/hooks.md`): its **id** — the rollout file's, the handle `--resume`
/// takes, held before the file exists so a fresh conversation has one from
/// its first event — and its **file** once anything was recorded (deferred
/// create). Both move together: a `/clear` starts a new id with no file, a
/// `/resume` adopts the resumed file's pair.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Conversation {
    /// `None` until the recorder publishes — the payload then keeps the
    /// context's stored id.
    pub id: Option<String>,
    /// `None` while the conversation has no file yet.
    pub transcript_path: Option<String>,
}

/// The [`Conversation`] the recorder publishes for hook payloads. Shared
/// because the sink outlives — and predates — the file, and is rebuilt on
/// every `/model` switch while the conversation goes on.
pub type ConversationCell = Arc<std::sync::RwLock<Conversation>>;

/// The pending `SessionStart` sources (`startup` / `resume` / `clear`),
/// queued by the boundary — fired in the background the moment the boundary
/// can ([`CommandHooks::fire_session_start`]), and drained at the next
/// turn's top for whatever it could not (a session with hooks off or no real
/// backend yet). Nothing ever blocks the first paint.
pub type SessionSources = Arc<std::sync::Mutex<Vec<String>>>;

/// The `SessionStart` hooks the boundary fired in the background as the
/// session opened, and the context they return (`docs/extensions/hooks.md`) — Claude
/// Code's timing: the user can type at once, and the first turn waits for
/// them so their context still lands. At most one run is held: a later
/// firing (a `/clear`, a `/resume`) replaces one no turn read, whose
/// context belonged to the conversation that ended.
#[derive(Debug, Clone, Default)]
pub struct SessionStartRun {
    slot: Arc<std::sync::Mutex<Option<StartRun>>>,
}

/// One background firing: its own token (a discard kills its hooks) and the
/// thread that returns their context and their cell.
#[derive(Debug)]
struct StartRun {
    cancel: CancelToken,
    handle: std::thread::JoinHandle<HookContexts>,
}

impl SessionStartRun {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<StartRun>> {
        self.slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Hold `run`, killing the hooks of any run no turn read.
    fn hold(&self, run: StartRun) {
        if let Some(stale) = self.lock().replace(run) {
            stale.cancel.cancel();
        }
    }

    /// Wait for the held run — while `cancel` is not — and take its context
    /// and its cell. A cancelled wait leaves the run held: the next turn is
    /// still the first response, and it waits too.
    fn take(&self, cancel: &CancelToken) -> HookContexts {
        loop {
            {
                let mut slot = self.lock();
                match slot.as_ref() {
                    None => return HookContexts::default(),
                    Some(run) if run.handle.is_finished() => {
                        let run = slot.take().expect("held, just checked");
                        drop(slot);
                        return run.handle.join().unwrap_or_default();
                    }
                    Some(_) => {}
                }
            }
            if cancel.is_cancelled() {
                return HookContexts::default();
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    /// Drop the held run, killing its hooks: nothing they return applies to
    /// the session any more (a `/clear`, a switch, a quit).
    fn discard(&self) {
        if let Some(run) = self.lock().take() {
            run.cancel.cancel();
        }
    }
}

/// The session's `Notification` hooks, run **one at a time, in the order
/// their prompts were shown**, and ahead of any hook event fired after them
/// (`docs/extensions/hooks.md`). A notifier must never hold its prompt up, so it cannot
/// run on the thread that asked; run anywhere else without an order, a slow
/// one landed after the `PostToolUse` of the call it announced — or after the
/// next prompt's — and a hook keeping a status would end on the wrong one.
/// One worker thread drains the queue while it has jobs; a dispatch that has
/// handlers to run first waits for every notification handed over before it.
#[derive(Debug, Clone, Default)]
pub struct NotificationLane {
    shared: Arc<(std::sync::Mutex<LaneState>, std::sync::Condvar)>,
}

/// What the lane holds: its queue, and the two counts a waiting dispatch
/// compares — `finished` catching up with the `enqueued` it saw.
#[derive(Default)]
struct LaneState {
    queue: std::collections::VecDeque<LaneJob>,
    enqueued: u64,
    finished: u64,
    /// A worker thread is draining the queue.
    draining: bool,
}

impl std::fmt::Debug for LaneState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaneState")
            .field("queued", &self.queue.len())
            .field("enqueued", &self.enqueued)
            .field("finished", &self.finished)
            .finish()
    }
}

/// One notification: its turn's token — a job whose turn ended while it
/// queued runs nothing — and the dispatch.
struct LaneJob {
    cancel: CancelToken,
    run: Box<dyn FnOnce(&CancelToken) + Send>,
}

impl NotificationLane {
    fn lock(&self) -> std::sync::MutexGuard<'_, LaneState> {
        self.shared
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Queue `run` behind the notifications already handed over, starting a
    /// worker if none is draining. Never blocks: the loop's thread calls it.
    fn push(&self, cancel: CancelToken, run: Box<dyn FnOnce(&CancelToken) + Send>) {
        let start = {
            let mut state = self.lock();
            state.queue.push_back(LaneJob { cancel, run });
            state.enqueued += 1;
            !std::mem::replace(&mut state.draining, true)
        };
        if start {
            let lane = self.clone();
            std::thread::spawn(move || lane.drain());
        }
    }

    /// The worker: run the queue in order until it is empty.
    fn drain(&self) {
        loop {
            let job = {
                let mut state = self.lock();
                let Some(job) = state.queue.pop_front() else {
                    state.draining = false;
                    return;
                };
                job
            };
            if !job.cancel.is_cancelled() {
                let LaneJob { cancel, run } = job;
                // A dispatch that panicked must not strand every later one.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&cancel)));
            }
            self.lock().finished += 1;
            self.shared.1.notify_all();
        }
    }

    /// Wait for every notification handed to the lane before this call —
    /// giving up on `cancel`, or at `until`.
    fn wait_for_earlier(&self, cancel: &CancelToken, until: Option<Instant>) {
        let mut state = self.lock();
        let target = state.enqueued;
        while state.finished < target && !cancel.is_cancelled() {
            let mut step = POLL_INTERVAL;
            if let Some(until) = until {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return;
                }
                step = step.min(left);
            }
            state = self
                .shared
                .1
                .wait_timeout(state, step)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}

/// The live handles a [`CommandHooks`] resolves per dispatch — shared with
/// the boundary so the payloads report the session as it **is**, not as it
/// was when the sink was built (a `/model` switch rebuilds sinks; these
/// survive the rebuild).
#[derive(Debug, Clone, Default)]
pub struct HookHandles {
    /// The permission gate, read per payload so a Shift+Tab cycle reaches the
    /// very next call. `None` (gate off, an embedder) keeps the context's
    /// own value.
    pub gate: Option<crate::permission::PermissionGate>,
    /// The conversation's id and rollout path, as the recorder publishes them.
    pub conversation: ConversationCell,
    /// The queued `SessionStart` sources.
    pub sources: SessionSources,
    /// The `SessionStart` hooks fired in the background, waiting for the
    /// next turn to take their context.
    pub started: SessionStartRun,
    /// The session's `Notification` hooks, in the order their prompts showed.
    pub notifications: NotificationLane,
    /// The current trusted file, shared only once a session has hooks. A
    /// running turn never takes on newly trusted commands, but must drop
    /// revoked ones. Embedders with fixed files can leave this unset.
    pub trusted: Option<Arc<std::sync::RwLock<Arc<HooksFile>>>>,
    /// Set by the boundary just before it dispatches a **loop-initiated**
    /// turn (a background completion's follow-up): the next
    /// `user_prompt_submit` is skipped — that prompt is synthesized, not the
    /// user's. Cleared by the skip.
    pub synthetic_turn: Arc<std::sync::atomic::AtomicBool>,
}

impl HookHandles {
    /// Publish the trusted set before handing the first sink its handles,
    /// then again on each trust or plugin change, including the last removal.
    pub fn publish_hooks(&mut self, file: &Arc<HooksFile>) {
        if let Some(trusted) = &self.trusted {
            *trusted
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::clone(file);
        } else if !file.is_empty() {
            self.trusted = Some(Arc::new(std::sync::RwLock::new(Arc::clone(file))));
        }
    }

    /// Forget the background `SessionStart` no turn has read — the
    /// conversation it was for is ending (`/clear`, `/resume`, a quit) —
    /// killing its hooks if they still run. Claude Code's rule: what they
    /// return no longer applies to the session.
    pub fn discard_session_start(&self) {
        self.started.discard();
    }
}

/// The real sink: a loaded `hooks.json` plus everything a payload needs.
#[derive(Debug, Clone)]
pub struct CommandHooks {
    file: Arc<HooksFile>,
    context: HookContext,
    /// The detach-helper path threaded from `main` — see [`subprocess`].
    detach_helper: Option<PathBuf>,
    /// Where handlers run.
    cwd: PathBuf,
    /// What `*_PROJECT_DIR` is set to: the project root, which is the `cwd`
    /// unless [`with_project_dir`](Self::with_project_dir) says otherwise.
    project_dir: PathBuf,
    /// The live handles — gate, conversation, pending session sources —
    /// resolved at **dispatch** time, so a payload reports the session as it
    /// is when the hook fires.
    handles: HookHandles,
    /// The user's home, which a refused call's cell names the hook's file
    /// from ([`HookSink::home`]); `None` until the boundary says
    /// ([`with_home`](Self::with_home)).
    home: Option<PathBuf>,
}

impl CommandHooks {
    /// Build a sink over `file`. Returns `None` when there is nothing that
    /// could ever run, so the caller keeps [`NoHooks`] and pays nothing.
    #[must_use]
    pub fn new(
        file: Arc<HooksFile>,
        context: HookContext,
        detach_helper: Option<PathBuf>,
        cwd: PathBuf,
        handles: HookHandles,
    ) -> Option<Self> {
        if file.is_empty() {
            return None;
        }
        Some(Self {
            file,
            context,
            detach_helper,
            project_dir: cwd.clone(),
            cwd,
            handles,
            home: None,
        })
    }

    /// Name a refused call's `hooks.json` from `home` on its cell — the
    /// boundary passes the user's home, as it does to the app's own path
    /// display, so the cell names the file the way the startup review did
    /// when its hook was trusted (`docs/extensions/hooks.md` *What the user sees*).
    #[must_use]
    pub fn with_home(mut self, home: Option<PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// Export `dir` as `$ALTER_ZERO_PROJECT_DIR` (and `$CLAUDE_PROJECT_DIR`)
    /// while handlers keep running in the `cwd` — the boundary passes the
    /// project root ([`crate::trust::hooks_project_dir`]), so a command
    /// written as `${ALTER_ZERO_PROJECT_DIR}/.alter-zero/hooks/…` finds the
    /// project's scripts from any subdirectory.
    #[must_use]
    pub fn with_project_dir(mut self, dir: PathBuf) -> Self {
        self.project_dir = dir;
        self
    }

    /// The context as of **now**: the stored session facts with the
    /// permission mode, the conversation's id and its transcript path
    /// resolved from their live handles. Every payload builds from this,
    /// never from the frozen snapshot.
    fn live_context(&self) -> HookContext {
        let mut context = self.context.clone();
        if let Some(gate) = &self.handles.gate {
            context.permission_mode = Some(gate.mode().label().to_string());
        }
        if let Ok(conversation) = self.handles.conversation.read() {
            if let Some(id) = &conversation.id {
                context.session_id.clone_from(id);
            }
            if let Some(path) = &conversation.transcript_path {
                context.transcript_path = Some(path.clone());
            }
        }
        context
    }

    /// Snapshot before matching, building the payload or waiting on the
    /// notification lane. Only the final spawn needs a live read guard.
    fn trusted_file(&self) -> Arc<HooksFile> {
        match &self.handles.trusted {
            Some(file) => Arc::clone(
                &file
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            ),
            None => Arc::clone(&self.file),
        }
    }

    /// The original selection has one slot per command. After a trust
    /// change, fill that same slot from the turn's still-trusted definitions:
    /// a duplicate may supply a different source, environment or timeout.
    fn spawn_selected(
        &self,
        selected: &Arc<HooksFile>,
        event: HookEvent,
        query: Option<&str>,
        mut handler: CommandHook,
        until: Option<Instant>,
    ) -> Option<(CommandHook, std::io::Result<subprocess::ShellChild>)> {
        let mut selected = Arc::clone(selected);
        loop {
            let guard = self.handles.trusted.as_ref().map(|file| {
                file.read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
            });
            if let Some(now) = guard.as_deref()
                && !Arc::ptr_eq(&selected, now)
            {
                selected = Arc::clone(now);
                drop(guard);
                handler = self
                    .file
                    .select_within(event, query, &selected)
                    .handlers
                    .into_iter()
                    .find(|h| h.command == handler.command)?;
                continue;
            }
            if until.is_some_and(|end| Instant::now() >= end) {
                return None;
            }
            // Publication and launch are ordered, but publishing never waits
            // on the child's pipes, timeout or exit.
            let spawned = self.spawn_handler(&handler);
            drop(guard);
            return Some((handler, spawned));
        }
    }

    /// Run every handler `event` selects for `query`, in order, and merge
    /// their answers. Handlers run **sequentially**: they can block each
    /// other's tool call anyway, and a bounded pool is a phase-two concern.
    fn dispatch(
        &self,
        event: HookEvent,
        query: Option<&str>,
        payload: impl FnOnce() -> String,
        cancel: &CancelToken,
    ) -> HookOutcome {
        self.dispatch_runs(event, query, payload, cancel).outcome()
    }

    /// [`dispatch`](Self::dispatch), keeping what each handler that ran
    /// answered — what the hooks' cell is built from ([`hook_report`]) for
    /// the events that have one.
    ///
    /// `payload` is built once the handlers are chosen, and only when there
    /// are some: a tool event's carries the call's arguments and output, and
    /// a session whose hooks are all for other events used to build one for
    /// every call. Built before the wait for earlier notifications, so it
    /// still reports the session as it was when the event fired.
    fn dispatch_runs(
        &self,
        event: HookEvent,
        query: Option<&str>,
        payload: impl FnOnce() -> String,
        cancel: &CancelToken,
    ) -> Dispatch {
        // SessionEnd shares one deadline across selection, the notification
        // wait, every child and all pipe cleanup.
        let until = (event == HookEvent::SessionEnd).then(|| Instant::now() + SESSION_END_BUDGET);
        let trusted = self.trusted_file();
        let selection = self.file.select_within(event, query, &trusted);
        let mut runs = Vec::new();
        if !selection.handlers.is_empty() {
            let payload = Arc::new(payload());
            // A notification already shown runs first, so the event's hooks
            // see the session in the order things happened (`docs/extensions/hooks.md`)
            // — unless this is that lane's own dispatch.
            if event != HookEvent::Notification {
                self.handles.notifications.wait_for_earlier(cancel, until);
            }
            for handler in selection.handlers {
                if cancel.is_cancelled() || until.is_some_and(|end| Instant::now() >= end) {
                    break;
                }
                let Some((handler, spawned)) =
                    self.spawn_selected(&trusted, event, query, handler, until)
                else {
                    continue;
                };
                let run = self.finish_handler(handler, spawned, &payload, cancel, until);
                if event != HookEvent::SessionEnd {
                    let parsed = parse_run(&run, event);
                    runs.push((run, parsed));
                }
            }
        }
        Dispatch {
            event,
            runs,
            warnings: selection.warnings,
        }
    }

    /// The cell for what a dispatch's hooks said ([`hook_report`]), their
    /// files named from this sink's home the way a refusal's cell names
    /// them.
    fn report(&self, dispatch: &Dispatch) -> Option<HookReport> {
        hook_report(
            dispatch.event,
            &dispatch.runs,
            &dispatch.warnings,
            self.home.as_deref(),
        )
    }

    /// Spawn a selected handler without reinterpreting its review text.
    fn spawn_handler(&self, handler: &CommandHook) -> std::io::Result<subprocess::ShellChild> {
        #[cfg(unix)]
        type Command = std::process::Command;
        #[cfg(windows)]
        type Command = windows_spawn::Command;
        let configure = |cmd: &mut Command| {
            #[cfg(all(test, unix))]
            tests::probe_publication(&self.handles, true);
            cmd.stdin(subprocess::ShellStdio::piped())
                .current_dir(&self.cwd);
            for var in PROJECT_DIR_VARS {
                cmd.env(var, &self.project_dir);
            }
            for (name, value) in &handler.env {
                cmd.env(name, value);
            }
        };
        #[cfg(unix)]
        return subprocess::spawn_shell_with(
            self.detach_helper.as_deref(),
            &handler.command,
            configure,
        );
        #[cfg(windows)]
        match &handler.launch {
            crate::hooks::WindowsHookLaunch::PowerShell(script) => {
                subprocess::spawn_shell_with(self.detach_helper.as_deref(), script, configure)
            }
            crate::hooks::WindowsHookLaunch::Exec { program, args } => {
                use std::ffi::OsStr;
                let expand = |word: &str| {
                    crate::hooks::expand_exec_word(word, |name| {
                        handler
                            .env
                            .iter()
                            .rev()
                            .find_map(|(var, value)| {
                                var.eq_ignore_ascii_case(name).then(|| OsStr::new(value))
                            })
                            .or_else(|| {
                                PROJECT_DIR_VARS
                                    .contains(&name)
                                    .then(|| self.project_dir.as_os_str())
                            })
                    })
                };
                let program = PathBuf::from(expand(program));
                let program =
                    if program.file_name() == Some(program.as_os_str()) || program.is_absolute() {
                        program
                    } else {
                        // The initial program resolves in the parent process,
                        // so resolve an explicit relative path in the hook cwd.
                        std::path::absolute(&self.cwd)?.join(program)
                    };
                let args: Vec<_> = args.iter().map(|arg| expand(arg)).collect();
                subprocess::spawn_program_with(program, &args, configure)
            }
            crate::hooks::WindowsHookLaunch::Unsupported { reason, .. } => Err(
                std::io::Error::new(std::io::ErrorKind::Unsupported, reason.clone()),
            ),
        }
    }

    /// Feed the spawned handler `payload` on stdin and wait for it.
    fn finish_handler(
        &self,
        handler: CommandHook,
        spawned: std::io::Result<subprocess::ShellChild>,
        payload: &Arc<String>,
        cancel: &CancelToken,
        until: Option<Instant>,
    ) -> HookRun {
        let mut run = HookRun {
            command: handler.command,
            file: handler.source,
            ..HookRun::default()
        };
        let mut child = match spawned {
            Ok(child) => child,
            Err(err) => {
                run.error = Some(format!("failed to spawn: {err}"));
                return run;
            }
        };

        #[cfg(all(test, unix))]
        tests::probe_publication(&self.handles, false);
        // Write the payload on its own thread and close the pipe, so a handler
        // blocked on EOF (`cat`, `jq`, `read`) proceeds. A `BrokenPipe` means
        // the handler exited without reading its input, which is legitimate —
        // a guard that only cares *that* it was called never reads stdin.
        //
        // A thread, not an inline `write_all`: a payload past the pipe buffer
        // (a `PostToolUse` carrying a 64 KiB tool output) fed to a handler
        // that never reads stdin would park an inline write until the child
        // exited — before the deadline loop below, so neither Esc nor the
        // timeout could reap it. The wait loop owns cancellation; the writer
        // just finishes (or breaks) when the child is gone. It shares the
        // payload rather than copying it: every handler gets the same one.
        let stdin_writer = child.stdin.take().map(|mut stdin| {
            let payload = Arc::clone(payload);
            std::thread::spawn(move || {
                let wrote = stdin
                    .write_all(payload.as_bytes())
                    .and_then(|()| stdin.flush());
                match wrote {
                    Ok(()) => None,
                    Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => None,
                    Err(err) => Some(format!("failed to write payload: {err}")),
                }
            })
        });

        // Drain both pipes on their own threads: a handler that prints more
        // than a pipe buffer would otherwise deadlock against our wait.
        let out_reader = PipeCapture::spawn(child.stdout.take());
        let err_reader = PipeCapture::spawn(child.stderr.take());

        let started = Instant::now();
        let budget = wait_budget(started, Duration::from_secs(handler.timeout_secs), until);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {}
                Err(err) => {
                    // Reap before bailing: a child left running would keep
                    // its pipes open past the drain below — codex kills on a
                    // wait error for the same reason.
                    subprocess::kill_process_group(&mut child);
                    run.error = Some(format!("failed to wait: {err}"));
                    break None;
                }
            }
            // Esc, `/clear`, a quit: reap the whole tree and stop. The turn is
            // being torn down, so the verdict is moot — but a hook left
            // running would keep a reader thread alive holding the pipe.
            if cancel.is_cancelled() {
                subprocess::kill_process_group(&mut child);
                run.error = Some("interrupted".to_string());
                break None;
            }
            let left = budget.saturating_sub(started.elapsed());
            if left.is_zero() {
                subprocess::kill_process_group(&mut child);
                run.error = Some(format!("timed out after {}s", handler.timeout_secs));
                break None;
            }
            std::thread::sleep(left.min(POLL_INTERVAL));
        };

        // The job owns any Windows descendants left behind by the hook.
        // Stop them now, before draining their inherited pipe handles.
        #[cfg(windows)]
        if status.is_some() {
            subprocess::kill_process_group(&mut child);
        }

        // The hook is over when its own process is. The pipes normally close
        // with it — or with the group kill above — but a process it left
        // running holds them as long as it lives (`server &` without a
        // redirect, or one that left the group): what it had printed is what
        // was read within a short grace, and the readers are left to drain
        // the rest into nothing. Waiting for their end instead held the
        // event, and the turn behind it, for that process's whole life — and
        // past Esc, since the cancel poll above had already ended.
        let now = Instant::now();
        let drained_by = now + wait_budget(now, PIPE_DRAIN_GRACE, until);
        run.stdout = out_reader.finish(drained_by, cancel);
        run.stderr = err_reader.finish(drained_by, cancel);
        // The writer ends when the child's stdin closes — the same holders
        // can keep a big payload's write parked, so it gets the same grace.
        let write_error = stdin_writer.and_then(|writer| {
            while !writer.is_finished() && !cancel.is_cancelled() {
                let left = drained_by.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                std::thread::sleep(left.min(Duration::from_millis(5)));
            }
            if writer.is_finished() {
                writer.join().unwrap_or_default()
            } else {
                None
            }
        });
        if run.error.is_none() {
            run.error = write_error;
        }
        if run.error.is_none() {
            run.exit_code = status.and_then(|s| s.code());
            if run.exit_code.is_none() {
                run.error = Some("killed by a signal".to_string());
            }
        }
        run.elapsed = started.elapsed();
        run
    }

    /// Drain the queued `SessionStart` sources into their payloads, built
    /// against the conversation as it is **now** — the event names the
    /// conversation that just began.
    fn queued_session_starts(&self) -> Vec<(String, String)> {
        let sources: Vec<String> = match self.handles.sources.lock() {
            Ok(mut queue) => queue.drain(..).collect(),
            Err(_) => Vec::new(),
        };
        let context = self.live_context();
        sources
            .into_iter()
            .map(|source| {
                let payload = crate::hooks::session_start_payload(&context, &source);
                (source, payload)
            })
            .collect()
    }

    /// Fire the queued `SessionStart` sources **now**, in the background —
    /// Claude Code's timing (*the hooks run in the background, so you can
    /// type right away; Claude's first response still waits for them*). The
    /// context they return waits in [`HookHandles::started`] for the next
    /// turn, whose [`session_start`](HookSink::session_start) waits for this
    /// run first. Never blocks the caller.
    pub fn fire_session_start(&self) {
        let jobs = self.queued_session_starts();
        if jobs.is_empty() {
            return;
        }
        let hooks = self.clone();
        let cancel = CancelToken::new();
        let run_cancel = cancel.clone();
        let handle = std::thread::spawn(move || {
            let mut started = HookContexts::default();
            for (source, payload) in jobs {
                if run_cancel.is_cancelled() {
                    break;
                }
                started = hooks.session_start_source(started, &source, payload, &run_cancel);
            }
            started
        });
        self.handles.started.hold(StartRun { cancel, handle });
    }

    /// One `SessionStart` source dispatched, its context and its cell folded
    /// into `started` — what the background firing and the turn-top drain
    /// both build.
    fn session_start_source(
        &self,
        mut started: HookContexts,
        source: &str,
        payload: String,
        cancel: &CancelToken,
    ) -> HookContexts {
        let dispatch =
            self.dispatch_runs(HookEvent::SessionStart, Some(source), || payload, cancel);
        started.report = HookReport::joined(started.report, self.report(&dispatch));
        started
            .contexts
            .extend(dispatch.outcome().additional_context);
        started
    }

    /// `Notification(permission_prompt)`, dispatched: the payload is built
    /// now, as the prompt shows, so it reports the session as it is then.
    fn notify_permission_prompt(&self, tool: &str, cancel: &CancelToken) {
        let payload = || {
            let message = format!("{} needs your permission to use {tool}", crate::APP_NAME);
            crate::hooks::notification_payload(
                &self.live_context(),
                "permission_prompt",
                PERMISSION_PROMPT_TITLE,
                &message,
            )
        };
        let _ = self.dispatch(
            HookEvent::Notification,
            Some("permission_prompt"),
            payload,
            cancel,
        );
    }

    /// `PreCompact` (`docs/extensions/hooks.md`): fired by the compact wrapper on the
    /// summarization spawn's thread. It cannot block — **in either
    /// reference** (Claude Code's own in-app docs claim exit 2 blocks
    /// compaction, but the `blocked` field is never read at any call site;
    /// codex has no exit-2 arm for it) — its real contract is that stdout /
    /// `additionalContext` become extra instructions for the summarization
    /// prompt, which is what the returned strings are.
    fn pre_compact(&self, trigger: &str, custom: &str, cancel: &CancelToken) -> HookContexts {
        let payload = || crate::hooks::pre_compact_payload(&self.live_context(), trigger, custom);
        let dispatch = self.dispatch_runs(HookEvent::PreCompact, Some(trigger), payload, cancel);
        HookContexts {
            report: self.report(&dispatch),
            contexts: dispatch.outcome().additional_context,
        }
    }

    /// `PostCompact` (`docs/extensions/hooks.md`): the summary that replaced the
    /// conversation, envelope-only — it decides nothing, and the cell is
    /// whatever its hooks still said.
    fn post_compact(
        &self,
        trigger: &str,
        summary: &str,
        cancel: &CancelToken,
    ) -> Option<HookReport> {
        let payload = || crate::hooks::post_compact_payload(&self.live_context(), trigger, summary);
        let dispatch = self.dispatch_runs(HookEvent::PostCompact, Some(trigger), payload, cancel);
        self.report(&dispatch)
    }

    /// A `HookContext` naming the subagent that is acting.
    fn tagged(&self, agent_id: &str, agent_type: &str) -> Self {
        let mut clone = self.clone();
        clone.context.agent_id = Some(agent_id.to_string());
        clone.context.agent_type = Some(agent_type.to_string());
        clone
    }
}

/// What one event's dispatch did: every handler that ran, with its parsed
/// answer, in the order it ran, and the configuration's problems on the way.
#[derive(Debug)]
struct Dispatch {
    event: HookEvent,
    runs: Vec<(HookRun, ParsedHook)>,
    warnings: Vec<String>,
}

impl Dispatch {
    /// The merged verdict the caller acts on — the configuration's warnings
    /// ahead of the handlers' answers, the order they always merged in.
    fn outcome(self) -> HookOutcome {
        let warnings = self.warnings.into_iter().map(|warning| ParsedHook {
            warning: Some(warning),
            ..ParsedHook::default()
        });
        merge(
            warnings
                .chain(self.runs.into_iter().map(|(_, parsed)| parsed))
                .collect(),
        )
    }
}

/// One of a handler's output pipes, read on a thread of its own into a
/// buffer **capped in memory as it is read** (`tui::shell::append_capped`'s
/// rule — a hook that spews gigabytes must not spike RSS): the first
/// [`HOOK_OUTPUT_MAX_BYTES`] are kept, the rest drained and dropped so the
/// writer never blocks on a full pipe, and [`truncate_output`] stamps the
/// marker. Shared rather than handed back at the end, so the runner can stop
/// waiting for an end that a process the hook left running may never let
/// come ([`finish`](Self::finish)). An absent pipe reads as empty.
struct PipeCapture {
    shared: Arc<(std::sync::Mutex<PipeRead>, std::sync::Condvar)>,
}

#[derive(Default)]
struct PipeRead {
    kept: Vec<u8>,
    /// The pipe reached its end (or was never there).
    closed: bool,
}

impl PipeCapture {
    fn spawn<R: Read + Send + 'static>(pipe: Option<R>) -> Self {
        let shared = Arc::new((
            std::sync::Mutex::new(PipeRead::default()),
            std::sync::Condvar::new(),
        ));
        let reader = Arc::clone(&shared);
        let close = |reader: &(std::sync::Mutex<PipeRead>, std::sync::Condvar)| {
            reader
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .closed = true;
            reader.1.notify_all();
        };
        match pipe {
            None => close(&reader),
            Some(mut pipe) => {
                std::thread::spawn(move || {
                    let mut chunk = [0u8; 8192];
                    loop {
                        match pipe.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                let mut read = reader
                                    .0
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                                // One byte past the cap, so `truncate_output`
                                // can tell "exactly full" from "overflowed"
                                // and only mark the latter.
                                let room =
                                    (HOOK_OUTPUT_MAX_BYTES + 1).saturating_sub(read.kept.len());
                                read.kept.extend_from_slice(&chunk[..n.min(room)]);
                            }
                        }
                    }
                    close(&reader);
                });
            }
        }
        Self { shared }
    }

    /// What was read once the pipe closed — or by `until`, or by a cancel,
    /// whichever comes first — as a lossy `String` [`truncate_output`] has
    /// marked. A reader still running then is left to drain the rest.
    fn finish(&self, until: Instant, cancel: &CancelToken) -> String {
        let (read, closed) = &*self.shared;
        let mut read = read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while !read.closed && !cancel.is_cancelled() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            read = closed
                .wait_timeout(read, left.min(POLL_INTERVAL))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        truncate_output(&String::from_utf8_lossy(&read.kept))
    }
}

/// What a `PostToolUse` / `PostToolUseFailure` hook said, folded for the
/// loop. The call already ran, so a `block` here is not a refusal — it is
/// feedback the model must read, appended after the call's own output with
/// any context (`docs/extensions/hooks.md` *What the model reads*).
fn post_verdict(event: HookEvent, hooked: HookOutcome) -> PostToolVerdict {
    if hooked.is_quiet() {
        return PostToolVerdict::default();
    }
    let added = context_line(event.name(), &hooked.additional_context);
    let feedback = hooked.block().map(|block| {
        format!(
            "{}{}",
            feedback_line(event.name(), &block.reason),
            hook_lines(block.hook.as_ref(), None)
        )
    });
    let context: Vec<String> = feedback.into_iter().chain(added.clone()).collect();
    let mut warnings = hooked.warnings.clone();
    if let Some(reason) = &hooked.block_reason {
        warnings.insert(0, format!("Flagged by {} hook: {reason}", event.name()));
    }
    PostToolVerdict {
        note: note_line(
            event.name(),
            false,
            &warnings,
            added.as_ref(),
            &hooked.system_messages,
        ),
        context: (!context.is_empty()).then(|| context.join("\n\n")),
    }
}

/// The lines a decision names its handler on, each newline first: `Hook:
/// {command}` — the command's label ([`hook_label`]: its first line, cut,
/// with `…` marking what was dropped) — then `Config: {path}`, the
/// `hooks.json` it is configured in, named from `home` when one is given
/// ([`shown_file`] — the cell's form) and absolute otherwise (the model's);
/// empty when no handler is known. The command is what the user wrote, so
/// it is the name they know the hook by and the path the agent can read it
/// at; the file is where to look to see or change the rule (codex's
/// `hook_run_id` names it on a Stop prompt).
fn hook_lines(origin: Option<&HookOrigin>, home: Option<&Path>) -> String {
    let Some(origin) = origin else {
        return String::new();
    };
    let mut lines = String::new();
    if !origin.command.trim().is_empty() {
        lines.push_str("\nHook: ");
        lines.push_str(&hook_label(&origin.command));
    }
    if let Some(file) = &origin.file {
        lines.push_str("\nConfig: ");
        lines.push_str(&shown_file(file, home));
    }
    lines
}

/// `file` as the screen names a config file: `~`-relative under `home`
/// (`~/.alter-zero/hooks.json`), as given elsewhere or with no home —
/// `ui::display_cwd`'s rule, which names the same file on the startup
/// review's headings and the `/hooks` detail page (held to it by a test
/// rather than imported, since the backend reaches into no renderer). A
/// `home` that is not absolute — `$HOME` set but empty — relates nothing:
/// an empty prefix strips from every path, which made `~//home/u/…`.
/// Home-relative and never cwd-relative, because the cell's text is
/// recorded: a `/resume` from another directory replays it as written.
fn shown_file(file: &Path, home: Option<&Path>) -> String {
    match home
        .filter(|home| home.is_absolute())
        .and_then(|home| file.strip_prefix(home).ok())
    {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => file.display().to_string(),
    }
}

/// The dim row a hook's added context leaves on its call — `Context added by
/// PostToolUse hook`: which event's hook spoke (`docs/extensions/hooks.md` *What the
/// user sees*). The offline demo builds its row with it, so the two cannot
/// drift.
#[must_use]
pub fn context_added_note(event: &str) -> String {
    format!("Context added by {event} hook")
}

/// The dim row of a call a hook let run without asking — `Allowed by
/// PreToolUse hook`, or `Allowed by PermissionRequest hook: {reason}` when
/// the hook gave one: which event's hook answered in the user's stead.
#[must_use]
pub fn allowed_note(event: &str, reason: Option<&str>) -> String {
    match reason {
        Some(reason) => format!("Allowed by {event} hook: {reason}"),
        None => format!("Allowed by {event} hook"),
    }
}

/// The line a block is read under — `Stop hook feedback: {reason}` — the
/// model's (over the hook's `Hook:`/`Config:` lines) and the hook-run cell's
/// row alike, so the two cannot drift.
fn feedback_line(event: &str, reason: &str) -> String {
    format!("{event} hook feedback: {reason}")
}

/// The hook-run cell's row for a `continue: false` — `Stopped by Stop hook:
/// {reason}` — the refusal rows' `{Verb} by {event} hook` shape, with
/// [`NO_REASON`] when the hook gave none.
fn stopped_note(event: &str, reason: Option<&str>) -> String {
    format!("Stopped by {event} hook: {}", reason.unwrap_or(NO_REASON))
}

/// Whether `event`'s hooks decide if the agent goes on: a block is feedback
/// it keeps going on, `continue: false` a stop.
const fn decides_continuation(event: HookEvent) -> bool {
    matches!(event, HookEvent::Stop | HookEvent::SubagentStop)
}

/// Whether `event`'s hooks have nothing a block could stop — the events
/// whose block (an exit `2`, a `decision: "block"`) is, Claude Code's rule,
/// shown to the user alone: what the hook wanted said, which only its cell
/// can show. `UserPromptSubmit` is not one (its block refuses the prompt),
/// nor `StopFailure`, whose output goes nowhere.
const fn blocks_nothing(event: HookEvent) -> bool {
    matches!(
        event,
        HookEvent::SessionStart
            | HookEvent::SubagentStart
            | HookEvent::PreCompact
            | HookEvent::PostCompact
    )
}

/// Whether `event`'s hooks hand the model context — the events whose
/// `additionalContext` (or plain stdout) the conversation, the agent or the
/// summarization reads.
const fn takes_context(event: HookEvent) -> bool {
    matches!(
        event,
        HookEvent::SessionStart
            | HookEvent::UserPromptSubmit
            | HookEvent::SubagentStart
            | HookEvent::PreCompact
    )
}

/// What `event`'s hooks did, as their cell shows it (`docs/extensions/hooks.md` *The
/// hook-run cell*) — or `None` when they said nothing it would show, so a
/// silent run costs no cell, inline or in Ctrl+O. `runs` are the handlers
/// that ran with their parsed answers, in order; `warnings` the
/// configuration's problems on the way.
///
/// Only what took effect is a row. The feedback is the first block's — the
/// one the agent continues on, [`merge`]'s rule — and none at all when a
/// hook answered `continue: false`, which outranks it; a block where there
/// is nothing to block is a message for the user (`blocks_nothing`) unless
/// it gave no reason; context is a row only for the events that hand it on;
/// a `UserPromptSubmit` block is the red notice that replaces the prompt,
/// never a row; plain stdout an event does not read is chatter. Each hook is
/// named as a refusal's cell names it —
/// its command's label and its `hooks.json` from `home`. The offline demo
/// builds its cell here too, so the two cannot drift.
#[must_use]
pub fn hook_report(
    event: HookEvent,
    runs: &[(HookRun, ParsedHook)],
    warnings: &[String],
    home: Option<&Path>,
) -> Option<HookReport> {
    let name = event.name();
    let continues = decides_continuation(event);
    let stopped = continues && runs.iter().any(|(_, parsed)| parsed.stopped);
    let mut feedback_given = false;
    let hooks: Vec<RanHook> = runs
        .iter()
        .map(|(run, parsed)| {
            let mut said = Vec::new();
            if continues && parsed.stopped {
                said.push(HookSaid::Stopped(stopped_note(
                    name,
                    parsed.stop_reason.as_deref(),
                )));
            } else if continues
                && !stopped
                && !feedback_given
                && let Some(reason) = &parsed.block_reason
            {
                feedback_given = true;
                said.push(HookSaid::Feedback(feedback_line(name, reason)));
            }
            if blocks_nothing(event)
                && let Some(reason) = &parsed.block_reason
                && reason != NO_REASON
            {
                said.push(HookSaid::Message(reason.clone()));
            }
            if takes_context(event)
                && let Some(text) = &parsed.additional_context
            {
                said.push(HookSaid::Context {
                    row: context_added_note(name),
                    text: text.clone(),
                });
            }
            if let Some(message) = &parsed.system_message {
                said.push(HookSaid::Message(message.clone()));
            }
            if let Some(warning) = &parsed.warning {
                said.push(HookSaid::error(name, warning));
            }
            RanHook {
                command: hook_label(&run.command),
                config: run.file.as_deref().map(|file| shown_file(file, home)),
                millis: u64::try_from(run.elapsed.as_millis()).unwrap_or(u64::MAX),
                said,
            }
        })
        .collect();
    let said_anything = !warnings.is_empty() || hooks.iter().any(|hook| !hook.said.is_empty());
    said_anything.then(|| HookReport {
        event: name.to_string(),
        hooks,
        warnings: warnings.to_vec(),
    })
}

/// The one instruction a refused call carries: not the same call again, and
/// the two ways forward.
const BLOCKED_NEXT_STEP: &str = "Do not retry the same call; address the reason or ask the user.";

/// The cell/model text pair for a hook refusal — the same two-text shape the
/// permission gate's rejections use, so the whole recording, transcript and
/// `/resume` path is the one that already exists. Both are codex's `Blocked
/// by PreToolUse hook: {reason}` with the hook named under it — `event` is
/// the event whose hook refused, `PreToolUse` or `PermissionRequest`. The
/// cell names the hook's `hooks.json` from `home` (`~/.alter-zero/hooks.json`,
/// `docs/extensions/hooks.md` *What the user sees*); the model reads its absolute path
/// and one line on what to do (*What the model reads*).
#[must_use]
pub fn block_texts(event: &str, block: &HookBlock, home: Option<&Path>) -> (String, String) {
    let headline = format!("Blocked by {event} hook: {}", block.reason);
    let origin = block.hook.as_ref();
    (
        format!("{headline}{}", hook_lines(origin, home)),
        format!(
            "{headline}{}\n{BLOCKED_NEXT_STEP}",
            hook_lines(origin, None)
        ),
    )
}

/// What the turn's opening hooks decided (`docs/extensions/hooks.md`): the notes to
/// record + inject (SessionStart's first, then UserPromptSubmit's), and the
/// block reason when the prompt was refused. The notes come back even on a
/// block, both references' rule. The glue in `LlmBackend::spawn` sends each
/// note as a [`crate::stream::StreamEvent::HookNote`] and appends its text,
/// when it has any, as a user message after the prompt; a block sends
/// `PromptBlocked` and returns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnStart {
    pub notes: Vec<OpeningNote>,
    pub blocked: Option<String>,
}

/// One opening event's note: its transcript label, the user-role wire text
/// the model reads — **empty** when the hooks gave it nothing — and the
/// hooks' cell (`docs/extensions/hooks.md` *The hook-run cell*).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningNote {
    pub label: String,
    pub text: String,
    pub report: Option<HookReport>,
}

impl OpeningNote {
    /// The note an event's hooks leave: the labelled context when they added
    /// some, the cell alone when they only said something, `None` when they
    /// said nothing.
    fn of(event: &str, contexts: &[String], report: Option<HookReport>) -> Option<Self> {
        match context_note_texts(event, contexts) {
            Some((label, text)) => Some(Self {
                label,
                text,
                report,
            }),
            None => report.map(|report| Self {
                label: report.note_label(),
                text: String::new(),
                report: Some(report),
            }),
        }
    }
}

/// Run the turn's opening hooks — the SessionStart drain, then
/// UserPromptSubmit — and fold their answers into one [`TurnStart`]. Pure
/// over the sink, so the whole spawn-top dance is testable with a fake.
#[must_use]
pub fn turn_start(hooks: &dyn HookSink, prompt: &str, cancel: &CancelToken) -> TurnStart {
    let mut notes = Vec::new();
    let started = hooks.session_start(cancel);
    notes.extend(OpeningNote::of(
        HookEvent::SessionStart.name(),
        &started.contexts,
        started.report,
    ));
    let verdict = hooks.user_prompt_submit(prompt, cancel);
    notes.extend(OpeningNote::of(
        hooks.prompt_hook_label(),
        &verdict.contexts,
        verdict.report,
    ));
    TurnStart {
        notes,
        blocked: verdict.blocked,
    }
}

/// The note a launched agent opens on when its `SubagentStart` hooks said
/// something: the context they added, wrapped and labelled like the
/// session's own ([`context_note_texts`]) since a bare user message would
/// read as words from the agent that launched it, and the hooks' cell for
/// the agent's own transcript — the cell alone when they added no context.
/// Pure over the sink, [`turn_start`]'s pattern; `None` when the hooks said
/// nothing.
#[must_use]
pub fn subagent_start_note(
    hooks: &dyn HookSink,
    agent_id: &str,
    agent_type: &str,
    cancel: &CancelToken,
) -> Option<OpeningNote> {
    let started = hooks.subagent_start(agent_id, agent_type, cancel);
    OpeningNote::of(
        HookEvent::SubagentStart.name(),
        &started.contexts,
        started.report,
    )
}

/// `additionalContext` as the model reads it — Claude Code's `{hookName}
/// hook additional context:` label, since it always lands beside other text
/// (the call's own output, the user's prompt) it must not be mistaken for.
fn context_line(event: &str, contexts: &[String]) -> Option<String> {
    (!contexts.is_empty())
        .then(|| format!("{event} hook additional context: {}", contexts.join("\n")))
}

/// A hook's `additionalContext` as the transcript label + the user-role wire
/// text the model reads — the labelled line inside a system-reminder
/// wrapper, so a script's injected facts never read as the user's own words.
#[must_use]
pub fn context_note_texts(event: &str, contexts: &[String]) -> Option<(String, String)> {
    let line = context_line(event, contexts)?;
    Some((
        format!("{event} hook"),
        format!("<system-reminder>\n{line}\n</system-reminder>"),
    ))
}

/// A `Stop`/`SubagentStop` block's continuation feedback, as the transcript
/// label + the verbatim user-role message the model reads — Claude Code's
/// `Stop hook feedback:` lead over the hook's reason, then the hook itself,
/// codex's `hook_prompt` naming its source the same way. The dummy scenario
/// calls this too, keeping the offline cell byte-for-byte the live one.
#[must_use]
pub fn stop_feedback_texts(block: &HookBlock) -> (String, String) {
    (
        "Stop hook".to_string(),
        format!(
            "{}{}",
            feedback_line(HookEvent::Stop.name(), &block.reason),
            hook_lines(block.hook.as_ref(), None)
        ),
    )
}

/// The dim row a `PreToolUse` hook's `updatedInput` leaves on the call it
/// rewrote — `Rewritten by PreToolUse hook`: the cell shows the hook's
/// arguments, and without the row they read as the model's own.
fn rewritten_note(event: &str) -> String {
    format!("Rewritten by {event} hook")
}

/// The dim `⎿` provenance row a hook's context or note leaves on the cell —
/// the auto-mode classifier's `⎿ Allowed by auto mode classifier` pattern,
/// naming the `event` whose hook rewrote the call (first: the call on the
/// cell is not the one the model made) or added the context.
fn note_line(
    event: &str,
    rewritten: bool,
    warnings: &[String],
    context: Option<&String>,
    systems: &[String],
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if rewritten {
        parts.push(rewritten_note(event));
    }
    if context.is_some() {
        parts.push(context_added_note(event));
    }
    parts.extend(systems.iter().cloned());
    parts.extend(warnings.iter().cloned());
    (!parts.is_empty()).then(|| parts.join(" · "))
}

impl HookSink for CommandHooks {
    fn pre_tool_use(&self, call: &ToolCallRequest, cancel: &CancelToken) -> PreToolVerdict {
        let payload = || {
            crate::hooks::pre_tool_use_payload(
                &self.live_context(),
                &call.name,
                &call.arguments,
                &call.id,
            )
        };
        let outcome = self.dispatch(HookEvent::PreToolUse, Some(&call.name), payload, cancel);
        if outcome.is_quiet() {
            return PreToolVerdict::default();
        }
        let context = context_line(HookEvent::PreToolUse.name(), &outcome.additional_context);
        let rewritten = outcome.updated_input.is_some();
        PreToolVerdict {
            blocked: outcome.block(),
            pre_approved: outcome.permission == Some(HookPermission::Allow),
            force_ask: outcome.permission == Some(HookPermission::Ask),
            updated_input: outcome.updated_input,
            note: note_line(
                HookEvent::PreToolUse.name(),
                rewritten,
                &outcome.warnings,
                context.as_ref(),
                &outcome.system_messages,
            ),
            context,
        }
    }

    fn post_tool_use(
        &self,
        call: &ToolCallRequest,
        outcome: &ToolOutcome,
        cancel: &CancelToken,
    ) -> PostToolVerdict {
        let payload = || {
            crate::hooks::post_tool_use_payload(
                &self.live_context(),
                &call.name,
                &call.arguments,
                &outcome.output,
                outcome.ok,
                &call.id,
            )
        };
        post_verdict(
            HookEvent::PostToolUse,
            self.dispatch(HookEvent::PostToolUse, Some(&call.name), payload, cancel),
        )
    }

    fn post_tool_use_failure(
        &self,
        call: &ToolCallRequest,
        outcome: &ToolOutcome,
        cancel: &CancelToken,
    ) -> PostToolVerdict {
        let payload = || {
            crate::hooks::post_tool_use_failure_payload(
                &self.live_context(),
                &call.name,
                &call.arguments,
                &outcome.output,
                &call.id,
            )
        };
        post_verdict(
            HookEvent::PostToolUseFailure,
            self.dispatch(
                HookEvent::PostToolUseFailure,
                Some(&call.name),
                payload,
                cancel,
            ),
        )
    }

    fn permission_prompt(
        &self,
        call: &ToolCallRequest,
        cancel: &CancelToken,
    ) -> Option<crate::permission::OnShown> {
        // Every prompt passes through here, so nothing is built for a
        // session with no notifier to hand it to.
        if self
            .file
            .select_within(
                HookEvent::Notification,
                Some("permission_prompt"),
                &self.trusted_file(),
            )
            .handlers
            .is_empty()
        {
            return None;
        }
        let tool = super::tools::display_name(&call.name);
        let hooks = self.clone();
        let cancel = cancel.clone();
        // Run on the loop's thread as the prompt opens, so the hook itself
        // goes to the lane: the gate's wait is already under way, and an
        // answer given while a slow notifier runs is acted on, not held behind
        // it. Under the turn's token all the same, so an Esc reaps a notifier
        // that hangs, or drops one still queued (`docs/extensions/hooks.md`).
        let lane = self.handles.notifications.clone();
        Some(Box::new(move || {
            lane.push(
                cancel,
                Box::new(move |cancel| hooks.notify_permission_prompt(&tool, cancel)),
            );
        }))
    }

    fn permission_request(
        &self,
        call: &ToolCallRequest,
        cancel: &CancelToken,
    ) -> Option<HookPermissionVerdict> {
        let payload = || {
            crate::hooks::permission_request_payload(
                &self.live_context(),
                &call.name,
                &call.arguments,
                &call.id,
            )
        };
        let outcome = self.dispatch(
            HookEvent::PermissionRequest,
            Some(&call.name),
            payload,
            cancel,
        );
        match outcome.permission? {
            HookPermission::Allow => Some(HookPermissionVerdict::Allow {
                // A broken sibling's warning rides the note — the one channel
                // this verdict has — so "my guard is broken" is never silent.
                // (A verdict-less outcome has no channel at all; its warnings
                // are dropped, the documented fail-open posture.)
                note: std::iter::once(allowed_note(
                    HookEvent::PermissionRequest.name(),
                    outcome.permission_reason.as_deref(),
                ))
                .chain(outcome.warnings)
                .collect::<Vec<_>>()
                .join(" · "),
            }),
            HookPermission::Deny => {
                // A deny always carries its reason as the block's, so the
                // fallbacks only guard the shape.
                let block = outcome.block().unwrap_or_else(|| HookBlock {
                    reason: outcome
                        .permission_reason
                        .unwrap_or_else(|| NO_REASON.to_string()),
                    hook: None,
                });
                let (display, result) = block_texts(
                    HookEvent::PermissionRequest.name(),
                    &block,
                    self.home.as_deref(),
                );
                Some(HookPermissionVerdict::Deny { display, result })
            }
            // An explicit `ask` is the default path stated out loud.
            HookPermission::Ask => None,
        }
    }

    fn subagent_start(
        &self,
        agent_id: &str,
        agent_type: &str,
        cancel: &CancelToken,
    ) -> HookContexts {
        let tagged = self.tagged(agent_id, agent_type);
        let payload =
            || crate::hooks::subagent_start_payload(&tagged.live_context(), agent_id, agent_type);
        let dispatch =
            tagged.dispatch_runs(HookEvent::SubagentStart, Some(agent_type), payload, cancel);
        HookContexts {
            report: tagged.report(&dispatch),
            contexts: dispatch.outcome().additional_context,
        }
    }

    fn stop(
        &self,
        stop_hook_active: bool,
        last_message: &str,
        cancel: &CancelToken,
    ) -> StopVerdict {
        // The sink's tag picks the event — Claude Code's own rule (`Stop`
        // for the lead, `SubagentStop` when an agent id is present); the
        // subagent event matches on its agent type, the lead's on nothing.
        // The tag is the sink's own, never one of the live facts.
        let (event, query) = match (&self.context.agent_id, &self.context.agent_type) {
            (Some(_), Some(kind)) => (HookEvent::SubagentStop, Some(kind.as_str())),
            _ => (HookEvent::Stop, None),
        };
        let payload = || {
            let context = self.live_context();
            match (&context.agent_id, &context.agent_type) {
                (Some(id), Some(kind)) => crate::hooks::subagent_stop_payload(
                    &context,
                    id,
                    kind,
                    stop_hook_active,
                    last_message,
                ),
                _ => crate::hooks::stop_payload(&context, stop_hook_active, last_message),
            }
        };
        let dispatch = self.dispatch_runs(event, query, payload, cancel);
        let report = self.report(&dispatch);
        let outcome = dispatch.outcome();
        // `continue: false` outranks a block (codex's aggregate rule): a
        // hook that says *stop everything* is not asking for another round.
        StopVerdict {
            block: if outcome.stopped {
                None
            } else {
                outcome.block()
            },
            report,
        }
    }

    fn stop_failure(&self, error: &str, details: &str, cancel: &CancelToken) -> Option<HookReport> {
        // The session's turn, not a subagent's round: a tagged sink is a
        // subagent's (Claude Code fires its stop events the same way).
        if self.context.agent_id.is_some() {
            return None;
        }
        let payload =
            || crate::hooks::stop_failure_payload(&self.live_context(), error, details, details);
        // The output decides nothing, as in the reference — the cell is what
        // the hooks still said: a message, a hook that broke.
        let dispatch = self.dispatch_runs(HookEvent::StopFailure, Some(error), payload, cancel);
        self.report(&dispatch)
    }

    fn session_start(&self, cancel: &CancelToken) -> HookContexts {
        // What the boundary fired in the background as the session opened —
        // waited for first (Claude Code's rule: the first response waits for
        // its SessionStart hooks), so its context is this turn's.
        let mut started = self.handles.started.take(cancel);
        // …then whatever is still queued: a source the boundary could not
        // fire (hooks off, no real backend yet) runs here, the codex drain.
        for (source, payload) in self.queued_session_starts() {
            started = self.session_start_source(started, &source, payload, cancel);
        }
        started
    }

    fn user_prompt_submit(&self, prompt: &str, cancel: &CancelToken) -> PromptVerdict {
        // A loop-initiated turn's prompt is synthesized, not the user's —
        // the boundary marked it, and the mark clears with the skip.
        if self
            .handles
            .synthetic_turn
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return PromptVerdict::default();
        }
        let payload = || crate::hooks::user_prompt_submit_payload(&self.live_context(), prompt);
        // Matcher-less, both references' rule: every configured group fires.
        let dispatch = self.dispatch_runs(HookEvent::UserPromptSubmit, None, payload, cancel);
        let report = self.report(&dispatch);
        let outcome = dispatch.outcome();
        let blocked = outcome.block_reason.clone().or_else(|| {
            outcome.stopped.then(|| {
                outcome
                    .stop_reason
                    .clone()
                    .unwrap_or_else(|| NO_REASON.to_string())
            })
        });
        PromptVerdict {
            blocked,
            contexts: outcome.additional_context,
            report,
        }
    }

    fn session_end(&self, reason: &str) {
        let payload = || crate::hooks::session_end_payload(&self.live_context(), reason);
        self.dispatch_runs(
            HookEvent::SessionEnd,
            Some(reason),
            payload,
            &CancelToken::new(),
        );
    }

    fn for_subagent(&self, agent_id: &str, agent_type: &str) -> Option<Arc<dyn HookSink>> {
        Some(Arc::new(self.tagged(agent_id, agent_type)))
    }

    fn home(&self) -> Option<&Path> {
        self.home.as_deref()
    }
}

/// The `hooks.json` path: `ALTER_ZERO_HOOKS_FILE`, else
/// `{config_home}/hooks.json`. Mirrors how every other config file resolves.
#[must_use]
pub fn hooks_file_path(config_home: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = crate::env_paths::var("ALTER_ZERO_HOOKS_FILE") {
        return Some(path);
    }
    config_home.map(|dir| dir.join("hooks.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hooks_for(json: &str) -> CommandHooks {
        let file = HooksFile::parse(json).expect("fixture parses");
        CommandHooks::new(
            Arc::new(file),
            HookContext {
                session_id: "s".into(),
                cwd: "/tmp".into(),
                model: "m".into(),
                permission_mode: Some("manual".into()),
                ..HookContext::default()
            },
            None,
            std::env::temp_dir(),
            HookHandles::default(),
        )
        .expect("the fixture has a runnable handler")
    }

    fn call(name: &str, arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "call-1".into(),
            name: name.into(),
            arguments: arguments.into(),
        }
    }

    fn pre_hook(command: &str) -> String {
        format!(
            r#"{{"hooks":{{"PreToolUse":[{{"matcher":"bash",
                 "hooks":[{{"type":"command","command":{command},"timeout":20}}]}}]}}}}"#,
            command = serde_json::to_string(command).unwrap()
        )
    }

    #[cfg(windows)]
    #[test]
    fn windows_hooks_read_utf8_payload_and_return_json_or_exit_two() {
        let script = r#"
            $payload = [Console]::In.ReadToEnd() | ConvertFrom-Json
            if ($payload.tool_input.command -ne 'café 東京') { throw 'incorrect stdin' }
            if ($payload.tool_input.block) {
                [Console]::Error.WriteLine('refusé 東京')
                exit 2
            }
            @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; additionalContext = 'café 東京' } } | ConvertTo-Json -Compress
        "#;
        let file = serde_json::json!({"hooks":{"PreToolUse":[{
            "matcher":"Bash", "hooks":[{"type":"command", "shell":"powershell", "command":script, "timeout":15}]
        }]}});
        let hooks = hooks_for(&file.to_string());
        let cancel = CancelToken::new();
        let output = hooks.pre_tool_use(&call("powershell", r#"{"command":"café 東京"}"#), &cancel);
        assert!(output.blocked.is_none(), "{output:?}");
        assert!(
            output
                .context
                .as_deref()
                .is_some_and(|context| context.ends_with("café 東京")),
            "{output:?}"
        );
        let output = hooks.pre_tool_use(
            &call("powershell", r#"{"command":"café 東京","block":true}"#),
            &cancel,
        );
        assert_eq!(
            output.blocked.map(|block| block.reason).as_deref(),
            Some("refusé 東京")
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_hooks_report_a_trusted_legacy_guard_without_running_it() {
        // This would block if reinterpreted as PowerShell. The older
        // approval string is still matched so the failure is visible.
        let script = "exit 2";
        for shell in [Some("bash"), None] {
            let file = serde_json::json!({"hooks":{"PreToolUse":[{
                "matcher":"Bash", "hooks":[{"type":"command", "shell":shell, "command":script}]
            }]}});
            let file = HooksFile::parse(&file.to_string()).unwrap();
            let trusted = crate::trust::trusted_only(&file, &|identity| identity.command == script);
            let hooks = hooks_for(
                &serde_json::json!({"hooks":{"PreToolUse":[{
                    "matcher":"Bash", "hooks":[{"type":"command", "shell":shell, "command":script}]
                }]}})
                .to_string(),
            );
            let hooks = CommandHooks {
                file: Arc::new(trusted),
                ..hooks
            };
            let output = hooks.pre_tool_use(&call("powershell", "{}"), &CancelToken::new());
            assert!(
                output.blocked.is_none(),
                "must not run legacy shell text: {output:?}"
            );
            assert!(
                output
                    .note
                    .as_deref()
                    .is_some_and(|note| note.contains("not") && note.contains("Windows")),
                "{output:?}"
            );
        }
    }

    /// A payload is built only for an event with a hook to read it: a tool
    /// event's carries the call's arguments and output, and one `Stop` hook
    /// used to have every call build its payloads for nobody. What the
    /// configuration says is wrong still reaches the call — the warnings
    /// come from choosing the handlers, not from running them.
    #[cfg(unix)]
    #[test]
    fn a_payload_is_built_only_when_a_hook_will_read_it() {
        let hooks = hooks_for(
            r#"{"hooks":{
                "Stop":[{"hooks":[
                    {"type":"command","command":"true"},
                    {"type":"command","command":"exit 0"}]}],
                "PostToolUse":[{"matcher":"[","hooks":[{"type":"command","command":"true"}]}]}}"#,
        );
        let cancel = CancelToken::new();
        let built = std::cell::Cell::new(0);
        let payload = || {
            built.set(built.get() + 1);
            "{}".to_string()
        };
        for event in [
            HookEvent::PreToolUse,
            HookEvent::PermissionRequest,
            HookEvent::PostToolUseFailure,
            HookEvent::Notification,
        ] {
            let dispatch = hooks.dispatch_runs(event, Some("write"), payload, &cancel);
            assert!(dispatch.runs.is_empty(), "{event:?}");
            assert!(dispatch.warnings.is_empty(), "{event:?}");
        }
        assert_eq!(built.get(), 0, "no hook for any of them, so no payload");
        // A broken matcher selects nothing, and is still said.
        let dispatch = hooks.dispatch_runs(HookEvent::PostToolUse, Some("write"), payload, &cancel);
        assert_eq!(built.get(), 0, "nothing selected, so no payload");
        assert_eq!(dispatch.warnings.len(), 1, "{:?}", dispatch.warnings);
        // An event with hooks builds its payload once, for all of them.
        let dispatch = hooks.dispatch_runs(HookEvent::Stop, None, payload, &cancel);
        assert_eq!(built.get(), 1, "one payload, shared by the hooks");
        assert_eq!(dispatch.runs.len(), 2);
        assert!(
            dispatch
                .runs
                .iter()
                .all(|(run, _)| run.exit_code == Some(0))
        );
    }

    const TEST_HOME: &str = if cfg!(windows) {
        r"C:\home\u"
    } else {
        "/home/u"
    };
    const TEST_CONFIG: &str = if cfg!(windows) {
        r"C:\home\u\.alter-zero\hooks.json"
    } else {
        "/home/u/.alter-zero/hooks.json"
    };
    const SHORT_TEST_CONFIG: &str = if cfg!(windows) {
        r"~\.alter-zero\hooks.json"
    } else {
        "~/.alter-zero/hooks.json"
    };

    #[test]
    fn a_block_names_its_event_and_hook_to_both_and_says_what_to_do_to_the_model() {
        let block = HookBlock {
            reason: "no destructive deletes".into(),
            hook: Some(HookOrigin {
                command: "~/.alter-zero/hooks/guard.sh".into(),
                file: Some(TEST_CONFIG.into()),
            }),
        };
        let (display, result) = block_texts("PreToolUse", &block, Some(Path::new(TEST_HOME)));
        // The cell says which event's hook refused, which hook, and the file
        // it is configured in — named the way the startup review and the
        // `/hooks` menu name it.
        assert_eq!(
            display,
            format!(
                "Blocked by PreToolUse hook: no destructive deletes\n\
             Hook: ~/.alter-zero/hooks/guard.sh\n\
             Config: {SHORT_TEST_CONFIG}"
            )
        );
        // The model reads the same with the file's absolute path, which it
        // can open, and one line on what to do.
        // No home to name it from: the cell names the file as recorded.
        let (display, _) = block_texts("PreToolUse", &block, None);
        assert_eq!(
            display,
            format!(
                "Blocked by PreToolUse hook: no destructive deletes\n\
             Hook: ~/.alter-zero/hooks/guard.sh\n\
             Config: {TEST_CONFIG}"
            )
        );
        assert_eq!(
            result,
            format!("{display}\nDo not retry the same call; address the reason or ask the user.")
        );
        // No handler known (a fake sink): the event alone, no `Hook:` line to
        // guess.
        let (display, unnamed) = block_texts(
            "PermissionRequest",
            &HookBlock::from("never in prod"),
            Some(Path::new(TEST_HOME)),
        );
        assert_eq!(display, "Blocked by PermissionRequest hook: never in prod");
        assert_eq!(
            unnamed,
            "Blocked by PermissionRequest hook: never in prod\n\
             Do not retry the same call; address the reason or ask the user."
        );
    }

    #[test]
    fn a_hooks_file_reads_the_way_the_review_and_the_hooks_menu_name_it() {
        // `~`-relative under home, as given elsewhere — `ui::display_cwd`'s
        // rule, which names the same file on the startup review's headings
        // and the `/hooks` detail page; held to it rather than imported, since
        // the backend reaches into no renderer. Never cwd-relative: the cell's
        // text is recorded, and a `/resume` from another directory replays it.
        let home = Path::new(TEST_HOME);
        let repo = home.join("repo").join(".alter-zero").join("hooks.json");
        for file in [
            PathBuf::from(TEST_CONFIG),
            repo.clone(),
            // Containment is component-wise: another user's home is not `~`.
            home.with_file_name("user2").join("hooks.json"),
            std::env::temp_dir().join("hooks.json"),
        ] {
            let file = file.as_path();
            // A known home, none, and the homes that name no directory —
            // `$HOME` set but empty, or relative.
            for home in [
                Some(home),
                None,
                Some(Path::new("")),
                Some(Path::new("home/u")),
            ] {
                assert_eq!(
                    shown_file(file, home),
                    crate::ui::display_cwd(file, home),
                    "{} with HOME={home:?}",
                    file.display()
                );
            }
        }
        assert_eq!(
            shown_file(&repo, Some(home)),
            if cfg!(windows) {
                r"~\repo\.alter-zero\hooks.json"
            } else {
                "~/repo/.alter-zero/hooks.json"
            }
        );
    }

    #[test]
    fn a_home_that_is_not_absolute_relates_nothing() {
        // `$HOME` set but empty — or relative — names no directory, so the
        // cell shows the path whole: an empty prefix strips from every path,
        // which made `~//home/u/…`.
        let file = Path::new("/home/u/.alter-zero/hooks.json");
        for home in ["", "home/u"] {
            assert_eq!(
                shown_file(file, Some(Path::new(home))),
                "/home/u/.alter-zero/hooks.json",
                "HOME={home:?}"
            );
        }
        let (display, _) = block_texts(
            "PreToolUse",
            &HookBlock {
                reason: "no".into(),
                hook: Some(HookOrigin {
                    command: "./guard.sh".into(),
                    file: Some(file.into()),
                }),
            },
            Some(Path::new("")),
        );
        assert!(
            display.ends_with("\nConfig: /home/u/.alter-zero/hooks.json"),
            "{display}"
        );
        // A path already in its short form (the offline demo's stand-in)
        // shows as written.
        assert_eq!(
            shown_file(
                Path::new("~/.alter-zero/hooks.json"),
                Some(Path::new("/home/u"))
            ),
            "~/.alter-zero/hooks.json"
        );
    }

    #[test]
    fn a_hook_is_named_by_its_commands_first_line_within_a_budget() {
        let named = |command: &str| {
            let (display, result) = block_texts(
                "PreToolUse",
                &HookBlock {
                    reason: "no".into(),
                    hook: Some(command.into()),
                },
                None,
            );
            let line = result.lines().nth(1).expect("a Hook line").to_string();
            // The cell names the hook by the very same label.
            assert_eq!(display.lines().nth(1), Some(line.as_str()), "{display}");
            line
        };
        // A script path reads as written.
        assert_eq!(
            named("  ./guard.sh --strict  "),
            "Hook: ./guard.sh --strict"
        );
        // An inline program is cut, and `…` says so.
        let long = named(&format!("python3 -c '{}'", "x".repeat(200)));
        let label = long.strip_prefix("Hook: ").expect("labelled");
        assert_eq!(
            label.chars().count(),
            crate::hooks::HOOK_LABEL_MAX_CHARS,
            "{label}"
        );
        assert!(label.ends_with('…'), "{label}");
        // Only a multi-line command's first line names it.
        assert_eq!(named("set -e\n./check.sh"), "Hook: set -e…");
    }

    /// One handler's run as the runner reports it, read the way the runner
    /// reads it — the pair [`hook_report`] is built from.
    fn ran(event: HookEvent, run: HookRun) -> (HookRun, ParsedHook) {
        let parsed = parse_run(&run, event);
        (run, parsed)
    }

    /// A handler of `hooks.json` under the test home that ran for 412 ms.
    fn run_of(command: &str, exit_code: Option<i32>) -> HookRun {
        HookRun {
            command: command.into(),
            file: Some(TEST_CONFIG.into()),
            exit_code,
            elapsed: Duration::from_millis(412),
            ..HookRun::default()
        }
    }

    fn rows(report: &HookReport) -> Vec<&str> {
        report.collapsed().into_iter().map(HookSaid::row).collect()
    }

    #[test]
    fn a_stop_block_is_reported_as_the_feedback_the_model_reads() {
        // The reported gap: a Stop hook that kept the agent going left no
        // trace inline. Its cell names the hook as a refusal does and shows
        // the feedback the agent continues on, worded as the model reads it.
        let command = r#"bash "$HOME/.alter-zero/hooks/check-git.sh""#;
        let blocked = ran(
            HookEvent::Stop,
            HookRun {
                stderr: "There are uncommitted Git changes.".into(),
                ..run_of(command, Some(2))
            },
        );
        let report = hook_report(
            HookEvent::Stop,
            std::slice::from_ref(&blocked),
            &[],
            Some(Path::new(TEST_HOME)),
        )
        .expect("a block is something said");
        assert_eq!(
            report,
            HookReport {
                event: "Stop".into(),
                hooks: vec![RanHook {
                    command: command.into(),
                    config: Some(SHORT_TEST_CONFIG.into()),
                    millis: 412,
                    said: vec![HookSaid::Feedback(
                        "Stop hook feedback: There are uncommitted Git changes.".into()
                    )],
                }],
                warnings: Vec::new(),
            }
        );
        let block = merge(vec![blocked.1]).block().expect("a block");
        let (_, model) = stop_feedback_texts(&block);
        assert_eq!(
            model.lines().next(),
            Some(rows(&report)[0]),
            "the row is the first line the model reads"
        );
    }

    #[test]
    fn a_silent_run_is_no_cell_and_neither_is_chatter_an_event_does_not_read() {
        let silent = ran(HookEvent::Stop, run_of("./notify.sh", Some(0)));
        assert_eq!(hook_report(HookEvent::Stop, &[silent], &[], None), None);
        // Plain stdout is context only for the events that take it.
        let chatter = ran(
            HookEvent::Stop,
            HookRun {
                stdout: "notified".into(),
                ..run_of("./notify.sh", Some(0))
            },
        );
        assert_eq!(hook_report(HookEvent::Stop, &[chatter], &[], None), None);
        // …and a Stop hook's additionalContext goes nowhere, so it shows
        // nowhere either.
        let context = ran(
            HookEvent::Stop,
            HookRun {
                stdout: r#"{"hookSpecificOutput":{"additionalContext":"x"}}"#.into(),
                ..run_of("./ctx.sh", Some(0))
            },
        );
        assert_eq!(hook_report(HookEvent::Stop, &[context], &[], None), None);
    }

    #[test]
    fn a_hook_that_broke_is_an_error_row_saying_what_broke_not_a_dropped_warning() {
        // The row says what went wrong, Claude Code's `Stop hook error:`
        // row, and which hook it was: the collapsed cell lists its rows
        // without their hooks, so a cell of several hooks would otherwise
        // leave the one that broke to Ctrl+O. The hook goes by its label —
        // an inline program's first line, never the whole of it — and the
        // expanded cell, which sets the row under that hook, does not say it
        // twice (`RanHook::row_under`).
        let inline = "echo 'notifier offline' >&2; exit 1";
        let failed = ran(
            HookEvent::Stop,
            HookRun {
                stderr: "notifier offline".into(),
                ..run_of(inline, Some(1))
            },
        );
        let program = ran(
            HookEvent::Stop,
            HookRun {
                stderr: "no network".into(),
                ..run_of(
                    "set -e\ncurl -fsS https://example.test/ping\nexit 1",
                    Some(1),
                )
            },
        );
        let missing = ran(
            HookEvent::Stop,
            HookRun {
                error: Some("timed out after 60s".into()),
                ..run_of("./slow.sh", None)
            },
        );
        let garbled = ran(
            HookEvent::Stop,
            HookRun {
                stdout: "{oops".into(),
                ..run_of("./json.sh", Some(0))
            },
        );
        let report = hook_report(
            HookEvent::Stop,
            &[failed, missing, garbled, program],
            &[],
            None,
        )
        .expect("reported");
        assert_eq!(
            rows(&report),
            vec![
                "Stop hook error: echo 'notifier offline' >&2; exit 1 failed (exit 1): notifier offline",
                "Stop hook error: ./slow.sh did not run: timed out after 60s",
                "Stop hook error: ./json.sh printed invalid JSON: {oops",
                "Stop hook error: set -e… failed (exit 1): no network",
            ]
        );
        assert_eq!(report.hooks[0].command, inline);
        assert_eq!(report.hooks[3].command, "set -e…");
        assert!(report.failed());
    }

    #[test]
    fn a_block_where_there_is_nothing_to_block_is_a_message_for_the_user() {
        // SessionStart, SubagentStart and the compact events have nothing a
        // block could stop, and Claude Code shows such a hook's stderr to the
        // user alone — so the reason is a message row: never feedback, since
        // nothing continues on it, and never dropped.
        for event in [
            HookEvent::SessionStart,
            HookEvent::SubagentStart,
            HookEvent::PreCompact,
            HookEvent::PostCompact,
        ] {
            let refused = ran(
                event,
                HookRun {
                    stderr: "not on a Friday".into(),
                    ..run_of("./guard.sh", Some(2))
                },
            );
            let report = hook_report(event, &[refused], &[], None)
                .unwrap_or_else(|| panic!("{event:?}: the reason was dropped"));
            assert_eq!(rows(&report), vec!["not on a Friday"], "{event:?}");
            assert!(
                matches!(report.collapsed()[0], HookSaid::Message(_)),
                "{event:?}"
            );
            assert!(!report.failed(), "{event:?}: exit 2 is not a hook breaking");
            // A bare exit 2 gave no reason, so it said nothing to show.
            let bare = ran(event, run_of("./guard.sh", Some(2)));
            assert_eq!(hook_report(event, &[bare], &[], None), None, "{event:?}");
        }
        // Where a block does something it is that thing's: the prompt's red
        // notice; and StopFailure's output goes nowhere.
        for event in [HookEvent::UserPromptSubmit, HookEvent::StopFailure] {
            let refused = ran(
                event,
                HookRun {
                    stderr: "not on a Friday".into(),
                    ..run_of("./guard.sh", Some(2))
                },
            );
            assert_eq!(hook_report(event, &[refused], &[], None), None, "{event:?}");
        }
    }

    #[test]
    fn only_the_block_the_agent_continues_on_is_feedback() {
        // merge's rule: the first block is the feedback; a second hook's is
        // merged away, so it is no row either.
        let first = ran(
            HookEvent::Stop,
            HookRun {
                stderr: "tests are red".into(),
                ..run_of("./tests.sh", Some(2))
            },
        );
        let second = ran(
            HookEvent::Stop,
            HookRun {
                stderr: "commit first".into(),
                ..run_of("./git.sh", Some(2))
            },
        );
        let report = hook_report(HookEvent::Stop, &[first, second], &[], None).expect("reported");
        assert_eq!(rows(&report), vec!["Stop hook feedback: tests are red"]);
        assert_eq!(report.hooks.len(), 2, "both ran, both counted");
    }

    #[test]
    fn continue_false_is_the_stop_and_outranks_every_block() {
        let blocked = ran(
            HookEvent::Stop,
            HookRun {
                stderr: "keep going".into(),
                ..run_of("./more.sh", Some(2))
            },
        );
        let stopped = ran(
            HookEvent::Stop,
            HookRun {
                stdout: r#"{"continue":false,"stopReason":"budget spent"}"#.into(),
                ..run_of("./budget.sh", Some(0))
            },
        );
        let report =
            hook_report(HookEvent::Stop, &[blocked, stopped], &[], None).expect("reported");
        assert_eq!(
            rows(&report),
            vec!["Stopped by Stop hook: budget spent"],
            "no feedback the agent never got"
        );
    }

    #[test]
    fn a_subagents_stop_names_its_own_event() {
        let blocked = ran(
            HookEvent::SubagentStop,
            HookRun {
                stderr: "cite your sources".into(),
                ..run_of("./cite.sh", Some(2))
            },
        );
        let report = hook_report(HookEvent::SubagentStop, &[blocked], &[], None).expect("reported");
        assert_eq!(report.event, "SubagentStop");
        assert_eq!(
            rows(&report),
            vec!["SubagentStop hook feedback: cite your sources"]
        );
    }

    #[test]
    fn context_a_hook_hands_the_model_is_a_row_with_the_text_it_added() {
        let context = ran(
            HookEvent::SessionStart,
            HookRun {
                stdout: "On branch main".into(),
                ..run_of("./git-status.sh", Some(0))
            },
        );
        let report = hook_report(HookEvent::SessionStart, &[context], &[], None).expect("reported");
        assert_eq!(
            report.hooks[0].said,
            vec![HookSaid::Context {
                row: "Context added by SessionStart hook".into(),
                text: "On branch main".into(),
            }]
        );
    }

    #[test]
    fn a_prompts_block_is_its_notice_never_a_row() {
        // The red `Prompt blocked by UserPromptSubmit hook:` notice replaces
        // the prompt; the cell would only say it twice.
        let blocked = ran(
            HookEvent::UserPromptSubmit,
            HookRun {
                stderr: "no secrets".into(),
                ..run_of("./secrets.sh", Some(2))
            },
        );
        assert_eq!(
            hook_report(HookEvent::UserPromptSubmit, &[blocked], &[], None),
            None
        );
    }

    #[test]
    fn a_system_message_is_shown_verbatim_and_a_config_problem_alone_is_a_cell() {
        let message = ran(
            HookEvent::PostCompact,
            HookRun {
                stdout: r#"{"systemMessage":"Summary saved to notes/"}"#.into(),
                ..run_of("./save.sh", Some(0))
            },
        );
        let report = hook_report(HookEvent::PostCompact, &[message], &[], None).expect("reported");
        assert_eq!(rows(&report), vec!["Summary saved to notes/"]);

        let warnings =
            vec!["hooks.json: Stop handler \"./x\" is \"async\" — run synchronously".to_string()];
        let report = hook_report(HookEvent::Stop, &[], &warnings, None).expect("reported");
        assert!(report.hooks.is_empty());
        assert_eq!(report.warnings, warnings);
    }

    #[test]
    fn stop_feedback_is_the_reason_and_the_hook_that_gave_it() {
        assert_eq!(
            stop_feedback_texts(&HookBlock {
                reason: "tests are red".into(),
                hook: Some(HookOrigin {
                    command: "./stop.sh".into(),
                    file: Some("/repo/.alter-zero/hooks.json".into()),
                }),
            }),
            (
                "Stop hook".to_string(),
                "Stop hook feedback: tests are red\n\
                 Hook: ./stop.sh\n\
                 Config: /repo/.alter-zero/hooks.json"
                    .to_string()
            )
        );
        assert_eq!(
            stop_feedback_texts(&HookBlock::from("keep going")).1,
            "Stop hook feedback: keep going"
        );
    }

    #[test]
    fn a_file_with_nothing_runnable_declines_to_build_a_sink() {
        let file = HooksFile::parse(r#"{"hooks":{"PreToolUse":[]}}"#).unwrap();
        assert!(
            CommandHooks::new(
                Arc::new(file),
                HookContext::default(),
                None,
                std::env::temp_dir(),
                HookHandles::default(),
            )
            .is_none()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_rebuild_can_only_narrow_an_older_turns_hooks() {
        let layer = |source: &str, matcher: &str, commands: &[&str]| {
            let handlers: Vec<_> = commands
                .iter()
                .map(|command| serde_json::json!({"command": command}))
                .collect();
            let config =
                serde_json::json!({"hooks":{"PreToolUse":[{"matcher":matcher,"hooks":handlers}]}});
            HooksFile::parse(&config.to_string())
                .unwrap()
                .with_source(Path::new(source))
        };
        let original = Arc::new(layer(
            "user",
            "bash",
            &["echo keep", "echo removed", "echo moved", "echo changed"],
        ));
        let updated = Arc::new(
            layer("user", "bash", &["echo keep", "echo added"])
                .merged(&layer("plugin", "bash", &["echo moved"]))
                .merged(&layer("user", "*", &["echo changed"])),
        );
        let build = |file, handles| {
            CommandHooks::new(
                file,
                HookContext::default(),
                None,
                std::env::temp_dir(),
                handles,
            )
            .unwrap()
        };
        let mut handles = HookHandles::default();
        handles.publish_hooks(&original);
        let old = build(original, handles.clone()).tagged("agent", "test");
        handles.publish_hooks(&updated);
        let new = build(updated, handles.clone());
        let ran = |hooks: &CommandHooks| {
            hooks
                .dispatch_runs(
                    HookEvent::PreToolUse,
                    Some("bash"),
                    || "{}".into(),
                    &CancelToken::new(),
                )
                .runs
                .into_iter()
                .map(|(run, _)| run.command)
                .collect::<Vec<_>>()
        };
        assert_eq!(ran(&old), ["echo keep"]);
        assert_eq!(
            ran(&new),
            ["echo keep", "echo added", "echo moved", "echo changed"]
        );
        handles.publish_hooks(&Arc::new(HooksFile::default()));
        assert!(ran(&old).is_empty());
        assert!(ran(&new).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_rebuild_during_a_dispatch_rechecks_the_handler_before_launch() {
        let hooks = hooks_for(&pre_hook("echo stale"));
        let mut handles = hooks.handles.clone();
        handles.publish_hooks(&hooks.file);
        let hooks = CommandHooks {
            handles: handles.clone(),
            ..hooks
        };
        let dispatch = hooks.dispatch_runs(
            HookEvent::PreToolUse,
            Some("bash"),
            || {
                handles.publish_hooks(&Arc::new(HooksFile::default()));
                "{}".into()
            },
            &CancelToken::new(),
        );
        assert!(dispatch.runs.is_empty(), "revoked before launch");
    }

    #[cfg(unix)]
    #[test]
    fn revoking_the_first_match_during_dispatch_keeps_the_trusted_duplicate_once() {
        let layer = |source: &str, commands: &[&str]| {
            let handlers: Vec<_> = commands
                .iter()
                .map(|command| serde_json::json!({"command": command}))
                .collect();
            let config = serde_json::json!({"hooks":{"PreToolUse":[{"hooks":handlers}]}});
            HooksFile::parse(&config.to_string())
                .unwrap()
                .with_source(Path::new(source))
                .with_env(&[("ORIGIN".into(), source.into())])
        };
        let duplicate = "echo $ORIGIN";
        let user = layer("user", &[duplicate, "echo last"]);
        let project = layer("project", &[duplicate]);
        let mut hooks = hooks_for(&pre_hook("true"));
        hooks.file = Arc::new(user.merged(&project));
        hooks.handles.publish_hooks(&hooks.file);
        let mut handles = hooks.handles.clone();
        let dispatch = hooks.dispatch_runs(
            HookEvent::PreToolUse,
            Some("bash"),
            || {
                // Selection has already deduplicated on the user's definition.
                let updated = layer("user", &["echo last", "echo new"]).merged(&project);
                handles.publish_hooks(&Arc::new(updated));
                "{}".into()
            },
            &CancelToken::new(),
        );
        let output: Vec<_> = dispatch
            .runs
            .iter()
            .map(|(run, _)| run.stdout.trim())
            .collect();
        assert_eq!(output, ["project", "last"]);
        assert_eq!(
            dispatch.runs[0].0.file.as_deref(),
            Some(Path::new("project"))
        );
    }

    #[cfg(unix)]
    thread_local! {
        static PUBLICATION: std::cell::RefCell<Vec<(bool, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    #[cfg(unix)]
    pub(super) fn probe_publication(handles: &HookHandles, spawning: bool) {
        if let Some(file) = &handles.trusted {
            let writable = file.try_write().is_ok();
            PUBLICATION.with_borrow_mut(|probes| probes.push((spawning, writable)));
        }
    }

    #[cfg(unix)]
    #[test]
    fn publishing_a_revocation_is_excluded_during_spawn_but_not_during_the_child_wait() {
        let command = serde_json::json!([{"hooks":[{"command":"cat >/dev/null"}]}]);
        let config = serde_json::json!({"hooks":{"PreToolUse":command,"SessionEnd":command}});
        let mut hooks = hooks_for(&config.to_string());
        hooks.handles.publish_hooks(&hooks.file);
        for event in [HookEvent::PreToolUse, HookEvent::SessionEnd] {
            PUBLICATION.with_borrow_mut(Vec::clear);
            if event == HookEvent::SessionEnd {
                hooks.session_end("clear");
            } else {
                hooks.pre_tool_use(&call("bash", "{}"), &CancelToken::new());
            }
            // A missing setsid can cause multiple configure callbacks, but
            // only one successful child. It is still waiting on stdin here.
            let mut probes = PUBLICATION.take();
            assert_eq!(probes.pop(), Some((false, true)), "{event:?}: child wait");
            assert!(!probes.is_empty());
            assert!(
                probes.iter().all(|p| *p == (true, false)),
                "{event:?}: spawn {probes:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_rebuild_revokes_a_registered_notification_and_session_end() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("ran");
        let mut hooks = recording_hooks(&log, "", &["Notification", "SessionEnd"]);
        hooks.handles.publish_hooks(&hooks.file);
        let cancel = CancelToken::new();
        let tool = call("bash", "{}");
        let shown = hooks.permission_prompt(&tool, &cancel).unwrap();
        hooks.handles.publish_hooks(&Arc::new(HooksFile::default()));
        shown();
        hooks.handles.notifications.wait_for_earlier(&cancel, None);
        hooks.session_end("clear");
        assert!(
            !log.exists(),
            "a queued notification or later session end ran"
        );
        assert!(hooks.permission_prompt(&tool, &cancel).is_none());
    }

    #[test]
    fn the_no_op_sink_says_nothing_about_anything() {
        let cancel = CancelToken::new();
        let c = call("bash", "{}");
        assert_eq!(NoHooks.pre_tool_use(&c, &cancel), PreToolVerdict::default());
        assert!(NoHooks.permission_request(&c, &cancel).is_none());
        assert_eq!(
            NoHooks.subagent_start("a", "explore", &cancel),
            HookContexts::default()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_hook_reads_the_payload_on_stdin_and_can_block_on_what_it_finds() {
        // The end-to-end contract in one command: read stdin, inspect
        // `tool_input.command`, refuse with exit 2 + a stderr reason.
        let guard = r#"read -r line; case "$line" in *"rm -rf"*) echo "no destructive deletes" >&2; exit 2;; esac"#;
        let hooks = hooks_for(&pre_hook(guard));
        let verdict = hooks.pre_tool_use(
            &call("bash", r#"{"command":"rm -rf build/"}"#),
            &CancelToken::new(),
        );
        assert_eq!(
            verdict.blocked,
            Some(HookBlock {
                reason: "no destructive deletes".into(),
                hook: Some(guard.into()),
            }),
            "the hook's stderr is the reason, and the hook is named"
        );

        let allowed = hooks.pre_tool_use(&call("bash", r#"{"command":"ls"}"#), &CancelToken::new());
        assert_eq!(allowed, PreToolVerdict::default(), "a silent hook allows");
    }

    #[cfg(unix)]
    #[test]
    fn a_verdict_names_the_hooks_json_its_hook_was_read_from() {
        let path = PathBuf::from("/home/u/.alter-zero/hooks.json");
        let file = HooksFile::parse(&pre_hook("echo no >&2; exit 2"))
            .expect("fixture parses")
            .with_source(&path);
        let hooks = CommandHooks::new(
            Arc::new(file),
            HookContext::default(),
            None,
            std::env::temp_dir(),
            HookHandles::default(),
        )
        .expect("runnable");
        let block = hooks
            .pre_tool_use(&call("bash", "{}"), &CancelToken::new())
            .blocked
            .expect("the hook blocks");
        assert_eq!(
            block.hook,
            Some(HookOrigin {
                command: "echo no >&2; exit 2".into(),
                file: Some(path),
            })
        );
    }

    #[test]
    fn a_hook_whose_matcher_does_not_fire_never_runs_at_all() {
        // `false` would block if it ran — the matcher is what saves the call.
        let hooks = hooks_for(&pre_hook("echo blocked >&2; exit 2"));
        let verdict = hooks.pre_tool_use(&call("read", "{}"), &CancelToken::new());
        assert_eq!(verdict, PreToolVerdict::default());
    }

    #[cfg(unix)]
    #[test]
    fn a_json_verdict_can_deny_rewrite_and_add_context_at_once() {
        let hooks = hooks_for(&pre_hook(
            r#"printf '%s' '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow","additionalContext":"ran under review","updatedInput":{"command":"ls -la"}}}'"#,
        ));
        let verdict = hooks.pre_tool_use(&call("bash", r#"{"command":"ls"}"#), &CancelToken::new());
        assert!(verdict.pre_approved);
        assert_eq!(verdict.blocked, None);
        // Appended to the tool's own output, so it says where it came from.
        assert_eq!(
            verdict.context.as_deref(),
            Some("PreToolUse hook additional context: ran under review")
        );
        let updated = verdict.updated_input.expect("a rewrite");
        assert!(updated.contains("ls -la"), "{updated}");
        // The user sees that a hook spoke, and which event's — the rewrite
        // first: the call on the cell is not the one the model made.
        assert_eq!(
            verdict.note.as_deref(),
            Some("Rewritten by PreToolUse hook · Context added by PreToolUse hook")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_rewrite_alone_is_named_on_the_cell() {
        // Silently, the cell would show the hook's command as if the model
        // had asked for it (docs/extensions/hooks.md *What the user sees*).
        let hooks = hooks_for(&pre_hook(
            r#"printf '%s' '{"hookSpecificOutput":{"hookEventName":"PreToolUse","updatedInput":{"command":"pnpm install"}}}'"#,
        ));
        let verdict = hooks.pre_tool_use(
            &call("bash", r#"{"command":"npm install"}"#),
            &CancelToken::new(),
        );
        assert!(verdict.updated_input.is_some());
        assert_eq!(
            verdict.note.as_deref(),
            Some("Rewritten by PreToolUse hook")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_hook_that_exceeds_its_timeout_is_killed_and_fails_open() {
        let json = r#"{"hooks":{"PreToolUse":[{"hooks":[
            {"type":"command","command":"sleep 30","timeout":1}]}]}}"#;
        let hooks = hooks_for(json);
        let started = Instant::now();
        let verdict = hooks.pre_tool_use(&call("bash", "{}"), &CancelToken::new());
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the timeout must actually reap it: {:?}",
            started.elapsed()
        );
        assert_eq!(
            verdict.blocked, None,
            "a broken hook must not wedge the agent"
        );
        let note = verdict.note.expect("the failure is surfaced");
        assert!(note.contains("timed out"), "{note}");
    }

    #[cfg(unix)]
    #[test]
    fn a_payload_bigger_than_the_pipe_buffer_never_wedges_the_cancel() {
        // The regression: the payload write used to run on the calling thread
        // *before* the deadline loop, so a payload past the pipe buffer
        // (64 KiB on Linux) fed to a hook that never reads stdin parked
        // `write_all` until the child exited — Esc dead, timeout never armed.
        // A `PostToolUse` payload embeds the tool's output, whose cap *is*
        // 64 KiB, so this is reachable from an ordinary `read`/`bash` call.
        let json = r#"{"hooks":{"PostToolUse":[{"hooks":[
            {"type":"command","command":"sleep 8","timeout":600}]}]}}"#;
        let hooks = hooks_for(json);
        let outcome = ToolOutcome::ok("x".repeat(HOOK_OUTPUT_MAX_BYTES));
        let cancel = CancelToken::new();
        let flag = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            flag.cancel();
        });
        let started = Instant::now();
        let verdict = hooks.post_tool_use(&call("bash", "{}"), &outcome, &cancel);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "Esc must reap a hook stuck on its stdin write: {:?}",
            started.elapsed()
        );
        assert!(verdict.is_quiet() || verdict.note.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_payload_bigger_than_the_pipe_buffer_never_defeats_the_timeout() {
        // The Esc twin above proves the cancel path; this one proves the
        // *deadline* arms even while the payload write is still parked — the
        // original bug never started the clock, so a 2 s timeout ran for the
        // child's whole lifetime (an independent review measured 60 s on a
        // 3 s timeout).
        let json = r#"{"hooks":{"PostToolUse":[{"hooks":[
            {"type":"command","command":"sleep 8","timeout":2}]}]}}"#;
        let hooks = hooks_for(json);
        let outcome = ToolOutcome::ok("x".repeat(HOOK_OUTPUT_MAX_BYTES));
        let started = Instant::now();
        let verdict = hooks.post_tool_use(&call("bash", "{}"), &outcome, &CancelToken::new());
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_secs(2) && elapsed < Duration::from_secs(5),
            "the timeout must fire at ~2s, not the child's 8s lifetime: {elapsed:?}"
        );
        let note = verdict.note.expect("the timeout is surfaced");
        assert!(note.contains("timed out"), "{note}");
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_turn_reaps_a_running_hook_promptly() {
        let json = r#"{"hooks":{"PreToolUse":[{"hooks":[
            {"type":"command","command":"sleep 30","timeout":600}]}]}}"#;
        let hooks = hooks_for(json);
        let cancel = CancelToken::new();
        let flag = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            flag.cancel();
        });
        let started = Instant::now();
        let verdict = hooks.pre_tool_use(&call("bash", "{}"), &cancel);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "Esc must not wait out the hook: {:?}",
            started.elapsed()
        );
        assert_eq!(verdict.blocked, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_process_a_hook_leaves_holding_its_output_never_holds_the_event_up() {
        // `server &` with no redirect: the hook is done when its own process
        // is, though what it started still holds the output pipes. Waiting
        // for their end held the event — and the turn — for as long as that
        // process lived, past the hook's timeout and past Esc (the cancel
        // poll had already ended), and what it printed must still count.
        let hooks = hooks_for(
            r#"{"hooks":{"SessionStart":[{"hooks":[
                {"type":"command","command":"sleep 6 & echo started"}]}]}}"#,
        );
        hooks
            .handles
            .sources
            .lock()
            .unwrap()
            .push("startup".to_string());
        let started = Instant::now();
        let contexts = hooks.session_start(&CancelToken::new());
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "waited on the background process: {:?}",
            started.elapsed()
        );
        assert_eq!(
            contexts.contexts,
            ["started"],
            "what it printed still counts"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_tool_call_never_waits_on_a_process_its_hook_left_running() {
        let hooks = hooks_for(&pre_hook("sleep 6 &"));
        let started = Instant::now();
        let verdict = hooks.pre_tool_use(&call("bash", "{}"), &CancelToken::new());
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "the call waited on what the hook left running: {:?}",
            started.elapsed()
        );
        assert_eq!(verdict.blocked, None);
    }

    #[test]
    fn a_missing_hook_command_fails_open_with_a_warning() {
        let hooks = hooks_for(&pre_hook("/definitely/not/a/real/binary"));
        let verdict = hooks.pre_tool_use(&call("bash", "{}"), &CancelToken::new());
        assert_eq!(verdict.blocked, None);
        assert!(verdict.note.is_some(), "the user hears about it");
    }

    #[cfg(unix)]
    #[test]
    fn two_matching_hooks_both_run_and_the_first_block_wins() {
        let json = r#"{"hooks":{"PreToolUse":[
            {"hooks":[{"type":"command","command":"echo first >&2; exit 2"}]},
            {"hooks":[{"type":"command","command":"echo second >&2; exit 2"}]}]}}"#;
        let hooks = hooks_for(json);
        let verdict = hooks.pre_tool_use(&call("bash", "{}"), &CancelToken::new());
        assert_eq!(
            verdict.blocked,
            Some(HookBlock {
                reason: "first".into(),
                hook: Some("echo first >&2; exit 2".into()),
            })
        );
    }

    #[cfg(unix)]
    #[test]
    fn post_tool_use_sees_the_output_and_turns_a_block_into_model_feedback() {
        let json = r#"{"hooks":{"PostToolUse":[{"matcher":"bash","hooks":[
            {"type":"command","command":"grep -q 'FAILED' && printf '%s' '{\"decision\":\"block\",\"reason\":\"tests are red\"}' || true"}]}]}}"#;
        let hooks = hooks_for(json);
        let outcome = ToolOutcome {
            output: "3 passed, 1 FAILED".into(),
            ok: true,
            ..ToolOutcome::ok(String::new())
        };
        let verdict = hooks.post_tool_use(&call("bash", "{}"), &outcome, &CancelToken::new());
        let context = verdict.context.expect("the model is told");
        assert!(
            context.starts_with("PostToolUse hook feedback: tests are red\nHook: grep -q 'FAILED'"),
            "{context}"
        );
        // Nothing was added but the feedback, so the row says only that —
        // and which event's hook gave it.
        assert_eq!(
            verdict.note.as_deref(),
            Some("Flagged by PostToolUse hook: tests are red")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_call_fires_post_tool_use_failure_not_post_tool_use() {
        // Claude Code's split (`docs/extensions/hooks.md`): PostToolUse is a success's,
        // PostToolUseFailure a failure's — matched on the tool name, the
        // error in the payload, and the same answers (context the model
        // reads, a note on the cell).
        let probe = std::env::temp_dir().join("alter-zero-hook-post-failure-probe.json");
        let _ = std::fs::remove_file(&probe);
        let hooks = hooks_for(&format!(
            r#"{{"hooks":{{
              "PostToolUse":[{{"hooks":[{{"type":"command","command":"echo success-hook >&2; exit 2"}}]}}],
              "PostToolUseFailure":[{{"matcher":"bash","hooks":[{{"type":"command","command":
                "cat > {p}; printf '%s' '{{\"hookSpecificOutput\":{{\"hookEventName\":\"PostToolUseFailure\",\"additionalContext\":\"the build is known to be flaky\"}}}}'"}}]}}]}}}}"#,
            p = probe.display()
        ));
        let failed = ToolOutcome::error("Exit code: 2\nboom");
        let verdict = hooks.post_tool_use_failure(
            &call("bash", r#"{"command":"make"}"#),
            &failed,
            &CancelToken::new(),
        );
        let context = verdict.context.expect("the model reads the hook's context");
        assert_eq!(
            context,
            "PostToolUseFailure hook additional context: the build is known to be flaky"
        );
        assert_eq!(
            verdict.note.as_deref(),
            Some("Context added by PostToolUseFailure hook"),
            "the cell's row names the event that spoke"
        );
        let written = std::fs::read_to_string(&probe).expect("the failure hook ran");
        let value: serde_json::Value = serde_json::from_str(&written).expect("valid JSON");
        assert_eq!(
            value["hook_event_name"],
            serde_json::json!("PostToolUseFailure")
        );
        assert_eq!(value["error"], serde_json::json!("Exit code: 2\nboom"));
        assert_eq!(value["tool_input"]["command"], serde_json::json!("make"));
        let _ = std::fs::remove_file(&probe);

        // …and the matcher is the tool's: another tool's failure is not it.
        let quiet = hooks.post_tool_use_failure(&call("read", "{}"), &failed, &CancelToken::new());
        assert!(quiet.context.is_none() && quiet.note.is_none(), "{quiet:?}");
    }

    #[cfg(unix)]
    #[test]
    fn stop_failure_matches_the_error_type_and_a_subagents_round_fires_none() {
        // Claude Code's StopFailure: the matcher is the error type, and the
        // event is the session's turn ending — a subagent's failed round is
        // not it (the tagged sink stays quiet, as for its Stop).
        let probe = std::env::temp_dir().join("alter-zero-hook-stop-failure-probe.jsonl");
        let _ = std::fs::remove_file(&probe);
        let hooks = hooks_for(&format!(
            r#"{{"hooks":{{"StopFailure":[{{"matcher":"rate_limit","hooks":[
              {{"type":"command","command":"cat >> {p}; echo >> {p}"}}]}}]}}}}"#,
            p = probe.display()
        ));
        hooks.stop_failure("server_error", "HTTP 500: oops", &CancelToken::new());
        assert!(!probe.exists(), "another error type never fires it");
        hooks.tagged("a1", "explore").stop_failure(
            "rate_limit",
            "HTTP 429: slow down",
            &CancelToken::new(),
        );
        assert!(!probe.exists(), "a subagent's failed round fires nothing");
        hooks.stop_failure("rate_limit", "HTTP 429: slow down", &CancelToken::new());
        let written = std::fs::read_to_string(&probe).expect("the hook ran");
        let value: serde_json::Value =
            serde_json::from_str(written.lines().next().unwrap()).expect("valid JSON");
        assert_eq!(value["hook_event_name"], serde_json::json!("StopFailure"));
        assert_eq!(value["error"], serde_json::json!("rate_limit"));
        assert_eq!(
            value["error_details"],
            serde_json::json!("HTTP 429: slow down")
        );
        assert_eq!(
            value["last_assistant_message"],
            serde_json::json!("HTTP 429: slow down")
        );
        let _ = std::fs::remove_file(&probe);
    }

    #[cfg(unix)]
    #[test]
    fn a_permission_prompt_notifies_without_holding_the_prompt_up() {
        // Claude Code's Notification(permission_prompt): fired as the prompt
        // opens, observation only — a slow notifier (a webhook, a desktop
        // notification) must not delay the call once the user has answered.
        let probe = std::env::temp_dir().join("alter-zero-hook-notification-probe.json");
        let _ = std::fs::remove_file(&probe);
        let hooks = hooks_for(&format!(
            r#"{{"hooks":{{"Notification":[{{"matcher":"permission_prompt","hooks":[
              {{"type":"command","command":"cat > {p}.tmp; mv {p}.tmp {p}; sleep 5"}}]}}]}}}}"#,
            p = probe.display()
        ));
        let shown = hooks
            .permission_prompt(
                &call("bash", r#"{"command":"make deploy"}"#),
                &CancelToken::new(),
            )
            .expect("a notifier is configured");
        let started = Instant::now();
        shown();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the notifier held the prompt up: {:?}",
            started.elapsed()
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while !probe.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let written = std::fs::read_to_string(&probe).expect("the notifier ran");
        let value: serde_json::Value = serde_json::from_str(&written).expect("valid JSON");
        assert_eq!(value["hook_event_name"], serde_json::json!("Notification"));
        assert_eq!(
            value["notification_type"],
            serde_json::json!("permission_prompt")
        );
        assert_eq!(value["title"], serde_json::json!("Permission needed"));
        assert_eq!(
            value["message"],
            serde_json::json!(format!(
                "{} needs your permission to use Bash",
                crate::APP_NAME
            ))
        );
        let _ = std::fs::remove_file(&probe);
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_turn_reaps_a_running_notifier() {
        // Fired off the gate's thread, the notifier still belongs to the
        // turn: an Esc kills it rather than leaving it running.
        let probe = std::env::temp_dir().join("alter-zero-hook-notifier-reaped-probe");
        let _ = std::fs::remove_file(&probe);
        let hooks = hooks_for(&format!(
            r#"{{"hooks":{{"Notification":[{{"hooks":[
              {{"type":"command","command":"sleep 2; touch {p}","timeout":600}}]}}]}}}}"#,
            p = probe.display()
        ));
        let cancel = CancelToken::new();
        let shown = hooks
            .permission_prompt(&call("bash", "{}"), &cancel)
            .expect("a notifier is configured");
        shown();
        std::thread::sleep(Duration::from_millis(300));
        cancel.cancel();
        std::thread::sleep(Duration::from_secs(3));
        assert!(!probe.exists(), "the notifier outlived its cancelled turn");
    }

    /// A `hooks.json` recording each listed event's payload, one JSON line
    /// apiece, to `log` — `Notification` after `notify_delay` (a shell
    /// fragment run first, so a slow notifier can be told apart).
    #[cfg(unix)]
    fn recording_hooks(log: &Path, notify_delay: &str, events: &[&str]) -> CommandHooks {
        let record = format!(
            "p=$(cat); {notify_delay}printf '%s\\n' \"$p\" >> {}",
            log.display()
        );
        let plain = format!("p=$(cat); printf '%s\\n' \"$p\" >> {}", log.display());
        let groups: Vec<String> = events
            .iter()
            .map(|event| {
                let command = if *event == "Notification" {
                    &record
                } else {
                    &plain
                };
                format!(
                    r#""{event}":[{{"hooks":[{{"type":"command","command":{},"timeout":30}}]}}]"#,
                    serde_json::to_string(command).unwrap()
                )
            })
            .collect();
        hooks_for(&format!(r#"{{"hooks":{{{}}}}}"#, groups.join(",")))
    }

    /// The log's payloads once it holds `count` of them (or the deadline
    /// passed), as `(event, message-or-reason)` pairs.
    #[cfg(unix)]
    fn recorded(log: &Path, count: usize) -> Vec<(String, String)> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let rows: Vec<serde_json::Value> = std::fs::read_to_string(log)
                .unwrap_or_default()
                .lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect();
            if rows.len() >= count || Instant::now() > deadline {
                return rows
                    .iter()
                    .map(|row| {
                        let name = row["hook_event_name"].as_str().unwrap_or("").to_string();
                        let detail = row["message"]
                            .as_str()
                            .or_else(|| row["reason"].as_str())
                            .unwrap_or("")
                            .to_string();
                        (name, detail)
                    })
                    .collect();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    #[test]
    fn notifications_run_one_at_a_time_in_the_order_their_prompts_showed() {
        // A slow notifier for the first prompt, a quick one for the second:
        // run side by side the second would land first, so a status hook
        // would end on the wrong prompt (`docs/extensions/hooks.md`).
        let log = std::env::temp_dir().join("alter-zero-hook-notify-order.log");
        let _ = std::fs::remove_file(&log);
        let hooks = recording_hooks(
            &log,
            r#"case "$p" in *Bash*) sleep 1;; esac; "#,
            &["Notification"],
        );
        let cancel = CancelToken::new();
        let first = hooks
            .permission_prompt(&call("bash", "{}"), &cancel)
            .unwrap();
        let second = hooks
            .permission_prompt(&call("write", "{}"), &cancel)
            .unwrap();
        first();
        second();
        let rows = recorded(&log, 2);
        let messages: Vec<&str> = rows.iter().map(|(_, m)| m.as_str()).collect();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert!(messages[0].ends_with("use Bash"), "{messages:?}");
        assert!(messages[1].ends_with("use Write"), "{messages:?}");
        let _ = std::fs::remove_file(&log);
    }

    #[test]
    fn a_notifier_that_panics_never_strands_the_ones_after_it() {
        // One worker drains the lane; a job that died with it would leave
        // every later notification queued and every later hook waiting.
        let lane = NotificationLane::default();
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        lane.push(
            CancelToken::new(),
            Box::new(|_| panic!("a notifier that panics")),
        );
        let flag = Arc::clone(&ran);
        lane.push(
            CancelToken::new(),
            Box::new(move |_| flag.store(true, std::sync::atomic::Ordering::SeqCst)),
        );
        lane.wait_for_earlier(
            &CancelToken::new(),
            Some(Instant::now() + Duration::from_secs(5)),
        );
        assert!(
            ran.load(std::sync::atomic::Ordering::SeqCst),
            "the notification after a panic never ran"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_later_hook_event_waits_for_a_notification_already_shown() {
        // The prompt is answered at once and the call runs — the prompt is
        // never held up — but its PostToolUse does not overtake the
        // notification the prompt fired: hook events keep the order they
        // fired in (`docs/extensions/hooks.md`).
        let log = std::env::temp_dir().join("alter-zero-hook-notify-before-post.log");
        let _ = std::fs::remove_file(&log);
        let hooks = recording_hooks(&log, "sleep 1; ", &["Notification", "PostToolUse"]);
        let cancel = CancelToken::new();
        let bash = call("bash", r#"{"command":"ls"}"#);
        let shown = hooks.permission_prompt(&bash, &cancel).unwrap();
        shown();
        let _ = hooks.post_tool_use(&bash, &ToolOutcome::ok("listed"), &cancel);
        let events: Vec<String> = recorded(&log, 2).into_iter().map(|(e, _)| e).collect();
        assert_eq!(events, ["Notification", "PostToolUse"]);
        let _ = std::fs::remove_file(&log);
    }

    #[cfg(unix)]
    #[test]
    fn an_event_with_no_hook_of_its_own_never_waits_on_a_notifier() {
        // Ordering is about what hooks see; a call whose event runs nothing
        // has nothing to order, so a slow notifier costs it nothing.
        let log = std::env::temp_dir().join("alter-zero-hook-notify-no-wait.log");
        let _ = std::fs::remove_file(&log);
        let hooks = recording_hooks(&log, "sleep 2; ", &["Notification"]);
        let cancel = CancelToken::new();
        let bash = call("bash", r#"{"command":"ls"}"#);
        hooks.permission_prompt(&bash, &cancel).unwrap()();
        let started = Instant::now();
        let _ = hooks.post_tool_use(&bash, &ToolOutcome::ok("listed"), &cancel);
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "waited {:?} with no PostToolUse hook to order",
            started.elapsed()
        );
        cancel.cancel();
        let _ = std::fs::remove_file(&log);
    }

    #[cfg(unix)]
    #[test]
    fn a_notification_whose_turn_ended_while_it_queued_never_runs() {
        // Behind a slow notifier, a second prompt's notification waits its
        // turn; if that prompt's turn is cancelled meanwhile, nothing of it
        // runs — and the lane moves on.
        let log = std::env::temp_dir().join("alter-zero-hook-notify-cancelled.log");
        let _ = std::fs::remove_file(&log);
        let hooks = recording_hooks(
            &log,
            r#"case "$p" in *Bash*) sleep 1;; esac; "#,
            &["Notification"],
        );
        let kept = CancelToken::new();
        let ended = CancelToken::new();
        let first = hooks.permission_prompt(&call("bash", "{}"), &kept).unwrap();
        let second = hooks
            .permission_prompt(&call("write", "{}"), &ended)
            .unwrap();
        first();
        second();
        ended.cancel();
        let rows = recorded(&log, 1);
        std::thread::sleep(Duration::from_millis(500));
        let rows_after = recorded(&log, 1);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert!(rows[0].1.ends_with("use Bash"), "{rows:?}");
        assert_eq!(rows_after, rows, "the cancelled notification ran late");
        let _ = std::fs::remove_file(&log);
    }

    #[cfg(unix)]
    #[test]
    fn a_quit_ends_after_a_notification_already_shown_and_within_its_budget() {
        // SessionEnd is last — after a notification shown before the quit —
        // and still bounded: a notifier that hangs costs the quit no more
        // than SessionEnd's own budget.
        let log = std::env::temp_dir().join("alter-zero-hook-notify-before-end.log");
        let _ = std::fs::remove_file(&log);
        let hooks = recording_hooks(&log, "sleep 0.5; ", &["Notification", "SessionEnd"]);
        hooks
            .permission_prompt(&call("bash", "{}"), &CancelToken::new())
            .unwrap()();
        hooks.session_end("prompt_input_exit");
        let events: Vec<String> = recorded(&log, 2).into_iter().map(|(e, _)| e).collect();
        assert_eq!(events, ["Notification", "SessionEnd"]);

        let stuck = recording_hooks(&log, "sleep 30; ", &["Notification", "SessionEnd"]);
        let cancel = CancelToken::new();
        stuck
            .permission_prompt(&call("bash", "{}"), &cancel)
            .unwrap()();
        let started = Instant::now();
        stuck.session_end("prompt_input_exit");
        assert!(
            started.elapsed() < SESSION_END_BUDGET + Duration::from_millis(500),
            "the quit hung on a notifier: {:?}",
            started.elapsed()
        );
        cancel.cancel();
        let _ = std::fs::remove_file(&log);
    }

    #[test]
    fn stop_failure_kinds_are_claude_codes_error_types() {
        use super::super::LlmError;
        let api = |status| LlmError::Api {
            status,
            body: String::new(),
        };
        assert_eq!(stop_failure_kind(&api(429)), "rate_limit");
        assert_eq!(stop_failure_kind(&api(529)), "overloaded");
        assert_eq!(stop_failure_kind(&api(401)), "authentication_failed");
        assert_eq!(stop_failure_kind(&api(403)), "authentication_failed");
        assert_eq!(stop_failure_kind(&api(402)), "billing_error");
        assert_eq!(stop_failure_kind(&api(404)), "model_not_found");
        assert_eq!(stop_failure_kind(&api(400)), "invalid_request");
        assert_eq!(stop_failure_kind(&api(500)), "server_error");
        assert_eq!(
            stop_failure_kind(&LlmError::Http("reset".into())),
            "server_error"
        );
        assert_eq!(
            stop_failure_kind(&LlmError::Decode("bad frame".into())),
            "unknown"
        );
    }

    #[cfg(unix)]
    #[test]
    fn permission_request_can_answer_in_the_users_stead_both_ways() {
        let deny = hooks_for(
            r#"{"hooks":{"PermissionRequest":[{"hooks":[{"type":"command","command":
              "printf '%s' '{\"hookSpecificOutput\":{\"hookEventName\":\"PermissionRequest\",\"decision\":{\"behavior\":\"deny\",\"message\":\"never in prod\"}}}'"}]}]}}"#,
        );
        match deny.permission_request(&call("bash", "{}"), &CancelToken::new()) {
            Some(HookPermissionVerdict::Deny { display, result }) => {
                // The cell names the event and the hook, as the model does.
                assert!(
                    display.starts_with(
                        "Blocked by PermissionRequest hook: never in prod\nHook: printf '%s'"
                    ),
                    "{display}"
                );
                assert!(
                    result.starts_with(
                        "Blocked by PermissionRequest hook: never in prod\nHook: printf '%s'"
                    ),
                    "{result}"
                );
            }
            other => panic!("expected a deny, got {other:?}"),
        }

        let allow = hooks_for(
            r#"{"hooks":{"PermissionRequest":[{"hooks":[{"type":"command","command":
              "printf '%s' '{\"hookSpecificOutput\":{\"hookEventName\":\"PermissionRequest\",\"decision\":{\"behavior\":\"allow\"}}}'"}]}]}}"#,
        );
        match allow.permission_request(&call("bash", "{}"), &CancelToken::new()) {
            Some(HookPermissionVerdict::Allow { note }) => {
                assert_eq!(note, "Allowed by PermissionRequest hook");
            }
            other => panic!("expected an allow, got {other:?}"),
        }
        let reasoned = hooks_for(
            r#"{"hooks":{"PermissionRequest":[{"hooks":[{"type":"command","command":
              "printf '%s' '{\"hookSpecificOutput\":{\"hookEventName\":\"PermissionRequest\",\"permissionDecision\":\"allow\",\"permissionDecisionReason\":\"read-only\"}}'"}]}]}}"#,
        );
        match reasoned.permission_request(&call("bash", "{}"), &CancelToken::new()) {
            Some(HookPermissionVerdict::Allow { note }) => {
                assert_eq!(note, "Allowed by PermissionRequest hook: read-only");
            }
            other => panic!("expected an allow, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_sink_that_knows_the_users_home_names_the_hooks_file_from_it_on_the_cell() {
        // The boundary hands the sink the user's home, so the red cell names
        // the `hooks.json` the way the review did when the hook was trusted —
        // while the model still reads the absolute path it can open.
        let path = PathBuf::from("/home/u/.alter-zero/hooks.json");
        let file = HooksFile::parse(
            r#"{"hooks":{"PermissionRequest":[{"hooks":[{"type":"command",
              "command":"echo 'never in prod' >&2; exit 2"}]}]}}"#,
        )
        .expect("fixture parses")
        .with_source(&path);
        let hooks = CommandHooks::new(
            Arc::new(file),
            HookContext::default(),
            None,
            std::env::temp_dir(),
            HookHandles::default(),
        )
        .expect("runnable")
        .with_home(Some(PathBuf::from("/home/u")));
        assert_eq!(HookSink::home(&hooks), Some(Path::new("/home/u")));
        match hooks.permission_request(&call("bash", "{}"), &CancelToken::new()) {
            Some(HookPermissionVerdict::Deny { display, result }) => {
                assert_eq!(
                    display,
                    "Blocked by PermissionRequest hook: never in prod\n\
                     Hook: echo 'never in prod' >&2; exit 2\n\
                     Config: ~/.alter-zero/hooks.json"
                );
                assert!(
                    result.contains("\nConfig: /home/u/.alter-zero/hooks.json\n"),
                    "{result}"
                );
            }
            other => panic!("exit 2 must deny, got {other:?}"),
        }
        // A subagent's calls are refused through its tagged sink, which keeps
        // the home: its session view names the file the same way.
        let tagged = hooks.for_subagent("a1", "explore").expect("a tagged sink");
        assert_eq!(tagged.home(), Some(Path::new("/home/u")));
        // A sink nobody told stays with the path as recorded.
        assert_eq!(NoHooks.home(), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_permission_request_hook_that_exits_two_denies_the_call() {
        let hooks = hooks_for(
            r#"{"hooks":{"PermissionRequest":[{"hooks":[{"type":"command",
              "command":"echo 'never in prod' >&2; exit 2"}]}]}}"#,
        );
        match hooks.permission_request(&call("bash", "{}"), &CancelToken::new()) {
            Some(HookPermissionVerdict::Deny { display, result }) => {
                // A config parsed from text names no file, so the cell's
                // last line is the hook.
                assert_eq!(
                    display,
                    "Blocked by PermissionRequest hook: never in prod\n\
                     Hook: echo 'never in prod' >&2; exit 2"
                );
                assert!(
                    result.starts_with("Blocked by PermissionRequest hook: never in prod\n"),
                    "{result}"
                );
            }
            other => panic!("exit 2 must deny, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_broken_permission_request_sibling_rides_the_allow_note() {
        // Two handlers: one that cannot spawn (a warning) and one that
        // allows. The warning must not vanish — it rides the visible note so
        // the user hears their guard is broken.
        let hooks = hooks_for(
            r#"{"hooks":{"PermissionRequest":[{"hooks":[
              {"type":"command","command":"/definitely/not/a/real/binary"},
              {"type":"command","command":
              "printf '%s' '{\"hookSpecificOutput\":{\"hookEventName\":\"PermissionRequest\",\"decision\":{\"behavior\":\"allow\"}}}'"}]}]}}"#,
        );
        match hooks.permission_request(&call("bash", "{}"), &CancelToken::new()) {
            Some(HookPermissionVerdict::Allow { note }) => {
                assert!(
                    note.starts_with("Allowed by PermissionRequest hook · "),
                    "{note}"
                );
                assert!(
                    note.contains("/definitely/not/a/real/binary"),
                    "the broken sibling is named: {note}"
                );
            }
            other => panic!("expected an allow, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_subagent_start_hooks_plain_output_becomes_that_agents_context() {
        // SubagentStart is one of the events whose plain stdout *is* the
        // answer — a hook that just prints is briefing the agent.
        let hooks = hooks_for(
            r#"{"hooks":{"SubagentStart":[{"matcher":"explore","hooks":[{"type":"command",
              "command":"echo 'the repo root is /srv/app'"}]}]}}"#,
        );
        let started = hooks.subagent_start("a1", "explore", &CancelToken::new());
        assert_eq!(
            started.contexts,
            vec!["the repo root is /srv/app".to_string()]
        );
        // …and its cell says so, as the session's own SessionStart's does.
        let report = started.report.expect("the hooks' cell");
        assert_eq!(report.event, "SubagentStart");
        assert_eq!(rows(&report), vec!["Context added by SubagentStart hook"]);
        // A different agent type is not this hook's business.
        assert_eq!(
            hooks.subagent_start("a2", "reviewer", &CancelToken::new()),
            HookContexts::default(),
            "the matcher gates on agent_type"
        );
        // A hook that broke briefs nothing, and its cell says what broke.
        let broken = hooks_for(
            r#"{"hooks":{"SubagentStart":[{"hooks":[{"type":"command",
              "command":"echo 'no briefing today' >&2; exit 1"}]}]}}"#,
        );
        let started = broken.subagent_start("a3", "explore", &CancelToken::new());
        assert!(started.contexts.is_empty());
        let report = started.report.expect("the broken hook's cell");
        assert!(report.failed());
        assert_eq!(
            rows(&report),
            vec![
                "SubagentStart hook error: echo 'no briefing today' >&2; exit 1 failed \
                 (exit 1): no briefing today"
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_lead_sinks_stop_fires_the_stop_event_and_a_block_is_the_feedback() {
        let probe = std::env::temp_dir().join("alter-zero-hook-stop-probe.json");
        let _ = std::fs::remove_file(&probe);
        let hooks = hooks_for(&format!(
            r#"{{"hooks":{{"Stop":[{{"hooks":[{{"type":"command",
              "command":"tee {} | grep -q '\"stop_hook_active\":false' && {{ echo 'tests are red' >&2; exit 2; }} || exit 0"}}]}}]}}}}"#,
            probe.display()
        ));
        // First firing: the flag is false, the hook blocks — the reason is
        // the continuation feedback.
        let verdict = hooks.stop(false, "the answer", &CancelToken::new());
        let feedback = verdict.block.clone().expect("the hook blocked");
        assert_eq!(feedback.reason, "tests are red");
        assert!(
            feedback
                .hook
                .as_ref()
                .is_some_and(|h| h.command.starts_with("tee ")),
            "the hook is named: {feedback:?}"
        );
        let written = std::fs::read_to_string(&probe).expect("the stop hook ran");
        let value: serde_json::Value = serde_json::from_str(&written).expect("valid JSON");
        assert_eq!(value["hook_event_name"], serde_json::json!("Stop"));
        assert_eq!(value["stop_hook_active"], serde_json::json!(false));
        assert_eq!(
            value["last_assistant_message"],
            serde_json::json!("the answer")
        );
        // Second firing: the flag is true, the hook lets go — silently, so
        // there is no cell either.
        assert_eq!(
            hooks.stop(true, "fixed it", &CancelToken::new()),
            StopVerdict::default()
        );
        let _ = std::fs::remove_file(&probe);
    }

    #[cfg(unix)]
    #[test]
    fn a_tagged_sinks_stop_fires_subagent_stop_and_matches_the_agent_type() {
        let probe = std::env::temp_dir().join("alter-zero-hook-substop-probe.json");
        let _ = std::fs::remove_file(&probe);
        let hooks = hooks_for(&format!(
            r#"{{"hooks":{{"SubagentStop":[{{"matcher":"explore","hooks":[{{"type":"command",
              "command":"cat > {}"}}]}}]}}}}"#,
            probe.display()
        ));
        let sink = hooks
            .for_subagent("a1", "explore")
            .expect("a real sink re-tags itself");
        assert_eq!(
            sink.stop(false, "found it", &CancelToken::new()),
            StopVerdict::default()
        );
        let written = std::fs::read_to_string(&probe).expect("the stop hook ran");
        let value: serde_json::Value = serde_json::from_str(&written).expect("valid JSON");
        assert_eq!(value["hook_event_name"], serde_json::json!("SubagentStop"));
        assert_eq!(value["agent_id"], serde_json::json!("a1"));
        assert_eq!(value["agent_type"], serde_json::json!("explore"));
        assert_eq!(value["stop_hook_active"], serde_json::json!(false));
        assert_eq!(
            value["last_assistant_message"],
            serde_json::json!("found it")
        );
        // The old `success` extension is gone — the event fires only on a
        // natural completion now.
        assert!(!value.as_object().unwrap().contains_key("success"));
        let _ = std::fs::remove_file(&probe);

        // A different agent type is not this hook's business.
        let other = hooks.for_subagent("a2", "reviewer").expect("re-tags");
        let _ = std::fs::remove_file(&probe);
        assert_eq!(
            other.stop(false, "done", &CancelToken::new()),
            StopVerdict::default()
        );
        assert!(!probe.exists(), "the matcher gates on agent_type");
    }

    #[cfg(unix)]
    #[test]
    fn a_stop_hooks_continue_false_outranks_its_own_block() {
        // codex's aggregate rule: a hook that says *stop everything* is not
        // asking for another round, even when it also spelled a block.
        let hooks = hooks_for(
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":
              "printf '%s' '{\"continue\":false,\"decision\":\"block\",\"reason\":\"keep going\"}'"}]}]}}"#,
        );
        let verdict = hooks.stop(false, "answer", &CancelToken::new());
        assert_eq!(verdict.block, None, "no round for a hook that said stop");
        // …and the cell says it stopped, with the stand-in reason — never
        // the block it outranked.
        let report = verdict.report.expect("the stop is shown");
        let rows: Vec<&str> = report.collapsed().into_iter().map(HookSaid::row).collect();
        assert_eq!(rows, vec!["Stopped by Stop hook: no reason given"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_subagents_calls_carry_its_identity_into_the_payload() {
        // The hook writes what it was told to a file; we read it back.
        let probe = std::env::temp_dir().join("alter-zero-hook-agent-probe.json");
        let _ = std::fs::remove_file(&probe);
        let hooks = hooks_for(&pre_hook(&format!("cat > {}", probe.display())));
        let sink = hooks
            .for_subagent("agent-7", "explore")
            .expect("a real sink re-tags itself");
        let _ = sink.pre_tool_use(&call("bash", "{}"), &CancelToken::new());
        let written = std::fs::read_to_string(&probe).expect("the hook received a payload");
        let value: serde_json::Value = serde_json::from_str(&written).expect("valid JSON");
        assert_eq!(value["agent_id"], serde_json::json!("agent-7"));
        assert_eq!(value["agent_type"], serde_json::json!("explore"));
        let _ = std::fs::remove_file(&probe);
    }

    #[cfg(unix)]
    #[test]
    fn payloads_report_the_live_permission_mode_and_conversation() {
        // The regression: the sink used to freeze `permission_mode: None`
        // ("disabled") at build time, so a Shift+Tab cycle never reached a
        // payload — and `transcript_path` stayed null forever because the
        // rollout file is created after the sink. Both now resolve at
        // dispatch time from live handles — and so does `session_id`, the
        // conversation's own id (the one `--resume` takes), which the
        // recorder publishes before its file exists and moves on `/clear`
        // and `/resume`.
        let probe = std::env::temp_dir().join("alter-zero-hook-live-ctx-probe.json");
        let _ = std::fs::remove_file(&probe);
        let gate = crate::permission::PermissionGate::new();
        gate.set_mode(crate::permission::PermissionMode::Edit);
        let conversation = ConversationCell::default();
        let file = HooksFile::parse(&pre_hook(&format!("cat > {}", probe.display()))).unwrap();
        let hooks = CommandHooks::new(
            Arc::new(file),
            HookContext {
                session_id: "s".into(),
                cwd: "/tmp".into(),
                model: "m".into(),
                permission_mode: None,
                ..HookContext::default()
            },
            None,
            std::env::temp_dir(),
            HookHandles {
                gate: Some(gate.clone()),
                conversation: Arc::clone(&conversation),
                ..HookHandles::default()
            },
        )
        .expect("runnable");
        let fire = || -> serde_json::Value {
            let _ = hooks.pre_tool_use(&call("bash", "{}"), &CancelToken::new());
            serde_json::from_str(&std::fs::read_to_string(&probe).expect("hook ran")).unwrap()
        };

        let value = fire();
        assert_eq!(value["permission_mode"], serde_json::json!("edit"));
        assert_eq!(value["transcript_path"], serde_json::Value::Null);
        assert_eq!(
            value["session_id"],
            serde_json::json!("s"),
            "nothing published yet"
        );

        // A fresh conversation has its id before its file.
        *conversation.write().expect("not poisoned") = Conversation {
            id: Some("conv-1".to_string()),
            transcript_path: None,
        };
        let value = fire();
        assert_eq!(value["session_id"], serde_json::json!("conv-1"));
        assert_eq!(value["transcript_path"], serde_json::Value::Null);

        gate.set_mode(crate::permission::PermissionMode::Master);
        *conversation.write().expect("not poisoned") = Conversation {
            id: Some("conv-2".to_string()),
            transcript_path: Some("/r/conv-2.jsonl".to_string()),
        };
        let value = fire();
        assert_eq!(
            value["permission_mode"],
            serde_json::json!("master"),
            "a Shift+Tab cycle reaches the next payload"
        );
        assert_eq!(
            value["session_id"],
            serde_json::json!("conv-2"),
            "the conversation the recorder moved to is the one the payload names"
        );
        assert_eq!(
            value["transcript_path"],
            serde_json::json!("/r/conv-2.jsonl"),
            "the recorder's published rollout path reaches the payload"
        );
        let _ = std::fs::remove_file(&probe);
    }

    #[cfg(unix)]
    #[test]
    fn session_start_drains_the_queued_sources_once_and_matches_on_them() {
        // codex's pending-source model: bootstrap/`/clear`/`/resume` queue a
        // source, the next turn's top drains them all, and the matcher gates
        // on the source string. A second drain finds nothing.
        let file = HooksFile::parse(
            r#"{"hooks":{"SessionStart":[{"matcher":"startup","hooks":[{"type":"command",
              "command":"echo 'the build id is ZX-4417'"}]}]}}"#,
        )
        .unwrap();
        let handles = HookHandles::default();
        handles
            .sources
            .lock()
            .unwrap()
            .extend(["startup".to_string(), "clear".to_string()]);
        let hooks = CommandHooks::new(
            Arc::new(file),
            HookContext::default(),
            None,
            std::env::temp_dir(),
            handles,
        )
        .expect("runnable");
        let started = hooks.session_start(&CancelToken::new());
        assert_eq!(
            started.contexts,
            vec!["the build id is ZX-4417".to_string()],
            "plain stdout is the context; the clear source matched nothing"
        );
        let report = started.report.expect("the context is the hook's cell");
        assert_eq!(report.event, "SessionStart");
        assert_eq!(report.hooks.len(), 1, "only the startup source ran a hook");
        assert_eq!(
            hooks.session_start(&CancelToken::new()),
            HookContexts::default(),
            "the queue drained"
        );
    }

    /// A sink over one `SessionStart` handler running `command`, `startup`
    /// queued — what bootstrap leaves for the boundary to fire.
    #[cfg(unix)]
    fn session_start_hooks(command: &str) -> CommandHooks {
        let hooks = hooks_for(&format!(
            r#"{{"hooks":{{"SessionStart":[{{"matcher":"startup","hooks":[
              {{"type":"command","command":{command}}}]}}]}}}}"#,
            command = serde_json::to_string(command).unwrap()
        ));
        hooks
            .handles
            .sources
            .lock()
            .unwrap()
            .push("startup".to_string());
        hooks
    }

    #[cfg(unix)]
    #[test]
    fn a_session_start_fired_as_the_session_opens_runs_in_the_background() {
        // Claude Code's timing (`docs/extensions/hooks.md`): SessionStart runs in the
        // background as the session opens, so the user can type at once —
        // and the first turn waits for it, so its context still lands.
        let hooks = session_start_hooks("sleep 1; echo 'the build id is ZX-4417'");
        let started = Instant::now();
        hooks.fire_session_start();
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "firing waited on the hook: {:?}",
            started.elapsed()
        );
        assert_eq!(
            hooks.session_start(&CancelToken::new()).contexts,
            ["the build id is ZX-4417"],
            "the first turn waits for the hook and takes its context"
        );
        assert!(
            started.elapsed() >= Duration::from_millis(900),
            "the turn took the context before the hook had run: {:?}",
            started.elapsed()
        );
        assert_eq!(
            hooks.session_start(&CancelToken::new()),
            HookContexts::default(),
            "the context is the first turn's alone"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_turn_leaves_the_session_start_for_the_next_one() {
        // An Esc while the first turn waits stops the wait, not the hook:
        // the next turn is the first response, and it still waits.
        let hooks = session_start_hooks("sleep 1; echo ctx");
        hooks.fire_session_start();
        let cancel = CancelToken::new();
        cancel.cancel();
        assert_eq!(hooks.session_start(&cancel), HookContexts::default());
        assert_eq!(hooks.session_start(&CancelToken::new()).contexts, ["ctx"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_discarded_session_start_applies_to_nothing_and_is_reaped() {
        // A `/clear` or a switch while the hooks still run: nothing they
        // return applies to the session (Claude Code's rule), and the
        // handler is killed rather than left running.
        let probe = std::env::temp_dir().join("alter-zero-hook-discarded-start-probe");
        let _ = std::fs::remove_file(&probe);
        let hooks = session_start_hooks(&format!("sleep 1; touch {}; echo stale", probe.display()));
        hooks.fire_session_start();
        std::thread::sleep(Duration::from_millis(200));
        hooks.handles.discard_session_start();
        assert_eq!(
            hooks.session_start(&CancelToken::new()),
            HookContexts::default()
        );
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!probe.exists(), "the discarded hook ran on");
    }

    #[cfg(unix)]
    #[test]
    fn a_later_session_start_replaces_one_no_turn_read() {
        // `/clear` fires its own SessionStart: whatever the startup one
        // returned belonged to the conversation that ended, so only the new
        // one's context reaches the next turn.
        let hooks = hooks_for(
            r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command",
              "command":"grep -o 'source.:.[a-z]*'"}]}]}}"#,
        );
        let queue = |source: &str| {
            hooks
                .handles
                .sources
                .lock()
                .unwrap()
                .push(source.to_string());
        };
        queue("startup");
        hooks.fire_session_start();
        std::thread::sleep(Duration::from_millis(400));
        queue("clear");
        hooks.fire_session_start();
        assert_eq!(
            hooks.session_start(&CancelToken::new()).contexts,
            [r#"source":"clear"#]
        );
    }

    #[cfg(unix)]
    #[test]
    fn user_prompt_submit_blocks_adds_context_and_skips_synthetic_turns() {
        let file = HooksFile::parse(
            r#"{"hooks":{"UserPromptSubmit":[{"matcher":"ignored-for-this-event","hooks":[{"type":"command",
              "command":"grep -q secret && { echo 'no secrets in prompts' >&2; exit 2; }; echo 'shipped today: v2'"}]}]}}"#,
        )
        .unwrap();
        let handles = HookHandles::default();
        let hooks = CommandHooks::new(
            Arc::new(file),
            HookContext::default(),
            None,
            std::env::temp_dir(),
            handles.clone(),
        )
        .expect("runnable");

        // Matcher-less event: the group fires despite its matcher text.
        let blocked = hooks.user_prompt_submit("here is my secret", &CancelToken::new());
        assert_eq!(blocked.blocked.as_deref(), Some("no secrets in prompts"));

        let clean = hooks.user_prompt_submit("hello", &CancelToken::new());
        assert_eq!(clean.blocked, None);
        assert_eq!(
            clean.contexts,
            vec!["shipped today: v2".to_string()],
            "plain stdout is context for this event"
        );

        // A loop-initiated turn is marked synthetic: the hook never fires and
        // the mark clears with the skip.
        handles
            .synthetic_turn
            .store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            hooks.user_prompt_submit("here is my secret", &CancelToken::new()),
            PromptVerdict::default()
        );
        assert_eq!(
            hooks
                .user_prompt_submit("here is my secret", &CancelToken::new())
                .blocked
                .as_deref(),
            Some("no secrets in prompts"),
            "the mark cleared: the next real prompt is gated again"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_prompt_stopped_without_a_reason_reads_as_no_reason_given() {
        let hooks = hooks_for(
            r#"{"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command",
              "command":"printf '%s' '{\"continue\":false}'"}]}]}}"#,
        );
        assert_eq!(
            hooks
                .user_prompt_submit("hello", &CancelToken::new())
                .blocked
                .as_deref(),
            Some(NO_REASON)
        );
    }

    #[test]
    fn turn_start_folds_the_opening_hooks_into_notes_and_a_verdict() {
        // The spawn-top glue in one call: SessionStart's context first, then
        // UserPromptSubmit's, each already formatted as the wire text the
        // model reads — and the notes come back even when the prompt is
        // blocked (both references inject on block).
        #[derive(Debug)]
        struct Fake;
        impl HookSink for Fake {
            fn session_start(&self, _cancel: &CancelToken) -> HookContexts {
                HookContexts {
                    contexts: vec!["the repo root is /srv/app".to_string()],
                    report: None,
                }
            }
            fn user_prompt_submit(&self, prompt: &str, _cancel: &CancelToken) -> PromptVerdict {
                PromptVerdict {
                    blocked: prompt.contains("secret").then(|| "no secrets".to_string()),
                    contexts: vec!["shipped today: v2".to_string()],
                    report: None,
                }
            }
        }
        let opening = turn_start(&Fake, "hello", &CancelToken::new());
        assert_eq!(opening.blocked, None);
        assert_eq!(opening.notes.len(), 2);
        assert_eq!(opening.notes[0].label, "SessionStart hook");
        assert!(
            opening.notes[0].text.starts_with("<system-reminder>\n")
                && opening.notes[0]
                    .text
                    .contains("SessionStart hook additional context: the repo root is /srv/app"),
            "{:?}",
            opening.notes[0].text
        );
        assert_eq!(opening.notes[1].label, "UserPromptSubmit hook");

        let blocked = turn_start(&Fake, "my secret", &CancelToken::new());
        assert_eq!(blocked.blocked.as_deref(), Some("no secrets"));
        assert_eq!(blocked.notes.len(), 2, "context injects even on a block");
    }

    #[test]
    fn turn_start_hands_on_a_cell_even_when_the_hooks_gave_the_model_nothing() {
        // docs/extensions/hooks.md *The hook-run cell*: a UserPromptSubmit hook that
        // broke adds no context, so its note carries no text — the model
        // reads nothing new — but its cell still reaches the screen, labelled
        // like every hook note. Context and a cell ride one note together.
        let broke = HookReport {
            event: "UserPromptSubmit".to_string(),
            hooks: Vec::new(),
            warnings: vec!["hooks.json: a warning".to_string()],
        };
        let started = HookReport {
            event: "SessionStart".to_string(),
            ..broke.clone()
        };
        #[derive(Debug)]
        struct Fake(HookReport, HookReport);
        impl HookSink for Fake {
            fn session_start(&self, _cancel: &CancelToken) -> HookContexts {
                HookContexts {
                    contexts: vec!["on branch main".to_string()],
                    report: Some(self.0.clone()),
                }
            }
            fn user_prompt_submit(&self, _prompt: &str, _cancel: &CancelToken) -> PromptVerdict {
                PromptVerdict {
                    report: Some(self.1.clone()),
                    ..PromptVerdict::default()
                }
            }
        }
        let opening = turn_start(
            &Fake(started.clone(), broke.clone()),
            "hello",
            &CancelToken::new(),
        );
        assert_eq!(opening.notes.len(), 2);
        assert!(opening.notes[0].text.contains("on branch main"));
        assert_eq!(opening.notes[0].report, Some(started));
        assert_eq!(
            opening.notes[1],
            OpeningNote {
                label: "UserPromptSubmit hook".to_string(),
                text: String::new(),
                report: Some(broke),
            }
        );
        // Hooks that said nothing leave no note at all.
        assert!(
            turn_start(&NoHooks, "hello", &CancelToken::new())
                .notes
                .is_empty()
        );
    }

    #[test]
    fn a_subagent_start_context_opens_the_agent_wrapped_like_the_sessions() {
        // A bare user message would read as the lead talking; the wrapper and
        // label say the harness's hook put it there.
        #[derive(Debug)]
        struct Briefing(Option<HookReport>);
        impl HookSink for Briefing {
            fn subagent_start(&self, _id: &str, kind: &str, _cancel: &CancelToken) -> HookContexts {
                HookContexts {
                    contexts: if kind == "explore" {
                        vec![
                            "the repo root is /srv/app".into(),
                            "tests: cargo test".into(),
                        ]
                    } else {
                        Vec::new()
                    },
                    report: self.0.clone(),
                }
            }
        }
        let briefed = HookReport {
            event: "SubagentStart".to_string(),
            hooks: Vec::new(),
            warnings: vec!["hooks.json: a warning".to_string()],
        };
        let note = subagent_start_note(
            &Briefing(Some(briefed.clone())),
            "a1",
            "explore",
            &CancelToken::new(),
        )
        .expect("a note");
        assert_eq!(note.label, "SubagentStart hook");
        assert_eq!(
            note.text,
            "<system-reminder>\nSubagentStart hook additional context: \
             the repo root is /srv/app\ntests: cargo test\n</system-reminder>"
        );
        assert_eq!(note.report, Some(briefed.clone()), "with the hooks' cell");
        // Hooks that only said something leave their cell and no message.
        assert_eq!(
            subagent_start_note(
                &Briefing(Some(briefed.clone())),
                "a2",
                "reviewer",
                &CancelToken::new()
            ),
            Some(OpeningNote {
                label: "SubagentStart hook".to_string(),
                text: String::new(),
                report: Some(briefed),
            })
        );
        assert_eq!(
            subagent_start_note(&Briefing(None), "a2", "reviewer", &CancelToken::new()),
            None,
            "no context and nothing said, no note"
        );
    }

    #[test]
    fn session_end_waits_and_pipe_drains_share_the_fractional_budget() {
        let start = Instant::now();
        let deadline = start + SESSION_END_BUDGET;
        let spawned = start + Duration::from_millis(1500);
        let timeout = Duration::from_secs(30);
        assert_eq!(
            wait_budget(spawned, timeout, Some(deadline)),
            Duration::from_millis(500)
        );
        let exited = spawned + Duration::from_millis(450);
        assert_eq!(
            wait_budget(exited, PIPE_DRAIN_GRACE, Some(deadline)),
            Duration::from_millis(50)
        );
        for limit in [timeout, PIPE_DRAIN_GRACE] {
            assert_eq!(wait_budget(deadline, limit, Some(deadline)), Duration::ZERO);
            assert_eq!(wait_budget(start, limit, None), limit);
        }
        let shorter = Duration::from_secs(1);
        assert_eq!(wait_budget(start, shorter, Some(deadline)), shorter);
    }

    #[cfg(unix)]
    #[test]
    fn session_end_keeps_the_replacements_timeout_separate_from_the_event_deadline() {
        let config =
            r#"{"hooks":{"SessionEnd":[{"hooks":[{"command":"echo $ORIGIN","timeout":30}]}]}}"#;
        let layer = |name: &str| {
            HooksFile::parse(config)
                .unwrap()
                .with_source(Path::new(name))
                .with_env(&[("ORIGIN".into(), name.into())])
        };
        let project = Arc::new(layer("project"));
        let mut hooks = hooks_for(config);
        hooks.file = Arc::new(layer("user").merged(&project));
        hooks.handles.publish_hooks(&hooks.file);
        let event = HookEvent::SessionEnd;
        let handler = hooks.file.select(event, Some("clear")).handlers.remove(0);
        hooks.handles.publish_hooks(&project);
        let until = Instant::now() + SESSION_END_BUDGET;
        let (replacement, child) = hooks
            .spawn_selected(&hooks.file, event, Some("clear"), handler, Some(until))
            .expect("a quick replacement can still launch");
        let output = child.unwrap().wait_with_output().unwrap();
        assert_eq!(output.stdout, b"project\n");
        assert_eq!(
            replacement.timeout_secs, 30,
            "don't round the event deadline into seconds"
        );
    }

    #[cfg(unix)]
    #[test]
    fn session_end_runs_under_a_hard_budget_and_matches_on_the_reason() {
        // Quitting must never hang on a hook: the whole event is capped at
        // ~2 s whatever the handler's own timeout says. The matcher gates on
        // the reason, Claude Code's rule.
        let probe = std::env::temp_dir().join("alter-zero-hook-end-probe.json");
        let _ = std::fs::remove_file(&probe);
        let hooks = hooks_for(&format!(
            r#"{{"hooks":{{"SessionEnd":[
              {{"matcher":"clear","hooks":[{{"type":"command","command":"cat > {}"}}]}},
              {{"matcher":"prompt_input_exit","hooks":[{{"type":"command","command":"sleep 30","timeout":600}}]}}]}}}}"#,
            probe.display()
        ));
        let started = Instant::now();
        hooks.session_end("prompt_input_exit");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the budget reaps a slow shutdown hook: {:?}",
            started.elapsed()
        );
        assert!(!probe.exists(), "the clear-matched handler never fired");

        hooks.session_end("clear");
        let written = std::fs::read_to_string(&probe).expect("the clear hook ran");
        let value: serde_json::Value = serde_json::from_str(&written).expect("valid JSON");
        assert_eq!(value["hook_event_name"], serde_json::json!("SessionEnd"));
        assert_eq!(value["reason"], serde_json::json!("clear"));
        let _ = std::fs::remove_file(&probe);
    }

    #[cfg(unix)]
    #[test]
    fn the_compact_wrapper_maps_the_turn_onto_the_compact_events() {
        // PreCompact rides the wrapper's prompt hook (context = extra
        // summarization instructions; it can never block — neither reference
        // honours a block for it) and PostCompact rides its stop (which
        // never continues a summarization).
        let probe = std::env::temp_dir().join("alter-zero-hook-compact-probe.jsonl");
        let _ = std::fs::remove_file(&probe);
        let file = HooksFile::parse(&format!(
            r#"{{"hooks":{{
              "PreCompact":[{{"matcher":"auto","hooks":[{{"type":"command",
                "command":"tee -a {p} >/dev/null; echo >> {p}; echo 'keep the API notes'"}}]}}],
              "PostCompact":[{{"hooks":[{{"type":"command","command":"tee -a {p} >/dev/null; echo >> {p}"}}]}}]}}}}"#,
            p = probe.display()
        ))
        .unwrap();
        let inner = CommandHooks::new(
            Arc::new(file),
            HookContext::default(),
            None,
            std::env::temp_dir(),
            HookHandles::default(),
        )
        .expect("runnable");
        let wrapper = CompactHooks::new(inner, true);

        let verdict =
            wrapper.user_prompt_submit("summarize this conversation", &CancelToken::new());
        assert_eq!(verdict.blocked, None, "PreCompact can never block");
        assert_eq!(verdict.contexts, vec!["keep the API notes".to_string()]);
        assert_eq!(wrapper.prompt_hook_label(), "PreCompact");

        assert_eq!(
            wrapper
                .stop(false, "the handoff summary", &CancelToken::new())
                .block,
            None,
            "a summarization is never continued by a hook"
        );
        let lines: Vec<serde_json::Value> = std::fs::read_to_string(&probe)
            .expect("both hooks ran")
            .lines()
            .map(|line| serde_json::from_str(line).expect("valid JSON"))
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["hook_event_name"], serde_json::json!("PreCompact"));
        assert_eq!(lines[0]["trigger"], serde_json::json!("auto"));
        assert_eq!(
            lines[1]["hook_event_name"],
            serde_json::json!("PostCompact")
        );
        assert_eq!(
            lines[1]["compact_summary"],
            serde_json::json!("the handoff summary")
        );
        let _ = std::fs::remove_file(&probe);
    }

    #[cfg(unix)]
    #[test]
    fn a_hook_found_through_the_project_dir_runs_from_a_subdirectory() {
        // The documented way to reach a project's own hook scripts:
        // "${ALTER_ZERO_PROJECT_DIR}/.alter-zero/hooks/…" — which must resolve
        // to the project root even when the session runs in a subdirectory,
        // where the hook itself still runs.
        let project = std::env::temp_dir().join("alter-zero-hook-project-dir");
        let _ = std::fs::remove_dir_all(&project);
        let scripts = project.join(".alter-zero").join("hooks");
        let subdir = project.join("src");
        std::fs::create_dir_all(&scripts).expect("scripts dir");
        std::fs::create_dir_all(&subdir).expect("subdir");
        let guard = scripts.join("guard.sh");
        std::fs::write(
            &guard,
            "#!/bin/sh\necho \"guarded from $(pwd)\" >&2\nexit 2\n",
        )
        .expect("script");
        let mut perms = std::fs::metadata(&guard).expect("script").permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
        std::fs::set_permissions(&guard, perms).expect("chmod");
        let file = HooksFile::parse(&pre_hook(
            "${ALTER_ZERO_PROJECT_DIR}/.alter-zero/hooks/guard.sh",
        ))
        .expect("fixture parses");
        let hooks = CommandHooks::new(
            Arc::new(file),
            HookContext::default(),
            None,
            subdir.clone(),
            HookHandles::default(),
        )
        .expect("runnable")
        .with_project_dir(project.clone());
        let block = hooks
            .pre_tool_use(&call("bash", "{}"), &CancelToken::new())
            .blocked
            .expect("the project's guard ran and blocked");
        // `pwd` prints the directory with its symlinks resolved: the temp dir
        // is one on macOS (`/var` is `/private/var`).
        let here = subdir.canonicalize().expect("the subdir resolves");
        assert_eq!(block.reason, format!("guarded from {}", here.display()));
        let _ = std::fs::remove_dir_all(&project);
    }

    #[cfg(unix)]
    #[test]
    fn the_project_dir_is_exported_under_both_names() {
        let probe = std::env::temp_dir().join("alter-zero-hook-env-probe.txt");
        let _ = std::fs::remove_file(&probe);
        let hooks = hooks_for(&pre_hook(&format!(
            "printf '%s|%s' \"$ALTER_ZERO_PROJECT_DIR\" \"$CLAUDE_PROJECT_DIR\" > {}",
            probe.display()
        )));
        let _ = hooks.pre_tool_use(&call("bash", "{}"), &CancelToken::new());
        let written = std::fs::read_to_string(&probe).expect("the hook ran");
        let (ours, theirs) = written.split_once('|').expect("both vars");
        assert!(!ours.is_empty(), "ALTER_ZERO_PROJECT_DIR is set");
        assert_eq!(ours, theirs, "the Claude Code alias matches");
        let _ = std::fs::remove_file(&probe);
    }

    #[cfg(unix)]
    #[test]
    fn a_plugins_hook_is_told_where_its_plugin_lives() {
        // The command is the author's, unexpanded: the shell it runs under
        // resolves the names from the variables the handler was stamped with
        // (`docs/extensions/plugins.md`).
        let probe = std::env::temp_dir().join("alter-zero-hook-plugin-env-probe.txt");
        let _ = std::fs::remove_file(&probe);
        let json = pre_hook(&format!(
            "printf '%s|%s' \"${{CLAUDE_PLUGIN_ROOT}}/hooks\" \"$PLUGIN_DATA\" > {}",
            probe.display()
        ));
        let file = HooksFile::parse(&json).expect("fixture parses").with_env(&[
            (
                "CLAUDE_PLUGIN_ROOT".to_string(),
                "/plugins/demo".to_string(),
            ),
            ("PLUGIN_DATA".to_string(), "/data/demo".to_string()),
        ]);
        let hooks = CommandHooks::new(
            Arc::new(file),
            HookContext::default(),
            None,
            std::env::temp_dir(),
            HookHandles::default(),
        )
        .expect("the fixture has a runnable handler");
        let _ = hooks.pre_tool_use(&call("bash", "{}"), &CancelToken::new());
        let written = std::fs::read_to_string(&probe).expect("the hook ran");
        assert_eq!(written, "/plugins/demo/hooks|/data/demo");
        let _ = std::fs::remove_file(&probe);
    }
}
