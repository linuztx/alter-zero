//! The conversation's shared vocabulary: roles, messages, and the history items
//! they are recorded into.
//!
//! Shared data and role predicates — the state machine that drives
//! them lives in [`App`](super::App) and its sibling modules (`docs/architecture/design.md`).
//! A type that belongs to one feature lives with it instead: `ToolCall` in
//! [`tools`](super::tools), `Compaction` in [`compact`](super::compact),
//! `TurnStatus` in [`status`](super::status).

use super::*;

/// Who authored a message — selects its bullet and colour when rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    /// A user prompt submitted with /goal. The objective is the prompt,
    /// and its heading belongs only to the TUI (docs/slash-commands/goal.md).
    UserGoal,
    Assistant,
    /// A backend error notice (e.g. a real model failed mid-reply). Rendered like
    /// a message so it flows into scrollback and repaints on resize uniformly.
    Error,
    /// A one-off system notice (e.g. the hint an empty `!` shell posts).
    /// Rendered like a message — a distinct bullet colour — so it flows into
    /// scrollback and repaints uniformly.
    System,
    /// A display-only notice such as a `/goal` summary. Repaints with the
    /// conversation but never enters the model context.
    Local,
    /// A `!` shell command the user ran — the header line of its cell, rendered
    /// like a user message but with a `! ` bullet (`! pwd` on the dark
    /// user-style background). Its tool's `⎿` output sits **flush** below it
    /// (no blank spacer), forming the codex-style exec cell. Recorded by
    /// [`App::begin_shell`] when the command starts, so a mid-run resize
    /// repaints it. See `docs/input/shell-command.md`.
    Shell,
}

impl Role {
    /// A user prompt, including one submitted as the conversation goal.
    #[must_use]
    pub const fn is_user(self) -> bool {
        matches!(self, Self::User | Self::UserGoal)
    }
}

/// One finished message in the conversation.
///
/// Finished messages are echoed into the terminal's scrollback as they happen,
/// but a copy is kept here too so the conversation can be *repainted* after a
/// terminal resize (a width shrink makes ratatui clear the screen — see
/// `main.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub text: String,
    /// Wall-clock stamp of when this message was recorded. Displayed **only**
    /// for user messages — right-aligned below the message in the Ctrl+O
    /// transcript, never inline; other roles record it but don't show it. Empty
    /// when no clock is injected (the unit-test default); set from `App`'s
    /// clock at the I/O boundary. See `docs/rendering/timestamps.md`.
    pub timestamp: String,
    /// The temp-file paths of the Ctrl+V images attached to this message
    /// (user messages only — empty for every other role). The `[Image #N]`
    /// placeholders stay in `text`; the paths ride here so the conversation
    /// context can re-send the attachments to a vision backend on later turns
    /// and a `/resume` restores them. See `docs/input/image-paste.md`.
    pub images: Vec<PathBuf>,
    /// Whether the user sent this while a turn was still running, so before
    /// they could read how it ended (`docs/input/queue.md`): it follows the
    /// agent's reply and does not answer it, which is what the auto mode
    /// classifier has to know (`docs/tools/permissions.md`). `false` for every
    /// other role.
    pub queued: bool,
    /// What a message sent into a running turn answers: the last one the agent
    /// had sent them in it (`docs/llm/persistent-mode.md` *Telling the user*)
    /// and had no answer to, then what it had said since, a line each. Taken as
    /// the user sent it, from what was on their screen: the turn reads it
    /// later, behind things they had yet to see. Empty for one that answers
    /// nothing so sent, and for every other message.
    pub answering: Vec<String>,
}

/// One ordered entry of finished conversation history: a [`Message`], a
/// [`ToolCall`], or a turn [`TurnSummary`]. They share a single ordered list so
/// the inline conversation repaints (after a resize, or when returning from the
/// tool-output view) in the exact order things streamed — assistant text, tool
/// calls, and the per-turn "Done" summary interleaved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryItem {
    Message(Message),
    Tool(ToolCall),
    /// A resolved task tool call (`docs/tools/task-tools.md`) — **cell-less
    /// inline** (the live checklist is its display; `conversation_lines`
    /// skips it entirely) but recorded for the Ctrl+O transcript, the
    /// context replay, the rollout, and the snapshot the rewinds restore
    /// the list from.
    TaskCall(TaskCallRecord),
    Summary(TurnSummary),
    /// A background shell's completion notice (`docs/tools/background.md`).
    Background(BackgroundNotice),
    /// A resolved subagent group — the `agent` tool's tree cell
    /// (`docs/agents/agent-tool.md`).
    AgentGroup(AgentGroup),
    /// A background agent's completion notice (`docs/agents/agent-tool.md`).
    AgentNotice(AgentNotice),
    /// A settled thinking phase — the collapsed `Thought for {n} · {t}
    /// tokens` cell whose chain-of-thought expands in the Ctrl+O transcript
    /// (`docs/rendering/thinking-stream.md`).
    Reasoning(Reasoning),
    /// A `/compact` marker (`docs/context/compact.md`): from here back, the model's
    /// context is the compacted shape — [`crate::context::context_messages`]
    /// derives the budgeted recent user texts + the summary bridge in place of
    /// the earlier items. Appended (never a rewrite), so the transcript, the
    /// recorder, and the checkpoint keys are untouched.
    Compaction(Compaction),
    /// What the **lifecycle hooks** put into the conversation mid-turn, and
    /// what they said (`docs/extensions/hooks.md`) — a `Stop` block's continuation
    /// feedback, a `UserPromptSubmit`/`SessionStart` hook's additional
    /// context, the `● Ran 1 Stop hook` cell. With a
    /// [`report`](HookNote::report) it is that cell, collapsed inline and
    /// expanded in Ctrl+O; without one it is **cell-less inline** (the loop's
    /// own continuation prompts, a note recorded before reports) and only
    /// the Ctrl+O transcript shows it, under its `label`.
    /// [`crate::context::context_messages`] replays a non-empty `text`
    /// verbatim as the user-role message the model actually read.
    HookNote(HookNote),
    /// Where the work stood when the user came back to it
    /// (`docs/slash-commands/recap.md`) — written by a model, for the user
    /// alone: it repaints and resumes with the conversation, and no request
    /// ever carries it.
    Recap(crate::recap::Recap),
}

/// One hook-injected conversation entry — see
/// [`HistoryItem::HookNote`] and `docs/extensions/hooks.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookNote {
    /// The short transcript heading (`Stop hook`, `UserPromptSubmit hook`).
    pub label: String,
    /// Verbatim what the model reads as a user-role message — formatted by
    /// the producer (`Stop hook feedback:\n…`, the system-reminder-wrapped
    /// additional context), so the replay is exactly the wire text. Empty
    /// when the hooks gave the model nothing — a cell for a hook that broke,
    /// or a message meant for the user alone.
    pub text: String,
    /// What the hooks said, as their cell shows it (`docs/extensions/hooks.md` *The
    /// hook-run cell*); `None` keeps the note cell-less inline.
    pub report: Option<crate::hooks::HookReport>,
    /// Wall-clock stamp (recorded like every item's; never displayed).
    pub timestamp: String,
}

impl HookNote {
    /// Whether the note shows inline — it carries the hooks' cell, or is a
    /// loaded prompt's. A note without one is transcript-only, and lets an
    /// open collapsed group run on through it (`docs/tools/tool-groups.md`).
    #[must_use]
    pub fn has_cell(&self) -> bool {
        self.report.is_some() || self.is_prompt()
    }

    /// Whether it is a loaded MCP prompt's text, which its label says
    /// (`docs/extensions/mcp-prompts.md`).
    #[must_use]
    pub fn is_prompt(&self) -> bool {
        crate::mcp::is_prompt_label(&self.label)
    }
}

/// The number of tokens `text` is estimated to cost
/// ([`crate::tokens::estimate`]) — the single seam every app-side count
/// funnels through: the status-line tally (input, reply, reasoning, tool
/// output) and every context estimate. Provider-agnostic and vocabulary-free;
/// a provider's usage report snaps the tally to its own count, and its
/// reports calibrate the context estimates (`docs/context/token-estimate.md`).
#[must_use]
pub(crate) fn count_tokens(text: &str) -> usize {
    crate::tokens::estimate(text)
}

/// A flat token estimate charged per Ctrl+V-attached image
/// ([`App::count_input_images`]). The protocol carries no real usage and an
/// image has no text to size, so this is a demo stand-in for a vision model's
/// per-image cost. See `docs/input/image-paste.md`.
pub(crate) const IMAGE_INPUT_TOKENS: usize = 256;

/// Which screen is showing. The conversation is the inline TUI; the tool-output
/// view is a separate full-screen overlay listing every tool call's full output
/// (Ctrl+O toggles between them). The conversation keeps streaming underneath
/// either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    /// The inline conversation (default).
    #[default]
    Conversation,
    /// The full-screen tool-output viewer.
    ToolOutput,
    /// The full-screen `/resume` session picker — the other alternate-screen
    /// overlay (codex's `resume_picker`). See `docs/sessions/resume.md`.
    ResumePicker,
    /// The full-screen Ctrl+D context-debug view: the raw LLM context window
    /// (system prompt + every derived context message, placeholders and
    /// bracketed tool formats unrendered). See `docs/context/context.md`.
    ContextDebug,
    /// The full-screen, read-only Git change review.
    DiffReview,
}

impl View {
    /// Whether this view is painted on the terminal's **alternate screen**
    /// rather than inline — the Ctrl+O transcript, the Ctrl+D context view and
    /// the `/resume` picker.
    ///
    /// The one predicate that answers "is the inline live region on screen at
    /// all?", which is what decides whether the draw tick keeps re-arming the
    /// status animation's clock chain: under an overlay nothing it animates is
    /// visible, and repainting there for no reason is what dropped the
    /// terminal's text selection mid-turn (`docs/architecture/overlay-repaint.md`).
    #[must_use]
    pub const fn is_overlay(self) -> bool {
        matches!(
            self,
            Self::ToolOutput | Self::ResumePicker | Self::ContextDebug | Self::DiffReview
        )
    }
}

/// Which page the Ctrl+D view is showing — Tab flips between them
/// (`docs/context/context.md`, `docs/tools/permissions.md`). Two windows onto "what is
/// this turn actually sending", one key apart: the model's own context, and
/// the bounded task context auto mode's classifier reads before every
/// command and MCP call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DebugPage {
    /// The raw LLM context window (the view's original, and its default).
    #[default]
    Context,
    /// The classifier's task context, boundary-fed through
    /// [`App::set_classifier_context`].
    ///
    /// [`App::set_classifier_context`]: crate::app::App::set_classifier_context
    Classifier,
}

impl DebugPage {
    /// The other page — what Tab shows.
    #[must_use]
    pub const fn flipped(self) -> Self {
        match self {
            Self::Context => Self::Classifier,
            Self::Classifier => Self::Context,
        }
    }
}

/// Which way a ←/→ press in a pager — the Ctrl+O transcript or a Ctrl+D
/// page — steps between the page's entries (`docs/context/context.md`,
/// `docs/rendering/transcript-navigation.md`). The key records only the direction:
/// where the neighbouring entry starts is a fact about the rendered page —
/// its width, its wrapping — so the draw resolves it ([`PagerMove`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryJump {
    /// ← — back to the start of the entry at the window's top, or to the
    /// one before it when the window already starts there.
    Previous,
    /// → — on to the start of the next entry.
    Next,
}

/// One key's move of a pager's window — the Ctrl+O transcript's or the
/// showing Ctrl+D page's. A [`Step`](Self::Step) waits for the draw, which
/// has the page as built; a scroll pressed while moves wait queues behind
/// them, so the draw replays the keys a frame received in the order they
/// came, each press a move of its own ([`App::resolve_tool_moves`],
/// [`App::resolve_debug_moves`]; `docs/rendering/transcript-navigation.md`). A link
/// that batches keys into one read, or a machine too busy to draw between
/// them, used to collapse the waiting steps into the newest one and let a
/// scroll overtake it.
///
/// [`App::resolve_tool_moves`]: crate::app::App::resolve_tool_moves
/// [`App::resolve_debug_moves`]: crate::app::App::resolve_debug_moves
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagerMove {
    /// ←/→ — to the neighbouring entry's first row.
    Step(EntryJump),
    /// ↑/PageUp — back this many rows, unpinning the tail.
    Back(usize),
    /// ↓/PageDown — on this many rows; reaching the bottom pins the tail.
    On(usize),
    /// Home — the top, unpinning the tail.
    Top,
    /// End — past any end, where the settle pins the tail again.
    Bottom,
}

/// The session context shown in the footer under the input box: the backend's
/// model name and the (display-ready, home-relativized) working directory.
/// Plain strings — `main.rs` formats them at the I/O boundary
/// ([`App::set_session_info`]) so the pure core never reads the environment.
/// See `docs/screen/footer.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    /// The model id the active [`crate::stream::ReplySource`] answers as.
    pub model: String,
    /// The id of the provider serving it (`chatgpt_codex`), as `config.json`
    /// and `ALTER_ZERO_PROVIDER` spell it ([`App::set_model_provider`]).
    /// `None` for the offline demo, which has none.
    pub provider: Option<String>,
    /// The working directory, already formatted for display (`~`-relative).
    pub cwd: String,
}

/// How a [`Toast`] is styled — a neutral confirmation or a failure. Drives the
/// row's colour in `ui::footer` (dim vs. a softened red). See `docs/screen/toast.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    /// A neutral confirmation or soft rejection (dim) — `Copied last message to
    /// clipboard`, `Switched model to …`, `/resume is disabled …`, `No agent
    /// response to copy`.
    Info,
    /// A failure (the theme's red softened toward the dim) — `Copy failed: …`,
    /// `Can't switch to …`, a config file that would not parse.
    Error,
}

/// A transient status line shown just above the input box that clears itself
/// after a few seconds — the ephemeral counterpart to a committed `Role::System`
/// / `Role::Error` message. Raised for confirmations and soft rejections the
/// user should see but never wants to keep (`/copy`, a model switch, a mid-turn
/// `/resume`), so nothing lands in [`App::history`]. The expiry is driven at the
/// I/O boundary via the timestamp pattern (`main.rs`'s `toast_deadline`); the
/// pure core only holds *what* it says. See `docs/screen/toast.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// The message shown (truncated to the width by the renderer).
    pub text: String,
    /// Whether it reads as a neutral info line or a red failure.
    pub kind: ToastKind,
}
