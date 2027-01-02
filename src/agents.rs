//! Subagents — the model's `Agent` tool (`docs/agents/agent-tool.md`).
//!
//! The **pure state** ([`AgentRun`], [`AgentStatus`]) folds a subagent's own
//! [`StreamEvent`] stream into a roster entry: its transcript
//! (`Vec<HistoryItem>` — what the agent session view renders), its live tool
//! queue, its token tally and tool-use count, and its lifecycle status. The
//! **boundary** [`AgentRegistry`] (like [`crate::background::BackgroundRegistry`])
//! is the cloneable handle the event loop and the backend share: it allocates
//! ids, keeps each running subagent's [`CancelToken`] + completion slot +
//! pending chat inputs, and carries the dedicated [`AgentEvent`] channel the
//! subagent threads report on (agents outlive turns, so their events must
//! survive the reply channel's interrupt swaps).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::task::Waker;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedSender;

use crate::app::{
    FinishClock, HistoryItem, Message, Role, StatusVerb, ToolCall, ToolStatus, TurnSummary,
};
use crate::llm::ChatMessage;
use crate::llm::classifier::ClassifierLog;
use crate::stream::{CancelToken, StreamEvent};
use crate::wake::{Armed, Bell, Wakes};

/// The default subagent type when the model omits `subagent_type`.
pub const GENERAL_PURPOSE: &str = "general-purpose";

/// How long a naturally finished agent lingers in the footer roster with its
/// green `◯` before the boundary sweeps it (`main.rs`, the toast-deadline
/// pattern). The same 30s window as a stop, for the same reason: the row is
/// the roster's only evidence the agent ran, and swept in a few seconds it
/// could vanish before the user had read it — mid-group, even before its
/// group cell committed. `x` clears it sooner (`docs/agents/agent-tool.md`).
pub const AGENT_LINGER: Duration = Duration::from_secs(30);

/// How long an agent the user **stopped** (`x` on its roster row) lingers
/// with its red `◯` before the same sweep. Its own constant, not a reuse of
/// [`AGENT_LINGER`]: a stop's countdown must never be restarted or shortened
/// by the group resolving after it (`or_insert` at the arming sites keys off
/// this intent), and a row that vanished on the keypress would leave no
/// evidence of what was stopped — so the stopped agent stays put, and the
/// row's `x` becomes the *clear* that removes it at once
/// (`docs/agents/agent-tool.md`).
pub const AGENT_STOPPED_LINGER: Duration = Duration::from_secs(30);

/// How many **settled** agents stay resumable — their conversations in the
/// registry, their swept roster entries in `App` — so the lead can still send
/// a finished agent a follow-up (`docs/agents/agent-tools.md` *Retention*). The
/// oldest settled one goes first; a running agent never counts.
pub const AGENT_RETAINED_MAX: usize = 16;

/// The most tool calls an `agentoutput` report lists — the newest; the
/// earlier ones are counted on one line (`docs/agents/agent-tools.md`).
pub const AGENT_REPORT_CALLS_MAX: usize = 30;

/// The most characters a reported tool call keeps, on its one line.
pub const AGENT_REPORT_CALL_CHARS: usize = 160;

/// The most characters a progress update keeps — the agent's own account of
/// what it found and what it is doing, which the lead reads whole up to here
/// (`docs/agents/agent-progress.md`).
pub const AGENT_REPORT_UPDATE_CHARS: usize = 2_000;

/// The label the agent's **own words** wear — its activity row's
/// `Agent: {update}` while it talks, beside a call's `Bash: …`
/// (`docs/agents/agent-progress.md`).
pub const AGENT_UPDATE_LABEL: &str = "Agent";

/// The line an `agentoutput` report marks a delivered message with — where,
/// among the agent's calls, a message reached it: the lead's `agentsend` or a
/// background shell's completion routed to it. One the user typed into its
/// session is quoted instead ([`FollowUp::from_user`], `docs/agents/agent-tools.md`).
pub const AGENT_FOLLOW_UP_MARK: &str = "— message received —";

/// Where a delivered message came from, as the lead must know it: a message
/// the **user** typed into the agent's session view is one the lead never
/// wrote, so it is quoted rather than marked ([`FollowUp::from_user`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUp {
    /// How many of the agent's calls it had made when the message arrived.
    pub at: usize,
    /// The text, when the user sent it; `None` for the lead's own
    /// `agentsend` and a background shell's routed completion.
    pub from_user: Option<String>,
}

impl FollowUp {
    /// A message the lead (or a routed note) delivered after `at` calls.
    #[must_use]
    pub const fn lead(at: usize) -> Self {
        Self {
            at,
            from_user: None,
        }
    }
}

/// Something an agent said on its way — a run of its reply that more work
/// followed, so not its answer — placed where it said it: an `Agent: …`
/// entry of the `agentoutput` report (`docs/agents/agent-progress.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressUpdate {
    /// How many of the agent's calls it had made when it said this.
    pub at: usize,
    /// How many messages it had read by then — what places it among the
    /// marks at the same `at` ([`AgentSnapshot::follow_ups`]).
    pub read: usize,
    /// What it said, trimmed and cut at [`AGENT_REPORT_UPDATE_CHARS`].
    pub text: String,
}

/// The note telling the lead which messages the **user** sent an agent
/// directly, in its session view (`docs/agents/agent-tools.md`): the completion
/// notice and a foreground result both carry it, because a model that reads
/// an answer to a question it never asked cannot otherwise know who asked.
/// One `- ` bullet per message, a multi-line one indented beneath its own.
/// `None` when the user sent nothing.
#[must_use]
pub fn user_messages_note(messages: &[String]) -> Option<String> {
    if messages.is_empty() {
        return None;
    }
    let mut lines = vec![
        "The user messaged this agent directly in its session view — these came from the \
         user, not from you:"
            .to_string(),
    ];
    for message in messages {
        let mut rows = message.trim_end_matches('\n').lines();
        lines.push(format!("- {}", rows.next().unwrap_or_default()));
        lines.extend(rows.map(|row| format!("  {row}")));
    }
    Some(lines.join("\n"))
}

/// A subagent's lifecycle — the tree row / footer `◯` colour and the
/// `⎿ Done` / `⎿ Interrupted` footers key off it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    /// Announced but no event has arrived yet — `⎿ Initializing…`.
    Pending,
    /// Its loop is streaming rounds / running tools.
    Running,
    /// Finished with a final response (green).
    Done,
    /// Its backend errored (red).
    Failed,
    /// Stopped by the user (`x`, Esc on the foreground group, `/clear`) (red).
    Interrupted,
}

impl AgentStatus {
    /// Has the agent reached a terminal state?
    #[must_use]
    pub const fn is_final(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Interrupted)
    }

    /// Did it finish successfully? Picks the green vs red colouring.
    #[must_use]
    pub const fn ok(self) -> bool {
        matches!(self, Self::Done)
    }

    /// The `⎿ {label}` status word shown for a settled agent.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "Initializing…",
            Self::Running => "Running…",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Interrupted => "Interrupted",
        }
    }
}

/// One subagent as the roster sees it: identity, live counters, and its own
/// growing transcript. Fed by [`AgentRun::apply`] from the agent channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRun {
    /// The registry id (`a7k2m9x4q`, …).
    pub id: String,
    /// The model's short (3-5 word) task label.
    pub description: String,
    /// The `subagent_type` argument (default [`GENERAL_PURPOSE`]).
    pub agent_type: String,
    /// The full task prompt — the first user message of its transcript.
    pub prompt: String,
    /// Whether it was launched `run_in_background` (the schema default).
    pub background: bool,
    /// The `agent` call this run answers, as the round announced it: the
    /// provider's id and the model's verbatim arguments, carried onto the
    /// group's record so the next request replays the launch as the
    /// provider saw it (`docs/llm/prompt-caching.md`). `None` for a scripted
    /// launch.
    pub call_id: Option<String>,
    pub arguments: Option<String>,
    /// The call's index in its round (`ToolCall::position`'s twin), looked
    /// up by the loop from the round it announced.
    pub position: Option<usize>,
    pub status: AgentStatus,
    /// How many tool calls it has started.
    pub tool_uses: usize,
    /// Its live token tally: an app-side estimate that snaps to the
    /// provider's usage frames as they arrive (the [`crate::app::App`]
    /// pattern).
    pub tokens: u64,
    /// Billed tokens summed over its usage frames (what `tokens` snaps to).
    usage_tokens: u64,
    /// Billed tokens summed over the **current turn's** usage frames — the
    /// `Done for Ns · {n} tokens` receipt the settle records
    /// ([`TurnSummary::tokens`]); reset by [`reopen`](Self::reopen) so each
    /// chat continuation gets its own receipt while `usage_tokens` stays
    /// cumulative for the roster.
    turn_usage_tokens: u64,
    /// The cache-served share of `turn_usage_tokens` — the `({c} cached)`
    /// suffix ([`TurnSummary::cached`]).
    turn_usage_cached: u64,
    /// The cache-write share of `turn_usage_tokens` — the `({c} written)`
    /// half ([`TurnSummary::cache_write`]).
    turn_usage_cache_write: u64,
    /// Its **context size** in tokens — the footer gauge's numerator while
    /// its session view is on screen (`docs/agents/agent-context-gauge.md`), by the
    /// main session's exact rule ([`crate::app::App::context_used`],
    /// `docs/context/token-estimate.md`): the last usage frame's `input` — the
    /// provider's own count of the re-sent context — which each frame
    /// **replaces** (the next round's `input` already carries the last one's
    /// whole context, so summing frames is the billed tally,
    /// [`tokens`](Self::tokens), not the context), plus the calibrated
    /// estimate of what joined after it, read again at every settle. A turn
    /// that settles having seen no frame (the offline dummy, a provider that
    /// omits usage) stands on the estimate over its own transcript
    /// (`estimate_context`). Zero until the first of either lands, where the
    /// main gauge starts too.
    context_used: u64,
    /// What its usage reports say about its context — the base
    /// [`context_used`](Self::context_used) reads from and the calibration
    /// they taught, the main session's [`crate::tokens::ContextMeter`] one
    /// level down.
    context_meter: crate::tokens::ContextMeter,
    /// Its newest usage frame — what its session view's `/context` page
    /// reports as the **Last request** (`docs/context/context-usage.md`).
    pub last_usage: Option<crate::stream::TokenUsage>,
    /// Every usage frame it has reported, summed — the page's **This agent**
    /// row (`docs/context/context-usage.md`).
    pub usage: crate::context_usage::UsageLedger,
    /// How long it has been running — boundary-injected each frame
    /// ([`crate::app::App::set_agent_runtime`], the `set_status_times`
    /// pattern). Frozen at its final value once the agent settles.
    pub runtime: Duration,
    /// The [`crate::app::STATUS_VERBS`] index this turn's session-view
    /// status line opened on: the session's first verb for the agent's first
    /// turn ([`with_first_verb`](Self::with_first_verb)), one past the last
    /// verb a turn wore for each continuation ([`reopen`](Self::reopen)) —
    /// the main session's walk, per agent.
    verb_start: usize,
    /// The index of the verb that line wears now — moved on every
    /// [`crate::app::VERB_ROTATION`] of runtime by the per-frame injection
    /// ([`rotate_verb`](Self::rotate_verb)), never by an event's runtime
    /// freeze, so the turn's summary names the verb the view last drew
    /// (`docs/screen/status-indicator.md`).
    verb_index: usize,
    /// Its own conversation: the prompt as a user message, its replies, its
    /// finished tool calls — everything the agent session view renders and
    /// the Ctrl+O agent cell expands.
    pub history: Vec<HistoryItem>,
    /// The in-flight reply text (its streaming buffer).
    pub streaming: Option<String>,
    /// Messages the user typed into this agent's session **while it was
    /// running** — the main session's [`steered`](crate::app::App::steered)
    /// queue, one level down (`docs/input/queue.md`). They show above the box in
    /// the agent's session view until its loop's next round boundary takes
    /// them, when [`StreamEvent::Steered`] turns each into a real user
    /// message on this transcript — the one event a **settled** run still
    /// folds, reopening it, because the continuation that delivered it is
    /// otherwise invisible. A run the user **stopped** instead drops these
    /// outright ([`interrupt`](AgentRun::interrupt)): its loop is cancelled,
    /// so a row left up would promise a delivery that cannot happen.
    pub queued: Vec<String>,
    /// **Follow-up turns** the user queued into this agent's session with
    /// **Tab** — the main session's [`queued`](crate::app::App::queued), one
    /// level down (`docs/input/queue.md`). Where [`queued`](Self::queued) rides the
    /// running loop's next round boundary, each of these waits for that loop
    /// to *settle* and then runs as its own chat continuation, one per
    /// settle, in submission order. They render above the box beneath the
    /// steered rows, blank-divided, exactly as a Tab follow-up does in the
    /// main view. A run the user **stopped** drops these too
    /// ([`interrupt`](AgentRun::interrupt)) — nothing will continue it.
    pub followups: VecDeque<String>,
    /// The messages the **user** sent this agent that its current run has
    /// read — a queued one once [`StreamEvent::Steered`] delivers it, the
    /// chat that started a continuation at once. What its settle tells the
    /// lead the answer also answered: the lead never wrote these, and its
    /// notice is the only place it can learn of them (`docs/agents/agent-tools.md`).
    /// Cleared by [`reopen`](Self::reopen), so each notice names its own
    /// run's.
    pub user_messages: Vec<String>,
    /// The lead's own `agentsend` starts its next run, so nothing need tell it
    /// that the agent is at work again. Cleared by [`reopen`](Self::reopen).
    pub resumed_by_lead: bool,
    /// Its live tool calls, front running — the parallel-batch queue shape.
    pub tool_queue: VecDeque<ToolCall>,
    /// The calls it is still **generating** this round, a `write` previewed
    /// as its content streams, and the previewed ones its announced batch
    /// took over — the main session's [`App::tool_drafts`](crate::app::App::tool_drafts),
    /// one level down (`docs/tools/write-streaming.md`). Live-only, like the queue.
    drafts: crate::app::ToolDrafts,
    /// Which calls of the round announced last ([`StreamEvent::RoundCalls`])
    /// the model made through `toolcall`, one flag per call that gets a cell,
    /// in its order: what the batch announcement that follows stamps its
    /// cells with, so the transcript this view derives replays each as the
    /// model sent it (`docs/tools/tool-search.md`).
    round_via_toolcall: Vec<bool>,
    /// The running call's live rows and when each last changed — the main
    /// session's [`App::live_tail`](crate::app::App::live_tail), stamped
    /// with this agent's own command clock ([`Self::command_elapsed`]) so its
    /// session view's running cell follows the rows still moving too
    /// (`docs/tools/tool-streaming.md`).
    tool_live: crate::app::LiveTail,
    /// The final response text once it settles (what the caller received).
    pub result: Option<String>,
    /// The error message when it failed.
    pub error: Option<String>,
    /// Set by the user's **second** `x` (the clear) — the footer roster drops
    /// the row at once, while the entry's data stays for its group's
    /// resolution until the boundary's sweep collects it.
    pub hidden: bool,
    /// Set by the user's **first** `x` (the stop) — it buys the row the
    /// longer [`AGENT_STOPPED_LINGER`] so the red `◯` is there to be read
    /// (and cleared) instead of vanishing under the keypress.
    pub stopped_by_user: bool,
    /// The **newest call** the agent started — what the sticky
    /// `{Name}: {detail}` activity row is built from ([`activity`] /
    /// [`activity_shown`], over `activity_line`: a `bash` call's
    /// model-supplied `description`, else its args summary; an MCP call as
    /// `{Server}: {tool}`). Kept until the *next* tool starts, so the tree
    /// row shows what the agent is doing (or just did) rather than dropping
    /// to a generic `Working…` between calls (`docs/agents/agent-tool.md`). The
    /// record as it came: a file tool's path is the model's own, shown by
    /// the session's rule only when the row is painted.
    ///
    /// [`activity`]: AgentRun::activity
    /// [`activity_shown`]: AgentRun::activity_shown
    pub last_call: Option<AgentCall>,
    /// What the agent **said** last, once that run of text was finalised —
    /// its newest paragraph on one line — kept while it is the newest thing
    /// the agent did: the activity row's `Agent: {update}` outranks
    /// [`last_call`](Self::last_call) until the next call starts, which
    /// clears it. While the text still streams the row reads it off
    /// [`streaming`](Self::streaming) instead (`docs/agents/agent-progress.md`).
    last_update: Option<String>,
    /// Where the newest paragraph of [`streaming`](Self::streaming) starts,
    /// kept as the text arrives so the row never rescans it.
    paragraph: ParagraphStart,
    /// The **open** thinking phase's chain-of-thought, or `None` outside one
    /// — what the agent session view's strip previews while the phase runs
    /// (`ui::live_reasoning_lines`). Opened only by
    /// [`begin_reasoning`](Self::begin_reasoning), which the boundary calls
    /// only when the display is on, so with `/settings` **Hide thinking**
    /// set a delta is counted and dropped exactly as it always was
    /// (`docs/rendering/thinking-stream.md`, `docs/agents/agent-view-streaming.md`).
    reasoning: Option<crate::app::LiveThought>,
    /// Where this round's settled thinking cells landed in
    /// [`history`](Self::history), so the round's own [`StreamEvent::Usage`]
    /// frame can snap their token estimates to the provider's
    /// `reasoning_tokens` (`app::reasoning::snap_reasoning_tokens`). Cleared by
    /// each frame — one frame ends one round.
    round_reasoning: Vec<usize>,
    /// Where the reply attempt now streaming began on
    /// [`history`](Self::history) — the mark a [`StreamEvent::Retrying`]
    /// withdraws back to, taken at the attempt's first piece of output since
    /// an event of any other kind (`App::track_attempt`'s rule, over this
    /// transcript; `docs/llm/offline.md` *A connection lost mid-reply*).
    attempt_floor: Option<usize>,
    /// How long the open thinking phase has run — boundary-injected each
    /// frame from `Session::agent_thinking_clocks`, the
    /// [`runtime`](Self::runtime) pattern — so the session view's status line
    /// shows `Thinking for Ns` and a settle needs no clock of its own.
    /// `None` outside a phase.
    pub thinking: Option<Duration>,
    /// How long its **current running command** has executed —
    /// boundary-injected each frame from `Session::agent_command_clocks`, the
    /// [`thinking`](Self::thinking) pattern (cleared, then re-injected for the
    /// running ones), so the session view's `bash` tail counts its `+N lines
    /// (Ns · wait …)` clock row from the call's own `ToolStart` — never
    /// from the agent's whole [`runtime`](Self::runtime), which its status
    /// line shows
    /// (`docs/agents/agent-view-streaming.md`). `None` when no command is running.
    pub command_elapsed: Option<Duration>,
    /// Set while this agent's failed request is being retried
    /// ([`StreamEvent::Retrying`]) — its session view's status line shows the
    /// same `retrying {attempt}/{max}` clause the main turn's does, and the
    /// next streamed content clears it (`docs/llm/llm.md`).
    pub retry: Option<crate::app::RetryInfo>,
    /// Set while this agent's request **waits for a lost connection**
    /// ([`StreamEvent::Offline`]) — its session view's status line wears the
    /// same `Waiting for internet…` the main turn's does, over the same `No
    /// connection to {host}` row, the wait's start stamped off this run's
    /// [`runtime`](Self::runtime). Cleared the moment the host answers, and
    /// never `Some` beside [`retry`](Self::retry) (`docs/llm/offline.md`).
    pub offline: Option<crate::app::OfflineInfo>,
    /// Its background summary, while its thread writes one
    /// (`docs/context/background-compaction.md` *Subagents*): the job, where the
    /// transcript stood when it started — the marker keeps what was
    /// recorded since — and whether the run waits for it at its ceiling.
    compaction: Option<AgentCompactionJob>,
}

/// A subagent's background summary as its transcript tracks it
/// ([`AgentRun::compaction`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AgentCompactionJob {
    id: u64,
    start: usize,
    waiting: bool,
}

impl AgentRun {
    /// The `agent` call this run answers — the provider's id and the model's
    /// verbatim arguments the launch's [`AgentSpec`](crate::stream::AgentSpec)
    /// carried.
    #[must_use]
    pub fn with_call(
        mut self,
        call_id: Option<String>,
        arguments: Option<String>,
        position: Option<usize>,
    ) -> Self {
        self.call_id = call_id;
        self.arguments = arguments;
        self.position = position;
        self
    }

    /// Open the session view's verb walk on `verb` — the session's own first
    /// verb ([`crate::app::App::first_status_verb`]), so an agent's line
    /// starts where a new session's does rather than always on the table's
    /// first word (`docs/screen/status-indicator.md` *The verb catalog*).
    #[must_use]
    pub const fn with_first_verb(mut self, verb: usize) -> Self {
        self.verb_start = verb;
        self.verb_index = verb;
        self
    }

    /// A fresh, just-announced agent: transcript seeded with its prompt.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        description: impl Into<String>,
        agent_type: impl Into<String>,
        prompt: impl Into<String>,
        background: bool,
    ) -> Self {
        let prompt = prompt.into();
        Self {
            id: id.into(),
            description: description.into(),
            agent_type: agent_type.into(),
            prompt: prompt.clone(),
            background,
            call_id: None,
            position: None,
            arguments: None,
            status: AgentStatus::Pending,
            tool_uses: 0,
            tokens: 0,
            usage_tokens: 0,
            turn_usage_tokens: 0,
            turn_usage_cached: 0,
            turn_usage_cache_write: 0,
            context_used: 0,
            context_meter: crate::tokens::ContextMeter::default(),
            last_usage: None,
            usage: crate::context_usage::UsageLedger::default(),
            runtime: Duration::ZERO,
            verb_start: 0,
            verb_index: 0,
            history: vec![HistoryItem::Message(Message {
                role: Role::User,
                text: prompt,
                timestamp: String::new(),
                images: Vec::new(),
                queued: false,
                answering: Vec::new(),
            })],
            streaming: None,
            queued: Vec::new(),
            followups: VecDeque::new(),
            user_messages: Vec::new(),
            resumed_by_lead: false,
            tool_queue: VecDeque::new(),
            drafts: crate::app::ToolDrafts::default(),
            round_via_toolcall: Vec::new(),
            tool_live: crate::app::LiveTail::default(),
            result: None,
            error: None,
            hidden: false,
            stopped_by_user: false,
            last_call: None,
            last_update: None,
            paragraph: ParagraphStart::default(),
            reasoning: None,
            round_reasoning: Vec::new(),
            attempt_floor: None,
            thinking: None,
            command_elapsed: None,
            retry: None,
            offline: None,
            compaction: None,
        }
    }

    /// Does folding `event` **finalise the run of streamed text before it**
    /// — the segment boundaries [`apply`](Self::apply) flushes at (AGENTS.md
    /// invariant 4's flush-before-you-interleave)?
    ///
    /// One definition, two readers: `apply` consumes the buffer at these
    /// points, and the session view commits the tail its `StreamRender`
    /// withheld — then resets that render — at exactly the same ones
    /// (`tui::agent`, through [`will_flush_segment`](Self::will_flush_segment),
    /// which adds the one boundary only the run's state can answer — so this
    /// stateless half is private, and the boundary cannot ask it alone). A
    /// hand-kept list in the boundary is what drifted
    /// before: [`StreamEvent::HookNote`] flushes the buffer in the fold but
    /// was missing from the view's list, so a `SubagentStop` continuation
    /// dropped the reply's withheld tail from the screen *and* left the
    /// render holding a prefix of a buffer that no longer existed
    /// (`docs/agents/agent-view-streaming.md`).
    ///
    /// [`StreamEvent::ThinkingStart`] is deliberately not here: it flushes
    /// too, but only when the display is on — the boundary reads that gate
    /// itself (`/settings` **Hide thinking**), so this stays the question
    /// `apply` alone answers. `every_flush_point_is_declared` pins the pair.
    #[must_use]
    const fn flushes_segment(event: &StreamEvent) -> bool {
        matches!(
            event,
            StreamEvent::ToolBatch(_)
                | StreamEvent::ToolStart { .. }
                | StreamEvent::HookNote { .. }
                | StreamEvent::Steered { .. }
                | StreamEvent::StreamDone
                | StreamEvent::Error(_)
        )
    }

    /// Will folding `event` into **this run** finalise the run of streamed
    /// text before it? The fold's static segment boundaries, plus the one
    /// only its state can answer — a streamed piece that **opens a previewed
    /// call**, a `write` whose cell goes up under the text before it
    /// (`docs/tools/write-streaming.md`). What the session view's flush, which
    /// runs before the fold, asks; `apply` flushes at exactly these points,
    /// which `every_flush_point_is_declared` pins for every event.
    #[must_use]
    pub fn will_flush_segment(&self, event: &StreamEvent) -> bool {
        Self::flushes_segment(event)
            || matches!(event, StreamEvent::ToolCallDelta(piece) if self.drafts.opens_preview(piece))
    }

    /// The calls it is still generating this round, and the previewed ones
    /// its announced batch took over (`docs/tools/write-streaming.md`).
    #[must_use]
    pub const fn drafts(&self) -> &crate::app::ToolDrafts {
        &self.drafts
    }

    /// Fold one of the subagent's own [`StreamEvent`]s into this entry —
    /// the roster-sized mirror of the main loop's `on_stream_event`. Returns
    /// `true` when the event settled the agent (reached a terminal status),
    /// so the boundary can post its completion notice / start the linger.
    /// Events for an already-settled agent are dropped (a late chunk racing
    /// a local kill).
    pub fn apply(&mut self, event: &StreamEvent) -> bool {
        self.apply_at(event, None)
    }

    /// [`apply`](Self::apply) with the host's clock as the event lands, so a
    /// turn this event ends records when it finished, as the main turn's
    /// receipt does (`docs/screen/status-indicator.md` *The finish time*) —
    /// at the event, whether or not the agent's session view is open.
    pub fn apply_at(&mut self, event: &StreamEvent, clock: Option<FinishClock>) -> bool {
        if self.status.is_final() {
            // One event reaches a settled run: a message delivered into it
            // (`docs/input/queue.md`). A continuation is what delivered it — the
            // one its own thread starts for a message queued in the settle
            // window — and folding it is what keeps that continuation
            // visible: without this it runs with the model working, the
            // transcript showing nothing and the pending row never clearing.
            // A run the user **stopped** is closed for good: the `x` said so,
            // and nothing may resurrect it.
            if !matches!(event, StreamEvent::Steered { .. }) || self.stopped_by_user {
                return false;
            }
            self.reopen();
        }
        if self.status == AgentStatus::Pending && !matches!(event, StreamEvent::StreamDone) {
            self.status = AgentStatus::Running;
        }
        // Where the attempt now streaming began (`App::track_attempt`'s rule):
        // marked at its first piece of output, closed by any other event —
        // a `Retrying` leaves it for the withdrawal below.
        if event.is_attempt_output() {
            self.attempt_floor.get_or_insert(self.history.len());
        } else if !matches!(event, StreamEvent::Retrying { .. }) {
            self.attempt_floor = None;
        }
        match event {
            StreamEvent::Chunk(chunk) => {
                let buffer = self.streaming.get_or_insert_with(String::new);
                let from = buffer.len();
                buffer.push_str(chunk);
                self.paragraph.extend(buffer, from);
                self.tokens += crate::app::count_tokens(chunk) as u64;
                // Content arrived — the reconnect, or the wait for the
                // connection, is over (the main turn's rule, `docs/llm/llm.md`,
                // `docs/llm/offline.md`).
                self.recovered();
            }
            // A SubagentStop block's continuation feedback on this agent's
            // own loop (docs/extensions/hooks.md): the reply so far becomes its own
            // message — the continuation streams a fresh one — and the note
            // stays on the agent's transcript, exactly like the main turn's,
            // its report the `● Ran 1 SubagentStop hook` cell the session
            // view commits (*The hook-run cell*).
            StreamEvent::HookNote {
                label,
                text,
                report,
            } => {
                self.flush_segment();
                // Between rounds, like the main session's: a preview still
                // up is a call its round never announced
                // (docs/tools/write-streaming.md).
                self.drafts.drop_unannounced();
                self.history
                    .push(HistoryItem::HookNote(crate::app::HookNote {
                        label: label.clone(),
                        text: text.clone(),
                        report: report.clone(),
                        timestamp: String::new(),
                    }));
                self.tokens += crate::app::count_tokens(text) as u64;
            }
            // The agent's loop took a message the user queued into its
            // session (docs/input/queue.md): it stops waiting above the box and
            // becomes a real user message on this transcript, after the run
            // of streamed text ahead of it (invariant 4).
            StreamEvent::Steered { text } => {
                // Only the user's own messages wait on `queued`: the lead's
                // `agentsend` and a routed shell note arrive unannounced.
                if self.queued.contains(text) {
                    self.user_messages.push(text.clone());
                }
                self.queued.retain(|pending| pending != text);
                self.push_user_message(text);
                self.tokens += crate::app::count_tokens(text) as u64;
            }
            // Never sent on an agent's channel — the prompt-submit hook fires
            // only at the main session's spawn top (docs/extensions/hooks.md); mapped so
            // the match stays total and honest if that ever changes.
            StreamEvent::PromptBlocked { .. } => {}
            // Never sent on an agent's channel either: only the main turn
            // reads the registry's board, and a shell a subagent launched
            // reports to it through its own queue, as a `Steered` message
            // (docs/tools/background.md).
            StreamEvent::NoticeDelivered { .. } => {}
            // A reasoning delta: counted so the footer tally ticks while the
            // agent thinks (the status-line pattern) and — **while a phase is
            // open** — accumulated for the live `● Thinking…` block the
            // session view previews. With the display off no phase is ever
            // opened, so it stays counted-and-dropped exactly as before
            // (`docs/agents/agent-view-streaming.md`).
            StreamEvent::ThinkingChunk(text) => {
                self.tokens += crate::app::count_tokens(text) as u64;
                self.recovered();
                if let Some(thought) = self.reasoning.as_mut() {
                    thought.push(text);
                }
            }
            // A piece of a call being generated — counted so the footer
            // tally ticks while the agent generates it (the status-line
            // pattern).
            StreamEvent::ToolCallDelta(piece) => {
                self.tokens += crate::app::count_tokens(&piece.tally_text()) as u64;
                self.recovered();
                // A `write` whose cell goes up: the text before it is its own
                // message first (invariant 4, `will_flush_segment`).
                if self.drafts.opens_preview(piece) {
                    self.flush_segment();
                }
                self.drafts.push(piece);
            }
            StreamEvent::ToolBatch(items) => {
                // The round came back (the wires that deliver a call whole
                // stream no delta first) — any wait is over.
                self.recovered();
                self.flush_segment();
                // The announcement is the round's **whole** queue, exactly as
                // `App::start_tool_batch` treats it: anything left over from
                // an earlier round would otherwise sit at the front and take
                // this round's resolutions, putting every cell off by one.
                self.tool_queue.clear();
                // The round announced ahead of this batch lists its calls in
                // the order the batch does; a count that disagrees stamps
                // nothing rather than guessing (`App::start_tool_batch`).
                let via = std::mem::take(&mut self.round_via_toolcall);
                let via = if via.len() == items.len() {
                    via
                } else {
                    vec![false; items.len()]
                };
                for (item, via_toolcall) in items.iter().zip(via) {
                    self.tool_queue.push_back(ToolCall {
                        name: item.name.clone(),
                        args: item.args.clone(),
                        status: ToolStatus::Waiting,
                        output: String::new(),
                        timestamp: String::new(),
                        shell: false,
                        truncated: false,
                        context_output: None,
                        arguments: None,
                        approval_note: None,
                        // A subagent's parallel calls are not aggregated: its
                        // session view keeps a cell per call (`docs/extensions/mcp.md`).
                        batch: None,
                        call_id: None,
                        position: None,
                        run: crate::stream::ToolRun::default(),
                        via_toolcall,
                    });
                }
                // Each queued `Write` takes the draft it streamed
                // (docs/tools/write-streaming.md).
                self.drafts
                    .adopt(items.iter().map(|item| item.name.as_str()));
            }
            StreamEvent::ToolStart {
                name,
                args,
                detail,
                arguments,
            } => {
                self.flush_segment();
                self.tool_uses += 1;
                self.tool_live.reset();
                // A new command has run no time yet: the roster tick injects
                // its clock, and until then the previous call's reading must
                // not stamp this one's first live rows (the main session's
                // `start_tool` rule).
                self.command_elapsed = None;
                // The call is now the newest thing it did: what it said
                // before gives the row back (docs/agents/agent-progress.md).
                self.last_update = None;
                self.last_call = Some(AgentCall {
                    name: name.clone(),
                    args: args.clone(),
                    detail: detail.clone(),
                });
                match self.tool_queue.front_mut() {
                    Some(front) if front.status == ToolStatus::Waiting => {
                        front.status = ToolStatus::Running;
                        front.name.clone_from(name);
                        front.args.clone_from(args);
                        front.arguments.clone_from(arguments);
                    }
                    _ => {
                        // A call no batch announced is its round's whole
                        // announcement — when it is the only call: pushed
                        // ahead of live ones, pairing by order could hand a
                        // cell another's file, so nothing previews
                        // (docs/tools/write-streaming.md).
                        if self.tool_queue.is_empty() {
                            self.drafts.adopt([name.as_str()]);
                        } else {
                            self.drafts.clear();
                        }
                        self.tool_queue.push_front(ToolCall {
                            name: name.clone(),
                            args: args.clone(),
                            arguments: arguments.clone(),
                            status: ToolStatus::Running,
                            output: String::new(),
                            timestamp: String::new(),
                            shell: false,
                            truncated: false,
                            context_output: None,
                            approval_note: None,
                            batch: None,
                            call_id: None,
                            position: None,
                            run: crate::stream::ToolRun::default(),
                            via_toolcall: false,
                        });
                    }
                }
            }
            // The auto mode classifier allowed this agent's command: the note
            // rides the running call so its resolved cell appends the
            // provenance row, exactly like the main turn's
            // (docs/tools/permissions.md).
            StreamEvent::ToolNote(note) => {
                if let Some(front) = self.tool_queue.front_mut()
                    && front.status == ToolStatus::Running
                {
                    front.add_note(note);
                }
            }
            StreamEvent::ToolOutput(chunk) => {
                if let Some(front) = self.tool_queue.front_mut()
                    && front.status == ToolStatus::Running
                {
                    let now = self.command_elapsed.unwrap_or_default();
                    self.tool_live.append(&mut front.output, chunk, now);
                }
            }
            // A terminal session's live output and a refined header, folded
            // exactly as the main session folds them
            // (docs/tools/interactive-shell.md).
            StreamEvent::ToolScreen { settled, live } => {
                if let Some(front) = self.tool_queue.front_mut()
                    && front.status == ToolStatus::Running
                {
                    let now = self.command_elapsed.unwrap_or_default();
                    self.tool_live.apply(&mut front.output, settled, live, now);
                }
            }
            StreamEvent::ToolTitle(title) => {
                if let Some(front) = self.tool_queue.front_mut()
                    && front.status == ToolStatus::Running
                {
                    front.args.clone_from(title);
                }
            }
            StreamEvent::ToolEnd {
                output,
                ok,
                truncated,
                run,
            } => {
                self.tokens += crate::app::count_tokens(output) as u64;
                if let Some(mut front) = self.pop_front_call() {
                    front.status = if *ok {
                        ToolStatus::Ok
                    } else {
                        ToolStatus::Failed
                    };
                    front.output = output.clone();
                    front.truncated = *truncated;
                    // How it ran, on every resolution, as the main session
                    // keeps it (docs/sessions/rollout-records.md).
                    front.run = *run;
                    self.history.push(HistoryItem::Tool(front));
                }
            }
            // The user refused this agent's call at the shared permission
            // prompt: red like any failure, with the model-facing `result`
            // kept beside the cell text so the agent's own derived context
            // (its Ctrl+D view, and a continuation run over its stored
            // messages) replays what it actually read (docs/tools/permissions.md).
            StreamEvent::ToolRejected {
                display,
                result,
                truncated,
                run,
            } => {
                self.tokens += crate::app::count_tokens(result) as u64;
                if let Some(mut front) = self.pop_front_call() {
                    front.status = ToolStatus::Failed;
                    front.output = display.clone();
                    front.context_output = Some(result.clone());
                    // The main boundary flags it on all three resolutions
                    // (`tui::stream`), so the expanded cell appends its dim
                    // `…` marker here too.
                    front.truncated = *truncated;
                    front.run = *run;
                    self.history.push(HistoryItem::Tool(front));
                }
            }
            // A subagent's `run_in_background` launch (its executor carries
            // the shared registry, attributed via `BgOrigin`): resolve the
            // front call as backgrounded — the shell itself lives on the
            // shared list (`docs/tools/background.md`).
            StreamEvent::ToolBackgrounded { output, run, .. } => {
                // The launch acknowledgement is text the model reads, so it
                // is charged like every other resolution's — the main
                // session's `resolve_front_tool` charges it too.
                self.tokens += crate::app::count_tokens(output) as u64;
                if let Some(mut front) = self.pop_front_call() {
                    front.status = ToolStatus::Backgrounded;
                    front.output = output.clone();
                    front.run = *run;
                    self.history.push(HistoryItem::Tool(front));
                }
            }
            // Its own background compaction (docs/context/background-compaction.md
            // *Subagents*). The start lands after everything recorded before
            // it — its thread sent it at a round top, behind the round's
            // results — so the transcript's length here is where the summary
            // ends, the lead's snapshot one level down.
            StreamEvent::CompactionStart { id } => {
                self.compaction = Some(AgentCompactionJob {
                    id: *id,
                    start: self.history.len(),
                    waiting: false,
                });
            }
            StreamEvent::CompactionWaiting { id } => {
                if let Some(job) = self.compaction.as_mut().filter(|job| job.id == *id) {
                    job.waiting = true;
                }
            }
            StreamEvent::CompactionLanded { id, summary, secs } => {
                self.land_compaction(*id, summary, *secs);
            }
            // Billed, so its ledger has it — and only that: the request was
            // the summarizer's, not the agent's.
            StreamEvent::CompactionUsage(usage) => self.usage.record(usage),
            // The lead's swap, which no subagent's stream carries.
            StreamEvent::CompactionSwap { .. } => {}
            StreamEvent::Usage(usage) => {
                // One frame ends one round: this is where the round's
                // `Thought for …` cells trade their token estimate for
                // the provider's own `reasoning_tokens`, the main session's
                // snap over this agent's transcript
                // (`docs/rendering/thinking-stream.md`).
                let targets = std::mem::take(&mut self.round_reasoning);
                crate::app::snap_reasoning_tokens(&mut self.history, &targets, usage.reasoning);
                self.usage_tokens += usage.total();
                self.tokens = self.usage_tokens;
                // Its session view's `/context` page (docs/context/context-usage.md).
                self.last_usage = Some(*usage);
                self.usage.record(usage);
                self.turn_usage_tokens += usage.total();
                self.turn_usage_cached += usage.cached;
                self.turn_usage_cache_write += usage.cache_write;
                // The round's `input` is the provider's count of the whole
                // re-sent context — this agent's context size, and its
                // meter's base — the main session's `apply_usage` rule
                // (`docs/agents/agent-context-gauge.md`, `docs/context/token-estimate.md`).
                let (estimate, images) = self.estimate_context();
                self.context_meter.measured(usage.input, estimate, images);
                self.context_used = self.context_meter.reading(estimate);
            }
            StreamEvent::StreamDone => {
                // A phase still open when the round ended keeps what streamed
                // — settled first, so its cell sits ahead of the reply it
                // preceded (`docs/rendering/thinking-stream.md`).
                self.settle_thinking();
                self.result = self.flush_segment();
                self.tool_queue.clear();
                self.drafts.clear();
                // Its thread stopped whatever summary was still out.
                self.compaction = None;
                self.status = AgentStatus::Done;
                // The gauge folds in what joined after the last usage frame —
                // the reply — or, with no frame this turn (the dummy, a
                // provider that omits them), stands on the estimate over this
                // transcript: `App::take_turn_summary`'s rule
                // (`docs/agents/agent-context-gauge.md`).
                self.context_used = match self.estimate_context() {
                    (0, _) => 0,
                    (estimate, _) => self.context_meter.reading(estimate),
                };
                // The turn's dim receipt, the main turn-end's exact shape
                // (`Done for 59s · 11:14 PM · 6.1k tokens (2.8k cached)`): the agent
                // session view commits it and every rebuild/Ctrl+O renders it
                // from here, while the derived context skips it as chrome
                // like any summary (docs/agents/agent-tool.md). The runtime was
                // frozen at its live value just before this event
                // (`tui::agent`), so it is the turn's elapsed. A failure
                // records none, main parity; a stop records none either — the
                // main turn's interrupt receipt has no twin here, the stopped
                // agent's red roster row keeping its elapsed and tally in view
                // instead (docs/input/interrupt.md).
                let finish = clock.map(FinishClock::finished_now);
                self.history.push(HistoryItem::Summary(TurnSummary {
                    // The past tense of the verb the view's line last wore.
                    verb: self.status_verb().done,
                    secs: self.runtime.as_secs(),
                    finished_at: finish.as_ref().map(|(at, _)| *at),
                    timestamp: finish.map(|(_, label)| label).unwrap_or_default(),
                    shells: 0,
                    mcp_tasks: 0,
                    tokens: usize::try_from(self.turn_usage_tokens).unwrap_or(usize::MAX),
                    estimated: 0,
                    cached: usize::try_from(self.turn_usage_cached).unwrap_or(usize::MAX),
                    cache_write: usize::try_from(self.turn_usage_cache_write).unwrap_or(usize::MAX),
                }));
                return true;
            }
            StreamEvent::Error(message) => {
                // The open thought survives the failure, ahead of the partial
                // reply and the red notice (the main session's order).
                self.settle_thinking();
                self.flush_segment();
                self.resolve_tools(message);
                self.drafts.clear();
                self.compaction = None;
                self.error = Some(message.clone());
                self.status = AgentStatus::Failed;
                return true;
            }
            // The ToolRejected shape's green twin: a resolution whose
            // model-facing text differs from its cell. Subagents reach it on
            // every `write`/`edit` — the file tools' one-line ack over the
            // numbered body (docs/tools/tools.md) — and on a loaded `skill`
            // (docs/extensions/skills.md). (The ask tool sends it too, but subagents are
            // never offered that one.) Keeping both texts is what lets the
            // agent's own Ctrl+D and a continuation run replay what it read.
            StreamEvent::ToolAnswered {
                display,
                result,
                truncated,
                run,
            } => {
                self.tokens += crate::app::count_tokens(result) as u64;
                if let Some(mut front) = self.pop_front_call() {
                    front.status = ToolStatus::Ok;
                    front.output = display.clone();
                    front.context_output = Some(result.clone());
                    front.truncated = *truncated;
                    front.run = *run;
                    self.history.push(HistoryItem::Tool(front));
                }
            }
            // Subagents never use the task tools (the lead agent plans,
            // subagents execute — docs/tools/task-tools.md): a fork is offered
            // them in the lead's set and its calls are refused
            // (docs/agents/fork-agent.md), so this is that refusal, recorded
            // as an ordinary resolved tool cell on the agent's own
            // transcript. The snapshot is ignored — the checklist is the main
            // session's.
            StreamEvent::TaskCall {
                name,
                args,
                output,
                ok,
                ..
            } => {
                self.tokens += crate::app::count_tokens(output) as u64;
                self.tool_uses += 1;
                self.history.push(HistoryItem::Tool(ToolCall {
                    name: name.clone(),
                    args: args.clone(),
                    status: if *ok {
                        ToolStatus::Ok
                    } else {
                        ToolStatus::Failed
                    },
                    output: output.clone(),
                    timestamp: String::new(),
                    shell: false,
                    truncated: false,
                    context_output: None,
                    arguments: None,
                    approval_note: None,
                    batch: None,
                    call_id: None,
                    position: None,
                    run: crate::stream::ToolRun::default(),
                    via_toolcall: false,
                }));
            }
            // A permission request is the *user's* business, not the roster's:
            // the boundary lifts it out of the agent channel and raises the
            // shared inline prompt (docs/tools/permissions.md). Nothing about this
            // agent's own state changes while it waits. An ask request would
            // be too (docs/tools/ask.md) — unreachable: a fresh subagent is
            // never offered the tool, and a fork, offered the lead's whole set,
            // is refused before its call raises one (docs/agents/fork-agent.md).
            // This agent's request failed and is being retried: its session
            // view's status line says so, exactly like the main turn's
            // (`docs/llm/llm.md`). The failed attempt is void — whatever it
            // streamed is withdrawn before the next one's first byte, so a
            // reply restarted after its connection dropped is never shown
            // twice (`docs/llm/offline.md` *A connection lost mid-reply*).
            StreamEvent::Retrying { attempt, max } => {
                let _ = self.withdraw_attempt();
                // The host answered (badly): any outage is over.
                self.recovered();
                self.retry = Some(crate::app::RetryInfo {
                    attempt: *attempt,
                    max: *max,
                });
            }
            // No connection could be made for this agent's request and its
            // loop is waiting for one: the session view says so, exactly
            // like the main turn's strip (`docs/llm/offline.md`). The first
            // announcement stamps the wait's start with the runtime the view
            // shows; later ones move the count on and keep it.
            StreamEvent::Offline { host, attempts } => {
                let began = self
                    .offline
                    .as_ref()
                    .map_or(self.runtime, |outage| outage.began);
                self.recovered();
                self.offline = Some(crate::app::OfflineInfo {
                    host: host.clone(),
                    attempts: *attempts,
                    began,
                });
            }
            // The round's calls are all made: nothing more of them streams
            // (docs/tools/write-streaming.md). Which of them came through
            // `toolcall` waits for the batch announcement that lists them.
            StreamEvent::RoundCalls(calls) => {
                self.drafts.seal();
                self.round_via_toolcall = calls
                    .iter()
                    .filter(|call| crate::app::has_cell(call))
                    .map(|call| call.via_toolcall)
                    .collect();
            }
            StreamEvent::Permission(_)
            | StreamEvent::AskUser(_)
            | StreamEvent::GoalRequest(_)
            | StreamEvent::ThinkingStart
            | StreamEvent::ThinkingEnd
            | StreamEvent::AgentBatch { .. }
            | StreamEvent::AgentGroupDone { .. } => {}
        }
        false
    }

    /// The agent's context size in tokens (see the field doc) — what its
    /// session view's footer gauges ([`crate::app::App::context_gauge`]).
    #[must_use]
    pub const fn context_used(&self) -> u64 {
        self.context_used
    }

    /// The estimate of this agent's context, and the pictures in it: its own
    /// transcript derived exactly as a request would be
    /// ([`crate::context::context_messages`]), counted by the rule the main
    /// gauge counts with (`app::estimate_messages_tokens`) — and a **true
    /// zero** for a transcript that derives nothing, the main estimate's
    /// empty-conversation rule. The agent's system prompt and briefing are
    /// not in it: this type knows neither (they are the launch's, shown by
    /// the view's Ctrl+D) — the provider's count of them rides the meter's
    /// base, which only the change since is estimated against.
    fn estimate_context(&self) -> (u64, usize) {
        if !crate::context::derives_conversation(&self.history) {
            return (0, 0);
        }
        let messages = crate::context::context_messages(&self.history);
        let tokens = crate::app::estimate_messages_tokens(&messages);
        let images = messages.iter().map(|message| message.images.len()).sum();
        (u64::try_from(tokens).unwrap_or(u64::MAX), images)
    }

    /// What its usage reports taught about its provider's tokens against the
    /// estimate — what its session view's `/context` and Ctrl+D count in.
    #[must_use]
    pub const fn context_calibration(&self) -> crate::tokens::Calibration {
        self.context_meter.calibration()
    }

    /// Locally settle the agent as user-stopped (`x`, Esc on its foreground
    /// group, `/clear`): resolve any running tool, keep the partial, flip to
    /// [`AgentStatus::Interrupted`]. Returns `true` when this call did the
    /// settling (`false` if it was already final).
    pub fn interrupt(&mut self) -> bool {
        if self.status.is_final() {
            return false;
        }
        // Keep a partial thought: what streamed is what the user saw.
        self.settle_thinking();
        self.flush_segment();
        self.resolve_tools(crate::app::INTERRUPT_TOOL_OUTPUT);
        // A stopped agent's loop is cancelled, so nothing will ever take what
        // is still queued for it: drop the rows rather than leave them
        // promising a delivery that cannot happen (`docs/input/queue.md`). Only a
        // *stop* does this — a natural settle with a message still queued
        // hands it back for a continuation to deliver. The Tab follow-ups go
        // with them: each would have run as a continuation of a run that is
        // now cancelled.
        self.queued.clear();
        self.followups.clear();
        // A call it never finished making is never recorded
        // (docs/tools/write-streaming.md).
        self.drafts.clear();
        self.status = AgentStatus::Interrupted;
        true
    }

    /// Settle this run from its **group's** resolution — the path for a
    /// member whose own terminal event never arrived (a cancelled loop
    /// returns without one, and the offline dummy scripts none at all), so
    /// the foreground group's outcome is all there is to settle from.
    ///
    /// Every other settle resolves what is in flight; this one must too, or
    /// a *finished* agent goes on owning live cells — its session view
    /// previews a `⎿ Running…` that can never resolve, and the next chat
    /// continuation's batch queues behind the ghost. `output` is the resolved
    /// cell's text (the call did not complete, whatever the run reported).
    /// Inert once final.
    pub fn settle_from_group(&mut self, status: AgentStatus, output: &str) {
        if self.status.is_final() {
            return;
        }
        // A partial thought is what the user saw — the interrupt's rule.
        self.settle_thinking();
        self.resolve_tools(output);
        self.drafts.clear();
        self.status = status;
    }

    /// How long this entry lingers on the roster once it settles, before the
    /// boundary's sweep drops it. A user stop earns
    /// [`AGENT_STOPPED_LINGER`] (the red row is there to be read and
    /// cleared); everything else keeps [`AGENT_LINGER`]. Both windows are
    /// 30s today — only the *reason* differs, and the stop's constant stays
    /// separate so its countdown can never be restarted by a later group
    /// resolution.
    #[must_use]
    pub const fn linger(&self) -> Duration {
        if self.stopped_by_user {
            AGENT_STOPPED_LINGER
        } else {
            AGENT_LINGER
        }
    }

    /// A user chat message sent into the agent's session — recorded into its
    /// transcript (the registry delivers the same text to the running loop).
    pub fn push_user_message(&mut self, text: &str) {
        self.flush_segment();
        self.history.push(HistoryItem::Message(Message {
            role: Role::User,
            text: text.to_string(),
            timestamp: String::new(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        }));
    }

    /// Park a message the user typed into this agent's session while it was
    /// running: it shows above the box until the agent's next round boundary
    /// takes it ([`StreamEvent::Steered`]). Deliberately **not** recorded on
    /// the transcript yet — claiming the agent has read something it has not
    /// is what the main session's queue avoids too (`docs/input/queue.md`).
    pub fn queue_chat(&mut self, text: &str) {
        self.queued.push(text.to_string());
    }

    /// Park a **follow-up turn** (Tab) for this agent: it waits below the
    /// steered rows until the agent's loop settles, when the boundary hands
    /// it over as a chat continuation — the main session's `queue_draft`, one
    /// level down (`docs/input/queue.md`). Always its own entry: Tab means "a
    /// separate turn", here as in the main view.
    pub fn queue_followup(&mut self, text: &str) {
        self.followups.push_back(text.to_string());
    }

    /// Take the **next** follow-up turn (the boundary drains one per settle,
    /// `App::drain_next_batch`'s twin). `None` when nothing is waiting.
    pub fn take_followup(&mut self) -> Option<String> {
        self.followups.pop_front()
    }

    /// Take the **last** follow-up back (Alt+Up's pull into the composer,
    /// `App::drain_last_batch`'s twin), leaving the earlier ones queued.
    pub fn take_last_followup(&mut self) -> Option<String> {
        self.followups.pop_back()
    }

    /// The host answered: the reconnect or the wait for the connection is
    /// over, so both live indicators come down together (the main turn's
    /// `TurnStatus::recovered`).
    fn recovered(&mut self) {
        self.retry = None;
        self.offline = None;
    }

    /// The failed reply attempt is void: take back what it streamed — the
    /// main session's [`App::withdraw_attempt`](crate::app::App::withdraw_attempt)
    /// over this agent's transcript and strip (`docs/llm/offline.md` *A
    /// connection lost mid-reply*). The reply text and where its newest
    /// paragraph starts (the activity row reads the buffer at those offsets),
    /// an open thought and its injected clock, the calls being generated, and
    /// the transcript items recorded since the attempt's mark — only reply
    /// text and thoughts, never an item of any other kind. A withdrawn run of
    /// text takes the `Agent: …` update it set with it. What
    /// [`apply`](Self::apply) does at a [`StreamEvent::Retrying`]; the session
    /// view runs it first to learn what went (`tui::agent`), and the fold's
    /// own call then finds nothing.
    pub fn withdraw_attempt(&mut self) -> crate::app::Withdrawn {
        let live = self
            .streaming
            .as_deref()
            .is_some_and(|text| !text.trim_start().is_empty())
            || self.reasoning.is_some()
            || self.drafts.previews().next().is_some();
        self.streaming = None;
        self.paragraph = ParagraphStart::default();
        self.reasoning = None;
        self.thinking = None;
        self.drafts.clear();
        let mut records = 0;
        if let Some(floor) = self.attempt_floor.take() {
            while self.history.len() > floor
                && let Some(item) = self.history.last()
            {
                match item {
                    HistoryItem::Reasoning(_) => {}
                    HistoryItem::Message(message) if message.role == Role::Assistant => {
                        // The update it set quoted text that is gone now.
                        self.last_update = None;
                    }
                    _ => break,
                }
                self.history.pop();
                records += 1;
            }
        }
        let len = self.history.len();
        self.round_reasoning.retain(|&index| index < len);
        crate::app::Withdrawn { records, live }
    }

    /// The status verb its session view's line wears now — the synthesized
    /// status line shows it and the turn's summary records its past tense.
    #[must_use]
    pub fn status_verb(&self) -> StatusVerb {
        StatusVerb::at(self.verb_index)
    }

    /// Move the status verb on to where the current
    /// [`runtime`](Self::runtime) puts it — one verb further every
    /// [`crate::app::VERB_ROTATION`]. The per-frame half of the runtime
    /// injection ([`crate::app::App::set_agent_runtime`]); an event's runtime
    /// freeze never calls it, so a turn that settles just past a rotation no
    /// frame drew still names the verb the view showed.
    pub fn rotate_verb(&mut self) {
        self.verb_index = StatusVerb::rotated(self.verb_start, self.runtime);
    }

    /// A follow-up chat turn began (a continuation run): reopen a settled
    /// agent so new events fold in again. The turn-scoped usage counters
    /// reset — the next settle's `Done for Ns · {n} tokens` receipt is the
    /// continuation's own — while the cumulative roster tally stands, and the
    /// status verb walks on one past the last verb the finished turn wore,
    /// as a new main turn's does.
    pub fn reopen(&mut self) {
        self.verb_start = self.verb_index + 1;
        self.verb_index = self.verb_start;
        self.status = AgentStatus::Running;
        self.stopped_by_user = false;
        self.result = None;
        self.error = None;
        self.turn_usage_tokens = 0;
        self.turn_usage_cached = 0;
        self.turn_usage_cache_write = 0;
        self.round_reasoning.clear();
        self.user_messages.clear();
        self.resumed_by_lead = false;
        self.drafts.clear();
        self.compaction = None;
    }

    /// The verb its session view's status line wears in place of its own:
    /// `Compacting…` while its run waits for its background summary at its
    /// ceiling (`docs/context/background-compaction.md` *Subagents*), the main
    /// line's [`crate::app::App::live_verb`] one level down.
    #[must_use]
    pub fn live_verb(&self) -> Option<&'static str> {
        self.compaction
            .filter(|job| job.waiting)
            .map(|_| crate::app::COMPACT_VERB)
    }

    /// Summary `id` was spliced into the agent's own list: append its
    /// marker — what was recorded since its start kept, everything before
    /// it summarized — and re-read the gauge over the compacted transcript,
    /// the lead's `land_background_compaction` one level down. The newest
    /// usage frame described the list the splice replaced, so it goes.
    fn land_compaction(&mut self, id: u64, summary: &str, secs: u64) {
        let len = self.history.len();
        let start = self
            .compaction
            .take()
            .filter(|job| job.id == id)
            .map_or(len, |job| job.start.min(len));
        let before = self.context_used;
        self.history
            .push(HistoryItem::Compaction(crate::app::Compaction {
                summary: summary.to_string(),
                timestamp: String::new(),
                before,
                after: 0,
                auto: true,
                secs,
                kept: len - start,
                background: true,
            }));
        let (estimate, _) = self.estimate_context();
        self.context_meter.rebase(estimate);
        self.context_used = self.context_meter.reading(estimate);
        self.last_usage = None;
        let after = self.context_used;
        if let Some(HistoryItem::Compaction(marker)) = self.history.last_mut() {
            marker.after = after;
        }
    }

    /// The tree row's activity: what the agent is doing — or, between tool
    /// calls, what it just did (the sticky [`last_call`] holds until the
    /// next call starts, so the row keeps its context instead of dropping to
    /// `Working…` while the agent reasons over a result). What the agent
    /// **says** is its activity too, `Agent: {update}`, and the newer of the
    /// two wins (`docs/agents/agent-progress.md`). The record's own text, a file
    /// tool's path as the model sent it.
    ///
    /// [`last_call`]: AgentRun::last_call
    #[must_use]
    pub fn activity(&self) -> String {
        self.activity_shown(|_, args| args.to_string())
    }

    /// [`activity`](Self::activity) with the newest call's `args` summary
    /// shown the way the caller says — `show_args(name, args)` maps it to
    /// its display form (the TUI hands in its session's path rule, so a
    /// file tool's row reads `Write: ~/x.py`; `docs/tools/tools.md` *Path
    /// display*) — over the same grammar. The labels, a `bash` call's
    /// description and the record itself are untouched.
    #[must_use]
    pub fn activity_shown(&self, show_args: impl FnOnce(&str, &str) -> String) -> String {
        match self.status {
            AgentStatus::Pending => AgentStatus::Pending.label().to_string(),
            AgentStatus::Running => match self.update() {
                Some(update) => format!("{AGENT_UPDATE_LABEL}: {update}"),
                None => self.last_call.as_ref().map_or_else(
                    || "Working…".to_string(),
                    |call| {
                        activity_line(
                            &call.name,
                            &show_args(&call.name, &call.args),
                            call.detail.as_deref(),
                        )
                    },
                ),
            },
            settled => settled.label().to_string(),
        }
    }

    /// What the agent said last, while that is the newest thing it did: the
    /// paragraph it is streaming now, else the one its last finalised run of
    /// text ended on — until a call starts (`docs/agents/agent-progress.md`).
    fn update(&self) -> Option<String> {
        self.streaming
            .as_deref()
            .and_then(|text| self.paragraph.head(text))
            .or_else(|| self.last_update.clone())
    }

    /// Finalise the streamed run of text into the transcript (the
    /// `flush_streaming_segment` shape, which records no blank one) and return
    /// it. Its newest paragraph stays on the activity row until the next call
    /// starts.
    fn flush_segment(&mut self) -> Option<String> {
        let text = self.streaming.take()?;
        let paragraph = std::mem::take(&mut self.paragraph);
        if text.trim().is_empty() {
            return None;
        }
        if let Some(update) = paragraph.head(&text) {
            self.last_update = Some(update);
        }
        self.history.push(HistoryItem::Message(Message {
            role: Role::Assistant,
            text: text.clone(),
            timestamp: String::new(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        }));
        Some(text)
    }

    /// Open a thinking phase on this agent — the boundary calls it at its
    /// [`StreamEvent::ThinkingStart`], and **only when the display is on**
    /// (`/settings` **Hide thinking**), which is the whole gate: with it off
    /// no buffer exists and every delta stays counted-and-dropped
    /// (`docs/agents/agent-view-streaming.md`).
    ///
    /// **Flush before you interleave** (AGENTS.md invariant 4): a model can
    /// reason after it has begun answering, so the run of text before the
    /// phase becomes its own message here, as the live block goes up — the
    /// `ThinkingStart` dance the main session does.
    pub fn begin_reasoning(&mut self) {
        self.flush_segment();
        self.reasoning = Some(crate::app::LiveThought::default());
    }

    /// The chain-of-thought streamed so far in the open phase, or `None` when
    /// none is open — what the session view's strip previews. `Some("")`
    /// right after [`begin_reasoning`](Self::begin_reasoning): the phase is
    /// real before its first delta, and the block should say so.
    #[must_use]
    pub fn reasoning(&self) -> Option<&str> {
        self.reasoning.as_ref().map(crate::app::LiveThought::text)
    }

    /// The open phase's thought with its live tail — what the session
    /// view's block is built from ([`crate::app::LiveThought::tail_rows`]);
    /// `None` when no phase is open.
    #[must_use]
    pub fn live_thought(&self) -> Option<&crate::app::LiveThought> {
        self.reasoning.as_ref()
    }

    /// Inject the open phase's elapsed (the boundary's thinking clock, the
    /// [`crate::app::App::set_agent_runtime`] pattern) so the session view's
    /// status line shows `Thinking for Ns` and a settle reached from the pure
    /// side ([`interrupt`](Self::interrupt), an `Error`) needs no clock.
    pub fn set_thinking(&mut self, elapsed: Option<Duration>) {
        self.thinking = elapsed;
    }

    /// Inject the running command's elapsed (the boundary's per-agent
    /// command clock, the [`set_thinking`](Self::set_thinking) pattern) —
    /// what the session view's running `bash` cell counts its `+N lines
    /// (Ns · wait …)` clock row with. `None` when no command is running.
    pub fn set_command_elapsed(&mut self, elapsed: Option<Duration>) {
        self.command_elapsed = elapsed;
    }

    /// The running call's live rows and when each last changed — what this
    /// agent's session view's running cell follows
    /// ([`crate::app::LiveTail`]).
    #[must_use]
    pub fn live_tail(&self) -> &crate::app::LiveTail {
        &self.tool_live
    }

    /// Close the open thinking phase, recording it as a
    /// [`HistoryItem::Reasoning`] on **this agent's** transcript and returning
    /// it for the session view to commit as the collapsed `Thought for …`
    /// cell. `secs` is the phase's wall-clock (the boundary's clock at a
    /// `ThinkingEnd`; the injected [`thinking`](Self::thinking) at every other
    /// settle point).
    ///
    /// `None` — recording nothing — when no phase was open, or when it
    /// produced no text: some providers open and close one without a single
    /// delta, and a `Thought for 0s` cell for that is noise. The main
    /// session's rule exactly (`docs/rendering/thinking-stream.md`).
    pub fn finish_reasoning(&mut self, secs: u64) -> Option<crate::app::Reasoning> {
        self.thinking = None;
        let text = self.reasoning.take()?.into_text();
        if text.trim().is_empty() {
            return None;
        }
        let reasoning = crate::app::Reasoning {
            tokens: crate::app::count_tokens(&text),
            text,
            secs,
            timestamp: String::new(),
        };
        // Remember where it landed so this round's usage frame can snap its
        // estimate to the provider's own count.
        self.round_reasoning.push(self.history.len());
        self.history.push(HistoryItem::Reasoning(reasoning.clone()));
        Some(reasoning)
    }

    /// Settle an open phase from the injected [`thinking`](Self::thinking)
    /// elapsed — the pure settle points (`StreamDone`, `Error`,
    /// [`interrupt`](Self::interrupt)), which have no clock of their own.
    /// A no-op when no phase is open.
    fn settle_thinking(&mut self) {
        let secs = self.thinking.unwrap_or_default().as_secs();
        self.finish_reasoning(secs);
    }

    /// Take the front call off the live queue — it resolved — and, with it,
    /// the draft a previewed one owns (`docs/tools/write-streaming.md`): both are
    /// front-first in queue order, so the pair stays aligned.
    fn pop_front_call(&mut self) -> Option<ToolCall> {
        let call = self.tool_queue.pop_front()?;
        self.drafts.resolve(&call.name);
        Some(call)
    }

    /// Resolve every live tool call as failed with `output` (an interrupt or
    /// backend error killed the run): the running — or permission-waiting —
    /// front call and each `⎿ Waiting…` sibling behind it, in the batch's
    /// order, each recorded on the agent's transcript. The main session's
    /// rule (`App::fail_live_queue`, `docs/input/interrupt.md`): every call the
    /// agent made keeps its cell in the session view, and its Ctrl+D agrees
    /// with what a chat continuation resumes from.
    fn resolve_tools(&mut self, output: &str) {
        while let Some(mut call) = self.pop_front_call() {
            call.status = ToolStatus::Failed;
            call.output = output.to_string();
            self.history.push(HistoryItem::Tool(call));
        }
    }
}

/// The call an agent's sticky activity row names ([`AgentRun::last_call`]):
/// the [`StreamEvent::ToolStart`] fields the row's grammar
/// (`activity_line`) reads, kept as they came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCall {
    /// The display name (`Write`, `Bash`, an MCP `server - tool (MCP)`).
    pub name: String,
    /// The one-line args summary — a file tool's path, a command, JSON.
    pub args: String,
    /// The model's own description, when the call carried one (`bash`).
    pub detail: Option<String>,
}

/// The sticky `{Name}: {detail}` activity row for one starting call — the one
/// grammar every agent activity wears (`docs/agents/agent-tool.md`): the model's own
/// description when it gave one (`Bash: Fetching current weather…`), else the
/// call's args summary (`Write: game.py` — never the cell header's
/// `Write({args})`, whose parens read as clutter on a dim clipped one-liner).
/// An MCP call's display name is a mouthful for that row, so it leads with
/// the **capitalized server** over the tool instead (`Deepwiki:
/// ask_question`); a call with nothing to say after the colon is the bare
/// name.
fn activity_line(name: &str, args: &str, detail: Option<&str>) -> String {
    if let Some(detail) = detail {
        return format!("{name}: {detail}");
    }
    if let (Some(server), Some(tool)) = (
        crate::mcp::display_server(name),
        crate::mcp::display_tool(name),
    ) {
        return format!("{}: {tool}", crate::mcp::capitalize_server(server));
    }
    // One dim clipped row: a `bash` summary keeps the command's newlines and
    // space runs for the cell header, flattened here to the row's one line.
    let args = crate::llm::tools::flatten_one_line(args);
    if args.is_empty() {
        return name.to_string();
    }
    format!("{name}: {args}")
}

/// How much of the newest paragraph the activity row keeps — wider than any
/// row it is clipped to, and a bound on the work: the row is built several
/// times a frame while the text streams (`docs/agents/agent-progress.md`).
const ACTIVITY_UPDATE_MAX_CHARS: usize = 512;

/// Where the newest paragraph of a growing run of reply text starts — its
/// lines after the last blank one, the way the activity row shows what the
/// agent is saying: the run's opening is stale by the time it says *now let
/// me…*, and a single line can be a fragment of a list. Found as the text
/// arrives ([`extend`](Self::extend)), so a frame never reads the run again —
/// a table or a code block can be one paragraph thousands of lines long, and
/// the line being written can end in a page of blank space
/// (`docs/agents/agent-progress.md`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ParagraphStart {
    /// Where the line being written starts.
    line: usize,
    /// The line being written has something on it so far.
    line_has_text: bool,
    /// Where the newest paragraph with a finished line starts.
    paragraph: Option<usize>,
    /// A blank line has ended since that paragraph's last line: the next
    /// line with something on it opens a new one.
    closed: bool,
}

impl ParagraphStart {
    /// Take in what `text` gained since it was `from` bytes long, reading
    /// nothing before it.
    fn extend(&mut self, text: &str, from: usize) {
        let Some(added) = text.get(from..) else {
            return;
        };
        let mut at = from;
        for piece in added.split_inclusive('\n') {
            at += piece.len();
            let (body, ended) = piece
                .strip_suffix('\n')
                .map_or((piece, false), |body| (body, true));
            // Once the line has something on it, it is not checked again.
            self.line_has_text =
                self.line_has_text || body.contains(|ch: char| !ch.is_whitespace());
            if !ended {
                continue;
            }
            if !self.line_has_text {
                self.closed |= self.paragraph.is_some();
            } else if self.closed || self.paragraph.is_none() {
                self.paragraph = Some(self.line);
                self.closed = false;
            }
            self.line = at;
            self.line_has_text = false;
        }
    }

    /// The newest paragraph's head in `text` on one line, up to
    /// [`ACTIVITY_UPDATE_MAX_CHARS`] — the line being written, when it opens
    /// one — or `None` while `text` says nothing.
    fn head(&self, text: &str) -> Option<String> {
        let opens = self.line_has_text && (self.closed || self.paragraph.is_none());
        let start = if opens { self.line } else { self.paragraph? };
        let head = one_line_head(text.get(start..)?, ACTIVITY_UPDATE_MAX_CHARS);
        (!head.is_empty()).then_some(head)
    }
}

/// `text`'s head on one line — every whitespace run one space, the start
/// trimmed — at most `max` characters of it, read from no more than four
/// times as many: a run with no space in it (a URL, a blob) is cut inside
/// itself rather than copied whole, and a run of nothing but whitespace is
/// never walked to its end. Four times leaves room for any indentation or
/// table padding a paragraph carries.
fn one_line_head(text: &str, max: usize) -> String {
    let mut line = String::new();
    let mut kept = 0;
    let mut space = false;
    for ch in text.chars().take(max.saturating_mul(4)) {
        if ch.is_whitespace() {
            space = !line.is_empty();
            continue;
        }
        if kept + usize::from(space) >= max {
            break;
        }
        if space {
            line.push(' ');
            kept += 1;
            space = false;
        }
        line.push(ch);
        kept += 1;
    }
    line
}

/// What a subagent's forwarder keeps of the run it relays
/// (`llm::backend::spawn_subagent_run`): the run of reply text since the
/// agent last did anything else — its **answer**, if nothing follows it —
/// and, as the run goes, the record `agentoutput` reports from: each call it
/// starts, each run of text that more work followed, as a **progress
/// update**, and the mark of each message the agent read, where the stream
/// announces it (`docs/agents/agent-progress.md`). Pure bookkeeping over the events
/// the forwarder relays, so the rule is tested here rather than in a thread
/// body.
#[derive(Debug)]
pub struct RunRecorder {
    registry: AgentRegistry,
    id: String,
    text: String,
}

impl RunRecorder {
    /// A recorder for agent `id`'s run, keeping its record on `registry`.
    #[must_use]
    pub fn new(registry: AgentRegistry, id: impl Into<String>) -> Self {
        Self {
            registry,
            id: id.into(),
            text: String::new(),
        }
    }

    /// Take one event of the run into account.
    pub fn observe(&mut self, event: &StreamEvent) {
        match event {
            StreamEvent::Chunk(chunk) => self.text.push_str(chunk),
            // The text before a call is something it said on the way — on
            // the record ahead of the call, where it said it.
            StreamEvent::ToolStart { name, args, .. } => {
                self.said();
                self.registry
                    .record_call(&self.id, &crate::app::tool_header_text(name, args));
            }
            // More work follows the text: a tool round, or a message landing
            // mid-run — whatever the agent had said before it is no longer
            // its final answer, so the parent must not be handed the two
            // concatenated (docs/input/queue.md). Every round that reaches a
            // boundary emits a tool event first today, which already ends the
            // text — but that is a property of the current paths, not of the
            // rule, and the rule is what belongs here. A stop hook's
            // continuation (docs/extensions/hooks.md) turns the answer so far into
            // something said on the way, too.
            StreamEvent::ToolBatch(_)
            | StreamEvent::AgentBatch { .. }
            | StreamEvent::HookNote { .. } => self.said(),
            // A message the loop read: what the agent said before it, then
            // the mark, placed here in the stream's order.
            StreamEvent::Steered { .. } => {
                self.said();
                self.registry.announce_read(&self.id);
            }
            // The attempt that streamed it is void and its request is being
            // sent again (docs/llm/offline.md *A connection lost mid-reply*): the
            // text is neither the answer nor something said on the way.
            StreamEvent::Retrying { .. } => self.text.clear(),
            _ => {}
        }
    }

    /// The run's answer: the text since the agent last did anything else.
    #[must_use]
    pub fn into_answer(self) -> String {
        self.text
    }

    /// The text so far was said on the way: a progress update, not the
    /// answer.
    fn said(&mut self) {
        self.registry
            .record_update(&self.id, &std::mem::take(&mut self.text));
    }
}

/// The base36 alphabet agent ids are drawn from (the task-id alphabet).
const AGENT_ID_ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// A Claude-Code-style agent id — an `a` prefix + 8 lowercase base36 chars
/// (`a7k2m9x4q`), the background registry's `task_id` shape with its own
/// prefix so a shell id can never be mistaken for an agent id. Deterministic
/// in `seed` (pure, testable); the registry feeds fresh entropy per launch.
#[must_use]
pub fn agent_id(seed: u64) -> String {
    let mut mixed = splitmix64(seed);
    let mut id = String::with_capacity(9);
    id.push('a');
    for _ in 0..8 {
        id.push(AGENT_ID_ALPHABET[(mixed % 36) as usize] as char);
        mixed /= 36;
    }
    id
}

/// SplitMix64 (the `background::splitmix64` mixer — duplicated rather than
/// exported so the two modules stay independent).
fn splitmix64(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Fresh entropy for one id roll (the `background::entropy_seed` pattern).
fn entropy_seed(counter: u64) -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let folded = (nanos as u64) ^ ((nanos >> 64) as u64);
    folded ^ (u64::from(std::process::id()) << 32) ^ counter
}

/// What a subagent thread reports on the dedicated agent channel — the
/// seventh `select!` source. Every event is tagged with its agent's id; the
/// loop folds it into the roster entry ([`AgentRun::apply`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    /// One event of the subagent's own stream (chunks, tool calls, usage —
    /// and, from a scripted run, its terminal done/error).
    Stream { id: String, event: StreamEvent },
    /// A live run's **terminal** event (`StreamDone`/`Error`), sent once the
    /// registry has recorded the outcome ([`AgentRegistry::settle`]) — at
    /// once, or by the `agentoutput` call that was waiting on the agent.
    /// `observed` when that call already reported the outcome to the lead, so
    /// no completion notice is owed (`docs/agents/agent-tools.md` *One notice per
    /// answer*).
    Settled {
        id: String,
        event: StreamEvent,
        observed: bool,
        /// The run that settled — what its notice is owed for
        /// ([`AgentRegistry::post_notice`]).
        run: u64,
    },
    /// The **lead** stopped this agent (`agentkill`): its loop is cancelled,
    /// and a cancelled loop sends nothing of its own, so this is the roster's
    /// only word of it.
    Stopped { id: String },
    /// The lead **resumed** this settled agent (`agentsend`): a continuation
    /// is starting, its first round announcing the message (`Steered`).
    /// Carries what the roster needs to bring back a row its sweep already
    /// collected.
    Resumed {
        id: String,
        description: String,
        agent_type: String,
        prompt: String,
    },
}

/// Where an agent stands, as the lead's companions report it
/// (`docs/agents/agent-tools.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentState {
    /// Its run (the launch or a continuation) is still going.
    Running,
    /// Finished — with its final response.
    Done(String),
    /// Its backend errored — with the error.
    Failed(String),
    /// Stopped: by the user's `x` (final), or by the lead's `agentkill`
    /// (resumable with `agentsend`).
    Stopped { by_user: bool },
}

/// One agent as the lead's companions see it — what the registry knows,
/// taken under its lock at one instant ([`AgentRegistry::snapshot`]), so a
/// report can be rendered from it without holding anything
/// ([`output_report`], [`list_report`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSnapshot {
    pub id: String,
    pub description: String,
    pub agent_type: String,
    pub state: AgentState,
    /// How long it has worked, over every run — the launch and each
    /// continuation — so the frame's two numbers both cover its whole life.
    pub runtime: Duration,
    /// How many tool calls it has started, over every run.
    pub tool_uses: usize,
    /// Each call's `Name(args)` one-liner, oldest first.
    pub calls: Vec<String>,
    /// Where each message it read arrived, and whether the user sent it, in
    /// order ([`AGENT_FOLLOW_UP_MARK`]).
    pub follow_ups: Vec<FollowUp>,
    /// What it said on its way, each where it said it, oldest first
    /// ([`AgentRegistry::record_update`]).
    pub updates: Vec<ProgressUpdate>,
    /// The run this snapshot describes — the one a report of it covers
    /// ([`AgentRegistry::report_settled`]).
    pub run: u64,
}

/// How far a waiting `agentoutput` has streamed an agent's timeline — how
/// many of its calls, the messages it read and its updates the cell has
/// shown ([`AgentRegistry::progress`], `docs/agents/agent-progress.md`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProgressCursor {
    calls: usize,
    follow_ups: usize,
    updates: usize,
}

impl ProgressCursor {
    /// Past everything `snapshot` holds: what the report will list, never
    /// streamed as new.
    #[must_use]
    pub fn at(snapshot: &AgentSnapshot) -> Self {
        Self {
            calls: snapshot.calls.len(),
            follow_ups: snapshot.follow_ups.len(),
            updates: snapshot.updates.len(),
        }
    }
}

/// What one poll of a waited-on agent found ([`AgentRegistry::progress`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// What it did past the cursor, one line each, in the order it did it.
    pub lines: Vec<String>,
    /// Its run is still going.
    pub running: bool,
}

/// What stopping an agent found ([`AgentRegistry::kill`],
/// [`AgentRegistry::stop`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stop {
    /// Its run had not settled, so this stopped it.
    pub was_live: bool,
    /// An `agentoutput` call was waiting on it and will report the stop
    /// itself — no completion notice is owed (`docs/agents/agent-tools.md`).
    pub watched: bool,
    /// The run it found — the one a note of the stop is tagged with
    /// (`docs/agents/agent-tools.md` *A report covers one run*).
    pub run: u64,
}

/// What became of an `agentsend` ([`AgentRegistry::resume`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resume {
    /// The agent is running: the message waits on its queue for its next
    /// round boundary.
    Queued,
    /// The agent had settled: its conversation is handed back to continue
    /// from — the message already on its queue, so the continuation's first
    /// round announces it — and the slot is busy again under `cancel`. The
    /// caller spawns the run.
    Continue {
        messages: Vec<ChatMessage>,
        cancel: CancelToken,
        agent_type: String,
    },
    /// The user's `x` stopped it, and a model may not undo that.
    StoppedByUser,
    /// The lead stopped it and its thread has not let go yet — try again in
    /// a moment.
    Stopping,
    /// No such agent here (or no longer).
    Unknown,
}

/// A message waiting for an agent's next round boundary.
#[derive(Debug, Clone)]
struct PendingInput {
    text: String,
    /// The user typed it into the agent's session view.
    from_user: bool,
    /// A note of this agent's own shell's, routed here unread (see
    /// [`RoutedNote`]).
    routed: Option<RoutedNote>,
}

/// One message an agent's loop took off its queue
/// ([`AgentRegistry::take_pending_inputs`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInput {
    pub text: String,
    /// The user typed it into the agent's session view. Their words alone run
    /// a skill by its `/name` (`docs/input/slash-skills.md`); the lead's and
    /// the app's notes are only read.
    pub from_user: bool,
}

impl PendingInput {
    fn lead(text: &str) -> Self {
        Self {
            text: text.to_string(),
            from_user: false,
            routed: None,
        }
    }
}

/// The messages an agent's loop took off its queue at one round boundary,
/// waiting to be marked where its stream announces them
/// ([`AgentRegistry::announce_read`], `docs/agents/agent-progress.md`).
#[derive(Debug)]
struct Drained {
    /// The marks still to place — one for the lead's messages, then each
    /// message the user sent, quoted ([`FollowUp::from_user`]). The first
    /// announcement places them all.
    marks: Vec<Option<String>>,
    /// The announcements still to come, one per message taken.
    announcements: usize,
}

/// A shell's note routed to the agent that launched it
/// ([`AgentRegistry::route_shell_note`]) — what its own call into that
/// session takes back while the note is unread (`docs/tools/bash-tools.md` *One
/// notice per exit*): a look takes back a `… is waiting for input` note it
/// just answered, and a call into a session that ended reports the exit
/// instead of being told it was already reported.
#[derive(Debug, Clone)]
struct RoutedNote {
    /// Its number, from the board's own count — what the loop holds the
    /// notice cell by, so a note taken back costs its cell too.
    seq: u64,
    /// The session it reports.
    shell: String,
    /// For an exit, what a claim needs.
    exit: Option<crate::background::ClaimedExit>,
}

/// Where [`AgentRegistry::route_shell_note`] sent a shell's note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Queued for the launching agent's next round boundary, as this note
    /// number — what the loop holds the notice cell by.
    Routed(u64),
    /// The launcher cannot hear it (settled, stopped): the shared board must
    /// take it, the note still owed.
    Unheard,
    /// A companion call already reported what the note says: none is owed.
    Covered,
}

/// One running subagent's shared slot: its cancel token, completion state,
/// stored conversation (for chat continuations), and pending chat inputs.
#[derive(Default)]
struct AgentSlot {
    cancel: CancelToken,
    /// The registered subagent type (`general-purpose` / `explore`) — a chat
    /// continuation rebuilds the same tool set from it.
    agent_type: String,
    /// The task label and the launch prompt — what `agentlist` names it by,
    /// and what the roster rebuilds a swept row from when the lead resumes it
    /// (`docs/agents/agent-tools.md`). Empty for an identity-free registration.
    description: String,
    prompt: String,
    /// The run (initial or a chat continuation) is still executing.
    busy: bool,
    /// The agent has settled at least once (a result/failure is stored).
    done: bool,
    /// It was stopped ([`AgentRegistry::kill`] or [`AgentRegistry::stop`]).
    killed: bool,
    /// …by the **user** — final, where the lead's `agentkill` is resumable.
    killed_by_user: bool,
    /// Each tool call it has started, as its `Name(args)` one-liner — the
    /// `agentoutput` summary ([`AgentRegistry::record_call`]).
    calls: Vec<String>,
    /// Where each message it read arrived, in calls made by then
    /// ([`AgentSnapshot::follow_ups`]).
    follow_ups: Vec<FollowUp>,
    /// How many of `follow_ups` came before the current run — the user's
    /// messages *this* run answered are the ones after it
    /// ([`AgentRegistry::user_messages`]).
    run_follow_ups: usize,
    /// The messages its loop has taken off the queue whose announcement the
    /// forwarder has not relayed yet, oldest first — marked once it has, so
    /// a mark is placed on the thread that records the calls and the
    /// updates ([`AgentRegistry::announce_read`]).
    drained: VecDeque<Drained>,
    /// What it said on its way, each where it said it — the report's
    /// `Agent: …` entries ([`AgentRegistry::record_update`]).
    updates: Vec<ProgressUpdate>,
    /// Which run is current: 0 for the launch, one more per continuation
    /// ([`restart`](Self::restart)) — what a settle, a report and a notice
    /// name, since a report covers one run (`docs/agents/agent-tools.md` *One
    /// notice per answer*).
    run: u64,
    /// When its current run started; `None` once settled, the run's length
    /// then added to `active`, the time its finished runs took.
    run_started: Option<Instant>,
    active: Duration,
    /// Its launch order — `agentlist` lists by it.
    launched: u64,
    /// Its settle order — retention evicts by it; `None` while running.
    settled: Option<u64>,
    /// How many `agentoutput` calls are waiting on it to settle.
    waiters: usize,
    /// The terminal event a settle **held** for those waiters to release
    /// ([`AgentRegistry::end_wait`]), and whether one of them reported the
    /// outcome it carries.
    held: Option<StreamEvent>,
    held_observed: bool,
    /// The runs whose terminal events went out **unobserved** and whose
    /// completion notices the loop has not posted yet — what a report of
    /// one of them cancels when it gets there first
    /// ([`AgentRegistry::report_settled`]). By run, since a report covers
    /// only the run it read.
    notices_owed: Vec<u64>,
    /// Its final response text (present once `done`, unless it failed).
    result: Option<String>,
    /// Its failure message (present once `done` when the run errored).
    failed: Option<String>,
    /// The full request message list at settle — a chat continuation resumes
    /// from here.
    messages: Option<Vec<ChatMessage>>,
    /// Messages awaiting delivery into the running loop (taken per round via
    /// the `pending_notices` seam), each remembering whether the user sent it.
    pending_inputs: Vec<PendingInput>,
    /// What the auto mode classifier is told of **this agent's** session, read
    /// under what the user told the lead (`docs/tools/permissions.md`). It
    /// lives here rather than on the agent's thread because the registry knows
    /// whose each message to the agent is, and because the Ctrl+D classifier
    /// page reads it from the event loop while that agent's session view is
    /// open. The thread adds what the agent does, and a chat continuation goes
    /// on in the same log, being the same agent's conversation.
    classifier: ClassifierLog,
}

impl AgentSlot {
    /// How long it has worked, over every run.
    fn runtime(&self) -> Duration {
        self.active
            + self
                .run_started
                .map_or(Duration::ZERO, |started| started.elapsed())
    }

    /// Freeze the runtime: the run is over, its length added to the rest.
    fn freeze_runtime(&mut self) {
        if let Some(started) = self.run_started.take() {
            self.active += started.elapsed();
        }
    }

    /// One message its loop read was announced on its stream: the first
    /// announcement of the oldest drain places that drain's marks after the
    /// calls recorded so far.
    fn announce_read(&mut self) {
        let at = self.calls.len();
        let Some(drained) = self.drained.front_mut() else {
            return;
        };
        self.follow_ups.extend(
            drained
                .marks
                .drain(..)
                .map(|from_user| FollowUp { at, from_user }),
        );
        drained.announcements = drained.announcements.saturating_sub(1);
        if drained.announcements == 0 {
            self.drained.pop_front();
        }
    }

    /// Mark every drain no announcement reached — the run is over, or
    /// starting again: a message the agent read is marked late rather than
    /// never.
    fn place_unannounced(&mut self) {
        let at = self.calls.len();
        for drained in self.drained.drain(..) {
            self.follow_ups.extend(
                drained
                    .marks
                    .into_iter()
                    .map(|from_user| FollowUp { at, from_user }),
            );
        }
    }

    /// Is its run still going — [`state`](Self::state)'s `Running`, read
    /// without copying an outcome?
    fn running(&self) -> bool {
        !self.killed && (self.busy || !self.done)
    }

    /// Where it stands — a stop outranks the outcome its thread reported
    /// late.
    fn state(&self) -> AgentState {
        if self.killed {
            return AgentState::Stopped {
                by_user: self.killed_by_user,
            };
        }
        if self.running() {
            return AgentState::Running;
        }
        match &self.failed {
            Some(error) => AgentState::Failed(error.clone()),
            None => AgentState::Done(self.result.clone().unwrap_or_default()),
        }
    }

    fn snapshot(&self, id: &str) -> AgentSnapshot {
        AgentSnapshot {
            id: id.to_string(),
            description: self.description.clone(),
            agent_type: self.agent_type.clone(),
            state: self.state(),
            runtime: self.runtime(),
            tool_uses: self.calls.len(),
            calls: self.calls.clone(),
            follow_ups: self.follow_ups.clone(),
            updates: self.updates.clone(),
            run: self.run,
        }
    }

    /// Begin a new run on this slot — a continuation: busy again under a
    /// fresh cancel token, the last outcome and any stop cleared, the clock
    /// restarted.
    fn restart(&mut self) -> CancelToken {
        let cancel = CancelToken::new();
        self.cancel = cancel.clone();
        self.busy = true;
        self.done = false;
        self.killed = false;
        self.killed_by_user = false;
        self.result = None;
        self.failed = None;
        self.run_started = Some(Instant::now());
        self.settled = None;
        self.place_unannounced();
        self.run_follow_ups = self.follow_ups.len();
        self.run += 1;
        cancel
    }

    /// May retention let it go? Settled, with nothing still owed on it — no
    /// waiter, no held event.
    fn evictable(&self) -> Option<u64> {
        (!self.busy && self.waiters == 0 && self.held.is_none())
            .then_some(self.settled)
            .flatten()
    }
}

struct Inner {
    /// The launch counter mixed into each id roll.
    next_id: u64,
    /// The order counter launches and settles are stamped from.
    seq: u64,
    slots: HashMap<String, AgentSlot>,
}

impl Inner {
    /// The next order stamp.
    fn stamp(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// Let go of the oldest settled agents past [`AGENT_RETAINED_MAX`]
    /// (`docs/agents/agent-tools.md` *Retention*).
    fn evict_settled(&mut self) {
        let mut settled: Vec<(u64, String)> = self
            .slots
            .iter()
            .filter_map(|(id, slot)| slot.evictable().map(|seq| (seq, id.clone())))
            .collect();
        if settled.len() <= AGENT_RETAINED_MAX {
            return;
        }
        settled.sort_unstable();
        let excess = settled.len() - AGENT_RETAINED_MAX;
        for (_, id) in settled.into_iter().take(excess) {
            self.slots.remove(&id);
        }
    }
}

/// What [`AgentRegistry::post_notice`] did with one of an agent's
/// unobserved settles (`docs/agents/agent-tools.md` *One notice per answer*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticePost {
    /// An `agentoutput` report already handed the lead this answer: nothing
    /// was posted, and no notice cell is owed.
    Covered,
    /// Owed: posted on the board as this
    /// [`seq`](crate::background::PendingNotice::seq) — `None` when the
    /// settle carried no notice to post.
    Posted(Option<u64>),
}

/// The shared subagent registry (see the module docs). Cloneable like the
/// background registry; the boundary (`main.rs`) creates it with the agent
/// channel's sender and hands clones to the backend.
#[derive(Clone)]
pub struct AgentRegistry {
    inner: Arc<Mutex<Inner>>,
    events: UnboundedSender<AgentEvent>,
    /// The wakers of the lead's waits on its agents, woken at every change
    /// they read ([`on_change`](AgentRegistry::on_change)).
    changes: Wakes,
}

/// How the lead's wait on a foreground group ended
/// ([`AgentRegistry::wait_for_group`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupWait {
    /// Every agent of the group settled.
    Settled,
    /// The lead's turn was cancelled (Esc): what still runs is the caller's
    /// to stop.
    Cancelled,
    /// The user's Ctrl+B: the group moves to the background, still running.
    HandedOff,
}

impl std::fmt::Debug for AgentRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentRegistry").finish_non_exhaustive()
    }
}

impl AgentRegistry {
    /// A registry that reports subagent events on `events`.
    #[must_use]
    pub fn new(events: UnboundedSender<AgentEvent>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                next_id: 0,
                seq: 0,
                slots: HashMap::new(),
            })),
            events,
            changes: Wakes::default(),
        }
    }

    /// Register a fresh subagent of `agent_type` that names no task — a
    /// scripted launch, a test. See [`register_agent`](Self::register_agent).
    #[must_use]
    pub fn register(&self, agent_type: &str) -> (String, CancelToken) {
        self.register_agent(agent_type, "", "")
    }

    /// Register a fresh subagent of `agent_type`, launched to do
    /// `description` with `prompt`: allocate its id (collision re-roll) and
    /// its cancel token, and keep what it was launched as for the lead's
    /// companions (`docs/agents/agent-tools.md`). The caller spawns the thread.
    #[must_use]
    pub fn register_agent(
        &self,
        agent_type: &str,
        description: &str,
        prompt: &str,
    ) -> (String, CancelToken) {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let id = loop {
            let seed = entropy_seed(inner.next_id);
            inner.next_id = inner.next_id.wrapping_add(1);
            let id = agent_id(seed);
            if !inner.slots.contains_key(&id) {
                break id;
            }
        };
        let cancel = CancelToken::new();
        let launched = inner.stamp();
        let classifier = ClassifierLog::new();
        classifier.update(|log| log.push_task(prompt));
        inner.slots.insert(
            id.clone(),
            AgentSlot {
                classifier,
                cancel: cancel.clone(),
                busy: true,
                agent_type: agent_type.to_string(),
                description: description.to_string(),
                prompt: prompt.to_string(),
                run_started: Some(Instant::now()),
                launched,
                ..AgentSlot::default()
            },
        );
        inner.evict_settled();
        (id, cancel)
    }

    /// The task `id` was launched to do — what a companion's cell header
    /// names the agent by (`tools::summarize_call_naming`). `None` for an id
    /// nothing answers to, or one registered without a task.
    #[must_use]
    pub fn description(&self, id: &str) -> Option<String> {
        let inner = self.inner.lock().expect("agent registry poisoned");
        inner
            .slots
            .get(id)
            .map(|slot| slot.description.clone())
            .filter(|description| !description.is_empty())
    }

    /// Record a tool call `id` started, as its `Name(args)` one-liner — the
    /// forwarder's, at each `ToolStart`, so `agentoutput` can summarize what
    /// the agent has been doing (`docs/agents/agent-tools.md`).
    pub fn record_call(&self, id: &str, header: &str) {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        if let Some(slot) = inner.slots.get_mut(id) {
            slot.calls.push(header.to_string());
            self.changes.ring();
        }
    }

    /// Record a run of text `id` said before doing more — a progress update
    /// — where it said it: after the calls and the messages recorded so far
    /// (`docs/agents/agent-progress.md`). Trimmed and cut at
    /// [`AGENT_REPORT_UPDATE_CHARS`]; a blank run is no update. The
    /// forwarder's, through [`RunRecorder`].
    pub fn record_update(&self, id: &str, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let text = cut_chars(text, AGENT_REPORT_UPDATE_CHARS);
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        if let Some(slot) = inner.slots.get_mut(id) {
            let (at, read) = (slot.calls.len(), slot.follow_ups.len());
            slot.updates.push(ProgressUpdate { at, read, text });
            self.changes.ring();
        }
    }

    /// What `id` did past `cursor` — each call, message and update recorded
    /// since, one line each, in the order it did them — and whether its run
    /// is still going, the cursor moved past what is returned. A waiting
    /// `agentoutput` reads this at every change the registry rings, so it
    /// reads the slot under the lock and copies only what is new, never the
    /// agent's whole history as a [`snapshot`](Self::snapshot) would. `None`
    /// for an id nothing answers to.
    #[must_use]
    pub fn progress(&self, id: &str, cursor: &mut ProgressCursor) -> Option<Progress> {
        let inner = self.inner.lock().expect("agent registry poisoned");
        let slot = inner.slots.get(id)?;
        let lines = timeline(&slot.calls, &slot.follow_ups, &slot.updates, *cursor)
            .iter()
            .map(stream_line)
            .collect();
        *cursor = ProgressCursor {
            calls: slot.calls.len(),
            follow_ups: slot.follow_ups.len(),
            updates: slot.updates.len(),
        };
        Some(Progress {
            lines,
            running: slot.running(),
        })
    }

    /// `id` as the lead's companions see it, taken at one instant.
    #[must_use]
    pub fn snapshot(&self, id: &str) -> Option<AgentSnapshot> {
        let inner = self.inner.lock().expect("agent registry poisoned");
        inner.slots.get(id).map(|slot| slot.snapshot(id))
    }

    /// Every agent the registry holds — the running ones and the retained
    /// settled ones — in launch order (`agentlist`).
    #[must_use]
    pub fn snapshots(&self) -> Vec<AgentSnapshot> {
        let inner = self.inner.lock().expect("agent registry poisoned");
        let mut slots: Vec<(&String, &AgentSlot)> = inner.slots.iter().collect();
        slots.sort_unstable_by_key(|(_, slot)| slot.launched);
        slots
            .into_iter()
            .map(|(id, slot)| slot.snapshot(id))
            .collect()
    }

    /// An `agentoutput` call starts waiting on `id` to settle: a settle that
    /// lands meanwhile holds its terminal event for the wait to release
    /// ([`end_wait`](Self::end_wait)). `false` for an id nothing answers to.
    #[must_use]
    pub fn begin_wait(&self, id: &str) -> bool {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let Some(slot) = inner.slots.get_mut(id) else {
            return false;
        };
        slot.waiters += 1;
        true
    }

    /// The wait on `id` is over: read where the agent stands **and**, in the
    /// same locked step, release a terminal event its settle held — marked
    /// observed when this wait reports the settled outcome (`reporting`: the
    /// call will hand the lead what it read; a cancelled one won't). Taking
    /// both at one instant is the point: a settle the wait did not see
    /// cannot be marked observed, and one it did cannot be noticed twice
    /// (`docs/agents/agent-tools.md` *One notice per answer*).
    pub fn end_wait(&self, id: &str, reporting: bool) -> Option<AgentSnapshot> {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let slot = inner.slots.get_mut(id)?;
        slot.waiters = slot.waiters.saturating_sub(1);
        let snapshot = slot.snapshot(id);
        // A held event is a settled run's (a run that starts over releases it
        // first), so a reporting wait is reporting exactly that outcome.
        if reporting && slot.held.is_some() {
            slot.held_observed = true;
        }
        if slot.waiters == 0
            && let Some(event) = slot.held.take()
        {
            let observed = std::mem::take(&mut slot.held_observed);
            if !observed {
                slot.notices_owed.push(slot.run);
            }
            let _ = self.events.send(AgentEvent::Settled {
                id: id.to_string(),
                event,
                observed,
                run: slot.run,
            });
        }
        Some(snapshot)
    }

    /// Release a terminal event still held for a waiter, unobserved — a run
    /// is about to start over, and its events must never overtake the last
    /// run's end on the channel.
    fn release_held(&self, id: &str, slot: &mut AgentSlot) {
        if let Some(event) = slot.held.take() {
            slot.held_observed = false;
            slot.notices_owed.push(slot.run);
            let _ = self.events.send(AgentEvent::Settled {
                id: id.to_string(),
                event,
                observed: false,
                run: slot.run,
            });
        }
    }

    /// `id`'s own classifier log, for the agent's thread to write to. `None`
    /// once the slot is gone.
    #[must_use]
    pub fn classifier_log(&self, id: &str) -> Option<ClassifierLog> {
        let inner = self.inner.lock().expect("agent registry poisoned");
        inner.slots.get(id).map(|slot| slot.classifier.clone())
    }

    /// `id`'s classifier context, rendered — exactly what its own auto-mode
    /// verdicts are reviewed against. This is what the Ctrl+D classifier page
    /// shows while that agent's session view is open; `None` for an agent the
    /// registry no longer holds, which the page renders as its empty
    /// placeholder rather than falling back to the lead's log
    /// (`docs/tools/permissions.md`).
    #[must_use]
    pub fn classifier_context(&self, id: &str) -> Option<String> {
        // Take the log first, so the registry lock is released before the
        // log's own is acquired: the draw tick calls this every frame the
        // classifier page is open, and it must never queue behind the whole
        // map while an agent thread records a call.
        Some(self.classifier_log(id)?.render())
    }

    /// The registered subagent type (for a chat continuation's tool set).
    #[must_use]
    pub fn agent_type(&self, id: &str) -> String {
        let inner = self.inner.lock().expect("agent registry poisoned");
        inner
            .slots
            .get(id)
            .map(|slot| slot.agent_type.clone())
            .unwrap_or_else(|| GENERAL_PURPOSE.to_string())
    }

    /// Send one subagent event to the loop (used by the forwarder threads).
    pub fn send(&self, event: AgentEvent) {
        let _ = self.events.send(event);
    }

    /// A run finished with no end to deliver: [`settle`](Self::settle) with
    /// none. A run that ended on its own sends its end through `settle`,
    /// which names the run; sent ahead of it, the end names none
    /// (`docs/agents/agent-tools.md` *A report covers one run*).
    pub fn finish(&self, id: &str, outcome: Result<String, String>, messages: Vec<ChatMessage>) {
        self.settle(id, outcome, messages, None);
    }

    /// A run finished: store its outcome + final message list so the parent's
    /// wait loop resolves and a chat continuation can resume — and deliver
    /// its `terminal` event (`docs/agents/agent-tools.md` *One notice per answer*):
    /// sent here, **under the lock**, so whoever sees the agent done (the
    /// foreground group's wait loop) knows the event is already queued; or,
    /// with an `agentoutput` waiting, held for that wait to release once it
    /// has read the outcome. A slot already killed keeps its killed outcome
    /// (the thread noticed late).
    pub fn settle(
        &self,
        id: &str,
        outcome: Result<String, String>,
        messages: Vec<ChatMessage>,
        terminal: Option<StreamEvent>,
    ) {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let seq = inner.stamp();
        if let Some(slot) = inner.slots.get_mut(id) {
            slot.place_unannounced();
            slot.busy = false;
            slot.done = true;
            slot.messages = Some(messages);
            slot.freeze_runtime();
            slot.settled = Some(seq);
            if !slot.killed {
                match outcome {
                    Ok(result) => slot.result = Some(result),
                    Err(error) => slot.failed = Some(error),
                }
            }
            if let Some(event) = terminal {
                if slot.waiters > 0 {
                    slot.held = Some(event);
                } else {
                    slot.notices_owed.push(slot.run);
                    let _ = self.events.send(AgentEvent::Settled {
                        id: id.to_string(),
                        event,
                        observed: false,
                        run: slot.run,
                    });
                }
            }
            self.changes.ring();
        }
        inner.evict_settled();
    }

    /// The **user** stops one agent (the roster's `x`, Esc on its foreground
    /// group): cancel its token and mark it killed **and settled**, so the
    /// parent's wait loop resolves at once instead of waiting for the thread
    /// to notice (a blocking read can take seconds). Final: the lead may not
    /// resume it. Reports whether the agent was live, and whether a waiting
    /// `agentoutput` will report the stop — read in the same locked step, so
    /// the notice the stop would owe is never owed twice.
    pub fn kill(&self, id: &str) -> Stop {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let seq = inner.stamp();
        let Some(slot) = inner.slots.get_mut(id) else {
            return Stop::default();
        };
        slot.cancel.cancel();
        // Nothing will read them now, and the roster drops their rows.
        slot.pending_inputs.clear();
        let was_live = !slot.done;
        if was_live {
            slot.freeze_runtime();
            slot.settled = Some(seq);
        }
        slot.killed = true;
        slot.killed_by_user = true;
        slot.done = true;
        self.changes.ring();
        Stop {
            was_live,
            watched: was_live && slot.waiters > 0,
            run: slot.run,
        }
    }

    /// The **lead** stops one agent (`agentkill`): cancelled and settled like
    /// the user's [`kill`](Self::kill), but its conversation stays resumable,
    /// and — since a cancelled loop sends nothing of its own — the loop is
    /// told ([`AgentEvent::Stopped`]). An agent already settled is left as it
    /// was (`was_live: false`). `None` for an id nothing answers to.
    ///
    /// Either way the lead's result says the run is over — the stop's report,
    /// or that nothing was running — so the note that the user started the
    /// run, still on `board` unread, would contradict it afterwards: it says
    /// the agent runs and that a notice will come. It is taken back in the
    /// same locked step (`docs/agents/agent-tools.md` *A resume is news when it
    /// starts*); a run that ended on its own still sends its completion.
    pub fn stop(
        &self,
        id: &str,
        board: Option<&crate::background::BackgroundRegistry>,
    ) -> Option<Stop> {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let seq = inner.stamp();
        let slot = inner.slots.get_mut(id)?;
        if let Some(board) = board {
            board.retract_agent_resume_notice(id);
        }
        if slot.done {
            return Some(Stop {
                run: slot.run,
                ..Stop::default()
            });
        }
        slot.cancel.cancel();
        // The roster drops their rows: a resume delivers only its own message.
        slot.pending_inputs.clear();
        slot.freeze_runtime();
        slot.settled = Some(seq);
        slot.killed = true;
        slot.killed_by_user = false;
        slot.done = true;
        self.changes.ring();
        let _ = self.events.send(AgentEvent::Stopped { id: id.to_string() });
        Some(Stop {
            was_live: true,
            watched: false,
            run: slot.run,
        })
    }

    /// Stop every agent (quit).
    pub fn kill_all(&self) {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        for slot in inner.slots.values_mut() {
            slot.cancel.cancel();
            slot.killed = true;
            slot.killed_by_user = true;
            slot.done = true;
        }
        self.changes.ring();
    }

    /// Stop every agent **and forget them** — `/clear`: the conversation that
    /// knew their ids is gone, so nothing may list or resume them
    /// (`docs/agents/agent-tools.md` *Retention*).
    pub fn clear(&self) {
        self.kill_all();
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        inner.slots.clear();
        self.changes.ring();
    }

    /// Deliver an `agentsend` (`docs/agents/agent-tools.md`): onto a running
    /// agent's queue for its next round boundary, or — for a settled one —
    /// as the start of a **continuation** of its stored conversation, the
    /// message queued for that run's first round to announce. The roster is
    /// told of a continuation before it starts ([`AgentEvent::Resumed`]). A
    /// stop by the user is final; a stop by the lead resumes once its thread
    /// has let go.
    pub fn resume(&self, id: &str, text: &str) -> Resume {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let Some(slot) = inner.slots.get_mut(id) else {
            return Resume::Unknown;
        };
        if slot.killed_by_user {
            return Resume::StoppedByUser;
        }
        if slot.busy {
            if slot.killed {
                return Resume::Stopping;
            }
            slot.pending_inputs.push(PendingInput::lead(text));
            return Resume::Queued;
        }
        let Some(messages) = slot.messages.take() else {
            return Resume::Unknown;
        };
        self.release_held(id, slot);
        slot.pending_inputs.push(PendingInput::lead(text));
        let cancel = slot.restart();
        let _ = self.events.send(AgentEvent::Resumed {
            id: id.to_string(),
            description: slot.description.clone(),
            agent_type: slot.agent_type.clone(),
            prompt: slot.prompt.clone(),
        });
        Resume::Continue {
            messages,
            cancel,
            agent_type: slot.agent_type.clone(),
        }
    }

    /// Drop an agent's slot entirely (its roster entry was swept).
    pub fn remove(&self, id: &str) {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        inner.slots.remove(id);
        self.changes.ring();
    }

    /// Has this agent's current run settled (finished, failed, or killed)?
    #[must_use]
    pub fn is_done(&self, id: &str) -> bool {
        let inner = self.inner.lock().expect("agent registry poisoned");
        inner.slots.get(id).is_none_or(|slot| slot.done)
    }

    /// Wake `waker` at every change a lead waiting on its agents reads — a
    /// call, an update or a message one of them reads, a settle, a stop, a
    /// slot let go — until the guard drops: what lets those waits sleep
    /// rather than poll the registry (`docs/performance/idle-cpu.md`).
    #[must_use = "the waker is disarmed as soon as the guard drops"]
    pub fn on_change(&self, waker: &Waker) -> Armed {
        self.changes.arm(waker)
    }

    /// The lead's wait on a foreground group (`docs/agents/agent-tool.md`):
    /// until every agent in `ids` has settled, the lead's `cancel` trips
    /// (Esc), or the user's Ctrl+B on `background` moves the group to the
    /// background, looked at in that order. It sleeps between looks, woken
    /// by the registry, the cancel and the latch themselves, so a group
    /// held up by a prompt nobody answers costs the lead's thread nothing
    /// (`docs/performance/idle-cpu.md`).
    pub fn wait_for_group(
        &self,
        ids: &[&str],
        cancel: &CancelToken,
        background: Option<&crate::background::BackgroundRegistry>,
    ) -> GroupWait {
        let bell = Bell::new();
        let waker = bell.waker();
        let _changes = self.on_change(&waker);
        let _cancel = cancel.wake_on_cancel(&waker);
        let _handoff = background.map(|board| board.on_background_request(&waker));
        loop {
            if ids.iter().all(|id| self.is_done(id)) {
                return GroupWait::Settled;
            }
            if cancel.is_cancelled() {
                return GroupWait::Cancelled;
            }
            if background
                .is_some_and(crate::background::BackgroundRegistry::take_background_request)
            {
                return GroupWait::HandedOff;
            }
            bell.wait(None);
        }
    }

    /// Was this agent stopped by the user?
    #[must_use]
    pub fn is_killed(&self, id: &str) -> bool {
        let inner = self.inner.lock().expect("agent registry poisoned");
        inner.slots.get(id).is_some_and(|slot| slot.killed)
    }

    /// The settled outcome for the parent's tool result: `Ok(final response)`
    /// / `Err(error)` — `Err("stopped by the user")` for a kill, `None` while
    /// still running.
    #[must_use]
    pub fn outcome(&self, id: &str) -> Option<Result<String, String>> {
        let inner = self.inner.lock().expect("agent registry poisoned");
        let slot = inner.slots.get(id)?;
        if !slot.done {
            return None;
        }
        if slot.killed {
            return Some(Err("stopped by the user".to_string()));
        }
        if let Some(error) = &slot.failed {
            return Some(Err(error.clone()));
        }
        Some(Ok(slot.result.clone().unwrap_or_default()))
    }

    /// Queue a message for a **running** agent — delivered into its loop at
    /// the next round boundary (the `pending_notices` seam). Returns `false`
    /// when the agent isn't currently running a turn (the caller should spawn
    /// a continuation instead). The lead's and the system's door: a
    /// background shell's completion routed to the agent that launched it.
    /// A message the user typed takes
    /// [`queue_user_input`](Self::queue_user_input).
    #[must_use]
    pub fn queue_input(&self, id: &str, text: &str) -> bool {
        self.queue(id, PendingInput::lead(text))
    }

    /// [`queue_input`](Self::queue_input) for a message the **user** typed
    /// into the agent's session view — remembered as theirs, so the lead is
    /// told who wrote it (`docs/agents/agent-tools.md`).
    #[must_use]
    pub fn queue_user_input(&self, id: &str, text: &str) -> bool {
        self.queue(
            id,
            PendingInput {
                text: text.to_string(),
                from_user: true,
                routed: None,
            },
        )
    }

    /// Route the note of shell `shell` — one this agent launched, which
    /// exited or stopped to ask for input — onto the agent's queue
    /// (`docs/agents/agent-tool.md`), asking the board under this registry's lock
    /// whether it is still owed ([`BackgroundRegistry::take_shell_notice`]):
    /// a companion call can never claim the exit in between, and an owed
    /// exit's claim details travel with the note so the agent's own call can
    /// claim it from here ([`claim_routed_exit`](Self::claim_routed_exit)).
    ///
    /// [`BackgroundRegistry::take_shell_notice`]: crate::background::BackgroundRegistry::take_shell_notice
    pub fn route_shell_note(
        &self,
        id: &str,
        shell: &str,
        text: &str,
        waiting: bool,
        board: &crate::background::BackgroundRegistry,
    ) -> Route {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let Some(slot) = inner
            .slots
            .get_mut(id)
            .filter(|slot| slot.busy && !slot.killed)
        else {
            return Route::Unheard;
        };
        match board.take_shell_notice(shell, waiting) {
            crate::background::ShellNotice::Covered => Route::Covered,
            crate::background::ShellNotice::Owed { seq, exit } => {
                slot.pending_inputs.push(PendingInput {
                    text: text.to_string(),
                    from_user: false,
                    routed: Some(RoutedNote {
                        seq,
                        shell: shell.to_string(),
                        exit,
                    }),
                });
                Route::Routed(seq)
            }
        }
    }

    /// Agent `id`'s own call named shell `shell`, which exited with its note
    /// still in the agent's queue, unread: take the note back and hand over
    /// what the call's report of the exit needs, with the note's number.
    /// `None` once the agent's loop has read it — then it was reported.
    pub fn claim_routed_exit(
        &self,
        id: &str,
        shell: &str,
    ) -> Option<(crate::background::ClaimedExit, u64)> {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let pending = &mut inner.slots.get_mut(id)?.pending_inputs;
        let index = pending.iter().position(|input| {
            input
                .routed
                .as_ref()
                .is_some_and(|note| note.shell == shell && note.exit.is_some())
        })?;
        let note = pending.remove(index).routed?;
        Some((note.exit?, note.seq))
    }

    /// Agent `id`'s own call just looked at shell `shell`: take back the
    /// shell's notes still unread in its queue — a `… is waiting for input`
    /// note says nothing the look did not show, and would reach the agent
    /// only after its answer. Their numbers, so the cells held for them go
    /// too.
    pub fn withdraw_routed_notes(&self, id: &str, shell: &str) -> Vec<u64> {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let Some(slot) = inner.slots.get_mut(id) else {
            return Vec::new();
        };
        let mut seqs = Vec::new();
        slot.pending_inputs.retain(|input| match &input.routed {
            Some(note) if note.shell == shell => {
                seqs.push(note.seq);
                false
            }
            _ => true,
        });
        seqs
    }

    fn queue(&self, id: &str, input: PendingInput) -> bool {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        match inner.slots.get_mut(id) {
            Some(slot) if slot.busy && !slot.killed => {
                slot.pending_inputs.push(input);
                true
            }
            _ => false,
        }
    }

    /// Drain the pending chat inputs for one agent (its loop calls this per
    /// round).
    #[must_use]
    pub fn take_pending_inputs(&self, id: &str) -> Vec<AgentInput> {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let Some(slot) = inner.slots.get_mut(id) else {
            return Vec::new();
        };
        let taken = std::mem::take(&mut slot.pending_inputs);
        // Read now, at this round boundary — one mark for the lead's
        // messages, one per message the user sent, each quoted
        // (docs/agents/agent-tools.md). Placed where the stream announces them, not
        // here: this is the agent's own thread, and the forwarder recording
        // its calls can still be relaying the round before
        // (docs/agents/agent-progress.md).
        if !taken.is_empty() {
            let lead = taken.iter().any(|input| !input.from_user).then_some(None);
            let users = taken
                .iter()
                .filter(|input| input.from_user)
                .map(|input| Some(input.text.clone()));
            slot.drained.push_back(Drained {
                marks: lead.into_iter().chain(users).collect(),
                announcements: taken.len(),
            });
        }
        // Whose words they are decides what they can authorize
        // (docs/tools/permissions.md), and a routed note is nobody's: of the
        // end it tells, the log has only how it went.
        slot.classifier.update(|log| {
            for input in &taken {
                if input.from_user {
                    log.push_request(&input.text);
                } else if let Some(note) = &input.routed {
                    if let Some(exit) = &note.exit {
                        let how = crate::background::Ending::Work {
                            kind: crate::app::BgKind::Shell,
                            code: exit.code,
                            stopper: exit.stopper,
                        };
                        log.record_ended(&note.shell, &exit.command, how);
                    }
                } else {
                    log.push_task(&input.text);
                }
            }
        });
        taken
            .into_iter()
            .map(|input| AgentInput {
                text: input.text,
                from_user: input.from_user,
            })
            .collect()
    }

    /// The words alone of what [`take_pending_inputs`](Self::take_pending_inputs)
    /// hands over, for a test that reads nothing else.
    #[cfg(test)]
    pub(crate) fn take_pending_texts(&self, id: &str) -> Vec<String> {
        self.take_pending_inputs(id)
            .into_iter()
            .map(|input| input.text)
            .collect()
    }

    /// The forwarder relayed `id`'s announcement of one message its loop read
    /// (`StreamEvent::Steered`): the first announcement of a drain places
    /// that drain's marks after the calls relayed before it. The forwarder
    /// records the calls and the updates too, so the three land in the order
    /// the stream carried them, however far behind the loop it runs
    /// (`docs/agents/agent-progress.md`).
    pub fn announce_read(&self, id: &str) {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        if let Some(slot) = inner.slots.get_mut(id) {
            slot.announce_read();
            self.changes.ring();
        }
    }

    /// Mark that `id` read a message the user sent **outside** its queue — a
    /// session-view chat that continues it with the message already in its
    /// conversation (`spawn_agent_chat`); a queued one is marked where its
    /// stream announces it ([`announce_read`](Self::announce_read)).
    ///
    /// `answers` is the last message of that conversation, when the user could
    /// read it before they wrote: a "yes" is shown to auto mode's reviewer
    /// with the agent's question (docs/tools/permissions.md).
    pub fn note_user_message(&self, id: &str, text: &str, answers: Option<&ChatMessage>) {
        let said = answers
            .filter(|last| last.role == "assistant" && last.tool_calls.is_empty())
            .map(|last| crate::llm::flatten_text(&last.content));
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        if let Some(slot) = inner.slots.get_mut(id) {
            let at = slot.calls.len();
            slot.follow_ups.push(FollowUp {
                at,
                from_user: Some(text.to_string()),
            });
            slot.classifier.update(|log| match said {
                Some(said) => log.push_reply(text, &said),
                None => log.push_request(text),
            });
            self.changes.ring();
        }
    }

    /// The messages the user sent `id` that its **current run** has read —
    /// what the run's answer is told it answered (the foreground result's
    /// note, `user_messages_note`). Empty for an unknown id.
    #[must_use]
    pub fn user_messages(&self, id: &str) -> Vec<String> {
        let inner = self.inner.lock().expect("agent registry poisoned");
        inner.slots.get(id).map_or_else(Vec::new, |slot| {
            let placed = slot.follow_ups[slot.run_follow_ups.min(slot.follow_ups.len())..]
                .iter()
                .filter_map(|follow_up| follow_up.from_user.clone());
            // Read already, though not marked yet: a stop can be read before
            // the forwarder relays the announcement.
            let unannounced = slot
                .drained
                .iter()
                .flat_map(|drained| drained.marks.iter().flatten().cloned());
            placed.chain(unannounced).collect()
        })
    }

    /// Does `id` still hold a message nobody has delivered?
    ///
    /// The **settle guard** (`docs/input/queue.md`): a slot stays `busy` between its
    /// loop's last drain and [`finish`](Self::finish), so a message typed in
    /// that window is accepted by [`queue_input`](Self::queue_input) and then
    /// read by nobody — the loop is over, and the roster's terminal event may
    /// already have been folded, so the boundary's own reconciliation has been
    /// and gone. The run's thread asks this before exiting and continues
    /// itself when the answer is yes.
    #[must_use]
    pub fn has_pending_inputs(&self, id: &str) -> bool {
        let inner = self.inner.lock().expect("agent registry poisoned");
        inner
            .slots
            .get(id)
            .is_some_and(|slot| !slot.pending_inputs.is_empty())
    }

    /// Take the **last** message queued into this agent's loop back — Alt+Up's
    /// pull into the composer inside its session view, and
    /// [`SteerQueue::take_last`](crate::steer::SteerQueue::take_last)'s twin.
    /// `None` once the round boundary has drained it, which is the only
    /// honest answer: a message the loop has read is in its context now.
    /// Only the **user's** own: a message the lead queued (`agentsend`, a
    /// routed shell note) has no row and no composer to come back to, so
    /// taking it would drop it silently.
    pub fn take_last_input(&self, id: &str) -> Option<String> {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let pending = &mut inner.slots.get_mut(id)?.pending_inputs;
        let index = pending.iter().rposition(|input| input.from_user)?;
        Some(pending.remove(index).text)
    }

    /// An `agentoutput` call handed the lead the outcome of `id`'s run `run`
    /// (`docs/agents/agent-tools.md` *One notice per answer*): the completion
    /// notice saying the same must not reach it too. Not posted yet — the
    /// loop's [`post_notice`](Self::post_notice) is told to skip it; posted
    /// and still on `board` — taken back, the board remembering its number
    /// so the cell the loop holds for it is dropped too
    /// ([`BackgroundRegistry::take_retracted`]), as is any other note of the
    /// run's end posted meanwhile (the user's stop); already taken by the
    /// lead — nothing to do, this was a re-read. Under the registry lock, as
    /// the loop's post is, so the two can never cross.
    ///
    /// Only that run's: an earlier run's completion still unread on `board`
    /// says what the report does not — the user's message can start the
    /// next run the instant one ends, and a wait then reports the run after
    /// — so it is taken off the board and **returned**, oldest first, for
    /// the report to carry rather than lost or delivered after the newer
    /// answer. (One the loop has not posted yet stays owed, and reaches the
    /// lead as a notice.)
    ///
    /// The note that the user started the run, still unread, goes too —
    /// whichever way the completion stood — since read after the answer it
    /// would say the agent runs. Not when the agent has started over since
    /// the report read it: that note is about a run the lead has not heard
    /// of (`docs/agents/agent-tools.md` *A resume is news when it starts*).
    ///
    /// [`BackgroundRegistry::take_retracted`]: crate::background::BackgroundRegistry::take_retracted
    #[must_use]
    pub fn report_settled(
        &self,
        id: &str,
        run: u64,
        board: Option<&crate::background::BackgroundRegistry>,
    ) -> Vec<String> {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let Some(slot) = inner.slots.get_mut(id) else {
            return Vec::new();
        };
        if slot.done
            && let Some(board) = board
        {
            board.retract_agent_resume_notice(id);
        }
        if let Some(at) = slot.notices_owed.iter().position(|owed| *owed == run) {
            slot.notices_owed.remove(at);
        }
        let Some(board) = board else {
            return Vec::new();
        };
        board.retract_agent_notice(id, run);
        board.take_earlier_agent_notices(id, run)
    }

    /// The loop handled the **unobserved** settle of `id`'s run `run`: post
    /// its completion notice on `board` when it owes one (`note`), tagged
    /// with the run — unless a report already handed the lead that answer
    /// ([`report_settled`](Self::report_settled)). Called for every such
    /// settle, a notice owed or not, so each one is accounted for once.
    /// [`NoticePost::Covered`] when a report covered it: no notice cell is
    /// owed either.
    #[must_use]
    pub fn post_notice(
        &self,
        id: &str,
        run: u64,
        board: &crate::background::BackgroundRegistry,
        note: Option<crate::background::Note>,
    ) -> NoticePost {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        if let Some(slot) = inner.slots.get_mut(id) {
            let Some(at) = slot.notices_owed.iter().position(|owed| *owed == run) else {
                return NoticePost::Covered;
            };
            slot.notices_owed.remove(at);
        }
        NoticePost::Posted(note.map(|note| board.post_agent_notice(note, id, Some(run))))
    }

    /// Post the note that the user started `id` again on `board`
    /// — only while that run is going, and under the registry lock, where a
    /// report of the run's end and the lead's stop take the note back too
    /// ([`report_settled`](Self::report_settled), [`stop`](Self::stop)), so
    /// the three never cross (`docs/agents/agent-tools.md` *A resume is news when it
    /// starts*). A run already over owes no such note: its completion notice
    /// names the user's messages as well, and the report of a stop the lead
    /// made first marks them. The note's board number, or `None` when nothing
    /// was posted.
    #[must_use]
    pub fn post_resume_notice(
        &self,
        id: &str,
        board: &crate::background::BackgroundRegistry,
        note: crate::background::Note,
    ) -> Option<u64> {
        let inner = self.inner.lock().expect("agent registry poisoned");
        let slot = inner.slots.get(id)?;
        (!slot.done).then(|| board.post_agent_resume_notice(note, id, slot.run))
    }

    /// Can this agent take a **new turn** right now — settled, not stopped,
    /// and with a stored conversation a continuation can resume from? The
    /// question the Tab follow-up queue's dispatch asks before it hands a
    /// message over (`docs/input/queue.md`): the registry is the only honest
    /// answer, exactly as it is for [`spawn_agent_chat`], and asking it is
    /// what keeps a follow-up its **own** turn instead of a steer folded into
    /// a run that is still going.
    ///
    /// [`spawn_agent_chat`]: crate::stream::ReplySource::spawn_agent_chat
    #[must_use]
    pub fn ready_for_turn(&self, id: &str) -> bool {
        let inner = self.inner.lock().expect("agent registry poisoned");
        inner
            .slots
            .get(id)
            .is_some_and(|slot| !slot.busy && !slot.killed && slot.messages.is_some())
    }

    /// Begin a chat continuation on a settled agent: reclaim its stored
    /// message list, mark it busy again with a fresh cancel token, and return
    /// what the continuation thread needs. `None` while it is still busy or
    /// no conversation is stored.
    #[must_use]
    pub fn begin_continuation(&self, id: &str) -> Option<(Vec<ChatMessage>, CancelToken)> {
        let mut inner = self.inner.lock().expect("agent registry poisoned");
        let slot = inner.slots.get_mut(id)?;
        if slot.busy {
            return None;
        }
        let messages = slot.messages.take()?;
        // The last run's end goes out ahead of anything this one sends.
        self.release_held(id, slot);
        Some((messages, slot.restart()))
    }
}

/// `1 tool use`, `3 tool uses`.
fn tool_uses_label(count: usize) -> String {
    match count {
        1 => "1 tool use".to_string(),
        n => format!("{n} tool uses"),
    }
}

impl AgentSnapshot {
    /// The report's frame line — where the agent stands, over everything
    /// else a report says: `Running (agent a7k2m9x4q · Fetch GitHub profile ·
    /// 42s · 3 tool uses)`.
    #[must_use]
    pub fn frame(&self) -> String {
        let state = match self.state {
            AgentState::Running => "Running",
            AgentState::Done(_) => "Done",
            AgentState::Failed(_) => "Failed",
            AgentState::Stopped { .. } => "Stopped",
        };
        let task = if self.description.is_empty() {
            String::new()
        } else {
            format!(" · {}", self.description)
        };
        format!(
            "{state} (agent {}{task} · {} · {})",
            self.id,
            crate::app::format_elapsed(self.runtime.as_secs()),
            tool_uses_label(self.tool_uses)
        )
    }
}

/// One reported call, on one line and cut at [`AGENT_REPORT_CALL_CHARS`] —
/// as the report lists it, and as a waiting `agentoutput` streams it.
#[must_use]
pub fn report_call(header: &str) -> String {
    cut_chars(
        &crate::llm::tools::flatten_one_line(header),
        AGENT_REPORT_CALL_CHARS,
    )
}

/// `text` kept to `max` characters, a cut marked `…`.
fn cut_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

/// One progress update as a report lists it: [`AGENT_UPDATE_LABEL`] over its
/// first line and the rest indented beneath it — the user-messages note's
/// shape — its blank lines dropped, since a blank line in a report is a
/// section break (`docs/agents/agent-progress.md`).
fn report_update(text: &str) -> Vec<String> {
    let mut rows = text
        .lines()
        .map(str::trim_end)
        .filter(|row| !row.is_empty());
    let mut lines = vec![format!(
        "{AGENT_UPDATE_LABEL}: {}",
        rows.next().unwrap_or_default()
    )];
    lines.extend(rows.map(|row| format!("  {row}")));
    lines
}

/// One thing an agent did, as its timeline lists it
/// ([`AgentSnapshot::timeline`]).
enum TimelineEntry<'a> {
    /// Its `index`th tool call, as its `Name(args)` one-liner.
    Call { index: usize, header: &'a str },
    /// A message it read.
    FollowUp(&'a FollowUp),
    /// A progress update it gave.
    Update(&'a ProgressUpdate),
}

/// What an agent did past `from`, in the order it did it: each call, each
/// message it read, each update it gave. A message or an update recorded
/// after `n` calls falls before call `n`; among those, an update follows the
/// messages it had read. The forwarder records the calls and the updates as
/// it relays the stream, and places a message's mark where the stream
/// announces it ([`AgentRegistry::announce_read`]), so the counts each is
/// keyed by follow the stream's own order (`docs/agents/agent-progress.md`). Every
/// entry recorded later keys after every one recorded earlier, so the
/// entries past a cursor are the timeline's own tail.
fn timeline<'a>(
    calls: &'a [String],
    follow_ups: &'a [FollowUp],
    updates: &'a [ProgressUpdate],
    from: ProgressCursor,
) -> Vec<TimelineEntry<'a>> {
    // (after how many calls, after how many messages, which goes first)
    let mut keyed: Vec<((usize, usize, u8), TimelineEntry<'a>)> = Vec::new();
    keyed.extend(
        updates
            .iter()
            .skip(from.updates)
            .map(|update| ((update.at, update.read, 0), TimelineEntry::Update(update))),
    );
    keyed.extend(
        follow_ups
            .iter()
            .enumerate()
            .skip(from.follow_ups)
            .map(|(read, follow_up)| ((follow_up.at, read, 1), TimelineEntry::FollowUp(follow_up))),
    );
    keyed.extend(
        calls
            .iter()
            .enumerate()
            .skip(from.calls)
            .map(|(index, header)| {
                (
                    (index, usize::MAX, 2),
                    TimelineEntry::Call { index, header },
                )
            }),
    );
    // Stable: two updates between the same marks keep their order.
    keyed.sort_by_key(|(key, _)| *key);
    keyed.into_iter().map(|(_, entry)| entry).collect()
}

impl AgentSnapshot {
    /// Everything the agent did, in the order it did it ([`timeline`]).
    fn timeline(&self) -> Vec<TimelineEntry<'_>> {
        timeline(
            &self.calls,
            &self.follow_ups,
            &self.updates,
            ProgressCursor::default(),
        )
    }
}

/// One timeline entry as a waiting `agentoutput` streams it, on one line: a
/// call or a message as the report lists it, an update under
/// [`AGENT_UPDATE_LABEL`] cut like a call. The running cell's tail is a few
/// rows tall, and a whole update there would push what surrounds it out of
/// view; the report lists it whole (`docs/agents/agent-progress.md`).
fn stream_line(entry: &TimelineEntry<'_>) -> String {
    match entry {
        TimelineEntry::Call { header, .. } => report_call(header),
        TimelineEntry::FollowUp(follow_up) => follow_up_mark(follow_up),
        TimelineEntry::Update(update) => {
            report_call(&format!("{AGENT_UPDATE_LABEL}: {}", update.text))
        }
    }
}

/// The report line for one delivered message: the bare
/// [`AGENT_FOLLOW_UP_MARK`] for the lead's own, the user's quoted on one
/// line — the lead never saw it, so naming that it arrived is not enough.
fn follow_up_mark(follow_up: &FollowUp) -> String {
    follow_up.from_user.as_deref().map_or_else(
        || AGENT_FOLLOW_UP_MARK.to_string(),
        |text| format!("— message from the user: {} —", report_call(text)),
    )
}

/// `agentoutput`'s report (`docs/agents/agent-tools.md`): the frame line, then what
/// the agent has been doing as a **summary** — one `Name(args)` line per tool
/// call, the newest [`AGENT_REPORT_CALLS_MAX`] with the earlier ones counted,
/// never their outputs, and what it said on its way, whole
/// (`docs/agents/agent-progress.md`) — then, once it has settled, what it answered.
#[must_use]
pub fn output_report(snapshot: &AgentSnapshot) -> String {
    let mut lines = vec![snapshot.frame()];
    let hidden = snapshot.calls.len().saturating_sub(AGENT_REPORT_CALLS_MAX);
    match hidden {
        0 => {}
        1 => lines.push("… 1 earlier tool call".to_string()),
        n => lines.push(format!("… {n} earlier tool calls")),
    }
    // The calls, each delivered message marked where it arrived and each
    // update where the agent gave it — one recorded after `n` calls came
    // before call `n`. What happened among the hidden calls is counted with
    // them, never shown out of place.
    for entry in snapshot.timeline() {
        match entry {
            TimelineEntry::Call { index, header } if index >= hidden => {
                lines.push(report_call(header));
            }
            TimelineEntry::FollowUp(follow_up) if follow_up.at >= hidden => {
                lines.push(follow_up_mark(follow_up));
            }
            TimelineEntry::Update(update) if update.at >= hidden => {
                lines.extend(report_update(&update.text));
            }
            _ => {}
        }
    }
    match &snapshot.state {
        AgentState::Running if snapshot.calls.is_empty() => {
            lines.push("No tool calls yet.".to_string());
        }
        AgentState::Running => {}
        AgentState::Done(response) => {
            let response = response.trim_end_matches('\n');
            lines.push(String::new());
            lines.push("Final response:".to_string());
            lines.push(if response.trim().is_empty() {
                "(no output)".to_string()
            } else {
                response.to_string()
            });
        }
        AgentState::Failed(error) => {
            lines.push(String::new());
            lines.push(format!("Error: {error}"));
        }
        AgentState::Stopped { by_user: true } => {
            lines.push(String::new());
            lines.push(
                "[Stopped by the user — it cannot be resumed; launch a new agent if the \
                 task still needs doing.]"
                    .to_string(),
            );
        }
        AgentState::Stopped { by_user: false } => {
            lines.push(String::new());
            lines.push("[Stopped — its conversation is kept: agentsend resumes it.]".to_string());
        }
    }
    lines.join("\n")
}

/// `agentlist`'s report (`docs/agents/agent-tools.md`): every agent, launch order —
/// its id, type, task, where it stands and for how long, and how many tool
/// calls it has made.
#[must_use]
pub fn list_report(snapshots: &[AgentSnapshot]) -> String {
    if snapshots.is_empty() {
        return "No agents in this session.".to_string();
    }
    let rows: Vec<String> = snapshots
        .iter()
        .map(|snapshot| {
            let elapsed = crate::app::format_elapsed(snapshot.runtime.as_secs());
            let state = match snapshot.state {
                AgentState::Running => format!("running {elapsed}"),
                AgentState::Done(_) => format!("done in {elapsed}"),
                AgentState::Failed(_) => format!("failed after {elapsed}"),
                AgentState::Stopped { by_user: true } => {
                    format!("stopped by the user after {elapsed}")
                }
                AgentState::Stopped { by_user: false } => format!("stopped after {elapsed}"),
            };
            let task = if snapshot.description.is_empty() {
                String::new()
            } else {
                format!(
                    " {}",
                    crate::llm::tools::flatten_one_line(&snapshot.description)
                )
            };
            format!(
                "- {} ({}){task} — {state} · {}",
                snapshot.id,
                snapshot.agent_type,
                tool_uses_label(snapshot.tool_uses)
            )
        })
        .collect();
    let head = match snapshots.len() {
        1 => "1 agent:".to_string(),
        n => format!("{n} agents:"),
    };
    format!("{head}\n{}", rows.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::{TokenUsage, ToolCallSummary};

    fn chunk(text: &str) -> StreamEvent {
        StreamEvent::Chunk(text.to_string())
    }

    #[test]
    fn agent_id_is_a_deterministic_a_plus_eight_base36() {
        let id = agent_id(42);
        assert_eq!(id, agent_id(42), "deterministic in the seed");
        assert_eq!(id.len(), 9);
        assert!(id.starts_with('a'));
        assert!(
            id.chars()
                .skip(1)
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        );
        assert_ne!(agent_id(1), agent_id(2), "different seeds differ");
    }

    #[test]
    fn new_agent_seeds_its_transcript_with_the_prompt() {
        let run = AgentRun::new(
            "a1",
            "Fetch weather",
            GENERAL_PURPOSE,
            "Get Warsaw weather",
            true,
        );
        assert_eq!(run.status, AgentStatus::Pending);
        assert_eq!(run.activity(), "Initializing…");
        assert_eq!(run.history.len(), 1);
        let HistoryItem::Message(m) = &run.history[0] else {
            panic!("prompt seeds a user message");
        };
        assert_eq!(m.role, Role::User);
        assert_eq!(m.text, "Get Warsaw weather");
    }

    #[test]
    fn apply_keeps_how_each_of_a_subagents_calls_ran() {
        // The main session's rule (docs/sessions/rollout-records.md): whichever event
        // resolves the call, its record keeps the facts it carried.
        use crate::stream::{ToolErrorKind, ToolRun};
        let ran = ToolRun {
            exit_code: Some(2),
            duration_ms: Some(31),
            error_kind: Some(ToolErrorKind::ToolError),
            started_by_user: false,
        };
        let resolutions = [
            StreamEvent::ToolEnd {
                output: "Exit code: 2".into(),
                ok: false,
                truncated: false,
                run: ran,
            },
            StreamEvent::ToolRejected {
                display: "User rejected write to a.py".into(),
                result: "denied".into(),
                truncated: false,
                run: ToolRun::refused(ToolErrorKind::Rejected),
            },
            StreamEvent::ToolAnswered {
                display: "Wrote 1 line to a.py".into(),
                result: "File created".into(),
                truncated: false,
                run: ToolRun {
                    duration_ms: Some(4),
                    ..ToolRun::default()
                },
            },
            StreamEvent::ToolBackgrounded {
                id: "bash_1".into(),
                output: "started".into(),
                run: ToolRun {
                    duration_ms: Some(9),
                    ..ToolRun::default()
                },
            },
        ];
        for resolution in resolutions {
            let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
            run.apply(&StreamEvent::ToolStart {
                name: "Bash".to_string(),
                args: "ls".to_string(),
                detail: None,
                arguments: None,
            });
            run.apply(&resolution);
            let HistoryItem::Tool(tool) = run.history.last().expect("the call recorded") else {
                panic!("a tool call lands in the transcript");
            };
            let (StreamEvent::ToolEnd { run: carried, .. }
            | StreamEvent::ToolRejected { run: carried, .. }
            | StreamEvent::ToolAnswered { run: carried, .. }
            | StreamEvent::ToolBackgrounded { run: carried, .. }) = resolution
            else {
                unreachable!()
            };
            assert_eq!(tool.run, carried, "{resolution:?}");
        }
    }

    #[test]
    fn apply_keeps_the_classifier_note_on_the_resolved_call() {
        // A subagent's command allowed by the auto mode classifier
        // (docs/tools/permissions.md): the ToolNote lands on the running front and
        // rides into the transcript, so the agent's own cells show the same
        // provenance row as the main turn's.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".to_string(),
            args: "ls -la".to_string(),
            detail: None,
            arguments: None,
        });
        run.apply(&StreamEvent::ToolNote(
            "Allowed by auto mode classifier".to_string(),
        ));
        run.apply(&StreamEvent::ToolEnd {
            output: "Exit code: 0\ntotal 40".to_string(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        });
        let HistoryItem::Tool(tool) = run.history.last().expect("the call recorded") else {
            panic!("a tool call lands in the transcript");
        };
        assert_eq!(
            tool.approval_note.as_deref(),
            Some("Allowed by auto mode classifier")
        );
    }

    #[test]
    fn apply_keeps_every_note_a_subagents_call_collects() {
        // The main session's rule on the agent's own transcript: an approval
        // note and a hook's note share the row instead of the last winning.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".to_string(),
            args: "ls -la".to_string(),
            detail: None,
            arguments: None,
        });
        run.apply(&StreamEvent::ToolNote(
            "Allowed by auto mode classifier".to_string(),
        ));
        run.apply(&StreamEvent::ToolNote("Context added by hook".to_string()));
        run.apply(&StreamEvent::ToolEnd {
            output: "Exit code: 0\ntotal 40".to_string(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        });
        let HistoryItem::Tool(tool) = run.history.last().expect("the call recorded") else {
            panic!("a tool call lands in the transcript");
        };
        assert_eq!(
            tool.approval_note.as_deref(),
            Some("Allowed by auto mode classifier · Context added by hook")
        );
    }

    #[test]
    fn apply_keeps_a_subagent_stop_hooks_cell_on_the_agents_transcript() {
        // docs/extensions/hooks.md *The hook-run cell*: what an agent's SubagentStop
        // hooks said is its cell, so the fold keeps the report beside the
        // feedback — the session view draws it, inline and in Ctrl+O — after
        // the reply it interrupted.
        let report = crate::hooks::HookReport {
            event: "SubagentStop".to_string(),
            hooks: Vec::new(),
            warnings: vec!["hooks.json: a warning".to_string()],
        };
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("Found it."));
        run.apply(&StreamEvent::HookNote {
            label: "Stop hook".to_string(),
            text: "Stop hook feedback: cite your sources".to_string(),
            report: Some(report.clone()),
        });
        let notes: Vec<&crate::app::HookNote> = run
            .history
            .iter()
            .filter_map(|item| match item {
                HistoryItem::HookNote(note) => Some(note),
                _ => None,
            })
            .collect();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].report, Some(report));
        assert!(
            matches!(&run.history[run.history.len() - 2], HistoryItem::Message(m) if m.text == "Found it."),
            "the reply settles ahead of the cell: {:?}",
            run.history
        );
    }

    #[test]
    fn apply_folds_a_full_turn_into_the_transcript() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        assert!(!run.apply(&chunk("Let me check. ")));
        assert_eq!(run.status, AgentStatus::Running);
        assert!(run.tokens > 0, "chunks tick the tally");
        // A tool round: batch announced, runs, resolves.
        assert!(!run.apply(&StreamEvent::ToolBatch(vec![ToolCallSummary {
            name: "Bash".into(),
            args: "curl wttr.in".into(),
        }])));
        assert!(!run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "curl wttr.in".into(),
            detail: Some("Fetching Warsaw weather".into()),
            arguments: None,
        }));
        assert_eq!(run.tool_uses, 1);
        assert_eq!(
            run.activity(),
            "Bash: Fetching Warsaw weather",
            "the model's own description leads the activity line"
        );
        assert!(!run.apply(&StreamEvent::ToolOutput("+19°C\n".into())));
        assert!(!run.apply(&StreamEvent::ToolEnd {
            output: "+19°C".into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        }));
        // The pre-tool text flushed as its own message, the tool follows it.
        assert!(matches!(
            (&run.history[1], &run.history[2]),
            (HistoryItem::Message(m), HistoryItem::Tool(t))
                if m.role == Role::Assistant && t.status == ToolStatus::Ok
        ));
        assert!(!run.apply(&chunk("It is 19°C.")));
        assert!(run.apply(&StreamEvent::StreamDone), "done settles it");
        assert_eq!(run.status, AgentStatus::Done);
        assert_eq!(run.result.as_deref(), Some("It is 19°C."));
        assert_eq!(run.activity(), "Done");
        // Late events after settling are dropped.
        assert!(!run.apply(&chunk("late")));
        assert_eq!(run.result.as_deref(), Some("It is 19°C."));
    }

    #[test]
    fn the_activity_row_shows_a_file_tools_args_the_way_the_caller_says() {
        // The record keeps the call as it came (`activity` — the roster's
        // own text); a renderer hands `activity_shown` how a file tool's
        // path should read (`docs/tools/tools.md` "Path display") and the row is
        // built from the same grammar. Every other row passes through.
        let shorten = |name: &str, args: &str| {
            if name == "Write" {
                args.replace("/home/u/", "~/")
            } else {
                args.to_string()
            }
        };
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        assert_eq!(run.activity_shown(shorten), "Initializing…");
        assert!(!run.apply(&StreamEvent::ToolStart {
            name: "Write".into(),
            args: "/home/u/x.py".into(),
            detail: None,
            arguments: None,
        }));
        assert_eq!(run.activity(), "Write: /home/u/x.py");
        assert_eq!(run.activity_shown(shorten), "Write: ~/x.py");
        assert!(!run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "cat /home/u/x.py".into(),
            detail: Some("Reading /home/u/x.py".into()),
            arguments: None,
        }));
        assert_eq!(run.activity_shown(shorten), "Bash: Reading /home/u/x.py");
    }

    #[test]
    fn a_multiline_command_flattens_on_the_activity_row() {
        // The summary keeps a `bash` command's newlines for the cell header
        // (`docs/tools/tools.md`); the roster's one dim clipped row flattens them.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        assert!(!run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "cd foo\n  ls   -la".into(),
            detail: None,
            arguments: None,
        }));
        assert_eq!(run.activity(), "Bash: cd foo ls -la");
    }

    #[test]
    fn the_sticky_activity_is_always_the_clean_name_colon_detail_row() {
        // Every activity row wears one grammar — `{Name}: {detail}`: the
        // model's own description when it gave one (`Bash: Fetching…`), else
        // the call's args summary (`Write: game.py` — never the header's
        // `Write(game.py)`, whose parens read as clutter on a dim one-liner;
        // `docs/agents/agent-tool.md`).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        assert!(!run.apply(&StreamEvent::ToolStart {
            name: "Write".into(),
            args: "game.py".into(),
            detail: None,
            arguments: None,
        }));
        assert_eq!(run.activity(), "Write: game.py");
        assert!(!run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "curl wttr.in".into(),
            detail: Some("Fetching Warsaw weather".into()),
            arguments: None,
        }));
        assert_eq!(run.activity(), "Bash: Fetching Warsaw weather");
        // Nothing to say after the colon → the bare name, not `Name: `.
        assert!(!run.apply(&StreamEvent::ToolStart {
            name: "TaskList".into(),
            args: String::new(),
            detail: None,
            arguments: None,
        }));
        assert_eq!(run.activity(), "TaskList");
    }

    #[test]
    fn an_mcp_calls_activity_leads_with_the_server_name() {
        // An MCP call's display name (`deepwiki - ask_question (MCP)`) is a
        // mouthful for a clipped dim row: the activity shows the capitalized
        // server over the tool instead — `Deepwiki: ask_question`
        // (`docs/agents/agent-tool.md`).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        assert!(!run.apply(&StreamEvent::ToolStart {
            name: "deepwiki - ask_question (MCP)".into(),
            args: "{\"repoName\":\"facebook/react\"}".into(),
            detail: None,
            arguments: None,
        }));
        assert_eq!(run.activity(), "Deepwiki: ask_question");
    }

    #[test]
    fn an_agent_talking_shows_its_newest_paragraph_on_the_activity_row() {
        // What the agent says is its activity too — `Agent: {update}`, the
        // newest paragraph on one line (docs/agents/agent-progress.md).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("I'll start with the profile.\n\nLet me fetch"));
        assert_eq!(run.activity(), "Agent: Let me fetch");
        run.apply(&chunk(" the public\nrepositories next.\n\n"));
        assert_eq!(
            run.activity(),
            "Agent: Let me fetch the public repositories next.",
            "the paragraph's lines join on one row, its trailing blank lines skipped"
        );
        // The batch finalises the text: the row holds it — through a
        // permission prompt, say — until the call starts.
        run.apply(&StreamEvent::ToolBatch(vec![ToolCallSummary {
            name: "Bash".into(),
            args: "curl -s https://api.github.com/users/linuztx/repos".into(),
        }]));
        assert_eq!(
            run.activity(),
            "Agent: Let me fetch the public repositories next."
        );
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "curl -s https://api.github.com/users/linuztx/repos".into(),
            detail: Some("Fetch the repositories".into()),
            arguments: None,
        });
        assert_eq!(run.activity(), "Bash: Fetch the repositories");
        run.apply(&StreamEvent::ToolEnd {
            output: "[…]".into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        });
        assert_eq!(
            run.activity(),
            "Bash: Fetch the repositories",
            "the call holds between calls, as it always did"
        );
        // The next round talks: what it says is newer than the call.
        run.apply(&chunk("Found 42 repos."));
        assert_eq!(run.activity(), "Agent: Found 42 repos.");
        // Once it answers, the row says it settled.
        run.apply(&StreamEvent::StreamDone);
        assert_eq!(run.activity(), "Done");
    }

    #[test]
    fn the_activity_row_reads_only_the_head_of_a_long_paragraph() {
        // The row is computed several times a frame while the text streams,
        // and is clipped to the terminal's width: a paragraph-long table or
        // code block must not be copied whole each time.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk(&"word ".repeat(10_000)));
        let activity = run.activity();
        assert!(activity.starts_with("Agent: word word"), "{activity}");
        assert!(
            activity.chars().count() <= "Agent: ".len() + ACTIVITY_UPDATE_MAX_CHARS,
            "kept to the bound: {} chars",
            activity.chars().count()
        );
    }

    #[test]
    fn a_long_unbroken_run_is_read_only_up_to_the_bound() {
        // A URL or a blob with no space in it is one "word": the bound holds
        // inside it too, or the row copies the whole run every frame.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk(&"x".repeat(100_000)));
        let activity = run.activity();
        assert!(activity.starts_with("Agent: xxx"), "{activity}");
        assert!(
            activity.chars().count() <= "Agent: ".len() + ACTIVITY_UPDATE_MAX_CHARS,
            "{} chars",
            activity.chars().count()
        );
    }

    #[test]
    fn a_long_run_of_whitespace_is_read_only_up_to_the_bound() {
        // Whitespace collapses to nothing on the row, but reading it is work
        // all the same: the row's head is read from no more than four times
        // the bound, so a word past a page of blank space is never reached.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk(&format!("Checking.{}far", " ".repeat(100_000))));
        assert_eq!(run.activity(), "Agent: Checking.");
    }

    #[test]
    fn the_activity_row_stays_inside_the_frame_budget_on_a_line_of_blank_space() {
        // The row is built several times a frame while the agent writes, and
        // the line it is writing can end in a page of blank space: whether
        // that line has anything on it is known from its chunks as they
        // arrived, never found by walking the line again on every frame.
        // Driven the way `AgentRun::apply` drives it, minus the token count
        // that would make four megabytes slow to stream in.
        let mut text = String::from("Checking.");
        let mut paragraph = ParagraphStart::default();
        paragraph.extend(&text, 0);
        let spaces = " ".repeat(64 * 1024);
        for _ in 0..64 {
            let from = text.len();
            text.push_str(&spaces);
            paragraph.extend(&text, from);
        }
        let rows = 20;
        let start = std::time::Instant::now();
        for _ in 0..rows {
            assert_eq!(paragraph.head(&text).as_deref(), Some("Checking."));
        }
        let per_row = start.elapsed() / rows;
        println!("an activity row over 4 MB of blank space: {per_row:?}");
        assert!(
            per_row < std::time::Duration::from_millis(1),
            "one activity row took {per_row:?}: the line being written was \
             walked again, a cost paid several times a frame"
        );
    }

    /// The newest paragraph read the slow way, from the whole text each
    /// time: its lines after the last blank one, on one line.
    fn whole_text_paragraph(text: &str) -> Option<String> {
        let mut lines: Vec<&str> = text
            .lines()
            .rev()
            .skip_while(|line| line.trim().is_empty())
            .take_while(|line| !line.trim().is_empty())
            .collect();
        lines.reverse();
        let words: Vec<&str> = lines
            .iter()
            .flat_map(|line| line.split_whitespace())
            .collect();
        (!words.is_empty()).then(|| words.join(" "))
    }

    #[test]
    fn the_paragraph_found_chunk_by_chunk_is_the_one_the_whole_text_holds() {
        // Every text of up to six characters drawn from a letter, a space, a
        // CR and a line break, streamed in every way it can be cut: after
        // each chunk the tracker must name the paragraph a reading of the
        // whole text so far finds.
        const ALPHABET: [char; 4] = ['a', ' ', '\r', '\n'];
        for len in 0..=6u32 {
            for code in 0..ALPHABET.len().pow(len) {
                let text: String = (0..len)
                    .map(|i| ALPHABET[code / ALPHABET.len().pow(i) % ALPHABET.len()])
                    .collect();
                for cuts in 0..1usize << len.saturating_sub(1) {
                    let mut tracker = ParagraphStart::default();
                    let mut streamed = String::new();
                    let mut from = 0;
                    for (i, ch) in text.char_indices() {
                        streamed.push(ch);
                        if i + 1 < text.len() && cuts & (1 << i) == 0 {
                            continue;
                        }
                        tracker.extend(&streamed, from);
                        from = streamed.len();
                        assert_eq!(
                            tracker.head(&streamed),
                            whole_text_paragraph(&streamed),
                            "{streamed:?} streamed with cuts {cuts:b}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_paragraph_streamed_in_pieces_is_found_as_it_arrives() {
        // The newest paragraph is tracked chunk by chunk, so a blank line or
        // a word split across chunks — CRLF endings included — must land
        // exactly where a whole-text reading puts it.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        for piece in [
            "I'll start",
            " with the profile.\r\n",
            " ",
            "\r\n",
            "Let me fetch",
            " the repos.\r\n",
            "\r\n",
        ] {
            run.apply(&chunk(piece));
        }
        assert_eq!(run.activity(), "Agent: Let me fetch the repos.");
        run.apply(&chunk("Now the"));
        assert_eq!(run.activity(), "Agent: Now the");
        run.apply(&chunk(" events.\nThen the stars."));
        assert_eq!(
            run.activity(),
            "Agent: Now the events. Then the stars.",
            "a line break inside a paragraph is a space"
        );
        // Finalised, the same paragraph holds.
        run.apply(&StreamEvent::ToolBatch(Vec::new()));
        assert_eq!(run.activity(), "Agent: Now the events. Then the stars.");
        // The next run of text starts from nothing.
        run.apply(&chunk("Done."));
        assert_eq!(run.activity(), "Agent: Done.");
    }

    #[test]
    fn a_blank_run_of_text_leaves_the_activity_row_alone() {
        // A model's `\n\n` before a call says nothing: the row keeps what it
        // showed — the call, or the last thing the agent did say.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "ls".into(),
            detail: None,
            arguments: None,
        });
        run.apply(&chunk("\n \n"));
        assert_eq!(run.activity(), "Bash: ls");
        run.apply(&StreamEvent::ToolEnd {
            output: "a.rs".into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        });
        run.apply(&chunk("Only a.rs is here."));
        run.apply(&StreamEvent::Steered {
            text: "check b.rs too".into(),
        });
        assert_eq!(
            run.activity(),
            "Agent: Only a.rs is here.",
            "the text before a message it read is still the newest thing it said"
        );
        run.apply(&chunk("\n\n"));
        run.apply(&StreamEvent::ToolBatch(vec![ToolCallSummary {
            name: "Read".into(),
            args: "b.rs".into(),
        }]));
        assert_eq!(run.activity(), "Agent: Only a.rs is here.");
    }

    #[test]
    fn the_text_before_a_thinking_phase_stays_on_the_activity_row() {
        // The thinking block flushes the text before it (invariant 4); the
        // agent's words are still the newest thing it said.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("Let me think about the layout."));
        run.begin_reasoning();
        run.apply(&StreamEvent::ThinkingChunk("Rows first.".into()));
        assert_eq!(run.activity(), "Agent: Let me think about the layout.");
    }

    #[test]
    fn a_rejected_call_keeps_the_model_facing_result_on_the_agents_transcript() {
        // A subagent's request goes to the same shared prompt, so its
        // transcript needs the same two texts: the cell line, and what the
        // agent itself read — its Ctrl+D view and any continuation run derive
        // from this history (docs/tools/permissions.md).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolStart {
            name: "Write".into(),
            args: "hello.py".into(),
            detail: None,
            arguments: None,
        });
        assert!(!run.apply(&StreamEvent::ToolRejected {
            display: "User rejected write to hello.py\nInstructions: use pathlib".into(),
            result: "The user doesn't want to proceed… instructions instead: use pathlib".into(),
            truncated: false,
            run: crate::stream::ToolRun::default(),
        }));
        let Some(HistoryItem::Tool(tool)) = run.history.last() else {
            panic!("the refused call still lands on the transcript");
        };
        assert_eq!(tool.status, ToolStatus::Failed);
        assert_eq!(
            tool.output,
            "User rejected write to hello.py\nInstructions: use pathlib"
        );
        assert_eq!(
            tool.context_text(),
            "The user doesn't want to proceed… instructions instead: use pathlib"
        );
        assert!(run.tokens > 0, "the uploaded instruction ticks the tally");
    }

    #[test]
    fn stream_done_records_the_turns_summary_on_the_transcript() {
        // The agent session view ends its turns the way the main one does: a
        // dim `Done for 59s · 6.1k tokens (2.8k cached)` summary lands on the
        // agent's own transcript at StreamDone, carrying the turn's billed
        // usage (`docs/agents/agent-tool.md`).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.runtime = Duration::from_secs(59);
        run.apply(&chunk("It is 19°C."));
        run.apply(&StreamEvent::Usage(TokenUsage {
            input: 6000,
            output: 100,
            cached: 2800,
            cache_write: 700,
            ..TokenUsage::default()
        }));
        assert!(run.apply(&StreamEvent::StreamDone));
        let Some(HistoryItem::Summary(summary)) = run.history.last() else {
            panic!("the settle records the summary: {:?}", run.history.last());
        };
        assert_eq!(
            summary.verb,
            crate::app::STATUS_VERBS[0].done,
            "the past tense of the verb the view wore (nothing rotated it)"
        );
        assert_eq!(summary.secs, 59);
        assert_eq!(summary.tokens, 6100);
        assert_eq!(summary.cached, 2800);
        assert_eq!(summary.cache_write, 700);
        assert_eq!(summary.shells, 0, "shells are the main session's business");
        // The summary sits AFTER the flushed final reply.
        assert!(matches!(
            &run.history[run.history.len() - 2],
            HistoryItem::Message(m) if m.text == "It is 19°C."
        ));
    }

    #[test]
    fn a_continuation_turns_summary_counts_only_its_own_usage() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("first"));
        run.apply(&StreamEvent::Usage(TokenUsage {
            input: 900,
            output: 100,
            cached: 400,
            ..TokenUsage::default()
        }));
        run.apply(&StreamEvent::StreamDone);
        run.push_user_message("and Manila?");
        run.reopen();
        run.apply(&chunk("second"));
        run.apply(&StreamEvent::Usage(TokenUsage {
            input: 450,
            output: 50,
            cached: 0,
            ..TokenUsage::default()
        }));
        run.apply(&StreamEvent::StreamDone);
        let summaries: Vec<_> = run
            .history
            .iter()
            .filter_map(|item| match item {
                HistoryItem::Summary(s) => Some((s.tokens, s.cached)),
                _ => None,
            })
            .collect();
        assert_eq!(
            summaries,
            [(1000, 400), (500, 0)],
            "each turn's summary is its own receipt"
        );
        assert_eq!(run.tokens, 1500, "the roster tally stays cumulative");
    }

    #[test]
    fn a_failed_or_interrupted_turn_records_no_summary() {
        // Main parity: an error commits its red notice, an interrupt its
        // record — neither earns a `Done for Ns` receipt.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("partial"));
        run.apply(&StreamEvent::Error("boom".into()));
        assert!(
            !run.history
                .iter()
                .any(|item| matches!(item, HistoryItem::Summary(_))),
            "no summary on a failure"
        );
        let mut run = AgentRun::new("a2", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("partial"));
        run.interrupt();
        assert!(
            !run.history
                .iter()
                .any(|item| matches!(item, HistoryItem::Summary(_))),
            "no summary on an interrupt"
        );
    }

    #[test]
    fn usage_frames_snap_the_estimated_tally() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("some streamed text here"));
        let est = run.tokens;
        assert!(est > 0);
        run.apply(&StreamEvent::Usage(TokenUsage {
            input: 900,
            output: 100,
            cached: 0,
            cache_write: 0,
            ..TokenUsage::default()
        }));
        assert_eq!(run.tokens, 1000, "snapped to the billed total");
        run.apply(&StreamEvent::Usage(TokenUsage {
            input: 400,
            output: 100,
            cached: 0,
            cache_write: 0,
            ..TokenUsage::default()
        }));
        assert_eq!(run.tokens, 1500, "frames accumulate");
    }

    #[test]
    fn usage_frames_seat_the_runs_context_size_and_a_later_frame_replaces_it() {
        // The agent's own context gauge (docs/agents/agent-context-gauge.md): the
        // round's `input` is the whole re-sent context — the context size,
        // the main session's `apply_usage` rule. Unlike the billed tally it
        // does NOT accumulate: the next frame's `input` already carries
        // everything the previous one did.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        assert_eq!(
            run.context_used(),
            0,
            "nothing seeds it until a frame lands"
        );
        run.apply(&StreamEvent::Usage(TokenUsage {
            input: 5_000,
            output: 200,
            ..TokenUsage::default()
        }));
        assert_eq!(run.context_used(), 5_000);
        run.apply(&StreamEvent::Usage(TokenUsage {
            input: 6_000,
            output: 300,
            ..TokenUsage::default()
        }));
        assert_eq!(run.context_used(), 6_000, "replaced, not summed");
        assert_eq!(
            run.tokens, 11_500,
            "while the billed tally keeps accumulating"
        );
        // A turn that saw a frame settles on the provider's count, plus the
        // estimate of what joined the context after it — the reply.
        run.apply(&chunk("done"));
        run.apply(&StreamEvent::StreamDone);
        assert_eq!(
            run.context_used(),
            6_000 + crate::app::count_tokens("done") as u64,
            "the provider's count stands under the reply"
        );
    }

    #[test]
    fn a_settle_without_a_usage_frame_estimates_the_context_from_the_transcript() {
        // The offline dummy scripts no usage frames on the agent channel, so
        // — the main session's `take_turn_summary` rule — the token
        // estimate over the agent's own derived context stands in at the
        // settle, and the gauge still moves offline.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "Get Warsaw weather", false);
        run.apply(&chunk("It is 12°C and cloudy in Warsaw."));
        assert_eq!(run.context_used(), 0, "mid-turn nothing has re-counted yet");
        run.apply(&StreamEvent::StreamDone);
        let estimate = run.context_used();
        assert!(estimate > 0, "the prompt and the reply are context");
        assert_eq!(
            estimate,
            crate::app::estimate_messages_tokens(&crate::context::context_messages(&run.history))
                as u64,
            "counted by the one rule the main gauge counts with"
        );
    }

    // --- its own background compaction (docs/context/background-compaction.md *Subagents*) ---

    /// One finished `read` round on `run`, its file `output`.
    fn read_round(run: &mut AgentRun, n: usize, output: &str) {
        run.apply(&StreamEvent::ToolStart {
            name: "read".into(),
            args: format!("/src/{n}.rs"),
            detail: None,
            arguments: None,
        });
        run.apply(&StreamEvent::ToolEnd {
            output: output.to_string(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        });
    }

    #[test]
    fn a_subagent_call_made_through_toolcall_replays_wrapped_in_its_derived_context() {
        // The agent's model called `toolcall` with the MCP call, and its
        // continuation's stored messages hold it so: the transcript its view
        // derives — its Ctrl+D, its gauge — replays the same wrapper
        // (docs/tools/tool-search.md).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        let issue = r#"{"id":"7"}"#;
        let read = r#"{"file_path":"/src/a.rs"}"#;
        run.apply(&StreamEvent::RoundCalls(vec![
            crate::stream::RoundCall {
                id: "c1".into(),
                name: "mcp__github__get_issue".into(),
                arguments: issue.into(),
                via_toolcall: true,
            },
            crate::stream::RoundCall {
                id: "c2".into(),
                name: "read".into(),
                arguments: read.into(),
                via_toolcall: false,
            },
        ]));
        run.apply(&StreamEvent::ToolBatch(vec![
            ToolCallSummary {
                name: "github - get_issue (MCP)".into(),
                args: "id: 7".into(),
            },
            ToolCallSummary {
                name: "Read".into(),
                args: "/src/a.rs".into(),
            },
        ]));
        for (name, args, arguments) in [
            ("github - get_issue (MCP)", "id: 7", issue),
            ("Read", "/src/a.rs", read),
        ] {
            run.apply(&StreamEvent::ToolStart {
                name: name.into(),
                args: args.into(),
                detail: None,
                arguments: Some(arguments.into()),
            });
            run.apply(&StreamEvent::ToolEnd {
                output: "ok".into(),
                ok: true,
                truncated: false,
                run: crate::stream::ToolRun::default(),
            });
        }
        let calls: Vec<(String, String)> = crate::context::context_messages(&run.history)
            .iter()
            .flat_map(|message| &message.tool_calls)
            .map(|call| (call.name.clone(), call.arguments.clone()))
            .collect();
        assert_eq!(
            calls,
            [
                (
                    crate::llm::tool_search::TOOL_CALL_TOOL_NAME.to_string(),
                    crate::llm::tool_search::wrap_tool_call("mcp__github__get_issue", issue),
                ),
                ("read".to_string(), read.to_string()),
            ]
        );
    }

    #[test]
    fn a_subagent_summary_lands_as_a_marker_keeping_what_ran_meanwhile() {
        // Its start is noted where it lands — every item before it is in the
        // transcript, the stream being FIFO — and the landing appends the
        // marker that keeps what was recorded since: the shape its thread
        // spliced its own list into, for the view, the gauge and Ctrl+D.
        let mut run = AgentRun::new(
            "a1",
            "d",
            GENERAL_PURPOSE,
            "Port the payments module",
            false,
        );
        let big = "fn payments() {}\n".repeat(4_000);
        read_round(&mut run, 0, &big);
        // The provider counts what the transcript holds and its system
        // prompt and tools beside it.
        let (estimate, _) = run.estimate_context();
        run.apply(&StreamEvent::Usage(TokenUsage {
            input: estimate + 8_000,
            output: 300,
            ..TokenUsage::default()
        }));
        run.apply(&StreamEvent::CompactionStart { id: 0 });
        let start = run.history.len();
        read_round(&mut run, 1, "fn f1() {}");
        let before = run.context_used();
        run.apply(&StreamEvent::CompactionLanded {
            id: 0,
            summary: "Read 0.rs.".into(),
            secs: 31,
        });
        let Some(HistoryItem::Compaction(marker)) = run.history.last() else {
            panic!("a marker: {:?}", run.history.last());
        };
        assert_eq!(
            marker.kept,
            run.history.len() - 1 - start,
            "the round since the start"
        );
        assert!(marker.background && marker.auto, "{marker:?}");
        assert_eq!((marker.summary.as_str(), marker.secs), ("Read 0.rs.", 31));
        assert_eq!(marker.before, before);
        assert_eq!(marker.after, run.context_used());
        assert!(run.context_used() < before, "the gauge drops");
        assert_eq!(
            run.last_usage, None,
            "the newest frame described the list the splice replaced"
        );
        let ctx = crate::context::context_messages(&run.history);
        assert!(ctx.iter().any(|m| m.text.contains("Read 0.rs.")), "{ctx:?}");
        assert!(
            ctx.iter().any(|m| m.text == "fn f1() {}"),
            "the round since the start stays: {ctx:?}"
        );
        assert!(
            !ctx.iter().any(|m| m.text == big),
            "the one before it is summarized"
        );
    }

    #[test]
    fn a_subagent_summarys_usage_is_billed_but_moves_neither_its_gauge_nor_its_tally() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        let frame = TokenUsage {
            input: 5_000,
            output: 200,
            ..TokenUsage::default()
        };
        run.apply(&StreamEvent::Usage(frame));
        let (gauge, tally) = (run.context_used(), run.tokens);
        run.apply(&StreamEvent::CompactionUsage(TokenUsage {
            input: 9_000,
            output: 400,
            ..TokenUsage::default()
        }));
        assert_eq!(run.context_used(), gauge);
        assert_eq!(run.tokens, tally);
        assert_eq!(run.last_usage, Some(frame), "its last request is its own");
        assert_eq!(
            (run.usage.requests, run.usage.input, run.usage.output),
            (2, 14_000, 600),
            "both requests were billed"
        );
    }

    #[test]
    fn a_subagent_waiting_for_its_summary_wears_the_compacting_verb() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::CompactionStart { id: 0 });
        assert_eq!(
            run.live_verb(),
            None,
            "a summary being written changes nothing"
        );
        run.apply(&StreamEvent::CompactionWaiting { id: 0 });
        assert_eq!(run.live_verb(), Some(crate::app::COMPACT_VERB));
        run.apply(&StreamEvent::CompactionLanded {
            id: 0,
            summary: "s".into(),
            secs: 1,
        });
        assert_eq!(run.live_verb(), None, "landed, it works on");
        run.apply(&StreamEvent::CompactionStart { id: 1 });
        run.apply(&StreamEvent::CompactionWaiting { id: 1 });
        run.apply(&StreamEvent::StreamDone);
        assert_eq!(run.live_verb(), None, "a run that ended waits for nothing");
    }

    #[test]
    fn error_settles_the_agent_failed_and_resolves_its_tool() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "sleep 99".into(),
            detail: None,
            arguments: None,
        });
        assert!(run.apply(&StreamEvent::Error("boom".into())));
        assert_eq!(run.status, AgentStatus::Failed);
        assert_eq!(run.error.as_deref(), Some("boom"));
        assert!(matches!(
            run.history.last(),
            Some(HistoryItem::Tool(t)) if t.status == ToolStatus::Failed
        ));
        assert!(run.tool_queue.is_empty());
    }

    // --- a subagent's `write` streaming into its cell (docs/tools/write-streaming.md) ---

    /// One streamed piece of a call under slot `index`.
    fn piece(index: usize, name: &str, arguments: &str) -> StreamEvent {
        StreamEvent::ToolCallDelta(crate::stream::ToolCallFragment {
            index,
            name: name.to_string(),
            arguments: arguments.to_string(),
        })
    }

    #[test]
    fn a_subagents_hook_note_drops_the_previews_its_round_never_announced() {
        // The main session's rule on the agent's own fold: a call the output
        // cap cut off, dropped by its wire, is gone when the continuation's
        // note arrives — and the agent's next write starts its own preview
        // (docs/tools/write-streaming.md).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&piece(0, "write", r#"{"content":"line 1\nli"#));
        run.apply(&StreamEvent::HookNote {
            label: "Reply cut off".to_string(),
            text: "[system] continue".to_string(),
            report: None,
        });
        assert!(run.drafts().is_empty(), "the cut call's preview went");
        run.apply(&piece(0, "write", r#"{"file_path":"b.py","content":"x"#));
        let draft = run.drafts().previews().next().expect("the new write");
        assert_eq!(draft.path(), Some("b.py"));
        assert_eq!(draft.content(), "x");
    }

    #[test]
    fn a_subagents_write_previews_as_it_streams_after_its_text() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::Chunk("Writing it now:".to_string()));
        // That the opening piece is a segment boundary, and that a bash
        // call's is not, is `every_flush_point_is_declared`'s to pin.
        run.apply(&piece(
            0,
            "write",
            r#"{"file_path":"a.py","content":"x = 1\ny"#,
        ));
        let draft = run.drafts().previews().next().expect("a preview");
        assert_eq!(draft.path(), Some("a.py"));
        assert_eq!(draft.content(), "x = 1\ny");
        assert!(
            matches!(
                run.history.last(),
                Some(HistoryItem::Message(m)) if m.role == Role::Assistant && m.text == "Writing it now:"
            ),
            "the text before the cell became its own message"
        );
        assert!(
            !run.will_flush_segment(&piece(0, "", r#" = 2"#)),
            "a later piece of the open preview flushes nothing"
        );
    }

    #[test]
    fn a_subagents_batch_adopts_its_previews_and_each_resolution_drains_its_own() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&piece(
            0,
            "write",
            r#"{"file_path":"a.py","content":"A\n"}"#,
        ));
        run.apply(&StreamEvent::ToolBatch(vec![ToolCallSummary {
            name: "Write".to_string(),
            args: "a.py".to_string(),
        }]));
        assert_eq!(run.drafts().previews().count(), 0);
        assert_eq!(run.drafts().queued().count(), 1, "the queued write owns it");
        run.apply(&StreamEvent::ToolStart {
            name: "Write".to_string(),
            args: "a.py".to_string(),
            detail: None,
            arguments: None,
        });
        run.apply(&StreamEvent::ToolAnswered {
            display: "Wrote 1 line to a.py\n1 A".to_string(),
            result: "File created successfully at: a.py".to_string(),
            truncated: false,
            run: crate::stream::ToolRun::default(),
        });
        assert!(run.drafts().is_empty(), "the resolved call took its draft");
    }

    #[test]
    fn a_subagents_lone_call_pushed_ahead_of_a_live_write_borrows_no_draft() {
        // The agent fold pushes a lone call to the queue's FRONT, so pairing
        // by order would hand the earlier write's file to the newcomer.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        let start = |path: &str| StreamEvent::ToolStart {
            name: "Write".to_string(),
            args: path.to_string(),
            detail: None,
            arguments: None,
        };
        run.apply(&piece(0, "write", r#"{"file_path":"a.py","content":"A"}"#));
        run.apply(&start("a.py"));
        run.apply(&piece(0, "write", r#"{"file_path":"b.py","content":"B"}"#));
        run.apply(&start("b.py"));
        let front = run.tool_queue.front().map(|call| call.args.clone());
        let paired = run.drafts().queued().next().and_then(|draft| draft.path());
        assert!(
            paired.is_none() || paired.map(str::to_string) == front,
            "the front call shows its own file or none: front {front:?}, draft {paired:?}"
        );
    }

    #[test]
    fn a_subagents_turn_edges_drop_its_drafts() {
        let streaming = || {
            let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
            run.apply(&piece(0, "write", r#"{"file_path":"a.py","content":"op"#));
            assert!(!run.drafts().is_empty());
            run
        };
        let mut run = streaming();
        run.apply(&StreamEvent::StreamDone);
        assert!(run.drafts().is_empty(), "a finished run");
        let mut run = streaming();
        run.apply(&StreamEvent::Error("boom".to_string()));
        assert!(run.drafts().is_empty(), "a failed run");
        let mut run = streaming();
        run.interrupt();
        assert!(run.drafts().is_empty(), "a stopped run");
        let mut run = streaming();
        run.apply(&StreamEvent::RoundCalls(Vec::new()));
        assert!(
            run.drafts().previews().all(crate::app::ToolDraft::finished),
            "the round's announcement seals what streamed"
        );
    }

    #[test]
    fn interrupt_settles_locally_and_keeps_the_partial() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("partial "));
        assert!(run.interrupt());
        assert_eq!(run.status, AgentStatus::Interrupted);
        assert_eq!(run.activity(), "Interrupted");
        assert!(matches!(
            run.history.last(),
            Some(HistoryItem::Message(m)) if m.text == "partial "
        ));
        assert!(!run.interrupt(), "idempotent");
    }

    #[test]
    fn chat_reopens_a_settled_agent() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("hi"));
        run.apply(&StreamEvent::StreamDone);
        assert_eq!(run.status, AgentStatus::Done);
        run.push_user_message("and in Manila?");
        run.reopen();
        assert_eq!(run.status, AgentStatus::Running);
        assert!(run.result.is_none());
        assert!(!run.apply(&chunk("28°C")));
        assert!(run.apply(&StreamEvent::StreamDone));
        assert_eq!(run.result.as_deref(), Some("28°C"));
        // The transcript kept the whole exchange in order — each turn closed
        // by its own `Done for Ns` summary (`docs/agents/agent-tool.md`).
        let roles: Vec<&str> = run
            .history
            .iter()
            .map(|item| match item {
                HistoryItem::Message(m) if m.role == Role::User => "user",
                HistoryItem::Message(_) => "assistant",
                HistoryItem::Summary(_) => "summary",
                _ => "other",
            })
            .collect();
        assert_eq!(
            roles,
            [
                "user",
                "assistant",
                "summary",
                "user",
                "assistant",
                "summary"
            ]
        );
    }

    fn test_registry() -> AgentRegistry {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        AgentRegistry::new(tx)
    }

    /// `id`'s loop drains its queue and the forwarder relays each message's
    /// announcement straight after — the two in step, as on a quiet machine.
    fn read_queued(registry: &AgentRegistry, id: &str) -> Vec<String> {
        let read = registry.take_pending_texts(id);
        for _ in &read {
            registry.announce_read(id);
        }
        read
    }

    #[test]
    fn register_allocates_unique_ids_and_finish_stores_the_outcome() {
        let registry = test_registry();
        let (id1, _c1) = registry.register(GENERAL_PURPOSE);
        let (id2, _c2) = registry.register(GENERAL_PURPOSE);
        assert_ne!(id1, id2);
        assert!(!registry.is_done(&id1), "busy while running");
        registry.finish(&id1, Ok("the answer".into()), vec![ChatMessage::user("p")]);
        assert!(registry.is_done(&id1));
        assert_eq!(registry.outcome(&id1), Some(Ok("the answer".into())));
        assert_eq!(registry.outcome(&id2), None, "still running");
    }

    #[test]
    fn each_agent_gets_its_own_classifier_context() {
        // A subagent's auto-mode verdicts are reviewed against ITS run — the
        // launch prompt and the calls it has made — not the lead's
        // (`docs/tools/permissions.md`). The registry is where that context has to
        // live, because the Ctrl+D classifier page reads it from outside the
        // agent's thread while the agent's session view is open.
        let registry = test_registry();
        let (id1, _c1) = registry.register(GENERAL_PURPOSE);
        let (id2, _c2) = registry.register(GENERAL_PURPOSE);
        let log = registry.classifier_log(&id1).expect("registered");
        log.update(|log| {
            log.push_task("count the rust files");
            log.record_call("bash", r#"{"command":"ls -1 src"}"#);
        });
        let first = registry.classifier_context(&id1).expect("registered");
        assert!(
            first.contains("count the rust files") && first.contains("ls -1 src"),
            "the agent's own request and action are in its context: {first:?}"
        );
        let second = registry.classifier_context(&id2).expect("registered");
        assert!(
            !second.contains("ls -1 src"),
            "a sibling agent's actions never leak into it: {second:?}"
        );
    }

    #[test]
    fn an_agents_classifier_log_says_who_wrote_what() {
        // What the lead tells an agent is a claim, whatever it says about the
        // user; what the user types into its session is theirs; and a note
        // from the app is nobody's (docs/tools/permissions.md).
        let registry = test_registry();
        let (id, _cancel) =
            registry.register_agent(GENERAL_PURPOSE, "Look around", "Look around the repo.");
        let log = |registry: &AgentRegistry| registry.classifier_context(&id).expect("registered");
        assert!(
            log(&registry)
                .ends_with("The main agent told this subagent: \"Look around the repo.\""),
            "{}",
            log(&registry)
        );
        assert!(registry.queue_input(&id, "Now the tests."));
        assert!(registry.queue_user_input(&id, "and the docs"));
        registry.queue(
            &id,
            PendingInput {
                text: "Shell b1 exited with code 0.".to_string(),
                from_user: false,
                routed: Some(RoutedNote {
                    seq: 1,
                    shell: "b1".to_string(),
                    exit: None,
                }),
            },
        );
        assert!(
            !log(&registry).contains("Now the tests."),
            "nothing has been read yet: {}",
            log(&registry)
        );
        assert_eq!(registry.take_pending_inputs(&id).len(), 3);
        registry.note_user_message(&id, "thanks, now push it", None);
        assert!(
            log(&registry).ends_with(
                "\"Look around the repo.\"\n\n\
                 The main agent told this subagent: \"Now the tests.\"\n\n\
                 User:\n> and the docs\n\n\
                 User:\n> thanks, now push it"
            ),
            "{}",
            log(&registry)
        );
    }

    #[test]
    fn an_agents_classifier_log_hears_its_command_end() {
        // Nothing else brings it there: no conversation is kept of an agent's
        // that its log could be derived from.
        let registry = test_registry();
        let (agent, _cancel) = registry.register(GENERAL_PURPOSE);
        let (_dir, board, shell) = exited_shell(&registry, &agent);
        let log = registry.classifier_log(&agent).expect("registered");
        let task = crate::background::LaunchedTask {
            id: shell.clone(),
            output_path: "/tmp/tasks/out".into(),
        };
        log.update(|log| {
            log.record_ran(
                &crate::llm::tools::ToolCallRequest {
                    id: "c1".into(),
                    name: "bash".into(),
                    arguments: r#"{"command":"echo done","run_in_background":true}"#.into(),
                },
                &crate::llm::tools::ToolOutcome::backgrounded(
                    &shell,
                    crate::llm::exec::tty_background_launch_text(&task),
                ),
            );
        });
        let Route::Routed(_) =
            registry.route_shell_note(&agent, &shell, "[background] note", false, &board)
        else {
            panic!("its launcher is there to hear it");
        };
        let launched = "\n\n- Bash(echo done) — left running in the background";
        assert!(log.render().ends_with(launched), "{}", log.render());
        assert_eq!(registry.take_pending_texts(&agent), ["[background] note"]);
        let heard =
            format!("{launched}\n- Bash(echo done) — finished in the background with exit code 0");
        assert!(log.render().ends_with(&heard), "{}", log.render());
    }

    #[test]
    fn an_unknown_agent_has_no_classifier_context() {
        // The page falls back to its empty placeholder rather than to the
        // lead's context — showing the wrong agent's review log is the bug
        // this exists to fix.
        let registry = test_registry();
        assert!(registry.classifier_context("nope").is_none());
        assert!(registry.classifier_log("nope").is_none());
    }

    #[test]
    fn removing_an_agent_drops_its_classifier_context() {
        let registry = test_registry();
        let (id, _cancel) = registry.register(GENERAL_PURPOSE);
        assert!(registry.classifier_context(&id).is_some());
        registry.remove(&id);
        assert!(registry.classifier_context(&id).is_none());
    }

    #[test]
    fn kill_settles_at_once_and_wins_over_a_late_finish() {
        let registry = test_registry();
        let (id, cancel) = registry.register(GENERAL_PURPOSE);
        assert!(registry.kill(&id).was_live);
        assert!(cancel.is_cancelled(), "the token cancels the thread");
        assert!(registry.is_done(&id), "resolved without the thread");
        assert!(registry.is_killed(&id));
        assert_eq!(
            registry.outcome(&id),
            Some(Err("stopped by the user".into()))
        );
        // The thread notices later and reports — the kill outcome stands.
        registry.finish(&id, Ok("late result".into()), Vec::new());
        assert_eq!(
            registry.outcome(&id),
            Some(Err("stopped by the user".into()))
        );
        assert!(!registry.kill(&id).was_live, "second kill reports not-live");
    }

    #[test]
    fn a_taken_message_says_whether_the_user_wrote_it() {
        // `/deploy` in the user's words runs a skill; in the lead's, or in a
        // note about a shell, it is a word (docs/input/slash-skills.md).
        let registry = test_registry();
        let (id, _cancel) = registry.register(GENERAL_PURPOSE);
        assert!(registry.queue_user_input(&id, "/deploy"));
        assert!(registry.queue_input(&id, "/deploy it yourself"));
        let input = |text: &str, from_user| AgentInput {
            text: text.to_string(),
            from_user,
        };
        assert_eq!(
            registry.take_pending_inputs(&id),
            [input("/deploy", true), input("/deploy it yourself", false)]
        );
    }

    #[test]
    fn chat_inputs_queue_while_busy_and_continuations_resume_the_stored_list() {
        let registry = test_registry();
        let (id, _cancel) = registry.register(GENERAL_PURPOSE);
        assert!(registry.queue_input(&id, "also check Manila"));
        assert_eq!(registry.take_pending_texts(&id), vec!["also check Manila"]);
        assert!(registry.take_pending_texts(&id).is_empty(), "drained");
        assert!(
            registry.begin_continuation(&id).is_none(),
            "no continuation while busy"
        );
        registry.finish(&id, Ok("done".into()), vec![ChatMessage::user("p")]);
        assert!(
            !registry.queue_input(&id, "x"),
            "not busy — caller must spawn a continuation"
        );
        let (messages, cancel) = registry.begin_continuation(&id).expect("stored list");
        assert_eq!(messages.len(), 1);
        assert!(!cancel.is_cancelled());
        assert!(!registry.is_done(&id), "busy again");
        registry.finish(&id, Ok("follow-up".into()), messages);
        assert_eq!(registry.outcome(&id), Some(Ok("follow-up".into())));
    }

    #[test]
    fn a_message_queued_into_a_running_agent_waits_on_its_own_transcript() {
        // The main session's queue, one level down (docs/input/queue.md): the
        // message shows above the box in that agent's session view and is
        // NOT on its transcript yet — the agent has not read it.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::Chunk("working".to_string()));
        run.queue_chat("also check Manila");
        assert_eq!(run.queued, ["also check Manila"]);
        assert!(
            !run.history.iter().any(|item| matches!(
                item,
                HistoryItem::Message(m) if m.role == Role::User && m.text == "also check Manila"
            )),
            "nothing is claimed on the transcript before the agent has it"
        );
    }

    #[test]
    fn its_round_boundary_turns_the_queued_message_into_a_user_bubble() {
        // `StreamEvent::Steered` on the agent channel — the same event the
        // main session's queue resolves through.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::Chunk("reading…".to_string()));
        run.queue_chat("also check Manila");
        run.apply(&StreamEvent::Steered {
            text: "also check Manila".to_string(),
        });
        assert!(run.queued.is_empty(), "it stops waiting above the box");
        assert!(
            matches!(
                run.history.last(),
                Some(HistoryItem::Message(m))
                    if m.role == Role::User && m.text == "also check Manila"
            ),
            "and lands on the agent's own transcript"
        );
        assert!(
            matches!(run.history.first(), Some(HistoryItem::Message(m)) if m.role == Role::User),
            "…after the launch prompt"
        );
    }

    #[test]
    fn a_taken_message_finalises_the_agents_streamed_reply_before_it() {
        // Invariant 4 on the agent's own transcript: the run of text ahead of
        // the interleaved message is finalised first.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::Chunk("Checking Cebu…".to_string()));
        run.apply(&StreamEvent::Steered {
            text: "also check Manila".to_string(),
        });
        let roles: Vec<Role> = run
            .history
            .iter()
            .filter_map(|item| match item {
                HistoryItem::Message(m) => Some(m.role),
                _ => None,
            })
            .collect();
        assert_eq!(
            roles,
            vec![Role::User, Role::Assistant, Role::User],
            "prompt, the finalised segment, then the message the agent just read"
        );
    }

    #[test]
    fn a_message_delivered_to_a_settled_agent_reopens_it() {
        // The settle window's other half (`docs/input/queue.md`): a message queued
        // between the loop's last drain and `finish` is delivered by a
        // continuation the run's own thread starts — but by then the roster
        // has folded the terminal event, and `apply` drops everything once a
        // status is final. Without the reopen that continuation runs
        // invisibly: the model works, the transcript shows nothing, and the
        // pending row never clears.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("done"));
        run.apply(&StreamEvent::StreamDone);
        assert!(run.status.is_final(), "settled");
        run.queue_chat("one more thing");
        run.apply(&StreamEvent::Steered {
            text: "one more thing".to_string(),
        });
        assert_eq!(run.status, AgentStatus::Running, "the run is live again");
        assert!(run.queued.is_empty(), "the pending row is spent");
        assert!(
            matches!(
                run.history.last(),
                Some(HistoryItem::Message(m))
                    if m.role == Role::User && m.text == "one more thing"
            ),
            "…and the message is on its transcript"
        );
    }

    #[test]
    fn a_stopped_agent_is_never_reopened_by_a_late_delivery() {
        // The `x` said stop. Nothing should resurrect it.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("working"));
        run.stopped_by_user = true;
        assert!(run.interrupt());
        run.apply(&StreamEvent::Steered {
            text: "too late".to_string(),
        });
        assert_eq!(run.status, AgentStatus::Interrupted);
        assert!(
            !run.history.iter().any(|item| matches!(
                item,
                HistoryItem::Message(m) if m.text == "too late"
            )),
            "a stopped agent's transcript is closed"
        );
    }

    #[test]
    fn stopping_an_agent_drops_the_messages_its_loop_will_never_read() {
        // The `x` cancels the loop, so nothing will ever take what is still
        // queued for it. Leaving the rows up would promise a delivery that
        // cannot happen — and the roster defers its sweep while the user is
        // inside that agent's view, so the promise would stand indefinitely.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("working"));
        run.queue_chat("one more thing");
        assert!(run.interrupt());
        assert!(run.queued.is_empty(), "a cancelled loop reads nothing more");
    }

    #[test]
    fn the_registry_reports_an_agent_holding_an_undelivered_message() {
        // The settle window (`docs/input/queue.md`): a slot stays `busy` between
        // its loop's last drain and `finish`, so a message typed in there is
        // accepted by `queue_input` and then read by nobody — the loop is
        // over, and the roster's terminal event may already have been folded.
        // The run's own thread checks this before exiting and continues.
        let registry = test_registry();
        let (id, _cancel) = registry.register(GENERAL_PURPOSE);
        assert!(!registry.has_pending_inputs(&id), "nothing queued yet");
        assert!(registry.queue_input(&id, "one more thing"));
        assert!(
            registry.has_pending_inputs(&id),
            "the run must not settle leaving this undelivered"
        );
        assert_eq!(registry.take_pending_texts(&id), ["one more thing"]);
        assert!(!registry.has_pending_inputs(&id), "drained");
    }

    #[test]
    fn take_last_input_reclaims_only_an_undelivered_message() {
        // Alt+Up inside the agent's session view: the registry is the only
        // side that knows whether the round boundary has read it yet.
        let registry = test_registry();
        let (id, _cancel) = registry.register(GENERAL_PURPOSE);
        assert!(registry.queue_user_input(&id, "first"));
        assert!(registry.queue_user_input(&id, "second"));
        assert_eq!(registry.take_last_input(&id).as_deref(), Some("second"));
        assert_eq!(registry.take_pending_texts(&id), ["first"]);
        assert_eq!(
            registry.take_last_input(&id),
            None,
            "a message the loop has read cannot come back"
        );
        assert_eq!(registry.take_last_input("nope"), None);
    }

    #[test]
    fn ready_for_turn_is_true_only_for_a_settled_unstopped_agent() {
        // The Tab follow-up queue asks this before dispatching, so a
        // follow-up becomes its own continuation turn rather than a steer
        // into a run still going (docs/input/queue.md).
        let registry = test_registry();
        let (id, _cancel) = registry.register(GENERAL_PURPOSE);
        assert!(!registry.ready_for_turn(&id), "still running");
        registry.finish(&id, Ok("done".into()), vec![ChatMessage::user("hi")]);
        assert!(registry.ready_for_turn(&id), "settled with a conversation");
        assert!(
            !registry.ready_for_turn("nope"),
            "an unknown id takes nothing"
        );
        let (killed, _c2) = registry.register(GENERAL_PURPOSE);
        registry.finish(&killed, Ok("done".into()), vec![ChatMessage::user("hi")]);
        let _ = registry.kill(&killed);
        assert!(
            !registry.ready_for_turn(&killed),
            "the `x` said stop — nothing continues it"
        );
    }

    #[test]
    fn a_stopped_agent_drops_its_follow_up_turns_too() {
        let mut run = AgentRun::new("a1", "Do the thing", GENERAL_PURPOSE, "prompt", false);
        run.queue_chat("read next");
        run.queue_followup("and then this");
        assert!(run.interrupt());
        assert!(run.queued.is_empty() && run.followups.is_empty());
    }

    #[test]
    fn follow_ups_drain_oldest_first_and_alt_up_takes_the_newest() {
        let mut run = AgentRun::new("a1", "Do the thing", GENERAL_PURPOSE, "prompt", false);
        run.queue_followup("first");
        run.queue_followup("second");
        assert_eq!(run.take_last_followup().as_deref(), Some("second"));
        assert_eq!(run.take_followup().as_deref(), Some("first"));
        assert_eq!(run.take_followup(), None);
    }

    #[test]
    fn kill_all_sweeps_every_slot_and_remove_drops_one() {
        let registry = test_registry();
        let (id1, c1) = registry.register(GENERAL_PURPOSE);
        let (id2, c2) = registry.register(GENERAL_PURPOSE);
        registry.kill_all();
        assert!(c1.is_cancelled() && c2.is_cancelled());
        assert!(registry.is_done(&id1) && registry.is_done(&id2));
        registry.remove(&id1);
        assert!(registry.is_done(&id1), "unknown ids read as done");
        assert!(registry.is_killed(&id2));
    }

    // ===== The lead's waits sleep until the registry wakes them (docs/performance/idle-cpu.md) =====

    /// Whether `bell` rang since it was last looked at, without waiting.
    fn rang(bell: &crate::wake::Bell) -> bool {
        bell.wait(Some(Duration::ZERO))
    }

    #[test]
    fn every_change_a_waiting_lead_reads_wakes_it() {
        // The lead's waits on its agents sleep until the registry wakes them:
        // a settle that forgot to would leave a foreground group waiting for
        // ever, a call or a message that forgot would leave a waiting
        // `agentoutput`'s cell behind its agent.
        let registry = test_registry();
        let bell = crate::wake::Bell::new();
        let _armed = registry.on_change(&bell.waker());
        let rings = |what: &str, change: &dyn Fn()| {
            let _ = rang(&bell);
            change();
            assert!(rang(&bell), "{what} woke nothing");
        };
        let (id, _cancel) = registry.register(GENERAL_PURPOSE);
        rings("a call", &|| registry.record_call(&id, "Bash(ls)"));
        rings("an update", &|| {
            registry.record_update(&id, "Looking around.");
        });
        assert!(registry.queue_input(&id, "also this"));
        let _ = registry.take_pending_texts(&id);
        rings("a message read", &|| registry.announce_read(&id));
        rings("a message from the user", &|| {
            registry.note_user_message(&id, "and that", None);
        });
        rings("a settle", &|| {
            registry.finish(&id, Ok("done".into()), Vec::new());
        });
        let (killed, _cancel) = registry.register(GENERAL_PURPOSE);
        rings("the user's stop", &|| {
            let _ = registry.kill(&killed);
        });
        let (stopped, _cancel) = registry.register(GENERAL_PURPOSE);
        rings("the lead's stop", &|| {
            let _ = registry.stop(&stopped, None);
        });
        let (swept, _cancel) = registry.register(GENERAL_PURPOSE);
        rings("a quit", &|| registry.kill_all());
        rings("a sweep", &|| registry.remove(&swept));
        rings("a /clear", &|| registry.clear());
    }

    /// Run [`AgentRegistry::wait_for_group`] over `ids` on a thread of its
    /// own; its answer arrives on the returned channel.
    fn waiting_group(
        registry: &AgentRegistry,
        ids: &[&str],
        cancel: &CancelToken,
        background: Option<&crate::background::BackgroundRegistry>,
    ) -> std::sync::mpsc::Receiver<GroupWait> {
        let (tx, rx) = std::sync::mpsc::channel();
        let registry = registry.clone();
        let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
        let cancel = cancel.clone();
        let background = background.cloned();
        std::thread::spawn(move || {
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            let _ = tx.send(registry.wait_for_group(&ids, &cancel, background.as_ref()));
        });
        rx
    }

    #[test]
    fn a_group_wait_sleeps_until_its_last_agent_settles() {
        let registry = test_registry();
        let (a, _cancel) = registry.register(GENERAL_PURPOSE);
        let (b, _cancel) = registry.register(GENERAL_PURPOSE);
        let waited = waiting_group(&registry, &[&a, &b], &CancelToken::new(), None);
        registry.finish(&a, Ok("one".into()), Vec::new());
        assert!(
            waited.recv_timeout(Duration::from_millis(200)).is_err(),
            "one of the two is not the group"
        );
        registry.finish(&b, Ok("two".into()), Vec::new());
        assert_eq!(
            waited.recv_timeout(Duration::from_secs(10)),
            Ok(GroupWait::Settled)
        );
    }

    #[test]
    fn a_group_wait_hears_the_leads_cancel_and_the_users_ctrl_b() {
        // Neither the Esc nor the key knows the wait is there: the cancel and
        // the latch each wake it. The group itself is the caller's to stop
        // or hand off.
        let registry = test_registry();
        let (id, _cancel) = registry.register(GENERAL_PURPOSE);
        let cancel = CancelToken::new();
        let waited = waiting_group(&registry, &[&id], &cancel, None);
        cancel.cancel();
        assert_eq!(
            waited.recv_timeout(Duration::from_secs(10)),
            Ok(GroupWait::Cancelled)
        );
        let (bg_tx, _bg_rx) = tokio::sync::mpsc::unbounded_channel();
        let background = crate::background::BackgroundRegistry::new(bg_tx, std::env::temp_dir());
        let waited = waiting_group(&registry, &[&id], &CancelToken::new(), Some(&background));
        background.request_background();
        assert_eq!(
            waited.recv_timeout(Duration::from_secs(10)),
            Ok(GroupWait::HandedOff)
        );
        assert!(!registry.is_done(&id), "the agent runs on");
    }

    // ===== The agent's thinking stream (docs/agents/agent-view-streaming.md) =====

    #[test]
    fn every_resolution_leaves_the_resolved_cell_last_on_the_transcript() {
        // The session view commits what the fold **recorded**, not what event
        // arrived (`docs/agents/agent-view-streaming.md`), so every way a call can
        // resolve must leave its cell as the transcript's last item — else
        // the view drops it and only a resize brings it back. That is the
        // reported bug: `write`/`edit` moved onto `ToolAnswered` and the old
        // event-keyed arm never listed it.
        let start = StreamEvent::ToolStart {
            name: "Write".to_string(),
            args: "f.py".to_string(),
            detail: None,
            arguments: None,
        };
        let resolutions: [(&str, StreamEvent); 4] = [
            (
                "ToolEnd",
                StreamEvent::ToolEnd {
                    output: "out".to_string(),
                    ok: true,
                    truncated: false,
                    run: crate::stream::ToolRun::default(),
                },
            ),
            (
                "ToolAnswered",
                StreamEvent::ToolAnswered {
                    display: "Wrote 1 lines to f.py".to_string(),
                    result: "File created successfully at: f.py".to_string(),
                    truncated: false,
                    run: crate::stream::ToolRun::default(),
                },
            ),
            (
                "ToolRejected",
                StreamEvent::ToolRejected {
                    display: "User rejected write to f.py".to_string(),
                    result: "the user refused".to_string(),
                    truncated: false,
                    run: crate::stream::ToolRun::default(),
                },
            ),
            (
                "ToolBackgrounded",
                StreamEvent::ToolBackgrounded {
                    id: "b1".to_string(),
                    output: "Running in the background".to_string(),
                    run: crate::stream::ToolRun::default(),
                },
            ),
        ];
        for (name, event) in resolutions {
            let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
            run.apply(&start);
            let before = run.history.len();
            run.apply(&event);
            assert_eq!(run.history.len(), before + 1, "{name} recorded no cell");
            assert!(
                matches!(run.history.last(), Some(HistoryItem::Tool(_))),
                "{name} did not leave its cell last: {:?}",
                run.history
            );
            assert!(run.tool_queue.is_empty(), "{name} left the call live");
        }
    }

    /// Every `StreamEvent` a subagent's channel can carry, one of each — the
    /// walk `every_flush_point_is_declared` uses so a new variant cannot slip
    /// past the predicate.
    fn one_of_every_event() -> Vec<(&'static str, StreamEvent)> {
        vec![
            ("Chunk", StreamEvent::Chunk("hi".to_string())),
            (
                "HookNote",
                StreamEvent::HookNote {
                    label: "SubagentStop".to_string(),
                    text: "keep going".to_string(),
                    report: None,
                },
            ),
            (
                "Steered",
                StreamEvent::Steered {
                    text: "one more thing".to_string(),
                },
            ),
            ("ThinkingChunk", StreamEvent::ThinkingChunk("t".to_string())),
            (
                "ToolCallDelta",
                StreamEvent::ToolCallDelta(crate::stream::ToolCallFragment {
                    arguments: "{".to_string(),
                    ..Default::default()
                }),
            ),
            (
                "ToolCallDelta naming a bash call",
                StreamEvent::ToolCallDelta(crate::stream::ToolCallFragment {
                    index: 0,
                    name: "bash".to_string(),
                    arguments: "{".to_string(),
                }),
            ),
            // The piece that opens a previewed `write` is a segment boundary
            // of its own: the live cell goes up under the text before it
            // (docs/tools/write-streaming.md).
            (
                "ToolCallDelta opening a write",
                StreamEvent::ToolCallDelta(crate::stream::ToolCallFragment {
                    index: 0,
                    name: "write".to_string(),
                    arguments: String::new(),
                }),
            ),
            (
                "ToolBatch",
                StreamEvent::ToolBatch(vec![ToolCallSummary {
                    name: "Bash".to_string(),
                    args: "ls".to_string(),
                }]),
            ),
            (
                "ToolStart",
                StreamEvent::ToolStart {
                    name: "Bash".to_string(),
                    args: "ls".to_string(),
                    detail: None,
                    arguments: None,
                },
            ),
            ("ToolNote", StreamEvent::ToolNote("noted".to_string())),
            ("ToolOutput", StreamEvent::ToolOutput("out".to_string())),
            (
                "ToolScreen",
                StreamEvent::ToolScreen {
                    settled: "done\n".to_string(),
                    live: "45%".to_string(),
                },
            ),
            ("ToolTitle", StreamEvent::ToolTitle("sudo x".to_string())),
            (
                "ToolEnd",
                StreamEvent::ToolEnd {
                    output: "out".to_string(),
                    ok: true,
                    truncated: false,
                    run: crate::stream::ToolRun::default(),
                },
            ),
            (
                "ToolRejected",
                StreamEvent::ToolRejected {
                    display: "no".to_string(),
                    result: "refused".to_string(),
                    truncated: false,
                    run: crate::stream::ToolRun::default(),
                },
            ),
            (
                "ToolAnswered",
                StreamEvent::ToolAnswered {
                    display: "done".to_string(),
                    result: "ack".to_string(),
                    truncated: false,
                    run: crate::stream::ToolRun::default(),
                },
            ),
            (
                "ToolBackgrounded",
                StreamEvent::ToolBackgrounded {
                    id: "b1".to_string(),
                    output: "backgrounded".to_string(),
                    run: crate::stream::ToolRun::default(),
                },
            ),
            ("StreamDone", StreamEvent::StreamDone),
            ("Error", StreamEvent::Error("boom".to_string())),
        ]
    }

    #[test]
    fn a_subagents_terminal_screen_redraws_in_place() {
        // The session view folds a subagent's terminal output exactly as the
        // main session does (docs/tools/interactive-shell.md): settled text
        // appends, live rows replace the last ones, a refined header lands.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "sudo pacman -Syy".into(),
            detail: None,
            arguments: None,
        });
        run.apply(&StreamEvent::ToolScreen {
            settled: String::new(),
            live: " extra  10%".into(),
        });
        run.apply(&StreamEvent::ToolScreen {
            settled: ":: Synchronizing\n".into(),
            live: " extra  50%".into(),
        });
        assert_eq!(
            run.tool_queue.front().expect("running").output,
            ":: Synchronizing\n extra  50%"
        );
        run.apply(&StreamEvent::ToolTitle("sudo pacman -Syy ← y⏎".into()));
        assert_eq!(
            run.tool_queue.front().expect("running").args,
            "sudo pacman -Syy ← y⏎"
        );
        // The next call starts with no live tail of its own.
        run.apply(&StreamEvent::ToolEnd {
            output: "Exit code: 0".into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        });
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "ls".into(),
            detail: None,
            arguments: None,
        });
        run.apply(&StreamEvent::ToolScreen {
            settled: String::new(),
            live: "x".into(),
        });
        assert_eq!(run.tool_queue.front().expect("running").output, "x");
    }

    #[test]
    fn a_subagents_window_follows_its_moving_rows() {
        // The session view's running cell anchors on the rows still moving
        // exactly as the main one does (docs/tools/tool-streaming.md): each live
        // row is stamped with the agent's own command clock, and a new call
        // starts from scratch, clock included.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "sudo pacman -Syy".into(),
            detail: None,
            arguments: None,
        });
        run.set_command_elapsed(Some(std::time::Duration::from_secs(1)));
        run.apply(&StreamEvent::ToolScreen {
            settled: String::new(),
            live: " core 10%\n extra 100%".into(),
        });
        run.set_command_elapsed(Some(std::time::Duration::from_secs(4)));
        run.apply(&StreamEvent::ToolScreen {
            settled: String::new(),
            live: " core 20%\n extra 100%".into(),
        });
        assert_eq!(
            run.live_tail().anchor(2),
            0,
            "the window follows the row still moving"
        );
        run.apply(&StreamEvent::ToolEnd {
            output: "Exit code: 0".into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        });
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "ls".into(),
            detail: None,
            arguments: None,
        });
        assert_eq!(
            run.command_elapsed, None,
            "a new command has run no time yet"
        );
        assert_eq!(*run.live_tail(), crate::app::LiveTail::default());
    }

    #[test]
    fn a_blank_run_of_text_leaves_no_message_and_no_result() {
        // Main parity (`App::finish_stream`): a newline between a thought and
        // a call, or at the end of a run, is nothing the agent said.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::Chunk("\n  ".into()));
        run.apply(&StreamEvent::StreamDone);
        assert_eq!(run.result, None);
        assert!(matches!(
            run.history.as_slice(),
            [HistoryItem::Message(_), HistoryItem::Summary(_)]
        ));
    }

    #[test]
    fn every_flush_point_is_declared() {
        // `AgentRun::will_flush_segment` is the boundary's only source of
        // truth for where the session view must finish + reset its
        // `StreamRender` (`docs/agents/agent-view-streaming.md`). It has to agree
        // with what `apply` actually does to the buffer for **every** event,
        // or the view falls behind the fold again — which is how `HookNote`
        // came to drop a reply's withheld tail and leave the render pointing
        // at a buffer that no longer existed. Asked of the run before the
        // fold, as the boundary asks it: one boundary, the piece opening a
        // `write`'s preview, is a matter of the run's state.
        for (name, event) in one_of_every_event() {
            let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
            run.apply(&StreamEvent::Chunk("partial answer".to_string()));
            let flushes = run.will_flush_segment(&event);
            run.apply(&event);
            // `flush_segment` *takes* the buffer, so a finalised segment
            // leaves `None` — a `Chunk` merely appending to it has not
            // finalised anything.
            let consumed = run.streaming.is_none();
            assert_eq!(
                flushes, consumed,
                "{name}: the predicate and the fold disagree about the segment"
            );
        }
    }

    #[test]
    fn a_batch_announcement_is_the_rounds_whole_queue() {
        // `App::start_tool_batch` *replaces* the queue — the announcement is
        // the round's whole set of calls (`docs/tools/parallel-tools.md`). The
        // agent's fold appended instead, so an entry left over from an
        // earlier round would sit at the front and every resolution in the
        // new round would land on the wrong cell.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolBatch(vec![ToolCallSummary {
            name: "Bash".to_string(),
            args: "stale".to_string(),
        }]));
        run.apply(&StreamEvent::ToolBatch(vec![
            ToolCallSummary {
                name: "Read".to_string(),
                args: "a.md".to_string(),
            },
            ToolCallSummary {
                name: "Read".to_string(),
                args: "b.md".to_string(),
            },
        ]));
        let queued: Vec<&str> = run.tool_queue.iter().map(|t| t.args.as_str()).collect();
        assert_eq!(queued, ["a.md", "b.md"], "the new batch is the queue");
    }

    /// A run mid-batch: `args` announced, the first call started — or,
    /// with `started` false, still waiting on its permission prompt.
    fn run_mid_batch(args: &[&str], started: bool) -> AgentRun {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolBatch(
            args.iter()
                .map(|args| ToolCallSummary {
                    name: "Bash".to_string(),
                    args: (*args).to_string(),
                })
                .collect(),
        ));
        if started {
            run.apply(&StreamEvent::ToolStart {
                name: "Bash".to_string(),
                args: args[0].to_string(),
                detail: None,
                arguments: None,
            });
        }
        run
    }

    /// Every tool record on `run`'s transcript as `(args, status, output)`.
    fn resolved(run: &AgentRun) -> Vec<(String, ToolStatus, String)> {
        run.history
            .iter()
            .filter_map(|item| match item {
                HistoryItem::Tool(t) => Some((t.args.clone(), t.status, t.output.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn stopping_an_agent_mid_batch_resolves_every_call_in_it() {
        // The main session's rule, one level down (docs/input/interrupt.md): the
        // running call AND every `⎿ Waiting…` sibling behind it resolve as
        // `Interrupted by user` on the agent's own transcript, so its session
        // view and its Ctrl+D keep a cell per call the agent made.
        let interrupted = crate::app::INTERRUPT_TOOL_OUTPUT.to_string();
        for started in [true, false] {
            let mut run = run_mid_batch(&["ping a", "ls"], started);
            assert!(run.interrupt());
            assert_eq!(
                resolved(&run),
                vec![
                    (
                        "ping a".to_string(),
                        ToolStatus::Failed,
                        interrupted.clone()
                    ),
                    ("ls".to_string(), ToolStatus::Failed, interrupted.clone()),
                ],
                "front started: {started}"
            );
            assert!(run.tool_queue.is_empty());
        }
    }

    #[test]
    fn an_agent_error_mid_batch_resolves_every_call_in_it() {
        let mut run = run_mid_batch(&["ping a", "ls"], true);
        assert!(run.apply(&StreamEvent::Error("boom".into())));
        let failed: Vec<(String, ToolStatus)> = resolved(&run)
            .into_iter()
            .map(|(args, status, _)| (args, status))
            .collect();
        assert_eq!(
            failed,
            vec![
                ("ping a".to_string(), ToolStatus::Failed),
                ("ls".to_string(), ToolStatus::Failed),
            ]
        );
        assert!(run.tool_queue.is_empty());
    }

    #[test]
    fn every_resolution_records_a_truncated_result() {
        // The main boundary flags `truncated` on all three resolutions
        // (`tui::stream`'s ToolEnd/ToolRejected/ToolAnswered arms), so the
        // expanded cell appends its dim `…` marker. The agent's fold honoured
        // it on `ToolEnd` alone, so a subagent's capped `write`/`skill`
        // result silently claimed to be whole.
        let start = StreamEvent::ToolStart {
            name: "Write".to_string(),
            args: "f.py".to_string(),
            detail: None,
            arguments: None,
        };
        let resolutions: [(&str, StreamEvent); 3] = [
            (
                "ToolEnd",
                StreamEvent::ToolEnd {
                    output: "out".to_string(),
                    ok: true,
                    truncated: true,
                    run: crate::stream::ToolRun::default(),
                },
            ),
            (
                "ToolRejected",
                StreamEvent::ToolRejected {
                    display: "no".to_string(),
                    result: "refused".to_string(),
                    truncated: true,
                    run: crate::stream::ToolRun::default(),
                },
            ),
            (
                "ToolAnswered",
                StreamEvent::ToolAnswered {
                    display: "done".to_string(),
                    result: "ack".to_string(),
                    truncated: true,
                    run: crate::stream::ToolRun::default(),
                },
            ),
        ];
        for (name, event) in resolutions {
            let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
            run.apply(&start);
            run.apply(&event);
            let Some(HistoryItem::Tool(tool)) = run.history.last() else {
                panic!("{name} recorded no cell");
            };
            assert!(tool.truncated, "{name} dropped the truncation marker");
        }
    }

    #[test]
    fn a_backgrounded_call_charges_its_acknowledgement() {
        // The main session's `resolve_front_tool` folds every resolution's
        // output into the `↑` tally — a `run_in_background` launch included,
        // since its acknowledgement is text the model reads. The agent's fold
        // charged nothing for it.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".to_string(),
            args: "sleep 30".to_string(),
            detail: None,
            arguments: None,
        });
        let before = run.tokens;
        run.apply(&StreamEvent::ToolBackgrounded {
            id: "b1".to_string(),
            output: "Command running in the background with id b1".to_string(),
            run: crate::stream::ToolRun::default(),
        });
        assert!(
            run.tokens > before,
            "the launch acknowledgement is uploaded text: {before} -> {}",
            run.tokens
        );
    }

    #[test]
    fn a_backend_error_leaves_the_call_it_killed_last() {
        // The failure resolves the running call red — and the session view
        // commits that cell before the red notice, which is the one thing a
        // failure does *not* record (`docs/agents/agent-view-streaming.md`).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ToolStart {
            name: "Bash".to_string(),
            args: "sleep 30".to_string(),
            detail: None,
            arguments: None,
        });
        run.apply(&StreamEvent::Error("boom".to_string()));
        let Some(HistoryItem::Tool(tool)) = run.history.last() else {
            panic!("the killed call is the last item: {:?}", run.history);
        };
        assert_eq!(tool.status, ToolStatus::Failed);
        assert!(
            !run.history
                .iter()
                .any(|item| matches!(item, HistoryItem::Message(m) if m.role == Role::Error)),
            "the notice is the view's, not the transcript's"
        );
    }

    #[test]
    fn a_retrying_agent_says_so_and_the_next_content_clears_it() {
        // Main parity (`docs/llm/llm.md`): a subagent reconnecting shows
        // `retrying {n}/{max}` in its session view's status line instead of a
        // bare spinner, and the first streamed content takes it back down.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::Retrying { attempt: 2, max: 5 });
        assert_eq!(
            run.retry,
            Some(crate::app::RetryInfo { attempt: 2, max: 5 })
        );
        run.apply(&chunk("here we go"));
        assert!(run.retry.is_none(), "content ends the reconnect");
    }

    #[test]
    fn a_retry_withdraws_what_the_agents_failed_attempt_streamed() {
        // Main parity (docs/llm/offline.md *A connection lost mid-reply*): the
        // agent's connection died under its reply, and the restart takes the
        // partial back off its transcript and strip — the text a thinking
        // phase finalised and the thought it settled included — so the reply
        // that gets through is the only one its session view shows.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("First, "));
        // The boundary's half of a shown phase: opened (the text before it
        // finalised), then settled into a cell.
        run.begin_reasoning();
        run.apply(&StreamEvent::ThinkingStart);
        run.apply(&StreamEvent::ThinkingChunk("weighing".into()));
        assert!(run.finish_reasoning(2).is_some());
        run.apply(&StreamEvent::ThinkingEnd);
        run.apply(&chunk("so the\n\nparser"));
        assert_eq!(
            run.history.len(),
            3,
            "the prompt, the finalised text, the thought"
        );
        run.apply(&StreamEvent::Retrying { attempt: 1, max: 3 });
        assert_eq!(run.history.len(), 1, "the prompt alone: {:?}", run.history);
        assert!(
            run.streaming.as_deref().is_none_or(str::is_empty),
            "the partial reply went with it"
        );
        assert_eq!(
            run.retry,
            Some(crate::app::RetryInfo { attempt: 1, max: 3 })
        );
        assert_eq!(
            run.activity(),
            "Working…",
            "the roster row no longer quotes what was withdrawn"
        );
        run.apply(&chunk("The whole reply."));
        assert_eq!(run.streaming.as_deref(), Some("The whole reply."));
        assert_eq!(
            run.activity(),
            format!("{AGENT_UPDATE_LABEL}: The whole reply."),
            "the row reads the new attempt from its start"
        );
    }

    #[test]
    fn a_retry_over_an_agents_blank_reply_takes_nothing_off_the_screen() {
        // Main parity: the view shows a reply from its first letter, so no
        // toast says a blank line was lost.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("\n\n"));
        assert!(!run.withdraw_attempt().anything());
        assert_eq!(run.streaming, None);
    }

    #[test]
    fn a_retry_drops_the_agents_open_thought_and_half_made_call() {
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.begin_reasoning();
        run.apply(&StreamEvent::ThinkingStart);
        run.apply(&StreamEvent::ThinkingChunk("weighing".into()));
        run.set_thinking(Some(Duration::from_secs(3)));
        run.apply(&StreamEvent::ToolCallDelta(
            crate::stream::ToolCallFragment {
                index: 0,
                name: "write".into(),
                arguments: r##"{"file_path": "notes.md", "content": "# No"##.into(),
            },
        ));
        run.apply(&StreamEvent::Retrying { attempt: 1, max: 3 });
        assert_eq!(run.reasoning(), None, "dropped, never settled");
        assert_eq!(run.thinking, None, "its `Thinking for Ns` clause goes too");
        assert!(run.drafts().is_empty(), "the half-made call goes too");
        assert_eq!(run.history.len(), 1, "nothing was recorded for it");
    }

    #[test]
    fn an_agent_waiting_for_the_connection_says_so_until_content_arrives() {
        // Main parity (`docs/llm/offline.md`): the wait begins at the runtime the
        // first announcement lands on, later announcements move the count
        // on and keep that start, a retry announcement or any content ends
        // it, and it never shows beside the bounded retry clause.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.runtime = Duration::from_secs(7);
        run.apply(&StreamEvent::Retrying { attempt: 1, max: 3 });
        run.apply(&StreamEvent::Offline {
            host: "api.venice.ai".into(),
            attempts: 1,
        });
        assert_eq!(
            run.offline,
            Some(crate::app::OfflineInfo {
                host: "api.venice.ai".into(),
                attempts: 1,
                began: Duration::from_secs(7),
            })
        );
        assert!(run.retry.is_none(), "the outage replaces the retry clause");
        run.runtime = Duration::from_secs(19);
        run.apply(&StreamEvent::Offline {
            host: "api.venice.ai".into(),
            attempts: 2,
        });
        let info = run.offline.as_ref().expect("still waiting");
        assert_eq!((info.attempts, info.began), (2, Duration::from_secs(7)));
        run.apply(&chunk("back"));
        assert!(run.offline.is_none(), "content ends the wait");

        run.apply(&StreamEvent::Offline {
            host: "api.venice.ai".into(),
            attempts: 1,
        });
        run.apply(&StreamEvent::Retrying { attempt: 1, max: 3 });
        assert!(
            run.offline.is_none(),
            "the host answered: a retry ends the wait"
        );
        assert!(run.retry.is_some());
    }

    #[test]
    fn a_thinking_delta_is_only_buffered_while_a_phase_is_open() {
        // The display gate lives at the boundary: with it off nothing calls
        // `begin_reasoning`, so a delta is counted and dropped, exactly as
        // before (docs/rendering/thinking-stream.md).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&StreamEvent::ThinkingChunk("unseen".into()));
        assert!(run.reasoning().is_none());
        assert!(run.tokens > 0, "still counted");
        run.begin_reasoning();
        run.apply(&StreamEvent::ThinkingChunk("weighing ".into()));
        run.apply(&StreamEvent::ThinkingChunk("it".into()));
        assert_eq!(run.reasoning(), Some("weighing it"));
    }

    #[test]
    fn opening_a_phase_finalises_the_text_before_it() {
        // Flush before you interleave: a model that reasons *after* it has
        // begun answering must not have the cell spliced into the paragraph
        // that was streaming (AGENTS.md invariant 4).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.apply(&chunk("Let me think. "));
        run.begin_reasoning();
        assert!(run.streaming.is_none(), "the segment was flushed");
        let HistoryItem::Message(m) = &run.history[1] else {
            panic!("the text became its own message");
        };
        assert_eq!(m.text, "Let me think. ");
    }

    #[test]
    fn the_rounds_usage_frame_snaps_the_thought_to_the_providers_count() {
        // The main session's snap (docs/rendering/thinking-stream.md): the token
        // estimate gives way to `completion_tokens_details.reasoning_tokens`.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.begin_reasoning();
        run.apply(&StreamEvent::ThinkingChunk(
            "a long chain of thought".into(),
        ));
        let settled = run.finish_reasoning(2).expect("text settles");
        assert!(settled.tokens > 0, "estimated first");
        run.apply(&StreamEvent::Usage(TokenUsage {
            input: 10,
            output: 20,
            cached: 0,
            cache_write: 0,
            reasoning: 169,
        }));
        let HistoryItem::Reasoning(r) = &run.history[1] else {
            panic!("the cell is on the transcript");
        };
        assert_eq!(r.tokens, 169, "snapped to the provider's own count");
    }

    #[test]
    fn an_interrupt_keeps_the_partial_thought() {
        // An Esc/`x` mid-thought settles the phase rather than dropping it —
        // what streamed is what the user saw.
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.begin_reasoning();
        run.apply(&StreamEvent::ThinkingChunk("half a thought".into()));
        run.set_thinking(Some(Duration::from_secs(4)));
        assert!(run.interrupt());
        let HistoryItem::Reasoning(r) = &run.history[1] else {
            panic!("the partial thought settled: {:?}", run.history);
        };
        assert_eq!(r.text, "half a thought");
        assert_eq!(r.secs, 4, "the injected elapsed is the phase's");
        assert!(run.reasoning().is_none());
    }

    #[test]
    fn a_backend_error_settles_the_open_phase_first() {
        // The thought is recorded ahead of the partial reply and the failure
        // — and *ahead of any text still buffered*, which is the order the
        // boundary commits in too (`Session::settle_agent_reasoning` runs
        // before the segment flush). Screen and history must agree or a
        // rebuild reorders them (AGENTS.md invariant 4).
        let mut run = AgentRun::new("a1", "d", GENERAL_PURPOSE, "p", false);
        run.begin_reasoning();
        run.apply(&StreamEvent::ThinkingChunk("thinking".into()));
        run.apply(&chunk("half an answer"));
        run.apply(&StreamEvent::Error("boom".into()));
        let kinds: Vec<&str> = run
            .history
            .iter()
            .map(|item| match item {
                HistoryItem::Reasoning(_) => "reasoning",
                HistoryItem::Message(_) => "message",
                _ => "other",
            })
            .collect();
        assert_eq!(
            kinds,
            ["message", "reasoning", "message"],
            "prompt, the thought, then the partial: {:?}",
            run.history
        );
    }

    // --- The lead's companions (`docs/agents/agent-tools.md`) ---

    /// A registry and the receiving end of its channel, for the tests that
    /// read what it tells the loop.
    fn watched_registry() -> (
        AgentRegistry,
        tokio::sync::mpsc::UnboundedReceiver<AgentEvent>,
    ) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (AgentRegistry::new(tx), rx)
    }

    fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<AgentEvent>) -> Vec<AgentEvent> {
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        events
    }

    #[test]
    fn a_registered_agent_keeps_what_it_was_launched_as() {
        let registry = test_registry();
        let (id, _cancel) =
            registry.register_agent("explore", "Fetch GitHub profile", "Get linuztx's profile");
        assert_eq!(
            registry.description(&id).as_deref(),
            Some("Fetch GitHub profile")
        );
        let snap = registry.snapshot(&id).expect("registered");
        assert_eq!(snap.id, id);
        assert_eq!(snap.agent_type, "explore");
        assert_eq!(snap.description, "Fetch GitHub profile");
        assert_eq!(snap.state, AgentState::Running);
        assert_eq!(snap.tool_uses, 0);
        assert!(registry.snapshot("nope").is_none());
        assert!(registry.description("nope").is_none());
    }

    #[test]
    fn a_snapshot_lists_the_calls_made_and_how_the_agent_settled() {
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.record_call(&id, "Bash(curl -s https://api.github.com/users/linuztx)");
        registry.record_call(&id, "Read(notes.md)");
        let running = registry.snapshot(&id).unwrap();
        assert_eq!(running.tool_uses, 2);
        assert_eq!(
            running.calls,
            [
                "Bash(curl -s https://api.github.com/users/linuztx)",
                "Read(notes.md)"
            ]
        );
        registry.finish(&id, Ok("the answer".into()), vec![ChatMessage::user("p")]);
        assert_eq!(
            registry.snapshot(&id).unwrap().state,
            AgentState::Done("the answer".into())
        );
        let (failed, _c) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.finish(&failed, Err("rate limited".into()), Vec::new());
        assert_eq!(
            registry.snapshot(&failed).unwrap().state,
            AgentState::Failed("rate limited".into())
        );
    }

    #[test]
    fn settling_with_nobody_waiting_sends_the_terminal_event_at_once() {
        // The foreground group's wait loop sees `is_done` under the same lock
        // the event is sent under, so its resolution always finds the event
        // already queued (docs/agents/agent-tools.md *One notice per answer*).
        let (registry, mut rx) = watched_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.settle(
            &id,
            Ok("done".into()),
            Vec::new(),
            Some(StreamEvent::StreamDone),
        );
        assert!(registry.is_done(&id));
        assert_eq!(
            drain(&mut rx),
            [AgentEvent::Settled {
                id: id.clone(),
                event: StreamEvent::StreamDone,
                observed: false,
                run: 0,
            }]
        );
    }

    #[test]
    fn a_waiter_holds_the_terminal_event_and_releases_it_observed() {
        // An `agentoutput` waiting on the agent reports its outcome itself, so
        // the settle it saw owes no completion notice.
        let (registry, mut rx) = watched_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.begin_wait(&id));
        registry.settle(
            &id,
            Ok("done".into()),
            Vec::new(),
            Some(StreamEvent::StreamDone),
        );
        assert!(drain(&mut rx).is_empty(), "held for the waiter");
        let snap = registry.end_wait(&id, true).expect("still known");
        assert_eq!(snap.state, AgentState::Done("done".into()));
        assert_eq!(
            drain(&mut rx),
            [AgentEvent::Settled {
                id: id.clone(),
                event: StreamEvent::StreamDone,
                observed: true,
                run: 0,
            }]
        );
    }

    #[test]
    fn a_waiter_that_reports_nothing_releases_the_event_unobserved() {
        // Esc cancelled the wait: the lead never read the outcome, so the
        // notice is still owed.
        let (registry, mut rx) = watched_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.begin_wait(&id));
        registry.settle(
            &id,
            Err("boom".into()),
            Vec::new(),
            Some(StreamEvent::Error("boom".into())),
        );
        let _ = registry.end_wait(&id, false);
        assert_eq!(
            drain(&mut rx),
            [AgentEvent::Settled {
                id,
                event: StreamEvent::Error("boom".into()),
                observed: false,
                run: 0,
            }]
        );
    }

    #[test]
    fn a_wait_that_ends_first_leaves_the_settle_its_own_notice() {
        // The wait passed with the agent still running: what settles later
        // was never reported, so it goes out unobserved, at once.
        let (registry, mut rx) = watched_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.begin_wait(&id));
        let snap = registry.end_wait(&id, true).expect("known");
        assert_eq!(snap.state, AgentState::Running);
        registry.settle(
            &id,
            Ok("done".into()),
            Vec::new(),
            Some(StreamEvent::StreamDone),
        );
        assert_eq!(
            drain(&mut rx),
            [AgentEvent::Settled {
                id,
                event: StreamEvent::StreamDone,
                observed: false,
                run: 0,
            }]
        );
        assert!(!registry.begin_wait("nope"), "nothing to wait on");
        assert!(registry.end_wait("nope", true).is_none());
    }

    #[test]
    fn a_users_stop_says_whether_a_waiting_report_covers_it() {
        let registry = test_registry();
        let (watched, _c1) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.begin_wait(&watched));
        let stop = registry.kill(&watched);
        assert!(stop.was_live && stop.watched, "{stop:?}");
        let (alone, _c2) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        let stop = registry.kill(&alone);
        assert!(stop.was_live && !stop.watched, "{stop:?}");
        assert_eq!(
            registry.snapshot(&alone).unwrap().state,
            AgentState::Stopped { by_user: true }
        );
    }

    #[test]
    fn a_stop_names_the_run_it_found() {
        // A note of a run's end is tagged with that run (docs/agents/agent-tools.md
        // *A report covers one run*), and the user's stop posts one: it names
        // the run it stopped, rather than the note taking whichever run is
        // going when it is posted.
        let registry = test_registry();
        let (id, _c1) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.settle(&id, Ok("first".into()), vec![ChatMessage::user("p")], None);
        let _ = registry
            .begin_continuation(&id)
            .expect("a stored conversation");
        assert_eq!(
            registry.kill(&id).run,
            1,
            "the user's stop of the second run"
        );
        let (led, _c2) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.settle(&led, Ok("first".into()), vec![ChatMessage::user("p")], None);
        let _ = registry
            .begin_continuation(&led)
            .expect("a stored conversation");
        assert_eq!(
            registry.stop(&led, None).expect("known").run,
            1,
            "the lead's"
        );
        assert_eq!(
            registry.stop(&led, None).expect("known").run,
            1,
            "the lead's, of a run already over"
        );
    }

    #[test]
    fn the_leads_stop_tells_the_loop_and_keeps_the_agent_resumable() {
        // `agentkill`: no event of the run's own will say it stopped (a
        // cancelled loop returns silently), so the registry says so — and
        // unlike the user's `x`, the conversation stays resumable.
        let (registry, mut rx) = watched_registry();
        let (id, cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        let stop = registry.stop(&id, None).expect("known");
        assert!(stop.was_live);
        assert!(cancel.is_cancelled());
        assert_eq!(drain(&mut rx), [AgentEvent::Stopped { id: id.clone() }]);
        assert_eq!(
            registry.snapshot(&id).unwrap().state,
            AgentState::Stopped { by_user: false }
        );
        assert_eq!(
            registry.resume(&id, "redirect"),
            Resume::Stopping,
            "its thread has not let go yet"
        );
        registry.finish(&id, Err("stopped".into()), vec![ChatMessage::user("p")]);
        assert!(matches!(
            registry.resume(&id, "redirect"),
            Resume::Continue { .. }
        ));
        let again = registry.stop(&id, None).expect("known");
        assert!(again.was_live, "the resumed run is live again");
        assert!(registry.stop("nope", None).is_none());
    }

    #[test]
    fn resume_queues_into_a_running_agent() {
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert_eq!(registry.resume(&id, "also check gists"), Resume::Queued);
        assert_eq!(registry.take_pending_texts(&id), ["also check gists"]);
    }

    #[test]
    fn resume_continues_a_settled_agent_from_its_stored_conversation() {
        // The follow-up: a finished agent keeps its context. The message
        // rides the pending inputs so the continuation's first round
        // announces it (`Steered`) — which is what records it on the agent's
        // transcript and reopens its roster row.
        let (registry, mut rx) = watched_registry();
        let (id, _cancel) =
            registry.register_agent("explore", "Fetch GitHub profile", "Get the profile");
        registry.finish(
            &id,
            Ok("done".into()),
            vec![ChatMessage::user("Get the profile")],
        );
        let Resume::Continue {
            messages,
            cancel,
            agent_type,
        } = registry.resume(&id, "also list the repos")
        else {
            panic!("a settled agent continues");
        };
        assert_eq!(messages.len(), 1, "the stored conversation");
        assert_eq!(agent_type, "explore");
        assert!(!cancel.is_cancelled());
        assert!(!registry.is_done(&id), "running again");
        assert_eq!(registry.snapshot(&id).unwrap().state, AgentState::Running);
        assert_eq!(registry.take_pending_texts(&id), ["also list the repos"]);
        assert_eq!(
            drain(&mut rx),
            [AgentEvent::Resumed {
                id: id.clone(),
                description: "Fetch GitHub profile".into(),
                agent_type: "explore".into(),
                prompt: "Get the profile".into(),
            }],
            "the roster is told before the continuation's first event"
        );
    }

    #[test]
    fn resume_refuses_an_agent_the_user_stopped_or_never_had() {
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        let _ = registry.kill(&id);
        registry.finish(&id, Err("stopped".into()), vec![ChatMessage::user("p")]);
        assert_eq!(registry.resume(&id, "go on"), Resume::StoppedByUser);
        assert_eq!(registry.resume("nope", "go on"), Resume::Unknown);
    }

    #[test]
    fn a_resume_releases_a_terminal_event_still_held_for_a_waiter() {
        // The continuation's events must never overtake the previous run's
        // terminal event, or the roster settles a run that is going again.
        let (registry, mut rx) = watched_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.begin_wait(&id));
        registry.settle(
            &id,
            Ok("done".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        assert!(matches!(
            registry.resume(&id, "more"),
            Resume::Continue { .. }
        ));
        let events = drain(&mut rx);
        assert!(
            matches!(
                events.first(),
                Some(AgentEvent::Settled {
                    observed: false,
                    ..
                })
            ),
            "released first, unobserved: {events:?}"
        );
        let snap = registry.end_wait(&id, true).expect("known");
        assert_eq!(
            snap.state,
            AgentState::Running,
            "the waiter sees the resumed run"
        );
        assert!(drain(&mut rx).is_empty(), "nothing released twice");
    }

    #[test]
    fn the_registry_keeps_only_the_newest_settled_agents() {
        let registry = test_registry();
        let mut ids = Vec::new();
        for n in 0..=AGENT_RETAINED_MAX {
            let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, &format!("task {n}"), "p");
            registry.finish(&id, Ok("done".into()), Vec::new());
            ids.push(id);
        }
        assert!(
            registry.snapshot(&ids[0]).is_none(),
            "the oldest settled agent is let go"
        );
        for id in &ids[1..] {
            assert!(registry.snapshot(id).is_some(), "{id} is kept");
        }
        // A running agent never counts against the cap, and is never evicted.
        let (running, _cancel) = registry.register_agent(GENERAL_PURPOSE, "live", "p");
        assert!(registry.snapshot(&running).is_some());
        assert!(registry.snapshot(&ids[1]).is_some());
    }

    #[test]
    fn snapshots_list_the_agents_in_launch_order() {
        let registry = test_registry();
        let (first, _c1) = registry.register_agent(GENERAL_PURPOSE, "first", "p");
        let (second, _c2) = registry.register_agent("explore", "second", "p");
        let listed: Vec<String> = registry
            .snapshots()
            .into_iter()
            .map(|snap| snap.id)
            .collect();
        assert_eq!(listed, [first, second]);
    }

    #[test]
    fn clear_forgets_every_agent() {
        let registry = test_registry();
        let (id, cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.clear();
        assert!(
            cancel.is_cancelled(),
            "a wiped conversation stops its agents"
        );
        assert!(registry.snapshot(&id).is_none());
        assert!(registry.snapshots().is_empty());
    }

    #[test]
    fn a_settled_agents_runtime_stands_still() {
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.finish(&id, Ok("done".into()), Vec::new());
        let first = registry.snapshot(&id).unwrap().runtime;
        std::thread::sleep(Duration::from_millis(15));
        assert_eq!(registry.snapshot(&id).unwrap().runtime, first);
    }

    #[test]
    fn a_resumed_agents_runtime_and_calls_add_up_over_its_runs() {
        // One agent, one life: its report's numbers cover every run, so a
        // follow-up's frame never reads as that run's alone (a live model read
        // `9s · 5 tool uses` as five calls the follow-up made — it made none).
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.record_call(&id, "Bash(curl one)");
        std::thread::sleep(Duration::from_millis(20));
        registry.finish(&id, Ok("first".into()), vec![ChatMessage::user("p")]);
        let first = registry.snapshot(&id).unwrap().runtime;
        assert!(matches!(
            registry.resume(&id, "and then?"),
            Resume::Continue { .. }
        ));
        let _ = registry.take_pending_texts(&id);
        std::thread::sleep(Duration::from_millis(20));
        registry.finish(&id, Ok("second".into()), Vec::new());
        let snap = registry.snapshot(&id).unwrap();
        assert!(snap.runtime > first, "{:?} after {first:?}", snap.runtime);
        assert_eq!(snap.tool_uses, 1);
        assert_eq!(
            snap.follow_ups,
            [FollowUp {
                at: 1,
                from_user: None
            }],
            "the message arrived after the first call"
        );
    }

    #[test]
    fn every_message_an_agent_reads_marks_its_timeline() {
        // A message the loop drains (a queued `agentsend`, a resume's, one the
        // user typed into its session) and a chat continuation alike: the
        // report shows where in the agent's calls each arrived.
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.take_pending_texts(&id).is_empty());
        assert!(
            registry.snapshot(&id).unwrap().follow_ups.is_empty(),
            "nothing read"
        );
        registry.record_call(&id, "Read(a)");
        assert!(registry.queue_input(&id, "also b"));
        let _ = read_queued(&registry, &id);
        registry.record_call(&id, "Read(b)");
        registry.note_user_message(&id, "and c", None);
        let at: Vec<usize> = registry
            .snapshot(&id)
            .unwrap()
            .follow_ups
            .iter()
            .map(|follow_up| follow_up.at)
            .collect();
        assert_eq!(at, [1, 2]);
    }

    #[test]
    fn a_message_the_user_typed_is_told_apart_from_the_leads() {
        // The lead must learn which messages the *user* sent its agent — a
        // session-view chat it never wrote (docs/agents/agent-tools.md). The report
        // quotes the user's message where it arrived; the lead's own
        // `agentsend` (and a routed shell note) stays the bare mark.
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.queue_input(&id, "lead's own"));
        let _ = read_queued(&registry, &id);
        registry.record_call(&id, "Read(a)");
        assert!(registry.queue_user_input(&id, "also check\nManila"));
        assert_eq!(
            read_queued(&registry, &id),
            ["also check\nManila"],
            "the loop reads the text either way"
        );
        assert_eq!(registry.user_messages(&id), ["also check\nManila"]);
        let report = output_report(&registry.snapshot(&id).unwrap());
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(
            lines[1..4],
            [
                AGENT_FOLLOW_UP_MARK,
                "Read(a)",
                "— message from the user: also check Manila —"
            ],
            "{report}"
        );
    }

    #[test]
    fn the_users_messages_are_the_current_runs_own() {
        // What a run's answer is told it answered: a continuation starts
        // with none, then counts the chat that started it.
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.queue_user_input(&id, "first"));
        let _ = registry.take_pending_texts(&id);
        registry.finish(&id, Ok("one".into()), vec![ChatMessage::user("p")]);
        assert_eq!(registry.user_messages(&id), ["first"]);
        assert!(registry.begin_continuation(&id).is_some());
        assert!(registry.user_messages(&id).is_empty(), "a new run");
        registry.note_user_message(&id, "second", None);
        assert_eq!(registry.user_messages(&id), ["second"]);
        assert!(registry.user_messages("nope").is_empty());
    }

    #[test]
    fn alt_up_takes_back_a_users_queued_message() {
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.queue_user_input(&id, "oops"));
        assert!(registry.has_pending_inputs(&id));
        assert_eq!(registry.take_last_input(&id).as_deref(), Some("oops"));
        assert!(registry.take_pending_texts(&id).is_empty());
        assert!(registry.user_messages(&id).is_empty(), "never read");
    }

    #[test]
    fn alt_up_never_takes_back_the_leads_message() {
        // Alt+Up pulls back what the *user* typed: a message the lead's
        // `agentsend` queued has no row and no composer to return to, so
        // taking it would silently drop it.
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.queue_user_input(&id, "mine"));
        assert!(matches!(registry.resume(&id, "the lead's"), Resume::Queued));
        assert_eq!(registry.take_last_input(&id).as_deref(), Some("mine"));
        assert_eq!(
            registry.take_last_input(&id),
            None,
            "only the lead's is left"
        );
        assert_eq!(registry.take_pending_texts(&id), ["the lead's"]);
    }

    #[test]
    fn a_stop_drops_the_messages_its_loop_never_read() {
        // A stopped loop reads nothing more, and the roster drops the rows
        // that promised a delivery — so the registry drops the messages too,
        // or a later continuation delivers them unannounced, the user's
        // passing as the lead's (docs/input/queue.md).
        let registry = test_registry();
        let (by_user, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.queue_user_input(&by_user, "too late"));
        let _ = registry.kill(&by_user);
        assert!(!registry.has_pending_inputs(&by_user));

        let (by_lead, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.queue_user_input(&by_lead, "too late"));
        let _ = registry.stop(&by_lead, None);
        assert!(!registry.has_pending_inputs(&by_lead));
        registry.settle(
            &by_lead,
            Ok(String::new()),
            vec![ChatMessage::user("p")],
            None,
        );
        assert!(matches!(
            registry.resume(&by_lead, "go on"),
            Resume::Continue { .. }
        ));
        assert_eq!(registry.take_pending_texts(&by_lead), ["go on"]);
    }

    /// A finished agent whose completion notice went out unobserved, with a
    /// board to post it on.
    fn settled_with_notice() -> (AgentRegistry, String, crate::background::BackgroundRegistry) {
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.settle(
            &id,
            Ok("answer".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let board = crate::background::BackgroundRegistry::new(tx, std::env::temp_dir());
        (registry, id, board)
    }

    /// How long `exited_shell`'s shell has to start, say `done` and exit
    /// before the test calls it hung: a guard, not a measure. A cold
    /// `powershell.exe` takes 3–5 s on CI's Windows runners, and has taken
    /// over 10 s on the ARM64 one.
    const SHELL_EXIT_LIMIT: Duration = Duration::from_secs(60);

    /// A captured shell `agent` launched and nobody observed exiting — its
    /// notice still unread. No terminal or interactive input is involved.
    fn exited_shell(
        agents: &AgentRegistry,
        agent: &str,
    ) -> (
        tempfile::TempDir,
        crate::background::BackgroundRegistry,
        String,
    ) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let dir = tempfile::tempdir().expect("a temp dir");
        let board = crate::background::BackgroundRegistry::new(tx, dir.path().to_path_buf())
            .with_agents(agents.clone());
        let origin = crate::background::BgOrigin {
            agent_id: agent.to_string(),
            agent_type: GENERAL_PURPOSE.to_string(),
        };
        let command = if cfg!(windows) {
            "Write-Output 'done'"
        } else {
            "echo done"
        };
        let task = board
            .launch_from(command, None, true, Some(origin))
            .expect("launches");
        let deadline = Instant::now() + SHELL_EXIT_LIMIT;
        loop {
            match rx.try_recv() {
                Ok(crate::background::BgEvent::Exited {
                    id,
                    observed: false,
                    ..
                }) if id == task.id => return (dir, board, id),
                Ok(_) => {}
                Err(_) => {
                    assert!(std::time::Instant::now() < deadline, "never exited");
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
    }

    #[test]
    fn a_routed_exit_is_claimed_by_its_launcher_from_its_own_queue() {
        // One level down, the reported race: a subagent's shell ended while
        // the subagent was writing a call to it, and the note went to the
        // subagent's own queue, unread. Its call reports the exit itself and
        // takes the note back (docs/tools/bash-tools.md *One notice per exit*).
        let registry = test_registry();
        let (agent, _cancel) = registry.register(GENERAL_PURPOSE);
        let (_dir, board, shell) = exited_shell(&registry, &agent);
        assert!(matches!(
            registry.route_shell_note(&agent, &shell, "[background] note", false, &board),
            Route::Routed(_)
        ));
        assert!(
            board.claim_exit(&shell, None).is_none(),
            "the lead cannot take a subagent's note"
        );
        let exit = board
            .claim_exit(&shell, Some(&agent))
            .expect("its launcher claims it from its own queue");
        assert_eq!(exit.code, Some(0));
        assert!(
            registry.take_pending_texts(&agent).is_empty(),
            "the note it would have read is gone"
        );
    }

    #[test]
    fn a_routed_exit_the_agent_already_read_is_not_claimed() {
        let registry = test_registry();
        let (agent, _cancel) = registry.register(GENERAL_PURPOSE);
        let (_dir, board, shell) = exited_shell(&registry, &agent);
        registry.route_shell_note(&agent, &shell, "[background] note", false, &board);
        assert_eq!(registry.take_pending_texts(&agent), ["[background] note"]);
        assert!(board.claim_exit(&shell, Some(&agent)).is_none());
    }

    #[test]
    fn an_exit_a_call_already_reported_routes_nothing() {
        let registry = test_registry();
        let (agent, _cancel) = registry.register(GENERAL_PURPOSE);
        let (_dir, board, shell) = exited_shell(&registry, &agent);
        assert!(board.claim_exit(&shell, Some(&agent)).is_some());
        assert_eq!(
            registry.route_shell_note(&agent, &shell, "[background] note", false, &board),
            Route::Covered
        );
        assert!(registry.take_pending_texts(&agent).is_empty());
    }

    #[test]
    fn a_settled_launcher_leaves_its_note_to_the_board() {
        let registry = test_registry();
        let (agent, _cancel) = registry.register(GENERAL_PURPOSE);
        registry.settle(&agent, Ok("done".into()), Vec::new(), None);
        let (_dir, board, shell) = exited_shell(&registry, &agent);
        assert_eq!(
            registry.route_shell_note(&agent, &shell, "[background] note", false, &board),
            Route::Unheard
        );
        assert!(
            board
                .post_exit_notice(&shell, "[background] note".into(), true)
                .is_some(),
            "the board takes it, still tracked"
        );
    }

    /// The board number of a notice the loop posted as owed.
    fn posted(post: NoticePost) -> u64 {
        match post {
            NoticePost::Posted(Some(seq)) => seq,
            other => panic!("expected an owed, posted notice, got {other:?}"),
        }
    }

    #[test]
    fn a_report_before_the_notice_is_posted_cancels_it() {
        // `agentoutput` read the answer before the loop got to its notice:
        // the loop must not post it (docs/agents/agent-tools.md *One notice per
        // answer*).
        let (registry, id, board) = settled_with_notice();
        assert!(registry.report_settled(&id, 0, Some(&board)).is_empty());
        assert_eq!(
            registry.post_notice(&id, 0, &board, Some("note".into())),
            NoticePost::Covered
        );
        assert!(board.take_pending_notices().is_empty());
    }

    #[test]
    fn a_report_retracts_a_posted_notice_the_lead_has_not_taken() {
        let (registry, id, board) = settled_with_notice();
        let seq = posted(registry.post_notice(&id, 0, &board, Some("note".into())));
        assert!(registry.report_settled(&id, 0, Some(&board)).is_empty());
        assert!(board.take_pending_notices().is_empty(), "off the board");
        assert!(board.take_retracted(seq), "its cell is not owed either");
        assert!(!board.take_retracted(seq), "once");
    }

    #[test]
    fn a_report_after_the_lead_took_the_notice_is_a_re_read() {
        let (registry, id, board) = settled_with_notice();
        let seq = posted(registry.post_notice(&id, 0, &board, Some("note".into())));
        assert_eq!(board.take_pending_notices().len(), 1, "the lead read it");
        assert!(registry.report_settled(&id, 0, Some(&board)).is_empty());
        assert!(!board.take_retracted(seq), "the cell records what it read");
    }

    #[test]
    fn a_report_retracts_only_its_own_agents_notice() {
        let (registry, id, board) = settled_with_notice();
        board.post_notice("a shell finished".into(), true);
        posted(registry.post_notice(&id, 0, &board, Some("note".into())));
        assert!(registry.report_settled(&id, 0, Some(&board)).is_empty());
        let left = board.take_pending_notices();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].context, "a shell finished");
    }

    #[test]
    fn a_settle_that_owed_no_notice_is_still_accounted_for() {
        // A foreground agent's settle posts nothing (its group carried the
        // answer); its resumed run's later settle must still be the one a
        // report retracts.
        let (registry, id, board) = settled_with_notice();
        assert_eq!(
            registry.post_notice(&id, 0, &board, None),
            NoticePost::Posted(None)
        );
        assert!(matches!(
            registry.resume(&id, "again"),
            Resume::Continue { .. }
        ));
        registry.settle(
            &id,
            Ok("second".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        let seq = posted(registry.post_notice(&id, 1, &board, Some("note".into())));
        assert!(registry.report_settled(&id, 1, Some(&board)).is_empty());
        assert!(board.take_pending_notices().is_empty());
        assert!(board.take_retracted(seq));
    }

    #[test]
    fn a_retraction_costs_only_the_notice_it_took_back() {
        // The loop holds a notice's cell until the lead reads it, so a
        // retracted notice is still held when the resumed agent's next one
        // is posted, both settling at the turn's end: the first must stay
        // taken back and the second keep its cell — which a mark kept per
        // agent could not tell apart.
        let (registry, id, board) = settled_with_notice();
        let first = posted(registry.post_notice(&id, 0, &board, Some("first".into())));
        assert!(registry.report_settled(&id, 0, Some(&board)).is_empty());
        assert!(matches!(
            registry.resume(&id, "again"),
            Resume::Continue { .. }
        ));
        registry.settle(
            &id,
            Ok("second".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        let second = posted(registry.post_notice(&id, 1, &board, Some("second".into())));
        assert!(board.take_retracted(first), "the first stays taken back");
        assert!(!board.take_retracted(second), "the second keeps its cell");
    }

    #[test]
    fn a_notice_a_wait_observed_is_never_retracted_or_suppressed() {
        // A held event released observed posts nothing; a report then has
        // nothing owed and nothing on the board.
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.begin_wait(&id));
        registry.settle(
            &id,
            Ok("answer".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        let _ = registry.end_wait(&id, true);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let board = crate::background::BackgroundRegistry::new(tx, std::env::temp_dir());
        assert!(registry.report_settled(&id, 0, Some(&board)).is_empty());
        assert!(board.take_pending_notices().is_empty());
    }

    /// `settled_with_notice`'s agent after the user started it again: the
    /// lead read its first run's completion, and the note that it runs again
    /// is on the board — the run it announces still going.
    fn resumed_with_note() -> (
        AgentRegistry,
        String,
        crate::background::BackgroundRegistry,
        u64,
    ) {
        let (registry, id, board) = settled_with_notice();
        posted(registry.post_notice(&id, 0, &board, Some("finished".into())));
        assert_eq!(board.take_pending_notices().len(), 1, "the lead read it");
        let _ = registry
            .begin_continuation(&id)
            .expect("settled, its conversation stored");
        let seq = registry
            .post_resume_notice(&id, &board, "running again".into())
            .expect("the run it announces is going");
        (registry, id, board, seq)
    }

    #[test]
    fn a_resume_note_is_posted_only_while_its_run_is_going() {
        // Under the registry lock, where a report of the run's end and the
        // lead's stop take it back, so neither can cross it
        // (docs/agents/agent-tools.md *A resume is news when it starts*): a run
        // already over is told by its completion notice, which quotes the
        // user's messages too, and one the lead stopped by the stop's report.
        let (registry, id, board) = settled_with_notice();
        assert_eq!(
            registry.post_resume_notice(&id, &board, "running again".into()),
            None,
            "the run is over"
        );
        let _ = registry.begin_continuation(&id).expect("settled");
        let _ = registry.stop(&id, Some(&board));
        assert_eq!(
            registry.post_resume_notice(&id, &board, "running again".into()),
            None,
            "the lead stopped it first"
        );
        assert_eq!(
            registry.post_resume_notice("nope", &board, "running again".into()),
            None
        );
        assert!(board.take_pending_notices().is_empty());
    }

    #[test]
    fn a_report_of_the_resumed_runs_end_takes_its_resume_note_back() {
        // The look lands before the loop has posted the run's completion: the
        // report cancels that notice, and the note that the run is going must
        // go with it — read after the answer, it would say the agent runs and
        // that a notice will come (docs/agents/agent-tools.md *A resume is news when
        // it starts*).
        let (registry, id, board, resume) = resumed_with_note();
        registry.settle(
            &id,
            Ok("second".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        assert!(registry.report_settled(&id, 1, Some(&board)).is_empty());
        assert!(board.take_pending_notices().is_empty(), "off the board");
        assert!(board.take_retracted(resume), "its cell is not owed either");
        assert_eq!(
            registry.post_notice(&id, 1, &board, Some("second".into())),
            NoticePost::Covered
        );
    }

    #[test]
    fn a_report_after_the_completion_was_posted_takes_both_notes_back() {
        let (registry, id, board, resume) = resumed_with_note();
        registry.settle(
            &id,
            Ok("second".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        let completion = posted(registry.post_notice(&id, 1, &board, Some("second".into())));
        assert!(registry.report_settled(&id, 1, Some(&board)).is_empty());
        assert!(board.take_pending_notices().is_empty());
        assert!(board.take_retracted(resume));
        assert!(board.take_retracted(completion));
    }

    #[test]
    fn a_report_of_a_run_the_user_has_since_restarted_keeps_its_resume_note() {
        // The lead's look read the run that ended; the user started it again
        // before the report reached the registry. The completion it read is
        // taken back, but the note that the agent runs again is about a run
        // the lead has not heard of.
        let (registry, id, board) = settled_with_notice();
        let read = posted(registry.post_notice(&id, 0, &board, Some("finished".into())));
        let _ = registry.begin_continuation(&id).expect("settled");
        let resume = registry
            .post_resume_notice(&id, &board, "running again".into())
            .expect("going");
        assert!(registry.report_settled(&id, 0, Some(&board)).is_empty());
        assert!(board.take_retracted(read), "the answer it reported");
        let left = board.take_pending_notices();
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(left[0].seq, resume, "the news it has not had");
    }

    #[test]
    fn the_leads_stop_takes_back_only_the_note_that_the_run_is_going() {
        // `agentkill`'s report is the run's end, and no notice follows a stop
        // the lead made itself: "running again, you will be notified" would
        // reach it after the fact (docs/agents/agent-tools.md). The run before ended
        // in a completion the lead has not read, which says what the stop's
        // report does not.
        let (registry, id, board) = settled_with_notice();
        let earlier = posted(registry.post_notice(&id, 0, &board, Some("finished".into())));
        let _ = registry.begin_continuation(&id).expect("settled");
        let resume = registry
            .post_resume_notice(&id, &board, "running again".into())
            .expect("going");
        let stop = registry.stop(&id, Some(&board)).expect("known");
        assert!(stop.was_live);
        assert!(board.take_retracted(resume));
        let left = board.take_pending_notices();
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(left[0].seq, earlier);
    }

    #[test]
    fn the_leads_stop_of_a_run_already_over_takes_back_its_resume_note() {
        // The resumed run ended before the lead read the note, and the lead
        // stops the agent all the same: nothing is stopped, but the report
        // it gets says the agent is done, so "running again" read after it
        // would contradict it. The run's completion still says the rest.
        let (registry, id, board, resume) = resumed_with_note();
        registry.settle(
            &id,
            Ok("second".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        let stop = registry.stop(&id, Some(&board)).expect("known");
        assert!(!stop.was_live, "nothing was running");
        assert!(board.take_retracted(resume));
        assert!(
            matches!(
                registry.post_notice(&id, 1, &board, Some("second".into())),
                NoticePost::Posted(Some(_))
            ),
            "the run's completion is still owed"
        );
    }

    #[test]
    fn each_continuation_is_a_new_run_and_its_settle_names_it() {
        // A report covers one run, so what it accounts for is counted by run:
        // the launch is run 0, each continuation the next (docs/agents/agent-tools.md
        // *One notice per answer*).
        let (registry, mut rx) = watched_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert_eq!(registry.snapshot(&id).unwrap().run, 0);
        registry.settle(
            &id,
            Ok("first".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        assert!(matches!(
            registry.resume(&id, "more"),
            Resume::Continue { .. }
        ));
        assert_eq!(registry.snapshot(&id).unwrap().run, 1);
        registry.settle(
            &id,
            Ok("second".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        let runs: Vec<u64> = drain(&mut rx)
            .into_iter()
            .filter_map(|event| match event {
                AgentEvent::Settled { run, .. } => Some(run),
                _ => None,
            })
            .collect();
        assert_eq!(runs, [0, 1]);
        let _ = registry.begin_continuation(&id).expect("settled");
        assert_eq!(
            registry.snapshot(&id).unwrap().run,
            2,
            "a chat continuation is a run too"
        );
    }

    #[test]
    fn a_report_cancels_only_its_own_runs_unposted_notice() {
        // Two runs ended unobserved and the loop has posted neither notice: a
        // report of the second cancels the second's, never the first's.
        let (registry, id, board) = settled_with_notice();
        let _ = registry.begin_continuation(&id).expect("settled");
        registry.settle(
            &id,
            Ok("second".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        assert!(
            registry.report_settled(&id, 1, Some(&board)).is_empty(),
            "nothing earlier was posted to hand back"
        );
        assert!(
            matches!(
                registry.post_notice(&id, 0, &board, Some("first".into())),
                NoticePost::Posted(Some(_))
            ),
            "the first run's answer is still owed"
        );
        assert_eq!(
            registry.post_notice(&id, 1, &board, Some("second".into())),
            NoticePost::Covered
        );
    }

    #[test]
    fn a_report_takes_back_every_note_of_its_run() {
        // A note already posted for the run — the user's stop, posted the
        // moment it lands, tagged with the run the stop found — while the
        // run's own end is still owed: the report covers the run, so neither
        // may reach the lead after it.
        let (registry, id, board) = settled_with_notice();
        let posted_note = board.post_agent_notice("stopped".into(), &id, Some(0));
        assert!(registry.report_settled(&id, 0, Some(&board)).is_empty());
        assert!(
            board.take_retracted(posted_note),
            "the posted note is taken back"
        );
        assert_eq!(
            registry.post_notice(&id, 0, &board, Some("note".into())),
            NoticePost::Covered,
            "and the owed one never posts"
        );
    }

    #[test]
    fn a_report_hands_back_an_earlier_runs_unread_answer() {
        // The report covers the run it read. The run before it ended unread
        // on the board, and taking that note back for nothing would lose its
        // answer — so it is handed to the report to carry instead.
        let (registry, id, board) = settled_with_notice();
        let first = posted(registry.post_notice(&id, 0, &board, Some("the first answer".into())));
        let _ = registry.begin_continuation(&id).expect("settled");
        registry.settle(
            &id,
            Ok("second".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        assert_eq!(
            registry.report_settled(&id, 1, Some(&board)),
            ["the first answer"]
        );
        assert!(
            board.take_pending_notices().is_empty(),
            "the report carries it now"
        );
        assert!(board.take_retracted(first), "and its cell is not owed");
        assert_eq!(
            registry.post_notice(&id, 1, &board, Some("second".into())),
            NoticePost::Covered
        );
    }

    #[test]
    fn a_wait_that_follows_the_users_next_run_still_hands_back_the_first_answer() {
        // The lead waits on the agent; the user's message, queued as it wrote
        // its last reply, starts the next run the instant that one ends, so
        // the wait — seeing the agent at work again — reports the second run.
        // The first run's answer, released as a notice by the restart, used
        // to be taken back by that report unread.
        let (registry, mut rx) = watched_registry();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let board = crate::background::BackgroundRegistry::new(tx, std::env::temp_dir());
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        assert!(registry.begin_wait(&id));
        registry.settle(
            &id,
            Ok("first".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        let _ = registry.begin_continuation(&id).expect("settled");
        let first = posted(registry.post_notice(&id, 0, &board, Some("the first answer".into())));
        registry.settle(
            &id,
            Ok("second".into()),
            vec![ChatMessage::user("p")],
            Some(StreamEvent::StreamDone),
        );
        let snap = registry.end_wait(&id, true).expect("known");
        assert_eq!(snap.run, 1);
        assert_eq!(snap.state, AgentState::Done("second".into()));
        assert_eq!(
            registry.report_settled(&id, snap.run, Some(&board)),
            ["the first answer"]
        );
        assert!(board.take_retracted(first));
        let settles: Vec<(u64, bool)> = drain(&mut rx)
            .into_iter()
            .filter_map(|event| match event {
                AgentEvent::Settled { run, observed, .. } => Some((run, observed)),
                _ => None,
            })
            .collect();
        assert_eq!(
            settles,
            [(0, false), (1, true)],
            "the first run owed its notice, the wait reported the second"
        );
    }

    fn snapshot(state: AgentState, calls: &[&str]) -> AgentSnapshot {
        AgentSnapshot {
            id: "a7k2m9x4q".into(),
            description: "Fetch GitHub profile".into(),
            agent_type: GENERAL_PURPOSE.into(),
            state,
            runtime: Duration::from_secs(42),
            tool_uses: calls.len(),
            calls: calls.iter().map(|call| (*call).to_string()).collect(),
            follow_ups: Vec::new(),
            updates: Vec::new(),
            run: 0,
        }
    }

    fn update(at: usize, read: usize, text: &str) -> ProgressUpdate {
        ProgressUpdate {
            at,
            read,
            text: text.to_string(),
        }
    }

    #[test]
    fn a_progress_update_is_recorded_where_the_agent_said_it() {
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "Fetch GitHub profile", "p");
        registry.record_update(&id, " \n\n ");
        assert!(
            registry.snapshot(&id).unwrap().updates.is_empty(),
            "a blank run is no update"
        );
        registry.record_update(&id, "\n  I'll start with the profile.  \n");
        registry.record_call(&id, "Bash(curl one)");
        assert!(registry.queue_input(&id, "also check the gists"));
        let _ = read_queued(&registry, &id);
        registry.record_update(&id, "Noted — the gists too.");
        assert_eq!(
            registry.snapshot(&id).unwrap().updates,
            [
                update(0, 0, "I'll start with the profile."),
                update(1, 1, "Noted — the gists too."),
            ],
            "after how many calls, and after how many messages it read"
        );
    }

    #[test]
    fn the_run_recorder_keeps_what_the_agent_said_before_more_work() {
        // The forwarder's bookkeeping (llm::backend::spawn_subagent_run): each
        // call it starts goes on the record, and each run of text more work
        // followed is a progress update — the very points that used to throw
        // the text away (docs/agents/agent-progress.md).
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        let start = |args: &str| StreamEvent::ToolStart {
            name: "Bash".into(),
            args: args.into(),
            detail: None,
            arguments: None,
        };
        let end = StreamEvent::ToolEnd {
            output: "{}".into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        };
        let mut recorder = RunRecorder::new(registry.clone(), id.clone());
        for event in [
            chunk("I'll start "),
            chunk("with the profile."),
            StreamEvent::ToolBatch(vec![ToolCallSummary {
                name: "Bash".into(),
                args: "curl one".into(),
            }]),
            start("curl one"),
            end.clone(),
            // No batch announced: the call's own start ends the text first.
            chunk("It lists 42 repos."),
            start("curl two"),
            end,
            // A message read mid-run, a stop hook's continuation: the text
            // before each was said on the way, and is not the answer.
            chunk("Halfway there."),
            StreamEvent::Steered {
                text: "also the gists".into(),
            },
            chunk("Done, I think."),
            StreamEvent::HookNote {
                label: "Stop hook".into(),
                text: "run the tests too".into(),
                report: None,
            },
            chunk("It has 42 repos."),
        ] {
            recorder.observe(&event);
        }
        let snapshot = registry.snapshot(&id).unwrap();
        assert_eq!(snapshot.calls, ["Bash(curl one)", "Bash(curl two)"]);
        assert_eq!(
            snapshot.updates,
            [
                update(0, 0, "I'll start with the profile."),
                update(1, 0, "It lists 42 repos."),
                update(2, 0, "Halfway there."),
                update(2, 0, "Done, I think."),
            ]
        );
        assert_eq!(
            recorder.into_answer(),
            "It has 42 repos.",
            "the run of text nothing followed is the answer, whole"
        );
    }

    #[test]
    fn a_restarted_reply_hands_the_lead_only_the_attempt_that_got_through() {
        // docs/llm/offline.md *A connection lost mid-reply*: the forwarder had
        // been collecting the failed attempt's text as the agent's answer.
        // The retry voids it — neither glued to the reply that replaces it
        // nor kept as something the agent said on the way.
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        let mut recorder = RunRecorder::new(registry.clone(), id.clone());
        recorder.observe(&chunk("It has 4"));
        recorder.observe(&StreamEvent::Retrying { attempt: 1, max: 3 });
        recorder.observe(&chunk("It has 42 repos."));
        assert!(
            registry.snapshot(&id).unwrap().updates.is_empty(),
            "the withdrawn text was never said on the way"
        );
        assert_eq!(recorder.into_answer(), "It has 42 repos.");
    }

    /// A call's start, as the forwarder relays it.
    fn bash_start(args: &str) -> StreamEvent {
        StreamEvent::ToolStart {
            name: "Bash".into(),
            args: args.into(),
            detail: None,
            arguments: None,
        }
    }

    #[test]
    fn a_message_read_after_a_call_is_marked_after_it_however_far_behind_the_forwarder_runs() {
        // The agent's loop runs ahead of the forwarder relaying its stream:
        // by the time the forwarder relays the call, the loop has already
        // drained the message queued for the next round. The mark goes where
        // the stream announces the message, after the call and after what
        // the agent said before it — not wherever the forwarder happened to
        // be when the loop drained (docs/agents/agent-progress.md).
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        let mut recorder = RunRecorder::new(registry.clone(), id.clone());
        assert!(registry.queue_input(&id, "also the stars"));
        let read = registry.take_pending_texts(&id);
        recorder.observe(&chunk("I'll start with the profile."));
        recorder.observe(&StreamEvent::ToolBatch(Vec::new()));
        recorder.observe(&bash_start("curl one"));
        for text in read {
            recorder.observe(&StreamEvent::Steered { text });
        }
        let report = output_report(&registry.snapshot(&id).unwrap());
        assert!(
            report.contains(
                "Agent: I'll start with the profile.\nBash(curl one)\n— message received —"
            ),
            "{report}"
        );
    }

    #[test]
    fn each_drain_is_marked_where_its_own_announcement_lands() {
        // The loop can drain twice before the forwarder relays the first
        // drain's announcement: each drain's mark goes where its own
        // announcement lands, never both at the first.
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        let mut recorder = RunRecorder::new(registry.clone(), id.clone());
        assert!(registry.queue_input(&id, "first"));
        let first = registry.take_pending_texts(&id);
        assert!(registry.queue_user_input(&id, "second"));
        assert!(registry.queue_user_input(&id, "third"));
        let second = registry.take_pending_texts(&id);
        for text in first {
            recorder.observe(&StreamEvent::Steered { text });
        }
        recorder.observe(&bash_start("curl one"));
        for text in second {
            recorder.observe(&StreamEvent::Steered { text });
        }
        let report = output_report(&registry.snapshot(&id).unwrap());
        assert!(
            report.contains(
                "— message received —\nBash(curl one)\n\
                 — message from the user: second —\n— message from the user: third —"
            ),
            "{report}"
        );
    }

    #[test]
    fn a_message_read_but_never_announced_is_marked_when_the_run_ends() {
        // A run cut short between the drain and the forwarder relaying it:
        // the agent did read the message, so its mark is placed late rather
        // than lost — and the run's answer is told the user's message it read.
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.record_call(&id, "Bash(curl one)");
        assert!(registry.queue_user_input(&id, "also the stars"));
        let _ = registry.take_pending_texts(&id);
        assert_eq!(registry.user_messages(&id), ["also the stars"]);
        registry.finish(&id, Ok("done".into()), Vec::new());
        let report = output_report(&registry.snapshot(&id).unwrap());
        assert!(
            report.contains("Bash(curl one)\n— message from the user: also the stars —"),
            "{report}"
        );
        assert_eq!(registry.user_messages(&id), ["also the stars"]);
    }

    #[test]
    fn a_long_progress_update_is_kept_up_to_the_cap() {
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.record_update(&id, &"x".repeat(AGENT_REPORT_UPDATE_CHARS + 50));
        let snapshot = registry.snapshot(&id).unwrap();
        let text = &snapshot.updates[0].text;
        assert_eq!(
            text.chars().count(),
            AGENT_REPORT_UPDATE_CHARS + 1,
            "the cap, then the mark"
        );
        assert!(text.ends_with('…'), "{text}");
    }

    #[test]
    fn a_report_lists_each_update_where_the_agent_said_it() {
        // The request's picture (docs/agents/agent-progress.md): what the agent said
        // on its way, among its calls and the messages it read — an update
        // after the messages it had read, a multi-line one indented beneath
        // its first line, its blank lines dropped.
        let mut running = snapshot(AgentState::Running, &["Bash(curl one)", "Bash(curl two)"]);
        running.follow_ups = vec![FollowUp::lead(1)];
        running.updates = vec![
            update(0, 0, "I'll start with the profile."),
            update(
                1,
                0,
                "The profile lists 42 repos.\n\nFetching them next.\n  - newest first",
            ),
            update(1, 1, "Noted — the gists too."),
        ];
        assert_eq!(
            output_report(&running),
            [
                "Running (agent a7k2m9x4q · Fetch GitHub profile · 42s · 2 tool uses)",
                "Agent: I'll start with the profile.",
                "Bash(curl one)",
                "Agent: The profile lists 42 repos.",
                "  Fetching them next.",
                "    - newest first",
                AGENT_FOLLOW_UP_MARK,
                "Agent: Noted — the gists too.",
                "Bash(curl two)",
            ]
            .join("\n")
        );
        // An answer still closes it, after everything it said on the way.
        let mut done = running.clone();
        done.state = AgentState::Done("It has 42 repos.".into());
        done.updates.push(update(2, 1, "Both fetched."));
        let report = output_report(&done);
        assert!(
            report.ends_with(
                "Bash(curl two)\nAgent: Both fetched.\n\nFinal response:\nIt has 42 repos."
            ),
            "{report}"
        );
    }

    #[test]
    fn updates_among_the_hidden_calls_are_hidden_with_them() {
        let calls: Vec<String> = (1..=AGENT_REPORT_CALLS_MAX + 1)
            .map(|n| format!("Read(file{n}.rs)"))
            .collect();
        let refs: Vec<&str> = calls.iter().map(String::as_str).collect();
        let mut long = snapshot(AgentState::Running, &refs);
        long.updates = vec![
            update(0, 0, "Before the first call."),
            update(1, 0, "After the first call."),
            update(AGENT_REPORT_CALLS_MAX + 1, 0, "After the last call."),
        ];
        let report = output_report(&long);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[1], "… 1 earlier tool call");
        assert_eq!(lines[2], "Agent: After the first call.");
        assert_eq!(lines[3], "Read(file2.rs)");
        assert_eq!(lines.last().copied(), Some("Agent: After the last call."));
        assert!(!report.contains("Before the first call."), "{report}");
    }

    #[test]
    fn a_wait_is_handed_only_what_is_new_one_line_each_in_order() {
        // The waiting cell tails a few rows: what the agent did since the
        // last poll, a line each in the order it did it — an update cut like
        // a call, a message it read marked — and never anything twice.
        let registry = test_registry();
        let (id, _cancel) = registry.register_agent(GENERAL_PURPOSE, "d", "p");
        registry.record_update(&id, "I'll start with the profile.");
        registry.record_call(&id, "Bash(curl one)");
        // What it did before the wait is the report's.
        let mut cursor = ProgressCursor::at(&registry.snapshot(&id).unwrap());
        let quiet = registry.progress(&id, &mut cursor).unwrap();
        assert!(quiet.lines.is_empty(), "{:?}", quiet.lines);
        assert!(quiet.running);
        registry.record_update(&id, "Found it.\n\nNow the repositories.");
        registry.record_call(&id, "Bash(curl two\n  --silent)");
        assert!(registry.queue_input(&id, "also the stars"));
        let _ = read_queued(&registry, &id);
        registry.record_update(&id, &"y".repeat(400));
        let lines = registry.progress(&id, &mut cursor).unwrap().lines;
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(
            lines[..3],
            [
                "Agent: Found it. Now the repositories.",
                "Bash(curl two --silent)",
                AGENT_FOLLOW_UP_MARK,
            ]
        );
        assert!(lines[3].starts_with("Agent: yyy"), "{}", lines[3]);
        assert!(lines[3].ends_with('…'), "{}", lines[3]);
        assert!(
            lines[3].chars().count() <= AGENT_REPORT_CALL_CHARS + 1,
            "{}",
            lines[3]
        );
        assert!(
            registry
                .progress(&id, &mut cursor)
                .unwrap()
                .lines
                .is_empty(),
            "nothing new, nothing handed over"
        );
        registry.finish(&id, Ok("done".into()), Vec::new());
        assert!(!registry.progress(&id, &mut cursor).unwrap().running);
        assert!(registry.progress("a000nope0", &mut cursor).is_none());
    }

    #[test]
    fn a_report_marks_where_each_follow_up_arrived() {
        let mut done = snapshot(
            AgentState::Done("alter-zero.".into()),
            &["Bash(curl one)", "Bash(curl two)"],
        );
        done.follow_ups = vec![FollowUp::lead(1), FollowUp::lead(2)];
        let report = output_report(&done);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(
            lines[1..5],
            [
                "Bash(curl one)",
                AGENT_FOLLOW_UP_MARK,
                "Bash(curl two)",
                AGENT_FOLLOW_UP_MARK
            ],
            "a follow-up that started no calls still shows: {report}"
        );
        // One past the cap: the marks before the kept calls are counted with
        // them, never shown out of place.
        let calls: Vec<String> = (1..=AGENT_REPORT_CALLS_MAX + 1)
            .map(|n| format!("Read(file{n}.rs)"))
            .collect();
        let refs: Vec<&str> = calls.iter().map(String::as_str).collect();
        let mut long = snapshot(AgentState::Running, &refs);
        long.follow_ups = vec![
            FollowUp::lead(0),
            FollowUp::lead(AGENT_REPORT_CALLS_MAX + 1),
        ];
        let report = output_report(&long);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[1], "… 1 earlier tool call");
        assert_eq!(lines[2], "Read(file2.rs)");
        assert_eq!(lines.last().copied(), Some(AGENT_FOLLOW_UP_MARK));
        assert_eq!(
            lines
                .iter()
                .filter(|line| **line == AGENT_FOLLOW_UP_MARK)
                .count(),
            1
        );
    }

    #[test]
    fn report_call_lines_are_what_a_wait_streams() {
        // The waiting cell and the report show a call the same way: one line.
        assert_eq!(report_call("Bash(echo a\n  echo b)"), "Bash(echo a echo b)");
    }

    #[test]
    fn an_output_report_frames_the_state_over_the_calls() {
        // The user's picture: the tool calls as one-liners, no outputs.
        let report = output_report(&snapshot(
            AgentState::Running,
            &[
                "Bash(curl -s https://api.github.com/users/linuztx)",
                "Bash(curl -s https://api.github.com/users/linuztx/events/public)",
            ],
        ));
        assert_eq!(
            report,
            "Running (agent a7k2m9x4q · Fetch GitHub profile · 42s · 2 tool uses)\n\
             Bash(curl -s https://api.github.com/users/linuztx)\n\
             Bash(curl -s https://api.github.com/users/linuztx/events/public)"
        );
        let quiet = output_report(&snapshot(AgentState::Running, &[]));
        assert_eq!(
            quiet,
            "Running (agent a7k2m9x4q · Fetch GitHub profile · 42s · 0 tool uses)\n\
             No tool calls yet."
        );
    }

    #[test]
    fn a_settled_report_carries_its_answer() {
        let done = output_report(&snapshot(
            AgentState::Done("It has 12 repos.".into()),
            &["Bash(curl …)"],
        ));
        assert_eq!(
            done,
            "Done (agent a7k2m9x4q · Fetch GitHub profile · 42s · 1 tool use)\n\
             Bash(curl …)\n\
             \n\
             Final response:\n\
             It has 12 repos."
        );
        let failed = output_report(&snapshot(AgentState::Failed("rate limited".into()), &[]));
        assert!(failed.starts_with("Failed (agent a7k2m9x4q"), "{failed}");
        assert!(failed.ends_with("Error: rate limited"), "{failed}");
    }

    #[test]
    fn a_stopped_report_says_who_stopped_it_and_whether_it_resumes() {
        let by_lead = output_report(&snapshot(AgentState::Stopped { by_user: false }, &[]));
        assert!(by_lead.starts_with("Stopped (agent a7k2m9x4q"), "{by_lead}");
        assert!(by_lead.contains("agentsend resumes it"), "{by_lead}");
        let by_user = output_report(&snapshot(AgentState::Stopped { by_user: true }, &[]));
        assert!(by_user.contains("by the user"), "{by_user}");
        assert!(!by_user.contains("agentsend resumes"), "{by_user}");
    }

    #[test]
    fn a_long_history_keeps_the_newest_calls_and_counts_the_rest() {
        let calls: Vec<String> = (1..=AGENT_REPORT_CALLS_MAX + 5)
            .map(|n| format!("Read(file{n}.rs)"))
            .collect();
        let refs: Vec<&str> = calls.iter().map(String::as_str).collect();
        let report = output_report(&snapshot(AgentState::Running, &refs));
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[1], "… 5 earlier tool calls");
        assert_eq!(lines[2], "Read(file6.rs)", "the newest are kept");
        assert_eq!(
            lines.last().copied(),
            Some(format!("Read(file{}.rs)", AGENT_REPORT_CALLS_MAX + 5).as_str())
        );
        assert_eq!(lines.len(), 2 + AGENT_REPORT_CALLS_MAX);
    }

    #[test]
    fn a_call_is_reported_on_one_line_cut_at_the_cap() {
        let long = format!("Bash(echo {}\nls)", "x".repeat(400));
        let report = output_report(&snapshot(AgentState::Running, &[long.as_str()]));
        let line = report.lines().nth(1).expect("the call");
        assert!(line.starts_with("Bash(echo xxx"), "{line}");
        assert!(line.ends_with('…'), "{line}");
        assert!(
            line.chars().count() <= AGENT_REPORT_CALL_CHARS + 1,
            "{line}"
        );
    }

    #[test]
    fn the_list_report_names_every_agent_and_its_state() {
        let mut stopped = snapshot(AgentState::Stopped { by_user: true }, &["Read(a)"]);
        stopped.id = "a9z8y7x6w".into();
        stopped.description = "Fix the tests".into();
        let mut done = snapshot(AgentState::Done("ok".into()), &["Read(a)", "Read(b)"]);
        done.id = "a1b2c3d4e".into();
        done.agent_type = "explore".into();
        done.description = "Search the repo".into();
        done.runtime = Duration::from_secs(65);
        let report = list_report(&[
            snapshot(AgentState::Running, &["Bash(curl …)"]),
            done,
            stopped,
        ]);
        assert_eq!(
            report,
            "3 agents:\n\
             - a7k2m9x4q (general-purpose) Fetch GitHub profile — running 42s · 1 tool use\n\
             - a1b2c3d4e (explore) Search the repo — done in 1m 5s · 2 tool uses\n\
             - a9z8y7x6w (general-purpose) Fix the tests — stopped by the user after 42s · 1 tool use"
        );
        assert_eq!(list_report(&[]), "No agents in this session.");
    }
}
