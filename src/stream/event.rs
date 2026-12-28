//! The reply protocol: what a backend sends the event loop
//! (`docs/architecture/design.md`).
//!
//! [`StreamEvent`] and its payload types are the whole wire between a
//! [`ReplySource`](super::ReplySource) and the app — plain data with no I/O, so
//! a real backend, the offline dummy and the tests all speak the same language.

use crate::ask::AskRequest;
use crate::permission::PermissionRequest;
use crate::tasks::TaskStore;

/// One call of a tool round as the model made it — the provider's own id, the
/// wire tool name and the model's verbatim JSON arguments — announced by
/// [`StreamEvent::RoundCalls`] in the model's order ahead of the round's
/// cells, so the records those cells resolve into carry the id the next
/// request replays (`docs/llm/prompt-caching.md`). The arguments are what a call
/// that never reaches its own [`StreamEvent::ToolStart`] is recorded with: a
/// `⎿ Waiting…` sibling an Esc resolves still replays exactly as the model
/// asked for it (`docs/input/interrupt.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoundCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
    /// Whether the model made the call through `toolcall`
    /// (`docs/tools/tool-search.md`): `name` and `arguments` are then the call
    /// it wrapped, and its record replays it wrapped again.
    pub via_toolcall: bool,
}

/// One streamed piece of a tool call the model is still **generating** — the
/// payload of [`StreamEvent::ToolCallDelta`]. Every wire format dribbles a
/// call out in pieces before the round ends; carrying *which* call a piece
/// belongs to is what lets the loop preview a `write` while its content is
/// still arriving (`docs/tools/write-streaming.md`), where the opaque fragment it
/// replaced could only be counted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolCallFragment {
    /// Which call of the round the piece belongs to: the wire's own slot —
    /// a Chat Completions `tool_calls[].index` as the accumulator resolved
    /// it, an Anthropic content-block index, a Responses `output_index`, an
    /// Ollama call's position. Stable across every piece of one call and
    /// distinct between the round's calls — an **identity**, not the call's
    /// position in the round (an Anthropic text block takes an index too).
    pub index: usize,
    /// The tool's **wire** name (`write`) on the piece that names the call —
    /// usually its first — and empty on every other piece.
    pub name: String,
    /// The next piece of the call's JSON arguments, verbatim; empty on a
    /// piece that only names the call.
    pub arguments: String,
}

impl ToolCallFragment {
    /// The text the live token tally counts for this piece — its name and
    /// its argument text, exactly what the opaque fragment string carried
    /// before the piece had a structure (`docs/screen/status-indicator.md`).
    #[must_use]
    pub fn tally_text(&self) -> String {
        format!("{}{}", self.name, self.arguments)
    }
}

/// One call in a [`StreamEvent::ToolBatch`] announcement: the `name` + short
/// `args` summary the `● name(args)` header shows — the *same* two strings the
/// call's own [`StreamEvent::ToolStart`] carries, so a `⎿ Waiting…` cell's header
/// matches the header it shows once it starts running. Carries no output/status —
/// those arrive later via `ToolStart`/`ToolEnd`. See `docs/tools/parallel-tools.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCallSummary {
    pub name: String,
    pub args: String,
}

/// One subagent announced by a [`StreamEvent::AgentBatch`]: the identity the
/// roster entry ([`crate::agents::AgentRun`]) is created from. `id` is the
/// registry id its agent-channel events will carry; `background` mirrors the
/// batch's flag (every spec in one batch shares it). See `docs/agents/agent-tool.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSpec {
    pub id: String,
    pub description: String,
    pub agent_type: String,
    pub prompt: String,
    pub background: bool,
    /// The provider's id for the `agent` call this launch answers, and the
    /// model's verbatim arguments for it — carried onto the group's record so
    /// the next request replays the call as the provider saw it
    /// (`docs/llm/prompt-caching.md`). `None` from a scripted launch.
    pub call_id: Option<String>,
    pub arguments: Option<String>,
}

/// One `agent` tool call's resolution inside a [`StreamEvent::AgentGroupDone`]:
/// the model-facing tool-result text for the agent `id` — the framed final
/// response (foreground), the launch acknowledgement (background), or the
/// stopped/failed note. `ok` picks the recorded entry's red/green when the
/// roster can no longer say (it mirrors the subagent's own outcome).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCallDone {
    pub id: String,
    pub output: String,
    pub ok: bool,
}

/// Real token usage reported by the provider for one completed request round
/// — the final `usage` frame of an OpenAI-compatible stream (asked for via
/// `stream_options.include_usage`). Unlike the app-side estimate it
/// counts **everything** the request billed — system prompt, full context,
/// reasoning — and carries the prompt-cache detail. The loop folds it into
/// the live tally via [`crate::app::App::apply_usage`]. See
/// `docs/llm/prompt-caching.md`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    /// Prompt tokens billed for the round (`prompt_tokens`) — cached reads
    /// included, per the OpenAI accounting shape.
    pub input: u64,
    /// Completion tokens the round generated (`completion_tokens`).
    pub output: u64,
    /// Input tokens served from the provider's prompt cache (a subset of
    /// `input`): `prompt_tokens_details.cached_tokens`, or the
    /// `cache_read_input_tokens` alias Venice/Anthropic-style shims use.
    pub cached: u64,
    /// Input tokens written to the cache by this round (Anthropic-style
    /// explicit caching): `prompt_tokens_details.cache_write_tokens` /
    /// `cache_creation_input_tokens`.
    pub cache_write: u64,
    /// Output tokens the round spent **thinking** (a subset of `output`):
    /// `completion_tokens_details.reasoning_tokens`. The committed
    /// `Thought for …` cell snaps its token estimate to this
    /// ([`crate::app::App::apply_usage`]); 0 when the provider reports no such
    /// detail, which keeps the estimate. See `docs/rendering/thinking-stream.md`.
    pub reasoning: u64,
}

impl TokenUsage {
    /// The round's billed total — what the tally grows by.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.input + self.output
    }
}

/// Why a tool call that did not succeed failed — the rollout's `error_kind`
/// (`docs/sessions/rollout-records.md`). Never set on a call that succeeded. The
/// spellings are codex's where codex has one (`tool_error`, `timed_out`,
/// `interrupted`, `rejected`); the rest name what only this app has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolErrorKind {
    /// It ran and failed: a nonzero exit, a missing file, an edit that
    /// matched nothing, an MCP error, arguments the tool could not read. The
    /// kind of every failure nothing more specific explains.
    ToolError,
    /// It was stopped at its time limit — a command with nowhere to keep
    /// running past its `wait`, or a question nobody answered.
    TimedOut,
    /// Esc cut it short, whether it was running or still waiting its turn.
    Interrupted,
    /// The user refused it: No at the permission prompt (Tab's amended no,
    /// Ctrl+E), or a declined question.
    Rejected,
    /// Auto mode's classifier refused it (`docs/tools/permissions.md`).
    ClassifierDenied,
    /// A hook refused it: a `PreToolUse` block or a `PermissionRequest` deny
    /// (`docs/extensions/hooks.md`).
    HookBlocked,
    /// It needed approval in a run nobody could answer (`docs/cli/headless.md`).
    ApprovalRequired,
    /// The `/settings` **Max tool calls** ceiling refused it.
    ToolCallLimit,
    /// It was in flight when the turn's request failed.
    BackendError,
    /// The provider cut the model's reply off at its output-token cap while
    /// the call's arguments were still arriving, so it never ran
    /// (`docs/llm/unfinished-replies.md`).
    CutOff,
}

impl ToolErrorKind {
    /// Every kind, in the documented order.
    pub const ALL: [Self; 10] = [
        Self::ToolError,
        Self::TimedOut,
        Self::Interrupted,
        Self::Rejected,
        Self::ClassifierDenied,
        Self::HookBlocked,
        Self::ApprovalRequired,
        Self::ToolCallLimit,
        Self::BackendError,
        Self::CutOff,
    ];

    /// The rollout's spelling.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::ToolError => "tool_error",
            Self::TimedOut => "timed_out",
            Self::Interrupted => "interrupted",
            Self::Rejected => "rejected",
            Self::ClassifierDenied => "classifier_denied",
            Self::HookBlocked => "hook_blocked",
            Self::ApprovalRequired => "approval_required",
            Self::ToolCallLimit => "tool_call_limit",
            Self::BackendError => "backend_error",
            Self::CutOff => "cut_off",
        }
    }

    /// The kind a recorded spelling names — `None` for one this build does
    /// not know, which a reader treats as absent rather than as a wrong kind.
    #[must_use]
    pub fn from_wire(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.wire() == name)
    }
}

/// How a tool call ran — the facts its rollout line keeps beside the output
/// (`docs/sessions/rollout-records.md`): codex's command record, sized to every tool.
/// Carried by each event that resolves a call, so a resolution path has to
/// state them, and kept on the recorded [`crate::app::ToolCall::run`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolRun {
    /// The command's exit status, when it exited during the call — `None`
    /// for a call that is no command, one still running when the call
    /// returned, one killed by a signal or stopped at its time limit.
    pub exit_code: Option<i32>,
    /// How long the call ran, in whole milliseconds, from the moment it
    /// started running (after any permission prompt) to its result — `None`
    /// for a call that never ran.
    pub duration_ms: Option<u64>,
    /// Why it failed — `None` for a call that succeeded.
    pub error_kind: Option<ToolErrorKind>,
    /// Whether the **user** made the call, by the `/name` of a skill of their
    /// own (`docs/input/slash-skills.md`): what it loaded is then something
    /// they asked for, which auto mode's reviewer goes by
    /// (`docs/tools/permissions.md`). The app says so of a call it made; no
    /// id, name or text of one does.
    pub started_by_user: bool,
}

impl ToolRun {
    /// A call refused before it ran: only the reason, no exit code and no
    /// duration.
    #[must_use]
    pub const fn refused(kind: ToolErrorKind) -> Self {
        Self {
            exit_code: None,
            duration_ms: None,
            error_kind: Some(kind),
            started_by_user: false,
        }
    }

    /// `elapsed` as the record's whole milliseconds, saturating.
    #[must_use]
    pub fn millis(elapsed: std::time::Duration) -> u64 {
        u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
    }
}

/// What a backend sends to the event loop. Only the *reply* travels this channel
/// — keyboard input arrives separately via the terminal event stream (see
/// `main.rs`). It is a tokio unbounded channel so the async loop can `select!` on
/// it; the backend thread sends without ever touching the runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// A piece of the reply (typically one word).
    Chunk(String),
    /// Every call of the tool round the model just made, in its order — the
    /// wire identity ([`RoundCall`]) the round's records are stamped with:
    /// the visible calls pair with the [`ToolBatch`](Self::ToolBatch) that
    /// follows, in order; the task calls with their
    /// [`TaskCall`](Self::TaskCall) events, in order; the agent launches by
    /// the id their [`AgentSpec`] carries. Sent before anything else the
    /// round emits. A backend that never sends it (the offline dummy) leaves
    /// the records unstamped, which replays exactly as it always did
    /// (`docs/llm/prompt-caching.md`).
    RoundCalls(Vec<RoundCall>),
    /// The model requested a **parallel batch** of tool calls this round,
    /// announced up front — *before* the first [`StreamEvent::ToolStart`] — so the
    /// UI can show every requested call at once, the ones not yet executing as
    /// dim `⎿ Waiting…` cells. Each [`ToolCallSummary`] is the `name`/`args` the
    /// `● name(args)` header shows (the same summary the matching `ToolStart`
    /// carries). Sequential execution then transitions the calls one at a time via
    /// [`StreamEvent::ToolStart`]/[`StreamEvent::ToolEnd`]. A backend that never
    /// batches (the `!` shell, the dummy's lone calls) simply omits this — a lone
    /// `ToolStart` still works. See `docs/tools/parallel-tools.md`.
    ToolBatch(Vec<ToolCallSummary>),
    /// A tool call has started executing. The loop shows it live (blue) until the
    /// matching [`StreamEvent::ToolEnd`] arrives. `args` is a short summary for
    /// the `name(args)` header. When a [`StreamEvent::ToolBatch`] announced this
    /// call, this flips its `⎿ Waiting…` cell to `⎿ Running…`.
    ///
    /// `detail` is the call's **human-readable description** when the model
    /// supplied one (a `bash` call's `description` argument) — `None`
    /// otherwise. The main tool cells ignore it (their headers show the
    /// command, Claude-Code style); the agent roster's tree rows prefer it
    /// for their sticky `{Name}: {detail}` activity line
    /// (`docs/agents/agent-tool.md`).
    ToolStart {
        name: String,
        args: String,
        detail: Option<String>,
        /// The model's **verbatim** JSON arguments — what the derived `args`
        /// summary was made *from*, kept whole so the recorded call
        /// ([`crate::app::ToolCall::arguments`]) can replay it on the next
        /// turn's assistant `tool_calls` entry instead of the lossy
        /// reconstruction the summary allowed. `None` when the emitter has
        /// none (the `!` shell, a hand-scripted event), which falls the
        /// replay back to that reconstruction. See `docs/context/context.md`.
        arguments: Option<String>,
    },
    /// The in-flight tool call finished with this `output` and outcome (`ok` →
    /// green, else red). Always follows a [`StreamEvent::ToolStart`].
    ///
    /// `truncated` is `true` when the output exceeded the in-memory cap and was
    /// cut — `output` then holds only the retained head, and the cell appends a
    /// `…` marker (see `docs/input/shell-command.md`). The `!` shell runner sets it; a
    /// normal backend tool always sends `false`.
    ToolEnd {
        output: String,
        ok: bool,
        truncated: bool,
        /// How the call ran — its exit code, how long it ran, why it failed
        /// (`docs/sessions/rollout-records.md`). On every resolving event, so a new
        /// way to resolve a call has to say; [`ToolRun::default`] where
        /// nothing measured it (the offline demo).
        run: ToolRun,
    },
    /// The in-flight `AskUserQuestion` call resolved with the user's
    /// **submitted answers** (`docs/tools/ask.md`) — sent **in place of**
    /// [`StreamEvent::ToolEnd`], the green twin of
    /// [`StreamEvent::ToolRejected`]: `display` is the committed cell's text
    /// (`User answered Alter Zero's questions:` over the `· Q → A` rows) while
    /// `result` is the model-facing answers JSON the tool call returns. The
    /// loop keeps both on the recorded call
    /// ([`crate::app::App::answer_tool`]) so the derived context replays what
    /// the model actually read.
    ///
    /// `truncated` mirrors [`StreamEvent::ToolEnd`]'s: this event also carries
    /// an **executed** call's resolution when a `PostToolUse` hook amended it
    /// (`docs/extensions/hooks.md`), and such a call's output can have hit the byte cap,
    /// so the expanded cell still needs its `…` marker. It is `false` for the
    /// ask tool, which never truncates.
    ToolAnswered {
        display: String,
        result: String,
        truncated: bool,
        /// How the call ran ([`StreamEvent::ToolEnd`]'s `run`).
        run: ToolRun,
    },
    /// The in-flight tool call was **refused at the permission prompt** (option
    /// 3, a Tab-amended rejection, or Ctrl+E's explain-instead) — sent **in
    /// place of** [`StreamEvent::ToolEnd`], since the tool never ran. The
    /// `AskUserQuestion` tool resolves through here too when the user
    /// declines (or picks `Chat about this`) — nothing was answered, and the
    /// model reads the stop-and-wait `result` (`docs/tools/ask.md`).
    ///
    /// The two texts are deliberately different (`docs/tools/permissions.md`):
    /// `display` is the short red cell output the user reads
    /// (`User rejected write to hello.py`, plus the amended instructions when
    /// Tab supplied them), while `result` is the longer stop-and-wait text the
    /// *model* receives as the tool result. The loop keeps both on the
    /// recorded call ([`crate::app::App::reject_tool`]) so
    /// [`crate::context::context_messages`] replays what was really sent — a
    /// later turn would otherwise see only the one-liner and lose the user's
    /// instructions entirely.
    ///
    /// `truncated` mirrors [`StreamEvent::ToolEnd`]'s, for the same reason as
    /// [`StreamEvent::ToolAnswered`]'s: a **failed** call a `PostToolUse` hook
    /// amended resolves through here (`docs/extensions/hooks.md`), and its output can
    /// have hit the byte cap. `false` for every refusal, where nothing ran.
    ToolRejected {
        display: String,
        result: String,
        truncated: bool,
        /// How the call ran ([`StreamEvent::ToolEnd`]'s `run`) — for a
        /// refusal, only why: [`ToolRun::refused`].
        run: ToolRun,
    },
    /// A provenance note for the **in-flight** tool call — the auto mode
    /// classifier's `Allowed by auto mode classifier`
    /// (`docs/tools/permissions.md`), or the scratchpad's `Allowed in the session
    /// scratchpad` (`docs/tools/scratchpad.md`). Sent right after the call's
    /// [`StreamEvent::ToolStart`]; the loop stores it on the running call
    /// ([`crate::app::App::set_tool_note`]) so the resolved cell appends it
    /// as a dim `⎿` row — the transcript's record that no human approved
    /// the call. A backend that never allows a call on the user's behalf
    /// never sends it.
    ToolNote(String),
    /// The in-flight tool call resolved by **moving to the background**
    /// (a `run_in_background` bash call, or Ctrl+B on a running command) —
    /// sent **in place of** [`StreamEvent::ToolEnd`]. `id` is the registry
    /// task id (internal only); `output` is the model-facing launch text
    /// (the interim-output path + completion promise, then any context a
    /// `PreToolUse` hook added) that becomes the tool result — the cell instead
    /// renders the fixed `⎿ Running in the background (↓ to manage)` row
    /// ([`crate::app::ToolStatus::Backgrounded`]). The process itself reports
    /// through the separate background channel. See `docs/tools/background.md`.
    ToolBackgrounded {
        id: String,
        output: String,
        /// How the call ran until it was handed to the background
        /// ([`StreamEvent::ToolEnd`]'s `run`).
        run: ToolRun,
    },
    /// A chunk of the **currently-running** tool's output, streamed live as it
    /// is produced (one or more complete lines, stdout+stderr merged in arrival
    /// order), between the call's [`StreamEvent::ToolStart`] and its
    /// [`StreamEvent::ToolEnd`]. The loop appends it to the front running call
    /// ([`crate::app::App::push_tool_output`]) so the live cell **tails** it —
    /// Claude-Code's running-command look (see `docs/tools/tool-streaming.md`). The
    /// authoritative full output still arrives in `ToolEnd`, which overwrites
    /// the tailed partial, so a dropped chunk never corrupts the final cell.
    /// The append-only form — the offline dummy's scripted commands stream
    /// with it, the real executor with [`ToolScreen`](Self::ToolScreen); a
    /// backend that never streams simply omits both.
    ToolOutput(String),
    /// A running command's live output as it builds up — a plain `bash`
    /// call's folded lines, a terminal session's rows
    /// (`docs/tools/interactive-shell.md`): `settled` is text that just became
    /// final — appended to the running call's output — and `live` is what is
    /// still on screen and may yet change, which **replaces** the `live` this
    /// call last received. A progress bar is therefore one row that changes
    /// in place, never a hundred rows; the authoritative output still
    /// arrives in the resolving event. Live-only, like
    /// [`ToolOutput`](Self::ToolOutput).
    ToolScreen { settled: String, live: String },
    /// The running call's header, refined by the executor once it knows more
    /// than the arguments say — a `bash_session` call's session command
    /// beside its typed keys (`docs/tools/interactive-shell.md`). Replaces the
    /// call's `args` summary.
    ToolTitle(String),
    /// One **task tool** call resolved (`taskcreate`/`taskget`/`tasklist`/
    /// `taskupdate` — `docs/tools/task-tools.md`), carried whole in a single event
    /// **instead of** the `ToolBatch`/`ToolStart`/`ToolEnd` trio: a task call
    /// is instant, needs no permission, and streams no output, and — Claude
    /// Code's rule — it renders **no tool cell** anywhere inline. `name`/`args`
    /// are the display header (`TaskCreate` + its one-line summary) the Ctrl+O
    /// transcript shows, `arguments` the **raw JSON the model sent** (kept
    /// beside the summary so the derived context can replay the call as it
    /// was made — the summary is lossy by design, being a header), `output`
    /// the model-facing result text (`Task #1
    /// created successfully: …`), `ok` the outcome, and `tasks` the
    /// **post-call snapshot** the live checklist under the status line renders
    /// ([`crate::app::App::record_task_call`]). Emitted by
    /// `llm::agent::run_agent` in the model's call order; the dummy scripts it
    /// for the offline demo.
    TaskCall {
        name: String,
        args: String,
        arguments: String,
        output: String,
        ok: bool,
        tasks: TaskStore,
    },
    /// A lifecycle hook injected **conversation text** mid-turn
    /// (`docs/extensions/hooks.md`): a `Stop`/`SubagentStop` block's continuation
    /// feedback, or a `UserPromptSubmit`/`SessionStart` hook's additional
    /// context. `text` is verbatim what the model reads as a user-role
    /// message — **empty** when the hooks gave it nothing — and the loop
    /// finalises the assistant run before it (invariant 4's
    /// flush-before-you-interleave) and records the
    /// [`crate::app::HistoryItem::HookNote`], so the transcript shows why the
    /// turn kept going, the derived context replays the text on every later
    /// turn, and a `/resume` restores it. `label` is the short transcript
    /// heading (`Stop hook`, `UserPromptSubmit hook`).
    ///
    /// `report` is the hooks' **cell** — `● Ran 1 Stop hook` and what they
    /// said, committed inline and expanded in Ctrl+O (`docs/extensions/hooks.md` *The
    /// hook-run cell*) — `None` for a note no hook said anything about (the
    /// loop's own continuation prompts), which stays cell-less inline.
    HookNote {
        label: String,
        text: String,
        report: Option<crate::hooks::HookReport>,
    },
    /// A message the user queued **while this turn was already running** has
    /// been folded into its context, at the round boundary the agent loop
    /// reached (right after the previous round's tool results) — codex's
    /// steering, and the whole point of the mid-turn queue
    /// (`docs/input/queue.md`). `text` is verbatim what the model now reads as a
    /// user-role message.
    ///
    /// The loop's half of the handoff: the inset `❯ …` row waiting above the
    /// box becomes a **real user bubble** in the conversation — recorded in
    /// history, committed to scrollback, counted into the turn's `↑` tally —
    /// because the model genuinely has it now. Sent on the main reply channel
    /// for the session's own queue and on the **agent** channel for a
    /// subagent's, where it lands on that agent's own transcript: one event,
    /// both queues (`docs/agents/agent-tool.md`).
    Steered { text: String },
    /// The running turn took a background **notice** off the registry's
    /// board at a round boundary — a shell or agent that finished (or a
    /// session that stopped to ask for input) — and the model reads it in the
    /// request now going out, right after the previous round's tool results
    /// (`docs/tools/background.md`). `seq` is the board note's own number
    /// ([`crate::background::PendingNotice::seq`]).
    ///
    /// [`StreamEvent::Steered`]'s twin for notices, and for the same reason:
    /// the loop records the held notice cell **here**, where the model has it,
    /// instead of at whatever tool boundary came first. A note that landed
    /// while the model was generating a call reaches it only after that
    /// call's result; recorded in front of the call, the transcript and every
    /// later turn's context said the model had read it and ignored it.
    /// Main-session only: a subagent hears a shell it launched through its
    /// own queue, as a [`StreamEvent::Steered`] message.
    NoticeDelivered { seq: u64 },
    /// A `UserPromptSubmit` hook **blocked the prompt** (`docs/extensions/hooks.md`):
    /// the turn is over before the first request. The loop rolls the
    /// just-recorded user message back out of history (the recorder's
    /// shrink-rewrite erases it from the rollout — Claude Code's "erased
    /// from context"), returns the text to the composer, purge-repaints, and
    /// commits the red one-line `Prompt blocked by UserPromptSubmit hook:
    /// {reason}` notice. Sent **instead of** [`StreamEvent::StreamDone`] —
    /// nothing else follows it.
    PromptBlocked { reason: String },
    /// The model launched a **group of subagents** this round (its `agent`
    /// tool calls), announced up front like a [`StreamEvent::ToolBatch`]: the
    /// loop seeds the roster (one [`crate::agents::AgentRun`] per spec) and
    /// shows the live group cell — `● Running {n} agents…` over the per-agent
    /// tree rows — while each agent's own stream reports on the dedicated
    /// agent channel. A `background` group resolves immediately (its
    /// [`StreamEvent::AgentGroupDone`] follows at once); a foreground group
    /// stays live until every agent finishes. See `docs/agents/agent-tool.md`.
    AgentBatch {
        background: bool,
        agents: Vec<AgentSpec>,
    },
    /// The announced agent group resolved: every foreground agent finished
    /// (or the background launch was acknowledged, or Ctrl+B moved the rest
    /// to the background — `background` reports the *resolved* mode). Carries
    /// each call's model-facing tool-result text; the loop drains the agent
    /// channel first (the terminal roster events were enqueued before this
    /// was sent), then records the [`crate::app::AgentGroup`] history item
    /// and commits the group cell. See `docs/agents/agent-tool.md`.
    AgentGroupDone {
        background: bool,
        agents: Vec<AgentCallDone>,
    },
    /// The model began a "thinking" (reasoning) phase. The loop shows
    /// `· Thinking for Ns` in the live status line until the matching
    /// [`StreamEvent::ThinkingEnd`] arrives.
    ThinkingStart,
    /// A piece of reasoning text streamed during the thinking phase (a real
    /// API's reasoning delta). Opaque — never rendered — but counted into the
    /// live token tally, so the count keeps ticking while the model thinks.
    /// Only sent between a [`StreamEvent::ThinkingStart`] and its
    /// [`StreamEvent::ThinkingEnd`].
    ThinkingChunk(String),
    /// The model's thinking phase ended. Always follows a
    /// [`StreamEvent::ThinkingStart`]; drops the `Thinking for Ns` suffix.
    ThinkingEnd,
    /// A piece of a tool call the model is **generating** — the streamed
    /// `name`/`arguments` pieces of a `tool_calls` delta, before the tool runs,
    /// each under the slot of the call it belongs to. Counted into the live
    /// token tally (like [`StreamEvent::ThinkingChunk`]) so the status keeps
    /// ticking while the model generates the call
    /// (`docs/screen/status-indicator.md`), and — for a `write` — previewed: the
    /// loop decodes the pieces as they arrive and the strip shows the file
    /// being written (`docs/tools/write-streaming.md`). Emitted by a real backend
    /// during a tool-calling round, ahead of the round's
    /// [`StreamEvent::RoundCalls`] and the [`StreamEvent::ToolStart`] that
    /// begins executing the call.
    ToolCallDelta(ToolCallFragment),
    /// A failed request is being retried (the connection/send failed before any
    /// content streamed, the server returned a transient status, or the
    /// connection was lost under a reply). Carries the 1-based retry number and
    /// the ceiling, shown live in the status line as `retrying {attempt}/{max}`.
    /// Only a real backend sends this (see `llm::retry`); the loop shows it in
    /// the status and keeps the turn alive.
    ///
    /// It **voids the failed attempt**: whatever that attempt streamed — its
    /// [attempt output](Self::is_attempt_output) since the last event of any
    /// other kind — is withdrawn by every consumer before the next attempt's
    /// first byte arrives, so a request re-sent after content streamed never
    /// duplicates it (`docs/llm/offline.md` *A connection lost mid-reply*). After
    /// a failure that streamed nothing there is nothing to withdraw.
    Retrying { attempt: u32, max: u32 },
    /// No connection could be made to the provider — the machine is offline,
    /// or `host` (the host the request was for, with its port when the URL
    /// names one) is — and the backend is **waiting for it to come back**,
    /// trying again every few seconds for as long as it takes rather than
    /// spending the bounded retry budget. Sent after every connection attempt
    /// that failed, `attempts` counting them since the host last answered.
    /// The loop shows the wait live in the status line — the amber `Waiting
    /// for internet…` verb and the ripple row naming the host — and the next
    /// streamed content clears it; nothing commits. Only a real backend sends
    /// it (`llm::retry`). See `docs/llm/offline.md`.
    Offline { host: String, attempts: u32 },
    /// The provider's real token usage for one completed request round (the
    /// final usage frame of the stream — sent once per round by a real
    /// backend, so an agentic turn reports one per tool round). The loop
    /// snaps the live tally to it ([`crate::app::App::apply_usage`]), turning
    /// the app-side estimate into the provider's own accounting, prompt-cache
    /// detail included. The dummy never sends it. See `docs/llm/prompt-caching.md`.
    Usage(TokenUsage),
    /// The turn passed its **start line** at a round top
    /// (`docs/context/background-compaction.md`): a summary of everything recorded
    /// so far is to be written in the background while the turn goes on. The
    /// loop takes the snapshot where this lands — every item the turn
    /// produced before it is in history, nothing of the round about to start
    /// is — and starts the summary as job `id` of the
    /// [`crate::compaction::CompactionSlot`].
    CompactionStart { id: u64 },
    /// The turn reached its **ceiling** with summary `id` unwritten and waits
    /// for it before sending its request — the status line's fixed
    /// `Compacting…` verb until the swap (`docs/context/background-compaction.md`).
    CompactionWaiting { id: u64 },
    /// The turn is at its ceiling with summary `id` written and **waits for
    /// the swap**: the loop appends the marker, commits its cell and
    /// answers on the [`crate::compaction::CompactionSlot`] with the context
    /// re-derived from history, which the turn continues on
    /// (`docs/context/background-compaction.md` *The lifecycle*).
    CompactionSwap { id: u64 },
    /// A **subagent's** summary `id` was spliced into its own message list
    /// at its ceiling (`docs/context/background-compaction.md` *Subagents*): its
    /// transcript records the marker — everything since its
    /// [`Self::CompactionStart`] kept verbatim — and its session view the
    /// `Context compacted` cell. Only a subagent's stream carries it: the
    /// lead's swap is the boundary's to make.
    CompactionLanded { id: u64, summary: String, secs: u64 },
    /// A usage frame of a **subagent's** background summary: billed, so it
    /// joins the since-launch ledger and the rollout's `usage` lines as a
    /// compaction's — never the agent's gauge or its last request, the
    /// request being the summarizer's.
    CompactionUsage(TokenUsage),
    /// A `write`/`edit`/`bash` call is **waiting on the user's approval**
    /// (`docs/tools/permissions.md`). Sent by the backend thread just before it
    /// blocks on the [`crate::permission::PermissionGate`]; the loop raises
    /// the inline prompt ([`crate::app::App::open_permission`]) and posts the
    /// answer back on the gate under this request's `id`. Nothing is running
    /// while it is up — the call's `ToolStart` follows only if the user says
    /// yes. A backend with no gate attached never sends it.
    Permission(PermissionRequest),
    /// An `AskUserQuestion` call is **waiting on the user's answers**
    /// (`docs/tools/ask.md`). Sent by the backend thread just before it blocks on
    /// the [`crate::ask::AskGate`]; the loop raises the inline question modal
    /// ([`crate::app::App::open_ask`]) and posts the [`crate::ask::AskDecision`]
    /// back on the gate under this request's `id`. Unlike a permission
    /// request the call's `ToolStart` has already fired — the ask *is* the
    /// tool's execution. A backend with no ask gate attached never offers the
    /// tool, so it never sends this.
    AskUser(AskRequest),
    /// A main-agent goal tool awaits the session's current state. The loop
    /// answers synchronously after checking that the turn can still act
    /// on this goal (`docs/slash-commands/goal.md`).
    GoalRequest(crate::llm::GoalRequest),
    /// The backend failed; carries a human-readable message to show the user.
    Error(String),
    /// The reply is complete.
    StreamDone,
}

impl StreamEvent {
    /// Is this a piece of what a streaming request emits — the output a
    /// [`Retrying`](Self::Retrying) voids? The reply text, a thinking phase and
    /// a call the model is still generating, and nothing else: every other
    /// event marks where a request stopped (its usage, its calls, its end, a
    /// retry) or a round boundary between two (a tool resolving, a message
    /// delivered). Where an attempt began is the first of these since the last
    /// of the others (`App::track_attempt`, `AgentRun::apply`), which is what a
    /// retry withdraws back to (`docs/llm/offline.md` *A connection lost
    /// mid-reply*).
    ///
    /// Exhaustive on purpose: a new event has to say which side it is on.
    #[must_use]
    pub const fn is_attempt_output(&self) -> bool {
        match self {
            Self::Chunk(_)
            | Self::ThinkingStart
            | Self::ThinkingChunk(_)
            | Self::ThinkingEnd
            | Self::ToolCallDelta(_) => true,
            Self::RoundCalls(_)
            | Self::ToolBatch(_)
            | Self::ToolStart { .. }
            | Self::ToolEnd { .. }
            | Self::ToolAnswered { .. }
            | Self::ToolRejected { .. }
            | Self::ToolNote(_)
            | Self::ToolBackgrounded { .. }
            | Self::ToolOutput(_)
            | Self::ToolScreen { .. }
            | Self::ToolTitle(_)
            | Self::TaskCall { .. }
            | Self::HookNote { .. }
            | Self::Steered { .. }
            | Self::NoticeDelivered { .. }
            | Self::PromptBlocked { .. }
            | Self::AgentBatch { .. }
            | Self::AgentGroupDone { .. }
            | Self::Retrying { .. }
            | Self::Offline { .. }
            | Self::Usage(_)
            | Self::CompactionStart { .. }
            | Self::CompactionWaiting { .. }
            | Self::CompactionSwap { .. }
            | Self::CompactionLanded { .. }
            | Self::CompactionUsage(_)
            | Self::Permission(_)
            | Self::AskUser(_)
            | Self::GoalRequest(_)
            | Self::Error(_)
            | Self::StreamDone => false,
        }
    }
}
