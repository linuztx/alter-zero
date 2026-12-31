//! The tool-calling primitives — **pure and unit-tested** (see `docs/tools/tools.md`).
//!
//! This module holds everything the real backend needs to offer the model the
//! native shell (`docs/architecture/windows.md`) and `read` / `write` / `edit`
//! tools *except* the I/O itself:
//!
//! - the tool **definitions** ([`tool_specs`]) — the Chat Completions
//!   `{"type":"function", …}` entries sent in the request's `tools` array;
//! - the **argument** structs and their JSON parse ([`BashArgs`] etc.);
//! - the **edit engine** ([`apply_edit`]) — exact `old_string`→`new_string`
//!   replacement, Claude-Code's contract;
//! - the **read formatter** ([`format_read`]) — numbered lines in the same
//!   `{n:>W} {text}` gutter format as the write/edit bodies;
//! - a small line **diff** ([`diff_lines`]) driving the `(+A −D)` summaries and
//!   the diff-coloured cells;
//! - the header **summaries** ([`summarize_call`], [`display_name`]) and the
//!   model-facing **output framing**/**truncation** helpers.
//!
//! The boundary that actually runs a command and touches the filesystem is
//! [`crate::llm::exec`]; the loop that drives it is [`crate::llm::agent`].

use std::borrow::Cow;

use serde::Deserialize;
use serde_json::{Value, json};

/// How long a `bash` call waits for its command before it returns, when the
/// model names no `wait` (`docs/tools/bash-tools.md`) — long enough for a build or
/// a test run. Passing it never stops the command.
pub const BASH_DEFAULT_TIMEOUT_MS: u64 = 120_000;

/// The ceiling a model-supplied `wait` (or the old `timeout`) is clamped to.
pub const BASH_MAX_TIMEOUT_MS: u64 = 600_000;

/// The `read` tool's default line cap when the model omits `limit`.
pub const READ_DEFAULT_LIMIT: usize = 2_000;

/// How many bytes of a tool's output are retained and sent back to the model.
/// Bounds the token cost (and memory) of a chatty command; the dropped tail is
/// marked with a truncation notice. Mirrors codex's byte-capped exec output.
pub const TOOL_OUTPUT_MAX_BYTES: usize = 64 * 1024;

/// How many diff/body lines an `edit`/`write` cell's output shows before it is
/// summarised — keeps a large write from dumping the whole file back to the
/// model (and the TUI). The Ctrl+O view still shows what is retained.
pub const DIFF_MAX_LINES: usize = 400;

/// One tool call the model asked for, accumulated from the streamed
/// `tool_calls` deltas (see [`crate::llm::openai::ToolCallAccumulator`]).
/// `arguments` is the raw JSON string the model emitted — parsed per-tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCallRequest {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// The result of executing one tool: the `output` sent back to the model, the
/// `ok` outcome (green vs red cell), and whether the output was `truncated` at
/// the byte cap. Mirrors the `StreamEvent::ToolEnd` payload the loop emits —
/// except a `background: Some(id)` outcome, which the agent loop surfaces as
/// `StreamEvent::ToolBackgrounded` instead (see `docs/tools/background.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutcome {
    pub output: String,
    pub ok: bool,
    pub truncated: bool,
    /// `Some(task_id)` when the call resolved by moving to the background
    /// (`run_in_background`, or a Ctrl+B handoff): `output` then holds the
    /// model-facing launch text, and the cell renders the fixed backgrounded
    /// row. `None` for every normal outcome.
    pub background: Option<String>,
    /// `Some(data: URL)` when the tool read an image (the `read` tool on a
    /// png/jpg/jpeg/gif/webp): the pixels the agent loop attaches as a
    /// follow-up **user** message — never part of `output`, which stays the
    /// small human/model-readable text (byte-capped, cell-displayed,
    /// token-counted, session-recorded). See `docs/tools/tools.md`.
    pub image: Option<crate::images::AttachmentUrl>,
    /// The call made a picture the model cannot see — an `imagegen` call on a
    /// known non-vision model (`docs/tools/imagegen.md`): no [`Self::image`], and
    /// the agent loop sends the note the context replay degrades the
    /// attachment to, so every later turn's request starts as this one did.
    pub image_withheld: bool,
    /// `Some(snapshot)` when the call was a **task tool** op
    /// (`docs/tools/task-tools.md`): the post-call state of the shared task list,
    /// which `run_agent` surfaces as `StreamEvent::TaskCall` — the single
    /// event that replaces the `ToolStart`/`ToolEnd` pair for these calls —
    /// so the live checklist under the status line tracks every change.
    /// `None` for every other tool.
    pub tasks: Option<crate::tasks::TaskStore>,
    /// `Some(text)` when the **model-facing result differs from the displayed
    /// cell text**. The goal tools return JSON under a short status
    /// (`docs/slash-commands/goal.md`). Other examples are `write`/`edit`, whose cell
    /// keeps the numbered content or diff hunks while the model reads a
    /// one-line ack ([`write_ack`]/[`edit_ack`], `docs/tools/tools.md`); `skill`,
    /// whose cell is one green line over the rendered body
    /// (`docs/extensions/skills.md`); and `AskUserQuestion` (`docs/tools/ask.md`), where
    /// `output` is the committed cell's text (`User answered Alter
    /// Zero's questions:` over the `· Q → A` rows) while this is what the tool call
    /// returns to the model (the answers JSON, or the declined/chat
    /// stop-and-wait instruction). The agent loop surfaces the pair as
    /// `StreamEvent::ToolAnswered` (ok) / `ToolRejected` (not ok) instead of
    /// a plain `ToolEnd`, so the recorded call keeps both texts
    /// ([`crate::app::ToolCall::context_output`]). `None` for every ordinary
    /// outcome, whose display *is* what the model reads.
    pub context: Option<String>,
    /// The command's exit status, when it exited during the call — what the
    /// rollout's `tool` line records as `exit_code`
    /// (`docs/sessions/rollout-records.md`). Set wherever the executor learns one:
    /// the pipe runner, the terminal runner, a session call that saw the
    /// exit. `None` for every other outcome.
    pub exit_code: Option<i32>,
    /// Why the call failed, when the executor knows more than that it did —
    /// a command stopped at its time limit. A failed outcome that names none
    /// is the tool's own failure ([`ToolOutcome::run`]).
    pub error_kind: Option<crate::stream::ToolErrorKind>,
    /// `Some(text)` when the executor knows something about **how the call
    /// ran** that its cell should say — an image the older model made
    /// (`docs/tools/imagegen.md` *The model*). The agent loop raises it as a
    /// `StreamEvent::ToolNote`, the provenance channel an approval and a
    /// hook already use, so it is the resolved cell's dim `⎿` row, in the
    /// Ctrl+O transcript and the rollout too
    /// ([`crate::app::ToolCall::approval_note`]). `None` for every other
    /// outcome.
    pub note: Option<String>,
    /// Whether the user made the call themselves
    /// ([`crate::stream::ToolRun::started_by_user`]). Set by the backend that
    /// made it for them, never by an executor.
    pub started_by_user: bool,
}

impl ToolOutcome {
    /// A successful (green) result.
    #[must_use]
    pub fn ok(output: impl Into<String>) -> Self {
        Self {
            output: output.into(),
            ok: true,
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
        }
    }

    /// A failed (red) result — the message is what the model sees, so it can
    /// recover (codex's `RespondToModel`).
    #[must_use]
    pub fn error(output: impl Into<String>) -> Self {
        Self {
            output: output.into(),
            ok: false,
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
        }
    }

    /// A call resolved by moving to the background: `output` is the
    /// model-facing launch text (the interim-output path + completion
    /// promise). See `docs/tools/background.md`.
    #[must_use]
    pub fn backgrounded(id: impl Into<String>, output: impl Into<String>) -> Self {
        Self {
            output: output.into(),
            ok: true,
            truncated: false,
            background: Some(id.into()),
            image: None,
            image_withheld: false,
            tasks: None,
            context: None,
            exit_code: None,
            error_kind: None,
            note: None,
            started_by_user: false,
        }
    }

    /// Say how the call ran on its cell's dim row ([`Self::note`]).
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Mark the output as truncated at the byte cap.
    #[must_use]
    pub fn with_truncated(mut self, truncated: bool) -> Self {
        self.truncated = truncated;
        self
    }

    /// Attach an image's `data:` URL (the `read` tool's image branch).
    #[must_use]
    pub fn with_image(mut self, url: impl Into<crate::images::AttachmentUrl>) -> Self {
        self.image = Some(url.into());
        self
    }

    /// Mark a picture kept back from a model that cannot see one (the
    /// `image_withheld` field doc).
    #[must_use]
    pub const fn with_image_withheld(mut self) -> Self {
        self.image_withheld = true;
        self
    }

    /// Attach a model-facing result that differs from the displayed `output`
    /// (the `AskUserQuestion` resolutions — see the field doc).
    #[must_use]
    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// Attach a task tool op's post-call snapshot (the `tasks` field doc —
    /// `docs/tools/task-tools.md`).
    #[must_use]
    pub fn with_tasks(mut self, tasks: crate::tasks::TaskStore) -> Self {
        self.tasks = Some(tasks);
        self
    }

    /// What the **model** reads as this call's result — `context` when the
    /// display diverged from it, else the displayed `output` (the
    /// [`crate::app::ToolCall::context_text`] twin, on the outcome side).
    #[must_use]
    pub fn context_text(&self) -> &str {
        self.context.as_deref().unwrap_or(&self.output)
    }

    /// Record the command's exit status (the `exit_code` field doc).
    #[must_use]
    pub const fn with_exit_code(mut self, code: i32) -> Self {
        self.exit_code = Some(code);
        self
    }

    /// Name why the call failed (the `error_kind` field doc).
    #[must_use]
    pub const fn with_error_kind(mut self, kind: crate::stream::ToolErrorKind) -> Self {
        self.error_kind = Some(kind);
        self
    }

    /// How the call ran, for a call that ran for `elapsed`
    /// (`docs/sessions/rollout-records.md`): its exit code, the duration, and — for a
    /// failure — its kind, the tool's own failure when the executor named
    /// none. A success names no failure.
    #[must_use]
    pub fn run(&self, elapsed: std::time::Duration) -> crate::stream::ToolRun {
        crate::stream::ToolRun {
            exit_code: self.exit_code,
            duration_ms: Some(crate::stream::ToolRun::millis(elapsed)),
            error_kind: (!self.ok).then(|| {
                self.error_kind
                    .unwrap_or(crate::stream::ToolErrorKind::ToolError)
            }),
            started_by_user: self.started_by_user,
        }
    }
}

/// The native core tools, as Chat Completions function definitions. The
/// shell family follows the host (`docs/architecture/windows.md`); file tools
/// keep their places and schemas. Recorded tool names do not depend on this catalog.
#[must_use]
pub fn tool_specs() -> Vec<Value> {
    tool_specs_for(cfg!(windows))
}

fn tool_specs_for(windows: bool) -> Vec<Value> {
    let shell = if windows { POWERSHELL_TOOL } else { "bash" };
    let mut specs = vec![shell_spec(shell), read_spec(), write_spec(), edit_spec()];
    if !windows {
        specs.push(bash_send_spec());
    }
    specs.extend([
        shell_wait_spec(shell),
        shell_kill_spec(shell),
        shell_list_spec(shell),
    ]);
    specs
}

/// [`tool_specs`] plus the `agent` tool and its four companions — the
/// **main** backend's set when a subagent registry is attached
/// (`docs/agents/agent-tool.md`, `docs/agents/agent-tools.md`). A subagent itself never
/// gets any of them (no nesting, and no steering its siblings), so it keeps
/// [`tool_specs`] — or the reduced [`subagent_tool_specs`] its type allows.
#[must_use]
pub fn tool_specs_with_agents() -> Vec<Value> {
    let mut specs = tool_specs();
    specs.push(agent_spec());
    specs.extend(agent_companion_specs());
    specs
}

/// The `agent` tool's four companions, in definition order
/// (`docs/agents/agent-tools.md`): message an agent, read its progress, stop it,
/// list them.
#[must_use]
pub fn agent_companion_specs() -> Vec<Value> {
    vec![
        agent_send_spec(),
        agent_output_spec(),
        agent_kill_spec(),
        agent_list_spec(),
    ]
}

/// The built-in tool set a subagent is offered: [`tool_specs`] filtered by
/// its definition's `tools:` allowlist (`docs/agents/subagents.md`). Never includes
/// `agent` — agents don't nest, whatever a definition file says.
///
/// The order is the definition order, not the file's: two types with the same
/// set then send byte-identical specs, which is one less way a prompt cache
/// misses.
#[must_use]
pub fn subagent_tool_specs(tools: &crate::subagents::AgentTools) -> Vec<Value> {
    allowed_specs(tool_specs(), tools)
}

/// `specs` filtered by an agent definition's allowlist, so the `skill` spec
/// and this app's own for the MCP servers obey the file exactly as the
/// built-ins do. A `tools:` line that governed only the built-ins would be a
/// half-truth about what the agent can reach. The servers' own tools go by
/// the same list as they are made (`McpManager::tool_specs`).
#[must_use]
pub fn allowed_specs(specs: Vec<Value>, tools: &crate::subagents::AgentTools) -> Vec<Value> {
    specs
        .into_iter()
        .filter(|spec| {
            spec["function"]["name"]
                .as_str()
                .is_some_and(|name| tools.allows(name))
        })
        .collect()
}

/// The native core tool names offered, in definition order.
#[cfg(not(windows))]
pub const TOOL_NAMES: [&str; 8] = [
    SHELL_TOOL,
    "read",
    "write",
    "edit",
    BASH_SEND_TOOL,
    BASH_WAIT_TOOL,
    BASH_KILL_TOOL,
    BASH_LIST_TOOL,
];

/// The native core tool names offered, in definition order.
#[cfg(windows)]
pub const TOOL_NAMES: [&str; 7] = [
    SHELL_TOOL,
    "read",
    "write",
    "edit",
    POWERSHELL_WAIT_TOOL,
    POWERSHELL_KILL_TOOL,
    POWERSHELL_LIST_TOOL,
];

/// The Windows launcher wire name (`docs/architecture/windows.md`).
pub const POWERSHELL_TOOL: &str = "powershell";
/// The Windows wait companion's wire name.
pub const POWERSHELL_WAIT_TOOL: &str = "powershellwait";
/// The Windows kill companion's wire name.
pub const POWERSHELL_KILL_TOOL: &str = "powershellkill";
/// The Windows list companion's wire name.
pub const POWERSHELL_LIST_TOOL: &str = "powershelllist";

/// The launch tool offered on this host. Never use this to translate a recorded call.
pub const SHELL_TOOL: &str = if cfg!(windows) {
    POWERSHELL_TOOL
} else {
    "bash"
};

/// The display name of a Windows PowerShell launch.
pub const POWERSHELL_DISPLAY: &str = "PowerShell";
/// The display name of a wait on a captured session.
pub const POWERSHELL_WAIT_DISPLAY: &str = "PowerShellWait";
/// The display name of a captured session stop.
pub const POWERSHELL_KILL_DISPLAY: &str = "PowerShellKill";
/// The display name of a listing of captured sessions.
pub const POWERSHELL_LIST_DISPLAY: &str = "PowerShellList";

/// Is `name` a shell launcher (not a session companion), by literal wire name?
#[must_use]
pub fn is_shell_tool(name: &str) -> bool {
    matches!(name, "bash" | POWERSHELL_TOOL)
}

/// Resolve a recorded launcher's display name without depending on the host.
pub(crate) fn shell_launch_wire_name(display: &str) -> Option<&'static str> {
    match display {
        "Bash" => Some("bash"),
        POWERSHELL_DISPLAY => Some(POWERSHELL_TOOL),
        _ => None,
    }
}

/// Is `name` a Windows PowerShell launcher or companion, by literal wire name?
#[must_use]
pub fn is_powershell_family(name: &str) -> bool {
    matches!(
        name,
        POWERSHELL_TOOL | POWERSHELL_WAIT_TOOL | POWERSHELL_KILL_TOOL | POWERSHELL_LIST_TOOL
    )
}

/// The wire name of the tool that types into a running command
/// (`docs/tools/bash-tools.md`). `bash`'s companions are one lowercase word each —
/// the task tools' convention — so each display name lowercases to its wire
/// name.
pub const BASH_SEND_TOOL: &str = "bashsend";

/// The wire name of the tool that waits on a running command.
pub const BASH_WAIT_TOOL: &str = "bashwait";

/// The wire name of the tool that stops a running command.
pub const BASH_KILL_TOOL: &str = "bashkill";

/// The wire name of the tool that lists the running commands.
pub const BASH_LIST_TOOL: &str = "bashlist";

/// The display names the companions' cells show.
pub const BASH_SEND_DISPLAY: &str = "BashSend";
/// See [`BASH_SEND_DISPLAY`].
pub const BASH_WAIT_DISPLAY: &str = "BashWait";
/// See [`BASH_SEND_DISPLAY`].
pub const BASH_KILL_DISPLAY: &str = "BashKill";
/// See [`BASH_SEND_DISPLAY`].
pub const BASH_LIST_DISPLAY: &str = "BashList";

/// Is `name` one of the bash tools — `bash`, a companion, or the legacy
/// `bash_session` — by wire name (`docs/tools/bash-tools.md`)?
#[must_use]
pub fn is_bash_family(name: &str) -> bool {
    matches!(
        name,
        "bash" | BASH_SEND_TOOL | BASH_WAIT_TOOL | BASH_KILL_TOOL | BASH_LIST_TOOL
    ) || name == BASH_SESSION_TOOL_NAME
}

/// The wire name of the **legacy** interactive-session tool — four actions
/// in one call shape (`docs/tools/interactive-shell.md`). No longer offered, since
/// `bashsend`, `bashwait` and `bashkill` do one each (`docs/tools/bash-tools.md`),
/// but still executed: a resumed conversation may hold calls to it, and a
/// model may remember it.
pub const BASH_SESSION_TOOL_NAME: &str = "bash_session";

/// The display name a legacy `bash_session` cell's header shows. Not the
/// lowercase-fallback spelling of the wire name (`bash_session` has an
/// underscore), so the context replay maps it explicitly.
pub const BASH_SESSION_TOOL_DISPLAY: &str = "BashSession";

/// How long a legacy `bash_session` call waits for the command to respond
/// when the model names no `timeout`.
pub const SESSION_DEFAULT_TIMEOUT_MS: u64 = 10_000;

/// How long a `bashsend` call waits for the program to answer what it typed
/// — a REPL answers in well under it, and a call returns early the moment the
/// program waits again or exits. Not the model's to choose: a longer wait is
/// `bashwait`'s.
pub const SEND_WAIT_MS: u64 = 10_000;

/// The longest a `bash_session` header shows of the input it typed — the
/// terminal's echo, in the output below, shows all of it.
const SESSION_INPUT_SUMMARY_CHARS: usize = 120;

/// The most of a session's command a `bash_session` header shows
/// ([`session_title`]).
const SESSION_COMMAND_SUMMARY_CHARS: usize = 60;

/// The wire name of the subagent-launching tool (`docs/agents/agent-tool.md`).
pub const AGENT_TOOL_NAME: &str = "agent";

/// The wire name of the tool that messages an agent — a running one's next
/// step, or a finished one's resumed conversation (`docs/agents/agent-tools.md`).
/// `agent`'s companions are one lowercase word each, the bash companions'
/// convention, so each display name lowercases to its wire name.
pub const AGENT_SEND_TOOL: &str = "agentsend";

/// The wire name of the tool that reads an agent's progress.
pub const AGENT_OUTPUT_TOOL: &str = "agentoutput";

/// The wire name of the tool that stops an agent.
pub const AGENT_KILL_TOOL: &str = "agentkill";

/// The wire name of the tool that lists the session's agents.
pub const AGENT_LIST_TOOL: &str = "agentlist";

/// The display names the agent companions' cells show.
pub const AGENT_SEND_DISPLAY: &str = "AgentSend";
/// See [`AGENT_SEND_DISPLAY`].
pub const AGENT_OUTPUT_DISPLAY: &str = "AgentOutput";
/// See [`AGENT_SEND_DISPLAY`].
pub const AGENT_KILL_DISPLAY: &str = "AgentKill";
/// See [`AGENT_SEND_DISPLAY`].
pub const AGENT_LIST_DISPLAY: &str = "AgentList";

/// Is `name` one of `agent`'s companions, by wire name? Not `agent` itself:
/// a launch takes its own path through the loop (`run_agents`), while the
/// companions run as ordinary calls (`docs/agents/agent-tools.md`).
#[must_use]
pub fn is_agent_companion(name: &str) -> bool {
    matches!(
        name,
        AGENT_SEND_TOOL | AGENT_OUTPUT_TOOL | AGENT_KILL_TOOL | AGENT_LIST_TOOL
    )
}

/// The longest an `agentoutput` call waits for its agent to settle — the
/// bash tools' cap, in seconds.
pub const AGENT_WAIT_MAX_SECS: u64 = 600;

/// The most of an `agentsend` message its cell header shows — the
/// transcript, and the agent's own session view, have all of it.
const AGENT_MESSAGE_SUMMARY_CHARS: usize = 100;

/// The most of an agent's task a companion's header shows.
const AGENT_NAME_SUMMARY_CHARS: usize = 60;

/// The wire name of the ask-the-user tool (`docs/tools/ask.md`). Lowercase like
/// every other wire name — which is also what the context replay's
/// lowercasing fallback reproduces from the display name, so a replayed call
/// matches the offered spec.
pub const ASK_TOOL_NAME: &str = "askuserquestion";

/// The display name the ask tool's cell header shows while it runs; the
/// resolved cell replaces the whole header with the outcome headline
/// (`docs/tools/ask.md`).
pub const ASK_TOOL_DISPLAY: &str = "AskUserQuestion";

// Conversation goals keep the Codex wire names. The underscores are
// restored by context::wire_tool_name when replaying the recorded cell.
pub(crate) const GET_GOAL_TOOL: &str = "get_goal";
pub(crate) const CREATE_GOAL_TOOL: &str = "create_goal";
pub(crate) const UPDATE_GOAL_TOOL: &str = "update_goal";
pub(crate) const GET_GOAL_DISPLAY: &str = "GetGoal";
pub(crate) const CREATE_GOAL_DISPLAY: &str = "CreateGoal";
pub(crate) const UPDATE_GOAL_DISPLAY: &str = "UpdateGoal";

// Persistent mode's tools (docs/llm/persistent-mode.md). The message tool
// keeps codex's wire name, which a model's own instructions call it by.
pub(crate) const SEND_MESSAGE_TOOL: &str = "send_message_to_user_async";
pub(crate) const SLEEP_TOOL: &str = "sleep";
pub(crate) const CURRENT_TIME_TOOL: &str = "current_time";
pub(crate) const SEND_MESSAGE_DISPLAY: &str = "SendMessage";
pub(crate) const SLEEP_DISPLAY: &str = "Sleep";
pub(crate) const CURRENT_TIME_DISPLAY: &str = "CurrentTime";

pub(crate) fn is_persistent_tool(name: &str) -> bool {
    matches!(name, SEND_MESSAGE_TOOL | SLEEP_TOOL | CURRENT_TIME_TOOL)
}

/// Whether a call's cell is no sign that a goal moved on (`app::goal`):
/// reading the goal, reading the clock, waiting, and talking to the user.
pub(crate) fn is_no_progress(display: &str) -> bool {
    matches!(
        display,
        GET_GOAL_DISPLAY | SEND_MESSAGE_DISPLAY | SLEEP_DISPLAY | CURRENT_TIME_DISPLAY
    )
}

pub(crate) fn is_goal_tool(name: &str) -> bool {
    matches!(name, GET_GOAL_TOOL | CREATE_GOAL_TOOL | UPDATE_GOAL_TOOL)
}

/// The `AskUserQuestion` tool definition (`docs/tools/ask.md`) — offered only when
/// an [`crate::ask::AskGate`] is attached (`LlmBackend::with_ask`): without
/// one nobody could answer, so the tool isn't there to call. Subagents never
/// use it (they cannot talk to the user): a fork is offered it in the lead's
/// set, and its call is refused (`docs/agents/fork-agent.md`). The
/// description and schema follow
/// Claude Code's tool of the same purpose.
#[must_use]
pub fn ask_spec() -> Value {
    function_spec(
        ASK_TOOL_NAME,
        "Ask the user one to four multiple-choice questions and wait for the \
         answers. Use this when you are blocked on a decision that is genuinely \
         the user's to make: choosing between approaches, clarifying ambiguous \
         requirements, or picking an option you cannot resolve yourself. Each \
         question shows 2-4 options plus an automatic free-text entry — never \
         add a catch-all \"Other\" option yourself. The user may instead \
         decline or ask to chat; the result then tells you how to proceed. \
         Do not use this for questions you can answer by exploring the code, \
         or for permission to proceed with the obvious next step.",
        json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 4,
                    "description": "Questions to ask the user (1-4).",
                    "items": {
                        "type": "object",
                        "properties": {
                            "question": {
                                "type": "string",
                                "description": "The complete question to ask. Clear, \
                                    specific, ending with a question mark. If \
                                    multiSelect is true, phrase it accordingly."
                            },
                            "header": {
                                "type": "string",
                                "description": "Very short label for the \
                                    question (max 12 chars), e.g. \
                                    \"Auth method\", \"Library\"."
                            },
                            "options": {
                                "type": "array",
                                "minItems": 2,
                                "maxItems": 4,
                                "description": "The available choices (2-4). Distinct \
                                    and mutually exclusive unless multiSelect is \
                                    true. No 'Other' option — one is added \
                                    automatically.",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "label": {
                                            "type": "string",
                                            "description": "The concise display text \
                                                (1-5 words) the user picks."
                                        },
                                        "description": {
                                            "type": "string",
                                            "description": "What this option means or \
                                                implies — trade-offs, consequences."
                                        },
                                        "preview": {
                                            "type": "string",
                                            "description": "Optional content shown \
                                                beside the option — a code snippet \
                                                or mockup that helps compare \
                                                options."
                                        }
                                    },
                                    "required": ["label", "description"],
                                    "additionalProperties": false
                                }
                            },
                            "multiSelect": {
                                "type": "boolean",
                                "description": "Set to true to let the user select \
                                    several options. Defaults to false."
                            }
                        },
                        "required": ["question", "header", "options", "multiSelect"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["questions"],
            "additionalProperties": false
        }),
    )
}

/// The `Skill` tool definition (`docs/extensions/skills.md`) — offered only when a
/// **non-empty** [`crate::skills::SkillRegistry`] is attached
/// (`LlmBackend::with_skills`): with no skills on disk the tool has nothing
/// to load. Keep the matching-task, `/<name>` and `$<name>`, and load-once
/// guidance together and brief: this prose rides every request. The executor
/// enforces deduplication even when the model calls again
/// (`docs/extensions/skills.md`).
#[must_use]
pub fn skill_spec() -> Value {
    function_spec(
        crate::skills::SKILL_TOOL_NAME,
        "Load a skill's instructions before starting a matching task. Use only names \
         listed in the system-reminder. A user message that opens with `/<name>`, or \
         mentions `$<name>` (e.g. `$commit`), requests that skill. Load each skill \
         only once while its instructions remain in context. If already loaded, \
         follow them without calling this tool again.",
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "The skill name from the system-reminder."
                }
            },
            "required": ["name"],
            "additionalProperties": false
        }),
    )
}

/// The four task-list tool definitions (`docs/tools/task-tools.md`) — offered only
/// when a [`crate::tasks::TaskRegistry`] is attached
/// (`LlmBackend::with_tasks`): without one nobody holds the list. Subagents
/// never use them (the lead agent plans; subagents execute): a fork is
/// offered them in the lead's set, and its calls are refused
/// (`docs/agents/fork-agent.md`). The
/// descriptions and schemas follow Claude Code's tools of the same names,
/// **minus** the `owner` and `metadata` parameters — multi-agent-swarm and
/// arbitrary-blob concepts this single-agent TUI doesn't support.
#[must_use]
pub fn task_specs() -> Vec<Value> {
    vec![
        task_create_spec(),
        task_get_spec(),
        task_list_spec(),
        task_update_spec(),
    ]
}

fn task_create_spec() -> Value {
    function_spec(
        crate::tasks::TASK_CREATE_TOOL,
        "Create a task in the structured task list for this coding session. \
         Use it proactively for complex multi-step work (3+ distinct steps), \
         when the user asks for a todo list or gives several tasks, and to \
         capture follow-ups discovered mid-implementation. Skip it for a \
         single trivial task — just do that directly. Every task is created \
         pending; use taskupdate to track progress and wire dependencies. \
         Keep subjects short and actionable, in imperative form (\"Fix \
         authentication bug\").",
        json!({
            "type": "object",
            "properties": {
                "subject": {
                    "type": "string",
                    "description": "A brief title for the task, imperative \
                        form (e.g. \"Run tests\")."
                },
                "description": {
                    "type": "string",
                    "description": "What needs to be done."
                },
                "activeForm": {
                    "type": "string",
                    "description": "Present continuous form shown while the \
                        task is in_progress (e.g. \"Running tests\"). If \
                        omitted, the subject is shown instead."
                }
            },
            "required": ["subject", "description"],
            "additionalProperties": false
        }),
    )
}

fn task_get_spec() -> Value {
    function_spec(
        crate::tasks::TASK_GET_TOOL,
        "Retrieve a task by ID from the task list. Use it to read the full \
         requirements before starting work on a task, and verify its \
         blocked-by list is empty before beginning.",
        json!({
            "type": "object",
            "properties": {
                "taskId": {
                    "type": "string",
                    "description": "The ID of the task to retrieve."
                }
            },
            "required": ["taskId"],
            "additionalProperties": false
        }),
    )
}

fn task_list_spec() -> Value {
    function_spec(
        crate::tasks::TASK_LIST_TOOL,
        "List all tasks in the task list. Use it to check overall progress, \
         find the next available task (pending and unblocked), or spot \
         blocked work. Prefer working on tasks in ID order; use taskget for \
         one task's full details.",
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
    )
}

fn task_update_spec() -> Value {
    function_spec(
        crate::tasks::TASK_UPDATE_TOOL,
        "Update a task in the task list. Mark a task in_progress before you \
         start its work and completed IMMEDIATELY after finishing it — only \
         when fully accomplished (tests failing or a partial implementation \
         stay in_progress). Set status to \"deleted\" to remove a task that \
         is no longer relevant.",
        json!({
            "type": "object",
            "properties": {
                "taskId": {
                    "type": "string",
                    "description": "The ID of the task to update."
                },
                "subject": {
                    "type": "string",
                    "description": "New subject for the task."
                },
                "description": {
                    "type": "string",
                    "description": "New description for the task."
                },
                "activeForm": {
                    "type": "string",
                    "description": "Present continuous form shown while the \
                        task is in_progress."
                },
                "status": {
                    "type": "string",
                    "enum": ["pending", "in_progress", "completed", "deleted"],
                    "description": "New status for the task; \"deleted\" \
                        permanently removes it."
                },
                "addBlocks": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Task IDs that this task blocks."
                },
                "addBlockedBy": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Task IDs that block this task."
                }
            },
            "required": ["taskId"],
            "additionalProperties": false
        }),
    )
}

fn agent_spec() -> Value {
    function_spec(
        AGENT_TOOL_NAME,
        "Launch a subagent to handle a task autonomously. It runs its own tool \
         loop in this directory; its final message comes back as this tool's \
         result. Pick the subagent_type whose description fits the task — the \
         type decides which tools the agent has. A fork starts with this whole \
         conversation, so a short directive is enough; every other type starts \
         fresh and cannot see it, so give it a complete, self-contained prompt \
         and say what to return. Several calls in one message run \
         concurrently. Agents run in the background by default — the call \
         returns at once with the agent's id and you are notified when one \
         finishes; pass run_in_background false to wait for the result. A \
         finished agent keeps its context: agentsend continues it with a \
         follow-up instead of a new agent starting over.",
        json!({
            "type": "object",
            "properties": {
                "description": {
                    "type": "string",
                    "description": "A short (3-5 word) description of the task."
                },
                "prompt": {
                    "type": "string",
                    "description": "The task for the agent to perform."
                },
                "subagent_type": {
                    "type": "string",
                    "description": "Which agent type to launch — the available \
                        types and their tools are listed in the \
                        system-reminder. Defaults to \"general-purpose\"."
                },
                "run_in_background": {
                    "type": "boolean",
                    "description": "Set to false to run this agent \
                        synchronously. Defaults to true."
                }
            },
            "required": ["description", "prompt"],
            "additionalProperties": false
        }),
    )
}

/// The agent id parameter every agent companion takes — one wording, so the
/// specs cannot drift apart (the bash companions' `session_id_param`).
fn agent_id_param() -> Value {
    json!({
        "type": "string",
        "description": "The agent id an agent result named."
    })
}

/// `agentsend` (`docs/agents/agent-tools.md`): message an agent — a running one at
/// its next step, a finished one by resuming its conversation.
fn agent_send_spec() -> Value {
    function_spec(
        AGENT_SEND_TOOL,
        "Send a message to an agent. A running agent reads it after its \
         current step; a finished one resumes its conversation with it in the \
         background. Returns at once — you are notified when the agent \
         finishes. Use it to ask a follow-up or redirect an agent's work \
         rather than launching a new agent that starts over.",
        json!({
            "type": "object",
            "properties": {
                "agent_id": agent_id_param(),
                "message": {
                    "type": "string",
                    "description": "The message for the agent."
                }
            },
            "required": ["agent_id", "message"],
            "additionalProperties": false
        }),
    )
}

/// `agentoutput` (`docs/agents/agent-tools.md`): an agent's progress, optionally
/// waiting for it to settle.
fn agent_output_spec() -> Value {
    function_spec(
        AGENT_OUTPUT_TOOL,
        "Show an agent's progress: its state, the tool calls it has made, and \
         its final response once it finishes. `wait` blocks until the agent \
         finishes or the seconds pass — use it only when you need the result \
         to continue, since you are notified when an agent finishes anyway.",
        json!({
            "type": "object",
            "properties": {
                "agent_id": agent_id_param(),
                "wait": {
                    "type": "number",
                    "description": "Seconds to wait for the agent to finish: \
                        default 0 (just check), max 600."
                }
            },
            "required": ["agent_id"],
            "additionalProperties": false
        }),
    )
}

/// `agentkill` (`docs/agents/agent-tools.md`): stop a running agent, keeping its
/// conversation resumable.
fn agent_kill_spec() -> Value {
    function_spec(
        AGENT_KILL_TOOL,
        "Stop a running agent and whatever it is doing. Its conversation is \
         kept: agentsend resumes it with new instructions.",
        json!({
            "type": "object",
            "properties": {
                "agent_id": agent_id_param()
            },
            "required": ["agent_id"],
            "additionalProperties": false
        }),
    )
}

/// `agentlist` (`docs/agents/agent-tools.md`): the session's agents.
fn agent_list_spec() -> Value {
    function_spec(
        AGENT_LIST_TOOL,
        "List this session's agents: each one's id, type, task, state, \
         running time and tool uses.",
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
    )
}

/// The Chat Completions `{"type":"function", …}` entry every tool def uses —
/// `pub(crate)` so the MCP manager can build specs for dynamically-discovered
/// tools in exactly this shape (`docs/extensions/mcp.md`).
pub(crate) fn function_spec(name: &str, description: &str, parameters: Value) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": parameters,
        }
    })
}

fn shell_spec(name: &str) -> Value {
    let description = if name == POWERSHELL_TOOL {
        "Run a script in Windows PowerShell in the working directory, without profiles. \
         Captures stdout and stderr and returns on exit (`Exit code: N` over the output) \
         or after `wait` seconds. A script still running goes on as a session: wait on it \
         with powershellwait, stop it with powershellkill, or find it with powershelllist.\n\
         - This tool is non-interactive and cannot accept input. Use a separate terminal \
         for prompts or full-screen programs.\n\
         - `wait: 0` starts the script in the background; you are notified when it exits. \
         A trailing `&` is not a background shortcut.\n\
         - Prefer the `read` tool to inspect files. Long captured output may be truncated."
    } else {
        "Run a command with bash in a terminal of its own, in the working \
         directory. Returns when the command exits (`Exit code: N` over its \
         output), stops to wait for input, or `wait` seconds pass; a command \
         still running then goes on as a session — answer it with bashsend, \
         wait on it with bashwait, stop it with bashkill.\n\
         - Prefer the `read` tool over `cat` to inspect files.\n\
         - Prefer a non-interactive flag (`-y`, `--yes`) when a command has \
         one.\n\
         - `wait: 0` starts a long-running command — a dev server, a watch \
         build — in the background; you are notified when it exits.\n\
         - Long output keeps its start and end, and names a file holding all \
         of it."
    };
    function_spec(
        name,
        description,
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The command to run."
                },
                "wait": {
                    "type": "number",
                    "description": "Seconds to wait before returning: default \
                        120, max 600. The command is not stopped when they \
                        pass; 0 returns at once."
                },
                "description": {
                    "type": "string",
                    "description": "What the command does in 5-10 words \
                        (e.g. \"Start the dev server\")."
                }
            },
            "required": ["command"],
            "additionalProperties": false
        }),
    )
}

/// The session id parameter every companion takes, by launcher wire name.
fn session_id_param(shell: &str) -> Value {
    json!({
        "type": "string",
        "description": format!("The session id a {shell} result named.")
    })
}

/// `bashsend` (`docs/tools/bash-tools.md`): type into a command `bash` left
/// running, and read its answer.
fn bash_send_spec() -> Value {
    function_spec(
        BASH_SEND_TOOL,
        "Type into a running session and return what it printed in answer.\n\
         - A newline presses Enter; name other keys in angle brackets: \
         <Enter> <Tab> <Esc> <BS> <Up> <Down> <Left> <Right> <PageUp> <C-c> \
         <C-d> <C-z> <M-x> <F1>…\n\
         - Answer one prompt per call, ending it with <Enter>, and read what \
         it asks next.\n\
         - In a full-screen program each key acts at once: send `q`, <Down> \
         or <F7> alone, not `q<Enter>`, and read a key bar's `7Mkdir` as \
         <F7>.\n\
         - Never guess a password or secret you were not given — ask the \
         user.",
        json!({
            "type": "object",
            "properties": {
                "session_id": session_id_param("bash"),
                "input": {
                    "type": "string",
                    "description": "What to type, e.g. \"y<Enter>\", \
                        \"print(2 + 2)<Enter>\", \"<Down><Enter>\", \"<C-c>\"."
                }
            },
            "required": ["session_id", "input"],
            "additionalProperties": false
        }),
    )
}

/// Wait on a running command. Captured sessions never stop to ask for input.
fn shell_wait_spec(shell: &str) -> Value {
    let windows = shell == POWERSHELL_TOOL;
    let description = if windows {
        "Wait on a running PowerShell session and return what it printed since your last look. \
         The wait ends when the session exits or `wait` seconds pass. Silence does not end \
         the wait; `wait: 0` just checks."
    } else {
        "Wait on a running session and return what it printed since your \
         last look — once it exits, stops to wait for input, or `wait` \
         seconds pass. Silence does not end the wait, so one call waits out a \
         long build; `wait: 0` just checks."
    };
    function_spec(
        if windows {
            POWERSHELL_WAIT_TOOL
        } else {
            BASH_WAIT_TOOL
        },
        description,
        json!({
            "type": "object",
            "properties": {
                "session_id": session_id_param(shell),
                "wait": {
                    "type": "number",
                    "description": "Seconds to wait at most: default 120, \
                        max 600."
                }
            },
            "required": ["session_id"],
            "additionalProperties": false
        }),
    )
}

/// Stop a running command and its descendants.
fn shell_kill_spec(shell: &str) -> Value {
    function_spec(
        if shell == POWERSHELL_TOOL {
            POWERSHELL_KILL_TOOL
        } else {
            BASH_KILL_TOOL
        },
        "Stop a running session and everything it started. Only to abandon a \
         command — one that finishes exits by itself.",
        json!({
            "type": "object",
            "properties": {
                "session_id": session_id_param(shell)
            },
            "required": ["session_id"],
            "additionalProperties": false
        }),
    )
}

/// List the running commands; only Unix sessions have an input state.
fn shell_list_spec(shell: &str) -> Value {
    let windows = shell == POWERSHELL_TOOL;
    let description = if windows {
        "List running PowerShell sessions with each session's id, command and running time."
    } else {
        "List the running sessions: each one's id, command, running time, \
         and whether it waits for input."
    };
    function_spec(
        if windows {
            POWERSHELL_LIST_TOOL
        } else {
            BASH_LIST_TOOL
        },
        description,
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
    )
}

fn read_spec() -> Value {
    function_spec(
        "read",
        "Read a file. A text file returns its contents with 1-based line \
         numbers — up to 2000 lines by default; use `offset`/`limit` to page \
         through a large file. An image file (png/jpg/jpeg/gif/webp) is \
         attached to the conversation so you can see it (`offset`/`limit` \
         are ignored for images).",
        json!({
            "type": "object",
            "properties": {
                "file_path": {
                    "type": "string",
                    "description": "The absolute path to the file to read."
                },
                "offset": {
                    "type": "number",
                    "description": "1-based line number to start reading from. \
                        Omit to start at the beginning."
                },
                "limit": {
                    "type": "number",
                    "description": "Maximum number of lines to read."
                }
            },
            "required": ["file_path"],
            "additionalProperties": false
        }),
    )
}

fn write_spec() -> Value {
    function_spec(
        "write",
        "Write text to a file, creating it (and any missing parent directories) \
         or overwriting it entirely. Prefer the `edit` tool for changing part of \
         an existing file; use `write` for new files or full rewrites. Returns a \
         one-line confirmation: the content you sent stays in the conversation, \
         so do not read the file back to check it.",
        json!({
            "type": "object",
            "properties": {
                "file_path": {
                    "type": "string",
                    "description": "The absolute path to the file to write \
                        (must be absolute, not relative)."
                },
                "content": {
                    "type": "string",
                    "description": "The full contents to write to the file."
                }
            },
            "required": ["file_path", "content"],
            "additionalProperties": false
        }),
    )
}

fn edit_spec() -> Value {
    function_spec(
        "edit",
        "Replace an exact substring in a file. `old_string` must appear exactly \
         once (include enough surrounding context to make it unique) unless \
         `replace_all` is true. Read the file first so `old_string` matches the \
         current contents verbatim, including whitespace and indentation. Returns \
         a one-line confirmation: the strings you sent stay in the conversation, \
         so do not read the file back to check it.",
        json!({
            "type": "object",
            "properties": {
                "file_path": {
                    "type": "string",
                    "description": "The absolute path to the file to modify."
                },
                "old_string": {
                    "type": "string",
                    "description": "The exact text to replace."
                },
                "new_string": {
                    "type": "string",
                    "description": "The text to replace it with."
                },
                "replace_all": {
                    "type": "boolean",
                    "description": "Replace every occurrence instead of requiring \
                        a unique match. Defaults to false."
                }
            },
            "required": ["file_path", "old_string", "new_string"],
            "additionalProperties": false
        }),
    )
}

/// Parsed `agent` arguments (`docs/agents/agent-tool.md`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AgentArgs {
    pub description: String,
    pub prompt: String,
    /// The specialized type (default `general-purpose`).
    #[serde(default)]
    pub subagent_type: Option<String>,
    /// The schema default is **true** — background launch.
    #[serde(default)]
    pub run_in_background: Option<bool>,
}

impl AgentArgs {
    /// The effective subagent type.
    #[must_use]
    pub fn agent_type(&self) -> &str {
        self.subagent_type
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or(crate::agents::GENERAL_PURPOSE)
    }

    /// The effective background flag (the schema default is `true`).
    #[must_use]
    pub fn background(&self) -> bool {
        self.run_in_background.unwrap_or(true)
    }
}

/// Parsed `agentsend` arguments (`docs/agents/agent-tools.md`). The id takes the
/// short names a model reaches for too, and the message the words a model
/// uses for one — a call whose intent is plain is not refused over a
/// spelling (the bash companions' rule).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AgentSendArgs {
    #[serde(alias = "id", alias = "agentId", alias = "agent")]
    pub agent_id: String,
    #[serde(alias = "text", alias = "prompt", alias = "input")]
    pub message: String,
}

impl AgentSendArgs {
    /// The id as named, its surrounding whitespace dropped.
    #[must_use]
    pub fn id(&self) -> &str {
        self.agent_id.trim()
    }
}

/// Parsed `agentoutput` arguments (`docs/agents/agent-tools.md`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AgentOutputArgs {
    #[serde(alias = "id", alias = "agentId", alias = "agent")]
    pub agent_id: String,
    /// Seconds to wait for the agent to settle; absent or `0` just looks.
    #[serde(default, deserialize_with = "lenient::count")]
    pub wait: Option<u64>,
}

impl AgentOutputArgs {
    /// The id as named, its surrounding whitespace dropped.
    #[must_use]
    pub fn id(&self) -> &str {
        self.agent_id.trim()
    }

    /// The effective wait in milliseconds: the `wait` in seconds, none by
    /// default, at most [`AGENT_WAIT_MAX_SECS`].
    #[must_use]
    pub fn wait_ms(&self) -> u64 {
        self.wait
            .unwrap_or(0)
            .min(AGENT_WAIT_MAX_SECS)
            .saturating_mul(1000)
    }
}

/// Parsed arguments of a companion that names an agent and nothing else
/// (`agentkill`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AgentIdArgs {
    #[serde(alias = "id", alias = "agentId", alias = "agent")]
    pub agent_id: String,
}

impl AgentIdArgs {
    /// The id as named, its surrounding whitespace dropped.
    #[must_use]
    pub fn id(&self) -> &str {
        self.agent_id.trim()
    }
}

/// An `agentoutput` call's wait in milliseconds, read off its recorded
/// arguments — [`AgentOutputArgs::wait_ms`]'s rule, so the running cell's
/// clock names exactly what the executor waits (`bash_wait_ms`'s twin).
/// Arguments that don't parse — or none at all — wait nothing.
#[must_use]
pub fn agent_output_wait_ms(arguments: Option<&str>) -> u64 {
    arguments
        .and_then(|arguments| parse_args::<AgentOutputArgs>(arguments).ok())
        .map_or(0, |args| args.wait_ms())
}

/// Parsed shell launch arguments (`docs/tools/bash-tools.md`,
/// `docs/architecture/windows.md`). PowerShell uses the raw `command` field
/// and [`Self::explicit_background`], never the Bash `&` shortcut.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BashArgs {
    pub command: String,
    /// Seconds to wait before the call returns; `0` starts the command in
    /// the background. Passing it never stops the command.
    #[serde(default, deserialize_with = "lenient::count")]
    pub wait: Option<u64>,
    /// The spelling before `wait` — **milliseconds** (`timeout`, and
    /// `timeout_ms` before that). No longer offered, still read: a hook's
    /// `updatedInput`, an older fixture, a model's habit.
    #[serde(default, alias = "timeout_ms", deserialize_with = "lenient::count")]
    pub timeout: Option<u64>,
    /// The spelling before `wait: 0` — no longer offered, still read.
    #[serde(default, deserialize_with = "lenient::flag")]
    pub run_in_background: bool,
    /// A short human description, shown in the UI and completion notices.
    #[serde(default)]
    pub description: Option<String>,
}

impl BashArgs {
    /// Does the call start its command **in the background** — `wait: 0`,
    /// the old `run_in_background: true`, or a command ending in a lone `&`
    /// (which is what the model asked for: a shell that exits at once would
    /// otherwise stop what it started)?
    #[must_use]
    pub fn background(&self) -> bool {
        self.wait == Some(0)
            || self.run_in_background
            || super::left_behind::without_last_ampersand(&self.command).is_some()
    }

    /// Did the call ask for the background in so many words — `wait: 0`,
    /// or the old `run_in_background: true` — rather than with a trailing
    /// `&` alone?
    #[must_use]
    pub fn explicit_background(&self) -> bool {
        self.wait == Some(0) || self.run_in_background
    }

    /// The command as it runs: a lone trailing `&` dropped, since the call
    /// is then a background launch ([`BashArgs::background`]).
    #[must_use]
    pub fn command(&self) -> Cow<'_, str> {
        without_trailing_ampersand(&self.command)
    }

    /// How long a foreground call waits, in milliseconds
    /// (`effective_bash_wait_ms`).
    #[must_use]
    pub fn wait_ms(&self) -> u64 {
        effective_bash_wait_ms(self.wait, self.timeout)
    }
}

/// What a `bash` call's model-facing result gains when the command left a
/// process running — `server & …` — that stopped with the command
/// (docs/tools/bash-tools.md). Worded to hold for a job that had already
/// finished too, which the command's words alone cannot tell apart
/// (`left_behind::leaves_a_job`).
pub const REAPED_NOTE: &str = "Note: anything this command left running in the background (`&`) \
    was stopped when it finished. To keep a process running, start it in its own bash call \
    with wait: 0.";

/// What it gains when the command sent output through a `>(…)` that was
/// stopped with it (`left_behind::cuts_a_substitution`): the pipe it could
/// have used is waited for. Not `; wait`, which never ends behind an
/// `exec > >(…)`, whose reader waits for the shell.
pub const SUBSTITUTION_NOTE: &str = "Note: what a `>(…)` runs is stopped when the command \
    finishes, so output sent through it may be missing. Use a pipe instead (`| tee log`).";

/// `command` without a trailing `&` — for a command about to run in the
/// background anyway, where the `&` would background it a second time: the
/// task's own shell would exit at once and the task's reap would stop what
/// it started. Only a lone `&` that the shell would take for the end of the
/// command (`left_behind::without_last_ampersand`); `&&`, an escaped `\&`, a
/// redirection's `>&` and one in a comment, a quote or a heredoc are left as
/// they are.
#[must_use]
pub fn without_trailing_ampersand(command: &str) -> Cow<'_, str> {
    super::left_behind::without_last_ampersand(command).unwrap_or(Cow::Borrowed(command))
}

/// The one rule behind every `bash` wait: the model's `wait` in seconds,
/// else the old `timeout` in milliseconds, else [`BASH_DEFAULT_TIMEOUT_MS`] —
/// clamped to `1..=`[`BASH_MAX_TIMEOUT_MS`]. Shared by the executor
/// ([`BashArgs::wait_ms`]) and the running cell's clock row
/// ([`bash_wait_ms`]), so what the cell names is what the executor waits.
fn effective_bash_wait_ms(wait: Option<u64>, timeout: Option<u64>) -> u64 {
    wait.map(|secs| secs.saturating_mul(1000))
        .or(timeout)
        .unwrap_or(BASH_DEFAULT_TIMEOUT_MS)
        .clamp(1, BASH_MAX_TIMEOUT_MS)
}

/// The wait fields alone, for the clock rows: a typed parse that skips the
/// `command` — a kilobyte of heredoc on a big call — without copying it,
/// where deserializing the whole [`BashArgs`] would allocate the command on
/// every animation frame the live cell is drawn.
#[derive(Deserialize)]
struct WaitFields {
    #[serde(default, deserialize_with = "lenient::count")]
    wait: Option<u64>,
    #[serde(default, alias = "timeout_ms", deserialize_with = "lenient::count")]
    timeout: Option<u64>,
}

impl WaitFields {
    fn of(arguments: Option<&str>) -> Self {
        arguments
            .and_then(|args| parse_args::<Self>(args).ok())
            .unwrap_or(Self {
                wait: None,
                timeout: None,
            })
    }
}

/// How long a `bash` call with these verbatim `arguments` waits before it
/// returns, in milliseconds — [`BashArgs::wait_ms`]'s rule read off the wait
/// fields, so the live cell can name it beside its clock
/// (`(22s · wait 1m 50s)`, `docs/tools/tool-streaming.md`). A call with no argument
/// record (`None` — the dummy backend's scripted calls, a call the app
/// synthesized) or arguments that are not an object takes the default: what
/// the executor applies to a call that names no wait, and never a hidden
/// clause.
#[must_use]
pub fn bash_wait_ms(arguments: Option<&str>) -> u64 {
    let fields = WaitFields::of(arguments);
    effective_bash_wait_ms(fields.wait, fields.timeout)
}

/// [`bash_wait_ms`]'s twin for a call to a running session, by wire `name`:
/// `bashsend`'s fixed [`SEND_WAIT_MS`], the wait companion's `wait` (default
/// [`BASH_DEFAULT_TIMEOUT_MS`]), the legacy `bash_session`'s `timeout`
/// (default [`SESSION_DEFAULT_TIMEOUT_MS`]) — so the running cell's clock
/// names what the executor waits.
#[must_use]
pub fn session_wait_ms(name: &str, arguments: Option<&str>) -> u64 {
    let fields = WaitFields::of(arguments);
    match name {
        BASH_SEND_TOOL | BASH_KILL_TOOL | POWERSHELL_KILL_TOOL => SEND_WAIT_MS,
        BASH_WAIT_TOOL | POWERSHELL_WAIT_TOOL => {
            effective_session_wait_ms(fields.wait, fields.timeout)
        }
        _ => effective_session_timeout_ms(fields.timeout),
    }
}

/// Parsed `bashsend` arguments (`docs/tools/bash-tools.md`). The session id takes
/// the short names a model reaches for too — a call whose intent is plain is
/// not refused over a spelling.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SendArgs {
    #[serde(
        alias = "id",
        alias = "shell_id",
        alias = "sessionId",
        alias = "bash_id"
    )]
    pub session_id: String,
    /// What to type (`pty::keys` notation). Empty types nothing, which the
    /// report says (`pty::report::EMPTY_INPUT_NOTE`).
    #[serde(default)]
    pub input: String,
}

/// Parsed `bashwait` arguments (`docs/tools/bash-tools.md`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WaitArgs {
    #[serde(
        alias = "id",
        alias = "shell_id",
        alias = "sessionId",
        alias = "bash_id"
    )]
    pub session_id: String,
    /// Seconds to wait at most; `0` just checks.
    #[serde(default, deserialize_with = "lenient::count")]
    pub wait: Option<u64>,
    /// The old spelling, in milliseconds.
    #[serde(default, alias = "timeout_ms", deserialize_with = "lenient::count")]
    pub timeout: Option<u64>,
}

impl WaitArgs {
    /// The effective wait in milliseconds (`effective_session_wait_ms`).
    #[must_use]
    pub fn wait_ms(&self) -> u64 {
        effective_session_wait_ms(self.wait, self.timeout)
    }
}

/// A `bashwait`'s wait: its `wait` in seconds — `0` allowed, a look that
/// returns at once — else the old `timeout` in milliseconds, else
/// [`BASH_DEFAULT_TIMEOUT_MS`], at most [`BASH_MAX_TIMEOUT_MS`].
fn effective_session_wait_ms(wait: Option<u64>, timeout: Option<u64>) -> u64 {
    wait.map(|secs| secs.saturating_mul(1000))
        .or(timeout)
        .unwrap_or(BASH_DEFAULT_TIMEOUT_MS)
        .min(BASH_MAX_TIMEOUT_MS)
}

/// Parsed `bashkill` arguments (`docs/tools/bash-tools.md`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KillArgs {
    #[serde(
        alias = "id",
        alias = "shell_id",
        alias = "sessionId",
        alias = "bash_id"
    )]
    pub session_id: String,
}

/// Parsed arguments of the **legacy** `bash_session` tool
/// (`docs/tools/interactive-shell.md`) — still executed, no longer offered.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SessionArgs {
    /// The session `bash` reported. `id` and `shell_id` are accepted too:
    /// a model reaching for the obvious short name should not be refused a
    /// call whose intent is plain.
    #[serde(alias = "id", alias = "shell_id", alias = "sessionId")]
    pub session_id: String,
    /// What to type (`pty::keys` notation); absent for a pure wait.
    #[serde(default)]
    pub input: Option<String>,
    /// Milliseconds to wait for the command to respond.
    #[serde(default, alias = "timeout_ms", deserialize_with = "lenient::count")]
    pub timeout: Option<u64>,
    /// End the command. `stop` is accepted too — but the schema said
    /// `kill`, because a model read `stop` as "stop waiting" and ended a
    /// wizard mid-answer (docs/tools/interactive-shell.md).
    #[serde(default, alias = "stop", deserialize_with = "lenient::flag")]
    pub kill: bool,
}

impl SessionArgs {
    /// The effective wait in milliseconds: the model's own `timeout`, else
    /// [`SESSION_DEFAULT_TIMEOUT_MS`], clamped to `1..=`[`BASH_MAX_TIMEOUT_MS`].
    #[must_use]
    pub fn timeout_ms(&self) -> u64 {
        effective_session_timeout_ms(self.timeout)
    }
}

/// The one rule behind every legacy `bash_session` wait: the model's own
/// `timeout`, else [`SESSION_DEFAULT_TIMEOUT_MS`], clamped to
/// `1..=`[`BASH_MAX_TIMEOUT_MS`].
fn effective_session_timeout_ms(timeout: Option<u64>) -> u64 {
    timeout
        .unwrap_or(SESSION_DEFAULT_TIMEOUT_MS)
        .clamp(1, BASH_MAX_TIMEOUT_MS)
}

/// The names a file tool's file arrives under, in the order they are read:
/// `file_path`, the parameter — Claude Code's spelling, so a model trained on
/// its tools and a hook written for them read the same key — then `path`, its
/// name before, still taken because a resumed conversation replays calls made
/// with it (`docs/tools/tools.md`). The argument structs below say the same with a
/// serde alias; this is the list for the readers that never parse a whole
/// call — the header summary, the streaming preview, the inline picture.
pub const FILE_PATH_KEYS: [&str; 2] = ["file_path", "path"];

/// The file a file tool's arguments name, under either of
/// [`FILE_PATH_KEYS`] — `None` when neither is a string.
#[must_use]
pub fn file_path_arg(arguments: &Value) -> Option<&str> {
    FILE_PATH_KEYS
        .iter()
        .find_map(|key| arguments.get(*key))
        .and_then(Value::as_str)
}

/// The file a file tool's arguments name when they are no whole JSON object
/// — a call the output cap cut off part-way (`docs/llm/unfinished-replies.md`):
/// read as the streaming preview reads them, so a path that closed before the
/// cut names the file and one still arriving names nothing.
fn partial_file_path(arguments: &str) -> Option<String> {
    let mut scanner = crate::app::ArgsScanner::default();
    scanner.feed(arguments);
    FILE_PATH_KEYS
        .iter()
        .find_map(|key| scanner.field(key))
        .filter(|field| field.closed)
        .map(|field| field.value.clone())
}

/// Parsed `read` arguments.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReadArgs {
    /// The file to read — sent as `file_path`, or as `path`, the name it had
    /// before ([`FILE_PATH_KEYS`]).
    #[serde(alias = "path")]
    pub file_path: String,
    #[serde(default, deserialize_with = "lenient::count_usize")]
    pub offset: Option<usize>,
    #[serde(default, deserialize_with = "lenient::count_usize")]
    pub limit: Option<usize>,
}

/// Parsed `write` arguments.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WriteArgs {
    /// The file to write — `file_path`, or the old `path` ([`FILE_PATH_KEYS`]).
    #[serde(alias = "path")]
    pub file_path: String,
    pub content: String,
}

/// Parsed `edit` arguments.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EditArgs {
    /// The file to edit — `file_path`, or the old `path` ([`FILE_PATH_KEYS`]).
    #[serde(alias = "path")]
    pub file_path: String,
    pub old_string: String,
    pub new_string: String,
    #[serde(default, deserialize_with = "lenient::flag")]
    pub replace_all: bool,
}

/// Tolerant readers for the argument fields models get *almost* right. The
/// schemas say `number` and `boolean`, and a model's JSON does not always
/// say it the way serde's strict types expect: grok-4.5 writes every number
/// as a float (`"timeout": 5000.0` — a JSON number all the same, which
/// `number` allows), others quote them (`"2500"`, `"true"`). Refusing those
/// cost a live run all twenty of its calls on one error it could not fix.
/// Anything that cannot mean a count or a flag is still refused, with a
/// reason.
pub(crate) mod lenient {
    use serde::Deserialize;
    use serde::de::{Deserializer, Error};
    use serde_json::Value;

    /// A count (milliseconds, a line number) written as `5000`, `5000.0` or
    /// `"5000"`; `null` or absent is none. A fraction rounds up: a `wait` of
    /// 0.3 s must not become the 0 that starts a command in the background.
    pub fn count<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
        let number = match Option::<Value>::deserialize(deserializer)? {
            None => return Ok(None),
            Some(Value::Number(n)) if n.as_u64().is_some() => return Ok(n.as_u64()),
            Some(Value::Number(n)) => n.as_f64(),
            Some(Value::String(text)) => text.trim().parse::<f64>().ok(),
            Some(_) => None,
        };
        match number {
            // Past u64's range the cast saturates; every count is clamped
            // far below that anyway.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Some(n) if n.is_finite() && n >= 0.0 => Ok(Some(n.ceil() as u64)),
            _ => Err(D::Error::custom("expected a non-negative number")),
        }
    }

    /// [`count`], as a `usize`.
    pub fn count_usize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<usize>, D::Error> {
        count(deserializer)?
            .map(|n| usize::try_from(n).map_err(|_| D::Error::custom("the number is too large")))
            .transpose()
    }

    /// A flag written as `true`, `"true"`, `"True"` (or `false` …); `null` or
    /// absent is false.
    pub fn flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
        match Option::<Value>::deserialize(deserializer)? {
            None => Ok(false),
            Some(Value::Bool(flag)) => Ok(flag),
            Some(Value::String(text)) if text.trim().eq_ignore_ascii_case("true") => Ok(true),
            Some(Value::String(text)) if text.trim().eq_ignore_ascii_case("false") => Ok(false),
            Some(_) => Err(D::Error::custom("expected true or false")),
        }
    }
}

/// Parse a tool's raw JSON `arguments` string into a typed struct, mapping a
/// serde error to a short model-facing message (the model retries on it).
///
/// # Errors
/// Returns a human-readable message when the arguments aren't valid JSON or are
/// missing a required field.
pub fn parse_args<T: for<'de> Deserialize<'de>>(arguments: &str) -> Result<T, String> {
    let trimmed = arguments.trim();
    // A tool with no arguments sometimes arrives as "" — treat it as "{}".
    let text = if trimmed.is_empty() { "{}" } else { trimmed };
    serde_json::from_str(text).map_err(|e| format!("invalid tool arguments: {e}"))
}

/// The display name shown in the `● name(args)` cell header for a model tool
/// (title-cased), falling back to the raw name for anything unrecognised.
#[must_use]
pub fn display_name(name: &str) -> String {
    if let Some(display) = crate::tasks::task_display_name(name) {
        return display.to_string();
    }
    // An `mcp__server__tool` call wears Claude Code's user-facing
    // `{server} - {tool} (MCP)` (`docs/extensions/mcp.md`).
    if let Some(display) = crate::mcp::display_from_wire(name) {
        return display;
    }
    match name {
        "bash" => "Bash".to_string(),
        "read" => "Read".to_string(),
        "write" => "Write".to_string(),
        "edit" => "Edit".to_string(),
        AGENT_TOOL_NAME => "Agent".to_string(),
        ASK_TOOL_NAME => ASK_TOOL_DISPLAY.to_string(),
        GET_GOAL_TOOL => GET_GOAL_DISPLAY.to_string(),
        CREATE_GOAL_TOOL => CREATE_GOAL_DISPLAY.to_string(),
        UPDATE_GOAL_TOOL => UPDATE_GOAL_DISPLAY.to_string(),
        SEND_MESSAGE_TOOL => SEND_MESSAGE_DISPLAY.to_string(),
        SLEEP_TOOL => SLEEP_DISPLAY.to_string(),
        CURRENT_TIME_TOOL => CURRENT_TIME_DISPLAY.to_string(),
        crate::skills::SKILL_TOOL_NAME => crate::skills::SKILL_TOOL_DISPLAY.to_string(),
        crate::llm::imagegen::IMAGEGEN_TOOL_NAME => {
            crate::llm::imagegen::IMAGEGEN_TOOL_DISPLAY.to_string()
        }
        crate::llm::tool_search::TOOL_SEARCH_TOOL_NAME => {
            crate::llm::tool_search::TOOL_SEARCH_TOOL_DISPLAY.to_string()
        }
        crate::llm::tool_search::TOOL_CALL_TOOL_NAME => {
            crate::llm::tool_search::TOOL_CALL_TOOL_DISPLAY.to_string()
        }
        BASH_SEND_TOOL => BASH_SEND_DISPLAY.to_string(),
        BASH_WAIT_TOOL => BASH_WAIT_DISPLAY.to_string(),
        BASH_KILL_TOOL => BASH_KILL_DISPLAY.to_string(),
        BASH_LIST_TOOL => BASH_LIST_DISPLAY.to_string(),
        BASH_SESSION_TOOL_NAME => BASH_SESSION_TOOL_DISPLAY.to_string(),
        POWERSHELL_TOOL => POWERSHELL_DISPLAY.to_string(),
        POWERSHELL_WAIT_TOOL => POWERSHELL_WAIT_DISPLAY.to_string(),
        POWERSHELL_KILL_TOOL => POWERSHELL_KILL_DISPLAY.to_string(),
        POWERSHELL_LIST_TOOL => POWERSHELL_LIST_DISPLAY.to_string(),
        AGENT_SEND_TOOL => AGENT_SEND_DISPLAY.to_string(),
        AGENT_OUTPUT_TOOL => AGENT_OUTPUT_DISPLAY.to_string(),
        AGENT_KILL_TOOL => AGENT_KILL_DISPLAY.to_string(),
        AGENT_LIST_TOOL => AGENT_LIST_DISPLAY.to_string(),
        super::mcp::LIST_RESOURCES_TOOL => super::mcp::LIST_RESOURCES_DISPLAY.to_string(),
        super::mcp::READ_RESOURCE_TOOL => super::mcp::READ_RESOURCE_DISPLAY.to_string(),
        super::mcp::TASK_OUTPUT_TOOL => super::mcp::TASK_OUTPUT_DISPLAY.to_string(),
        super::mcp::TASK_KILL_TOOL => super::mcp::TASK_KILL_DISPLAY.to_string(),
        other => other.to_string(),
    }
}

/// The call's model-supplied human description, when its arguments carry one
/// — a shell launch's optional `description` argument (an `agent` call's
/// `description` already *is* its summary). `None` for everything else. The
/// agent roster's tree rows prefer it for their `{Name}: {detail}` activity
/// line (`docs/agents/agent-tool.md`).
#[must_use]
pub fn call_description(name: &str, arguments: &str) -> Option<String> {
    /// The one field read — the command beside it is skipped, never copied:
    /// the collapsed group reads this every frame, and a command can be a
    /// heredoc of a whole file (`docs/performance/memory.md`).
    #[derive(Deserialize)]
    struct Described {
        #[serde(default)]
        description: Option<String>,
    }
    if !is_shell_tool(name) {
        return None;
    }
    let described: Described = serde_json::from_str(arguments.trim()).ok()?;
    described
        .description
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
}

/// A short one-line summary of a tool call for the cell header's `(args)` —
/// the command for a shell launch, the path for the file tools. Falls back to a
/// flattened slice of the raw arguments when they don't parse.
#[must_use]
pub fn summarize_call(name: &str, arguments: &str) -> String {
    // An MCP call keeps its **arguments JSON** as the summary — that is
    // what makes the recorded cell replayable (`context::reconstruct_arguments`
    // returns it verbatim, so a later round re-reads the JSON the model
    // actually sent); the pretty `key: "value"` header form is derived at
    // render time from this string instead (`ui::tool`'s MCP branch,
    // `docs/extensions/mcp.md`). Re-serialized compactly — lossless (a raw flatten
    // would collapse spaces *inside* string values), and single-line by
    // construction; only unparseable arguments fall back to the flatten.
    if crate::mcp::is_mcp_tool(name) {
        if let Ok(value) = serde_json::from_str::<Value>(arguments.trim()) {
            return value.to_string();
        }
        return flatten_one_line(arguments.trim());
    }
    let value: Option<Value> = serde_json::from_str(arguments.trim()).ok();
    let field = |key: &str| -> Option<String> {
        value
            .as_ref()
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    // A shell command keeps its whitespace: a newline separates statements
    // and a run of spaces inside quotes is data, so the flattened `cd foo ls`
    // that `cd foo\nls` used to summarize as showed a *different* command.
    // The cell header renders it line by line (`ui::tool_header_lines`); the
    // one-line surfaces — the agent roster's activity row, the classifier's
    // action list — flatten it themselves with [`flatten_one_line`].
    if is_shell_tool(name)
        && let Some(command) = field("command")
    {
        return if name == "bash" {
            command.trim().to_string()
        } else {
            command
        };
    }
    // `● BashSend(b7x2k9m1q ← print(1)⏎)`, `● BashWait(b7x2k9m1q)` — which
    // session, and what was typed into it (on one line, `pty::keys`' display
    // form). With the registry at hand the session is named by its command
    // instead ([`summarize_call_naming`], docs/tools/bash-tools.md).
    if let Some((id, input, kill)) = session_call_parts(name, arguments) {
        return session_summary(&id, input.as_deref(), kill);
    }
    // `● AgentSend(a7k2m9x4q ← also check gists)`, `● AgentOutput(a7k2m9x4q)`
    // — which agent, and what was sent to it, on one line. With the registry
    // at hand the agent is named by its task instead
    // ([`summarize_call_naming`], docs/agents/agent-tools.md).
    if let Some((id, message)) = agent_call_parts(name, arguments) {
        return agent_summary(&id, message.as_deref());
    }
    // `● McpTaskOutput(m1a2b3c4d)` — which task, named by the call that
    // began it where that is known (docs/extensions/mcp-tasks.md).
    if let Some(id) = super::mcp::called_task(name, arguments) {
        return id;
    }
    if matches!(
        name,
        BASH_LIST_TOOL | POWERSHELL_LIST_TOOL | AGENT_LIST_TOOL
    ) {
        return String::new();
    }
    let summary = match name {
        "read" | "write" | "edit" => match value.as_ref() {
            Some(value) => file_path_arg(value).map(str::to_string),
            None => Some(partial_file_path(arguments).unwrap_or_default()),
        },
        AGENT_TOOL_NAME => field("description"),
        GET_GOAL_TOOL => Some(String::new()),
        CREATE_GOAL_TOOL => field("objective"),
        UPDATE_GOAL_TOOL => field("status"),
        SEND_MESSAGE_TOOL => field("message"),
        SLEEP_TOOL => super::persistent_tools::sleep_summary(arguments),
        CURRENT_TIME_TOOL => Some(String::new()),
        // `● Skill(dataviz)` — the name alone, the reference's header, under
        // `name` or the old `skill` (`llm::skill::SkillArgs`). An old call's
        // `args` stay out of it: they are prose, and the cell has one line
        // (`docs/extensions/skills.md`).
        crate::skills::SKILL_TOOL_NAME => field("name").or_else(|| field("skill")),
        // `● ImageGen(a red fox at dawn)` — the prompt, on one line
        // (`docs/tools/imagegen.md`).
        crate::llm::imagegen::IMAGEGEN_TOOL_NAME => field("prompt"),
        // `● ReadMcpResource(docs: file:///readme.md)` and
        // `● ListMcpResources(docs, "invoice")` — whose, and which
        // (`docs/extensions/mcp-resources.md`).
        super::mcp::READ_RESOURCE_TOOL => match (field("server"), field("uri")) {
            (Some(server), Some(uri)) => Some(format!("{server}: {uri}")),
            _ => None,
        },
        super::mcp::LIST_RESOURCES_TOOL => {
            let query = field("query").map(|query| format!("\"{query}\""));
            let of: Vec<String> = [field("server"), query].into_iter().flatten().collect();
            Some(of.join(", "))
        }
        // `● ToolSearch(github pull request)` — the query, the skill
        // header's shape (`docs/tools/tool-search.md`).
        crate::llm::tool_search::TOOL_SEARCH_TOOL_NAME => field("query"),
        // The task tools' headers (Ctrl+O only — inline they render nothing,
        // docs/tools/task-tools.md): a create shows its subject, a get/update the
        // `#id` (an update's status change appended — `#1 → completed`), a
        // list nothing.
        crate::tasks::TASK_CREATE_TOOL => field("subject"),
        crate::tasks::TASK_LIST_TOOL => Some(String::new()),
        crate::tasks::TASK_GET_TOOL => {
            field("taskId").map(|id| format!("#{}", id.trim_start_matches('#')))
        }
        crate::tasks::TASK_UPDATE_TOOL => field("taskId").map(|id| {
            let id = format!("#{}", id.trim_start_matches('#'));
            match field("status") {
                Some(status) => format!("{id} → {status}"),
                None => id,
            }
        }),
        // The ask tool's header summarizes as its first question (+ how many
        // more ride along) — what the Ctrl+O transcript shows while the call
        // waits on the user (`docs/tools/ask.md`).
        ASK_TOOL_NAME => value
            .as_ref()
            .and_then(|v| v.get("questions"))
            .and_then(Value::as_array)
            .and_then(|qs| {
                let first = qs.first()?.get("question")?.as_str()?.to_string();
                Some(match qs.len() {
                    0 | 1 => first,
                    n => format!("{first} (+{} more)", n - 1),
                })
            }),
        _ => None,
    };
    let summary = summary.unwrap_or_else(|| arguments.trim().to_string());
    flatten_one_line(&summary)
}

/// [`summarize_call`], with a `bash_session` call's session named by the
/// command it runs when `lookup` knows its id — [`session_title`], what the
/// executor refines the header to. So the header names the program the keys
/// go to from the moment the call is announced: above its permission prompt,
/// and on a cell the user refused, which never reaches the executor
/// (`docs/tools/interactive-shell.md`). An agent companion's agent is named the
/// same way, by its task — `lookup` answers an agent id with the agent's
/// description (`docs/agents/agent-tools.md`) — and a server's task by the call
/// that began it (`docs/extensions/mcp-tasks.md`). The kinds of id never
/// collide: a session's opens on `b`, an agent's on `a`, a task's on `m`. An
/// id nothing answers to is kept.
#[must_use]
pub fn summarize_call_naming(
    name: &str,
    arguments: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> String {
    if let Some((id, input, kill)) = session_call_parts(name, arguments)
        && let Some(command) = lookup(&id)
    {
        return session_title(&command, input.as_deref(), kill);
    }
    if let Some((id, message)) = agent_call_parts(name, arguments)
        && let Some(task) = lookup(&id)
    {
        let task = cut_chars(&flatten_one_line(&task), AGENT_NAME_SUMMARY_CHARS);
        return agent_summary(&task, message.as_deref());
    }
    if let Some(call) = super::mcp::called_task(name, arguments).and_then(|id| lookup(&id)) {
        return call;
    }
    summarize_call(name, arguments)
}

/// A call to an agent companion that names one agent, by its parts: the id,
/// and what `agentsend` sent it. `None` for any other tool (`agentlist`
/// names none), or arguments that don't parse.
fn agent_call_parts(name: &str, arguments: &str) -> Option<(String, Option<String>)> {
    match name {
        AGENT_SEND_TOOL => {
            let args = parse_args::<AgentSendArgs>(arguments).ok()?;
            Some((args.id().to_string(), Some(args.message)))
        }
        AGENT_OUTPUT_TOOL => {
            let args = parse_args::<AgentOutputArgs>(arguments).ok()?;
            Some((args.id().to_string(), None))
        }
        AGENT_KILL_TOOL => {
            let args = parse_args::<AgentIdArgs>(arguments).ok()?;
            Some((args.id().to_string(), None))
        }
        _ => None,
    }
}

/// `{who} ← {message}`, or `{who}` alone — the message on one line, cut.
fn agent_summary(who: &str, message: Option<&str>) -> String {
    match message
        .map(flatten_one_line)
        .filter(|message| !message.is_empty())
    {
        Some(message) => format!(
            "{who} ← {}",
            cut_chars(&message, AGENT_MESSAGE_SUMMARY_CHARS)
        ),
        None => who.to_string(),
    }
}

/// A call to a running session, by its parts: the session id, what it typed
/// (`bashsend`, the legacy `bash_session`'s `input`) and whether it is the
/// legacy tool's `kill` — whose header says so, where `bashkill`'s name
/// already does. `None` for any other tool, or arguments that don't parse.
fn session_call_parts(name: &str, arguments: &str) -> Option<(String, Option<String>, bool)> {
    match name {
        BASH_SEND_TOOL => {
            let args = parse_args::<SendArgs>(arguments).ok()?;
            Some((args.session_id.trim().to_string(), Some(args.input), false))
        }
        BASH_WAIT_TOOL | POWERSHELL_WAIT_TOOL => {
            let args = parse_args::<WaitArgs>(arguments).ok()?;
            Some((args.session_id.trim().to_string(), None, false))
        }
        BASH_KILL_TOOL | POWERSHELL_KILL_TOOL => {
            let args = parse_args::<KillArgs>(arguments).ok()?;
            Some((args.session_id.trim().to_string(), None, false))
        }
        BASH_SESSION_TOOL_NAME => {
            let args = parse_args::<SessionArgs>(arguments).ok()?;
            Some((args.session_id.trim().to_string(), args.input, args.kill))
        }
        _ => None,
    }
}

/// A recorded call to the legacy `bash_session` tool, as the tool that does
/// the same thing now (`docs/tools/bash-tools.md`) — so a resumed conversation's
/// request names only tools it offers: a kill as `bashkill`, typed input as
/// `bashsend`, anything else as `bashwait`. Arguments that don't parse keep
/// the old name.
#[must_use]
pub fn legacy_session_call(arguments: &str) -> (&'static str, String) {
    let Ok(args) = parse_args::<SessionArgs>(arguments) else {
        return (BASH_SESSION_TOOL_NAME, arguments.to_string());
    };
    let id = args.session_id.trim();
    if args.kill {
        return (BASH_KILL_TOOL, json!({ "session_id": id }).to_string());
    }
    match args.input.filter(|input| !input.is_empty()) {
        Some(input) => (
            BASH_SEND_TOOL,
            json!({ "session_id": id, "input": input }).to_string(),
        ),
        None => {
            let mut call = json!({ "session_id": id });
            if let Some(ms) = args.timeout {
                call["wait"] = json!(ms.div_ceil(1000));
            }
            (BASH_WAIT_TOOL, call.to_string())
        }
    }
}

/// A session call's header once the executor knows the session
/// (`docs/tools/bash-tools.md`, sent as the call's refined title): the command the
/// session runs — one line, cut at 60 characters — then what the call typed
/// (and, for the legacy tool, `· kill`).
#[must_use]
pub fn session_title(command: &str, input: Option<&str>, kill: bool) -> String {
    let who = cut_chars(&flatten_one_line(command), SESSION_COMMAND_SUMMARY_CHARS);
    session_summary(&who, input, kill)
}

/// `{who} ← {keys}`, `{who} · kill`, both, or `{who}` alone for a wait — the
/// keys on one line, `pty::keys`' display form.
fn session_summary(who: &str, input: Option<&str>, kill: bool) -> String {
    let typed = input
        .filter(|input| !input.is_empty())
        .map(|input| {
            let keys = crate::pty::keys::display_input(input);
            format!(" ← {}", cut_chars(&keys, SESSION_INPUT_SUMMARY_CHARS))
        })
        .unwrap_or_default();
    let kill = if kill { " · kill" } else { "" };
    format!("{who}{typed}{kill}")
}

/// `text` kept to `max` characters, a `…` marking a cut.
fn cut_chars(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Collapse a possibly multi-line string to a single spaced line — the
/// one-row surfaces' view of a summary [`summarize_call`] keeps verbatim (a
/// `bash` command's newlines and space runs): the agent roster's clipped
/// `{Name}: {args}` activity row and the auto mode classifier's `Name(args)`
/// action list.
#[must_use]
pub fn flatten_one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The outcome of an [`apply_edit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditResult {
    /// The whole new file contents.
    pub new_content: String,
    /// How many occurrences were replaced.
    pub replacements: usize,
}

/// Why an [`apply_edit`] could not be applied — each carries a model-facing
/// message via [`std::fmt::Display`] so the tool result explains the failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// `old_string` was empty (nothing to find).
    EmptyOldString,
    /// `old_string` == `new_string` — the edit is a no-op.
    NoChange,
    /// `old_string` did not appear in the file.
    NotFound,
    /// `old_string` appeared `count` times but `replace_all` was not set.
    NotUnique(usize),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyOldString => write!(f, "old_string must not be empty"),
            Self::NoChange => write!(
                f,
                "old_string and new_string are identical — no change to make"
            ),
            Self::NotFound => write!(
                f,
                "old_string was not found in the file — read the file and copy the exact text (including whitespace)"
            ),
            Self::NotUnique(count) => write!(
                f,
                "old_string appears {count} times — add surrounding context to make it unique, or set replace_all to true"
            ),
        }
    }
}

/// Apply an exact-substring edit to `content`: replace `old` with `new`,
/// requiring a unique match unless `replace_all`. The pure core of the `edit`
/// tool (Claude-Code's contract).
///
/// # Errors
/// [`EditError`] when `old` is empty, equals `new`, is absent, or is ambiguous.
pub fn apply_edit(
    content: &str,
    old: &str,
    new: &str,
    replace_all: bool,
) -> Result<EditResult, EditError> {
    if old.is_empty() {
        return Err(EditError::EmptyOldString);
    }
    if old == new {
        return Err(EditError::NoChange);
    }
    let mut old = std::borrow::Cow::Borrowed(old);
    let mut new = std::borrow::Cow::Borrowed(new);
    let mut count = content.matches(old.as_ref()).count();
    // The `read` tool shows CRLF files with the \r stripped (str::lines), so a
    // faithfully-copied multi-line old_string arrives \n-joined and can never
    // match the raw file across a line boundary. When the exact match misses
    // on a CRLF file, retry with both strings normalized to \r\n endings —
    // otherwise the documented read-then-edit workflow fails deterministically.
    if count == 0 && content.contains("\r\n") && old.contains('\n') && !old.contains('\r') {
        let old_crlf = old.replace('\n', "\r\n");
        let crlf_count = content.matches(&old_crlf).count();
        if crlf_count > 0 {
            old = std::borrow::Cow::Owned(old_crlf);
            if !new.contains('\r') {
                new = std::borrow::Cow::Owned(new.replace('\n', "\r\n"));
            }
            count = crlf_count;
        }
    }
    let (old, new) = (old.as_ref(), new.as_ref());
    match count {
        0 => Err(EditError::NotFound),
        n if n > 1 && !replace_all => Err(EditError::NotUnique(n)),
        _ => {
            let (new_content, replacements) = if replace_all {
                (content.replace(old, new), count)
            } else {
                (content.replacen(old, new, 1), 1)
            };
            Ok(EditResult {
                new_content,
                replacements,
            })
        }
    }
}

/// Format a file's contents as numbered lines for the `read` tool, honouring a
/// 1-based `offset` and a line `limit`. Each line is `{n:>W} {text}` — the
/// number right-aligned to the widest one shown, a single space, then the text
/// — the **same** gutter format as the `write`/`edit` bodies
/// ([`render_numbered_content`]/[`render_numbered_diff`]). So the model reads
/// consistent numbering for locating lines (`edit` itself matches exact
/// strings, never line numbers), and the TUI renders `read` and `write`/`edit`
/// as one numbered, syntax-highlighted cell (`ui::file_cell_lines`). Returns
/// a placeholder note when the range is empty (offset past EOF).
#[must_use]
pub fn format_read(content: &str, offset: Option<usize>, limit: Option<usize>) -> String {
    let start = offset.unwrap_or(1).max(1); // 1-based
    let limit = limit.unwrap_or(READ_DEFAULT_LIMIT);
    // `lines()` drops a single trailing newline, which is what we want (an empty
    // final line isn't a real line to number). Counted, never collected: a
    // `Vec<&str>` of every line cost 16 bytes per line on top of the file
    // bytes — 32 MB of pure slice headers on a 2M-line log — just to take a
    // window; two cheap scans need nothing beyond the numbered window itself.
    let total = content.lines().count();
    if start > total {
        return format!(
            "(file has {total} line{}; offset {start} is past the end)",
            if total == 1 { "" } else { "s" }
        );
    }
    let end = start.saturating_add(limit).min(total + 1);
    // Right-align every number to the last (largest) one shown, so the gutter
    // is exactly as wide as it needs to be — the same rule as the write/edit
    // body, and what lets the two render identically.
    let width = (end - 1).max(1).to_string().len();
    let mut out = String::new();
    for (i, line) in content
        .lines()
        .skip(start - 1)
        .take(end - start)
        .enumerate()
    {
        let n = start + i;
        out.push_str(&format!("{n:>width$} {line}\n"));
    }
    // Drop the trailing newline so the block ends cleanly.
    if out.ends_with('\n') {
        out.pop();
    }
    out
}

/// What a text `read` returns: [`format_read`]'s numbered window cut by
/// [`truncate_output`] — or nothing, for a file with no bytes at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadWindow {
    /// The file is empty.
    Empty,
    /// The numbered window (or the past-the-end note), and whether the cap
    /// cut it.
    Text(String, bool),
}

/// [`format_read`] then [`truncate_output`] over a file read as a **stream**:
/// the lines before the window are counted and passed over, the window's
/// text is kept only as far as `max_bytes` can show, and the lines after it
/// are counted only as far as the gutter's width needs. A read of fifty
/// lines of a 200 MB log costs the fifty lines, where reading the file whole
/// cost the log, and twice the log when it was not valid UTF-8
/// (`docs/performance/memory.md`, *A read held the whole file*).
///
/// The result is the whole file's: decoding lossily a line at a time is the
/// whole decoding (a `\n` byte never sits inside a UTF-8 sequence), and
/// numbering and decoding never shrink text, so the window's raw bytes up to
/// the cap and one character past it are all the cut can show.
pub fn read_window(
    mut reader: impl std::io::BufRead,
    offset: Option<usize>,
    limit: Option<usize>,
    max_bytes: usize,
) -> std::io::Result<ReadWindow> {
    /// One window line as far as the cap keeps it.
    struct Kept {
        bytes: Vec<u8>,
        /// Every byte of the line is here, its `\n` seen.
        whole: bool,
    }
    let start = offset.unwrap_or(1).max(1); // 1-based
    let limit = limit.unwrap_or(READ_DEFAULT_LIMIT);
    // The line number one past the window.
    let past = start.saturating_add(limit);
    // Lines past this one cannot change the result: the window is known to
    // end at `past`, and the file to reach the window.
    let enough = past.saturating_sub(1).max(start);
    // Four bytes past the cap: one character, whole, beyond the cut.
    let budget = max_bytes.saturating_add(4);
    let mut lines = 0usize; // complete lines seen
    let mut open = false; // bytes seen since the last `\n`
    let mut any = false;
    let mut kept: Vec<Kept> = Vec::new();
    let mut kept_bytes = 0usize;
    let mut cut = false;
    'read: loop {
        // A read a signal interrupted is read again, as reading the file
        // whole retried it.
        let buf = match reader.fill_buf() {
            Ok(buf) => buf,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        if buf.is_empty() {
            break;
        }
        any = true;
        let mut at = 0;
        while at < buf.len() {
            let rest = &buf[at..];
            let newline = rest.iter().position(|&byte| byte == b'\n');
            let piece = &rest[..newline.unwrap_or(rest.len())];
            let number = lines + 1;
            if (start..past).contains(&number) {
                if !open {
                    kept.push(Kept {
                        bytes: Vec::new(),
                        whole: true,
                    });
                }
                let line = kept.last_mut().expect("the line just opened");
                let room = budget.saturating_sub(kept_bytes);
                if piece.len() > room {
                    cut = true;
                    line.whole = false;
                }
                let take = piece.len().min(room);
                line.bytes.extend_from_slice(&piece[..take]);
                kept_bytes += take;
            }
            match newline {
                Some(newline) => {
                    lines += 1;
                    open = false;
                    at += newline + 1;
                    if lines >= enough {
                        break 'read;
                    }
                }
                None => {
                    open = true;
                    at = buf.len();
                }
            }
        }
        let consumed = at;
        reader.consume(consumed);
    }
    if !any {
        return Ok(ReadWindow::Empty);
    }
    // A last line with no `\n` is a line; a `\n` ending the file opens none.
    let total = lines + usize::from(open);
    if total < start && lines < enough {
        let note = format!(
            "(file has {total} line{}; offset {start} is past the end)",
            if total == 1 { "" } else { "s" }
        );
        let (text, truncated) = truncate_output(note, max_bytes);
        return Ok(ReadWindow::Text(text, truncated));
    }
    let end = if lines >= enough {
        past
    } else {
        past.min(total + 1)
    };
    let width = (end - 1).max(1).to_string().len();
    let mut out = String::new();
    for (i, line) in kept.iter().enumerate() {
        // `lines()` drops the `\r` of a `\r\n`, and only that one.
        let ended = line.whole && start + i <= lines;
        let bytes = match line.bytes.strip_suffix(b"\r") {
            Some(stripped) if ended => stripped,
            _ => &line.bytes[..],
        };
        let n = start + i;
        out.push_str(&format!("{n:>width$} {}\n", String::from_utf8_lossy(bytes)));
    }
    if out.ends_with('\n') {
        out.pop();
    }
    let (text, truncated) = truncate_output(out, max_bytes);
    Ok(ReadWindow::Text(text, truncated || cut))
}

/// The compact display form of a file tool's `path` for the summary line —
/// Claude-Code's look: a file under `cwd` reads by its relative path
/// (`src/main.rs`), one outside it climbs with `../` segments
/// (`../../README.md`). The tool schemas ask the model for **absolute** paths
/// and the `● Write({path})` header echoes the argument verbatim, so the
/// corner row uses this shorter form instead of repeating the whole prefix.
/// Purely lexical — `.`/`..` collapse, symlinks are never consulted; a
/// relative input is already cwd-relative and only normalizes; an absolute
/// path on a different root than `cwd` (a Windows drive mismatch) stays as
/// given.
#[must_use]
pub fn display_path(path: &str, cwd: &std::path::Path) -> String {
    use std::path::Component;
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        // Already cwd-relative: collapse `.` and `x/..`, keep leading `..`s.
        let mut parts: Vec<String> = Vec::new();
        for component in p.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    if parts.last().is_some_and(|last| last != "..") {
                        parts.pop();
                    } else {
                        parts.push("..".to_string());
                    }
                }
                other => parts.push(other.as_os_str().to_string_lossy().into_owned()),
            }
        }
        return if parts.is_empty() {
            ".".to_string()
        } else {
            parts.join("/")
        };
    }
    let (Some((path_root, path_parts)), Some((cwd_root, cwd_parts))) =
        (absolute_parts(p), absolute_parts(cwd))
    else {
        return path.to_string(); // a relative cwd — nothing to relate to
    };
    if path_root != cwd_root {
        return path.to_string(); // different roots: keep the absolute path
    }
    let common = path_parts
        .iter()
        .zip(&cwd_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut out: Vec<String> = vec!["..".to_string(); cwd_parts.len() - common];
    out.extend(path_parts[common..].iter().cloned());
    if out.is_empty() {
        ".".to_string()
    } else {
        out.join("/")
    }
}

/// The `● Read/Write/Edit({path})` **header's** form of a file tool's path —
/// where the file *is*, the way a person at that terminal reads it (Claude
/// Code's look, `docs/tools/tools.md` *Path display*): under `cwd` by its relative
/// path (`hello.py`, `hello/hello.py`; the cwd itself is `.`), outside it but
/// under `home` by its `~` form (`~/hello.py`; home itself is `~`), anything
/// else by its absolute path (`/tmp/hello.py`; another user's home is not
/// `~`). The corner row beneath keeps [`display_path`]'s cwd-relative `../`
/// climb — the two answer different questions: the header says *which
/// file*, the corner row says where it is from here.
///
/// Display only: the tool schemas ask the model for **absolute** paths and
/// the record keeps them — the call's verbatim `arguments` and `args`
/// summary, the executor's acks and the derived context never go through
/// here; `app::PathDisplay` is the session policy that calls it at render
/// time. Purely lexical like [`display_path`] — `.`/`..` collapse,
/// containment is component-wise (`/home/userx` is not under `/home/user`),
/// symlinks are never consulted — but a **relative** input resolves against
/// `cwd` first, so `../sib/f.txt` reads as where it lands rather than as the
/// climb the model spelled; a relative `cwd`, an empty path and a path on a
/// different root than `cwd` (a Windows drive mismatch) stay as given.
#[must_use]
pub fn header_path(path: &str, cwd: &std::path::Path, home: Option<&std::path::Path>) -> String {
    if path.is_empty() {
        return String::new();
    }
    let Some((cwd_root, cwd_parts)) = absolute_parts(cwd) else {
        return path.to_string(); // a relative cwd — nothing to relate to
    };
    let given = std::path::Path::new(path);
    let resolved = if given.is_absolute() {
        given.to_path_buf()
    } else {
        cwd.join(given)
    };
    let Some((root, parts)) = absolute_parts(&resolved) else {
        return path.to_string();
    };
    if root != cwd_root {
        return path.to_string(); // different roots: keep the absolute path
    }
    if let Some(rest) = parts.strip_prefix(cwd_parts.as_slice()) {
        return if rest.is_empty() {
            ".".to_string()
        } else {
            rest.join("/")
        };
    }
    if let Some((home_root, home_parts)) = home.and_then(absolute_parts)
        && home_root == root
        && let Some(rest) = parts.strip_prefix(home_parts.as_slice())
    {
        return if rest.is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rest.join("/"))
        };
    }
    format!("{root}/{}", parts.join("/"))
}

/// Is this **display** name one of the file tools whose `args` summary is a
/// path — `Read`/`Write`/`Edit`, the cells `ui::file_cell` renders as
/// numbered file changes, whose header shows that path through
/// [`header_path`]? `Bash`'s summary is a command and every other tool's is
/// prose or JSON.
#[must_use]
pub fn is_file_tool(display_name: &str) -> bool {
    matches!(display_name, "Read" | "Write" | "Edit")
}

/// An absolute path split lexically into its root prefix (empty on Unix, the
/// drive on Windows) and its normal components, `.` dropped and `..` collapsed
/// (saturating at the root). `None` for a relative path.
fn absolute_parts(p: &std::path::Path) -> Option<(String, Vec<String>)> {
    use std::path::Component;
    let mut root = String::new();
    let mut absolute = false;
    let mut parts: Vec<String> = Vec::new();
    for component in p.components() {
        match component {
            Component::Prefix(prefix) => {
                root.push_str(&prefix.as_os_str().to_string_lossy());
            }
            Component::RootDir => absolute = true,
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(seg) => parts.push(seg.to_string_lossy().into_owned()),
        }
    }
    absolute.then_some((root, parts))
}

/// The raw-byte ceiling for an image `read` — 3.75 MB, so the base64 form
/// (4/3 inflation) stays under the strictest mainstream provider's 5 MB
/// per-image limit. Claude Code's Read uses the same bound. Past it the read
/// fails with a recoverable message telling the model to downscale first.
pub const READ_IMAGE_MAX_BYTES: usize = 3 * 1024 * 1024 + 768 * 1024;

/// The output head that marks an image read ([`format_read_image`]).
/// [`is_image_read_output`] keys on it when the context replay reconstructs
/// the attachment for later turns (`crate::context`). A text read can never
/// collide: its output starts with a numbered gutter row, `(file …`, or a
/// `could not read …` error.
const READ_IMAGE_HEAD: &str = "Read image ";

/// Does this path name an image the `read` tool should return visually?
/// Extension-keyed (case-insensitive) over the four formats every
/// vision-capable OpenAI-compatible endpoint accepts. Pure — the executor
/// sniffs the actual bytes before attaching (`llm::exec`).
#[must_use]
pub fn is_image_path(path: &str) -> bool {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    matches!(
        ext.as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp")
    )
}

/// The model-facing (and cell-displayed) output of an image `read`: one
/// concise fact line — the `READ_IMAGE_HEAD` marker, then the sniffed format,
/// the pixel dimensions, and the humanized byte size
/// (`Read image (PNG, 512x512, 17 KB)`). The path is deliberately absent —
/// the `● Read({path})` header already shows the argument verbatim, and the
/// follow-up `[image] …` user note ([`image_attachment_note`]) names it for
/// the model along with where the pixels are. See `docs/tools/tools.md`.
#[must_use]
pub fn format_read_image(format: &str, width: u32, height: u32, bytes: usize) -> String {
    format!(
        "{READ_IMAGE_HEAD}({format}, {width}x{height}, {size})",
        size = human_size(bytes),
    )
}

/// [`format_read_image`] for a read that `/settings` **Auto-resize images**
/// shrank before uploading (`docs/rendering/images.md`): the **file's own** facts
/// first, then what was actually sent.
///
/// That order is load-bearing twice over. The model needs the original
/// dimensions to map a coordinate it reads off the picture back to the file,
/// and the renderer takes the first `WxH` on the line as the size of the
/// picture it is about to draw from disk
/// ([`crate::images::read_image_size`]) — which is the original, since the
/// downscale never touched the file.
#[must_use]
pub fn format_read_image_resized(
    format: &str,
    width: u32,
    height: u32,
    bytes: usize,
    sent: (u32, u32),
    sent_bytes: usize,
) -> String {
    format!(
        "{READ_IMAGE_HEAD}({format}, {width}x{height}, {size}; sent resized to {sw}x{sh}, {ssize})",
        size = human_size(bytes),
        sw = sent.0,
        sh = sent.1,
        ssize = human_size(sent_bytes),
    )
}

/// Was this `read` output an image read ([`format_read_image`])? The context
/// replay uses it to reconstruct the follow-up attachment message.
#[must_use]
pub fn is_image_read_output(output: &str) -> bool {
    output.starts_with(READ_IMAGE_HEAD)
}

/// The text of the user-role message that carries an image read's pixels —
/// bracket-prefixed like the other injected notes (`[error]`/`[background]`),
/// naming the path so the model pairs it to the tool result above. Shared by
/// the live agent loop and the context replay so both turns' wire shapes match.
#[must_use]
pub fn image_attachment_note(path: &str) -> String {
    tool_attachment_note("read", path)
}

/// The note an image rides under for the **live** call that put it there —
/// an image `read` names its own path argument ([`image_attachment_note`],
/// unchanged since it shipped), a generated image the file its fact line
/// names (`docs/tools/imagegen.md`), and any other call (an MCP screenshot) its
/// header summary, as it always did. Built from what the call recorded, so
/// [`recorded_attachment`] rebuilds the very same bytes on every later turn
/// — which the prompt cache depends on (`docs/llm/prompt-caching.md`).
#[must_use]
pub fn attachment_note(name: &str, arguments: &str, output: &str) -> String {
    if crate::llm::imagegen::is_imagegen_tool(name)
        && let Some((path, _)) = crate::llm::imagegen::generated_image(output)
    {
        return tool_attachment_note(crate::llm::imagegen::IMAGEGEN_TOOL_NAME, &path);
    }
    image_attachment_note(&summarize_call(name, arguments))
}

/// A **recorded** cell's attachment, `(note, path)` — what the replay sends
/// after its result on every later turn (`crate::context`): an image `read`
/// (its header summary is the path) or a generated image (its fact line's
/// file), keyed on the display name the cell was recorded under. `None` for
/// a cell that showed no picture, whatever its output says — a `bash` that
/// printed either head is text.
#[must_use]
pub fn recorded_attachment(name: &str, args: &str, output: &str) -> Option<(String, String)> {
    if name == "Read" && is_image_read_output(output) {
        return Some((image_attachment_note(args), args.to_string()));
    }
    if name == crate::llm::imagegen::IMAGEGEN_TOOL_DISPLAY {
        let (path, _) = crate::llm::imagegen::generated_image(output)?;
        let note = tool_attachment_note(crate::llm::imagegen::IMAGEGEN_TOOL_NAME, &path);
        return Some((note, path));
    }
    None
}

/// `[image] The image file {path} from the {tool} tool call above is
/// attached to this message.` — bracket-prefixed like the other injected
/// notes, naming the call so the model pairs the pixels to it.
fn tool_attachment_note(tool: &str, path: &str) -> String {
    format!(
        "[image] The image file {path} from the {tool} tool call above is attached to this message."
    )
}

/// `512 B` / `240 KB` / `2.5 MB` — the size clause of [`format_read_image`].
pub(crate) fn human_size(bytes: usize) -> String {
    const KB: usize = 1024;
    const MB: usize = 1024 * 1024;
    if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{} KB", bytes / KB)
    } else {
        format!("{bytes} B")
    }
}

/// One line of a [`diff_lines`] result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    /// Unchanged (shown for context).
    Context(String),
    /// Added (`+`, green).
    Add(String),
    /// Removed (`-`, red).
    Remove(String),
}

/// A line-level diff of two texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    pub lines: Vec<DiffLine>,
    pub added: usize,
    pub removed: usize,
}

/// The most LCS-table cells [`diff_lines`] will allocate (2 MB of `u16`s).
/// The common prefix/suffix are trimmed first, so a typical edit — however
/// large the file — only needs the table for its changed middle; a middle
/// whose old×new line product exceeds this budget is rendered as a plain
/// remove/add block instead. Without the bound, an `edit`/`write` touching a
/// 30k-line file (a lockfile, a generated bundle) allocates an O(n×m) table
/// in the gigabytes and can OOM-abort the whole TUI.
const DIFF_LCS_MAX_CELLS: usize = 1_000_000;

// Every score is at most min(old lines, new lines). The cell budget bounds
// that minimum at 1,000 today; a future budget may not outgrow the score type.
const _: () = assert!(DIFF_LCS_MAX_CELLS <= (u16::MAX as usize) * (u16::MAX as usize));

/// Compute a line-level diff of `old` → `new` via a longest-common-subsequence
/// match, so unchanged lines are shared context and only the real changes are
/// marked `+`/`-`. Pure; drives the `(+A −D)` summaries and the diff cells.
/// Memory-bounded: the shared prefix/suffix never enter the LCS table, and a
/// changed middle past `DIFF_LCS_MAX_CELLS` falls back to remove-all/add-all.
#[must_use]
pub fn diff_lines(old: &str, new: &str) -> Diff {
    let a: Vec<&str> = if old.is_empty() {
        Vec::new()
    } else {
        old.lines().collect()
    };
    let b: Vec<&str> = if new.is_empty() {
        Vec::new()
    } else {
        new.lines().collect()
    };
    // Trim the common prefix and suffix — context that never needs the table.
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let mut lines: Vec<DiffLine> = a[..prefix]
        .iter()
        .map(|l| DiffLine::Context(l.to_string()))
        .collect();
    let am = &a[prefix..a.len() - suffix];
    let bm = &b[prefix..b.len() - suffix];
    let (mut added, mut removed) = (0usize, 0usize);
    if am.is_empty() || bm.is_empty() || am.len().saturating_mul(bm.len()) > DIFF_LCS_MAX_CELLS {
        // No possible matches, or past the budget: a plain replacement block.
        for l in am {
            lines.push(DiffLine::Remove(l.to_string()));
            removed += 1;
        }
        for l in bm {
            lines.push(DiffLine::Add(l.to_string()));
            added += 1;
        }
    } else {
        // LCS lengths over the changed middle only. Two-byte scores suffice
        // under the cell budget; one flat allocation avoids a heap block per
        // old line. Boundary zeros are implicit, so even a 1×1M middle stays
        // within the same 1M cells instead of allocating a second million.
        let (n, m) = (am.len(), bm.len());
        let mut lcs = vec![0u16; n * m];
        let score = |table: &[u16], i: usize, j: usize| {
            if i < n && j < m { table[i * m + j] } else { 0 }
        };
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[i * m + j] = if am[i] == bm[j] {
                    score(&lcs, i + 1, j + 1) + 1
                } else {
                    score(&lcs, i + 1, j).max(score(&lcs, i, j + 1))
                };
            }
        }
        // Walk the table to reconstruct the diff.
        let (mut i, mut j) = (0usize, 0usize);
        while i < n && j < m {
            if am[i] == bm[j] {
                lines.push(DiffLine::Context(am[i].to_string()));
                i += 1;
                j += 1;
            } else if score(&lcs, i + 1, j) >= score(&lcs, i, j + 1) {
                lines.push(DiffLine::Remove(am[i].to_string()));
                removed += 1;
                i += 1;
            } else {
                lines.push(DiffLine::Add(bm[j].to_string()));
                added += 1;
                j += 1;
            }
        }
        while i < n {
            lines.push(DiffLine::Remove(am[i].to_string()));
            removed += 1;
            i += 1;
        }
        while j < m {
            lines.push(DiffLine::Add(bm[j].to_string()));
            added += 1;
            j += 1;
        }
    }
    lines.extend(
        a[a.len() - suffix..]
            .iter()
            .map(|l| DiffLine::Context(l.to_string())),
    );
    Diff {
        lines,
        added,
        removed,
    }
}

/// The `(+A −D)` count summary string for a diff.
#[must_use]
pub fn diff_summary(added: usize, removed: usize) -> String {
    format!("(+{added} -{removed})")
}

/// How many unchanged context lines a numbered diff body shows around each
/// change run (git's and codex's default), the runs merged into one hunk when
/// their context ranges touch.
pub const DIFF_CONTEXT_LINES: usize = 3;

/// Render numbered gutter rows — `(line number, rest)` pairs, a `None` number
/// for the `⋮` hunk-gap row — right-aligning every number to the widest one
/// shown, capped at [`DIFF_MAX_LINES`] rows with a `… N more lines` tail note.
/// The shared body format of [`render_numbered_content`] (`{n:>W} {text}`) and
/// [`render_numbered_diff`] (`{n:>W} {sign}{text}`): what the model reads back
/// *and* what the TUI re-styles into the codex-look cell (`ui::tool_lines`).
fn render_gutter_rows(rows: &[(Option<usize>, String)]) -> String {
    let shown = &rows[..rows.len().min(DIFF_MAX_LINES)];
    let width = shown
        .iter()
        .filter_map(|(no, _)| *no)
        .max()
        .unwrap_or(1)
        .to_string()
        .len();
    let mut out = String::new();
    for (no, rest) in shown {
        match no {
            Some(n) => out.push_str(&format!("{n:>width$} {rest}\n")),
            None => out.push_str(&format!("{:>width$} {rest}\n", "")),
        }
    }
    let hidden = rows[shown.len()..]
        .iter()
        .filter(|(no, _)| no.is_some())
        .count();
    if hidden > 0 {
        out.push_str(&format!("… {hidden} more lines\n"));
    }
    if out.ends_with('\n') {
        out.pop();
    }
    out
}

/// Render a brand-new file's contents as numbered lines (`{n:>W} {text}`,
/// Claude-Code's `Write` preview) — the body under the `Wrote …` head.
/// Capped like the diff body; empty content renders as an empty string.
#[must_use]
pub fn render_numbered_content(content: &str) -> String {
    let rows: Vec<(Option<usize>, String)> = content
        .lines()
        .enumerate()
        .map(|(i, line)| (Some(i + 1), line.to_string()))
        .collect();
    render_gutter_rows(&rows)
}

/// Render a diff as numbered hunks (codex's `diff_render` body): only the
/// change runs plus [`DIFF_CONTEXT_LINES`] of context each side, touching runs
/// merged, distant hunks separated by a `⋮` gap row. Each row is
/// `{n:>W} {sign}{text}` — sign `+`/`-`/space — context and added lines
/// numbered by the **new** file, removed lines by the **old** one. This is the
/// `output` sent back to the model *and* shown in the cell (the TUI restyles
/// the rows — see `ui.rs`).
#[must_use]
pub fn render_numbered_diff(diff: &Diff) -> String {
    // Number every diff line first; remember which are changes.
    let mut numbered: Vec<(usize, char, &str, bool)> = Vec::with_capacity(diff.lines.len());
    let (mut old_no, mut new_no) = (1usize, 1usize);
    for line in &diff.lines {
        match line {
            DiffLine::Context(t) => {
                numbered.push((new_no, ' ', t, false));
                old_no += 1;
                new_no += 1;
            }
            DiffLine::Add(t) => {
                numbered.push((new_no, '+', t, true));
                new_no += 1;
            }
            DiffLine::Remove(t) => {
                numbered.push((old_no, '-', t, true));
                old_no += 1;
            }
        }
    }
    // Hunks: each change's context range, merged while the ranges touch.
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for (i, &(_, _, _, changed)) in numbered.iter().enumerate() {
        if !changed {
            continue;
        }
        let start = i.saturating_sub(DIFF_CONTEXT_LINES);
        let end = (i + DIFF_CONTEXT_LINES).min(numbered.len() - 1);
        match hunks.last_mut() {
            Some((_, last_end)) if start <= *last_end + 1 => *last_end = (*last_end).max(end),
            _ => hunks.push((start, end)),
        }
    }
    let mut rows: Vec<(Option<usize>, String)> = Vec::new();
    for (h, &(start, end)) in hunks.iter().enumerate() {
        if h > 0 {
            rows.push((None, "⋮".to_string()));
        }
        for &(no, sign, text, _) in &numbered[start..=end] {
            rows.push((Some(no), format!("{sign}{text}")));
        }
    }
    render_gutter_rows(&rows)
}

/// The `write` tool's report for brand-new content — Claude-Code's
/// `Wrote {N} lines to {path}` head over the numbered contents
/// ([`render_numbered_content`]). `path` is the display form the caller chose
/// (the executor passes the cwd-relative [`display_path`]); the head doubles
/// as the model-facing result, exactly what the cell shows. Shared with the
/// offline dummy so a scripted `Write` cell is byte-for-byte the live one
/// (`docs/testing/dummy-backend.md`).
#[must_use]
pub fn write_report(path: &str, content: &str) -> String {
    let lines = content.lines().count();
    let head = format!(
        "Wrote {lines} line{} to {path}",
        if lines == 1 { "" } else { "s" }
    );
    let body = render_numbered_content(content);
    if body.is_empty() {
        head
    } else {
        format!("{head}\n{body}")
    }
}

/// The `write`/`edit` report for a change to existing content — the
/// `Updated {path} (+A -D)` head over the numbered diff hunks
/// ([`render_numbered_diff`]), or `No changes to {path}` when the diff is
/// empty. `path` is the display form the caller chose (the executor passes
/// the cwd-relative [`display_path`]). The [`write_report`] twin, shared with
/// the offline dummy for the same byte-parity.
#[must_use]
pub fn update_report(path: &str, old: &str, new: &str) -> String {
    let diff = diff_lines(old, new);
    if diff.added == 0 && diff.removed == 0 {
        return format!("No changes to {path}");
    }
    let summary = diff_summary(diff.added, diff.removed);
    format!("Updated {path} {summary}\n{}", render_numbered_diff(&diff))
}

/// The clause every `write`/`edit` acknowledgement closes with. It is a claim
/// about the *replayed* context, not a courtesy: the call's own arguments now
/// ride the conversation verbatim ([`crate::context::context_messages`]), so
/// the content the model just wrote — or the exact substrings it swapped — are
/// still in front of it next turn and a read-back would upload them twice.
pub const FILE_STATE_NOTE: &str =
    "(file state is current in your context — no need to read it back)";

/// The `write` tool's **model-facing** result — the one-line twin of
/// [`write_report`], whose numbered body stays on the cell. An overwrite says
/// *overwritten* rather than borrowing `edit`'s "updated": that the file
/// already existed is a fact only the executor knows, and a model that
/// expected to create it should hear so.
#[must_use]
pub fn write_ack(path: &str, created: bool) -> String {
    let verb = if created { "created" } else { "overwritten" };
    format!("File {verb} successfully at: {path} {FILE_STATE_NOTE}")
}

/// The `edit` tool's **model-facing** result — [`write_ack`]'s twin over
/// [`update_report`]'s diff hunks. A `replace_all` that changed more than the
/// one place the model named says so on a second line: the collapsed result
/// would otherwise hide the only fact the diff carried that the arguments
/// don't.
#[must_use]
pub fn edit_ack(path: &str, replacements: usize) -> String {
    let head = format!("The file {path} has been updated successfully. {FILE_STATE_NOTE}");
    if replacements > 1 {
        format!("{head}\n\nReplaced {replacements} occurrences.")
    } else {
        head
    }
}

/// Frame a `bash` command's captured output for the model the way codex does:
/// an `Exit code: N` line, then the (already-truncated) output. A zero exit
/// with empty output reports `(no output)`.
#[must_use]
pub fn format_exec_output(exit_code: Option<i32>, output: &str) -> String {
    let code = match exit_code {
        Some(c) => c.to_string(),
        None => "killed by signal".to_string(),
    };
    let body = if output.trim().is_empty() {
        "(no output)"
    } else {
        output
    };
    format!("Exit code: {code}\n{body}")
}

/// Truncate `s` to at most `max_bytes` bytes on a char boundary, returning the
/// retained head and whether anything was dropped. Used to bound a tool's
/// output before it goes back to the model.
#[must_use]
pub fn truncate_output(s: String, max_bytes: usize) -> (String, bool) {
    if s.len() <= max_bytes {
        // The common case (most outputs are under the cap): hand the input
        // back untouched — every tool result flows through here, so a copy on
        // this path taxed each bash/read/MCP call one whole-output duplicate.
        return (s, false);
    }
    let mut cut = max_bytes;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    // Allocate the (small) kept head and drop the big original, rather than
    // truncating in place — `String::truncate` would keep the oversized
    // capacity alive for as long as the output is retained.
    (s[..cut].to_string(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_tool_headers_name_the_action_and_only_its_main_argument() {
        assert_eq!(display_name("get_goal"), "GetGoal");
        assert_eq!(display_name("create_goal"), "CreateGoal");
        assert_eq!(display_name("update_goal"), "UpdateGoal");
        assert_eq!(summarize_call("get_goal", "{}"), "");
        assert_eq!(
            summarize_call(
                "create_goal",
                r#"{"objective":"Fix\ntests","token_budget":42}"#
            ),
            "Fix tests"
        );
        assert_eq!(
            summarize_call("update_goal", r#"{"status":"blocked"}"#),
            "blocked"
        );
    }

    #[test]
    fn read_window_is_format_read_over_the_whole_file() {
        let files: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"a".to_vec(),
            b"a\n".to_vec(),
            b"\n".to_vec(),
            b"\n\n".to_vec(),
            b"one\ntwo\r\nthree\r\n\r\nfour".to_vec(),
            b"tail\r".to_vec(),
            b"x\r\r\ny\r".to_vec(),
            b"bad \xE2\x82\nbytes \xFF\xFE end\n\xF0\x9F\x98".to_vec(),
            "猫 cat\n🐈‍⬛ black cat\n".repeat(50).into_bytes(),
            (0..300)
                .map(|i| format!("{i}\n"))
                .collect::<String>()
                .into_bytes(),
            ("x".repeat(5000) + "\n" + &"y".repeat(3000)).into_bytes(),
            ("ä".repeat(70) + "\r\n").repeat(40).into_bytes(),
        ];
        let offsets = [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(7),
            Some(299),
            Some(301),
            Some(10_000),
        ];
        let limits = [None, Some(0), Some(1), Some(3), Some(50), Some(2_000)];
        for bytes in &files {
            let content = String::from_utf8_lossy(bytes);
            for offset in offsets {
                for limit in limits {
                    for max_bytes in [0, 1, 2, 5, 64, 100, 999, 64 * 1024] {
                        let expected = if content.is_empty() {
                            ReadWindow::Empty
                        } else {
                            let (text, truncated) =
                                truncate_output(format_read(&content, offset, limit), max_bytes);
                            ReadWindow::Text(text, truncated)
                        };
                        // Small buffers put every chunk edge inside a line,
                        // a `\r\n` and a multi-byte character.
                        for capacity in [1, 3, 8192] {
                            let reader = std::io::BufReader::with_capacity(capacity, &bytes[..]);
                            let got = read_window(reader, offset, limit, max_bytes)
                                .expect("an in-memory read");
                            assert_eq!(
                                got,
                                expected,
                                "{:?} offset {offset:?} limit {limit:?} cap {max_bytes} buffer {capacity}",
                                String::from_utf8_lossy(&bytes[..bytes.len().min(40)])
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn tool_specs_offers_the_named_tools() {
        let specs = tool_specs();
        let names: Vec<&str> = specs
            .iter()
            .map(|s| s["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, TOOL_NAMES);
        assert_eq!(names[0], SHELL_TOOL);
    }

    #[test]
    fn the_unix_catalog_keeps_its_names_and_order() {
        let specs = tool_specs_for(false);
        let names: Vec<&str> = specs
            .iter()
            .map(|s| s["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "bash", "read", "write", "edit", "bashsend", "bashwait", "bashkill", "bashlist"
            ],
            "the companions follow the file tools, so those keep their places"
        );
        assert!(
            !names.contains(&BASH_SESSION_TOOL_NAME),
            "the legacy tool is executed, never offered"
        );
    }

    #[test]
    fn powershell_catalog_has_only_the_captured_shell_tools() {
        let specs = tool_specs_for(true);
        let names: Vec<&str> = specs
            .iter()
            .map(|s| s["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "powershell",
                "read",
                "write",
                "edit",
                "powershellwait",
                "powershellkill",
                "powershelllist"
            ]
        );
        let launch = &specs[0]["function"];
        let description = launch["description"].as_str().unwrap();
        for phrase in [
            "PowerShell",
            "non-interactive",
            "separate terminal",
            "powershellwait",
            "powershellkill",
            "`wait: 0`",
        ] {
            assert!(
                description.contains(phrase),
                "missing {phrase}: {description}"
            );
        }
        let params = &launch["parameters"];
        assert_eq!(params["required"], json!(["command"]));
        assert_eq!(params["properties"]["wait"]["type"], "number");
        assert_eq!(
            specs[4]["function"]["parameters"]["required"],
            json!(["session_id"])
        );
        assert_eq!(
            specs[5]["function"]["parameters"]["required"],
            json!(["session_id"])
        );
        assert_eq!(specs[6]["function"]["parameters"]["properties"], json!({}));
    }

    #[test]
    fn powershell_summaries_and_labels_work_on_every_host() {
        let script = "  & .\\test.ps1\nWrite-Output 'a  b'\n";
        let arguments =
            json!({ "command": script, "description": " Test the project " }).to_string();
        assert_eq!(summarize_call("powershell", &arguments), script);
        assert_eq!(
            call_description("powershell", &arguments).as_deref(),
            Some("Test the project")
        );
        assert_eq!(display_name("powershell"), "PowerShell");
        let args = r#"{"session_id":"b1"}"#;
        for (wire, display) in [
            ("powershellwait", "PowerShellWait"),
            ("powershellkill", "PowerShellKill"),
        ] {
            assert_eq!(display_name(wire), display);
            assert_eq!(summarize_call(wire, args), "b1");
            assert_eq!(
                summarize_call_naming(wire, args, &|_| Some("& .\\test.ps1".into())),
                "& .\\test.ps1"
            );
        }
        assert_eq!(display_name("powershelllist"), "PowerShellList");
        assert_eq!(summarize_call("powershelllist", "{}"), "");
        assert_eq!(
            session_wait_ms("powershellwait", Some(r#"{"wait":47}"#)),
            47_000
        );
    }

    // --- interactive shells (docs/tools/interactive-shell.md) ---

    #[test]
    fn bash_takes_a_command_a_wait_and_a_description() {
        // One action, three parameters, no switch that changes what the call
        // means (docs/tools/bash-tools.md): every command has a terminal, and
        // `wait: 0` is the background.
        let spec = shell_spec("bash");
        let params = &spec["function"]["parameters"];
        assert_eq!(params["required"], json!(["command"]));
        let props = params["properties"].as_object().unwrap();
        let mut names: Vec<&str> = props.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["command", "description", "wait"]);
        assert_eq!(props["wait"]["type"], "number");
        for gone in ["tty", "timeout", "timeout_ms", "run_in_background"] {
            assert!(props.get(gone).is_none(), "`{gone}` is not offered");
        }
    }

    #[test]
    fn the_companions_are_one_word_each_like_the_task_tools() {
        // `bashsend`, not `bash_send`: the task tools' convention, and the
        // display name lowercases to the wire name, so the context replay
        // needs no table for them.
        for name in [
            BASH_SEND_TOOL,
            BASH_WAIT_TOOL,
            BASH_KILL_TOOL,
            BASH_LIST_TOOL,
        ] {
            assert!(!name.contains('_'), "{name}");
            assert!(name.starts_with("bash"), "{name}");
            assert_eq!(display_name(name).to_ascii_lowercase(), name);
            assert!(is_bash_family(name), "{name}");
        }
        assert_eq!(display_name(BASH_SEND_TOOL), "BashSend");
        assert_eq!(display_name(BASH_WAIT_TOOL), "BashWait");
        assert_eq!(display_name(BASH_KILL_TOOL), "BashKill");
        assert_eq!(display_name(BASH_LIST_TOOL), "BashList");
        assert!(is_bash_family("bash") && is_bash_family(BASH_SESSION_TOOL_NAME));
        assert!(!is_bash_family("read") && !is_bash_family("bashful"));
    }

    #[test]
    fn each_companion_takes_only_what_its_one_action_needs() {
        let params = |spec: Value| spec["function"]["parameters"].clone();
        let names = |params: &Value| {
            let mut names: Vec<String> = params["properties"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            names.sort_unstable();
            names
        };
        let send = params(bash_send_spec());
        assert_eq!(names(&send), ["input", "session_id"]);
        assert_eq!(send["required"], json!(["session_id", "input"]));
        let wait = params(shell_wait_spec("bash"));
        assert_eq!(names(&wait), ["session_id", "wait"]);
        assert_eq!(wait["required"], json!(["session_id"]));
        let kill = params(shell_kill_spec("bash"));
        assert_eq!(names(&kill), ["session_id"]);
        assert_eq!(kill["required"], json!(["session_id"]));
        let list = params(shell_list_spec("bash"));
        assert!(names(&list).is_empty());
    }

    #[test]
    fn numbers_arrive_as_whatever_json_number_the_model_writes() {
        // grok-4.5 sends every number as a float — `"timeout": 5000.0` —
        // which the schemas' `number` allows; refused, a live run spent all
        // twenty of its calls on the one error, unable to write an integer.
        let bash: BashArgs = parse_args(r#"{"command":"htop","wait":5.0}"#).unwrap();
        assert_eq!(bash.wait, Some(5));
        let bash: BashArgs = parse_args(r#"{"command":"ls","wait":"25"}"#).unwrap();
        assert_eq!(bash.wait, Some(25), "a number in a string");
        let bash: BashArgs = parse_args(r#"{"command":"ls","wait":null}"#).unwrap();
        assert_eq!(bash.wait, None);
        let bash: BashArgs = parse_args(r#"{"command":"ls","timeout":2500.0}"#).unwrap();
        assert_eq!(bash.timeout, Some(2500), "the old spelling too");
        let wait: WaitArgs = parse_args(r#"{"session_id":"b1","wait":1.4}"#).unwrap();
        assert_eq!(wait.wait, Some(2), "a fraction rounds up");
        let session: SessionArgs = parse_args(r#"{"session_id":"b1","timeout":1500.4}"#).unwrap();
        assert_eq!(session.timeout, Some(1501));
        let read: ReadArgs = parse_args(r#"{"path":"a.txt","offset":10.0,"limit":"20"}"#).unwrap();
        assert_eq!((read.offset, read.limit), (Some(10), Some(20)));
        assert_eq!(
            bash_wait_ms(Some(r#"{"command":"x","wait":90.0}"#)),
            90_000,
            "the running cell's clock reads the same number"
        );
    }

    #[test]
    fn a_wait_under_a_second_is_no_background_launch() {
        // `wait: 0` starts the command in the background, so a wait must
        // never round down to it.
        for short in ["0.3", "\"0.5\"", "0.001"] {
            let args = format!(r#"{{"command":"ls","wait":{short}}}"#);
            let bash: BashArgs = parse_args(&args).unwrap();
            assert!(!bash.background(), "{short}");
            assert_eq!(bash_wait_ms(Some(&args)), 1_000, "{short}");
        }
        let bash: BashArgs = parse_args(r#"{"command":"npm run dev","wait":0.0}"#).unwrap();
        assert!(bash.background());
    }

    #[test]
    fn a_number_that_cannot_be_a_count_is_refused_with_a_reason() {
        for bad in ["-5", "-0.5", "\"soon\"", "true", "{}"] {
            let err =
                parse_args::<BashArgs>(&format!(r#"{{"command":"ls","wait":{bad}}}"#)).unwrap_err();
            assert!(err.contains("non-negative number"), "{bad}: {err}");
        }
    }

    #[test]
    fn flags_arrive_as_booleans_or_their_names() {
        let bash: BashArgs =
            parse_args(r#"{"command":"npm run dev","run_in_background":"true"}"#).unwrap();
        assert!(bash.background());
        let bash: BashArgs = parse_args(r#"{"command":"ls","run_in_background":"false"}"#).unwrap();
        assert!(!bash.background());
        let session: SessionArgs = parse_args(r#"{"session_id":"b1","kill":"True"}"#).unwrap();
        assert!(session.kill);
        let edit: EditArgs =
            parse_args(r#"{"path":"a","old_string":"x","new_string":"y","replace_all":null}"#)
                .unwrap();
        assert!(!edit.replace_all);
        let err =
            parse_args::<BashArgs>(r#"{"command":"ls","run_in_background":"yes"}"#).unwrap_err();
        assert!(err.contains("true or false"), "{err}");
        // `tty` is no longer a parameter — every command has a terminal —
        // and a call that still sends it is not refused over it.
        let bash: BashArgs = parse_args(r#"{"command":"python3","tty":true}"#).unwrap();
        assert_eq!(bash.command(), "python3");
    }

    #[test]
    fn a_trailing_ampersand_is_dropped_for_a_command_already_in_the_background() {
        // `./burn.sh &` with `run_in_background: true`: the `&` backgrounds
        // it a second time, the task's shell exits at once, and the task's
        // reap stops what it started. kimi-k2-6 and nemotron-3-super both
        // wrote exactly that after being told to use `run_in_background`.
        assert_eq!(without_trailing_ampersand("./burn.sh &"), "./burn.sh");
        assert_eq!(
            without_trailing_ampersand("yes > /dev/null 2>&1 &  "),
            "yes > /dev/null 2>&1"
        );
        assert_eq!(
            without_trailing_ampersand("python3 -m http.server&"),
            "python3 -m http.server"
        );
        for kept in [
            "make && make test",
            "echo \\&",
            "sleep 1",
            "&",
            "a &&",
            "cmd 2>&",
            "echo 'a &'",
            "echo a # then b &",
            "cat <<'END&'\ntext\nEND&",
        ] {
            assert_eq!(without_trailing_ampersand(kept), kept, "{kept}");
        }
    }

    #[test]
    fn a_trailing_ampersand_starts_the_command_in_the_background() {
        // `npm run dev &` asks for the background: in a shell that then
        // exits, the `&` would only get the server stopped with it
        // (docs/tools/bash-tools.md).
        let bash: BashArgs = parse_args(r#"{"command":"npm run dev &"}"#).unwrap();
        assert!(bash.background());
        assert_eq!(bash.command(), "npm run dev");
        // With a comment behind it, it still ends the command.
        let noted: BashArgs = parse_args(r#"{"command":"npm run dev & # serve"}"#).unwrap();
        assert!(noted.background());
        assert_eq!(noted.command(), "npm run dev");
        let chained: BashArgs = parse_args(r#"{"command":"make && make test"}"#).unwrap();
        assert!(!chained.background());
        assert_eq!(chained.command(), "make && make test");
        // In a comment it is no `&` at all: the call waits for the command.
        let told: BashArgs = parse_args(r#"{"command":"make # not `make &`, &"}"#).unwrap();
        assert!(!told.background());
        assert_eq!(told.command(), "make # not `make &`, &");
    }

    #[test]
    fn bashsend_description_teaches_the_key_notation() {
        let desc = bash_send_spec()["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        for key in ["<Enter>", "<C-c>", "<Up>", "<Esc>"] {
            assert!(desc.contains(key), "`{key}` in: {desc}");
        }
        assert!(desc.contains("newline presses Enter"), "got {desc}");
        assert!(
            desc.contains("password"),
            "the one thing never to guess: {desc}"
        );
        // Caught live: models sending every answer at once (the program
        // then asks something they did not expect).
        assert!(desc.contains("one prompt per call"), "got {desc}");
        // Caught live: models drove full-screen programs like line prompts —
        // `M<Enter>` into btop, `<Left><Enter>` to sort it, where btop's
        // Enter opens a process — and one read mc's key bar `7Mkdir` as the
        // digit 7, which mc typed into its command line.
        assert!(desc.contains("not `q<Enter>`"), "got {desc}");
        assert!(desc.contains("`7Mkdir` as <F7>"), "got {desc}");
        // One action: nothing about waiting or killing to mix up with it.
        assert!(!desc.contains("kill"), "got {desc}");
        assert!(desc.len() < 700, "{} chars: {desc}", desc.len());
    }

    #[test]
    fn bashwait_and_bashkill_say_what_they_are_for() {
        let wait = shell_wait_spec("bash")["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            wait.contains("since your last look"),
            "only new output: {wait}"
        );
        assert!(wait.contains("`wait: 0` just checks"), "got {wait}");
        assert!(wait.contains("long build"), "what it is for: {wait}");
        let kill = shell_kill_spec("bash")["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(kill.contains("everything it started"), "got {kill}");
        assert!(kill.contains("abandon"), "what kill is for: {kill}");
    }

    #[test]
    fn bashsend_input_examples_press_enter_by_name() {
        // Caught live: an example shown as `"y\n"` was copied as a
        // backslash and an `n` — escaped twice in the model's JSON, so the
        // program never saw an Enter. A named key cannot be copied wrong.
        let spec = bash_send_spec();
        let input = spec["function"]["parameters"]["properties"]["input"]["description"]
            .as_str()
            .unwrap();
        assert!(input.contains("y<Enter>"), "got {input}");
        assert!(!input.contains('\\'), "no escapes to copy: {input}");
    }

    #[test]
    fn session_args_take_the_short_names_a_model_reaches_for() {
        for field in ["session_id", "id", "shell_id", "sessionId", "bash_id"] {
            let send: SendArgs =
                parse_args(&format!(r#"{{"{field}":"b1","input":"y<Enter>"}}"#)).unwrap();
            assert_eq!(send.session_id, "b1", "{field}");
            let kill: KillArgs = parse_args(&format!(r#"{{"{field}":"b1"}}"#)).unwrap();
            assert_eq!(kill.session_id, "b1", "{field}");
        }
        let send: SendArgs = parse_args(r#"{"session_id":"b1"}"#).unwrap();
        assert_eq!(
            send.input, "",
            "nothing typed is said in the report, not refused"
        );
    }

    #[test]
    fn session_args_parse_with_their_defaults() {
        let a: SessionArgs = parse_args(r#"{"session_id":"b7x2k9m1q"}"#).unwrap();
        assert_eq!(a.session_id, "b7x2k9m1q");
        assert_eq!(a.input, None);
        assert!(!a.kill);
        assert_eq!(a.timeout_ms(), SESSION_DEFAULT_TIMEOUT_MS);
        assert_eq!(SESSION_DEFAULT_TIMEOUT_MS, 10_000, "the schema's default");
        let b: SessionArgs =
            parse_args(r#"{"session_id":"s","input":"y\n","timeout":999999999,"kill":true}"#)
                .unwrap();
        assert_eq!(b.input.as_deref(), Some("y\n"));
        assert!(b.kill);
        // The pre-rename spelling still parses.
        let stop: SessionArgs = parse_args(r#"{"session_id":"s","stop":true}"#).unwrap();
        assert!(stop.kill);
        assert_eq!(b.timeout_ms(), BASH_MAX_TIMEOUT_MS, "clamped like bash's");
        // A model reaching for the obvious short name is not refused.
        let c: SessionArgs = parse_args(r#"{"id":"s2"}"#).unwrap();
        assert_eq!(c.session_id, "s2");
    }

    #[test]
    fn a_session_call_summarises_as_what_it_did_to_which_session() {
        assert_eq!(
            summarize_call(
                BASH_SEND_TOOL,
                r#"{"session_id":"b7x2k9m1q","input":"print(1)<Enter>"}"#
            ),
            "b7x2k9m1q ← print(1)⏎"
        );
        assert_eq!(
            summarize_call(
                BASH_SEND_TOOL,
                r#"{"session_id":"b7x2k9m1q","input":"<Down><enter>"}"#
            ),
            "b7x2k9m1q ← <Down>⏎"
        );
        assert_eq!(
            summarize_call(BASH_WAIT_TOOL, r#"{"session_id":"b7x2k9m1q","wait":30}"#),
            "b7x2k9m1q"
        );
        assert_eq!(
            summarize_call(BASH_KILL_TOOL, r#"{"session_id":"b7x2k9m1q"}"#),
            "b7x2k9m1q"
        );
        assert_eq!(summarize_call(BASH_LIST_TOOL, "{}"), "");
        // The legacy tool keeps its old header — what it typed, then the
        // kill that follows it.
        assert_eq!(display_name(BASH_SESSION_TOOL_NAME), "BashSession");
        assert_eq!(
            summarize_call(
                BASH_SESSION_TOOL_NAME,
                r#"{"session_id":"b7x2k9m1q","input":"q","kill":true}"#
            ),
            "b7x2k9m1q ← q · kill"
        );
        // A pasted script stays a header, not a page — the terminal's echo
        // shows the whole of it in the output below.
        let long = "x".repeat(500);
        let summary = summarize_call(
            BASH_SEND_TOOL,
            &json!({"session_id": "s1", "input": long}).to_string(),
        );
        assert!(summary.chars().count() <= 130, "{summary}");
        assert!(summary.ends_with('…'), "{summary}");
    }

    #[test]
    fn a_session_call_is_summarized_by_the_command_its_session_runs() {
        // The header the permission prompt sits under, and a refused cell
        // keeps, names the program — not the id, which says nothing to a
        // person (docs/tools/bash-tools.md).
        let known = |id: &str| (id == "b5xg4o2w0").then(|| "sudo pacman -Syy".to_string());
        let summarize = |name: &str, arguments: serde_json::Value| {
            summarize_call_naming(name, &arguments.to_string(), &known)
        };
        assert_eq!(
            summarize(
                BASH_SEND_TOOL,
                json!({"session_id": "b5xg4o2w0", "input": "password123<Enter>"})
            ),
            "sudo pacman -Syy ← password123⏎"
        );
        assert_eq!(
            summarize(
                BASH_SEND_TOOL,
                json!({"session_id": "b5xg4o2w0", "input": "y<Enter>"})
            ),
            session_title("sudo pacman -Syy", Some("y<Enter>"), false),
            "the header the executor refines to, so nothing changes when it runs"
        );
        assert_eq!(
            summarize(BASH_WAIT_TOOL, json!({"session_id": "b5xg4o2w0"})),
            "sudo pacman -Syy"
        );
        assert_eq!(
            summarize(BASH_KILL_TOOL, json!({"session_id": "b5xg4o2w0"})),
            "sudo pacman -Syy"
        );
        assert_eq!(
            summarize(
                BASH_SESSION_TOOL_NAME,
                json!({"session_id": "b5xg4o2w0", "kill": true})
            ),
            "sudo pacman -Syy · kill"
        );
        assert_eq!(
            summarize(
                BASH_SEND_TOOL,
                json!({"session_id": "bnope", "input": "y<Enter>"})
            ),
            "bnope ← y⏎",
            "a session nothing answers to keeps its id"
        );
        assert_eq!(
            summarize_call_naming("bash", r#"{"command":"ls -la"}"#, &known),
            "ls -la"
        );
    }

    #[test]
    fn a_session_title_names_the_command_the_keys_go_to() {
        assert_eq!(
            session_title("python3", Some("print(1)\n"), false),
            "python3 ← print(1)⏎"
        );
        assert_eq!(
            session_title("sudo pacman -Syy", Some("y\n"), false),
            "sudo pacman -Syy ← y⏎"
        );
        assert_eq!(session_title("python3", None, false), "python3");
        assert_eq!(session_title("python3", None, true), "python3 · kill");
        // A heredoc is a header's one line, cut.
        let title = session_title(&format!("cat <<EOF\n{}\nEOF", "x".repeat(200)), None, false);
        assert!(!title.contains('\n'), "{title}");
        assert!(
            title.chars().count() <= 61 && title.ends_with('…'),
            "{title}"
        );
    }

    #[test]
    fn the_skill_description_is_brief_and_says_to_load_only_once() {
        let spec = skill_spec();
        let desc = spec["function"]["description"].as_str().unwrap();
        assert!(
            desc.len() <= 500,
            "the tool guidance must stay short: {} bytes",
            desc.len()
        );
        assert!(desc.contains("Load each skill only once"), "{desc}");
        assert!(
            !desc.contains("Never mention a skill without"),
            "using loaded instructions needs no call"
        );
    }

    #[test]
    fn the_skill_description_teaches_both_ways_a_message_names_one() {
        // The composer's `$` picker inserts mentions like `$commit`
        // (docs/input/skill-mentions.md) — the description is where the model
        // learns one is a load request, since the `<system-reminder>`
        // listing carries the roster alone. So is a message that opens with
        // `/commit`: the app makes that call itself wherever it can, and
        // leaves it to the model where the model's thinking hangs on making
        // it (docs/input/slash-skills.md *When the name is sent alone*).
        let desc = skill_spec()["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(desc.contains("`$<name>`"), "got {desc}");
        assert!(desc.contains("`$commit`"), "got {desc}");
        assert!(desc.contains("opens with `/<name>`"), "got {desc}");
        assert!(!desc.contains("slash command"), "got {desc}");
        assert!(!desc.contains("/<something>"), "got {desc}");
        assert!(!desc.contains("/review-pr"), "got {desc}");
    }

    #[test]
    fn the_skill_spec_takes_only_a_skill_name() {
        // `name` is the whole schema (docs/extensions/skills.md). The reference's
        // optional `args` string is gone: nothing downstream could consume
        // it without rewriting the body's own text, and a parameter the
        // loader ignores is one the model spends tokens filling in.
        let spec = skill_spec();
        assert_eq!(spec["function"]["name"], crate::skills::SKILL_TOOL_NAME);
        let params = &spec["function"]["parameters"];
        assert_eq!(params["required"], serde_json::json!(["name"]));
        assert!(params["properties"]["name"]["type"] == "string");
        assert!(
            params["properties"]["args"].is_null(),
            "the schema offers no args parameter: {params}"
        );
        assert_eq!(
            params["properties"].as_object().map(serde_json::Map::len),
            Some(1),
            "`name` is the only parameter: {params}"
        );
    }

    #[test]
    fn the_tool_search_headers_name_their_tools_and_a_search_its_query() {
        // `● ToolSearch(github pull request)`, CamelCase like the task tools,
        // and each display name lowercases back to its wire name
        // (`context::wire_tool_name`, docs/tools/tool-search.md).
        let search = crate::llm::tool_search::TOOL_SEARCH_TOOL_NAME;
        let call = crate::llm::tool_search::TOOL_CALL_TOOL_NAME;
        assert_eq!(display_name(search), "ToolSearch");
        assert_eq!(display_name(call), "ToolCall");
        assert_eq!(display_name(search).to_ascii_lowercase(), search);
        assert_eq!(display_name(call).to_ascii_lowercase(), call);
        assert_eq!(
            summarize_call(
                search,
                r#"{"query": "github pull request", "max_results": 3}"#
            ),
            "github pull request"
        );
    }

    #[test]
    fn a_skill_call_renders_as_the_references_header() {
        // `● Skill(dataviz)` — the skill name is the whole header.
        assert_eq!(display_name(crate::skills::SKILL_TOOL_NAME), "Skill");
        assert_eq!(
            summarize_call(crate::skills::SKILL_TOOL_NAME, r#"{"name":"dataviz"}"#),
            "dataviz"
        );
        // The parameter's name before, which a resumed conversation replays.
        assert_eq!(
            summarize_call(crate::skills::SKILL_TOOL_NAME, r#"{"skill":"dataviz"}"#),
            "dataviz"
        );
        // A call replayed from a rollout recorded before `args` was retired
        // still summarises to the name alone.
        assert_eq!(
            summarize_call(
                crate::skills::SKILL_TOOL_NAME,
                r#"{"skill":"dataviz","args":"revenue"}"#
            ),
            "dataviz"
        );
    }

    #[test]
    fn every_spec_is_a_function_with_a_description_and_object_schema() {
        for spec in tool_specs() {
            assert_eq!(spec["type"], "function");
            assert!(spec["function"]["description"].as_str().unwrap().len() > 20);
            assert_eq!(spec["function"]["parameters"]["type"], "object");
            // Structured-outputs friendly: additionalProperties is false.
            assert_eq!(
                spec["function"]["parameters"]["additionalProperties"],
                Value::Bool(false)
            );
        }
    }

    #[test]
    fn bash_description_teaches_the_terminal_the_wait_and_the_companions() {
        // The description carries what the model must know before calling:
        // every command has a terminal, what ends the call, what `wait`
        // does (and does not), and where a still-running command goes next.
        // Launch instructions (the log path, the completion promise) arrive
        // in the tool result when a background run actually happens —
        // repeating them here would spend tokens on every request.
        let spec = shell_spec("bash");
        let desc = spec["function"]["description"].as_str().unwrap();
        for needed in [
            "bash",
            "terminal",
            "`wait`",
            "bashsend",
            "bashwait",
            "bashkill",
            "`wait: 0`",
            "dev server",
            "you are notified when it exits",
            "non-interactive",
            "`read`",
        ] {
            assert!(desc.contains(needed), "`{needed}` in: {desc}");
        }
        for stale in [
            "tty",
            "run_in_background",
            "milliseconds",
            "bash_session",
            "task ID",
            "notification",
        ] {
            assert!(!desc.contains(stale), "stale detail `{stale}` in: {desc}");
        }
        assert!(desc.len() < 900, "{} chars: {desc}", desc.len());
    }

    #[test]
    fn agent_description_promises_a_completion_notice() {
        // The `agent` schema backgrounds by default, so it owes the same
        // promise `bash` makes, in the same words: the launch returns now
        // and the result is delivered when the agent finishes.
        let desc = agent_spec()["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            desc.contains("you are notified when one finishes"),
            "got {desc}"
        );
        assert!(!desc.contains("re-invoked"), "got {desc}");
    }

    #[test]
    fn descriptions_carry_no_ui_chrome_or_dead_ids() {
        // The model can act on none of it — where the harness renders a
        // value, or ids nothing model-facing takes back. Chrome like that
        // spends schema tokens on every request and goes stale the moment
        // the UI moves. Sweep every authored spec, parameters included
        // (MCP specs pass through the server's own text and are exempt).
        let mut specs = tool_specs_with_agents();
        specs.push(ask_spec());
        specs.push(skill_spec());
        specs.extend(task_specs());
        specs.extend(crate::llm::mcp::resource_specs());
        // No "task ID" entry: the task tools legitimately take ids back
        // (`taskget`/`taskupdate` require one), so that ban lives in the
        // bash-specific test alone.
        let stale = [
            "in the UI",
            "spinner",
            "tab chip",
            "side panel",
            "the list the user watches",
            "agent ID",
            "watch, stop, or message",
            // The noun only: a *notification* is something the harness
            // renders, while being *notified* is what the background
            // schemas promise the model itself.
            "notification",
        ];
        for spec in &specs {
            let text = spec["function"].to_string();
            for phrase in stale {
                assert!(
                    !text.contains(phrase),
                    "stale `{phrase}` in {}: {text}",
                    spec["function"]["name"]
                );
            }
        }
    }

    #[test]
    fn read_description_promises_no_line_number_handoff_to_edit() {
        // `edit` matches on exact strings — it has no line-number input, so
        // "cite exact lines to the edit tool" taught a workflow that fails.
        let specs = tool_specs();
        let desc = specs[1]["function"]["description"].as_str().unwrap();
        assert!(!desc.contains("edit"), "got {desc}");
        assert!(!desc.contains("cat -n"), "got {desc}");
    }

    #[test]
    fn ask_description_reports_the_decline_outcomes_honestly() {
        // A decline or a chat request returns a stop-and-wait instruction,
        // not per-question choices — and the auto-added free-text row is not
        // labelled "Other" (`ask::ANSWERED_*`, docs/tools/ask.md).
        let desc = ask_spec()["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(!desc.contains("\"Other\" entry"), "got {desc}");
        assert!(
            !desc.contains("the result reports what they chose"),
            "got {desc}"
        );
    }

    #[test]
    fn ask_description_leaves_the_unanswered_outcomes_to_the_result() {
        // A question nobody answers times out and its result says to keep
        // working (docs/tools/ask.md), so the description cannot promise that every
        // unanswered outcome means stop and wait. Nor does it name the
        // timeout: the result says what to do when it happens, and the
        // description rides every request.
        let desc = ask_spec()["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            desc.contains(
                "The user may instead decline or ask to chat; the result then tells you \
                 how to proceed."
            ),
            "got {desc}"
        );
        assert!(!desc.contains("in time"), "got {desc}");
        assert!(!desc.contains("stop and wait"), "got {desc}");
    }

    #[test]
    fn bash_param_descriptions_are_terse() {
        // `wait`'s one sentence says the unit, the default and the cap, and
        // the thing a model would otherwise assume from a `timeout`: that
        // the command is stopped. The `description` param says what to
        // write, never where the harness shows it.
        let specs = tool_specs();
        let props = &specs[0]["function"]["parameters"]["properties"];
        let wait = props["wait"]["description"].as_str().unwrap();
        for needed in [
            "Seconds",
            "default 120",
            "max 600",
            "not stopped",
            "0 returns at once",
        ] {
            assert!(wait.contains(needed), "`{needed}` in: {wait}");
        }
        let desc = props["description"]["description"].as_str().unwrap();
        for stale in ["UI", "notification"] {
            assert!(!desc.contains(stale), "stale detail `{stale}` in: {desc}");
        }
    }

    #[test]
    fn bash_requires_command_and_edit_requires_the_three_strings() {
        let specs = tool_specs();
        let bash = &specs[0]["function"]["parameters"]["required"];
        assert_eq!(*bash, json!(["command"]));
        let edit = &specs[3]["function"]["parameters"]["required"];
        assert_eq!(*edit, json!(["file_path", "old_string", "new_string"]));
    }

    #[test]
    fn the_file_tools_name_their_file_file_path() {
        // Claude Code's spelling, so a model trained on its tools and a hook
        // written for them read the same key — listed first, so a model that
        // writes the keys in the schema's order names the file before its
        // content (docs/tools/tools.md).
        for spec in [read_spec(), write_spec(), edit_spec()] {
            let name = spec["function"]["name"].as_str().unwrap().to_string();
            let params = &spec["function"]["parameters"];
            let properties = params["properties"].as_object().unwrap();
            assert_eq!(
                properties.keys().next().map(String::as_str),
                Some("file_path"),
                "{name}: {params}"
            );
            assert!(
                !properties.contains_key("path"),
                "{name} still offers `path`: {params}"
            );
            assert_eq!(params["required"][0], "file_path", "{name}: {params}");
        }
    }

    #[test]
    fn the_file_tools_read_file_path_and_still_take_the_old_path() {
        // `path`, the parameter's old name, still parses: a resumed
        // conversation replays calls made with it, and a model copying them
        // is not refused for it (docs/tools/tools.md).
        let write: WriteArgs = parse_args(r#"{"file_path":"a.py","content":"x"}"#).unwrap();
        assert_eq!(write.file_path, "a.py");
        let old: WriteArgs = parse_args(r#"{"path":"a.py","content":"x"}"#).unwrap();
        assert_eq!(old.file_path, "a.py");
        let read: ReadArgs = parse_args(r#"{"file_path":"b.txt","offset":3}"#).unwrap();
        assert_eq!(read.file_path, "b.txt");
        let edit: EditArgs =
            parse_args(r#"{"file_path":"c.rs","old_string":"x","new_string":"y"}"#).unwrap();
        assert_eq!(edit.file_path, "c.rs");
        let missing = parse_args::<WriteArgs>(r#"{"content":"x"}"#).unwrap_err();
        assert!(missing.contains("`file_path`"), "{missing}");
    }

    #[test]
    fn bash_args_read_the_wait_in_seconds_and_the_old_spellings() {
        let wait_ms = |args: &str| parse_args::<BashArgs>(args).unwrap().wait_ms();
        assert_eq!(wait_ms(r#"{"command":"ls -la"}"#), BASH_DEFAULT_TIMEOUT_MS);
        assert_eq!(
            BASH_DEFAULT_TIMEOUT_MS, 120_000,
            "the schema's stated default"
        );
        assert_eq!(wait_ms(r#"{"command":"x","wait":30}"#), 30_000);
        assert_eq!(
            wait_ms(r#"{"command":"x","wait":9999}"#),
            BASH_MAX_TIMEOUT_MS,
            "clamped to the cap"
        );
        assert_eq!(BASH_MAX_TIMEOUT_MS, 600_000, "the schema's stated max");
        // The old spellings — milliseconds — still read (a hook's
        // `updatedInput`, an older fixture, a model's habit).
        assert_eq!(wait_ms(r#"{"command":"x","timeout":5000}"#), 5000);
        assert_eq!(wait_ms(r#"{"command":"x","timeout_ms":7000}"#), 7000);
        assert_eq!(
            wait_ms(r#"{"command":"x","wait":3,"timeout":9000}"#),
            3000,
            "the offered spelling wins"
        );
        // A `timeout` written in seconds is a wait of a few milliseconds —
        // which no longer stops the command, so the call just returns early.
        let background = |args: &str| parse_args::<BashArgs>(args).unwrap().background();
        assert!(background(r#"{"command":"npm run dev","wait":0}"#));
        assert!(!background(r#"{"command":"npm test","wait":1}"#));
        assert!(!background(r#"{"command":"npm test"}"#));
    }

    #[test]
    fn a_session_calls_wait_is_its_tools_own_rule() {
        // Each running cell names the wait its call runs under: `bashsend`'s
        // fixed budget, `bashwait`'s own `wait`, the legacy tool's
        // `timeout` — never `bash`'s two minutes by mistake.
        assert_eq!(session_wait_ms(BASH_SEND_TOOL, None), SEND_WAIT_MS);
        assert_eq!(SEND_WAIT_MS, 10_000);
        assert_eq!(
            session_wait_ms(BASH_WAIT_TOOL, None),
            BASH_DEFAULT_TIMEOUT_MS
        );
        assert_eq!(
            session_wait_ms(BASH_WAIT_TOOL, Some(r#"{"session_id":"b1","wait":30}"#)),
            30_000
        );
        assert_eq!(
            session_wait_ms(BASH_WAIT_TOOL, Some(r#"{"session_id":"b1","wait":0}"#)),
            0,
            "a look that returns at once"
        );
        assert_eq!(
            session_wait_ms(BASH_WAIT_TOOL, Some(r#"{"session_id":"b1","wait":99999}"#)),
            BASH_MAX_TIMEOUT_MS
        );
        assert_eq!(
            session_wait_ms(
                BASH_SESSION_TOOL_NAME,
                Some(r#"{"session_id":"b1","timeout":30000}"#)
            ),
            30_000
        );
        assert_eq!(
            session_wait_ms(BASH_SESSION_TOOL_NAME, Some("nope")),
            SESSION_DEFAULT_TIMEOUT_MS
        );
        let wait: WaitArgs = parse_args(r#"{"session_id":"b1","wait":5}"#).unwrap();
        assert_eq!(wait.wait_ms(), 5_000, "the executor's rule is the clock's");
    }

    #[test]
    fn bash_wait_ms_reads_the_wait_off_the_verbatim_arguments() {
        // The running cell names the wait its command's call runs under
        // (`docs/tools/tool-streaming.md`) off the call's recorded arguments alone
        // — `BashArgs::wait_ms`'s rule over the wait fields, whatever else
        // the object carries.
        assert_eq!(
            bash_wait_ms(Some(r#"{"command":"sleep 100","wait":110}"#)),
            110_000
        );
        assert_eq!(
            bash_wait_ms(Some(r#"{"command":"ls -la"}"#)),
            BASH_DEFAULT_TIMEOUT_MS,
            "a call naming no wait runs under the default"
        );
        assert_eq!(
            bash_wait_ms(None),
            BASH_DEFAULT_TIMEOUT_MS,
            "a call with no argument record (the dummy's scripted calls) runs under the default too"
        );
        assert_eq!(
            bash_wait_ms(Some(r#"{"command":"x","wait":9999}"#)),
            BASH_MAX_TIMEOUT_MS,
            "clamped to the cap, as the executor clamps it"
        );
        assert_eq!(
            bash_wait_ms(Some(r#"{"command":"x","timeout_ms":7000}"#)),
            7000,
            "the old spelling counts"
        );
        assert_eq!(
            bash_wait_ms(Some("not json")),
            BASH_DEFAULT_TIMEOUT_MS,
            "unparseable arguments fall back to the default rather than hiding the clause"
        );
    }

    #[test]
    fn parse_args_treats_empty_arguments_as_an_empty_object() {
        // A no-arg call sometimes streams as "" — must not be a hard error for
        // a tool whose fields are all optional.
        #[derive(Deserialize)]
        struct Empty {}
        assert!(parse_args::<Empty>("").is_ok());
    }

    #[test]
    fn parse_args_reports_a_missing_required_field() {
        let err = parse_args::<BashArgs>("{}").unwrap_err();
        assert!(err.contains("invalid tool arguments"), "got {err}");
    }

    #[test]
    fn display_name_title_cases_the_known_tools() {
        assert_eq!(display_name("bash"), "Bash");
        assert_eq!(display_name("read"), "Read");
        assert_eq!(display_name("write"), "Write");
        assert_eq!(display_name("edit"), "Edit");
        assert_eq!(display_name("mystery"), "mystery");
    }

    #[test]
    fn the_imagegen_header_names_the_tool_and_its_prompt() {
        // `● ImageGen(a red fox at dawn)`, and the display name lowercases
        // back to the wire name (`context::wire_tool_name`).
        let name = crate::llm::imagegen::IMAGEGEN_TOOL_NAME;
        assert_eq!(
            display_name(name),
            crate::llm::imagegen::IMAGEGEN_TOOL_DISPLAY
        );
        assert_eq!(display_name(name).to_ascii_lowercase(), name);
        assert_eq!(
            summarize_call(
                name,
                r#"{"prompt": "a red fox\nat dawn", "transparent_background": true}"#
            ),
            "a red fox at dawn"
        );
    }

    #[test]
    fn the_resource_tools_headers_say_whose_and_which() {
        use crate::llm::mcp::{LIST_RESOURCES_TOOL, READ_RESOURCE_TOOL};
        assert_eq!(display_name(LIST_RESOURCES_TOOL), "ListMcpResources");
        assert_eq!(display_name(READ_RESOURCE_TOOL), "ReadMcpResource");
        for name in [LIST_RESOURCES_TOOL, READ_RESOURCE_TOOL] {
            // What a call is replayed under (`context::wire_tool_name`).
            assert_eq!(display_name(name).to_ascii_lowercase(), name);
        }
        for (arguments, shown) in [
            ("{}", ""),
            ("", ""),
            (r#"{"server": "docs"}"#, "docs"),
            (r#"{"query": "the\nbill"}"#, "\"the bill\""),
            (r#"{"query": "bill", "server": "docs"}"#, "docs, \"bill\""),
        ] {
            assert_eq!(summarize_call(LIST_RESOURCES_TOOL, arguments), shown);
        }
        assert_eq!(
            summarize_call(
                READ_RESOURCE_TOOL,
                r#"{"uri": "file:///a b.md", "server": "docs"}"#
            ),
            "docs: file:///a b.md"
        );
    }

    #[test]
    fn a_task_tools_header_names_the_call_that_began_the_task() {
        use crate::llm::mcp::{TASK_KILL_TOOL, TASK_OUTPUT_TOOL};
        assert_eq!(display_name(TASK_OUTPUT_TOOL), "McpTaskOutput");
        assert_eq!(display_name(TASK_KILL_TOOL), "McpTaskKill");
        let lookup = |id: &str| (id == "m1a2b3c4d").then(|| "docs - render".to_string());
        for name in [TASK_OUTPUT_TOOL, TASK_KILL_TOOL] {
            // What a call is replayed under (`context::wire_tool_name`).
            assert_eq!(display_name(name).to_ascii_lowercase(), name);
            for (arguments, bare, named) in [
                (r#"{"task_id":"m1a2b3c4d"}"#, "m1a2b3c4d", "docs - render"),
                (r#"{"taskId":" m1a2b3c4d "}"#, "m1a2b3c4d", "docs - render"),
                (r#"{"task_id":"mnobody00"}"#, "mnobody00", "mnobody00"),
            ] {
                assert_eq!(summarize_call(name, arguments), bare);
                assert_eq!(summarize_call_naming(name, arguments, &lookup), named);
            }
        }
    }

    #[test]
    fn summarize_call_shows_the_command_or_path() {
        assert_eq!(
            summarize_call("bash", r#"{"command":"cargo test"}"#),
            "cargo test"
        );
        assert_eq!(
            summarize_call("read", r#"{"file_path":"src/app.rs","offset":10}"#),
            "src/app.rs"
        );
        assert_eq!(
            summarize_call("edit", r#"{"file_path":"a/b.rs","old_string":"x"}"#),
            "a/b.rs"
        );
        assert_eq!(
            summarize_call("write", r#"{"file_path":"c.py","content":"x"}"#),
            "c.py"
        );
        // The parameter's old name still names the file: a resumed
        // conversation's calls were made with it (docs/tools/tools.md).
        assert_eq!(
            summarize_call("edit", r#"{"path":"a/b.rs","old_string":"x"}"#),
            "a/b.rs"
        );
    }

    #[test]
    fn a_file_call_cut_off_mid_arguments_still_names_its_file() {
        // The output cap can stop a `write` part-way through its content:
        // the arguments never close, but a path that came first did — and the
        // cell answering the call should say which file was not written
        // (docs/llm/unfinished-replies.md), not show half a JSON object.
        assert_eq!(
            summarize_call("write", r#"{"file_path":"/tmp/a.py","content":"print("#),
            "/tmp/a.py"
        );
        assert_eq!(
            summarize_call("edit", r#"{"path":"b.rs","old_string":"fn ma"#),
            "b.rs",
            "the old name too"
        );
        // A path still arriving names nothing — and neither do the raw
        // arguments, which only spelled half an object.
        assert_eq!(summarize_call("write", r#"{"content":"x = 1"#), "");
        assert_eq!(summarize_call("write", r#"{"file_path":"/tmp/a"#), "");
    }

    #[test]
    fn summarize_call_keeps_a_bash_command_verbatim() {
        // A command's whitespace is meaning — a newline separates statements,
        // a run of spaces inside quotes is data — so the summary keeps the
        // command as written (trimmed), and the header renders it line by
        // line (`ui::tool_header_lines`). The one-line surfaces flatten it
        // themselves ([`flatten_one_line`]).
        assert_eq!(
            summarize_call(
                "bash",
                "{\"command\":\"echo one\\n  echo \\\"a   b\\\"\\n\"}"
            ),
            "echo one\n  echo \"a   b\""
        );
    }

    #[test]
    fn summarize_call_still_flattens_prose_summaries() {
        // A description or a question is prose for a one-line header.
        assert_eq!(
            summarize_call(
                AGENT_TOOL_NAME,
                "{\"description\":\"Explore\\nthe   repo\"}"
            ),
            "Explore the repo"
        );
        assert_eq!(flatten_one_line("cd foo\n  ls   -la\n"), "cd foo ls -la");
    }

    #[test]
    fn summarize_call_falls_back_to_raw_args_when_unparseable() {
        assert_eq!(summarize_call("bash", "not json"), "not json");
    }

    #[test]
    fn apply_edit_replaces_a_unique_occurrence() {
        let out = apply_edit(
            "let x = 1;\nlet y = 2;\n",
            "let x = 1;",
            "let x = 3;",
            false,
        )
        .unwrap();
        assert_eq!(out.new_content, "let x = 3;\nlet y = 2;\n");
        assert_eq!(out.replacements, 1);
    }

    #[test]
    fn apply_edit_rejects_an_absent_old_string() {
        assert_eq!(
            apply_edit("abc", "zzz", "y", false),
            Err(EditError::NotFound)
        );
    }

    #[test]
    fn apply_edit_rejects_a_non_unique_match_without_replace_all() {
        assert_eq!(
            apply_edit("a\na\na", "a", "b", false),
            Err(EditError::NotUnique(3))
        );
    }

    #[test]
    fn apply_edit_replace_all_changes_every_occurrence() {
        let out = apply_edit("a\na\na", "a", "b", true).unwrap();
        assert_eq!(out.new_content, "b\nb\nb");
        assert_eq!(out.replacements, 3);
    }

    #[test]
    fn edit_matches_lf_old_string_against_a_crlf_file() {
        // `read` shows CRLF files with the \r stripped (str::lines), so a
        // faithfully-copied old_string arrives \n-joined; the edit must still
        // land, and the file must stay CRLF.
        let out = apply_edit(
            "alpha\r\nbeta\r\ngamma\r\n",
            "alpha\nbeta",
            "alpha\nBETA",
            false,
        )
        .unwrap();
        assert_eq!(out.new_content, "alpha\r\nBETA\r\ngamma\r\n");
        assert_eq!(out.replacements, 1);
    }

    #[test]
    fn crlf_fallback_counts_uniqueness_over_the_normalized_form() {
        assert_eq!(
            apply_edit("x\r\ny\r\nx\r\ny\r\n", "x\ny", "x\nY", false),
            Err(EditError::NotUnique(2))
        );
    }

    #[test]
    fn crlf_fallback_replace_all_changes_every_occurrence() {
        let out = apply_edit("x\r\ny\r\nx\r\ny\r\n", "x\ny", "x\nY", true).unwrap();
        assert_eq!(out.new_content, "x\r\nY\r\nx\r\nY\r\n");
        assert_eq!(out.replacements, 2);
    }

    #[test]
    fn an_exact_match_wins_over_the_crlf_fallback() {
        // Mixed-endings file: the literal \n match exists, so it is taken
        // as-is and no normalization happens.
        let out = apply_edit("a\nb--a\r\nb", "a\nb", "a\nB", false).unwrap();
        assert_eq!(out.new_content, "a\nB--a\r\nb");
    }

    #[test]
    fn apply_edit_rejects_empty_and_noop() {
        assert_eq!(
            apply_edit("abc", "", "x", false),
            Err(EditError::EmptyOldString)
        );
        assert_eq!(apply_edit("abc", "a", "a", false), Err(EditError::NoChange));
    }

    #[test]
    fn edit_error_messages_are_actionable() {
        assert!(EditError::NotFound.to_string().contains("read the file"));
        assert!(EditError::NotUnique(2).to_string().contains("2 times"));
    }

    #[test]
    fn format_read_numbers_lines_from_one() {
        // The same gutter format as the write/edit body: `{n:>W} {text}`, the
        // number right-aligned to the widest shown, a single space, no tab —
        // so the TUI renders read and write as one numbered, highlighted cell.
        let out = format_read("alpha\nbeta\ngamma", None, None);
        assert_eq!(out, "1 alpha\n2 beta\n3 gamma");
    }

    #[test]
    fn format_read_right_aligns_numbers_to_the_widest() {
        let content: String = (1..=12).map(|i| format!("line {i}\n")).collect();
        let out = format_read(&content, None, None);
        assert!(out.starts_with(" 1 line 1\n"), "single digits pad: {out}");
        assert!(out.contains("\n10 line 10\n"), "two digits flush: {out}");
        assert!(out.ends_with("\n12 line 12"), "got {out}");
    }

    #[test]
    fn format_read_honours_offset_and_limit() {
        let out = format_read("a\nb\nc\nd\ne", Some(2), Some(2));
        assert_eq!(out, "2 b\n3 c");
    }

    #[test]
    fn format_read_width_follows_the_last_line_number_shown() {
        // A window ending at a 3-digit line pads every shown number to 3.
        let content: String = (1..=120).map(|i| format!("l{i}\n")).collect();
        let out = format_read(&content, Some(99), Some(2));
        assert_eq!(out, " 99 l99\n100 l100");
    }

    #[test]
    fn format_read_notes_an_offset_past_the_end() {
        let out = format_read("only one line", Some(5), None);
        assert!(out.contains("past the end"), "got {out}");
    }

    // --- the streamed read against the whole-file read (docs/tools/tools.md) ---

    /// [`read_window`] in the shape the oracle tests below ask it in: any
    /// reader, through a buffer; `None` for an empty file.
    fn read_numbered(
        reader: impl std::io::Read,
        offset: Option<usize>,
        limit: Option<usize>,
        max_bytes: usize,
    ) -> std::io::Result<Option<(String, bool)>> {
        let window = read_window(std::io::BufReader::new(reader), offset, limit, max_bytes)?;
        Ok(match window {
            ReadWindow::Empty => None,
            ReadWindow::Text(text, truncated) => Some((text, truncated)),
        })
    }

    /// The `read` tool's text path as it was, with the whole file in memory:
    /// decoded lossily, numbered by [`format_read`], cut by
    /// [`truncate_output`] — the oracle [`read_numbered`] is held to, byte for
    /// byte. `None` for an empty file.
    fn read_whole(
        bytes: &[u8],
        offset: Option<usize>,
        limit: Option<usize>,
        max_bytes: usize,
    ) -> Option<(String, bool)> {
        let content = String::from_utf8_lossy(bytes);
        if content.is_empty() {
            return None;
        }
        Some(truncate_output(
            format_read(&content, offset, limit),
            max_bytes,
        ))
    }

    /// The next of a sequence of pseudo-random numbers (SplitMix64).
    fn next_random(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A file read a few bytes at a time — every split a read can make:
    /// inside a character, between a `\r` and its `\n`, at a line's end —
    /// with a read interrupted by a signal now and then, which is retried.
    struct Trickle<'a> {
        bytes: &'a [u8],
        state: u64,
    }

    impl std::io::Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let roll = next_random(&mut self.state);
            if roll.is_multiple_of(11) {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let n = (roll % 7 + 1) as usize;
            let n = n.min(self.bytes.len()).min(buf.len());
            buf[..n].copy_from_slice(&self.bytes[..n]);
            self.bytes = &self.bytes[n..];
            Ok(n)
        }
    }

    /// `read_numbered` over `bytes` — read whole and read a few bytes at a
    /// time — answers what the whole-file composition answered.
    fn assert_streams_like_the_whole_file(
        bytes: &[u8],
        offset: Option<usize>,
        limit: Option<usize>,
        max_bytes: usize,
        seed: u64,
    ) {
        let want = read_whole(bytes, offset, limit, max_bytes);
        let whole = read_numbered(std::io::Cursor::new(bytes), offset, limit, max_bytes)
            .expect("an in-memory read cannot fail");
        assert_eq!(
            whole, want,
            "{bytes:?} offset {offset:?} limit {limit:?} cap {max_bytes}"
        );
        let trickle = Trickle { bytes, state: seed };
        let trickled =
            read_numbered(trickle, offset, limit, max_bytes).expect("interruptions are retried");
        assert_eq!(
            trickled, want,
            "read a few bytes at a time: {bytes:?} offset {offset:?} limit {limit:?} cap \
             {max_bytes}"
        );
    }

    /// The pieces a generated file is made of: text in every width UTF-8
    /// has, both line endings and a bare `\r`, and bytes that are not UTF-8
    /// — lone, truncated, and next to the line breaks.
    const READ_PIECES: &[&[u8]] = &[
        b"a",
        b"bcd",
        b" ",
        b"\t",
        b"\n",
        b"\n",
        b"\n",
        b"\r",
        b"\r\n",
        b"\r\n",
        "\u{e9}".as_bytes(),
        "\u{65e5}".as_bytes(),
        "\u{1F600}".as_bytes(),
        b"\xff",
        b"\x80",
        b"\xe2\x82",
        b"\xf0\x9f\x98",
        b"\xc3",
        b"\0",
    ];

    /// A generated file of about `pieces` pieces, some of them repeated into
    /// long lines.
    fn generated_file(state: &mut u64, pieces: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        for _ in 0..pieces {
            let piece = READ_PIECES[(next_random(state) % READ_PIECES.len() as u64) as usize];
            let repeat = if next_random(state).is_multiple_of(40) {
                (next_random(state) % 300) as usize
            } else {
                1
            };
            for _ in 0..repeat {
                bytes.extend_from_slice(piece);
            }
        }
        bytes
    }

    /// An offset or a limit worth trying on a file of `lines` lines: none,
    /// the edges, around the end, past it, and the largest there is.
    fn generated_count(state: &mut u64, lines: usize) -> Option<usize> {
        match next_random(state) % 8 {
            0 => None,
            1 => Some(0),
            2 => Some(1),
            3 => Some(usize::MAX),
            _ => Some((next_random(state) % (lines as u64 + 3)) as usize),
        }
    }

    #[test]
    fn a_streamed_read_answers_what_the_whole_file_read_did() {
        let mut state = 0x5EED;
        for case in 0..20_000 {
            let pieces = (next_random(&mut state) % 60) as usize;
            let bytes = generated_file(&mut state, pieces);
            let lines = bytes.iter().filter(|&&b| b == b'\n').count() + 1;
            let offset = generated_count(&mut state, lines);
            let limit = generated_count(&mut state, lines);
            let max_bytes = match next_random(&mut state) % 4 {
                0 => TOOL_OUTPUT_MAX_BYTES,
                _ => (next_random(&mut state) % 120) as usize,
            };
            assert_streams_like_the_whole_file(&bytes, offset, limit, max_bytes, case);
        }
    }

    #[test]
    fn a_streamed_read_of_a_file_past_the_cap_answers_what_the_whole_file_read_did() {
        // Files far past the output cap — long lines, many lines — read at the
        // cap the tool uses.
        let mut state = 0xB16;
        for case in 0..60 {
            let pieces = 2_000 + (next_random(&mut state) % 30_000) as usize;
            let bytes = generated_file(&mut state, pieces);
            let lines = bytes.iter().filter(|&&b| b == b'\n').count() + 1;
            let offset = generated_count(&mut state, lines);
            let limit = generated_count(&mut state, lines);
            assert_streams_like_the_whole_file(&bytes, offset, limit, TOOL_OUTPUT_MAX_BYTES, case);
        }
    }

    #[test]
    fn a_streamed_read_cuts_at_the_cap_where_the_whole_file_read_did() {
        // Every cap around the length of the answer — the answer one byte
        // short of it, at it and past it, a character straddling it.
        let files: [&[u8]; 6] = [
            b"one\ntwo\nthree\n",
            b"one\r\ntwo\r\nthree",
            "\u{65e5}\u{672c}\n\u{1F600}x\n\u{e9}".as_bytes(),
            b"a\xff\r\nb\xe2\x82\r\n\xf0\x9f\r",
            b"\n\n\n\n\n\n\n\n\n\n\n",
            b"x\r",
        ];
        for (n, bytes) in files.into_iter().enumerate() {
            for max_bytes in 0..48 {
                for offset in [None, Some(2), Some(9)] {
                    for limit in [None, Some(0), Some(1), Some(2), Some(10)] {
                        assert_streams_like_the_whole_file(
                            bytes, offset, limit, max_bytes, n as u64,
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_streamed_read_strips_a_carriage_return_only_before_a_line_feed() {
        // `str::lines`' rule: `\r\n` ends a line, a bare `\r` is text — even
        // the one at the very end of the file.
        let read = |bytes: &[u8]| {
            read_numbered(
                std::io::Cursor::new(bytes),
                None,
                None,
                TOOL_OUTPUT_MAX_BYTES,
            )
            .expect("reads")
            .expect("not empty")
            .0
        };
        assert_eq!(read(b"a\r\nb\rc\r\n"), "1 a\n2 b\rc");
        assert_eq!(read(b"a\r\nb\r"), "1 a\n2 b\r");
        assert_eq!(read(b"\xe2\x82\r\n"), "1 \u{FFFD}");
    }

    #[test]
    fn a_streamed_read_of_an_empty_file_says_it_is_empty() {
        let read = |bytes: &[u8]| {
            read_numbered(
                std::io::Cursor::new(bytes),
                None,
                None,
                TOOL_OUTPUT_MAX_BYTES,
            )
            .expect("reads")
        };
        assert_eq!(read(b""), None, "the executor says the file is empty");
        assert_eq!(
            read(b"\n"),
            Some(("1 ".to_string(), false)),
            "one empty line is not an empty file"
        );
    }

    /// A file that never ends — a log still being written, a device — of
    /// four-character lines, counting what was read of it.
    struct Endless {
        read: usize,
    }

    impl std::io::Read for Endless {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            for (i, byte) in buf.iter_mut().enumerate() {
                *byte = if (self.read + i) % 5 == 4 {
                    b'\n'
                } else {
                    b'x'
                };
            }
            self.read += buf.len();
            Ok(buf.len())
        }
    }

    #[test]
    fn a_streamed_read_stops_once_its_window_is_read() {
        let mut file = Endless { read: 0 };
        let out = read_numbered(&mut file, Some(3), Some(2), TOOL_OUTPUT_MAX_BYTES)
            .expect("reads")
            .expect("not empty");
        assert_eq!(out, ("3 xxxx\n4 xxxx".to_string(), false));
        assert!(
            file.read <= 1 << 20,
            "read {} bytes of the file for a two-line window",
            file.read
        );
        let (out, truncated) =
            read_numbered(Endless { read: 0 }, None, None, TOOL_OUTPUT_MAX_BYTES)
                .expect("reads")
                .expect("not empty");
        assert!(out.starts_with("   1 xxxx\n   2 xxxx\n"), "{out}");
        assert!(!truncated, "2,000 short lines fit the cap");
        assert_eq!(out.lines().count(), READ_DEFAULT_LIMIT);
    }

    #[test]
    fn a_streamed_read_fails_with_the_files_error() {
        struct Broken(bool);
        impl std::io::Read for Broken {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if std::mem::replace(&mut self.0, true) {
                    return Err(std::io::Error::other("a bad sector"));
                }
                buf[..4].copy_from_slice(b"a\nb\n");
                Ok(4)
            }
        }
        let err = read_numbered(Broken(false), None, None, TOOL_OUTPUT_MAX_BYTES)
            .expect_err("the read fails");
        assert_eq!(err.to_string(), "a bad sector");
    }

    #[test]
    fn diff_lines_counts_adds_and_removes() {
        let d = diff_lines("a\nb\nc\n", "a\nB\nc\nd\n");
        assert_eq!(d.added, 2, "B and d are added");
        assert_eq!(d.removed, 1, "b is removed");
        assert_eq!(diff_summary(d.added, d.removed), "(+2 -1)");
    }

    #[test]
    fn diff_lines_of_a_new_file_is_all_adds() {
        let d = diff_lines("", "one\ntwo\n");
        assert_eq!((d.added, d.removed), (2, 0));
        assert!(d.lines.iter().all(|l| matches!(l, DiffLine::Add(_))));
    }

    #[test]
    fn diff_lines_of_identical_text_has_no_changes() {
        let d = diff_lines("same\ntext", "same\ntext");
        assert_eq!((d.added, d.removed), (0, 0));
        assert!(d.lines.iter().all(|l| matches!(l, DiffLine::Context(_))));
    }

    /// The original usize-per-cell algorithm, retained here as an oracle for
    /// the exact line choices, including repeated lines and remove-on-tie.
    fn reference_diff(old: &str, new: &str) -> Diff {
        let a: Vec<&str> = old.lines().collect();
        let b: Vec<&str> = new.lines().collect();
        let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let suffix = a[prefix..]
            .iter()
            .rev()
            .zip(b[prefix..].iter().rev())
            .take_while(|(x, y)| x == y)
            .count();
        let am = &a[prefix..a.len() - suffix];
        let bm = &b[prefix..b.len() - suffix];
        let (n, m) = (am.len(), bm.len());
        let mut lcs = vec![vec![0usize; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[i][j] = if am[i] == bm[j] {
                    lcs[i + 1][j + 1] + 1
                } else {
                    lcs[i + 1][j].max(lcs[i][j + 1])
                };
            }
        }
        let mut lines: Vec<DiffLine> = a[..prefix]
            .iter()
            .map(|line| DiffLine::Context(line.to_string()))
            .collect();
        let (mut i, mut j, mut added, mut removed) = (0, 0, 0, 0);
        while i < n && j < m {
            if am[i] == bm[j] {
                lines.push(DiffLine::Context(am[i].to_string()));
                i += 1;
                j += 1;
            } else if lcs[i + 1][j] >= lcs[i][j + 1] {
                lines.push(DiffLine::Remove(am[i].to_string()));
                removed += 1;
                i += 1;
            } else {
                lines.push(DiffLine::Add(bm[j].to_string()));
                added += 1;
                j += 1;
            }
        }
        for line in &am[i..] {
            lines.push(DiffLine::Remove(line.to_string()));
            removed += 1;
        }
        for line in &bm[j..] {
            lines.push(DiffLine::Add(line.to_string()));
            added += 1;
        }
        lines.extend(
            a[a.len() - suffix..]
                .iter()
                .map(|line| DiffLine::Context(line.to_string())),
        );
        Diff {
            lines,
            added,
            removed,
        }
    }

    #[test]
    fn compact_line_diff_matches_the_original_choices_exhaustively() {
        let mut corpus: Vec<String> = vec![String::new()];
        for len in 1..=4 {
            for mut pattern in 0..3usize.pow(len) {
                let mut lines = Vec::new();
                for _ in 0..len {
                    lines.push(["a", "b", ""][pattern % 3]);
                    pattern /= 3;
                }
                corpus.push(lines.join("\n"));
            }
        }
        corpus.extend([
            "same\na\nb\na\nend\n".to_string(),
            "same\nb\na\nb\nend\n".to_string(),
            "你好\r\n👩‍💻\r\n".to_string(),
            "👩‍💻\n你好\n".to_string(),
        ]);
        for old in &corpus {
            for new in &corpus {
                assert_eq!(
                    diff_lines(old, new),
                    reference_diff(old, new),
                    "{old:?} → {new:?}"
                );
            }
        }
    }

    #[test]
    fn a_full_budget_diff_keeps_long_matches_and_boundary_choices() {
        let middle = "common\n".repeat(998);
        let old = format!("old first\n{middle}old last\n");
        let new = format!("new first\n{middle}new last\n");
        let diff = diff_lines(&old, &new);
        assert_eq!(diff, reference_diff(&old, &new));
        assert_eq!((diff.added, diff.removed), (2, 2));
        assert_eq!(
            diff.lines
                .iter()
                .filter(|line| matches!(line, DiffLine::Context(_)))
                .count(),
            998
        );
    }

    #[test]
    fn a_budget_sized_line_diff_uses_less_than_four_megabytes() {
        // RSS/HWM are process-wide: re-run only this test in its own process,
        // without the library suite's other tests allocating beside it.
        const PROBE: &str = "ALTER_ZERO_DIFF_MEMORY_PROBE";
        if std::env::var_os(PROBE).is_none() {
            let result = std::process::Command::new(std::env::current_exe().expect("test binary"))
                .args([
                    "--exact",
                    "llm::tools::tests::a_budget_sized_line_diff_uses_less_than_four_megabytes",
                    "--nocapture",
                ])
                .env(PROBE, "1")
                .output()
                .expect("run isolated memory test");
            assert!(
                result.status.success(),
                "isolated diff probe failed:\n{}\n{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            return;
        }
        let peak = || -> Option<usize> {
            let status = std::fs::read_to_string("/proc/self/status").ok()?;
            let kb = status
                .lines()
                .find_map(|line| line.strip_prefix("VmHWM:"))?;
            Some(kb.split_whitespace().next()?.parse::<usize>().ok()? * 1024)
        };
        let Some(before) = peak() else {
            eprintln!("no /proc — skipping the diff memory probe");
            return;
        };
        let old: String = (0..1000).map(|i| format!("old {i}\n")).collect();
        let new: String = (0..1000).map(|i| format!("new {i}\n")).collect();
        let diff = diff_lines(&old, &new);
        let growth = peak().expect("peak resident set").saturating_sub(before);
        assert_eq!((diff.added, diff.removed), (1000, 1000));
        eprintln!("diff peak growth: {growth} bytes");
        assert!(
            growth < 4 * 1024 * 1024,
            "a budget-sized diff grew peak RSS by {growth} bytes — its LCS table should use two-byte cells"
        );
    }

    #[test]
    fn a_diff_past_the_lcs_budget_falls_back_to_plain_replacement() {
        // Two unrelated ~1100-line middles exceed DIFF_LCS_MAX_CELLS. The
        // budget is what keeps an edit to a 30k-line file from allocating a
        // multi-gigabyte O(n×m) table — past it, the changed middle renders
        // as a plain remove/add block (the shared "COMMON" line is the
        // context a full LCS would have found; the fallback trades it for
        // bounded memory).
        let old: String = (0..1100)
            .map(|i| {
                if i == 550 {
                    "COMMON\n".to_string()
                } else {
                    format!("old {i}\n")
                }
            })
            .collect();
        let new: String = (0..1100)
            .map(|i| {
                if i == 550 {
                    "COMMON\n".to_string()
                } else {
                    format!("new {i}\n")
                }
            })
            .collect();
        let d = diff_lines(&old, &new);
        assert_eq!((d.added, d.removed), (1100, 1100));
        assert!(
            d.lines.iter().all(|l| !matches!(l, DiffLine::Context(_))),
            "past the budget the middle is a plain remove/add block"
        );
    }

    #[test]
    fn a_one_line_edit_in_a_huge_file_diffs_exactly() {
        // The OOM trigger: one changed line in a 50k-line file. The trimmed
        // prefix/suffix keep the LCS to the single changed line, so the diff
        // stays exact — with the old unbounded table this test allocated
        // ~20 GB and aborted the process.
        let old: String = (0..50_000).map(|i| format!("line {i}\n")).collect();
        let new = old.replace("line 25000\n", "line 25000 CHANGED\n");
        let d = diff_lines(&old, &new);
        assert_eq!((d.added, d.removed), (1, 1));
        assert_eq!(d.lines.len(), 50_001, "one remove + one add + all context");
        assert!(
            d.lines
                .iter()
                .any(|l| matches!(l, DiffLine::Add(t) if t.contains("CHANGED")))
        );
    }

    #[test]
    fn numbered_content_numbers_every_line() {
        let out = render_numbered_content("alpha\nbeta\ngamma");
        assert_eq!(out, "1 alpha\n2 beta\n3 gamma");
    }

    #[test]
    fn numbered_content_right_aligns_the_numbers() {
        let content: String = (1..=12).map(|i| format!("line {i}\n")).collect();
        let out = render_numbered_content(&content);
        assert!(out.starts_with(" 1 line 1\n"), "got {out}");
        assert!(out.contains("\n10 line 10\n"), "got {out}");
    }

    #[test]
    fn numbered_content_caps_a_huge_file() {
        let big: String = (0..DIFF_MAX_LINES + 50)
            .map(|i| format!("l{i}\n"))
            .collect();
        let out = render_numbered_content(&big);
        assert_eq!(out.lines().count(), DIFF_MAX_LINES + 1);
        assert!(
            out.ends_with("… 50 more lines"),
            "tail = {}",
            &out[out.len().saturating_sub(40)..]
        );
    }

    #[test]
    fn numbered_diff_shows_only_the_changed_hunk_with_context() {
        let old: String = (1..=20).map(|i| format!("line {i}\n")).collect();
        let new = old.replace("line 10\n", "line ten\n");
        let d = diff_lines(&old, &new);
        let out = render_numbered_diff(&d);
        let rows: Vec<&str> = out.lines().collect();
        assert_eq!(rows.len(), 8, "3 ctx + del + add + 3 ctx: {out}");
        assert_eq!(rows[0], " 7  line 7");
        assert_eq!(rows[3], "10 -line 10");
        assert_eq!(rows[4], "10 +line ten");
        assert_eq!(rows[7], "13  line 13");
        assert!(!out.contains("line 1\n"), "far context is elided");
    }

    #[test]
    fn numbered_diff_separates_distant_hunks_with_a_gap_row() {
        let old: String = (1..=30).map(|i| format!("line {i}\n")).collect();
        let new = old
            .replace("line 5\n", "line five\n")
            .replace("line 25\n", "line twentyfive\n");
        let d = diff_lines(&old, &new);
        let out = render_numbered_diff(&d);
        assert!(out.contains(" ⋮\n"), "hunks separated by a gap row: {out}");
        assert!(!out.contains("line 15"), "the unchanged middle is elided");
        assert!(out.contains("25 -line 25"), "second hunk numbered: {out}");
        assert!(out.contains("25 +line twentyfive"));
    }

    #[test]
    fn numbered_diff_merges_touching_hunks() {
        let old: String = (1..=20).map(|i| format!("line {i}\n")).collect();
        let new = old
            .replace("line 8\n", "line eight\n")
            .replace("line 11\n", "line eleven\n");
        let d = diff_lines(&old, &new);
        let out = render_numbered_diff(&d);
        assert!(
            !out.contains('⋮'),
            "changes two context-widths apart share a hunk: {out}"
        );
    }

    #[test]
    fn numbered_diff_clamps_context_at_the_file_edges() {
        let d = diff_lines("first\nb\nc\n", "FIRST\nb\nc\n");
        let out = render_numbered_diff(&d);
        let rows: Vec<&str> = out.lines().collect();
        assert_eq!(rows[0], "1 -first");
        assert_eq!(rows[1], "1 +FIRST");
        assert_eq!(rows.last().unwrap(), &"3  c");
    }

    #[test]
    fn numbered_diff_numbers_context_and_adds_by_the_new_file() {
        let d = diff_lines("a\nb\n", "a\nNEW\nb\n");
        let out = render_numbered_diff(&d);
        let rows: Vec<&str> = out.lines().collect();
        assert_eq!(rows, vec!["1  a", "2 +NEW", "3  b"]);
    }

    #[test]
    fn numbered_diff_numbers_removes_by_the_old_file() {
        let d = diff_lines("a\nGONE\nb\n", "a\nb\n");
        let out = render_numbered_diff(&d);
        let rows: Vec<&str> = out.lines().collect();
        // The context after the removal continues the NEW file's numbering.
        assert_eq!(rows, vec!["1  a", "2 -GONE", "2  b"]);
    }

    #[test]
    fn numbered_diff_caps_a_huge_change() {
        let big: String = (0..DIFF_MAX_LINES + 50)
            .map(|i| format!("l{i}\n"))
            .collect();
        let d = diff_lines("", &big);
        let out = render_numbered_diff(&d);
        assert_eq!(out.lines().count(), DIFF_MAX_LINES + 1);
        let tail = out.lines().last().unwrap();
        assert!(
            tail.starts_with('…') && tail.contains("more lines"),
            "tail = {tail}"
        );
    }

    // ===== image reads (docs/tools/tools.md) =====

    #[test]
    fn is_image_path_detects_the_vision_formats_by_extension() {
        assert!(is_image_path("shot.png"));
        assert!(is_image_path("photo.JPG"), "case-insensitive");
        assert!(is_image_path("a/b/pic.jpeg"));
        assert!(is_image_path("anim.gif"));
        assert!(is_image_path("modern.webp"));
        assert!(!is_image_path("main.rs"));
        assert!(!is_image_path("notes.txt"));
        assert!(!is_image_path("png"), "no extension");
        assert!(
            !is_image_path("archive.png.zip"),
            "only the final extension"
        );
        assert!(!is_image_path("diagram.svg"), "svg is text — read as text");
    }

    #[test]
    fn format_read_image_is_one_concise_fact_line() {
        // The Claude-Code look: `⎿ Read image (PNG, 512x512, 17 KB)` — the
        // path stays out (the header shows the argument; the follow-up
        // `[image]` note names it for the model), and there is no second
        // line for the head peek to hide.
        let out = format_read_image("PNG", 512, 512, 17 * 1024);
        assert_eq!(out, "Read image (PNG, 512x512, 17 KB)");
    }

    #[test]
    fn format_read_image_humanizes_the_size() {
        let bytes = format_read_image("PNG", 1, 1, 512);
        assert!(bytes.contains("512 B"), "got {bytes}");
        let kb = format_read_image("PNG", 1, 1, 245_760);
        assert!(kb.contains("240 KB"), "got {kb}");
        let mb = format_read_image("PNG", 1, 1, 2_621_440);
        assert!(mb.contains("2.5 MB"), "got {mb}");
    }

    #[test]
    fn is_image_read_output_matches_only_the_image_head() {
        assert!(is_image_read_output(&format_read_image("PNG", 1, 1, 10)));
        // Old rollouts carry the pre-rename spelling with the path between
        // the marker and the facts — the marker still matches.
        assert!(is_image_read_output(
            "Read image a.png (PNG, 1x1, 10 B)\nThe image is attached as the next user message."
        ));
        // A text read starts with a numbered gutter row — never the marker.
        assert!(!is_image_read_output("1 alpha\n2 beta"));
        assert!(!is_image_read_output("(file a.txt is empty)"));
        assert!(!is_image_read_output("could not read a.png: missing"));
    }

    // ===== path display (docs/tools/tools.md) =====

    // Use an actual absolute path on both hosts: a bare `/path` on Windows
    // is rooted on the current drive, not absolute.
    fn absolute_fixture(path: &str) -> String {
        let drive = if cfg!(windows) { "C:" } else { "" };
        format!("{drive}{path}")
    }

    #[test]
    fn display_path_shows_a_file_under_the_cwd_by_its_relative_path() {
        let cwd = absolute_fixture("/home/linuztx/Codes/tests");
        let cwd = std::path::Path::new(&cwd);
        assert_eq!(
            display_path(
                &absolute_fixture("/home/linuztx/Codes/tests/readme.md"),
                cwd
            ),
            "readme.md"
        );
        assert_eq!(
            display_path(
                &absolute_fixture("/home/linuztx/Codes/tests/src/app.rs"),
                cwd
            ),
            "src/app.rs"
        );
    }

    #[test]
    fn display_path_climbs_out_of_the_cwd_with_parent_segments() {
        // The user-visible contract: a target outside the cwd reads as a
        // `../` climb, never the whole absolute path.
        let cwd = absolute_fixture("/home/linuztx/Codes/tests/a/b");
        let cwd = std::path::Path::new(&cwd);
        assert_eq!(
            display_path(
                &absolute_fixture("/home/linuztx/Codes/tests/readme.md"),
                cwd
            ),
            "../../readme.md"
        );
        assert_eq!(
            display_path(
                &absolute_fixture("/etc/hosts"),
                std::path::Path::new(&absolute_fixture("/home/user"))
            ),
            "../../etc/hosts"
        );
    }

    #[test]
    fn display_path_keeps_a_relative_input_and_normalizes_lexically() {
        let cwd = absolute_fixture("/repo");
        let cwd = std::path::Path::new(&cwd);
        assert_eq!(display_path("README.md", cwd), "README.md");
        assert_eq!(display_path("./src/../README.md", cwd), "README.md");
        assert_eq!(display_path("../other/file.txt", cwd), "../other/file.txt");
    }

    #[test]
    fn display_path_resolves_dot_segments_in_an_absolute_path() {
        let cwd = absolute_fixture("/repo/sub");
        let cwd = std::path::Path::new(&cwd);
        assert_eq!(
            display_path(&absolute_fixture("/repo/./sub/../README.md"), cwd),
            "../README.md"
        );
        assert_eq!(
            display_path(&absolute_fixture("/repo/sub/dir/"), cwd),
            "dir"
        );
    }

    #[test]
    fn header_path_reads_relative_under_the_cwd_tilde_under_home_else_absolute() {
        // The header's rule (docs/tools/tools.md "Path display") beside the corner
        // row's `display_path`: the two answer different questions — the
        // header says which file, the corner row where it is from here.
        let cwd = absolute_fixture("/home/linuztx/Codes/tests");
        let cwd = std::path::Path::new(&cwd);
        let home = absolute_fixture("/home/linuztx");
        let home = Some(std::path::Path::new(&home));
        assert_eq!(
            header_path(
                &absolute_fixture("/home/linuztx/Codes/tests/hello.py"),
                cwd,
                home
            ),
            "hello.py"
        );
        assert_eq!(
            header_path(
                &absolute_fixture("/home/linuztx/Codes/tests/hello/hello.py"),
                cwd,
                home
            ),
            "hello/hello.py"
        );
        assert_eq!(
            header_path(&absolute_fixture("/home/linuztx/hello.py"), cwd, home),
            "~/hello.py"
        );
        assert_eq!(
            display_path(&absolute_fixture("/home/linuztx/hello.py"), cwd),
            "../../hello.py",
            "the corner row's form is unchanged"
        );
        assert_eq!(
            header_path(
                &absolute_fixture("/home/linuztx/Codes/other/x.py"),
                cwd,
                home
            ),
            "~/Codes/other/x.py"
        );
        assert_eq!(
            header_path(&absolute_fixture("/tmp/hello.py"), cwd, home),
            absolute_fixture("/tmp/hello.py")
        );
        assert_eq!(
            header_path(&absolute_fixture("/tmp/./a/../x.py"), cwd, home),
            absolute_fixture("/tmp/x.py")
        );
        assert_eq!(
            header_path(&absolute_fixture("/home/linuztx/Codes/tests"), cwd, home),
            "."
        );
        assert_eq!(
            header_path(&absolute_fixture("/home/linuztx/Codes/tests/"), cwd, home),
            "."
        );
        assert_eq!(
            header_path(&absolute_fixture("/home/linuztx"), cwd, home),
            "~"
        );
        // Component-wise: a neighbour whose name merely starts the same is
        // not inside.
        assert_eq!(
            header_path(&absolute_fixture("/home/linuztx-old/x.py"), cwd, home),
            absolute_fixture("/home/linuztx-old/x.py")
        );
        assert_eq!(
            header_path(
                &absolute_fixture("/home/linuztx/Codes/tests-old/x.py"),
                cwd,
                home
            ),
            "~/Codes/tests-old/x.py"
        );
        // No known home: absolute outside the cwd.
        assert_eq!(
            header_path(&absolute_fixture("/home/linuztx/hello.py"), cwd, None),
            absolute_fixture("/home/linuztx/hello.py")
        );
    }

    #[test]
    fn header_path_resolves_a_relative_input_against_the_cwd_first() {
        // Unlike the corner row, which keeps a relative input's own `..`
        // climb, the header names where the file *is* — one rule whichever
        // way the model spelled the path.
        let cwd = absolute_fixture("/home/linuztx/Codes/tests");
        let cwd = std::path::Path::new(&cwd);
        let home = absolute_fixture("/home/linuztx");
        let home = Some(std::path::Path::new(&home));
        assert_eq!(header_path("hello.py", cwd, home), "hello.py");
        assert_eq!(header_path("./src/../README.md", cwd, home), "README.md");
        assert_eq!(header_path("../sib/f.txt", cwd, home), "~/Codes/sib/f.txt");
        assert_eq!(
            header_path("../../../../etc/hosts", cwd, home),
            absolute_fixture("/etc/hosts")
        );
        assert_eq!(header_path(".", cwd, home), ".");
        assert_eq!(header_path("", cwd, home), "");
        // A relative cwd has nothing to relate to: the path as given.
        assert_eq!(
            header_path(
                &absolute_fixture("/tmp/x.py"),
                std::path::Path::new("rel"),
                home
            ),
            absolute_fixture("/tmp/x.py")
        );
        assert_eq!(
            header_path("../x.py", std::path::Path::new("rel"), home),
            "../x.py"
        );
    }

    #[test]
    fn is_file_tool_names_the_three_file_tools_by_display_name() {
        assert!(is_file_tool("Read") && is_file_tool("Write") && is_file_tool("Edit"));
        assert!(!is_file_tool("Bash") && !is_file_tool("Agent") && !is_file_tool("read"));
    }

    // ===== the write/update reports (docs/tools/tools.md) =====

    #[test]
    fn write_report_heads_with_wrote_n_lines_over_the_numbered_body() {
        let out = write_report("nested/readme.md", "one\ntwo\n");
        let mut lines = out.lines();
        assert_eq!(lines.next(), Some("Wrote 2 lines to nested/readme.md"));
        assert_eq!(lines.next(), Some("1 one"));
        assert_eq!(lines.next(), Some("2 two"));
        assert_eq!(
            write_report("a.txt", "solo\n").lines().next(),
            Some("Wrote 1 line to a.txt"),
            "singular for one line"
        );
        assert_eq!(
            write_report("empty.txt", ""),
            "Wrote 0 lines to empty.txt",
            "empty content is the bare head"
        );
    }

    #[test]
    fn write_ack_names_the_path_and_says_the_state_is_in_context() {
        // The short model-facing twin of `write_report`: the numbered body
        // stays on the *cell*, and the model reads one line — honest only
        // because the call's own arguments now replay verbatim
        // (`docs/context/context.md`).
        assert_eq!(
            write_ack("/tmp/name.txt", true),
            format!("File created successfully at: /tmp/name.txt {FILE_STATE_NOTE}")
        );
        // An overwrite says so rather than borrowing `edit`'s "updated": the
        // model may have expected to create the file, and that it already
        // existed is a fact only the executor knows.
        assert_eq!(
            write_ack("/tmp/name.txt", false),
            format!("File overwritten successfully at: /tmp/name.txt {FILE_STATE_NOTE}")
        );
    }

    #[test]
    fn edit_ack_reports_a_multi_occurrence_replacement() {
        assert_eq!(
            edit_ack("/tmp/note.txt", 1),
            format!("The file /tmp/note.txt has been updated successfully. {FILE_STATE_NOTE}")
        );
        // `replace_all` changed more than the one place the model named, so
        // say how many — the one fact the collapsed result would else hide.
        let many = edit_ack("/tmp/note.txt", 2);
        assert!(
            many.starts_with("The file /tmp/note.txt has been updated"),
            "{many}"
        );
        assert!(many.ends_with("\n\nReplaced 2 occurrences."), "{many}");
    }

    #[test]
    fn update_report_heads_with_updated_counts_over_the_diff_hunks() {
        let out = update_report("../../readme.md", "keep\nold\n", "keep\nnew\n");
        assert!(
            out.starts_with("Updated ../../readme.md (+1 -1)\n"),
            "got {out}"
        );
        assert!(out.contains("2 -old"), "got {out}");
        assert!(out.contains("2 +new"), "got {out}");
        assert_eq!(
            update_report("same.txt", "a\n", "a\n"),
            "No changes to same.txt"
        );
    }

    #[test]
    fn the_file_tools_tell_the_model_not_to_read_back_what_it_just_sent() {
        // The schema has to say it, because the model cannot see why the
        // result got shorter: its own `content`/`old_string` now ride the
        // replayed call instead of the result (`docs/context/context.md`). Without
        // the sentence the natural next move is a verifying `read`, which
        // uploads the file a second time — the opposite of the saving. One
        // sentence each: every word rides in every request that offers the
        // tool.
        for spec in [write_spec(), edit_spec()] {
            let name = spec["function"]["name"].as_str().unwrap().to_string();
            let desc = spec["function"]["description"].as_str().unwrap();
            assert!(
                desc.contains("do not read the file back"),
                "{name} must steer the model off the verifying read: {desc}"
            );
        }
        // …and the `read` tool stays silent about it: it is the tool being
        // steered away from, not a party to the contract.
        assert!(
            !read_spec()["function"]["description"]
                .as_str()
                .unwrap()
                .contains("read the file back")
        );
    }

    #[test]
    fn file_tool_path_params_instruct_absolute_paths() {
        // The user-facing summary shows the compact relative form, so the
        // schema steers the model to *send* absolute paths (Claude Code's
        // instruction) — a relative one still resolves. Each description is
        // one short sentence: a parameter the model reads every call pays for
        // every word, and "the absolute path to the file to X" says it all.
        for spec in [read_spec(), write_spec(), edit_spec()] {
            let name = spec["function"]["name"].as_str().unwrap().to_string();
            let desc = spec["function"]["parameters"]["properties"]["file_path"]["description"]
                .as_str()
                .unwrap();
            assert!(
                desc.starts_with("The absolute path to the file to "),
                "{name}'s path description must lead with the instruction: {desc}"
            );
            assert!(
                desc.split_whitespace().count() <= 14,
                "{name}'s path description must stay one short sentence: {desc}"
            );
        }
    }

    #[test]
    fn a_generated_images_note_names_its_saved_file_and_the_imagegen_call() {
        let fact = crate::llm::imagegen::format_generated("PNG", (8, 8), 70, "/g/s/1.png");
        let note = attachment_note(
            crate::llm::imagegen::IMAGEGEN_TOOL_NAME,
            r#"{"prompt": "a fox"}"#,
            &fact,
        );
        assert_eq!(
            note,
            "[image] The image file /g/s/1.png from the imagegen tool call above is attached to this message."
        );
    }

    #[test]
    fn a_read_and_any_other_call_keep_their_note_as_it_was() {
        // The live note an image `read` has always sent, byte for byte — a
        // changed note would break every cached prefix that carries one.
        assert_eq!(
            attachment_note(
                "read",
                r#"{"path": "assets/logo.png"}"#,
                "Read image (PNG, 1x1, 68 B)"
            ),
            image_attachment_note("assets/logo.png")
        );
        assert_eq!(
            attachment_note("mcp__shots__take", r#"{"url": "x"}"#, "ok"),
            image_attachment_note(&summarize_call("mcp__shots__take", r#"{"url": "x"}"#))
        );
    }

    #[test]
    fn the_attached_image_of_a_recorded_cell_is_found_by_its_tool() {
        let fact = crate::llm::imagegen::format_generated("PNG", (8, 8), 70, "/g/s/1.png");
        assert_eq!(
            recorded_attachment("ImageGen", "a fox", &fact),
            Some(attachment_note("imagegen", r#"{"prompt": "a fox"}"#, &fact))
                .map(|note| (note, "/g/s/1.png".to_string()))
        );
        assert_eq!(
            recorded_attachment("Read", "shot.png", "Read image (PNG, 1x1, 68 B)"),
            Some((image_attachment_note("shot.png"), "shot.png".to_string()))
        );
        // Only the tool that makes a picture can carry one: a bash cell
        // echoing either head is text.
        assert_eq!(recorded_attachment("Bash", "cat log", &fact), None);
        assert_eq!(recorded_attachment("Read", "a.rs", "1 fn main() {}"), None);
        assert_eq!(
            recorded_attachment("ImageGen", "a fox", "image generation failed: HTTP 500"),
            None
        );
    }

    #[test]
    fn image_attachment_note_names_the_path_and_the_tool() {
        let note = image_attachment_note("assets/logo.png");
        assert!(
            note.starts_with("[image] "),
            "a bracketed note like the other injected notes: {note}"
        );
        assert!(note.contains("assets/logo.png"), "got {note}");
        assert!(
            note.contains("read"),
            "the model can pair it to the tool call: {note}"
        );
    }

    #[test]
    fn read_spec_description_mentions_images() {
        let specs = tool_specs();
        let desc = specs[1]["function"]["description"].as_str().unwrap();
        assert!(
            desc.contains("image") && desc.contains("attached"),
            "the model is told image files come back attached: {desc}"
        );
    }

    // ===== how a call ran (docs/sessions/rollout-records.md) =====

    #[test]
    fn an_outcome_states_how_its_call_ran() {
        use crate::stream::{ToolErrorKind, ToolRun};
        let elapsed = std::time::Duration::from_millis(1_250);
        // A success names no failure, whatever its exit code.
        assert_eq!(
            ToolOutcome::ok("Exit code: 0")
                .with_exit_code(0)
                .run(elapsed),
            ToolRun {
                exit_code: Some(0),
                duration_ms: Some(1_250),
                error_kind: None,
                started_by_user: false,
            }
        );
        // A failure nothing more specific explains is the tool's own…
        assert_eq!(
            ToolOutcome::error("no such file").run(elapsed),
            ToolRun {
                exit_code: None,
                duration_ms: Some(1_250),
                error_kind: Some(ToolErrorKind::ToolError),
                started_by_user: false,
            }
        );
        // …and one the executor named keeps its name.
        assert_eq!(
            ToolOutcome::error("command timed out")
                .with_error_kind(ToolErrorKind::TimedOut)
                .run(elapsed)
                .error_kind,
            Some(ToolErrorKind::TimedOut)
        );
        // Who made it is said by whoever knows.
        let mut started = ToolOutcome::ok("Successfully loaded skill");
        assert!(!started.run(elapsed).started_by_user);
        started.started_by_user = true;
        assert!(started.run(elapsed).started_by_user);
        // A plain outcome carries neither.
        let plain = ToolOutcome::ok("fine");
        assert_eq!((plain.exit_code, plain.error_kind), (None, None));
    }

    #[test]
    fn format_exec_output_frames_the_exit_code() {
        assert_eq!(format_exec_output(Some(0), "hi\n"), "Exit code: 0\nhi\n");
        assert_eq!(format_exec_output(Some(1), ""), "Exit code: 1\n(no output)");
        assert!(format_exec_output(None, "x").starts_with("Exit code: killed by signal"));
    }

    #[test]
    fn truncate_output_cuts_on_a_char_boundary() {
        let (head, cut) = truncate_output("hello world".to_string(), 5);
        assert_eq!(head, "hello");
        assert!(cut);
        let (whole, uncut) = truncate_output("short".to_string(), 100);
        assert_eq!(whole, "short");
        assert!(!uncut);
        // A multi-byte char at the boundary is not split.
        let (h, _) = truncate_output("aé".to_string(), 2);
        assert_eq!(h, "a", "the 2-byte é is dropped rather than split");
    }

    #[test]
    fn truncate_output_under_the_cap_hands_back_the_same_allocation() {
        // The no-op path is every tool call's common case (most outputs are
        // under the 64 KiB cap) — it must move the String through, not copy
        // it, or every bash/read/MCP result pays one whole-output copy.
        let s = "well under the cap".to_string();
        let ptr = s.as_ptr();
        let (out, cut) = truncate_output(s, 1024);
        assert!(!cut);
        assert_eq!(out, "well under the cap");
        assert_eq!(
            out.as_ptr(),
            ptr,
            "the under-cap path must return the input allocation itself"
        );
    }

    #[test]
    fn the_agent_tool_joins_the_main_set_but_never_a_subagents() {
        // Agents don't nest, and an agent never steers its siblings: the
        // whole family is the lead's alone (docs/agents/agent-tools.md).
        let lead_only = [
            "agent",
            "agentsend",
            "agentoutput",
            "agentkill",
            "agentlist",
        ];
        let mut expected = TOOL_NAMES.to_vec();
        expected.extend(lead_only);
        assert_eq!(spec_names(&tool_specs_with_agents()), expected);
        let base = spec_names(&tool_specs());
        for lead_only in lead_only {
            assert!(!base.contains(&lead_only.to_string()), "{lead_only}");
        }
        // The agent schema: description+prompt required, the optional pair.
        let spec = &agent_spec()["function"]["parameters"];
        assert_eq!(
            spec["required"],
            serde_json::json!(["description", "prompt"])
        );
        assert!(spec["properties"]["run_in_background"].is_object());
        assert!(spec["properties"]["subagent_type"].is_object());
    }

    /// The wire names of a spec list, for the subagent tool-set tests.
    fn spec_names(specs: &[Value]) -> Vec<String> {
        specs
            .iter()
            .map(|spec| spec["function"]["name"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn the_agent_schema_points_at_the_listing_that_names_the_types() {
        // The types are discovered files now, so the schema cannot enumerate
        // them — it points at the `<system-reminder>` that can, and that
        // pointer is the tool/listing pairing `docs/agents/subagents.md` rests on: a
        // schema naming types that no longer exist, or a reminder nothing
        // points at, is how a model comes to guess a `subagent_type`.
        let spec = &agent_spec()["function"];
        let described = spec["parameters"]["properties"]["subagent_type"]["description"]
            .as_str()
            .expect("the type param is described");
        assert!(described.contains("system-reminder"), "{described}");
        assert!(
            described.contains(crate::agents::GENERAL_PURPOSE),
            "the schema still names its default: {described}"
        );
        assert!(
            crate::subagents::AGENT_LISTING_HEADER.contains("Agent tool"),
            "…and the listing says which tool it is for"
        );
    }

    #[test]
    fn a_subagents_tool_set_is_its_definitions_allowlist() {
        use crate::subagents::AgentTools;
        // No `tools:` in the file — every built-in, exactly as before the
        // definitions existed.
        assert_eq!(
            spec_names(&subagent_tool_specs(&AgentTools::All)),
            TOOL_NAMES
        );
        // An allowlist filters in definition order. A Bash grant brings the
        // native shell companions, including PowerShell's on Windows.
        let grant = AgentTools::parse("Read, Bash");
        assert_eq!(
            spec_names(&subagent_tool_specs(&grant)),
            if cfg!(windows) {
                &[
                    "powershell",
                    "read",
                    "powershellwait",
                    "powershellkill",
                    "powershelllist",
                ][..]
            } else {
                &[
                    "bash", "read", "bashsend", "bashwait", "bashkill", "bashlist",
                ]
            }
        );
        assert_eq!(
            spec_names(&allowed_specs(tool_specs_for(true), &grant)),
            [
                "powershell",
                "read",
                "powershellwait",
                "powershellkill",
                "powershelllist"
            ]
        );
        assert_eq!(
            spec_names(&subagent_tool_specs(&AgentTools::parse("Edit"))),
            ["edit"]
        );
    }

    #[test]
    fn the_allowlist_filters_the_skill_and_mcp_specs_too() {
        use crate::subagents::AgentTools;
        let extras = vec![
            skill_spec(),
            function_spec("mcp__deepwiki__ask_question", "d", json!({})),
            function_spec("mcp__other__thing", "d", json!({})),
        ];
        // A file that names neither keeps neither: an allowlist that only
        // governed the built-ins would be a half-truth.
        assert!(allowed_specs(extras.clone(), &AgentTools::parse("Bash")).is_empty());
        assert_eq!(
            spec_names(&allowed_specs(
                extras.clone(),
                &AgentTools::parse("Skill, mcp__deepwiki__*")
            )),
            ["skill", "mcp__deepwiki__ask_question"]
        );
        // …and an omitted `tools:` keeps everything the session has.
        assert_eq!(allowed_specs(extras, &AgentTools::All).len(), 3);
    }

    #[test]
    fn agent_args_default_to_background_general_purpose() {
        let args: AgentArgs =
            parse_args(r#"{"description":"Fetch Warsaw","prompt":"weather?"}"#).unwrap();
        assert_eq!(args.agent_type(), "general-purpose");
        assert!(args.background(), "the schema default is background");
        let args: AgentArgs = parse_args(
            r#"{"description":"d","prompt":"p","subagent_type":"explore","run_in_background":false}"#,
        )
        .unwrap();
        assert_eq!(args.agent_type(), "explore");
        assert!(!args.background());
        assert!(
            parse_args::<AgentArgs>(r#"{"prompt":"p"}"#).is_err(),
            "description is required"
        );
    }

    #[test]
    fn call_description_reads_a_bash_calls_description_only() {
        assert_eq!(
            call_description(
                "bash",
                r#"{"command":"curl x","description":"Fetching weather"}"#
            ),
            Some("Fetching weather".to_string())
        );
        assert_eq!(call_description("bash", r#"{"command":"curl x"}"#), None);
        assert_eq!(
            call_description("bash", r#"{"command":"x","description":"  "}"#),
            None
        );
        assert_eq!(call_description("write", r#"{"path":"game.py"}"#), None);
        // A description that is no string, or arguments that are no object,
        // describe nothing.
        assert_eq!(
            call_description("bash", r#"{"command":"x","description":5}"#),
            None
        );
        assert_eq!(call_description("bash", "not json"), None);
    }

    #[test]
    fn agent_calls_display_and_summarize_by_description() {
        assert_eq!(display_name("agent"), "Agent");
        assert_eq!(
            summarize_call(
                "agent",
                r#"{"description":"Fetch Warsaw","prompt":"long..."}"#
            ),
            "Fetch Warsaw"
        );
    }

    #[test]
    fn the_agent_companions_are_one_word_each_like_the_bash_companions() {
        // `agentsend`, not `agent_send`: the display name lowercases to the
        // wire name, so the context replay needs no table for them
        // (docs/agents/agent-tools.md).
        for name in [
            AGENT_SEND_TOOL,
            AGENT_OUTPUT_TOOL,
            AGENT_KILL_TOOL,
            AGENT_LIST_TOOL,
        ] {
            assert!(!name.contains('_'), "{name}");
            assert!(name.starts_with("agent"), "{name}");
            assert_eq!(display_name(name).to_ascii_lowercase(), name);
            assert!(is_agent_companion(name), "{name}");
        }
        assert_eq!(display_name(AGENT_SEND_TOOL), "AgentSend");
        assert_eq!(display_name(AGENT_OUTPUT_TOOL), "AgentOutput");
        assert_eq!(display_name(AGENT_KILL_TOOL), "AgentKill");
        assert_eq!(display_name(AGENT_LIST_TOOL), "AgentList");
        // The launcher itself is not a companion: it takes its own path
        // through the loop (`run_agents`), the companions the ordinary one.
        assert!(!is_agent_companion(AGENT_TOOL_NAME));
        assert!(!is_agent_companion("agentsmith") && !is_agent_companion("bashsend"));
    }

    #[test]
    fn each_agent_companion_takes_only_what_its_one_action_needs() {
        let params = |spec: Value| spec["function"]["parameters"].clone();
        let names = |params: &Value| {
            let mut names: Vec<String> = params["properties"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            names.sort_unstable();
            names
        };
        let send = params(agent_send_spec());
        assert_eq!(names(&send), ["agent_id", "message"]);
        assert_eq!(send["required"], json!(["agent_id", "message"]));
        let output = params(agent_output_spec());
        assert_eq!(names(&output), ["agent_id", "wait"]);
        assert_eq!(output["required"], json!(["agent_id"]));
        assert_eq!(output["properties"]["wait"]["type"], "number");
        let kill = params(agent_kill_spec());
        assert_eq!(names(&kill), ["agent_id"]);
        assert_eq!(kill["required"], json!(["agent_id"]));
        assert!(names(&params(agent_list_spec())).is_empty());
        for spec in agent_companion_specs() {
            assert_eq!(
                spec["function"]["parameters"]["additionalProperties"],
                json!(false),
                "{spec}"
            );
        }
    }

    #[test]
    fn agent_companion_args_take_the_id_by_its_common_spellings() {
        // A call whose intent is plain is not refused over a spelling — the
        // bash companions' rule (`SendArgs`).
        for raw in [
            r#"{"agent_id":"a7k2m9x4q","message":"go on"}"#,
            r#"{"id":"a7k2m9x4q","message":"go on"}"#,
            r#"{"agentId":"a7k2m9x4q","message":"go on"}"#,
            r#"{"agent_id":" a7k2m9x4q ","text":"go on"}"#,
        ] {
            let args: AgentSendArgs = parse_args(raw).expect(raw);
            assert_eq!(args.id(), "a7k2m9x4q", "{raw}");
            assert_eq!(args.message, "go on", "{raw}");
        }
        let kill: AgentIdArgs = parse_args(r#"{"agent":"a1"}"#).unwrap();
        assert_eq!(kill.id(), "a1");
        assert!(
            parse_args::<AgentIdArgs>("{}").is_err(),
            "the id is required"
        );
    }

    #[test]
    fn agent_output_waits_nothing_by_default_and_clamps_to_the_cap() {
        // A look by default — the tool reads progress; a wait is asked for.
        let look: AgentOutputArgs = parse_args(r#"{"agent_id":"a1"}"#).unwrap();
        assert_eq!(look.wait_ms(), 0);
        let wait: AgentOutputArgs = parse_args(r#"{"agent_id":"a1","wait":300}"#).unwrap();
        assert_eq!(wait.wait_ms(), 300_000);
        let float: AgentOutputArgs = parse_args(r#"{"agent_id":"a1","wait":"45.0"}"#).unwrap();
        assert_eq!(float.wait_ms(), 45_000, "a number in whatever form");
        let long: AgentOutputArgs = parse_args(r#"{"agent_id":"a1","wait":99999}"#).unwrap();
        assert_eq!(long.wait_ms(), AGENT_WAIT_MAX_SECS * 1000, "clamped");
        // The running cell's clock reads the same rule off the recorded call.
        assert_eq!(
            agent_output_wait_ms(Some(r#"{"agent_id":"a1","wait":120}"#)),
            120_000
        );
        assert_eq!(agent_output_wait_ms(None), 0);
    }

    #[test]
    fn agent_companions_summarize_by_the_agent_they_reach() {
        // Without the registry at hand: the id, and what was sent on one
        // line (`● AgentSend(a7k2m9x4q ← also check gists)`).
        assert_eq!(
            summarize_call(
                AGENT_SEND_TOOL,
                r#"{"agent_id":"a7k2m9x4q","message":"also\ncheck gists"}"#
            ),
            "a7k2m9x4q ← also check gists"
        );
        assert_eq!(
            summarize_call(AGENT_OUTPUT_TOOL, r#"{"agent_id":"a7k2m9x4q","wait":30}"#),
            "a7k2m9x4q"
        );
        assert_eq!(
            summarize_call(AGENT_KILL_TOOL, r#"{"agent_id":"a7k2m9x4q"}"#),
            "a7k2m9x4q"
        );
        assert_eq!(summarize_call(AGENT_LIST_TOOL, "{}"), "");
        // With it, the agent is named by its task — from the moment the call
        // is announced, the way a bash session is named by its command.
        let lookup = |id: &str| (id == "a7k2m9x4q").then(|| "Fetch GitHub profile".to_string());
        assert_eq!(
            summarize_call_naming(
                AGENT_SEND_TOOL,
                r#"{"agent_id":"a7k2m9x4q","message":"also check gists"}"#,
                &lookup
            ),
            "Fetch GitHub profile ← also check gists"
        );
        assert_eq!(
            summarize_call_naming(AGENT_OUTPUT_TOOL, r#"{"agent_id":"a7k2m9x4q"}"#, &lookup),
            "Fetch GitHub profile"
        );
        assert_eq!(
            summarize_call_naming(AGENT_KILL_TOOL, r#"{"agent_id":"zzz"}"#, &lookup),
            "zzz",
            "an id nothing answers to is kept"
        );
        // A long message is cut on the header — the transcript has it whole.
        let long = "word ".repeat(80);
        let header = summarize_call(
            AGENT_SEND_TOOL,
            &json!({"agent_id": "a1", "message": long}).to_string(),
        );
        assert!(header.ends_with('…'), "{header}");
        assert!(header.chars().count() < 140, "{header}");
    }

    #[test]
    fn the_agent_description_names_the_id_and_the_follow_up() {
        // The launch now hands back an id the companions take, and a finished
        // agent keeps its context: the schema says both, briefly.
        let desc = agent_spec()["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(desc.contains("id"), "{desc}");
        assert!(desc.contains(AGENT_SEND_TOOL), "{desc}");
        assert!(desc.len() < 1000, "{} chars: {desc}", desc.len());
    }

    #[test]
    fn the_agent_description_says_which_type_sees_the_conversation() {
        // A fork starts with the whole conversation, so a short directive is
        // its whole prompt; every other type starts fresh and still needs a
        // complete one (docs/agents/fork-agent.md).
        let desc = agent_spec()["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(desc.contains("A fork starts"), "{desc}");
        assert!(desc.contains("whole conversation"), "{desc}");
        assert!(desc.contains("self-contained"), "{desc}");
        assert!(!desc.contains("fresh context in this directory"), "{desc}");
    }

    #[test]
    fn the_agent_output_description_steers_off_polling() {
        // A model that polls spends a round per look; it is notified anyway.
        let desc = agent_output_spec()["function"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(desc.contains("notified"), "{desc}");
        assert!(desc.contains("wait"), "{desc}");
    }
    #[test]
    fn an_mcp_call_wears_the_claude_code_display_name() {
        assert_eq!(
            display_name("mcp__deepwiki__ask_question"),
            "deepwiki - ask_question (MCP)"
        );
        // A non-MCP unknown name still falls through verbatim.
        assert_eq!(display_name("mystery"), "mystery");
    }

    #[test]
    fn an_mcp_summary_is_the_compact_arguments_json() {
        // Lossless: `context::reconstruct_arguments` replays this verbatim
        // (docs/extensions/mcp.md). Spaces inside string values survive.
        assert_eq!(
            summarize_call(
                "mcp__deepwiki__ask_question",
                "{\n  \"q\": \"two  spaces\"\n}"
            ),
            r#"{"q":"two  spaces"}"#
        );
        // Unparseable arguments degrade to the flattened text.
        assert_eq!(summarize_call("mcp__s__t", "not json"), "not json");
    }
}
