//! The agentic tool-calling loop — a **pure, generic driver** (like
//! [`crate::llm::retry`]'s `run_stream`) so the whole loop is unit-tested with
//! fakes and no network. See `docs/tools/tools.md`.
//!
//! [`run_agent`] drives a turn that may call tools: it asks the `round` closure
//! to stream one model response, and if the model requested tool calls it emits
//! the [`StreamEvent::ToolStart`]/[`StreamEvent::ToolEnd`] pair the TUI already
//! knows how to render, runs each call through the `execute` closure, appends
//! the results to the running message list, and loops — until the model answers
//! with plain text (`StreamDone`), fails (`Error`), is cancelled (silent), or
//! the tool-call cap trips. A round that answers *nothing* — an empty reply, or
//! one the provider cut off at its output cap — is asked to continue instead of
//! ending the turn (`docs/llm/unfinished-replies.md`). A round's `agent` calls
//! go to the `run_agents` launcher with the conversation they were made in,
//! which a fork starts from (`docs/agents/fork-agent.md`). A `toolcall` is
//! unwrapped into the call it wraps before anything else sees the round
//! (`docs/tools/tool-search.md`). A message that opens with a skill's `/name`
//! brings a round the app writes and the model is never asked for
//! (`docs/input/slash-skills.md`).

use tokio::sync::mpsc::UnboundedSender;

use super::exec::ToolProgress;
use super::hooks::{HookSink, allowed_note, block_texts as hook_block_texts};
use super::tool_search::{TOOL_CALL_TOOL_NAME, unwrap_tool_call, wrap_tool_call};
use super::tools::{
    ToolCallRequest, ToolOutcome, attachment_note, display_name, summarize_call,
    summarize_call_naming,
};
use super::{ChatMessage, ContentPart, LlmError};
use crate::hooks::HookEvent;
use crate::permission::Approval;
use crate::stream::{CancelToken, RoundCall, StreamEvent, ToolCallSummary};

/// The most tool **calls** one turn will run before giving up — a backstop
/// against a model that loops forever. Generous enough for real multi-step
/// tasks. Counted per call, not per round: a round can request a whole
/// parallel batch (`docs/tools/parallel-tools.md`), and counting rounds let one
/// round overspend the ceiling several times over.
///
/// This is the **library's** default ([`LlmBackend::with_max_tool_calls`]
/// overrides it, and `0` means no limit at all). The app ships uncapped: the
/// `/settings` **Max tool calls** row defaults to `0`, because cutting a long
/// agentic task off part-way leaves its work half-done, and Esc is already the
/// stop button. See `docs/config/settings.md`.
///
/// [`LlmBackend::with_max_tool_calls`]: super::LlmBackend::with_max_tool_calls
pub const MAX_TOOL_ITERATIONS: usize = 20;

/// The run-wide budget of **model replies** `--max-turns` sets
/// (`docs/cli/headless.md`): every request the lead agent sends takes one, over
/// the prompt's turn and every follow-up turn the run starts alike — the
/// clones share it. Subagents' requests and a compaction's are not counted:
/// their backends never carry it. Checked in the backend's round closure,
/// before a request goes out, so a reply past the limit is never sent.
#[derive(Debug, Clone, Default)]
pub struct RoundBudget {
    inner: std::sync::Arc<RoundBudgetInner>,
}

#[derive(Debug, Default)]
struct RoundBudgetInner {
    limit: Option<usize>,
    used: std::sync::atomic::AtomicUsize,
    refused: std::sync::atomic::AtomicBool,
}

impl RoundBudget {
    /// A budget of `limit` replies — `None`, uncounted only in the limit's
    /// sense: [`used`](Self::used) still counts, for the run's report.
    #[must_use]
    pub fn new(limit: Option<std::num::NonZeroUsize>) -> Self {
        Self {
            inner: std::sync::Arc::new(RoundBudgetInner {
                limit: limit.map(std::num::NonZeroUsize::get),
                ..RoundBudgetInner::default()
            }),
        }
    }

    /// Take one reply from the budget — `false`, taking nothing, once it is
    /// spent.
    #[must_use]
    pub fn take(&self) -> bool {
        use std::sync::atomic::Ordering;
        let limit = self.inner.limit.unwrap_or(usize::MAX);
        let taken = self
            .inner
            .used
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |used| {
                (used < limit).then_some(used + 1)
            })
            .is_ok();
        if !taken {
            self.inner.refused.store(true, Ordering::SeqCst);
        }
        taken
    }

    /// The replies taken so far.
    #[must_use]
    pub fn used(&self) -> usize {
        self.inner.used.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Whether the budget refused a reply — the run stopped on its limit.
    #[must_use]
    pub fn spent(&self) -> bool {
        self.inner.refused.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The error a refused reply ends its turn on.
    #[must_use]
    pub fn limit_message(&self) -> String {
        let limit = self.inner.limit.unwrap_or_default();
        format!(
            "Stopped after {limit} model repl{} — the run's --max-turns limit",
            if limit == 1 { "y" } else { "ies" }
        )
    }
}

/// What a call refused by the **Max tool calls** ceiling resolves with — the
/// cell's line and the tool result alike. One sentence, stating the fact.
///
/// The advice — raise it in `/settings`, or lift it there — is deliberately
/// *not* here, even though the model reads this. It is already in the turn's
/// closing error, and that error reaches the model too: a [`crate::app::Role::Error`]
/// notice derives into an `[error] …` user entry in the context
/// (`crate::context`). Repeating it per refused call would say the same thing
/// twice — and a clamped batch refuses several at once, so it would cost
/// several paragraphs of screen and of context window for one fact. See
/// `docs/config/settings.md`.
pub const TOOL_LIMIT_OUTPUT: &str = "Not run: this turn had already spent its tool-call limit.";

/// The error that ends a turn which spent its tool-call budget.
///
/// The user meets this as a bare red notice — no cell above it explaining the
/// context, no hint row below — so it carries the whole story itself: **what**
/// stopped the turn, **why** (a ceiling they set, not a model or provider
/// failure), and **how** to change it. Naming the row's own label and the
/// command means they can act on it without going looking. See
/// `docs/config/settings.md`.
fn limit_error(max_tool_calls: usize) -> String {
    format!(
        "Stopped after {max_tool_calls} tool calls — this turn hit the \
         \"Max tool calls\" limit before the model finished. \
         Run /settings to raise it, or set it to \"no limit\"."
    )
}

/// How many rounds **in a row** may end unfinished — an empty reply, or one
/// the provider cut off at its output cap — before the turn gives up. Each is
/// answered with a continuation prompt in a new user message
/// ([`EMPTY_REPLY_NOTE`], [`CUT_OFF_NOTE`]) and the same turn runs another
/// round; a round that makes progress earns the budget back. Two, so three
/// attempts in all — the bound Anthropic's own continuation example uses.
/// See `docs/llm/unfinished-replies.md`.
pub const MAX_CONTINUATIONS: usize = 2;

/// The transcript heading over the continuation an empty reply gets — what
/// the Ctrl+O view shows as the reason the turn kept going.
pub const EMPTY_REPLY_LABEL: &str = "Empty reply";

/// What the model reads after a round that ended with no reply and no tool
/// call. It leaves the model a way to finish properly — a model that stopped
/// because it was done has to say so, not invent more work. Tagged
/// `[system]`, as the derived context tags every notice the app speaks
/// (`crate::context`): it rides a user message, and untagged it would read
/// as the user's own words.
pub const EMPTY_REPLY_NOTE: &str = "[system] Your last response was empty: it had no reply and \
     no tool call. Continue with the task — no apology, no recap. If the task is already done, \
     reply with a short summary of what you did.";

/// The transcript heading over the continuation a cut-off reply gets.
pub const CUT_OFF_LABEL: &str = "Reply cut off";

/// What the model reads after a round the provider stopped at its output cap
/// — after what it had said, when it had said anything. A thought that spent
/// the whole budget is the usual cause, hence the advice. Tagged like
/// [`EMPTY_REPLY_NOTE`].
pub const CUT_OFF_NOTE: &str = "[system] Your last response was cut off at the output token \
     limit. Continue directly from where it stopped — no apology, no recap. Keep your \
     reasoning short, and break the remaining work into smaller steps.";

/// The transcript heading over the continuation a round gets when the
/// output cap stopped it while the model was writing a call its wire then
/// dropped — [`CUT_OFF_LABEL`]'s sibling (`docs/llm/unfinished-replies.md`).
const CUT_CALL_LABEL: &str = "Tool call cut off";

/// The red line the cell of a call the output cap cut off shows: its
/// arguments never arrived whole, so it never ran
/// (`docs/llm/unfinished-replies.md`).
const CUT_CALL_DISPLAY: &str = "Cut off at the output token limit · never ran";

/// The advice both cut-call texts close on: a call too long for the output
/// cap goes in parts — writing a whole file in one call is the usual cause.
const CUT_CALL_ADVICE: &str = "Make it again with less in it: write a long file in parts — \
     `write` its first part, then add the rest with `edit` calls.";

/// What the model reads for its call to `tool` that the output cap cut off
/// before the arguments were whole — the call's result, in place of running
/// it. Running it failed on `EOF while parsing a string`, which said neither
/// that the reply was cut off nor that nothing was written
/// (`docs/llm/unfinished-replies.md`).
fn cut_call_result(tool: &str) -> String {
    format!(
        "This `{tool}` call was cut off at the output token limit before its arguments were \
         complete, so it never ran and nothing was changed. {CUT_CALL_ADVICE}"
    )
}

/// What the model reads after a round the output cap stopped while it was
/// writing a call to `tool` (empty when no frame named it) that the wire
/// dropped — in place of [`CUT_OFF_NOTE`], whose "continue directly from
/// where it stopped" read, to a model halfway through a file, as "paste the
/// rest". Tagged like it.
fn cut_call_note(tool: &str) -> String {
    let call = if tool.is_empty() {
        "a tool call".to_string()
    } else {
        format!("a `{tool}` call")
    };
    format!(
        "[system] Your last response was cut off at the output token limit while you were \
         writing {call}, so it never ran and nothing was changed. {CUT_CALL_ADVICE} Keep your \
         reasoning short."
    )
}

/// Why a round ended without finishing (`docs/llm/unfinished-replies.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Unfinished {
    /// No reply and no tool call.
    Empty,
    /// Stopped at the provider's output-token cap.
    CutOff,
    /// Stopped at the output cap while the model was writing a call to the
    /// named tool, which its wire then dropped
    /// ([`StreamOutcome::unfinished_call`](super::openai::StreamOutcome::unfinished_call)).
    CutCall(String),
}

impl Unfinished {
    /// The transcript heading and the prompt the model reads next.
    fn continuation(&self) -> (&'static str, String) {
        match self {
            Self::Empty => (EMPTY_REPLY_LABEL, EMPTY_REPLY_NOTE.to_string()),
            Self::CutOff => (CUT_OFF_LABEL, CUT_OFF_NOTE.to_string()),
            Self::CutCall(tool) => (CUT_CALL_LABEL, cut_call_note(tool)),
        }
    }

    /// `StopFailure`'s error type once the continuations run out: Claude
    /// Code's `max_output_tokens` for a reply that kept hitting the cap, its
    /// catch-all for one that never came (`docs/extensions/hooks.md`).
    const fn stop_failure_kind(&self) -> &'static str {
        match self {
            Self::Empty => "unknown",
            Self::CutOff | Self::CutCall(_) => "max_output_tokens",
        }
    }
}

/// The error that ends a turn whose rounds kept ending unfinished after
/// every continuation was spent. The user meets it as a bare red notice, so
/// it says what happened, that the loop already asked again, and what to do
/// next — the [`limit_error`] rule.
fn unfinished_error(kind: &Unfinished) -> String {
    match kind {
        Unfinished::Empty => format!(
            "The model stopped without replying, even after being asked to continue \
             {MAX_CONTINUATIONS} times. Send a message to try again, or switch models with /model."
        ),
        Unfinished::CutOff | Unfinished::CutCall(_) => format!(
            "The model's reply kept getting cut off at its output token limit, even after \
             {MAX_CONTINUATIONS} continuations. Ask for the work in smaller steps, or lower the \
             thinking effort with Ctrl+T."
        ),
    }
}

/// The round the app writes for the user (`docs/input/slash-skills.md`): the
/// reply the model would have made to call for `calls`, with nothing said
/// beside them.
fn app_round(calls: Vec<ToolCallRequest>) -> RoundOutcome {
    RoundOutcome::ToolCalls {
        assistant: ChatMessage::assistant_tool_calls(
            "",
            super::backend::to_tool_call_specs(&calls),
        ),
        calls,
        cut_off: false,
    }
}

/// Answer a round that ended without finishing — keep what it said, ask for
/// the rest in a new user message — and report whether the turn goes on
/// (`docs/llm/unfinished-replies.md`).
///
/// The prompt rides [`StreamEvent::HookNote`], the event a `Stop` hook's
/// continuation already uses, so the loop flushes the streamed text before
/// it, the Ctrl+O transcript shows why the turn kept going, and every later
/// context — and a `/resume` — replays what the model read. An empty reply is
/// never sent back: a finished empty response, re-sent, only tells the model
/// again that its turn is over. Past [`MAX_CONTINUATIONS`] in a row the turn
/// ends the way a failure does, through `StopFailure`, on a notice saying so.
fn continue_unfinished(
    kind: &Unfinished,
    said: &str,
    unfinished_rounds: &mut usize,
    messages: &mut Vec<ChatMessage>,
    tx: &UnboundedSender<StreamEvent>,
    cancel: &CancelToken,
    hooks: &dyn HookSink,
) -> bool {
    // Esc landed as the round came back: a silent stop, asking for nothing
    // more — the UI owns the notice.
    if cancel.is_cancelled() {
        return false;
    }
    if !spend_continuation(kind, unfinished_rounds, tx, cancel, hooks) {
        return false;
    }
    if !said.trim().is_empty() {
        messages.push(ChatMessage::new("assistant", said));
    }
    let (label, note) = kind.continuation();
    // The app speaking, not a hook: no report, so the note stays cell-less.
    let _ = tx.send(StreamEvent::HookNote {
        label: label.to_string(),
        text: note.clone(),
        report: None,
    });
    messages.push(ChatMessage::user(note));
    true
}

/// Count one more unfinished round and report whether the turn goes on: past
/// [`MAX_CONTINUATIONS`] in a row it ends the way a failure does, through
/// `StopFailure`, on a notice saying so (`docs/llm/unfinished-replies.md`).
fn spend_continuation(
    kind: &Unfinished,
    unfinished_rounds: &mut usize,
    tx: &UnboundedSender<StreamEvent>,
    cancel: &CancelToken,
    hooks: &dyn HookSink,
) -> bool {
    if *unfinished_rounds >= MAX_CONTINUATIONS {
        let message = unfinished_error(kind);
        send_hook_report(
            tx,
            hooks.stop_failure(kind.stop_failure_kind(), &message, cancel),
        );
        let _ = tx.send(StreamEvent::Error(message));
        return false;
    }
    *unfinished_rounds += 1;
    true
}

/// Whether a call's arguments arrived whole: a JSON object — read without
/// building it, since a `write`'s can be a whole file — or nothing at all, a
/// call that takes no parameters. A round the output cap stopped leaves its
/// last call half an object (`docs/llm/unfinished-replies.md`).
fn arguments_whole(arguments: &str) -> bool {
    let trimmed = arguments.trim();
    trimmed.is_empty()
        || (trimmed.starts_with('{')
            && serde_json::from_str::<serde::de::IgnoredAny>(trimmed).is_ok())
}

/// Send the cell of a hook event that put nothing into the conversation —
/// a `Stop` that let the turn end, a `StopFailure` — when its hooks said
/// something (`docs/extensions/hooks.md` *The hook-run cell*): a hook note with no text,
/// so the loop records and commits the cell while the model's context stays
/// exactly what it was.
fn send_hook_report(tx: &UnboundedSender<StreamEvent>, report: Option<crate::hooks::HookReport>) {
    if let Some(report) = report {
        let _ = tx.send(StreamEvent::HookNote {
            label: report.note_label(),
            text: String::new(),
            report: Some(report),
        });
    }
}

/// What one streaming round produced, as [`run_agent`] sees it. The `round`
/// closure emits the `Chunk`/`Thinking*` events itself; this only reports the
/// disposition and — for a tool-calling round — the assistant message to append
/// plus the calls to run.
pub enum RoundOutcome {
    /// The assistant answered with plain text (no tool calls) — the turn is
    /// done, unless a `Stop` hook blocks (`docs/extensions/hooks.md`). `text` is the
    /// round's full reply: the stop payload's `last_assistant_message`, and —
    /// on a continuation — the assistant message the next round's context
    /// keeps. An **empty** one is no answer: the loop asks the model to
    /// continue (`docs/llm/unfinished-replies.md`).
    Complete { text: String },
    /// The provider stopped the reply at its output-token cap before the
    /// model finished it (`docs/llm/unfinished-replies.md`). `text` is what had
    /// streamed by then — often nothing, when a long thought spent the whole
    /// budget. `call` names the tool of a call the model was still writing,
    /// which the wire dropped ([`StreamOutcome::unfinished_call`]): the
    /// continuation then says that call never ran, rather than asking for
    /// the rest of the reply.
    ///
    /// [`StreamOutcome::unfinished_call`]: super::openai::StreamOutcome::unfinished_call
    CutOff { text: String, call: Option<String> },
    /// The assistant requested tool calls. `assistant` is the message to append
    /// verbatim (carrying its `tool_calls`); `calls` are the parsed requests.
    /// `cut_off`: the provider stopped the reply at its output cap, so a call
    /// whose arguments are not a whole JSON object was cut off part-way — it
    /// is answered as such and never run (`docs/llm/unfinished-replies.md`).
    ToolCalls {
        assistant: ChatMessage,
        calls: Vec<ToolCallRequest>,
        cut_off: bool,
    },
    /// The request was cancelled (Esc/quit) — stop silently, the UI owns the notice.
    Cancelled,
    /// The request failed.
    Failed(LlmError),
    /// The request was never sent: a limit the run set was reached — the
    /// `--max-turns` budget ([`RoundBudget`]). The turn ends on this
    /// message, the way the tool-call ceiling ends one.
    Limit(String),
    /// The request was never sent: at its ceiling the turn swapped a summary
    /// in (`docs/context/background-compaction.md`), and this is the list to go on
    /// with — the conversation re-derived from history, the summary bridged
    /// in. The loop replaces its list with it and asks again.
    Compacted(Vec<ChatMessage>),
}

/// One thing waiting to be folded into the next round's context, taken at
/// every round boundary by [`run_agent`]'s `pending_inputs` seam. All but
/// [`Start`](Self::Start) become a user-role message; what separates those is
/// whether the *user* said it.
///
/// The queue behind them is per-conversation: the session's own
/// [`SteerQueue`](crate::steer::SteerQueue) for the main turn, the agent
/// registry's for a subagent — the same mechanism, twice (`docs/input/queue.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingInput {
    /// A background shell or agent finished, or a session stopped to ask for
    /// input (`docs/tools/background.md`) — the note the model reads, `seq` its
    /// number on the registry's board. Announced with
    /// [`StreamEvent::NoticeDelivered`] as it is taken, so the loop records
    /// the held notice cell exactly where the model reads it.
    Notice { seq: u64, text: String },
    /// Something the **app** tells the model in the middle of the turn: the
    /// latest change of the goal (`docs/slash-commands/goal.md`), or more time
    /// (`docs/llm/persistent-mode.md`). Recorded at delivery as a cell-less
    /// note, `label` its heading.
    Note { label: &'static str, text: String },
    /// A message the **user** queued while the turn was running
    /// (`docs/input/queue.md`). Announced with [`StreamEvent::Steered`] as it is
    /// taken, so the loop can turn its queued row into a real user bubble.
    User(String),
    /// A call the **app** makes for the user: the skill a message of theirs
    /// opened with `/name` to run (`docs/input/slash-skills.md`). It becomes no
    /// message of its own but a round the model is never asked for, answered
    /// like one it wrote, so the request after it already holds the result.
    Start(AppCall),
}

/// A call the app makes for the user ([`PendingInput::Start`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppCall {
    pub call: ToolCallRequest,
    /// Whether the message that asks for it is one the turn **opened** on,
    /// rather than one steered into it. The turn is then for the skill, and
    /// ends there if the skill does not load.
    pub opens: bool,
}

/// Drive one agentic turn to completion, sending the terminal `StreamDone` /
/// `Error` (or nothing on a cancel) and the per-tool `ToolStart`/`ToolEnd`
/// events. Generic over `round` (one streaming request), `execute` (running
/// a tool), and `pending_inputs` (what the conversation gained since the last
/// request) so it is fully unit-tested with fakes.
///
/// `messages` is the initial request list (system prompt + conversation
/// context); it grows in place with each assistant/tool message as the loop
/// runs, so every round sees the full history.
///
/// `pending_inputs` is taken at the top of **every** round, and it is what
/// makes a turn *reachable while it runs*. Three kinds of
/// [`PendingInput`] arrive there as user-role messages, appended after
/// the prior round's tool results (the same form `context::context_messages`
/// replays into later turns' contexts):
///
/// - [`PendingInput::Notice`] — a background shell or agent that finished
///   since the last request: a completion, or a kill the model itself just
///   ran (`kill`/`pkill` in a bash call, or the user's `x` in the ↓ manager).
///   Invisible; the loop already recorded it (`docs/tools/background.md`).
/// - [`PendingInput::Note`] — what the app itself has to say, delivered before
///   the queued messages: the latest goal change during a turn
///   (`docs/slash-commands/goal.md`), or more time for one in persistent mode
///   that outlasts its deadline (`docs/llm/persistent-mode.md`).
/// - [`PendingInput::User`] — a message the user queued **while this turn was
///   running**. Announced with [`StreamEvent::Steered`] as it is taken, so
///   the loop turns its queued row into a real user bubble at the moment the
///   model genuinely has it (`docs/input/queue.md`).
///
/// Notices lead, the user's own messages close: a completion is a *result*
/// and belongs with the results it follows, while the newest thing the user
/// said must be the last thing the model reads. The take sits after the
/// cancel check so an abandoned turn can't steal notes owed to the boundary's
/// automatic follow-up turn — nor a queued message the boundary is about to
/// re-dispatch as the next turn.
///
/// The fourth, [`PendingInput::Start`], is a call the app makes for the user
/// (`docs/input/slash-skills.md`). The starts of one take are a round of their
/// own behind the messages: `round` is not asked for it, and its calls go
/// through everything below as a model's do, but for what keeps a *model* in
/// check — `max_tool_calls`, `precheck` and the count of unfinished replies.
/// One the turn opened on that fails ends the turn, unless the model was
/// asked something first: a request without the skill is not the one the user
/// sent.
///
/// `run_agents` launches the round's `agent` calls (`docs/agents/agent-tool.md`)
/// and answers each one. It is handed the conversation as those calls find it,
/// the round's own assistant message last and none of its calls answered
/// yet: what a fork starts from (`docs/agents/fork-agent.md`).
///
/// `approve` is the permission gate (`docs/tools/permissions.md`), consulted for
/// every ordinary call **before** its `ToolStart` — so nothing has run, and
/// nothing shows as running, while the user decides. An
/// [`Approval::Reject`] resolves the call without executing it: the
/// Start/End pair still goes out (with the short `display` output, red) so
/// the cell lands in history and the transcript, while the longer `result`
/// becomes the tool result the model reads. Its `bool` argument is a
/// `PreToolUse` hook's `permissionDecision: "ask"` — *put this to the user
/// even if a standing rule would have allowed it* (`docs/extensions/hooks.md`).
///
/// `hooks` is the lifecycle-hook seam (`docs/extensions/hooks.md`), consulted twice per
/// call: `PreToolUse` **before** `approve` (so a hook can refuse, rewrite the
/// arguments, or pre-approve without the user) and `PostToolUse` on the
/// outcome (so a hook can feed the model something about what just happened).
/// [`NoHooks`](super::hooks::NoHooks) is the do-nothing default and costs
/// one vtable dispatch.
///
/// `session_command` maps a session id to the command that session runs —
/// the lookup the permission prompt makes — so a `bash_session` call's
/// header names the program its keys go to from the moment the call is
/// announced, above its prompt and on a refused cell alike
/// (`docs/tools/interactive-shell.md`). One that knows no sessions keeps the id.
///
/// `precheck` answers an ordinary call the backend can tell won't run — a
/// deferred tool called without an argument its schema requires, or a name
/// on offer nowhere (`docs/tools/tool-search.md`) — once its `toolcall` is
/// unwrapped and before the `PreToolUse` hook and `approve`, so nobody is
/// asked about a call that won't run: its answer is the red cell and what
/// the model reads. `None` lets the call on.
///
/// A round that ends **unfinished** — an empty reply, or one the provider
/// cut off at its output cap ([`RoundOutcome::CutOff`]) — does not end the
/// turn: the loop keeps what it said and asks for the rest in a new user
/// message, up to [`MAX_CONTINUATIONS`] rounds in a row, and only then ends
/// the turn on an error saying so (`docs/llm/unfinished-replies.md`).
#[allow(clippy::too_many_arguments)] // the loop's full seam set (docs/agents/agent-tool.md)
pub fn run_agent(
    tx: &UnboundedSender<StreamEvent>,
    cancel: &CancelToken,
    max_tool_calls: usize,
    messages: &mut Vec<ChatMessage>,
    mut round: impl FnMut(&[ChatMessage]) -> RoundOutcome,
    mut execute: impl FnMut(&ToolCallRequest, &mut dyn FnMut(ToolProgress<'_>)) -> ToolOutcome,
    mut pending_inputs: impl FnMut() -> Vec<PendingInput>,
    mut run_agents: impl FnMut(&[ChatMessage], &[ToolCallRequest]) -> Vec<(String, String)>,
    mut approve: impl FnMut(&ToolCallRequest, bool) -> Approval,
    hooks: &dyn HookSink,
    session_command: &dyn Fn(&str) -> Option<String>,
    mut precheck: impl FnMut(&ToolCallRequest) -> Option<String>,
) {
    let mut used_calls = 0usize;
    // True from the first Stop/SubagentStop-forced continuation on — the
    // payloads' loop-guard flag (docs/extensions/hooks.md).
    let mut stop_hook_active = false;
    // The rounds in a row that ended unfinished; any progress zeroes it
    // (docs/llm/unfinished-replies.md).
    let mut unfinished_rounds = 0usize;
    // Whether the model has been asked anything yet. A round that compacted
    // instead sent nothing.
    let mut asked = false;
    // What the turn told the user last, by a message it sent them or since,
    // while nothing has come back that calls for more
    // (docs/llm/persistent-mode.md *Telling the user*).
    let mut last_word: Option<String> = None;
    // Whether its task list, when it was last seen, had one left to do.
    let mut open_tasks = false;
    let has_open = |list: &crate::tasks::TaskStore| !list.is_empty() && !list.all_completed();
    loop {
        if cancel.is_cancelled() {
            return;
        }
        // Notices first, the user's own messages last: a completion note is a
        // *result*, belonging with the tool results it follows, while what the
        // user just said is the newest thing in the conversation and must be
        // the last thing the model reads.
        let pending = pending_inputs();
        if !pending.is_empty() {
            last_word = None;
        }
        let (notices, steered): (Vec<_>, Vec<_>) = pending
            .into_iter()
            .partition(|input| matches!(input, PendingInput::Notice { .. }));
        let mut starts: Vec<AppCall> = Vec::new();
        for input in notices.into_iter().chain(steered) {
            match input {
                // The held notice cell lands here too, where the model reads
                // it — not at whichever tool boundary the TUI reached first
                // (docs/tools/background.md).
                PendingInput::Notice { seq, text } => {
                    let _ = tx.send(StreamEvent::NoticeDelivered { seq });
                    messages.push(ChatMessage::user(&text));
                }
                PendingInput::Note { label, text } => {
                    messages.push(ChatMessage::user(&text));
                    let _ = tx.send(StreamEvent::HookNote {
                        label: label.into(),
                        text,
                        report: None,
                    });
                }
                // The queued row above the user's box becomes a real bubble
                // the moment the model actually has the text (docs/input/queue.md).
                PendingInput::User(text) => {
                    let _ = tx.send(StreamEvent::Steered { text: text.clone() });
                    messages.push(ChatMessage::user(&text));
                }
                // Made below, behind every message it came with. Several of
                // them can name one skill, which is loaded once.
                PendingInput::Start(start) => {
                    let same = |made: &&mut AppCall| {
                        (&made.call.name, &made.call.arguments)
                            == (&start.call.name, &start.call.arguments)
                    };
                    match starts.iter_mut().find(same) {
                        Some(made) => made.opens |= start.opens,
                        None => starts.push(start),
                    }
                }
            }
        }
        let app_made = !starts.is_empty();
        // The calls the turn can't begin without (docs/input/slash-skills.md
        // *When a skill does not load*), each struck off once it has run.
        let mut required: Vec<String> = starts
            .iter()
            .filter(|start| start.opens && !asked)
            .map(|start| start.call.id.clone())
            .collect();
        let outcome = if app_made {
            app_round(starts.into_iter().map(|start| start.call).collect())
        } else {
            let outcome = round(messages);
            asked |= !matches!(outcome, RoundOutcome::Compacted(_));
            outcome
        };
        match outcome {
            // No answer at all: a round that only thought, or said nothing,
            // and ended its turn. Ending the turn with it looked finished
            // while nothing was (docs/llm/unfinished-replies.md) — but where
            // it had just sent the user what it had to say, with no task left
            // to do, it is. Of those it is asked once: it may be waiting for
            // the user, and say the same again each time.
            RoundOutcome::Complete { text }
                if text.trim().is_empty()
                    && (last_word.is_none() || (open_tasks && unfinished_rounds == 0)) =>
            {
                if !continue_unfinished(
                    &Unfinished::Empty,
                    &text,
                    &mut unfinished_rounds,
                    messages,
                    tx,
                    cancel,
                    hooks,
                ) {
                    return;
                }
            }
            // Half an answer, or none: the provider stopped the reply at its
            // output cap, often after a thought that spent the whole budget —
            // or while the model was writing a call the wire dropped, which
            // never ran (docs/llm/unfinished-replies.md).
            RoundOutcome::CutOff { text, call } => {
                last_word = None;
                let kind = call.map_or(Unfinished::CutOff, Unfinished::CutCall);
                if !continue_unfinished(
                    &kind,
                    &text,
                    &mut unfinished_rounds,
                    messages,
                    tx,
                    cancel,
                    hooks,
                ) {
                    return;
                }
            }
            RoundOutcome::Complete { text } => {
                unfinished_rounds = 0;
                // `Stop` / `SubagentStop` (docs/extensions/hooks.md), fired where "the
                // model finished answering" is native — and *only* here:
                // never on a cancel (Claude Code returns before stop hooks
                // on an abort), an error (its reference fires StopFailure,
                // which we don't model), a `/compact` turn (that backend
                // carries NoHooks) or a `!` shell (no agent loop). A block
                // is continuation feedback: the reply so far becomes an
                // assistant message, the feedback the next user message —
                // recorded via HookNote so the transcript and every later
                // turn's context keep it — and the SAME turn runs another
                // round. StreamDone waits, so the turn-end checkpoint lands
                // after every continuation and a backtrack restores the
                // hook-driven work too. The engine never refuses a re-block:
                // `stop_hook_active` is the hook's own guard (the
                // reference's exact posture), and Esc stays the stop button
                // (the runner polls the token; an interrupt never fires
                // Stop, so it always breaks the chain).
                //
                // Whatever the hooks said rides the note as their cell — the
                // feedback's, or one of its own when they let the turn end
                // (docs/extensions/hooks.md *The hook-run cell*).
                if !cancel.is_cancelled() {
                    let said = last_word.take().filter(|_| text.trim().is_empty());
                    let said = said.as_deref().unwrap_or(&text);
                    let verdict = hooks.stop(stop_hook_active, said, cancel);
                    // An Esc while they ran reaped them, so what they said
                    // is moot: no feedback to continue on (the user stopped
                    // the turn), no cell saying a hook broke because of it,
                    // and no StreamDone — a cancelled round sends nothing,
                    // the interrupt's notice being the boundary's to write.
                    if cancel.is_cancelled() {
                        return;
                    }
                    if let Some(block) = verdict.block {
                        let (label, feedback) = super::hooks::stop_feedback_texts(&block);
                        let _ = tx.send(StreamEvent::HookNote {
                            label,
                            text: feedback.clone(),
                            report: verdict.report,
                        });
                        if !text.trim().is_empty() {
                            messages.push(ChatMessage::new("assistant", &text));
                        }
                        messages.push(ChatMessage::user(&feedback));
                        stop_hook_active = true;
                        continue;
                    }
                    send_hook_report(tx, verdict.report);
                }
                let _ = tx.send(StreamEvent::StreamDone);
                return;
            }
            RoundOutcome::Cancelled => return,
            // The context was compacted at this round's top: the same round
            // runs again, on the list the boundary re-derived — the next ask
            // goes out compacted (docs/context/background-compaction.md).
            RoundOutcome::Compacted(compacted) => {
                *messages = compacted;
            }
            // A request the run's budget refused: the turn ends on the
            // limit's own message, the tool-call ceiling's shape — and its
            // `StopFailure` kind, the reference's catch-all for a local limit.
            RoundOutcome::Limit(message) => {
                send_hook_report(tx, hooks.stop_failure("unknown", &message, cancel));
                let _ = tx.send(StreamEvent::Error(message));
                return;
            }
            RoundOutcome::Failed(err) => {
                // `StopFailure` (docs/extensions/hooks.md): the turn ends on an error.
                // Fired BEFORE the Error goes out, as Stop is before
                // StreamDone — the boundary may start the next queued turn
                // the moment it hears, and that turn's hooks must not
                // overtake this one.
                let details = err.to_string();
                send_hook_report(
                    tx,
                    hooks.stop_failure(super::hooks::stop_failure_kind(&err), &details, cancel),
                );
                let _ = tx.send(StreamEvent::Error(details));
                return;
            }
            RoundOutcome::ToolCalls {
                mut assistant,
                calls,
                cut_off,
            } => {
                // A `toolcall` runs as the call it names: unwrapped before
                // anything else sees it — the partition below, the hooks,
                // the gate, the cells — and sent back to the model in the
                // wrapper its replay rebuilds (docs/tools/tool-search.md).
                let (calls, via_toolcall) = unwrap_tool_calls(calls, &mut assistant);
                // A round the output cap stopped leaves its last call half a
                // JSON object, on a wire that keeps a cut call: it is answered
                // as cut off rather than run (docs/llm/unfinished-replies.md). A
                // round of nothing else made no progress, so it counts as
                // unfinished below, like a reply cut off mid-sentence.
                let cut: Vec<String> = if cut_off {
                    calls
                        .iter()
                        .filter(|call| !arguments_whole(&call.arguments))
                        .map(|call| call.id.clone())
                        .collect()
                } else {
                    Vec::new()
                };
                let all_cut = !cut.is_empty() && cut.len() == calls.len();
                // The app's own round says nothing about the model's progress,
                // nor does a message to the user.
                let only_tells = calls
                    .iter()
                    .all(|call| call.name == super::send_message::SEND_MESSAGE_TOOL_NAME);
                if !all_cut && !app_made && !only_tells {
                    unfinished_rounds = 0;
                }
                // The cap bounds TOOL CALLS, not the final answer: once the
                // budget is spent the model still gets one more request, and a
                // plain-text reply there completes the turn — only a further
                // tool request trips the error (docs/tools/tools.md). Checking here,
                // before the round's tools run, also keeps a call the budget
                // can no longer afford from executing just to have its result
                // discarded.
                //
                // **Zero lifts the backstop entirely** — the `/settings`
                // **Max tool calls** default (docs/config/settings.md): a long
                // agentic task runs to its own end rather than being cut off
                // part-way with its work half-done. The user's Esc is the
                // stop button; the cap is for those who want a hard ceiling.
                //
                // What the user starts is outside it: the ceiling bounds what
                // the model does on its own (docs/input/slash-skills.md).
                if !app_made && max_tool_calls > 0 && used_calls >= max_tool_calls {
                    let message = limit_error(max_tool_calls);
                    // The ceiling ends the turn like an error does: `unknown`
                    // is the reference's catch-all — a local limit is no API
                    // error type.
                    send_hook_report(tx, hooks.stop_failure("unknown", &message, cancel));
                    let _ = tx.send(StreamEvent::Error(message));
                    return;
                }
                // What it says beside the last tick on its task list is a
                // newer word than the message before it.
                if let Some(word) = &mut last_word {
                    let beside = super::flatten_text(&assistant.content);
                    if !beside.trim().is_empty() {
                        *word = beside.into_owned();
                    }
                }
                // The calls that leave the model nothing to answer for, and
                // whether any of them kept the task list.
                let mut settled = 0;
                let mut kept_tasks = false;
                messages.push(assistant);
                // **The budget is spent per CALL, not per round.** A round can
                // request a whole parallel batch (docs/tools/parallel-tools.md), so
                // counting rounds let one round overspend the ceiling several
                // times over — a `Max tool calls` of 5 running 15 calls, the
                // reported bug. Take as many of this round's calls as the
                // budget still allows, **in the model's own order**; the rest
                // are refused below, answered so the stored message list stays
                // well-formed, and the turn then ends.
                //
                // Clamping rather than refusing the whole round matters: a
                // model that opens with a batch wider than the entire ceiling
                // would otherwise do nothing at all and just error.
                let budget = if app_made || max_tool_calls == 0 {
                    calls.len()
                } else {
                    max_tool_calls.saturating_sub(used_calls)
                };
                let allowed_n = calls.len().min(budget);
                let (allowed, refused) = calls.split_at(allowed_n);
                if !app_made {
                    used_calls += allowed_n;
                }
                // The round's `agent` calls take their own path
                // (`docs/agents/agent-tool.md`): the `run_agents` closure launches
                // them all **concurrently**, emits the AgentBatch /
                // AgentGroupDone events, waits for foreground completion
                // (polling this same cancel), and returns each call's tool
                // result. The ordinary calls run sequentially exactly as
                // before; every result then appends in the model's original
                // call order (strict providers pair results by contiguity).
                let (agent_calls, rest): (Vec<&ToolCallRequest>, Vec<&ToolCallRequest>) = allowed
                    .iter()
                    .partition(|call| call.name == super::tools::AGENT_TOOL_NAME);
                // The over-budget ordinary calls: shown and resolved red below
                // rather than dropped, so the cell says why nothing ran. A
                // refused *task* call is answered but — like a refused agent
                // call — shows no cell: it never had one to begin with
                // (docs/tools/task-tools.md).
                let refused_rest: Vec<&ToolCallRequest> = refused
                    .iter()
                    .filter(|call| {
                        call.name != super::tools::AGENT_TOOL_NAME
                            && !crate::tasks::is_task_tool(&call.name)
                    })
                    .collect();
                // The round's wire identity, ahead of anything else it emits
                // (docs/llm/prompt-caching.md): every call that resolves into a
                // record — the allowed ones of every kind in the model's
                // order, then the refused ordinary ones, which still get a
                // cell — under the provider's own id, so the app stamps the
                // records those cells become. A refused task or agent call
                // gets no record and is left out.
                let _ = tx.send(StreamEvent::RoundCalls(
                    allowed
                        .iter()
                        .chain(refused_rest.iter().copied())
                        .map(|call| RoundCall {
                            id: call.id.clone(),
                            name: call.name.clone(),
                            arguments: call.arguments.clone(),
                            via_toolcall: via_toolcall.contains(&call.id),
                        })
                        .collect(),
                ));
                let mut results: Vec<(String, String)> = Vec::with_capacity(calls.len());
                if !agent_calls.is_empty() {
                    // `PreToolUse` gates a subagent launch too — Claude Code
                    // fires it for its Task tool, and `Task` aliases to our
                    // `agent` in the matcher (docs/extensions/hooks.md). A block refuses
                    // the launch as an ordinary red cell; `updatedInput`
                    // rewrites it. The gate-side verdicts (`pre_approved`,
                    // `force_ask`) have nothing to act on — a launch never
                    // asks permission — and a launched agent's context lands
                    // nowhere: the launcher owns the call's result.
                    let mut launchable: Vec<ToolCallRequest> = Vec::new();
                    for call in agent_calls {
                        let hook = hooks.pre_tool_use(call, cancel);
                        if let Some(block) = &hook.blocked {
                            let result = refuse_by_hook(
                                tx,
                                call,
                                session_command,
                                block,
                                &hook,
                                hooks.home(),
                            );
                            results.push((call.id.clone(), result));
                            continue;
                        }
                        launchable.push(match hook.updated_input {
                            Some(arguments) => ToolCallRequest {
                                id: call.id.clone(),
                                name: call.name.clone(),
                                arguments,
                            },
                            None => call.clone(),
                        });
                    }
                    if !launchable.is_empty() {
                        results.extend(run_agents(messages, &launchable));
                    }
                }
                // Announce the ordinary batch up front — before any tool runs
                // — so the UI shows every requested call at once, the ones not
                // yet executing as `⎿ Waiting…`. Each entry's (name, args)
                // equals the matching ToolStart's; execution below is still
                // sequential. The refused tail rides the same announcement, so
                // a clamped batch still shows whole. See `docs/tools/parallel-tools.md`.
                // Task calls are left out: they render no cell anywhere — the
                // live checklist is their display (docs/tools/task-tools.md).
                let announced: Vec<&ToolCallRequest> = rest
                    .iter()
                    .copied()
                    .filter(|call| !crate::tasks::is_task_tool(&call.name))
                    .chain(refused_rest.iter().copied())
                    .collect();
                if !announced.is_empty() {
                    let _ = tx.send(StreamEvent::ToolBatch(
                        announced
                            .iter()
                            .map(|call| ToolCallSummary {
                                name: display_name(&call.name),
                                args: summarize_call_naming(
                                    &call.name,
                                    &call.arguments,
                                    session_command,
                                ),
                            })
                            .collect(),
                    ));
                }
                // An image `read`'s pixels: collected per call and attached
                // AFTER the round's tool results, which must stay contiguous
                // (strict providers require every tool_call answered directly
                // after the assistant message). Each attachment is a
                // user-role parts message — the one multimodal shape every
                // OpenAI-compatible vision endpoint accepts; `tool`-role
                // messages reject image parts. The context replays the same
                // shape into later turns (`crate::context`). See
                // `docs/tools/tools.md`.
                let mut attachments: Vec<ChatMessage> = Vec::new();
                let mut cancelled_mid_tools = false;
                for call in &rest {
                    if cancel.is_cancelled() {
                        cancelled_mid_tools = true;
                        break;
                    }
                    // A task tool call (docs/tools/task-tools.md): permission-free,
                    // instant, and cell-less — resolved through the single
                    // TaskCall event instead of the announce/Start/End trio,
                    // the post-call snapshot riding the outcome so the live
                    // checklist updates exactly when the op ran, between the
                    // round's visible calls, in the model's own order. The
                    // result still feeds back like any tool's.
                    if crate::tasks::is_task_tool(&call.name) {
                        let mut sink = |_: ToolProgress<'_>| {};
                        let outcome = execute(call, &mut sink);
                        let _ = tx.send(StreamEvent::TaskCall {
                            name: display_name(&call.name),
                            args: summarize_call(&call.name, &call.arguments),
                            arguments: call.arguments.clone(),
                            output: outcome.output.clone(),
                            ok: outcome.ok,
                            tasks: outcome.tasks.clone().unwrap_or_default(),
                        });
                        results.push((call.id.clone(), outcome.context_text().to_string()));
                        settled += usize::from(outcome.ok);
                        kept_tasks = true;
                        open_tasks = outcome.tasks.as_ref().is_none_or(has_open);
                        continue;
                    }
                    // Cut off at the output cap before its arguments were
                    // whole: nothing to run, so nothing to put to a hook or
                    // the user. Resolved the way a refusal is — the Start and
                    // the red cell, with the model-facing text kept beside it
                    // so later turns replay what this round sent
                    // (docs/llm/unfinished-replies.md).
                    if cut.contains(&call.id) {
                        let result = cut_call_result(&call.name);
                        let _ = tx.send(tool_start_event(call, session_command));
                        let _ = tx.send(StreamEvent::ToolRejected {
                            display: CUT_CALL_DISPLAY.to_string(),
                            result: result.clone(),
                            truncated: false,
                            run: crate::stream::ToolRun::refused(
                                crate::stream::ToolErrorKind::CutOff,
                            ),
                        });
                        results.push((call.id.clone(), result));
                        continue;
                    }
                    // A call that can't run — a `toolcall` still wrapped
                    // because the unwrap above failed, or one `precheck`
                    // answers — is answered with why before any hook or gate
                    // is asked about it, the cell and the result one line, as
                    // a call over the ceiling is (docs/tools/tool-search.md
                    // *Permissions, hooks and the record*). The app makes no
                    // such call, and one it makes may be one the model may
                    // not (docs/input/slash-skills.md *Who may start one*).
                    let unrunnable = if app_made {
                        None
                    } else if call.name == TOOL_CALL_TOOL_NAME {
                        unwrap_tool_call(call).err()
                    } else {
                        precheck(call)
                    };
                    if let Some(refusal) = unrunnable {
                        let _ = tx.send(tool_start_event(call, session_command));
                        let _ = tx.send(StreamEvent::ToolEnd {
                            output: refusal.clone(),
                            ok: false,
                            truncated: false,
                            run: crate::stream::ToolRun::refused(
                                crate::stream::ToolErrorKind::ToolError,
                            ),
                        });
                        results.push((call.id.clone(), refusal));
                        continue;
                    }
                    // `PreToolUse` (docs/extensions/hooks.md), ahead of the gate for the
                    // same reason the gate is ahead of the ToolStart: nothing
                    // has run and nothing shows as running while the user's
                    // own command decides. A hook may refuse the call, rewrite
                    // its arguments, or answer the gate's question itself.
                    let hook = hooks.pre_tool_use(call, cancel);
                    if let Some(block) = &hook.blocked {
                        let result =
                            refuse_by_hook(tx, call, session_command, block, &hook, hooks.home());
                        results.push((call.id.clone(), result));
                        continue;
                    }
                    // A hook's `updatedInput` replaces the arguments for
                    // everything downstream — the gate's prompt, the executor,
                    // and the recorded cell all see what will actually run.
                    let rewritten = hook
                        .updated_input
                        .as_ref()
                        .map(|arguments| ToolCallRequest {
                            id: call.id.clone(),
                            name: call.name.clone(),
                            arguments: arguments.clone(),
                        });
                    let call = rewritten.as_ref().unwrap_or(call);
                    // The permission gate (docs/tools/permissions.md), asked BEFORE
                    // the ToolStart so nothing has run — and nothing has been
                    // announced as running — while the user (or auto mode's
                    // classifier) decides. A rejection still emits the
                    // Start/End pair, so the call lands in history and the
                    // transcript as a red cell, while the *model* reads the
                    // longer instruction.
                    let approval = if hook.pre_approved {
                        // `permissionDecision: "allow"` skips the gate wholesale
                        // — and with it the `PermissionRequest` hook, which asks
                        // "may this run without the user?" and has been answered.
                        // The classifier's provenance row, with the hook's
                        // event on it.
                        let allowed = allowed_note(HookEvent::PreToolUse.name(), None);
                        Approval::AllowNoted {
                            note: match &hook.note {
                                // Both facts are true and the user wants both:
                                // *why it ran without them*, and what else the
                                // hook did.
                                Some(note) => format!("{allowed} · {note}"),
                                None => allowed,
                            },
                        }
                    } else {
                        approve(call, hook.force_ask)
                    };
                    if let Approval::Reject {
                        display,
                        result,
                        kind,
                    } = approval
                    {
                        let _ = tx.send(tool_start_event(call, session_command));
                        // ToolRejected, not ToolEnd: it carries BOTH texts, so
                        // the recorded call keeps the model-facing `result`
                        // beside the short cell line and later turns replay
                        // what this round actually sent (docs/tools/permissions.md).
                        let _ = tx.send(StreamEvent::ToolRejected {
                            display,
                            result: result.clone(),
                            // A refusal: nothing ran, so no capped output.
                            truncated: false,
                            // …and no duration: only who refused it
                            // (docs/sessions/rollout-records.md).
                            run: crate::stream::ToolRun::refused(kind),
                        });
                        results.push((call.id.clone(), result));
                        continue;
                    }
                    let _ = tx.send(tool_start_event(call, session_command));
                    // A noted approval (the auto mode classifier's allow)
                    // rides its own event so the resolved cell can append the
                    // provenance row (docs/tools/permissions.md).
                    if let Approval::AllowNoted { note } = approval {
                        let _ = tx.send(StreamEvent::ToolNote(note));
                        // A pre-approving hook folded its own note into the
                        // AllowNoted text above; any *other* noted approval
                        // (the classifier, a PermissionRequest hook) must not
                        // swallow the PreToolUse hook's provenance row.
                        if !hook.pre_approved
                            && let Some(note) = &hook.note
                        {
                            let _ = tx.send(StreamEvent::ToolNote(note.clone()));
                        }
                    } else if let Some(note) = &hook.note {
                        // A hook that added context, warned, or spoke to the
                        // user without deciding the call still leaves its dim
                        // `⎿` row — the same provenance channel, so the
                        // record and the `/resume` come for free.
                        let _ = tx.send(StreamEvent::ToolNote(note.clone()));
                    }
                    // Forward the tool's live output to the UI as it is produced,
                    // so the running cell tails it (docs/tools/tool-streaming.md). The
                    // sink targets the front running call app-side; a tool that
                    // does not stream (read/write/edit) simply never calls it.
                    let mut on_output = |progress: ToolProgress<'_>| {
                        let event = match progress {
                            // Settled text appends, live rows replace the
                            // last ones (docs/tools/interactive-shell.md).
                            ToolProgress::Screen { settled, live } => StreamEvent::ToolScreen {
                                settled: settled.to_string(),
                                live: live.to_string(),
                            },
                            ToolProgress::Title(title) => StreamEvent::ToolTitle(title.to_string()),
                        };
                        let _ = tx.send(event);
                    };
                    // Timed around the executor alone, as codex times the spawn
                    // and the wait: the permission prompt and the hooks are not
                    // the call's runtime (docs/sessions/rollout-records.md).
                    let started = std::time::Instant::now();
                    let mut outcome = execute(call, &mut on_output);
                    let ran = outcome.run(started.elapsed());
                    if outcome.ok {
                        required.retain(|id| id != &call.id);
                    }
                    // What the executor knows of how the call ran — an image
                    // the older model made (docs/tools/imagegen.md) — goes on the
                    // cell's provenance row, after the approval's.
                    if let Some(note) = outcome.note.take() {
                        let _ = tx.send(StreamEvent::ToolNote(note));
                    }
                    // `PostToolUse` (docs/extensions/hooks.md): the call ran, so there is
                    // nothing left to refuse — only things to say. Whatever a
                    // hook adds goes onto the **model-facing** text via the
                    // outcome's existing two-text split, so the cell keeps
                    // showing the tool's own output while `context_output`
                    // carries what the model actually read (and a `/resume`
                    // replays it). It fires **only for a call that succeeded**
                    // — both references do (Claude Code routes failures to its
                    // separate `PostToolUseFailure` event, codex builds no
                    // payload at all), so a format-after-write hook written
                    // for either never runs here after a failed write. A
                    // backgrounded call has produced no output yet, so it too
                    // is left alone. A call that ran and failed takes the
                    // reference's separate `PostToolUseFailure`, with the
                    // same answers.
                    let post = match (&outcome.background, outcome.ok) {
                        (Some(_), _) => super::hooks::PostToolVerdict::default(),
                        (None, true) => hooks.post_tool_use(call, &outcome, cancel),
                        (None, false) => hooks.post_tool_use_failure(call, &outcome, cancel),
                    };
                    if let Some(note) = post.note {
                        let _ = tx.send(StreamEvent::ToolNote(note));
                    }
                    // The PreToolUse hook's context was promised before the
                    // call ran, so it folds whatever happened — a failure and
                    // a background launch included.
                    let added: Vec<String> = hook.context.into_iter().chain(post.context).collect();
                    if outcome.ok
                        && added.is_empty()
                        && call.name == super::send_message::SEND_MESSAGE_TOOL_NAME
                    {
                        last_word = Some(outcome.output.clone());
                        settled += 1;
                        // A list nothing has touched since an earlier turn
                        // counts as well, and the message brings it along.
                        open_tasks = outcome.tasks.as_ref().is_some_and(has_open);
                    }
                    if !added.is_empty() {
                        outcome.context = Some(format!(
                            "{}\n\n{}",
                            outcome.context_text(),
                            added.join("\n\n")
                        ));
                    }
                    // A backgrounded call resolves via its own event — the
                    // cell shows the fixed backgrounded row while the launch
                    // text still becomes the tool result the model reads
                    // (docs/tools/background.md). An outcome whose model-facing
                    // `context` differs from the displayed text (the ask
                    // tool's resolutions, `docs/tools/ask.md`) rides the two-text
                    // events instead — `ToolAnswered` green, `ToolRejected`
                    // red — so the recorded call keeps both.
                    match (&outcome.background, &outcome.context) {
                        (Some(id), _) => {
                            let _ = tx.send(StreamEvent::ToolBackgrounded {
                                id: id.clone(),
                                // What the model read — a hook's context
                                // included — since the record keeps this and
                                // the cell shows its fixed row either way.
                                output: outcome.context_text().to_string(),
                                run: ran,
                            });
                        }
                        (None, Some(context)) if outcome.ok => {
                            let _ = tx.send(StreamEvent::ToolAnswered {
                                display: outcome.output.clone(),
                                result: context.clone(),
                                // The call ran: a hook-amended `bash` whose
                                // output hit the byte cap still needs its `…`
                                // marker (docs/extensions/hooks.md).
                                truncated: outcome.truncated,
                                run: ran,
                            });
                        }
                        (None, Some(context)) => {
                            let _ = tx.send(StreamEvent::ToolRejected {
                                display: outcome.output.clone(),
                                result: context.clone(),
                                truncated: outcome.truncated,
                                run: ran,
                            });
                        }
                        (None, None) => {
                            let _ = tx.send(StreamEvent::ToolEnd {
                                output: outcome.output.clone(),
                                ok: outcome.ok,
                                truncated: outcome.truncated,
                                run: ran,
                            });
                        }
                    }
                    // The model reads the context text when the outcome split
                    // the two (it equals the display for every ordinary call).
                    results.push((call.id.clone(), outcome.context_text().to_string()));
                    if let Some(url) = outcome.image {
                        // The note names the picture's file: a `read`'s
                        // path, a generated image's saved file
                        // (`docs/tools/imagegen.md`) — the bytes the replay
                        // rebuilds on every later turn.
                        let note = attachment_note(&call.name, &call.arguments, &outcome.output);
                        attachments.push(ChatMessage::with_parts(
                            "user",
                            vec![ContentPart::text(note), ContentPart::image(url)],
                        ));
                    } else if outcome.image_withheld
                        && let Some((path, _)) =
                            crate::llm::imagegen::generated_image(&outcome.output)
                    {
                        // A picture kept back from a model that cannot see
                        // one: the note degraded exactly as the replay
                        // degrades it, so the next turn's request starts as
                        // this one did (docs/tools/imagegen.md).
                        let note = attachment_note(&call.name, &call.arguments, &outcome.output);
                        let line = super::backend::omitted_image_line(std::path::Path::new(&path));
                        attachments.push(ChatMessage::user(format!("{note}{line}")));
                    }
                }
                // The calls the ceiling refused: each shows as its own red
                // cell (a batch sibling that never got to run) and is answered
                // with the same text the model reads, so the stored message
                // list stays well-formed for a `/resume` or a continuation.
                for call in &refused_rest {
                    let _ = tx.send(tool_start_event(call, session_command));
                    // A plain ToolEnd: the cell text and the tool result are
                    // the same one line, so there is no second text for
                    // `ToolRejected` to carry (docs/config/settings.md).
                    let _ = tx.send(StreamEvent::ToolEnd {
                        output: TOOL_LIMIT_OUTPUT.to_string(),
                        ok: false,
                        truncated: false,
                        run: crate::stream::ToolRun::refused(
                            crate::stream::ToolErrorKind::ToolCallLimit,
                        ),
                    });
                }
                // A refused `agent` call never launched, so it has no cell —
                // only the answer the model needs.
                for call in refused {
                    results.push((call.id.clone(), TOOL_LIMIT_OUTPUT.to_string()));
                }
                // Results append in the model's original call order. An
                // unexecuted call — a cancel landed first — is answered so the
                // stored list stays well-formed for a continuation, and in the
                // words its cell shows (`Interrupted by user`), so a stopped
                // subagent's continuation reads what its session view shows
                // (docs/input/interrupt.md).
                for call in &calls {
                    let output = results.iter().find(|(id, _)| id == &call.id).map_or_else(
                        || crate::app::INTERRUPT_TOOL_OUTPUT.to_string(),
                        |(_, out)| out.clone(),
                    );
                    messages.push(ChatMessage::tool_result(&call.id, output));
                }
                messages.append(&mut attachments);
                if settled < calls.len() || (kept_tasks && open_tasks) {
                    last_word = None;
                }
                // A cancel that landed during a tool run reaps us here rather
                // than spending another round that would just return Cancelled.
                if cancelled_mid_tools || cancel.is_cancelled() {
                    return;
                }
                // A skill the turn opened on did not load, whether a hook
                // refused it or its file could not be read. The call is
                // answered, so a later turn reads why there.
                if let Some(failed) = calls.iter().find(|call| required.contains(&call.id)) {
                    let why = results
                        .iter()
                        .find(|(id, _)| id == &failed.id)
                        .map_or("", |(_, answer)| answer.as_str());
                    let message = crate::skills::unloaded_skill_error(
                        &summarize_call(&failed.name, &failed.arguments),
                        why,
                    );
                    send_hook_report(tx, hooks.stop_failure("unknown", &message, cancel));
                    let _ = tx.send(StreamEvent::Error(message));
                    return;
                }
                // The ceiling clamped this round: what fitted has run and
                // every call is answered, so end the turn here rather than
                // asking for a round whose budget is already spent.
                if !refused.is_empty() {
                    let message = limit_error(max_tool_calls);
                    send_hook_report(tx, hooks.stop_failure("unknown", &message, cancel));
                    let _ = tx.send(StreamEvent::Error(message));
                    return;
                }
                // Every call cut off: the round made no progress, and the
                // results already told the model why — so it spends a
                // continuation without asking again, and a model that keeps
                // writing calls too long for the cap ends the turn on the
                // error saying so instead of looping (docs/llm/unfinished-replies.md).
                if all_cut
                    && !spend_continuation(
                        &Unfinished::CutOff,
                        &mut unfinished_rounds,
                        tx,
                        cancel,
                        hooks,
                    )
                {
                    return;
                }
            }
        }
    }
}

/// Refuse `call` on its `PreToolUse` hook's block, and hand back what the
/// model reads. The permission gate's own rejection event, reused whole —
/// red cell, model-facing text on `context_output`, and a `/resume` that
/// replays both — with whatever else the hook said kept rather than dropped:
/// its note (a sibling handler's warning, a `systemMessage`) on the cell's
/// dim row, and its context after the refusal. The cell names the hook's
/// `hooks.json` from `home`, the sink's [`HookSink::home`] (`docs/extensions/hooks.md`
/// *What the user sees*).
fn refuse_by_hook(
    tx: &UnboundedSender<StreamEvent>,
    call: &ToolCallRequest,
    session_command: &dyn Fn(&str) -> Option<String>,
    block: &crate::hooks::HookBlock,
    hook: &super::hooks::PreToolVerdict,
    home: Option<&std::path::Path>,
) -> String {
    let (display, mut result) = hook_block_texts(HookEvent::PreToolUse.name(), block, home);
    if let Some(context) = &hook.context {
        result.push_str("\n\n");
        result.push_str(context);
    }
    let _ = tx.send(tool_start_event(call, session_command));
    if let Some(note) = &hook.note {
        let _ = tx.send(StreamEvent::ToolNote(note.clone()));
    }
    let _ = tx.send(StreamEvent::ToolRejected {
        display,
        result: result.clone(),
        // A refusal: nothing ran, so no capped output.
        truncated: false,
        run: crate::stream::ToolRun::refused(crate::stream::ToolErrorKind::HookBlocked),
    });
    result
}

/// A round's `toolcall`s unwrapped into the calls they name
/// (`docs/tools/tool-search.md`), with the ids of those that were. Each goes
/// back to the model in `assistant` as its canonical wrapper, the form its
/// replay rebuilds, so the next request's prefix is the replay's. One that
/// can't be unwrapped stays a `toolcall`, answered with why in its turn.
fn unwrap_tool_calls(
    calls: Vec<ToolCallRequest>,
    assistant: &mut ChatMessage,
) -> (Vec<ToolCallRequest>, Vec<String>) {
    let mut wrapped = Vec::new();
    let calls = calls
        .into_iter()
        .map(|call| {
            if call.name != TOOL_CALL_TOOL_NAME {
                return call;
            }
            let Ok(inner) = unwrap_tool_call(&call) else {
                return call;
            };
            if let Some(sent) = assistant
                .tool_calls
                .iter_mut()
                .find(|sent| sent.id == call.id)
            {
                sent.function.arguments = wrap_tool_call(&inner.name, &inner.arguments).into();
            }
            wrapped.push(inner.id.clone());
            inner
        })
        .collect();
    (calls, wrapped)
}

/// The `ToolStart` announcing `call`: the display name, the one-line header
/// summary, the model's own `description` when it gave one — and the
/// **verbatim arguments**, which is what lets the recorded call replay
/// losslessly next turn instead of being rebuilt from the summary
/// (`docs/context/context.md`).
pub(crate) fn tool_start_event(
    call: &ToolCallRequest,
    session_command: &dyn Fn(&str) -> Option<String>,
) -> StreamEvent {
    StreamEvent::ToolStart {
        name: display_name(&call.name),
        args: summarize_call_naming(&call.name, &call.arguments, session_command),
        detail: super::tools::call_description(&call.name, &call.arguments),
        arguments: Some(call.arguments.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::hooks::{HookSink, NoHooks, PostToolVerdict, PreToolVerdict};
    use super::*;
    use crate::llm::ToolCallSpec;
    use std::cell::RefCell;
    use tokio::sync::mpsc::unbounded_channel;

    /// The session lookup of a loop that knows no sessions: every
    /// `bash_session` header keeps its id.
    fn no_sessions(_: &str) -> Option<String> {
        None
    }

    fn no_precheck(_: &ToolCallRequest) -> Option<String> {
        None
    }

    fn call(id: &str, name: &str, args: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: id.to_string(),
            name: name.to_string(),
            arguments: args.to_string(),
        }
    }

    /// An assistant message echoing the given tool calls (as the real round builds).
    fn assistant_with(calls: &[ToolCallRequest]) -> ChatMessage {
        ChatMessage::assistant_tool_calls(
            "",
            calls
                .iter()
                .map(|c| ToolCallSpec::function(&c.id, &c.name, &c.arguments))
                .collect(),
        )
    }

    fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<StreamEvent>) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            out.push(ev);
        }
        out
    }

    /// `events` with the resolving events' measured durations taken out — a
    /// clock reading no exact comparison can predict. What a call's run says
    /// otherwise (its exit code, its failure kind) is still compared
    /// (`docs/sessions/rollout-records.md`).
    fn unclocked(events: Vec<StreamEvent>) -> Vec<StreamEvent> {
        events
            .into_iter()
            .map(|mut event| {
                if let StreamEvent::ToolEnd { run, .. }
                | StreamEvent::ToolAnswered { run, .. }
                | StreamEvent::ToolRejected { run, .. }
                | StreamEvent::ToolBackgrounded { run, .. } = &mut event
                {
                    run.duration_ms = None;
                }
                event
            })
            .collect()
    }

    /// The round a fake model ends its turn with: a real, if short, answer.
    /// An *empty* `Complete` is a round the loop continues rather than an
    /// answer (docs/llm/unfinished-replies.md), so a fixture that means "the
    /// model answered" has to say something.
    fn answered() -> RoundOutcome {
        RoundOutcome::Complete {
            text: "Done.".to_string(),
        }
    }

    fn skill_fixture(root: &std::path::Path) -> crate::skills::SkillRegistry {
        for name in ["alpha", "beta"] {
            let dir = root.join(name);
            std::fs::create_dir(&dir).expect("skill directory");
            std::fs::write(
                dir.join("SKILL.md"),
                format!("---\ndescription: {name} skill\n---\n\n{name} instructions\n"),
            )
            .expect("skill file");
        }
        let (skills, errors) = super::super::skill::discover_skills(&[root.to_path_buf()]);
        assert!(errors.is_empty(), "{errors:?}");
        crate::skills::SkillRegistry::new(skills)
    }

    // ===== a round that compacted (docs/context/background-compaction.md) =====

    #[test]
    fn a_compacted_round_replaces_the_list_and_asks_again() {
        // At its ceiling the turn swaps a summary in before its request goes
        // out: the round reports the list to continue with, and the loop
        // asks again with it, the same turn going on.
        let (tx, mut rx) = unbounded_channel();
        let mut messages = vec![
            ChatMessage::user("port the module"),
            ChatMessage::new("assistant", "reading every file"),
        ];
        let compacted = vec![ChatMessage::user("port the module\n\nthe summary")];
        let mut seen: Vec<Vec<ChatMessage>> = Vec::new();
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |msgs| {
                seen.push(msgs.to_vec());
                if seen.len() == 1 {
                    RoundOutcome::Compacted(compacted.clone())
                } else {
                    answered()
                }
            },
            |_, _| ToolOutcome::ok(""),
            Vec::new,
            |_, _| Vec::new(),
            |_, _| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        assert_eq!(seen.len(), 2, "the round is asked again: {seen:?}");
        assert_eq!(seen[1], compacted, "on the compacted list");
        assert_eq!(messages, compacted, "which the turn keeps");
        assert!(
            matches!(drain(&mut rx).last(), Some(StreamEvent::StreamDone)),
            "and the turn ends as usual"
        );
    }

    // ===== a call through `toolcall` (docs/tools/tool-search.md) =====

    /// A `toolcall` as a model writes one, spaced and keyed its own way.
    const WRAPPED: &str = r#"{"name": "mcp__github__get_issue", "arguments": {"id": "7"}}"#;

    /// What one turn through [`through_toolcall`] saw.
    struct Turn {
        events: Vec<StreamEvent>,
        /// `(id, name, arguments)` of each call the executor ran.
        executed: Vec<(String, String, String)>,
        /// `(name, arguments)` of each call the gate was asked about.
        gated: Vec<(String, String)>,
        /// `(name, arguments)` of each call the `PreToolUse` hook saw.
        hooked: Vec<(String, String)>,
        messages: Vec<ChatMessage>,
    }

    /// One turn whose first round makes `calls`, every call `precheck` lets
    /// through allowed and answered `issue 7`.
    fn through_toolcall(
        calls: Vec<ToolCallRequest>,
        precheck: impl FnMut(&ToolCallRequest) -> Option<String>,
    ) -> Turn {
        let (tx, mut rx) = unbounded_channel();
        let mut messages = vec![ChatMessage::user("go")];
        let mut rounds = vec![calls].into_iter();
        let executed = RefCell::new(Vec::new());
        let gated = RefCell::new(Vec::new());
        let hooks = FakeHooks::default();
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_| match rounds.next() {
                Some(calls) => RoundOutcome::ToolCalls {
                    assistant: assistant_with(&calls),
                    calls,
                    cut_off: false,
                },
                None => answered(),
            },
            |call, _| {
                executed.borrow_mut().push((
                    call.id.clone(),
                    call.name.clone(),
                    call.arguments.clone(),
                ));
                ToolOutcome::ok("issue 7")
            },
            Vec::new,
            |_, _| Vec::new(),
            |call, _| {
                gated
                    .borrow_mut()
                    .push((call.name.clone(), call.arguments.clone()));
                Approval::Allow
            },
            &hooks,
            &no_sessions,
            precheck,
        );
        Turn {
            events: drain(&mut rx),
            executed: executed.into_inner(),
            gated: gated.into_inner(),
            hooked: hooks.seen(),
            messages,
        }
    }

    #[test]
    fn a_toolcall_is_hooked_gated_and_run_as_the_call_it_wraps() {
        let Turn {
            events,
            executed,
            gated,
            hooked,
            ..
        } = through_toolcall(vec![call("c1", TOOL_CALL_TOOL_NAME, WRAPPED)], no_precheck);
        let inner = (
            "mcp__github__get_issue".to_string(),
            r#"{"id":"7"}"#.to_string(),
        );
        assert_eq!(
            executed,
            [("c1".to_string(), inner.0.clone(), inner.1.clone())]
        );
        assert_eq!(gated, std::slice::from_ref(&inner));
        assert_eq!(hooked, std::slice::from_ref(&inner));
        assert!(
            events.contains(&StreamEvent::RoundCalls(vec![RoundCall {
                id: "c1".to_string(),
                name: inner.0.clone(),
                arguments: inner.1.clone(),
                via_toolcall: true,
            }])),
            "{events:?}"
        );
        assert!(
            events.iter().any(
                |event| matches!(event, StreamEvent::ToolStart { name, .. } if *name == display_name(&inner.0))
            ),
            "the cell is the wrapped call's: {events:?}"
        );
    }

    #[test]
    fn a_toolcall_goes_back_to_the_model_in_the_wrapper_its_replay_rebuilds() {
        let Turn { messages, .. } =
            through_toolcall(vec![call("c1", TOOL_CALL_TOOL_NAME, WRAPPED)], no_precheck);
        let round = messages
            .iter()
            .find(|message| !message.tool_calls.is_empty())
            .expect("the round's assistant message");
        let sent = &round.tool_calls[0].function;
        assert_eq!(sent.name, TOOL_CALL_TOOL_NAME);
        assert_eq!(
            sent.arguments.as_str(),
            wrap_tool_call("mcp__github__get_issue", r#"{"id":"7"}"#)
        );
    }

    #[test]
    fn a_toolcall_that_names_no_tool_is_answered_without_running() {
        let wrapper = r#"{"arguments": {}}"#;
        let Turn {
            events,
            executed,
            gated,
            hooked,
            messages,
        } = through_toolcall(vec![call("c1", TOOL_CALL_TOOL_NAME, wrapper)], no_precheck);
        assert!(executed.is_empty() && gated.is_empty() && hooked.is_empty());
        assert!(
            events.contains(&StreamEvent::RoundCalls(vec![RoundCall {
                id: "c1".to_string(),
                name: TOOL_CALL_TOOL_NAME.to_string(),
                arguments: wrapper.to_string(),
                via_toolcall: false,
            }])),
            "{events:?}"
        );
        let refusal = events
            .iter()
            .find_map(|event| match event {
                StreamEvent::ToolEnd {
                    output, ok: false, ..
                } => Some(output.clone()),
                _ => None,
            })
            .expect("a red cell");
        assert!(refusal.contains("name"), "{refusal}");
        assert!(
            messages.iter().any(|message| {
                message.tool_call_id.as_deref() == Some("c1")
                    && matches!(&message.content,
                        crate::llm::MessageContent::Text(text) if text.as_str() == refusal)
            }),
            "the model reads why: {messages:?}"
        );
    }

    /// A call the backend can tell won't run — a deferred tool called
    /// without an argument its schema requires, or a name on offer nowhere —
    /// is answered by `precheck`, which sees it unwrapped, before any hook or
    /// gate is asked about it: nothing to hook, gate or run
    /// (docs/tools/tool-search.md *Permissions, hooks and the record*).
    #[test]
    fn a_call_the_precheck_answers_is_neither_hooked_gated_nor_run() {
        let answer = "Missing required argument for mcp__github__get_issue: id.";
        let guessed = r#"{"name": "mcp__github__get_issue", "arguments": {}}"#;
        let prechecked = RefCell::new(Vec::new());
        let Turn {
            events,
            executed,
            gated,
            hooked,
            messages,
        } = through_toolcall(
            vec![
                call("c1", TOOL_CALL_TOOL_NAME, guessed),
                call("c2", TOOL_CALL_TOOL_NAME, WRAPPED),
            ],
            |call| {
                prechecked
                    .borrow_mut()
                    .push((call.name.clone(), call.arguments.clone()));
                (call.arguments == "{}").then(|| answer.to_string())
            },
        );
        let ran = (
            "mcp__github__get_issue".to_string(),
            r#"{"id":"7"}"#.to_string(),
        );
        assert_eq!(
            prechecked.into_inner(),
            [
                ("mcp__github__get_issue".to_string(), "{}".to_string()),
                ran.clone()
            ],
            "both calls, unwrapped"
        );
        assert_eq!(hooked, std::slice::from_ref(&ran), "only the other one");
        assert_eq!(gated, std::slice::from_ref(&ran));
        assert_eq!(executed, [("c2".to_string(), ran.0.clone(), ran.1.clone())]);
        assert!(
            events.iter().any(|event| matches!(event,
            StreamEvent::ToolEnd { output, ok: false, run, .. }
                if output == answer
                    && *run == crate::stream::ToolRun::refused(
                        crate::stream::ToolErrorKind::ToolError,
                    ))),
            "a red cell saying why: {events:?}"
        );
        assert!(
            messages.iter().any(|message| {
                message.tool_call_id.as_deref() == Some("c1")
                    && matches!(&message.content,
                        crate::llm::MessageContent::Text(text) if text.as_str() == answer)
            }),
            "the model reads it: {messages:?}"
        );
    }

    // ===== how a call ran (docs/sessions/rollout-records.md) =====

    /// One round of `calls` against `execute` and `approve`, under a
    /// `max_tool_calls` ceiling, then the model's answer: the events it sent.
    fn ran(
        calls: Vec<ToolCallRequest>,
        max_tool_calls: usize,
        execute: impl FnMut(&ToolCallRequest, &mut dyn FnMut(ToolProgress<'_>)) -> ToolOutcome,
        approve: impl FnMut(&ToolCallRequest, bool) -> Approval,
    ) -> Vec<StreamEvent> {
        let (tx, mut rx) = unbounded_channel();
        let mut messages = vec![ChatMessage::user("go")];
        let mut rounds = vec![calls].into_iter();
        run_agent(
            &tx,
            &CancelToken::new(),
            max_tool_calls,
            &mut messages,
            |_| match rounds.next() {
                Some(calls) => RoundOutcome::ToolCalls {
                    assistant: assistant_with(&calls),
                    calls,
                    cut_off: false,
                },
                None => answered(),
            },
            execute,
            Vec::new,
            |_, _| Vec::new(),
            approve,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        drain(&mut rx)
    }

    /// The `run` every resolving event carried, in order.
    fn runs(events: &[StreamEvent]) -> Vec<crate::stream::ToolRun> {
        events
            .iter()
            .filter_map(|event| match event {
                StreamEvent::ToolEnd { run, .. }
                | StreamEvent::ToolAnswered { run, .. }
                | StreamEvent::ToolRejected { run, .. }
                | StreamEvent::ToolBackgrounded { run, .. } => Some(*run),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_call_that_ran_carries_its_exit_code_and_how_long_it_ran() {
        let events = ran(
            vec![call("a", "bash", r#"{"command":"cargo test"}"#)],
            MAX_TOOL_ITERATIONS,
            |_, _| {
                std::thread::sleep(std::time::Duration::from_millis(30));
                ToolOutcome::error("Exit code: 101\nFAILED").with_exit_code(101)
            },
            |_, _| Approval::Allow,
        );
        let [run] = runs(&events)[..] else {
            panic!("one resolution: {events:?}");
        };
        assert_eq!(run.exit_code, Some(101));
        // A failure nothing more specific explains is the tool's own.
        assert_eq!(
            run.error_kind,
            Some(crate::stream::ToolErrorKind::ToolError)
        );
        assert!(run.duration_ms.is_some_and(|ms| ms >= 30), "{run:?}");
    }

    #[test]
    fn a_call_that_succeeded_names_no_failure() {
        let events = ran(
            vec![call("a", "bash", r#"{"command":"true"}"#)],
            MAX_TOOL_ITERATIONS,
            |_, _| ToolOutcome::ok("Exit code: 0").with_exit_code(0),
            |_, _| Approval::Allow,
        );
        let [run] = runs(&events)[..] else {
            panic!("one resolution: {events:?}");
        };
        assert_eq!(run.exit_code, Some(0));
        assert_eq!(run.error_kind, None);
        assert!(run.duration_ms.is_some(), "it ran: {run:?}");
    }

    #[test]
    fn an_outcome_that_names_its_failure_keeps_it() {
        // The executor knows a timeout from any other failure.
        let events = ran(
            vec![call("a", "bash", r#"{"command":"sleep 9"}"#)],
            MAX_TOOL_ITERATIONS,
            |_, _| {
                ToolOutcome::error("command timed out")
                    .with_error_kind(crate::stream::ToolErrorKind::TimedOut)
            },
            |_, _| Approval::Allow,
        );
        assert_eq!(
            runs(&events)[0].error_kind,
            Some(crate::stream::ToolErrorKind::TimedOut)
        );
    }

    #[test]
    fn a_call_whose_two_texts_differ_still_says_how_it_ran() {
        // A `write`'s numbered cell and the model's one-line ack resolve as
        // `ToolAnswered`; the facts ride it the same way.
        let events = ran(
            vec![call("a", "write", r#"{"path":"a.py","content":"x"}"#)],
            MAX_TOOL_ITERATIONS,
            |_, _| ToolOutcome::ok("Wrote 1 line to a.py").with_context("File created"),
            |_, _| Approval::Allow,
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolAnswered { .. })),
            "{events:?}"
        );
        let [run] = runs(&events)[..] else {
            panic!("one resolution: {events:?}");
        };
        assert_eq!((run.exit_code, run.error_kind), (None, None));
        assert!(run.duration_ms.is_some(), "{run:?}");
    }

    #[test]
    fn a_call_handed_to_the_background_is_timed_to_the_handoff() {
        let events = ran(
            vec![call("a", "bash", r#"{"command":"npm run dev","wait":0}"#)],
            MAX_TOOL_ITERATIONS,
            |_, _| ToolOutcome::backgrounded("b1", "Running in the background"),
            |_, _| Approval::Allow,
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolBackgrounded { .. })),
            "{events:?}"
        );
        let [run] = runs(&events)[..] else {
            panic!("one resolution: {events:?}");
        };
        assert_eq!(run.exit_code, None, "still running");
        assert_eq!(run.error_kind, None);
        assert!(run.duration_ms.is_some(), "{run:?}");
    }

    #[test]
    fn a_refused_call_says_who_refused_it_and_never_ran() {
        let executed = RefCell::new(false);
        let events = ran(
            vec![call("a", "bash", r#"{"command":"rm -rf build"}"#)],
            MAX_TOOL_ITERATIONS,
            |_, _| {
                *executed.borrow_mut() = true;
                ToolOutcome::ok("")
            },
            |_, _| Approval::Reject {
                display: "Denied by auto mode classifier".into(),
                result: "denied".into(),
                kind: crate::stream::ToolErrorKind::ClassifierDenied,
            },
        );
        assert!(!*executed.borrow(), "a refused call never runs");
        assert_eq!(
            runs(&events),
            vec![crate::stream::ToolRun::refused(
                crate::stream::ToolErrorKind::ClassifierDenied
            )]
        );
    }

    #[test]
    fn a_call_over_the_ceiling_is_refused_by_the_limit() {
        let events = ran(
            vec![
                call("a", "bash", r#"{"command":"one"}"#),
                call("b", "bash", r#"{"command":"two"}"#),
            ],
            1,
            |_, _| ToolOutcome::ok("Exit code: 0").with_exit_code(0),
            |_, _| Approval::Allow,
        );
        let runs = runs(&events);
        assert_eq!(runs.len(), 2, "{events:?}");
        assert_eq!(runs[0].exit_code, Some(0), "the first one ran");
        assert_eq!(
            runs[1],
            crate::stream::ToolRun::refused(crate::stream::ToolErrorKind::ToolCallLimit)
        );
    }

    #[test]
    fn a_hook_block_says_a_hook_refused_the_call() {
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                blocked: Some(crate::hooks::HookBlock {
                    reason: "no destructive deletes".into(),
                    hook: Some("./guard.sh".into()),
                }),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (events, _) = round_with_hooks(&hooks);
        assert_eq!(
            runs(&events),
            vec![crate::stream::ToolRun::refused(
                crate::stream::ToolErrorKind::HookBlocked
            )]
        );
    }

    // ===== the run's reply budget: --max-turns (docs/cli/headless.md) =====

    #[test]
    fn a_budget_without_a_limit_never_refuses() {
        let budget = RoundBudget::new(None);
        for _ in 0..1_000 {
            assert!(budget.take());
        }
        assert_eq!(budget.used(), 1_000);
        assert!(!budget.spent());
    }

    #[test]
    fn a_budget_refuses_the_reply_past_its_limit_and_says_so_once_spent() {
        let budget = RoundBudget::new(std::num::NonZeroUsize::new(2));
        assert!(budget.take());
        // Clones share it: the prompt's turn and every follow-up count
        // against one budget.
        assert!(budget.clone().take());
        assert!(
            !budget.spent(),
            "the limit was reached, nothing refused yet"
        );
        assert!(!budget.take());
        assert!(budget.spent());
        assert_eq!(budget.used(), 2, "a refused reply is never counted");
        assert_eq!(
            budget.limit_message(),
            "Stopped after 2 model replies — the run's --max-turns limit"
        );
    }

    #[test]
    fn a_round_the_budget_refuses_ends_the_turn_on_its_message() {
        let (tx, mut rx) = unbounded_channel();
        let mut messages = vec![ChatMessage::user("go")];
        let mut asked = 0;
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_| {
                asked += 1;
                RoundOutcome::Limit("Stopped after 1 model reply".to_string())
            },
            |_, _| ToolOutcome::ok(String::new()),
            Vec::new,
            |_, _| Vec::new(),
            |_, _| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        assert_eq!(asked, 1);
        let events = drain(&mut rx);
        assert!(
            matches!(events.as_slice(), [StreamEvent::Error(message)] if message == "Stopped after 1 model reply"),
            "{events:?}"
        );
    }

    fn skill_rounds(
        registry: &crate::skills::SkillRegistry,
        messages: &mut Vec<ChatMessage>,
        rounds: Vec<Vec<ToolCallRequest>>,
        hooks: &dyn HookSink,
    ) -> Vec<StreamEvent> {
        let (tx, mut rx) = unbounded_channel();
        let mut rounds = rounds.into_iter();
        let mut loaded = super::super::skill::LoadedSkills::from_messages(registry, messages, None);
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            messages,
            |_| match rounds.next() {
                Some(calls) => RoundOutcome::ToolCalls {
                    assistant: assistant_with(&calls),
                    calls,
                    cut_off: false,
                },
                None => answered(),
            },
            |call, _| super::super::skill::run_skill_tool(registry, &mut loaded, call),
            Vec::new,
            |_, _| Vec::new(),
            |_, _| Approval::Allow,
            hooks,
            &no_sessions,
            no_precheck,
        );
        drain(&mut rx)
    }

    fn skill_results(messages: &[ChatMessage]) -> Vec<(&str, &str)> {
        messages
            .iter()
            .filter_map(|message| match (&message.role[..], &message.content) {
                ("tool", crate::llm::MessageContent::Text(text)) => Some((
                    message.tool_call_id.as_deref().expect("call id"),
                    text.as_str(),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn repeated_skill_calls_load_one_body_across_batches_rounds_and_continuations() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let registry = skill_fixture(tmp.path());
        let mut messages = vec![ChatMessage::user("use alpha")];
        let events = skill_rounds(
            &registry,
            &mut messages,
            vec![
                vec![
                    call("first", "skill", r#"{"name":"alpha"}"#),
                    call("same-batch", "skill", r#"{"name":"alpha"}"#),
                ],
                vec![call("next-round", "skill", r#"{"name":"alpha"}"#)],
            ],
            &NoHooks,
        );
        let results = skill_results(&messages);
        assert!(results[0].1.contains("alpha instructions"));
        for (id, result) in &results[1..] {
            assert!(result.contains("already loaded"), "{id}: {result}");
            assert!(!result.contains("alpha instructions"), "{id}: {result}");
        }
        assert_eq!(
            results.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec!["first", "same-batch", "next-round"],
            "duplicate calls still receive their own native results"
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, StreamEvent::ToolAnswered { result, .. } if result.contains("alpha instructions")))
                .count(),
            1,
            "the full body enters the recorded context exactly once"
        );
        assert!(!events.iter().any(|event| matches!(
            event,
            StreamEvent::ToolRejected { .. } | StreamEvent::ToolEnd { ok: false, .. }
        )));

        messages.push(ChatMessage::user("use alpha again"));
        skill_rounds(
            &registry,
            &mut messages,
            vec![vec![call("continued", "skill", r#"{"name":"alpha"}"#)]],
            &NoHooks,
        );
        let results = skill_results(&messages);
        let (id, result) = results.last().expect("continuation result");
        assert_eq!(*id, "continued");
        assert!(result.contains("already loaded"), "{result}");
        assert!(!result.contains("alpha instructions"), "{result}");
    }

    #[test]
    fn skill_continuation_tracks_the_body_a_hook_loaded_not_the_requested_name() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let registry = skill_fixture(tmp.path());
        let mut messages = vec![ChatMessage::user("use alpha")];
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                updated_input: Some(r#"{"name":"beta"}"#.to_string()),
                ..PreToolVerdict::default()
            },
            post: PostToolVerdict {
                context: Some("Keep following the loaded instructions.".to_string()),
                ..PostToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let events = skill_rounds(
            &registry,
            &mut messages,
            vec![vec![call("rewritten", "skill", r#"{"name":"alpha"}"#)]],
            &hooks,
        );
        // Stored subagent conversations retain the original assistant call,
        // while the tool result belongs to the hook's replacement skill.
        assert_eq!(
            messages[1].tool_calls[0].function.arguments,
            r#"{"name":"alpha"}"#
        );
        assert!(events.iter().any(|event| matches!(
            event,
            StreamEvent::ToolAnswered { display, result, .. }
                if display == crate::skills::SKILL_LOADED_DISPLAY
                    && result.contains("beta instructions")
                    && result.contains("Keep following the loaded instructions.")
        )));

        messages.push(ChatMessage::user("use both skills"));
        skill_rounds(
            &registry,
            &mut messages,
            vec![vec![
                call("alpha", "skill", r#"{"name":"alpha"}"#),
                call("beta", "skill", r#"{"name":"beta"}"#),
            ]],
            &NoHooks,
        );
        let results = skill_results(&messages);
        assert!(results[1].1.contains("alpha instructions"), "{results:?}");
        assert!(results[2].1.contains("already loaded"), "{results:?}");
        assert!(!results[2].1.contains("beta instructions"), "{results:?}");
    }

    #[test]
    fn a_plain_answer_finishes_with_stream_done_and_no_tools() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("hi")],
            |_msgs| answered(),
            |_call, _sink| panic!("no tools should run"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        assert_eq!(drain(&mut rx), vec![StreamEvent::StreamDone]);
    }

    /// Drive one turn whose rounds come back as `script`, in order, and hand
    /// back the events, the message list the rounds built, and how many
    /// rounds ran. Every call runs and succeeds.
    fn scripted_turn(
        script: Vec<RoundOutcome>,
        hooks: &dyn HookSink,
    ) -> (Vec<StreamEvent>, Vec<ChatMessage>, usize) {
        let (tx, mut rx) = unbounded_channel();
        let script = RefCell::new(std::collections::VecDeque::from(script));
        let ran = RefCell::new(0usize);
        let mut messages = vec![ChatMessage::user("look at the model")];
        // A list with one task on it, for a script that keeps one.
        let tasks = crate::tasks::TaskRegistry::new();
        let task = r#"{"subject":"Publish","description":"2.1.0"}"#;
        tasks.run_tool("taskcreate", task).0.expect("a task");
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                *ran.borrow_mut() += 1;
                script
                    .borrow_mut()
                    .pop_front()
                    .expect("the loop asked for a round past the script's end")
            },
            |c, _sink| {
                let done = ToolOutcome::ok(format!("ran {}", c.arguments));
                if crate::tasks::is_task_tool(&c.name) {
                    let (answer, list) = tasks.run_tool(&c.name, &c.arguments);
                    answer.expect("a task tool's own arguments");
                    return done.with_tasks(list);
                }
                // As the backend has a message say what is still to be done.
                if c.name == SEND {
                    return done.with_tasks(tasks.snapshot());
                }
                done
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            hooks,
            &no_sessions,
            no_precheck,
        );
        (drain(&mut rx), messages, ran.into_inner())
    }

    /// The messages as `(role, text)` pairs, a tool-call message by its role.
    fn roles_and_texts(messages: &[ChatMessage]) -> Vec<(String, String)> {
        messages
            .iter()
            .map(|m| (m.role.clone(), text_of(m)))
            .collect()
    }

    fn notes(events: &[StreamEvent]) -> Vec<(&str, &str)> {
        events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::HookNote { label, text, .. } => Some((label.as_str(), text.as_str())),
                _ => None,
            })
            .collect()
    }

    fn reply(text: &str) -> RoundOutcome {
        RoundOutcome::Complete {
            text: text.to_string(),
        }
    }

    fn cut_off(text: &str) -> RoundOutcome {
        RoundOutcome::CutOff {
            text: text.to_string(),
            call: None,
        }
    }

    /// A round the output cap stopped while it requested `calls` — the last
    /// of them, on a wire that keeps a cut call, half a JSON object.
    fn cut_round(calls: Vec<ToolCallRequest>) -> RoundOutcome {
        RoundOutcome::ToolCalls {
            assistant: assistant_with(&calls),
            calls,
            cut_off: true,
        }
    }

    /// Every `ToolRejected` a turn sent: its cell line, the text the model
    /// read, and the rollout's error kind.
    fn rejections(
        events: &[StreamEvent],
    ) -> Vec<(String, String, Option<crate::stream::ToolErrorKind>)> {
        events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ToolRejected {
                    display,
                    result,
                    run,
                    ..
                } => Some((display.clone(), result.clone(), run.error_kind)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_call_the_output_cap_cut_off_is_answered_and_never_run() {
        // Chat Completions and Anthropic keep a call the cap cut off, its
        // arguments half a JSON object. It used to run and fail on `EOF while
        // parsing a string`, which said neither that the reply was cut off nor
        // that nothing was written (docs/llm/unfinished-replies.md).
        let truncated = r#"{"file_path":"/tmp/a.py","content":"print("#;
        let (events, messages, ran) = scripted_turn(
            vec![
                cut_round(vec![call("c1", "write", truncated)]),
                reply("Done."),
            ],
            &NoHooks,
        );
        assert_eq!(ran, 2, "the turn goes on");
        assert_eq!(
            rejections(&events),
            vec![(
                CUT_CALL_DISPLAY.to_string(),
                cut_call_result("write"),
                Some(crate::stream::ToolErrorKind::CutOff)
            )]
        );
        assert!(
            !messages.iter().any(|m| text_of(m).starts_with("ran ")),
            "the cut call never reached the executor: {messages:?}"
        );
        assert!(
            messages
                .iter()
                .any(|m| m.role == "tool" && text_of(m) == cut_call_result("write")),
            "the model reads it as the call's result: {messages:?}"
        );
        assert!(matches!(events.last(), Some(StreamEvent::StreamDone)));
    }

    #[test]
    fn a_whole_call_in_a_round_the_cap_cut_off_still_runs() {
        let calls = vec![
            call("c1", "read", r#"{"file_path":"a.rs"}"#),
            call("c2", "write", r#"{"file_path":"b.rs","content":"fn"#),
        ];
        let (events, messages, _) = scripted_turn(vec![cut_round(calls), reply("Done.")], &NoHooks);
        assert!(
            messages
                .iter()
                .any(|m| m.role == "tool" && text_of(m) == r#"ran {"file_path":"a.rs"}"#),
            "{messages:?}"
        );
        assert_eq!(rejections(&events).len(), 1, "only the cut call");
    }

    #[test]
    fn rounds_of_nothing_but_cut_calls_give_up_as_max_output_tokens() {
        // A model that keeps writing a call too long for the cap makes no
        // progress, so its rounds count as unfinished, like a reply cut off
        // mid-sentence — three in a row end the turn on the error saying so,
        // where they used to loop for as long as the model kept trying.
        let hooks = FakeHooks::default();
        let truncated = r#"{"file_path":"a.py","content":"x"#;
        let script = (0..=MAX_CONTINUATIONS)
            .map(|n| cut_round(vec![call(&format!("c{n}"), "write", truncated)]))
            .collect();
        let (events, _, ran) = scripted_turn(script, &hooks);
        assert_eq!(ran, MAX_CONTINUATIONS + 1);
        let message = unfinished_error(&Unfinished::CutOff);
        assert!(
            matches!(events.last(), Some(StreamEvent::Error(m)) if *m == message),
            "{events:?}"
        );
        assert_eq!(
            hooks.stop_failures(),
            vec![("max_output_tokens".to_string(), message)]
        );
    }

    #[test]
    fn a_reply_cut_off_while_writing_a_call_says_the_call_never_ran() {
        // The Responses API drops a call the cap cut off, so the round is a
        // cut-off reply — and "continue directly from where it stopped" read,
        // to a model halfway through a file, as "paste the rest" in the reply
        // (docs/llm/unfinished-replies.md).
        let (events, messages, _) = scripted_turn(
            vec![
                RoundOutcome::CutOff {
                    text: String::new(),
                    call: Some("write".to_string()),
                },
                reply("Done."),
            ],
            &NoHooks,
        );
        let note = cut_call_note("write");
        assert_eq!(notes(&events), vec![(CUT_CALL_LABEL, note.as_str())]);
        assert!(
            messages
                .iter()
                .any(|m| m.role == "user" && text_of(m) == note),
            "{messages:?}"
        );
        assert!(note.contains("`write`"), "{note}");
    }

    fn mcp_round() -> RoundOutcome {
        let calls = vec![call("c1", "mcp__devtools__list_pages", "{}")];
        RoundOutcome::ToolCalls {
            assistant: assistant_with(&calls),
            calls,
            cut_off: false,
        }
    }

    #[test]
    fn an_empty_reply_is_answered_with_a_continuation_and_the_turn_goes_on() {
        // The reported stall: two tool rounds, then a round that only thought
        // and ended with nothing to show — and the turn ended there, as
        // though that were the answer (docs/llm/unfinished-replies.md).
        let (events, messages, ran) = scripted_turn(
            vec![mcp_round(), reply(""), reply("Here is what I found.")],
            &NoHooks,
        );
        assert_eq!(ran, 3, "the empty round bought exactly one more");
        assert_eq!(notes(&events), vec![(EMPTY_REPLY_LABEL, EMPTY_REPLY_NOTE)]);
        assert!(
            matches!(events.last(), Some(StreamEvent::StreamDone)),
            "the turn ends on the answer: {events:?}"
        );
        assert!(
            !events.iter().any(|e| matches!(e, StreamEvent::Error(_))),
            "{events:?}"
        );
        // The note follows the tool result as a new user message. The empty
        // reply itself is never sent back — that only teaches the model the
        // turn is over (Anthropic's stop-reason guidance).
        let tail = roles_and_texts(&messages[messages.len() - 2..]);
        assert_eq!(
            tail,
            vec![
                ("tool".to_string(), "ran {}".to_string()),
                ("user".to_string(), EMPTY_REPLY_NOTE.to_string()),
            ]
        );
        assert!(
            !messages
                .iter()
                .any(|m| m.role == "assistant" && text_of(m).is_empty() && m.tool_calls.is_empty()),
            "no empty assistant message: {messages:?}"
        );
    }

    #[test]
    fn a_reply_of_nothing_but_whitespace_is_empty_too() {
        let (events, _, ran) = scripted_turn(vec![reply("\n\n  "), reply("Hi.")], &NoHooks);
        assert_eq!(ran, 2);
        assert_eq!(notes(&events), vec![(EMPTY_REPLY_LABEL, EMPTY_REPLY_NOTE)]);
    }

    #[test]
    fn a_reply_cut_off_at_the_output_cap_keeps_what_it_said_and_continues() {
        let (events, messages, ran) = scripted_turn(
            vec![cut_off("The plan: first"), reply(" read it, then fix it.")],
            &NoHooks,
        );
        assert_eq!(ran, 2);
        assert_eq!(notes(&events), vec![(CUT_OFF_LABEL, CUT_OFF_NOTE)]);
        assert!(matches!(events.last(), Some(StreamEvent::StreamDone)));
        assert_eq!(
            roles_and_texts(&messages),
            vec![
                ("user".to_string(), "look at the model".to_string()),
                ("assistant".to_string(), "The plan: first".to_string()),
                ("user".to_string(), CUT_OFF_NOTE.to_string()),
            ],
            "the continuation reads what was said before the cut"
        );
    }

    #[test]
    fn a_thought_that_spent_the_whole_output_cap_continues_with_nothing_kept() {
        let (events, messages, _) = scripted_turn(vec![cut_off(""), reply("Answer.")], &NoHooks);
        assert_eq!(notes(&events), vec![(CUT_OFF_LABEL, CUT_OFF_NOTE)]);
        assert_eq!(
            roles_and_texts(&messages),
            vec![
                ("user".to_string(), "look at the model".to_string()),
                ("user".to_string(), CUT_OFF_NOTE.to_string()),
            ]
        );
    }

    #[test]
    fn the_stop_hook_hears_the_answer_never_the_round_that_had_none() {
        let hooks = FakeHooks::default();
        let (events, _, _) = scripted_turn(vec![reply(""), reply("The answer.")], &hooks);
        assert_eq!(hooks.stop_seen(), vec![(false, "The answer.".to_string())]);
        assert!(matches!(events.last(), Some(StreamEvent::StreamDone)));
    }

    /// A round that calls `tool` and says nothing beside it.
    fn round_of(tool: &str) -> RoundOutcome {
        let calls = vec![call("c1", tool, "{}")];
        RoundOutcome::ToolCalls {
            assistant: assistant_with(&calls),
            calls,
            cut_off: false,
        }
    }

    const SEND: &str = crate::llm::send_message::SEND_MESSAGE_TOOL_NAME;

    /// A round that says `text` beside one call of each of `tools`.
    fn round_saying(text: &str, tools: &[&str]) -> RoundOutcome {
        let calls: Vec<_> = tools.iter().map(|tool| (*tool, "{}")).collect();
        round_making(text, &calls)
    }

    /// The same, of calls that say what they are for.
    fn round_making(text: &str, calls: &[(&str, &str)]) -> RoundOutcome {
        let calls: Vec<_> = calls
            .iter()
            .enumerate()
            .map(|(at, (tool, arguments))| call(&format!("c{at}"), tool, arguments))
            .collect();
        let mut assistant = assistant_with(&calls);
        assistant.content = ChatMessage::assistant(text).content;
        RoundOutcome::ToolCalls {
            assistant,
            calls,
            cut_off: false,
        }
    }

    /// What a turn does to its task list, which has one task on it
    /// ([`scripted_turn`]) until it adds another.
    const STARTED: (&str, &str) = ("taskupdate", r#"{"taskId":"1","status":"in_progress"}"#);
    const DONE: (&str, &str) = ("taskupdate", r#"{"taskId":"1","status":"completed"}"#);
    const DROPPED: (&str, &str) = ("taskupdate", r#"{"taskId":"1","status":"deleted"}"#);
    const ADDED: (&str, &str) = (
        "taskcreate",
        r#"{"subject":"Write the notes","description":"For 2.1.0"}"#,
    );
    const ADDED_DONE: (&str, &str) = ("taskupdate", r#"{"taskId":"2","status":"completed"}"#);

    #[test]
    fn a_turn_whose_last_word_was_a_message_it_sent_ends_on_an_empty_reply() {
        // docs/llm/persistent-mode.md *Telling the user*: the models it was
        // made for are told not to say the same twice, so there is nothing
        // left for the reply to hold. The tick that finishes the task list is
        // no work to tell of, and what it says beside that is its newer word.
        for (then, last_word) in [
            (vec![round_making("", &[DONE])], "ran {}"),
            (vec![round_making("", &[DONE]), round_of(SEND)], "ran {}"),
            (vec![round_making("", &[DROPPED])], "ran {}"),
            (vec![round_making("", &[ADDED, DONE, ADDED_DONE])], "ran {}"),
            (
                vec![round_making("Nothing else is left.", &[DONE])],
                "Nothing else is left.",
            ),
            (
                vec![round_making("And one more:", &[DONE, (SEND, "{}")])],
                "ran {}",
            ),
        ] {
            let mut script = vec![mcp_round(), round_of(SEND)];
            script.extend(then);
            script.push(reply(""));
            let rounds = script.len();
            let hooks = FakeHooks::default();
            let (events, _, ran) = scripted_turn(script, &hooks);
            assert_eq!(ran, rounds, "asked for nothing more");
            assert!(notes(&events).is_empty(), "{events:?}");
            assert!(
                matches!(events.last(), Some(StreamEvent::StreamDone)),
                "{events:?}"
            );
            // The hook hears the turn's last words, as it does a reply's.
            assert_eq!(hooks.stop_seen(), vec![(false, last_word.to_string())]);
        }
    }

    #[test]
    fn a_message_it_sent_excuses_no_empty_reply_to_anything_else() {
        let mcp = "mcp__devtools__list_pages";
        let agent = super::super::tools::AGENT_TOOL_NAME;
        let empty = (EMPTY_REPLY_LABEL, EMPTY_REPLY_NOTE);
        for (what, script, hooks) in [
            (
                "what it did since has yet to be told of",
                vec![round_of(SEND), mcp_round()],
                FakeHooks::default(),
            ),
            (
                "and what it did beside it, which it wrote the message without",
                vec![round_saying("", &[mcp, SEND])],
                FakeHooks::default(),
            ),
            (
                "an agent it launched beside it too",
                vec![round_saying("", &[SEND, agent])],
                FakeHooks::default(),
            ),
            (
                "what was on its task list all along is still to do",
                vec![round_of(SEND)],
                FakeHooks::default(),
            ),
            (
                "so is a task it had started by then",
                vec![round_making("", &[STARTED]), round_of(SEND)],
                FakeHooks::default(),
            ),
            (
                "a task it has started is still to do",
                vec![round_of(SEND), round_making("", &[STARTED])],
                FakeHooks::default(),
            ),
            (
                "so is one it has thought of, with the last one done",
                vec![round_of(SEND), round_making("", &[DONE, ADDED])],
                FakeHooks::default(),
            ),
            (
                "a goal it marked complete asks for a report",
                vec![round_of(SEND), round_of("update_goal")],
                FakeHooks::default(),
            ),
            (
                "so may a hook that was told of the message",
                vec![round_of(SEND)],
                FakeHooks {
                    post: PostToolVerdict {
                        context: Some("They are away until nine: leave a summary.".into()),
                        ..PostToolVerdict::default()
                    },
                    ..FakeHooks::default()
                },
            ),
            (
                "one that was blocked said nothing to anyone",
                vec![round_of(SEND)],
                FakeHooks {
                    pre: PreToolVerdict {
                        blocked: Some("not at night".into()),
                        ..PreToolVerdict::default()
                    },
                    ..FakeHooks::default()
                },
            ),
        ] {
            let script = script.into_iter().chain([reply(""), reply("Done.")]);
            let (events, _, _) = scripted_turn(script.collect(), &hooks);
            assert_eq!(notes(&events), vec![empty], "{what}");
        }
        // Nor is half a sentence finished by the message before it.
        let (events, _, _) = scripted_turn(
            vec![
                round_of(SEND),
                cut_off("And the do"),
                reply(""),
                reply("cs."),
            ],
            &NoHooks,
        );
        assert_eq!(
            notes(&events),
            vec![(CUT_OFF_LABEL, CUT_OFF_NOTE), empty],
            "{events:?}"
        );
    }

    #[test]
    fn a_turn_is_asked_once_what_is_left_to_do_behind_the_same_message() {
        // Asked to go on with a task it waits for the user on, a model may say
        // its message again. Asked again after each, it would send them one
        // message after another with nothing to stop it.
        let script = vec![round_of(SEND), reply(""), round_of(SEND), reply("")];
        let (events, _, ran) = scripted_turn(script, &NoHooks);
        assert_eq!(ran, 4);
        let empty = (EMPTY_REPLY_LABEL, EMPTY_REPLY_NOTE);
        assert_eq!(notes(&events), vec![empty]);
        assert!(matches!(events.last(), Some(StreamEvent::StreamDone)));
        // What it does in between is worth another word.
        let script = vec![
            round_of(SEND),
            reply(""),
            mcp_round(),
            round_of(SEND),
            reply(""),
            reply("Done."),
        ];
        let (events, _, _) = scripted_turn(script, &NoHooks);
        assert_eq!(notes(&events), vec![empty, empty]);
    }

    #[test]
    fn what_comes_in_after_a_message_it_sent_has_yet_to_be_answered() {
        let (tx, mut rx) = unbounded_channel();
        let script = RefCell::new(std::collections::VecDeque::from([
            round_of(SEND),
            reply(""),
            reply("51."),
        ]));
        let boundaries = RefCell::new(0);
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("watch the deploy")],
            |_msgs| script.borrow_mut().pop_front().expect("a round"),
            |c, _sink| ToolOutcome::ok(format!("ran {}", c.arguments)),
            || {
                *boundaries.borrow_mut() += 1;
                if *boundaries.borrow() == 2 {
                    vec![PendingInput::User("what is 17 times 3?".into())]
                } else {
                    Vec::new()
                }
            },
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert_eq!(notes(&events), vec![(EMPTY_REPLY_LABEL, EMPTY_REPLY_NOTE)]);
        assert!(script.borrow().is_empty(), "and it was answered");
    }

    #[test]
    fn a_model_that_never_replies_gives_up_after_its_continuations() {
        let hooks = FakeHooks::default();
        let script = (0..=MAX_CONTINUATIONS).map(|_| reply("")).collect();
        let (events, _, ran) = scripted_turn(script, &hooks);
        assert_eq!(ran, MAX_CONTINUATIONS + 1, "every continuation was spent");
        assert_eq!(notes(&events).len(), MAX_CONTINUATIONS);
        let message = unfinished_error(&Unfinished::Empty);
        assert!(
            matches!(events.last(), Some(StreamEvent::Error(m)) if *m == message),
            "the turn ends on a notice saying why: {events:?}"
        );
        assert!(
            !events.iter().any(|e| matches!(e, StreamEvent::StreamDone)),
            "{events:?}"
        );
        // It ends like any other failure — StopFailure, never Stop.
        assert_eq!(
            hooks.stop_failures(),
            vec![("unknown".to_string(), message)]
        );
        assert_eq!(hooks.stop_seen(), Vec::<(bool, String)>::new());
    }

    #[test]
    fn a_reply_that_keeps_getting_cut_off_gives_up_as_max_output_tokens() {
        let hooks = FakeHooks::default();
        let script = (0..=MAX_CONTINUATIONS).map(|_| cut_off("")).collect();
        let (events, _, ran) = scripted_turn(script, &hooks);
        assert_eq!(ran, MAX_CONTINUATIONS + 1);
        let message = unfinished_error(&Unfinished::CutOff);
        assert!(matches!(events.last(), Some(StreamEvent::Error(m)) if *m == message));
        // Claude Code's StopFailure type for exactly this.
        assert_eq!(
            hooks.stop_failures(),
            vec![("max_output_tokens".to_string(), message)]
        );
    }

    #[test]
    fn work_between_two_empty_replies_earns_the_budget_back() {
        // Only consecutive unfinished rounds count: a model that runs a tool
        // after each continuation is making progress, however often it
        // stalls.
        let mut script = Vec::new();
        for _ in 0..=MAX_CONTINUATIONS {
            script.push(reply(""));
            script.push(mcp_round());
        }
        script.push(reply("All done."));
        let (events, _, _) = scripted_turn(script, &NoHooks);
        assert_eq!(notes(&events).len(), MAX_CONTINUATIONS + 1);
        assert!(
            matches!(events.last(), Some(StreamEvent::StreamDone)),
            "{events:?}"
        );
    }

    #[test]
    fn a_turn_cancelled_under_an_empty_reply_asks_for_nothing_more() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let mut messages = vec![ChatMessage::user("hi")];
        let ran = RefCell::new(0);
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                *ran.borrow_mut() += 1;
                // Esc lands just as the empty round comes back.
                cancel.cancel();
                reply("")
            },
            |_c, _sink| panic!("no tools"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        assert_eq!(*ran.borrow(), 1);
        assert!(drain(&mut rx).is_empty(), "a cancel is a silent stop");
        assert_eq!(messages.len(), 1, "no continuation was queued");
    }

    #[test]
    fn a_continuation_prompt_is_tagged_as_the_app_speaking() {
        // The prompt rides a user message, so untagged it reads as the
        // user's own words. `[system]` is the tag the derived context gives
        // every other notice the app speaks (`crate::context`).
        for kind in [Unfinished::Empty, Unfinished::CutOff] {
            let (_, note) = kind.continuation();
            assert!(note.starts_with("[system] "), "{note}");
            assert!(!note.contains('\n'), "one line: {note}");
        }
        for tool in ["write", ""] {
            let note = cut_call_note(tool);
            assert!(note.starts_with("[system] "), "{note}");
            assert!(!note.contains('\n'), "one line: {note}");
        }
    }

    #[test]
    fn the_unfinished_errors_say_what_happened_and_what_to_do() {
        // The user meets these as a bare red notice, so each carries the
        // whole story: what happened, that the loop already tried, and what
        // the user can do next.
        let empty = unfinished_error(&Unfinished::Empty);
        assert!(empty.contains("without replying"), "{empty}");
        assert!(
            empty.contains(&MAX_CONTINUATIONS.to_string()),
            "says it already tried: {empty}"
        );
        assert!(empty.contains("/model"), "names a way out: {empty}");
        let cut = unfinished_error(&Unfinished::CutOff);
        assert!(cut.contains("output token limit"), "{cut}");
        assert!(cut.contains(&MAX_CONTINUATIONS.to_string()), "{cut}");
        assert!(cut.contains("Ctrl+T"), "names a way out: {cut}");
    }

    /// A `HookSink` that answers from fixtures — the pure half of the hook
    /// wiring, with no process anywhere (`docs/extensions/hooks.md`).
    #[derive(Debug, Default)]
    struct FakeHooks {
        pre: PreToolVerdict,
        post: PostToolVerdict,
        /// Every call the sink was asked about, in order, with the arguments
        /// it was shown — so a test can prove `updatedInput` reached the gate
        /// and the executor and not just the cell.
        ///
        /// A `Mutex`, not a `RefCell`: [`HookSink`] is `Sync` because real
        /// sinks are shared across a subagent's threads, and this crate
        /// forbids the `unsafe impl` that would paper over it.
        seen: std::sync::Mutex<Vec<(String, String)>>,
        /// Every `PostToolUse` dispatch, with the outcome's `ok` — so a test
        /// can prove the event fires only for calls that succeeded.
        posts: std::sync::Mutex<Vec<(String, bool)>>,
        /// Scripted `stop` answers, popped front-first; empty = never block.
        stops: std::sync::Mutex<Vec<Option<crate::hooks::HookBlock>>>,
        /// Scripted `stop` cells, popped front-first beside [`Self::stops`];
        /// empty = the hooks said nothing.
        stop_reports: std::sync::Mutex<Vec<Option<crate::hooks::HookReport>>>,
        /// The scripted `StopFailure` cell.
        stop_failure_report: Option<crate::hooks::HookReport>,
        /// Every `stop` dispatch: the loop-guard flag and the last message it
        /// was shown.
        stop_seen: std::sync::Mutex<Vec<(bool, String)>>,
        /// The scripted `PostToolUseFailure` answer.
        failure: PostToolVerdict,
        /// Every `PostToolUseFailure` dispatch, with the outcome's `ok`.
        failures: std::sync::Mutex<Vec<(String, bool)>>,
        /// Every `StopFailure` dispatch: the error type and its details.
        stop_failures: std::sync::Mutex<Vec<(String, String)>>,
        /// The user's home, as the boundary would hand it to a real sink.
        home: Option<std::path::PathBuf>,
    }

    /// The next scripted answer off `queue`, front-first; `None` once it is
    /// empty.
    fn pop_front<T>(queue: &std::sync::Mutex<Vec<Option<T>>>) -> Option<T> {
        let mut queue = queue.lock().expect("not poisoned");
        if queue.is_empty() {
            None
        } else {
            queue.remove(0)
        }
    }

    impl FakeHooks {
        fn failures(&self) -> Vec<(String, bool)> {
            self.failures.lock().expect("not poisoned").clone()
        }

        fn stop_failures(&self) -> Vec<(String, String)> {
            self.stop_failures.lock().expect("not poisoned").clone()
        }

        fn seen(&self) -> Vec<(String, String)> {
            self.seen.lock().expect("not poisoned").clone()
        }

        fn posts(&self) -> Vec<(String, bool)> {
            self.posts.lock().expect("not poisoned").clone()
        }

        fn stop_seen(&self) -> Vec<(bool, String)> {
            self.stop_seen.lock().expect("not poisoned").clone()
        }
    }

    impl HookSink for FakeHooks {
        fn pre_tool_use(&self, call: &ToolCallRequest, _cancel: &CancelToken) -> PreToolVerdict {
            self.seen
                .lock()
                .expect("not poisoned")
                .push((call.name.clone(), call.arguments.clone()));
            self.pre.clone()
        }

        fn post_tool_use(
            &self,
            call: &ToolCallRequest,
            outcome: &ToolOutcome,
            _cancel: &CancelToken,
        ) -> PostToolVerdict {
            self.posts
                .lock()
                .expect("not poisoned")
                .push((call.name.clone(), outcome.ok));
            self.post.clone()
        }

        fn post_tool_use_failure(
            &self,
            call: &ToolCallRequest,
            outcome: &ToolOutcome,
            _cancel: &CancelToken,
        ) -> PostToolVerdict {
            self.failures
                .lock()
                .expect("not poisoned")
                .push((call.name.clone(), outcome.ok));
            self.failure.clone()
        }

        fn stop_failure(
            &self,
            error: &str,
            details: &str,
            _cancel: &CancelToken,
        ) -> Option<crate::hooks::HookReport> {
            self.stop_failures
                .lock()
                .expect("not poisoned")
                .push((error.to_string(), details.to_string()));
            self.stop_failure_report.clone()
        }

        fn stop(
            &self,
            stop_hook_active: bool,
            last_message: &str,
            _cancel: &CancelToken,
        ) -> super::super::hooks::StopVerdict {
            self.stop_seen
                .lock()
                .expect("not poisoned")
                .push((stop_hook_active, last_message.to_string()));
            super::super::hooks::StopVerdict {
                block: pop_front(&self.stops),
                report: pop_front(&self.stop_reports),
            }
        }

        fn home(&self) -> Option<&std::path::Path> {
            self.home.as_deref()
        }
    }

    /// Drive one `bash` round through `hooks` and hand back the events plus
    /// the tool result the model was given.
    fn round_with_hooks(hooks: &dyn HookSink) -> (Vec<StreamEvent>, String) {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        let mut messages = vec![ChatMessage::user("run ls")];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |c, _sink| ToolOutcome::ok(format!("ran {}", c.arguments)),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            hooks,
            &no_sessions,
            no_precheck,
        );
        let result = messages
            .iter()
            .rev()
            .find_map(|m| match (&m.role[..], &m.content) {
                ("tool", crate::llm::MessageContent::Text(text)) => Some(text.to_string()),
                _ => None,
            })
            .unwrap_or_default();
        (drain(&mut rx), result)
    }

    /// [`round_with_hooks`] with the executor's outcome and the gate's answer
    /// chosen by the test — one `bash` round, the events plus the tool result
    /// the model was given.
    fn round_with(
        hooks: &dyn HookSink,
        outcome: ToolOutcome,
        approval: Approval,
    ) -> (Vec<StreamEvent>, String) {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        let mut messages = vec![ChatMessage::user("run ls")];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| outcome.clone(),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| approval.clone(),
            hooks,
            &no_sessions,
            no_precheck,
        );
        let result = messages
            .iter()
            .rev()
            .find_map(|m| match (&m.role[..], &m.content) {
                ("tool", crate::llm::MessageContent::Text(text)) => Some(text.to_string()),
                _ => None,
            })
            .unwrap_or_default();
        (drain(&mut rx), result)
    }

    #[test]
    fn a_pre_tool_use_block_refuses_an_agent_launch_too() {
        // Claude Code fires PreToolUse for its Task tool, so a config gating
        // subagent launches (`"matcher": "Task"` — aliased to our `agent`)
        // must gate them here: the launcher is never called, the refusal is
        // an ordinary red cell, and the model reads why.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call(
            "a1",
            "agent",
            r#"{"description":"probe","prompt":"go"}"#,
        )];
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                blocked: Some("no subagents today".into()),
                context: Some("PreToolUse hook additional context: try tomorrow".into()),
                note: Some("Context added by hook".into()),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let mut messages = vec![ChatMessage::user("launch it")];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| panic!("no ordinary tools requested"),
            Vec::new,
            |_, _calls| panic!("a blocked launch must never reach the launcher"),
            |_call, _force| Approval::Allow,
            &hooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolRejected { display, .. }
                    if display.contains("no subagents today"))),
            "{events:?}"
        );
        assert_eq!(hooks.seen().len(), 1, "the hook saw the agent call");
        let result = messages
            .iter()
            .rev()
            .find_map(|m| match (&m.role[..], &m.content) {
                ("tool", crate::llm::MessageContent::Text(text)) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default();
        assert!(
            result.starts_with("Blocked by PreToolUse hook: no subagents today\n"),
            "{result}"
        );
        assert!(
            result.ends_with("\n\nPreToolUse hook additional context: try tomorrow"),
            "a refused launch keeps its hook's context too: {result}"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolNote(n) if n == "Context added by hook")),
            "and its note: {events:?}"
        );
    }

    #[test]
    fn a_stop_hook_block_makes_the_same_turn_run_another_round() {
        // Claude Code's shape exactly: the stop hooks fire inside the query
        // loop, and a block IS the next iteration — the reply so far becomes
        // an assistant message, the feedback the next user message, the flag
        // goes true, and StreamDone waits for a firing that lets go.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let hooks = FakeHooks {
            stops: std::sync::Mutex::new(vec![
                Some(crate::hooks::HookBlock {
                    reason: "tests are red".into(),
                    hook: Some("./stop.sh".into()),
                }),
                None,
            ]),
            ..FakeHooks::default()
        };
        let mut messages = vec![ChatMessage::user("fix it")];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                RoundOutcome::Complete {
                    text: format!("answer {n}"),
                }
            },
            |_c, _sink| panic!("no tools in this turn"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &hooks,
            &no_sessions,
            no_precheck,
        );
        assert_eq!(
            *rounds.borrow(),
            2,
            "the block bought exactly one more round"
        );
        assert_eq!(
            hooks.stop_seen(),
            vec![
                (false, "answer 1".to_string()),
                (true, "answer 2".to_string()),
            ],
            "the loop-guard flag goes true on the continuation's firing"
        );
        let events = drain(&mut rx);
        let notes: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::HookNote { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            notes,
            vec!["Stop hook feedback: tests are red\nHook: ./stop.sh"]
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, StreamEvent::StreamDone))
                .count(),
            1,
            "one turn, one StreamDone: {events:?}"
        );
        // The continuation's context carries the first answer and the
        // feedback, in order.
        let tail: Vec<(String, String)> = messages
            .iter()
            .map(|m| {
                (
                    m.role.clone(),
                    match &m.content {
                        crate::llm::MessageContent::Text(t) => t.to_string(),
                        _ => String::new(),
                    },
                )
            })
            .collect();
        assert_eq!(
            tail,
            vec![
                ("user".to_string(), "fix it".to_string()),
                ("assistant".to_string(), "answer 1".to_string()),
                (
                    "user".to_string(),
                    "Stop hook feedback: tests are red\nHook: ./stop.sh".to_string()
                ),
            ]
        );
    }

    #[test]
    fn a_cancelled_or_failed_round_never_fires_stop() {
        // Claude Code returns before its stop hooks on an abort, and fires
        // StopFailure instead on an API error — either way, Stop never sees
        // a turn that didn't finish answering.
        for outcome in [
            RoundOutcome::Cancelled,
            RoundOutcome::Failed(crate::llm::LlmError::Http("boom".to_string())),
        ] {
            let (tx, _rx) = unbounded_channel();
            let cancel = CancelToken::new();
            let hooks = FakeHooks {
                stops: std::sync::Mutex::new(vec![Some("never".into())]),
                ..FakeHooks::default()
            };
            let outcome = RefCell::new(Some(outcome));
            run_agent(
                &tx,
                &cancel,
                MAX_TOOL_ITERATIONS,
                &mut vec![ChatMessage::user("hi")],
                |_msgs| outcome.borrow_mut().take().expect("one round"),
                |_c, _sink| panic!("no tools"),
                Vec::new,
                |_, _calls| Vec::new(),
                |_call, _force| Approval::Allow,
                &hooks,
                &no_sessions,
                no_precheck,
            );
            assert_eq!(hooks.stop_seen(), Vec::<(bool, String)>::new());
        }
    }

    #[test]
    fn a_post_tool_use_hook_never_fires_for_a_failed_call() {
        // Both references fire PostToolUse only when the tool succeeded
        // (Claude Code routes failures to its separate PostToolUseFailure
        // event; codex builds no payload at all) — so a format-after-write
        // hook written for either must not run here after a failed write.
        let hooks = FakeHooks {
            post: PostToolVerdict {
                context: Some("should never reach the model".to_string()),
                note: None,
            },
            ..FakeHooks::default()
        };
        let (events, result) = round_with(&hooks, ToolOutcome::error("boom"), Approval::Allow);
        assert_eq!(hooks.posts(), Vec::<(String, bool)>::new());
        assert!(
            !result.contains("should never reach the model"),
            "no post context on a failed call: {result}"
        );
        // The failed call resolves as a plain ToolEnd, exactly as before.
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolEnd { ok: false, .. })),
            "{events:?}"
        );
    }

    #[test]
    fn a_failed_call_fires_post_tool_use_failure_and_its_context_reaches_the_model() {
        // Claude Code's split: a failure is its own event, with the same
        // answers PostToolUse has — so a failed write or a red `bash` is
        // observable at all (`docs/extensions/hooks.md`).
        let hooks = FakeHooks {
            failure: PostToolVerdict {
                context: Some("the build is known to be flaky".to_string()),
                note: Some("Context added by hook".to_string()),
            },
            ..FakeHooks::default()
        };
        let (events, result) = round_with(&hooks, ToolOutcome::error("boom"), Approval::Allow);
        assert_eq!(hooks.failures(), vec![("bash".to_string(), false)]);
        assert_eq!(hooks.posts(), Vec::<(String, bool)>::new());
        assert!(
            result.contains("boom") && result.contains("the build is known to be flaky"),
            "the model reads the failure and the hook's context: {result}"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolNote(n) if n == "Context added by hook")),
            "{events:?}"
        );
    }

    #[test]
    fn a_successful_call_never_fires_post_tool_use_failure() {
        let hooks = FakeHooks::default();
        let _ = round_with(&hooks, ToolOutcome::ok("fine"), Approval::Allow);
        assert_eq!(hooks.failures(), Vec::<(String, bool)>::new());
    }

    #[test]
    fn a_failed_round_fires_stop_failure_with_the_classified_error() {
        // Claude Code's StopFailure: the turn ended on a backend error, and
        // the hook hears what kind before the error is reported.
        let (tx, mut rx) = unbounded_channel();
        let hooks = FakeHooks::default();
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("hi")],
            |_msgs| {
                RoundOutcome::Failed(LlmError::Api {
                    status: 429,
                    body: "slow down".to_string(),
                })
            },
            |_c, _sink| panic!("no tools"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &hooks,
            &no_sessions,
            no_precheck,
        );
        assert_eq!(
            hooks.stop_failures(),
            vec![("rate_limit".to_string(), "HTTP 429: slow down".to_string())]
        );
        assert!(
            matches!(drain(&mut rx).last(), Some(StreamEvent::Error(m)) if m == "HTTP 429: slow down")
        );
    }

    /// A hook cell saying `row` — what a real sink's report would carry.
    fn cell(event: &str, said: crate::hooks::HookSaid) -> crate::hooks::HookReport {
        crate::hooks::HookReport {
            event: event.to_string(),
            hooks: vec![crate::hooks::RanHook {
                command: "./hook.sh".to_string(),
                config: None,
                millis: 5,
                said: vec![said],
            }],
            warnings: Vec::new(),
        }
    }

    /// Every hook note's `(text, report)`, in order.
    fn hook_notes(events: &[StreamEvent]) -> Vec<(String, Option<crate::hooks::HookReport>)> {
        events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::HookNote { text, report, .. } => Some((text.clone(), report.clone())),
                _ => None,
            })
            .collect()
    }

    /// One plain-text turn of `rounds` answers through `hooks`.
    fn answer_through(hooks: &FakeHooks) -> (Vec<StreamEvent>, Vec<ChatMessage>) {
        let (tx, mut rx) = unbounded_channel();
        let mut messages = vec![ChatMessage::user("fix it")];
        let rounds = RefCell::new(0);
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                reply(&format!("answer {n}"))
            },
            |_c, _sink| panic!("no tools in this turn"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            hooks,
            &no_sessions,
            no_precheck,
        );
        (drain(&mut rx), messages)
    }

    #[test]
    fn a_stop_blocks_cell_rides_the_feedback_note() {
        // docs/extensions/hooks.md *The hook-run cell*: the feedback the model reads and
        // the cell the user sees go out as one note, so they land together.
        let feedback = crate::hooks::HookSaid::Feedback("Stop hook feedback: tests are red".into());
        let hooks = FakeHooks {
            stops: std::sync::Mutex::new(vec![Some("tests are red".into()), None]),
            stop_reports: std::sync::Mutex::new(vec![Some(cell("Stop", feedback.clone()))]),
            ..FakeHooks::default()
        };
        let (events, _) = answer_through(&hooks);
        assert_eq!(
            hook_notes(&events),
            vec![(
                "Stop hook feedback: tests are red".to_string(),
                Some(cell("Stop", feedback))
            )]
        );
    }

    #[test]
    fn a_stop_that_lets_the_turn_end_still_shows_what_its_hooks_said() {
        // No block, but a hook broke: its cell goes out with no text — the
        // model reads nothing new — before the turn's StreamDone.
        let broke = cell(
            "Stop",
            crate::hooks::HookSaid::Error("Stop hook error: failed (exit 1): boom".into()),
        );
        let hooks = FakeHooks {
            stop_reports: std::sync::Mutex::new(vec![Some(broke.clone())]),
            ..FakeHooks::default()
        };
        let (events, messages) = answer_through(&hooks);
        assert_eq!(hook_notes(&events), vec![(String::new(), Some(broke))]);
        let at = events
            .iter()
            .position(|e| matches!(e, StreamEvent::HookNote { .. }))
            .expect("the cell");
        assert!(
            matches!(events.get(at + 1), Some(StreamEvent::StreamDone)),
            "the cell lands before the turn ends: {events:?}"
        );
        assert_eq!(
            roles_and_texts(&messages),
            vec![("user".to_string(), "fix it".to_string())],
            "nothing the model reads was added"
        );
    }

    #[test]
    fn an_esc_during_the_stop_hooks_sends_no_cell() {
        // The runner reaps a hook the Esc interrupted and reports it as
        // `did not run: interrupted` — a cell saying a hook broke because the
        // user stopped the turn would be wrong, so none goes out.
        #[derive(Debug)]
        struct Interrupted(CancelToken);
        impl HookSink for Interrupted {
            fn stop(
                &self,
                _active: bool,
                _last: &str,
                _cancel: &CancelToken,
            ) -> super::super::hooks::StopVerdict {
                self.0.cancel();
                super::super::hooks::StopVerdict {
                    block: None,
                    report: Some(cell(
                        "Stop",
                        crate::hooks::HookSaid::Error(
                            "Stop hook error: did not run: interrupted".into(),
                        ),
                    )),
                }
            }
        }
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("hi")],
            |_msgs| reply("done"),
            |_c, _sink| panic!("no tools"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &Interrupted(cancel.clone()),
            &no_sessions,
            no_precheck,
        );
        assert!(hook_notes(&drain(&mut rx)).is_empty());
    }

    #[test]
    fn an_esc_during_the_stop_hooks_sends_nothing_after_them() {
        // Whatever the reaped hooks came back with — a block from the one
        // that finished first, or nothing — the turn was interrupted: no
        // feedback note, no round bought, and no StreamDone either, the
        // cancelled round's own silence (the UI owns the notice).
        #[derive(Debug)]
        struct Interrupted(CancelToken, Option<crate::hooks::HookBlock>);
        impl HookSink for Interrupted {
            fn stop(
                &self,
                _active: bool,
                _last: &str,
                _cancel: &CancelToken,
            ) -> super::super::hooks::StopVerdict {
                self.0.cancel();
                super::super::hooks::StopVerdict {
                    block: self.1.clone(),
                    report: Some(cell(
                        "Stop",
                        crate::hooks::HookSaid::Feedback("Stop hook feedback: keep going".into()),
                    )),
                }
            }
        }
        for block in [Some(crate::hooks::HookBlock::from("keep going")), None] {
            let (tx, mut rx) = unbounded_channel();
            let cancel = CancelToken::new();
            let rounds = RefCell::new(0);
            run_agent(
                &tx,
                &cancel,
                MAX_TOOL_ITERATIONS,
                &mut vec![ChatMessage::user("hi")],
                |_msgs| {
                    *rounds.borrow_mut() += 1;
                    reply("done")
                },
                |_c, _sink| panic!("no tools"),
                Vec::new,
                |_, _calls| Vec::new(),
                |_call, _force| Approval::Allow,
                &Interrupted(cancel.clone(), block.clone()),
                &no_sessions,
                no_precheck,
            );
            let events = drain(&mut rx);
            assert!(hook_notes(&events).is_empty(), "{block:?}: {events:?}");
            assert!(
                !events.iter().any(|e| matches!(e, StreamEvent::StreamDone)),
                "{block:?}: {events:?}"
            );
            assert_eq!(*rounds.borrow(), 1, "{block:?}: the Esc bought no round");
        }
    }

    #[test]
    fn a_stop_failures_cell_goes_out_before_the_error() {
        let broke = cell(
            "StopFailure",
            crate::hooks::HookSaid::Error(
                "StopFailure hook error: did not run: failed to spawn".into(),
            ),
        );
        let (tx, mut rx) = unbounded_channel();
        let hooks = FakeHooks {
            stop_failure_report: Some(broke.clone()),
            ..FakeHooks::default()
        };
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("hi")],
            |_msgs| {
                RoundOutcome::Failed(LlmError::Api {
                    status: 429,
                    body: "slow down".to_string(),
                })
            },
            |_c, _sink| panic!("no tools"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &hooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert_eq!(hook_notes(&events), vec![(String::new(), Some(broke))]);
        assert!(
            matches!(events.last(), Some(StreamEvent::Error(_)))
                && matches!(events[events.len() - 2], StreamEvent::HookNote { .. }),
            "the cell, then the error that ends the turn: {events:?}"
        );
    }

    #[test]
    fn the_tool_call_ceiling_ends_the_turn_through_stop_failure_too() {
        let (tx, _rx) = unbounded_channel();
        let hooks = FakeHooks::default();
        let calls = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        run_agent(
            &tx,
            &CancelToken::new(),
            1,
            &mut vec![ChatMessage::user("loop")],
            |_msgs| RoundOutcome::ToolCalls {
                assistant: assistant_with(&calls),
                calls: calls.clone(),
                cut_off: false,
            },
            |_c, _sink| ToolOutcome::ok("ran"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &hooks,
            &no_sessions,
            no_precheck,
        );
        let failures = hooks.stop_failures();
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert_eq!(failures[0].0, "unknown", "a local ceiling is no API error");
    }

    #[test]
    fn a_cancelled_round_fires_no_stop_failure() {
        let (tx, _rx) = unbounded_channel();
        let hooks = FakeHooks::default();
        run_agent(
            &tx,
            &CancelToken::new(),
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("hi")],
            |_msgs| RoundOutcome::Cancelled,
            |_c, _sink| panic!("no tools"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &hooks,
            &no_sessions,
            no_precheck,
        );
        assert_eq!(hooks.stop_failures(), Vec::<(String, String)>::new());
    }

    #[test]
    fn a_post_tool_use_hook_fires_for_a_successful_call() {
        let hooks = FakeHooks::default();
        let _ = round_with(&hooks, ToolOutcome::ok("fine"), Approval::Allow);
        assert_eq!(hooks.posts(), vec![("bash".to_string(), true)]);
    }

    #[test]
    fn pre_hook_context_still_reaches_the_model_when_the_call_fails() {
        // The context was promised before the call ran; a failing call keeps
        // it (only the PostToolUse dispatch is gated on success).
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                context: Some("reviewed by policy".to_string()),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (_events, result) = round_with(&hooks, ToolOutcome::error("boom"), Approval::Allow);
        assert!(result.contains("reviewed by policy"), "{result}");
    }

    #[test]
    fn both_the_approvals_note_and_the_hooks_note_reach_the_cell() {
        // The regression: an AllowNoted from the classifier (or a
        // PermissionRequest hook) used to swallow the PreToolUse hook's own
        // provenance row — the context reached the model with no visible
        // trace.
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                context: Some("reviewed".to_string()),
                note: Some("Context added by hook".to_string()),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (events, _result) = round_with(
            &hooks,
            ToolOutcome::ok("fine"),
            Approval::AllowNoted {
                note: "Allowed by auto mode classifier".to_string(),
            },
        );
        let notes: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ToolNote(n) => Some(n.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            notes,
            vec!["Allowed by auto mode classifier", "Context added by hook"],
            "{events:?}"
        );
    }

    #[test]
    fn a_backgrounded_call_still_carries_pre_hook_context_to_the_model() {
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                context: Some("reviewed by policy".to_string()),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (events, result) = round_with(
            &hooks,
            ToolOutcome::backgrounded("task-1", "launched in the background"),
            Approval::Allow,
        );
        assert!(
            result.contains("launched in the background") && result.contains("reviewed by policy"),
            "the model reads the launch text and the hook's context: {result}"
        );
        // The cell shows its fixed backgrounded row whatever the text, so
        // the event carries what the model read: that is what the record
        // keeps and every later turn replays — the launch text alone used
        // to, and the hook's context vanished after this round.
        let recorded = events.iter().find_map(|e| match e {
            StreamEvent::ToolBackgrounded { output, .. } => Some(output.as_str()),
            _ => None,
        });
        assert_eq!(recorded, Some(result.as_str()), "{events:?}");
        // And PostToolUse stays silent: the call has not finished.
        assert_eq!(hooks.posts(), Vec::<(String, bool)>::new());
    }

    #[test]
    fn a_pre_tool_use_block_refuses_the_call_through_the_rejection_path() {
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                blocked: Some(crate::hooks::HookBlock {
                    reason: "no destructive deletes".into(),
                    hook: Some("./guard.sh".into()),
                }),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (events, result) = round_with_hooks(&hooks);
        // The cell still lands — Start then the two-text rejection, never a
        // ToolEnd — so history, the transcript and a /resume all have it.
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolStart { .. })),
            "the refused call still shows: {events:?}"
        );
        let Some(StreamEvent::ToolRejected { display, .. }) = events
            .iter()
            .find(|e| matches!(e, StreamEvent::ToolRejected { .. }))
        else {
            panic!("a hook block resolves as a rejection: {events:?}");
        };
        assert!(display.contains("no destructive deletes"), "{display}");
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolEnd { .. })),
            "a blocked call never runs: {events:?}"
        );
        assert_eq!(
            result,
            "Blocked by PreToolUse hook: no destructive deletes\n\
             Hook: ./guard.sh\n\
             Do not retry the same call; address the reason or ask the user.",
            "the model is told why, by which hook, and what to do"
        );
    }

    #[test]
    fn a_pre_tool_use_refusal_names_its_event_hook_and_file_on_the_cell() {
        // What the user asked of the red cell: which event's hook refused,
        // which hook, and where it is configured — the file named from the
        // user's home, the way the startup review named it, while the model
        // reads the absolute path it can open.
        let home = std::path::PathBuf::from(if cfg!(windows) {
            r"C:\Users\u"
        } else {
            "/home/u"
        });
        let file = home.join(".alter-zero").join("hooks.json");
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                blocked: Some(crate::hooks::HookBlock {
                    reason: "Use pnpm instead of npm.".into(),
                    hook: Some(crate::hooks::HookOrigin {
                        command: "~/.alter-zero/hooks/pnpm-only.sh".into(),
                        file: Some(file.clone()),
                    }),
                }),
                ..PreToolVerdict::default()
            },
            home: Some(home),
            ..FakeHooks::default()
        };
        let (events, result) = round_with_hooks(&hooks);
        let display = events
            .iter()
            .find_map(|e| match e {
                StreamEvent::ToolRejected { display, .. } => Some(display.as_str()),
                _ => None,
            })
            .expect("a hook block resolves as a rejection");
        assert_eq!(
            display,
            format!(
                "Blocked by PreToolUse hook: Use pnpm instead of npm.\n\
                 Hook: ~/.alter-zero/hooks/pnpm-only.sh\n\
                 Config: ~{sep}.alter-zero{sep}hooks.json",
                sep = std::path::MAIN_SEPARATOR,
            )
        );
        assert!(
            result.contains(&format!("\nConfig: {}\n", file.display())),
            "the model reads the absolute path: {result}"
        );
        assert!(
            !display.contains("Do not retry"),
            "the instruction is the model's alone: {display}"
        );
    }

    #[test]
    fn a_pre_approving_hook_names_its_event_on_the_cells_row() {
        // `permissionDecision: "allow"` runs the call without the gate; the
        // dim row says a hook let it — and which event's, the row a
        // `PermissionRequest` hook's allow leaves naming that event instead.
        let quiet = FakeHooks {
            pre: PreToolVerdict {
                pre_approved: true,
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (events, _) = round_with_hooks(&quiet);
        let notes: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ToolNote(note) => Some(note.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(notes, ["Allowed by PreToolUse hook"]);

        let spoke = FakeHooks {
            pre: PreToolVerdict {
                pre_approved: true,
                note: Some("Context added by PreToolUse hook".into()),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (events, _) = round_with_hooks(&spoke);
        assert!(
            events.iter().any(|e| matches!(e, StreamEvent::ToolNote(n)
                if n == "Allowed by PreToolUse hook · Context added by PreToolUse hook")),
            "{events:?}"
        );
    }

    #[test]
    fn a_blocking_hook_that_also_spoke_is_heard_on_both_counts() {
        // A hook can refuse a call AND add context or a note — a sibling
        // handler's warning, its systemMessage. The refusal used to drop
        // both: the model now reads the context after the refusal, and the
        // red cell carries the note on its dim row.
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                blocked: Some(crate::hooks::HookBlock {
                    reason: "no destructive deletes".into(),
                    hook: Some("./guard.sh".into()),
                }),
                context: Some("PreToolUse hook additional context: use trash-cli".into()),
                note: Some("Context added by hook · hook ./lint.sh failed (exit 1)".into()),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (events, result) = round_with_hooks(&hooks);
        assert!(
            result.starts_with("Blocked by PreToolUse hook: no destructive deletes\n"),
            "{result}"
        );
        assert!(
            result.ends_with("\n\nPreToolUse hook additional context: use trash-cli"),
            "the context follows the refusal: {result}"
        );
        let kinds: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ToolStart { .. } => Some("start"),
                StreamEvent::ToolNote(n) if n.contains("./lint.sh") => Some("note"),
                StreamEvent::ToolRejected { .. } => Some("rejected"),
                _ => None,
            })
            .collect();
        assert_eq!(
            kinds,
            ["start", "note", "rejected"],
            "the note lands on the cell before it resolves: {events:?}"
        );
    }

    #[test]
    fn an_updated_input_is_what_actually_runs() {
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                updated_input: Some(r#"{"command":"ls -la"}"#.to_string()),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (_events, result) = round_with_hooks(&hooks);
        assert!(
            result.contains("ls -la"),
            "the executor saw the rewritten arguments: {result}"
        );
    }

    #[test]
    fn a_pre_tool_use_context_reaches_the_model_but_not_the_cell() {
        let hooks = FakeHooks {
            pre: PreToolVerdict {
                context: Some("reviewed by policy".to_string()),
                note: Some("Context added by hook".to_string()),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        };
        let (events, result) = round_with_hooks(&hooks);
        assert!(
            result.contains("reviewed by policy"),
            "the model reads it: {result}"
        );
        // The cell keeps the tool's own output; the note is the visible trace.
        let Some(StreamEvent::ToolAnswered { display, .. }) = events
            .iter()
            .find(|e| matches!(e, StreamEvent::ToolAnswered { .. }))
        else {
            panic!("the two-text split carries the context: {events:?}");
        };
        assert!(
            !display.contains("reviewed by policy"),
            "the cell stays the tool's own output: {display}"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolNote(n) if n.contains("hook"))),
            "the user sees a provenance row: {events:?}"
        );
    }

    #[test]
    fn a_post_tool_use_note_appends_after_the_tool_ran() {
        let hooks = FakeHooks {
            post: PostToolVerdict {
                context: Some("the linter reformatted it".to_string()),
                note: Some("Context added by hook".to_string()),
            },
            ..FakeHooks::default()
        };
        let (_events, result) = round_with_hooks(&hooks);
        assert!(
            result.starts_with("ran "),
            "the tool's own output leads: {result}"
        );
        assert!(
            result.contains("the linter reformatted it"),
            "the hook's note follows: {result}"
        );
    }

    #[test]
    fn a_hook_amended_call_keeps_its_truncation_marker() {
        // Folding hook context onto an outcome swaps the plain ToolEnd for the
        // two-text ToolAnswered/ToolRejected pair. Those must still carry
        // `truncated`, or a capped `bash` output silently loses the `…` its
        // expanded cell appends (the regression this locks).
        for ok in [true, false] {
            let (tx, mut rx) = unbounded_channel();
            let cancel = CancelToken::new();
            let rounds = RefCell::new(0);
            let calls = vec![call("c1", "bash", r#"{"command":"yes"}"#)];
            // The successful call is amended by a PostToolUse hook; the failed
            // one by a PreToolUse context (PostToolUse never fires for a
            // failure) — both routes reroute the resolution through the
            // two-text events and must keep the flag.
            let hooks = FakeHooks {
                post: PostToolVerdict {
                    context: ok.then(|| "a note".to_string()),
                    note: None,
                },
                pre: PreToolVerdict {
                    context: (!ok).then(|| "a note".to_string()),
                    ..PreToolVerdict::default()
                },
                ..FakeHooks::default()
            };
            run_agent(
                &tx,
                &cancel,
                MAX_TOOL_ITERATIONS,
                &mut vec![ChatMessage::user("run it")],
                |_msgs| {
                    let mut n = rounds.borrow_mut();
                    *n += 1;
                    if *n == 1 {
                        RoundOutcome::ToolCalls {
                            assistant: assistant_with(&calls),
                            calls: calls.clone(),
                            cut_off: false,
                        }
                    } else {
                        answered()
                    }
                },
                |_c, _sink| ToolOutcome {
                    ok,
                    ..ToolOutcome::ok("a very long output".to_string()).with_truncated(true)
                },
                Vec::new,
                |_, _calls| Vec::new(),
                |_call, _force| Approval::Allow,
                &hooks,
                &no_sessions,
                no_precheck,
            );
            let events = drain(&mut rx);
            let truncated = events.iter().find_map(|e| match e {
                StreamEvent::ToolAnswered { truncated, .. }
                | StreamEvent::ToolRejected { truncated, .. } => Some(*truncated),
                _ => None,
            });
            assert_eq!(
                truncated,
                Some(true),
                "ok={ok}: the amended resolution lost the truncation flag: {events:?}"
            );
        }
    }

    #[test]
    fn a_silent_sink_changes_nothing_at_all() {
        let (with_hooks, result_hooked) = round_with_hooks(&FakeHooks::default());
        let (without, result_plain) = round_with_hooks(&NoHooks);
        assert_eq!(with_hooks, without);
        assert_eq!(result_hooked, result_plain);
        // And the plain path is still a ToolEnd, not the two-text split.
        assert!(
            without
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolEnd { .. })),
            "{without:?}"
        );
    }

    #[test]
    fn the_hook_sees_the_call_before_anything_has_run() {
        let hooks = FakeHooks::default();
        let _ = round_with_hooks(&hooks);
        assert_eq!(
            hooks.seen(),
            vec![("bash".to_string(), r#"{"command":"ls"}"#.to_string())]
        );
    }

    #[test]
    fn a_tool_round_emits_start_end_then_a_final_done() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("run ls")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |c, _sink| ToolOutcome::ok(format!("ran {}", c.name)),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = unclocked(drain(&mut rx));
        assert_eq!(
            events,
            vec![
                // The round's wire identity leads (docs/llm/prompt-caching.md),
                // the model's own arguments with it — what a call that never
                // reaches its ToolStart is recorded with (docs/input/interrupt.md).
                StreamEvent::RoundCalls(vec![RoundCall {
                    id: "c1".to_string(),
                    name: "bash".to_string(),
                    arguments: r#"{"command":"ls"}"#.to_string(),
                    via_toolcall: false,
                }]),
                // The batch is announced up front (here a batch of one) so the
                // UI can show every requested call, the not-yet-run ones as
                // `⎿ Waiting…`, before they execute in order. See
                // `docs/tools/parallel-tools.md`.
                StreamEvent::ToolBatch(vec![ToolCallSummary {
                    name: "Bash".to_string(),
                    args: "ls".to_string(),
                }]),
                StreamEvent::ToolStart {
                    name: "Bash".to_string(),
                    args: "ls".to_string(),
                    detail: None,
                    arguments: Some(r#"{"command":"ls"}"#.to_string()),
                },
                StreamEvent::ToolEnd {
                    output: "ran bash".to_string(),
                    ok: true,
                    truncated: false,
                    run: crate::stream::ToolRun::default(),
                },
                StreamEvent::StreamDone,
            ]
        );
        assert_eq!(
            *rounds.borrow(),
            2,
            "a second round produced the final answer"
        );
    }

    #[test]
    fn a_split_outcome_resolves_answered_or_rejected_and_the_model_reads_the_context() {
        // The ask tool's resolutions (docs/tools/ask.md): the executor hands back a
        // display text + a different model-facing context. An ok outcome rides
        // ToolAnswered (green), a failed one ToolRejected (red) — never a
        // plain ToolEnd — and the stored tool result is the CONTEXT text.
        for (ok, expected) in [
            (
                true,
                StreamEvent::ToolAnswered {
                    display: "User answered Alter Zero's questions:\n· Q → A".to_string(),
                    result: r#"{"answers":{"Q":"A"}}"#.to_string(),
                    truncated: false,
                    run: crate::stream::ToolRun::default(),
                },
            ),
            (
                false,
                StreamEvent::ToolRejected {
                    display: "User answered Alter Zero's questions:\n· Q → A".to_string(),
                    result: r#"{"answers":{"Q":"A"}}"#.to_string(),
                    truncated: false,
                    // It ran and failed: the tool's own failure.
                    run: crate::stream::ToolRun {
                        error_kind: Some(crate::stream::ToolErrorKind::ToolError),
                        ..crate::stream::ToolRun::default()
                    },
                },
            ),
        ] {
            let (tx, mut rx) = unbounded_channel();
            let cancel = CancelToken::new();
            let rounds = RefCell::new(0);
            let calls = vec![call("c1", "askuserquestion", r#"{"questions":[]}"#)];
            let mut messages = vec![ChatMessage::user("ask me")];
            run_agent(
                &tx,
                &cancel,
                MAX_TOOL_ITERATIONS,
                &mut messages,
                |_msgs| {
                    let mut n = rounds.borrow_mut();
                    *n += 1;
                    if *n == 1 {
                        RoundOutcome::ToolCalls {
                            assistant: assistant_with(&calls),
                            calls: calls.clone(),
                            cut_off: false,
                        }
                    } else {
                        answered()
                    }
                },
                |_c, _sink| {
                    let outcome = ToolOutcome {
                        output: "User answered Alter Zero's questions:\n· Q → A".to_string(),
                        ok,
                        truncated: false,
                        background: None,
                        image: None,
                        image_withheld: false,
                        tasks: None,
                        context: None,
                        exit_code: None,
                        error_kind: None,
                        note: None,
                        started_by_user: false,
                    };
                    outcome.with_context(r#"{"answers":{"Q":"A"}}"#)
                },
                Vec::new,
                |_, _calls| Vec::new(),
                |_call, _force| Approval::Allow,
                &NoHooks,
                &no_sessions,
                no_precheck,
            );
            let events = unclocked(drain(&mut rx));
            assert!(
                events.contains(&expected),
                "ok={ok}: expected {expected:?} in {events:?}"
            );
            assert!(
                !events
                    .iter()
                    .any(|e| matches!(e, StreamEvent::ToolEnd { .. })),
                "a split outcome never resolves through ToolEnd: {events:?}"
            );
            // The stored tool result is the model-facing context text, not the
            // cell display — later rounds and the recorded conversation carry
            // what the model actually read.
            let result = messages
                .iter()
                .find(|m| m.tool_call_id.as_deref() == Some("c1"))
                .expect("the call was answered");
            assert_eq!(
                result.content,
                crate::llm::MessageContent::Text(r#"{"answers":{"Q":"A"}}"#.into())
            );
        }
    }

    #[test]
    fn a_tool_that_streams_output_emits_toolscreen_between_start_and_end() {
        // The executor's `on_output` sink surfaces as ToolScreen events strictly
        // between the call's ToolStart and ToolEnd, so the running cell tails the
        // output as it is produced. See `docs/tools/tool-streaming.md`.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "bash", r#"{"command":"printf 'a\nb\n'"}"#)];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("run it")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, sink| {
                sink(ToolProgress::Screen {
                    settled: "a\n",
                    live: "b",
                });
                sink(ToolProgress::Screen {
                    settled: "b\n",
                    live: "",
                });
                ToolOutcome::ok("Exit code: 0\na\nb")
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        let start = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolStart { .. }))
            .expect("the tool started");
        let end = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolEnd { .. }))
            .expect("the tool ended");
        let screens: Vec<(&str, &str)> = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ToolScreen { settled, live } => {
                    Some((settled.as_str(), live.as_str()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            screens,
            vec![("a\n", "b"), ("b\n", "")],
            "the sink's updates stream as ToolScreen: {events:?}"
        );
        let all_between = events
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, StreamEvent::ToolScreen { .. }))
            .all(|(i, _)| start < i && i < end);
        assert!(all_between, "live output streams between start and end");
    }

    #[test]
    fn a_terminal_backed_tool_streams_screen_and_title_events() {
        // A terminal session's live output and its refined header reach the
        // UI as ToolScreen and ToolTitle, between the call's start and end
        // (docs/tools/interactive-shell.md).
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "bash_session", r#"{"session_id":"b1"}"#)];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("wait on it")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, sink| {
                sink(ToolProgress::Title("sudo pacman -Syy"));
                sink(ToolProgress::Screen {
                    settled: ":: Synchronizing\n",
                    live: " extra  45%",
                });
                ToolOutcome::ok("Exit code: 0\n extra 100%")
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        let start = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolStart { .. }))
            .expect("the tool started");
        let end = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolEnd { .. }))
            .expect("the tool ended");
        let title = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolTitle(t) if t == "sudo pacman -Syy"))
            .expect("the refined header streamed");
        let screen = events
            .iter()
            .position(|e| {
                matches!(e, StreamEvent::ToolScreen { settled, live }
                    if settled == ":: Synchronizing\n" && live == " extra  45%")
            })
            .expect("the screen streamed");
        assert!(
            start < title && title < screen && screen < end,
            "{events:?}"
        );
    }

    #[test]
    fn a_multi_call_round_announces_the_whole_batch_before_running_any() {
        // A parallel batch: the model requests three calls at once. The loop
        // announces the whole batch (all three, in order, as the display
        // `(name, args)`) *before* the first ToolStart, so the UI can show every
        // call — the not-yet-run ones as `⎿ Waiting…` — then runs them in order.
        // See `docs/tools/parallel-tools.md`.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![
            call("c1", "bash", r#"{"command":"ping google.com"}"#),
            call("c2", "bash", r#"{"command":"ping facebook.com"}"#),
            call("c3", "bash", r#"{"command":"ping x.com"}"#),
        ];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("ping them")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |c, _sink| ToolOutcome::ok(format!("ran {}", c.arguments)),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        // Right after the round's identity (its own test), the batch is
        // announced, carrying all three calls in request order as their
        // header `(name, args)`.
        let summary = |cmd: &str| ToolCallSummary {
            name: "Bash".to_string(),
            args: cmd.to_string(),
        };
        assert!(
            matches!(events.first(), Some(StreamEvent::RoundCalls(round)) if round.len() == 3),
            "the round's identity leads: {events:?}"
        );
        assert_eq!(
            events.get(1),
            Some(&StreamEvent::ToolBatch(vec![
                summary("ping google.com"),
                summary("ping facebook.com"),
                summary("ping x.com"),
            ])),
            "the batch is announced next, with every call: {events:?}"
        );
        // Exactly one batch announce, then three Start/End pairs.
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, StreamEvent::ToolBatch(_)))
                .count(),
            1,
            "one batch announce for the round"
        );
        let starts = events
            .iter()
            .filter(|e| matches!(e, StreamEvent::ToolStart { .. }))
            .count();
        let ends = events
            .iter()
            .filter(|e| matches!(e, StreamEvent::ToolEnd { .. }))
            .count();
        assert_eq!((starts, ends), (3, 3), "all three calls run: {events:?}");
        // The announce precedes every ToolStart (nothing runs before the batch
        // is shown).
        let batch_pos = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolBatch(_)))
            .unwrap();
        let first_start = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolStart { .. }))
            .unwrap();
        assert!(
            batch_pos < first_start,
            "the batch is announced before any call starts"
        );
    }

    #[test]
    fn tool_results_are_appended_so_the_next_round_sees_them() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let seen_lens = RefCell::new(Vec::new());
        let calls = vec![call("c1", "read", r#"{"path":"a"}"#)];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("read a")],
            |msgs| {
                seen_lens.borrow_mut().push(msgs.len());
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::ok("file contents"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        drain(&mut rx);
        // Round 1 saw [user]; round 2 saw [user, assistant(tool_calls), tool].
        assert_eq!(*seen_lens.borrow(), vec![1, 3]);
    }

    #[test]
    fn a_failed_round_surfaces_an_error_and_stops() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("x")],
            |_msgs| RoundOutcome::Failed(LlmError::Http("boom".to_string())),
            |_c, _sink| panic!("no tools"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], StreamEvent::Error(m) if m.contains("boom")));
    }

    #[test]
    fn a_cancelled_round_streams_nothing() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("x")],
            |_msgs| RoundOutcome::Cancelled,
            |_c, _sink| panic!("no tools"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        assert!(drain(&mut rx).is_empty(), "a cancel is a silent stop");
    }

    #[test]
    fn a_cancel_before_the_first_round_streams_nothing() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        cancel.cancel();
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("x")],
            |_msgs| panic!("round should not run once cancelled"),
            |_c, _sink| panic!("no tools"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        assert!(drain(&mut rx).is_empty());
    }

    #[test]
    fn a_cancel_between_tools_stops_before_running_the_rest() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let calls = vec![
            call("c1", "bash", r#"{"command":"a"}"#),
            call("c2", "bash", r#"{"command":"b"}"#),
        ];
        let ran = RefCell::new(0);
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("x")],
            |_msgs| RoundOutcome::ToolCalls {
                assistant: assistant_with(&calls),
                calls: calls.clone(),
                cut_off: false,
            },
            |c, _sink| {
                *ran.borrow_mut() += 1;
                // Cancel after the first tool runs.
                cancel.cancel();
                ToolOutcome::ok(format!("ran {}", c.arguments))
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        assert_eq!(
            *ran.borrow(),
            1,
            "the second tool never ran after the cancel"
        );
        // The first tool's start/end were emitted, then a silent stop.
        let events = drain(&mut rx);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolStart { .. }))
        );
        assert!(!events.iter().any(|e| matches!(e, StreamEvent::StreamDone)));
    }

    #[test]
    fn a_call_the_cancel_left_unexecuted_is_answered_as_interrupted() {
        // The stored list stays well-formed after a cancel — every call
        // answered — and a call that never ran is answered the way the
        // transcript shows it, `Interrupted by user`: a subagent's chat
        // continuation resumes from this list, so its model reads what its
        // session view shows (docs/input/interrupt.md).
        let (tx, _rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let calls = vec![
            call("c1", "bash", r#"{"command":"a"}"#),
            call("c2", "bash", r#"{"command":"b"}"#),
        ];
        let mut messages = vec![ChatMessage::user("x")];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| RoundOutcome::ToolCalls {
                assistant: assistant_with(&calls),
                calls: calls.clone(),
                cut_off: false,
            },
            |_c, _sink| {
                cancel.cancel();
                ToolOutcome::error(crate::app::INTERRUPT_TOOL_OUTPUT)
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let results: Vec<&ChatMessage> = messages.iter().filter(|m| m.role == "tool").collect();
        assert_eq!(
            results,
            vec![
                &ChatMessage::tool_result("c1", crate::app::INTERRUPT_TOOL_OUTPUT),
                &ChatMessage::tool_result("c2", crate::app::INTERRUPT_TOOL_OUTPUT),
            ]
        );
    }

    #[test]
    fn the_call_cap_stops_a_runaway_loop() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let calls = vec![call("c", "bash", r#"{"command":"loop"}"#)];
        // Every round asks for another tool — the cap must break it.
        run_agent(
            &tx,
            &cancel,
            3,
            &mut vec![ChatMessage::user("x")],
            |_msgs| RoundOutcome::ToolCalls {
                assistant: assistant_with(&calls),
                calls: calls.clone(),
                cut_off: false,
            },
            |_c, _sink| ToolOutcome::ok("again"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        let errors: Vec<_> = events
            .iter()
            .filter(|e| matches!(e, StreamEvent::Error(_)))
            .collect();
        assert_eq!(errors.len(), 1);
        assert!(matches!(&errors[0], StreamEvent::Error(m) if m.contains("3 tool calls")));
        // Exactly 3 tool rounds ran.
        let ends = events
            .iter()
            .filter(|e| matches!(e, StreamEvent::ToolEnd { .. }))
            .count();
        assert_eq!(ends, 3);
    }

    #[test]
    fn the_limit_error_explains_itself_and_points_at_the_setting() {
        // The user meets this as a bare red notice with nothing else on the
        // row, so it has to carry the whole story: what stopped, why it
        // stopped, and how to change it (docs/config/settings.md).
        let msg = limit_error(5);
        assert!(
            msg.contains("5 tool calls"),
            "names the ceiling it hit: {msg}"
        );
        let row = crate::settings::SettingKey::MaxToolCalls.label();
        assert!(
            msg.contains(row),
            "names the setting row by its label: {msg}"
        );
        assert!(msg.contains("/settings"), "names the command: {msg}");
        // Lifting it is a value the row offers, by the name the row gives it.
        let unlimited = crate::settings::SessionSettings::default()
            .value_text(crate::settings::SettingKey::MaxToolCalls, None);
        assert!(
            msg.ends_with(&format!("or set it to \"{unlimited}\".")),
            "says how to lift the limit entirely: {msg}"
        );
    }

    #[test]
    fn the_refusal_states_the_fact_and_nothing_else() {
        // One line, in the cell AND in the context. The advice belongs to the
        // turn's closing error, which reaches the model too — a `Role::Error`
        // notice derives into an `[error] …` user entry (`crate::context`) —
        // so repeating it here would say the same thing twice, once per
        // refused sibling. A clamped batch of three would spend three
        // paragraphs of screen and of context window on it (docs/config/settings.md).
        assert_eq!(
            TOOL_LIMIT_OUTPUT,
            "Not run: this turn had already spent its tool-call limit."
        );
        for noise in ["/settings", "Max tool calls", "user"] {
            assert!(
                !TOOL_LIMIT_OUTPUT.contains(noise),
                "the advice lives in the closing error, not here: {noise:?}"
            );
        }
        // …and the closing error is where it does live.
        assert!(limit_error(5).contains("/settings"));
    }

    #[test]
    fn the_cap_counts_tool_calls_not_rounds() {
        // The user's report: "Max tool calls 5" still ran more than five.
        // A round can request a whole PARALLEL BATCH (docs/tools/parallel-tools.md),
        // so counting rounds lets one round spend the whole budget several
        // times over. The cap must bound the calls themselves.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let calls = vec![
            call("a", "bash", r#"{"command":"one"}"#),
            call("b", "bash", r#"{"command":"two"}"#),
            call("c", "bash", r#"{"command":"three"}"#),
        ];
        let mut messages = vec![ChatMessage::user("x")];
        run_agent(
            &tx,
            &cancel,
            5,
            &mut messages,
            |_msgs| RoundOutcome::ToolCalls {
                assistant: assistant_with(&calls),
                calls: calls.clone(),
                cut_off: false,
            },
            |_c, _sink| ToolOutcome::ok("again"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        let ran = events
            .iter()
            .filter(|e| matches!(e, StreamEvent::ToolEnd { ok: true, .. }))
            .count();
        // Round 1 spends 3 of the 5; round 2 can afford 2 of its 3, so the
        // third is refused and the turn ends. Exactly the budget, never more.
        assert_eq!(ran, 5, "a cap of 5 runs exactly 5 tool calls");
        let refused = events
            .iter()
            .filter(|e| {
                matches!(e, StreamEvent::ToolEnd { ok: false, output, .. }
                    if output == TOOL_LIMIT_OUTPUT)
            })
            .count();
        assert_eq!(refused, 1, "the over-budget call shows why it didn't run");
        assert!(
            matches!(events.last(), Some(StreamEvent::Error(m)) if m.contains("5 tool calls")),
            "the turn ends on the limit error: {:?}",
            events.last()
        );
        // Every requested call is answered, so the stored list stays valid for
        // a `/resume` or an agent continuation (strict providers reject an
        // assistant `tool_calls` message with a missing `tool` result).
        let requested: usize = messages.iter().map(|m| m.tool_calls.len()).sum();
        let answered = messages.iter().filter(|m| m.role == "tool").count();
        assert_eq!(
            requested, answered,
            "every tool_call has a matching tool result"
        );
    }

    #[test]
    fn a_zero_cap_means_no_limit() {
        // The `/settings` **Max tool calls** knob's default (docs/config/settings.md):
        // 0 lifts the backstop entirely, so a long agentic task is never cut
        // off mid-way. Run more rounds than any cap we offer, then finish.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c", "bash", r#"{"command":"step"}"#)];
        run_agent(
            &tx,
            &cancel,
            0,
            &mut vec![ChatMessage::user("x")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n <= 25 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::ok("done"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert!(
            !events.iter().any(|e| matches!(e, StreamEvent::Error(_))),
            "an uncapped run never trips the backstop"
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, StreamEvent::ToolEnd { .. }))
                .count(),
            25,
            "every round it asked for ran"
        );
        assert!(events.iter().any(|e| matches!(e, StreamEvent::StreamDone)));
    }

    #[test]
    fn a_final_answer_after_exactly_max_tool_calls_completes() {
        // The cap bounds TOOL CALLS, not the final answer (docs/tools/tools.md):
        // once the budget is spent the model still gets one more request, and
        // a plain-text reply there finishes the turn — only a further tool
        // request trips the error.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c", "bash", r#"{"command":"step"}"#)];
        run_agent(
            &tx,
            &cancel,
            2,
            &mut vec![ChatMessage::user("x")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n <= 2 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::ok("done"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert!(
            events.iter().any(|e| matches!(e, StreamEvent::StreamDone)),
            "a Complete round after max tool rounds still finishes: {events:?}"
        );
        assert!(
            !events.iter().any(|e| matches!(e, StreamEvent::Error(_))),
            "no cap error for a turn that answered: {events:?}"
        );
    }

    /// The plain text of a message, for order assertions.
    fn text_of(msg: &ChatMessage) -> String {
        match &msg.content {
            crate::llm::MessageContent::Text(t) => t.to_string(),
            crate::llm::MessageContent::Parts(_) => panic!("no multimodal messages here"),
        }
    }

    #[test]
    fn notices_posted_between_rounds_inject_as_user_messages() {
        // A background shell that exits mid-turn — killed by the model's own
        // bash `kill`, the manager's `x`, or a natural death — must reach the
        // model WITHIN the turn: the loop takes the pending notes at the top
        // of each round and appends each as a user-role message, after the
        // prior round's tool results (the same form `context_messages`
        // replays into later turns), so the very next request already carries
        // the outcome. See docs/tools/background.md.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "bash", r#"{"command":"kill 408085; sleep 1"}"#)];
        let seen_round2: RefCell<Vec<(String, String)>> = RefCell::new(Vec::new());
        let note = "[background] Background command \"Start the API server\" \
                    was terminated by a signal.";
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("kill the server")],
            |msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    *seen_round2.borrow_mut() =
                        msgs.iter().map(|m| (m.role.clone(), text_of(m))).collect();
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::ok("Exit code: 0"),
            || {
                // The exit landed while the kill command ran: the board has
                // the note by the time round 2's request is built.
                if *rounds.borrow() == 1 {
                    vec![PendingInput::Notice {
                        seq: 1,
                        text: note.to_string(),
                    }]
                } else {
                    Vec::new()
                }
            },
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        drain(&mut rx);
        let seen = seen_round2.borrow();
        assert_eq!(
            seen.last(),
            Some(&("user".to_string(), note.to_string())),
            "the note is the round's last message — a user-role entry after \
             the tool results: {seen:?}"
        );
        assert_eq!(
            seen.iter()
                .map(|(role, _)| role.as_str())
                .collect::<Vec<_>>(),
            vec!["user", "assistant", "tool", "user"],
            "user → assistant(tool_calls) → tool result → the injected note"
        );
    }

    #[test]
    fn a_taken_notice_is_announced_where_the_model_reads_it() {
        // The loop records a background notice in the conversation at the
        // point the agent takes it, not at whichever tool boundary the TUI
        // reaches first: a note that lands while the model is generating a
        // call reaches the model only AFTER that call's result, and recording
        // it in front of the call made the transcript (and every later
        // turn's context) claim the model ignored it. So the take is
        // announced on the reply channel, in order — after the round's tool
        // results, before anything the next round streams.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "bashsend", r#"{"session_id":"b1","input":"y"}"#)];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("remove it")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::ok("Exit code: 0"),
            || {
                if *rounds.borrow() == 1 {
                    vec![PendingInput::Notice {
                        seq: 7,
                        text: "[background] note".to_string(),
                    }]
                } else {
                    Vec::new()
                }
            },
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        let delivered = events
            .iter()
            .position(|event| *event == StreamEvent::NoticeDelivered { seq: 7 })
            .expect("the take is announced with the note's seq");
        let resolved = events
            .iter()
            .position(|event| matches!(event, StreamEvent::ToolEnd { .. }))
            .expect("the call resolved");
        assert!(
            resolved < delivered,
            "announced after the round's tool result, where the model reads it: {events:?}"
        );
        assert_eq!(
            events.last(),
            Some(&StreamEvent::StreamDone),
            "and before the next round's own events"
        );
    }

    #[test]
    fn a_notice_pending_at_turn_start_rides_the_first_round() {
        // A completion that landed between the turn's dispatch and its first
        // request is picked up at the very first loop top — the model needs
        // no tool round to hear about it.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let pending = RefCell::new(Some("[background] note".to_string()));
        let seen = RefCell::new(Vec::new());
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("hi")],
            |msgs| {
                *seen.borrow_mut() = msgs.iter().map(|m| (m.role.clone(), text_of(m))).collect();
                answered()
            },
            |_c, _sink| panic!("no tools requested"),
            || {
                pending
                    .borrow_mut()
                    .take()
                    .map(|text| PendingInput::Notice { seq: 1, text })
                    .into_iter()
                    .collect()
            },
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        drain(&mut rx);
        assert_eq!(
            *seen.borrow(),
            vec![
                ("user".to_string(), "hi".to_string()),
                ("user".to_string(), "[background] note".to_string()),
            ]
        );
    }

    #[test]
    fn a_steered_message_lands_in_the_next_rounds_context() {
        // The mid-turn queue's whole point (docs/input/queue.md): a message the user
        // submitted while the turn was running reaches the model at the next
        // ROUND boundary — right after the round's tool results — instead of
        // waiting for the turn to finish. It is a user-role message like any
        // other, and the loop is told it landed (`Steered`) so the inset
        // queued row can become a real user bubble.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        let seen_round2: RefCell<Vec<(String, String)>> = RefCell::new(Vec::new());
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("list the repo")],
            |msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    *seen_round2.borrow_mut() =
                        msgs.iter().map(|m| (m.role.clone(), text_of(m))).collect();
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::ok("Exit code: 0"),
            || {
                // Typed while the `ls` ran: waiting at the top of round 2.
                if *rounds.borrow() == 1 {
                    vec![PendingInput::User("also check the tests".to_string())]
                } else {
                    Vec::new()
                }
            },
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let seen = seen_round2.borrow();
        assert_eq!(
            seen.last(),
            Some(&("user".to_string(), "also check the tests".to_string())),
            "the steered message is the last thing round 2 sends"
        );
        assert!(
            seen.iter().any(|(role, _)| role == "tool"),
            "…and it sits after the round's tool result, not in front of it"
        );
        assert!(
            drain(&mut rx).contains(&StreamEvent::Steered {
                text: "also check the tests".to_string(),
            }),
            "the loop hears that the message was taken into the turn"
        );
    }

    #[test]
    fn a_notice_leads_a_steered_message_in_the_same_round() {
        // Both seams feed one round. A background completion is a *result* —
        // it belongs with the tool results it follows — while the user's own
        // message is the newest thing said, so it goes last.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let taken = RefCell::new(false);
        let seen = RefCell::new(Vec::new());
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("hi")],
            |msgs| {
                *seen.borrow_mut() = msgs.iter().map(|m| (m.role.clone(), text_of(m))).collect();
                answered()
            },
            |_c, _sink| panic!("no tools requested"),
            || {
                if std::mem::replace(&mut *taken.borrow_mut(), true) {
                    return Vec::new();
                }
                vec![
                    PendingInput::User("and deploy it".to_string()),
                    PendingInput::Notice {
                        seq: 1,
                        text: "[background] note".to_string(),
                    },
                ]
            },
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        assert_eq!(
            *seen.borrow(),
            vec![
                ("user".to_string(), "hi".to_string()),
                ("user".to_string(), "[background] note".to_string()),
                ("user".to_string(), "and deploy it".to_string()),
            ],
            "notices first, the user's own message last — whatever order they arrived in"
        );
        let events = drain(&mut rx);
        assert!(
            events.contains(&StreamEvent::Steered {
                text: "and deploy it".to_string(),
            }),
            "only the user's message is announced"
        );
        assert!(
            !events.contains(&StreamEvent::Steered {
                text: "[background] note".to_string(),
            }),
            "a background notice is not a user bubble"
        );
    }

    // ===== a call the app makes (docs/input/slash-skills.md) =====

    /// Drive one turn whose round tops take `pending`, an entry each, and
    /// whose model answers with `script`: the events, the message list every
    /// request carried, and the id of each call that ran.
    fn turn_taking(
        pending: Vec<Vec<PendingInput>>,
        script: Vec<RoundOutcome>,
        max_tool_calls: usize,
        hooks: &dyn HookSink,
        precheck: impl FnMut(&ToolCallRequest) -> Option<String>,
    ) -> (Vec<StreamEvent>, Vec<Vec<ChatMessage>>, Vec<String>) {
        let (tx, mut rx) = unbounded_channel();
        let mut pending = pending.into_iter();
        let mut script = script.into_iter();
        let mut requests = Vec::new();
        let mut ran = Vec::new();
        run_agent(
            &tx,
            &CancelToken::new(),
            max_tool_calls,
            &mut vec![ChatMessage::user("/alpha the parser")],
            |msgs| {
                requests.push(msgs.to_vec());
                script
                    .next()
                    .expect("the loop asked for a round past the script's end")
            },
            |c, _sink| {
                ran.push(c.id.clone());
                if c.arguments.contains("gone") {
                    return ToolOutcome::error("no such file\nand more of it");
                }
                ToolOutcome::ok(format!("ran {}", c.arguments))
            },
            || pending.next().unwrap_or_default(),
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            hooks,
            &no_sessions,
            precheck,
        );
        (drain(&mut rx), requests, ran)
    }

    /// The app's call for the skill `name`, under `id`: a message the turn
    /// opens on asked for it. The skill `gone` fails to load.
    fn starting(id: &str, name: &str) -> PendingInput {
        app_call(id, name, true)
    }

    /// [`starting`], for a message steered into the turn.
    fn steering(id: &str, name: &str) -> PendingInput {
        app_call(id, name, false)
    }

    fn app_call(id: &str, name: &str, opens: bool) -> PendingInput {
        let call = call(id, "skill", &format!(r#"{{"name":"{name}"}}"#));
        PendingInput::Start(AppCall { call, opens })
    }

    /// The ids of the calls `message` makes.
    fn called(message: &ChatMessage) -> Vec<&str> {
        message.tool_calls.iter().map(|c| c.id.as_str()).collect()
    }

    fn roles(messages: &[ChatMessage]) -> Vec<&str> {
        messages.iter().map(|m| m.role.as_str()).collect()
    }

    #[test]
    fn a_start_is_answered_before_the_model_is_asked_anything() {
        let (events, requests, ran) = turn_taking(
            vec![vec![starting("app1", "alpha")]],
            vec![answered()],
            MAX_TOOL_ITERATIONS,
            &NoHooks,
            no_precheck,
        );
        assert_eq!(ran, ["app1"]);
        // One request, and it already holds the call and its answer.
        assert_eq!(requests.len(), 1);
        assert_eq!(roles(&requests[0]), ["user", "assistant", "tool"]);
        assert_eq!(called(&requests[0][1]), ["app1"]);
        assert_eq!(requests[0][2].tool_call_id.as_deref(), Some("app1"));
        assert_eq!(text_of(&requests[0][2]), r#"ran {"name":"alpha"}"#);
        // The loop hears what it hears of any round, under the call's own id,
        // so the cell, the record and the replay need nothing of their own.
        let order: Vec<&str> = events
            .iter()
            .map(|event| match event {
                StreamEvent::RoundCalls(calls) => {
                    assert_eq!(calls.len(), 1);
                    assert_eq!(calls[0].id, "app1");
                    "round"
                }
                StreamEvent::ToolBatch(_) => "batch",
                StreamEvent::ToolStart { name, args, .. } => {
                    assert_eq!((name.as_str(), args.as_str()), ("Skill", "alpha"));
                    "start"
                }
                StreamEvent::ToolEnd { ok: true, .. } => "end",
                StreamEvent::StreamDone => "done",
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(order, ["round", "batch", "start", "end", "done"]);
    }

    #[test]
    fn starts_taken_together_are_one_round_with_one_call_a_skill() {
        // A batch queued with Tab goes out as one turn, and a round top can
        // take several steered messages: the calls share a round the way a
        // model's parallel calls do, after every message they came with.
        let (_, requests, ran) = turn_taking(
            vec![vec![
                starting("app1", "alpha"),
                PendingInput::User("/beta too".to_string()),
                starting("app2", "beta"),
                PendingInput::User("/alpha again".to_string()),
                starting("app3", "alpha"),
                PendingInput::Notice {
                    seq: 1,
                    text: "[background] note".to_string(),
                },
            ]],
            vec![answered()],
            MAX_TOOL_ITERATIONS,
            &NoHooks,
            no_precheck,
        );
        assert_eq!(ran, ["app1", "app2"], "the second alpha is the first's");
        assert_eq!(
            roles(&requests[0]),
            ["user", "user", "user", "user", "assistant", "tool", "tool"]
        );
        assert_eq!(text_of(&requests[0][1]), "[background] note");
        assert_eq!(called(&requests[0][4]), ["app1", "app2"]);
    }

    #[test]
    fn a_start_steered_into_a_turn_follows_the_round_that_was_running() {
        let working = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        let (events, requests, ran) = turn_taking(
            vec![
                Vec::new(),
                vec![
                    PendingInput::User("/beta now".to_string()),
                    steering("app1", "beta"),
                ],
            ],
            vec![
                RoundOutcome::ToolCalls {
                    assistant: assistant_with(&working),
                    calls: working,
                    cut_off: false,
                },
                answered(),
            ],
            MAX_TOOL_ITERATIONS,
            &NoHooks,
            no_precheck,
        );
        assert_eq!(ran, ["c1", "app1"]);
        assert_eq!(requests.len(), 2, "the start asked the model for nothing");
        assert_eq!(
            roles(&requests[1]),
            ["user", "assistant", "tool", "user", "assistant", "tool"]
        );
        // The queued row becomes a bubble before the skill's cell opens.
        let steered = events
            .iter()
            .position(|e| matches!(e, StreamEvent::Steered { .. }))
            .expect("announced");
        let opened = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolStart { name, .. } if name == "Skill"))
            .expect("the skill's cell");
        assert!(steered < opened, "{events:?}");
    }

    #[test]
    fn a_start_spends_none_of_the_turns_tool_calls() {
        // The ceiling bounds what the model does on its own. A turn allowed
        // one call still gets it after the user's own `/alpha`.
        let one = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        let (events, _, ran) = turn_taking(
            vec![vec![starting("app1", "alpha")]],
            vec![
                RoundOutcome::ToolCalls {
                    assistant: assistant_with(&one),
                    calls: one,
                    cut_off: false,
                },
                answered(),
            ],
            1,
            &NoHooks,
            no_precheck,
        );
        assert_eq!(ran, ["app1", "c1"]);
        assert_eq!(events.last(), Some(&StreamEvent::StreamDone));
        // …and one that has spent it can still be steered with a skill.
        let two = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        let (events, _, ran) = turn_taking(
            vec![Vec::new(), vec![steering("app1", "alpha")]],
            vec![
                RoundOutcome::ToolCalls {
                    assistant: assistant_with(&two),
                    calls: two,
                    cut_off: false,
                },
                answered(),
            ],
            1,
            &NoHooks,
            no_precheck,
        );
        assert_eq!(ran, ["c1", "app1"]);
        assert_eq!(events.last(), Some(&StreamEvent::StreamDone));
    }

    #[test]
    fn a_start_answers_to_the_hooks_but_not_to_the_precheck() {
        // The precheck turns away calls the model should not have made, a
        // user's own skill among them; this one the user made. A hook that
        // watches `Skill` watches it whoever calls.
        let hooks = FakeHooks::default();
        let (_, _, ran) = turn_taking(
            vec![vec![starting("app1", "alpha")]],
            vec![answered()],
            MAX_TOOL_ITERATIONS,
            &hooks,
            |_| Some("not yours to call".to_string()),
        );
        assert_eq!(ran, ["app1"]);
        assert_eq!(
            *hooks.seen.lock().expect("not poisoned"),
            [("skill".to_string(), r#"{"name":"alpha"}"#.to_string())]
        );
    }

    /// Hooks that refuse every call, saying why.
    fn refusing_hooks() -> FakeHooks {
        FakeHooks {
            pre: PreToolVerdict {
                blocked: Some("not on this branch".into()),
                ..PreToolVerdict::default()
            },
            ..FakeHooks::default()
        }
    }

    #[test]
    fn a_turn_whose_skill_does_not_load_ends_before_the_model_is_asked() {
        // docs/input/slash-skills.md *When a skill does not load*: the user
        // asked for the instructions, so a request without them is not the
        // one they sent. The notice says which skill and, on one line, why.
        let hooks = FakeHooks::default();
        let (events, requests, ran) = turn_taking(
            vec![vec![starting("app1", "gone")]],
            Vec::new(),
            MAX_TOOL_ITERATIONS,
            &hooks,
            no_precheck,
        );
        assert_eq!(ran, ["app1"]);
        assert!(requests.is_empty(), "{requests:?}");
        let notice = "Failed to load the skill gone, so the model wasn't asked: no such file";
        // The red cell stays above it, and the turn's end is an error's.
        let ends: Vec<_> = events
            .iter()
            .filter(|e| matches!(e, StreamEvent::ToolEnd { .. } | StreamEvent::Error(_)))
            .collect();
        assert!(
            matches!(
                ends[..],
                [StreamEvent::ToolEnd { ok: false, .. }, StreamEvent::Error(message)]
                    if message == notice
            ),
            "{events:?}"
        );
        assert_eq!(
            hooks.stop_failures(),
            [("unknown".to_string(), notice.to_string())]
        );
        // One a hook refused never loaded either.
        let (events, requests, ran) = turn_taking(
            vec![vec![starting("app1", "alpha")]],
            Vec::new(),
            MAX_TOOL_ITERATIONS,
            &refusing_hooks(),
            no_precheck,
        );
        assert!(ran.is_empty(), "{ran:?}");
        assert!(requests.is_empty(), "{requests:?}");
        assert_eq!(
            events.last(),
            Some(&StreamEvent::Error(
                "Failed to load the skill alpha, so the model wasn't asked: \
                 Blocked by PreToolUse hook: not on this branch"
                    .to_string()
            ))
        );
    }

    #[test]
    fn every_skill_a_turn_opens_on_has_to_load() {
        // Messages queued with Tab go out as one turn. The skill that loaded
        // keeps its cell, and the one that did not still ends the turn.
        let (events, requests, ran) = turn_taking(
            vec![vec![starting("app1", "alpha"), starting("app2", "gone")]],
            Vec::new(),
            MAX_TOOL_ITERATIONS,
            &NoHooks,
            no_precheck,
        );
        assert_eq!(ran, ["app1", "app2"]);
        assert!(requests.is_empty(), "{requests:?}");
        assert!(
            matches!(events.last(), Some(StreamEvent::Error(m)) if m.contains("the skill gone")),
            "{events:?}"
        );
    }

    #[test]
    fn a_steered_skill_that_does_not_load_leaves_the_turn_running() {
        // The work under way was not the user's to lose over it: the model
        // reads why, whether it had begun or was about to.
        for pending in [
            vec![vec![steering("app1", "gone")]],
            vec![Vec::new(), vec![steering("app1", "gone")]],
        ] {
            let work = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
            let (events, requests, _) = turn_taking(
                pending,
                vec![
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&work),
                        calls: work,
                        cut_off: false,
                    },
                    answered(),
                ],
                MAX_TOOL_ITERATIONS,
                &NoHooks,
                no_precheck,
            );
            assert_eq!(events.last(), Some(&StreamEvent::StreamDone), "{events:?}");
            assert_eq!(requests.len(), 2);
            assert!(
                requests[1]
                    .iter()
                    .any(|message| message.tool_call_id.as_deref() == Some("app1")
                        && text_of(message).contains("no such file")),
                "{:?}",
                requests[1]
            );
        }
    }

    #[test]
    fn a_skill_loaded_again_can_only_end_a_turn_the_model_has_not_seen() {
        // A compaction takes the instructions out, and the call is made again
        // (docs/input/slash-skills.md *After a compaction*). Before the first
        // request the turn still has nothing without them…
        let compacted = || RoundOutcome::Compacted(vec![ChatMessage::user("what is left")]);
        let (events, requests, _) = turn_taking(
            vec![
                vec![starting("app1", "alpha")],
                Vec::new(),
                vec![starting("app2", "gone")],
            ],
            vec![compacted()],
            MAX_TOOL_ITERATIONS,
            &NoHooks,
            no_precheck,
        );
        assert_eq!(requests.len(), 1, "the round that compacted instead");
        assert!(
            matches!(events.last(), Some(StreamEvent::Error(_))),
            "{events:?}"
        );
        // …and after it, work is under way.
        let work = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        let (events, requests, _) = turn_taking(
            vec![
                vec![starting("app1", "alpha")],
                Vec::new(),
                Vec::new(),
                vec![starting("app2", "gone")],
            ],
            vec![
                RoundOutcome::ToolCalls {
                    assistant: assistant_with(&work),
                    calls: work,
                    cut_off: false,
                },
                compacted(),
                answered(),
            ],
            MAX_TOOL_ITERATIONS,
            &NoHooks,
            no_precheck,
        );
        assert_eq!(events.last(), Some(&StreamEvent::StreamDone), "{events:?}");
        assert_eq!(requests.len(), 3);
    }

    #[test]
    fn a_start_is_no_progress_of_the_models() {
        // A model that keeps saying nothing is given up on after so many
        // replies in a row (docs/llm/unfinished-replies.md). What the user
        // starts in between is not an answer.
        let mut pending = Vec::new();
        for n in 0..=MAX_CONTINUATIONS {
            pending.push(vec![starting(&format!("app{n}"), &format!("s{n}"))]);
            pending.push(Vec::new());
        }
        let script = (0..=MAX_CONTINUATIONS).map(|_| reply("")).collect();
        let (events, _, ran) =
            turn_taking(pending, script, MAX_TOOL_ITERATIONS, &NoHooks, no_precheck);
        assert_eq!(ran.len(), MAX_CONTINUATIONS + 1);
        let message = unfinished_error(&Unfinished::Empty);
        assert!(
            matches!(events.last(), Some(StreamEvent::Error(m)) if *m == message),
            "{events:?}"
        );
    }

    #[test]
    fn a_cancelled_turn_takes_no_notices() {
        // The take sits AFTER the cancel check: an abandoned (Esc'd) turn's
        // detached thread must not steal notes owed to the boundary's
        // automatic follow-up turn.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        cancel.cancel();
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("x")],
            |_msgs| panic!("no round once cancelled"),
            |_c, _sink| panic!("no tools"),
            || panic!("no notice take once cancelled"),
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        assert!(drain(&mut rx).is_empty());
    }

    #[test]
    fn an_image_read_outcome_attaches_a_user_image_message_after_the_results() {
        // An image `read` (docs/tools/tools.md): the tool result stays the small
        // text while the pixels ride a follow-up USER message — the only
        // multimodal shape every OpenAI-compatible provider accepts
        // (tool-role messages reject image parts). With a sibling call in the
        // round, the results stay contiguous (strict providers require every
        // tool_call answered directly after the assistant message) and the
        // attachment follows them.
        use crate::llm::{ContentPart, MessageContent};
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![
            call("c1", "read", r#"{"path":"shot.png"}"#),
            call("c2", "bash", r#"{"command":"ls"}"#),
        ];
        let seen_round2: RefCell<Vec<ChatMessage>> = RefCell::new(Vec::new());
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("look at shot.png")],
            |msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    *seen_round2.borrow_mut() = msgs.to_vec();
                    answered()
                }
            },
            |c, _sink| {
                if c.name == "read" {
                    ToolOutcome::ok(
                        "Read image shot.png (PNG, 3x2, 90 B)\n\
                         The image is attached as the next user message.",
                    )
                    .with_image("data:image/png;base64,AAAA")
                } else {
                    ToolOutcome::ok("Exit code: 0\nfiles")
                }
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        drain(&mut rx);
        let seen = seen_round2.borrow();
        let roles: Vec<&str> = seen.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(
            roles,
            vec!["user", "assistant", "tool", "tool", "user"],
            "the results stay contiguous; the attachment follows them"
        );
        let attachment = seen.last().unwrap();
        let MessageContent::Parts(parts) = &attachment.content else {
            panic!("the attachment is a multimodal parts message: {attachment:?}");
        };
        assert_eq!(parts.len(), 2, "one text note + one image: {parts:?}");
        let ContentPart::Text { text, .. } = &parts[0] else {
            panic!("a text note leads: {parts:?}");
        };
        assert!(text.starts_with("[image] "), "got {text}");
        assert!(text.contains("shot.png"), "the note names the path: {text}");
        let ContentPart::ImageUrl { image_url } = &parts[1] else {
            panic!("the pixels follow the note: {parts:?}");
        };
        assert_eq!(&*image_url.url, "data:image/png;base64,AAAA");
        // The tool result itself stays the plain text the cell shows.
        assert_eq!(seen[2].role, "tool");
        assert!(
            matches!(&seen[2].content, MessageContent::Text(t) if t.starts_with("Read image ")),
            "the result content is the text facts: {:?}",
            seen[2]
        );
    }

    #[test]
    fn a_picture_withheld_from_a_blind_model_sends_the_note_the_replay_sends() {
        // docs/tools/imagegen.md: the executor keeps the pixels from a model that
        // can't see them, and the round carries the note degraded exactly as
        // every later turn's replay degrades it — so the next request starts
        // as this one did and the prompt cache holds.
        use crate::llm::MessageContent;
        let path = "/c/generated_images/s1/1.png";
        let fact = crate::llm::imagegen::format_generated("PNG", (8, 8), 90, path);
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "imagegen", r#"{"prompt":"a fox"}"#)];
        let seen_round2: RefCell<Vec<ChatMessage>> = RefCell::new(Vec::new());
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("draw a fox")],
            |msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    *seen_round2.borrow_mut() = msgs.to_vec();
                    answered()
                }
            },
            |_c, _sink| {
                ToolOutcome::ok(fact.clone())
                    .with_context(format!("{fact}\nThis model cannot see images."))
                    .with_image_withheld()
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        drain(&mut rx);
        let seen = seen_round2.into_inner();
        let roles: Vec<&str> = seen.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, vec!["user", "assistant", "tool", "user"]);
        // The replay: the recorded cell's attachment, built for the same
        // vision-less model.
        let (note, attached) = crate::llm::tools::recorded_attachment(
            crate::llm::imagegen::IMAGEGEN_TOOL_DISPLAY,
            "a fox",
            &fact,
        )
        .expect("a generated image replays an attachment");
        let replayed = super::super::backend::build_messages_for(
            Some(false),
            None,
            "",
            &[crate::context::ContextMessage {
                role: crate::context::ContextRole::User,
                text: note,
                images: vec![std::path::PathBuf::from(attached)],
                tool_calls: Vec::new(),
                tool_call_id: None,
            }],
            |_| None::<crate::images::AttachmentUrl>,
        );
        let live = seen.last().unwrap();
        assert!(
            matches!((&live.content, &replayed[0].content),
                (MessageContent::Text(live), MessageContent::Text(replay)) if live == replay),
            "live {:?} vs replay {:?}",
            live.content,
            replayed[0].content
        );
    }

    #[test]
    fn an_imageless_round_attaches_nothing() {
        // The zero-image path is byte-identical to before the feature.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "read", r#"{"path":"a.txt"}"#)];
        let seen_round2: RefCell<Vec<ChatMessage>> = RefCell::new(Vec::new());
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("read a.txt")],
            |msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    *seen_round2.borrow_mut() = msgs.to_vec();
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::ok("1 alpha"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        drain(&mut rx);
        let roles: Vec<String> = seen_round2
            .borrow()
            .iter()
            .map(|m| m.role.clone())
            .collect();
        assert_eq!(roles, vec!["user", "assistant", "tool"]);
    }

    #[test]
    fn a_backgrounded_outcome_emits_tool_backgrounded_and_still_feeds_the_result() {
        // `run_in_background` (or a Ctrl+B handoff): the executor returns a
        // background outcome — the loop resolves the cell via ToolBackgrounded
        // (never ToolEnd) while the launch text still becomes the tool-result
        // message the next round reads (docs/tools/background.md).
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let seen_lens = RefCell::new(Vec::new());
        let calls = vec![call(
            "c1",
            "bash",
            r#"{"command":"ping x.com","run_in_background":true}"#,
        )];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("ping in background")],
            |msgs| {
                seen_lens.borrow_mut().push(msgs.len());
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::backgrounded("bash_1", "Command running with ID: bash_1"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert!(
            events.iter().any(|e| matches!(
                e,
                StreamEvent::ToolBackgrounded { id, output, .. }
                    if id == "bash_1" && output.contains("bash_1")
            )),
            "the call resolves as backgrounded: {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolEnd { .. })),
            "no ToolEnd for a backgrounded call: {events:?}"
        );
        assert!(events.iter().any(|e| matches!(e, StreamEvent::StreamDone)));
        // Round 2 saw [user, assistant(tool_calls), tool result] — the loop kept going.
        assert_eq!(*seen_lens.borrow(), vec![1, 3]);
    }

    #[test]
    fn a_rejected_call_never_runs_but_still_resolves_red_for_the_user() {
        // The permission gate (docs/tools/permissions.md): the executor is never
        // reached, the cell still commits (Start + a red End carrying the
        // short display text), and the model reads the longer instruction.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "write", r#"{"path":"hello.py","content":"x"}"#)];
        let mut messages = vec![ChatMessage::user("write hello.py")];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| panic!("a rejected call must never execute"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Reject {
                display: "User rejected write to hello.py".to_string(),
                result: "The user doesn't want to proceed…".to_string(),
                kind: crate::stream::ToolErrorKind::Rejected,
            },
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolStart { .. })),
            "the cell is still announced: {events:?}"
        );
        // ToolRejected, not ToolEnd: it carries BOTH the cell text and the
        // model-facing result, so the recorded call keeps what the model read
        // and later turns replay it (docs/tools/permissions.md).
        assert!(
            events.iter().any(|e| matches!(
                e,
                StreamEvent::ToolRejected { display, result, .. }
                    if display == "User rejected write to hello.py"
                        && result == "The user doesn't want to proceed…"
            )),
            "…and resolves as a rejection carrying both texts: {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolEnd { .. })),
            "a refused call never ends like an executed one: {events:?}"
        );
        // The model's tool result is the longer instruction, not the cell text.
        let result = messages
            .iter()
            .find(|m| m.role == "tool")
            .expect("the call was answered");
        assert!(
            matches!(&result.content, crate::llm::MessageContent::Text(t)
                if t.starts_with("The user doesn't want to proceed")),
            "got {result:?}"
        );
        assert!(events.iter().any(|e| matches!(e, StreamEvent::StreamDone)));
    }

    #[test]
    fn a_session_calls_header_names_its_command_before_it_is_approved() {
        // The permission prompt names the program the keys go to; the cell
        // it sits under — announced before the prompt opens, and committed
        // red when the user says no, which never reaches the executor —
        // names it too, from the same lookup (docs/tools/bash-tools.md).
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call(
            "c1",
            crate::llm::tools::BASH_SEND_TOOL,
            r#"{"session_id":"b5xg4o2w0","input":"password123<Enter>"}"#,
        )];
        let mut messages = vec![ChatMessage::user("try password123")];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| panic!("a rejected call must never execute"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Reject {
                display: "User rejected input".to_string(),
                result: "The user doesn't want to proceed…".to_string(),
                kind: crate::stream::ToolErrorKind::Rejected,
            },
            &NoHooks,
            &|id: &str| (id == "b5xg4o2w0").then(|| "sudo pacman -Syy".to_string()),
            no_precheck,
        );
        let events = drain(&mut rx);
        let header = "sudo pacman -Syy ← password123⏎";
        assert!(
            events.iter().any(|e| matches!(
                e,
                StreamEvent::ToolBatch(items) if items.len() == 1 && items[0].args == header
            )),
            "announced by its command: {events:?}"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolStart { args, .. } if args == header)),
            "…and started so, refused or not: {events:?}"
        );
    }

    #[test]
    fn an_outcome_that_says_how_its_call_ran_leaves_its_note_on_the_cell() {
        // An executor can know something about how the call ran that its
        // cell should say — an image made by the older model
        // (docs/tools/imagegen.md). It rides the same ToolNote channel as an
        // approval's, after it, before the call resolves.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "imagegen", r#"{"prompt":"a fox"}"#)];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("draw a fox")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| {
                ToolOutcome::ok("Generated image (PNG, 2x2, 1 KB) saved to /g/1.png")
                    .with_note("Made with gpt-image-2 (Images 2.6 not available)")
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::AllowNoted {
                note: "Allowed by auto mode classifier".to_string(),
            },
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        let notes: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ToolNote(n) => Some(n.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            notes,
            [
                "Allowed by auto mode classifier",
                "Made with gpt-image-2 (Images 2.6 not available)"
            ]
        );
        let note = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolNote(n) if n.starts_with("Made with")))
            .expect("the outcome's note");
        let end = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolEnd { ok: true, .. }))
            .expect("the call resolves");
        assert!(
            note < end,
            "the note lands before the call resolves: {events:?}"
        );
    }

    #[test]
    fn a_noted_approval_emits_the_note_after_start_and_still_runs_the_call() {
        // The auto mode classifier's allow (docs/tools/permissions.md): the call
        // runs exactly like a plain Allow, with one extra ToolNote event
        // between its ToolStart and its execution so the resolved cell can
        // append the provenance row.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call("c1", "bash", r#"{"command":"ls -la"}"#)];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("list files")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::ok("Exit code: 0\ntotal 40"),
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::AllowNoted {
                note: "Allowed by auto mode classifier".to_string(),
            },
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        let start = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolStart { .. }))
            .expect("the call starts");
        let note = events
            .iter()
            .position(
                |e| matches!(e, StreamEvent::ToolNote(n) if n == "Allowed by auto mode classifier"),
            )
            .expect("the note is emitted");
        let end = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolEnd { ok: true, .. }))
            .expect("the call still runs to its end");
        assert!(start < note && note < end, "start → note → end: {events:?}");
        assert!(events.iter().any(|e| matches!(e, StreamEvent::StreamDone)));
    }

    #[test]
    fn approval_is_asked_before_the_tool_starts() {
        // Ordering matters: the prompt must appear with nothing running, so
        // the gate is consulted ahead of the ToolStart event.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let log: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());
        let calls = vec![call("c1", "bash", r#"{"command":"ls"}"#)];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("ls")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| {
                log.borrow_mut().push("execute");
                ToolOutcome::ok("files")
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| {
                log.borrow_mut().push("approve");
                Approval::Allow
            },
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        drain(&mut rx);
        assert_eq!(*log.borrow(), vec!["approve", "execute"]);
    }

    #[test]
    fn a_task_call_resolves_through_one_taskcall_event_and_no_cells() {
        // The task tools render no tool cell anywhere (docs/tools/task-tools.md):
        // no batch announcement, no Start/End pair — one TaskCall event
        // carrying the display header, the result text, and the post-call
        // snapshot. The result still feeds back as the tool message.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![call(
            "c1",
            "taskcreate",
            r#"{"subject":"Set up project structure","description":"d"}"#,
        )];
        let mut messages = vec![ChatMessage::user("plan it")];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |c, _sink| {
                let mut store = crate::tasks::TaskStore::new();
                let text = store.run_tool(&c.name, &c.arguments).unwrap();
                ToolOutcome::ok(text).with_tasks(store)
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| panic!("task calls never consult the permission gate"),
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert!(
            !events.iter().any(|e| matches!(
                e,
                StreamEvent::ToolBatch(_)
                    | StreamEvent::ToolStart { .. }
                    | StreamEvent::ToolEnd { .. }
            )),
            "no cell events for a task call: {events:?}"
        );
        let task_call = events
            .iter()
            .find(|e| matches!(e, StreamEvent::TaskCall { .. }))
            .expect("one TaskCall event");
        let StreamEvent::TaskCall {
            arguments,
            name,
            args,
            output,
            ok,
            tasks,
        } = task_call
        else {
            unreachable!()
        };
        assert_eq!(name, "TaskCreate");
        assert_eq!(args, "Set up project structure");
        assert_eq!(
            arguments, r#"{"subject":"Set up project structure","description":"d"}"#,
            "the raw arguments ride along so the context can replay the call"
        );
        assert_eq!(
            output,
            "Task #1 created successfully: Set up project structure"
        );
        assert!(ok);
        assert_eq!(tasks.tasks().len(), 1, "the post-call snapshot rides along");
        // The model still reads the result like any tool's.
        let result = messages
            .iter()
            .find(|m| m.tool_call_id.as_deref() == Some("c1"))
            .expect("the call was answered");
        assert_eq!(
            result.content,
            crate::llm::MessageContent::Text(
                "Task #1 created successfully: Set up project structure".into()
            )
        );
        assert!(events.iter().any(|e| matches!(e, StreamEvent::StreamDone)));
    }

    #[test]
    fn a_tool_round_announces_every_call_id_first_in_the_models_order() {
        // Before the batch announcement, the cells, or any result: the
        // round's calls of every kind — visible, task, refused ordinary —
        // under the ids the provider gave them, in the model's order
        // (docs/llm/prompt-caching.md).
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let calls = vec![
            call("call_bash", "bash", r#"{"command":"ls"}"#),
            call(
                "call_task",
                "taskupdate",
                r#"{"taskId":"1","status":"completed"}"#,
            ),
            call("call_read", "read", r#"{"path":"a.rs"}"#),
        ];
        let rounds = RefCell::new(0);
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("go")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |c, _sink| {
                if crate::tasks::is_task_tool(&c.name) {
                    ToolOutcome::ok("Updated task #1 status")
                        .with_tasks(crate::tasks::TaskStore::new())
                } else {
                    ToolOutcome::ok("fine")
                }
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        let StreamEvent::RoundCalls(round) = &events[0] else {
            panic!("the round is announced first: {events:?}");
        };
        let ids: Vec<&str> = round.iter().map(|call| call.id.as_str()).collect();
        assert_eq!(ids, ["call_bash", "call_task", "call_read"]);
        let names: Vec<&str> = round.iter().map(|call| call.name.as_str()).collect();
        assert_eq!(names, ["bash", "taskupdate", "read"]);
        assert!(
            matches!(events[1], StreamEvent::ToolBatch(_)),
            "the batch announcement follows: {events:?}"
        );
    }

    #[test]
    fn a_mixed_round_announces_only_the_visible_calls() {
        // [taskupdate, bash] in one round: the batch announcement carries the
        // bash call alone (a Waiting cell must never be created for an
        // invisible call), and the TaskCall resolves before the bash starts —
        // the model's own order.
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![
            call("c1", "taskupdate", r#"{"taskId":"1","status":"completed"}"#),
            call("c2", "bash", r#"{"command":"ls"}"#),
        ];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut vec![ChatMessage::user("go")],
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |c, _sink| {
                if crate::tasks::is_task_tool(&c.name) {
                    ToolOutcome::error("Task #1 not found")
                        .with_tasks(crate::tasks::TaskStore::new())
                } else {
                    ToolOutcome::ok("Exit code: 0")
                }
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        let batch = events
            .iter()
            .find_map(|e| match e {
                StreamEvent::ToolBatch(items) => Some(items.clone()),
                _ => None,
            })
            .expect("the visible call is announced");
        assert_eq!(batch.len(), 1, "only bash is announced: {batch:?}");
        assert_eq!(batch[0].name, "Bash");
        let task_pos = events
            .iter()
            .position(|e| matches!(e, StreamEvent::TaskCall { .. }))
            .expect("the task call resolves");
        let start_pos = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ToolStart { .. }))
            .expect("bash runs");
        assert!(
            task_pos < start_pos,
            "the task op lands before bash, the model's order: {events:?}"
        );
        // A failed op is still a TaskCall (red text for the model), never a
        // ToolEnd cell.
        assert!(matches!(
            &events[task_pos],
            StreamEvent::TaskCall { ok: false, .. }
        ));
    }

    #[test]
    fn a_task_call_past_the_budget_is_answered_without_any_event() {
        // Task calls spend the Max-tool-calls budget like every call; past it
        // they are answered with the limit text but — having no cell — emit
        // nothing (the refused-agent-call rule).
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let calls = vec![
            call("c1", "taskcreate", r#"{"subject":"a","description":"d"}"#),
            call("c2", "taskcreate", r#"{"subject":"b","description":"d"}"#),
        ];
        let mut messages = vec![ChatMessage::user("plan")];
        run_agent(
            &tx,
            &cancel,
            1,
            &mut messages,
            |_msgs| RoundOutcome::ToolCalls {
                assistant: assistant_with(&calls),
                calls: calls.clone(),
                cut_off: false,
            },
            |c, _sink| {
                let mut store = crate::tasks::TaskStore::new();
                let text = store.run_tool(&c.name, &c.arguments).unwrap();
                ToolOutcome::ok(text).with_tasks(store)
            },
            Vec::new,
            |_, _calls| Vec::new(),
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, StreamEvent::TaskCall { .. }))
                .count(),
            1,
            "only the affordable call ran: {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, StreamEvent::ToolStart { .. })),
            "the refused task call shows no cell: {events:?}"
        );
        let refused = messages
            .iter()
            .find(|m| m.tool_call_id.as_deref() == Some("c2"))
            .expect("the refused call is still answered");
        assert_eq!(
            refused.content,
            crate::llm::MessageContent::Text(TOOL_LIMIT_OUTPUT.into())
        );
    }

    #[test]
    fn agent_calls_route_to_the_launcher_and_results_keep_call_order() {
        let (tx, mut rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![
            call("c1", "agent", r#"{"description":"d","prompt":"p"}"#),
            call("c2", "bash", r#"{"command":"ls"}"#),
        ];
        let mut messages = vec![ChatMessage::user("go")];
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |c, _sink| {
                assert_eq!(c.name, "bash", "agent calls never reach the executor");
                ToolOutcome::ok("listing")
            },
            Vec::new,
            |_, agent_calls| {
                assert_eq!(agent_calls.len(), 1);
                assert_eq!(agent_calls[0].id, "c1");
                vec![("c1".to_string(), "agent result".to_string())]
            },
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let events = drain(&mut rx);
        // The ordinary batch announces only the bash call.
        assert!(events.iter().any(|e| matches!(
            e,
            StreamEvent::ToolBatch(items) if items.len() == 1 && items[0].name == "Bash"
        )));
        // The tool results append in the model's original call order.
        let results: Vec<(String, String)> = messages
            .iter()
            .filter(|m| m.role == "tool")
            .map(|m| {
                (
                    m.tool_call_id.clone().unwrap(),
                    match &m.content {
                        crate::llm::MessageContent::Text(t) => t.to_string(),
                        crate::llm::MessageContent::Parts(_) => String::new(),
                    },
                )
            })
            .collect();
        assert_eq!(
            results,
            vec![
                ("c1".to_string(), "agent result".to_string()),
                ("c2".to_string(), "listing".to_string()),
            ]
        );
    }

    #[test]
    fn the_launcher_is_handed_the_conversation_its_calls_were_made_in() {
        // A fork starts with the lead's conversation (docs/agents/fork-agent.md),
        // so the launcher gets the message list as the round's agent calls
        // find it: everything sent, then the round's own assistant message,
        // and no result yet for any of its calls.
        let (tx, _rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let rounds = RefCell::new(0);
        let calls = vec![
            call("c1", "bash", r#"{"command":"ls"}"#),
            call(
                "c2",
                "agent",
                r#"{"description":"d","prompt":"p","subagent_type":"fork"}"#,
            ),
        ];
        let mut messages = vec![ChatMessage::system("sys"), ChatMessage::user("go")];
        let sent = messages.clone();
        let handed: RefCell<Vec<ChatMessage>> = RefCell::new(Vec::new());
        run_agent(
            &tx,
            &cancel,
            MAX_TOOL_ITERATIONS,
            &mut messages,
            |_msgs| {
                let mut n = rounds.borrow_mut();
                *n += 1;
                if *n == 1 {
                    RoundOutcome::ToolCalls {
                        assistant: assistant_with(&calls),
                        calls: calls.clone(),
                        cut_off: false,
                    }
                } else {
                    answered()
                }
            },
            |_c, _sink| ToolOutcome::ok("listing"),
            Vec::new,
            |conversation, agent_calls| {
                handed.borrow_mut().extend_from_slice(conversation);
                agent_calls
                    .iter()
                    .map(|c| (c.id.clone(), "report".to_string()))
                    .collect()
            },
            |_call, _force| Approval::Allow,
            &NoHooks,
            &no_sessions,
            no_precheck,
        );
        let handed = handed.into_inner();
        assert_eq!(handed[..2], sent[..], "everything sent before the round");
        assert_eq!(
            handed[2..],
            [assistant_with(&calls)],
            "then the round's calls"
        );
    }
}
