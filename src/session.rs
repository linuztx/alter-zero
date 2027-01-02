//! `/resume` session files — the pure core (see `docs/sessions/resume.md`).
//!
//! Every conversation is recorded to a codex-style JSONL "rollout" file:
//! line 1 is a `session_meta` record, then one line per finished
//! [`HistoryItem`] as it lands in [`App::history`] — completed items only,
//! never streaming deltas (codex's persistence policy, `rollout/src/policy.rs`).
//! The `/resume` picker lists those files and loads one back, including
//! the conversation's current goal (`docs/slash-commands/goal.md`) and the
//! background shells that ended in it (`docs/tools/background.md`).
//!
//! This module owns the on-disk format (serde on its **own** record types —
//! the app types stay serde-free), the parse-back (malformed/unknown lines are
//! skipped, codex's forward-compatible reader), and the picker's pure
//! ingredients: the first-user-message preview, the thread title read from a
//! file's tail (`docs/screen/thread-title.md`) and the humanized age. All the
//! file/clock/pid I/O lives at the boundary in `main.rs` (`SessionRecorder`),
//! which injects timestamps and ids into these pure functions — the
//! `set_clock` pattern.
//!
//! [`App::history`]: crate::app::App::history

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::de::{self, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Serialize};

use crate::agents::AgentStatus;
use crate::app::{
    AgentGroup, AgentGroupEntry, AgentNotice, BG_FINISHED_MAX, BackgroundShell, BgKind,
    HistoryItem, Message, Role, STATUS_VERBS, ShellEnd, ToolCall, ToolStatus, TurnSummary,
};
use crate::background::BgOrigin;
use crate::checkpoint::Checkpoint;
use crate::goal::Goal;
use crate::llm::ModelSelection;
use crate::llm::mcp::McpTaskTicket;
use crate::llm::send_message::SEND_MESSAGE_TOOL_DISPLAY;

/// The `session_meta` payload — the first line of every rollout file (codex's
/// `SessionMeta`: identity plus enough context to label the session later).
/// `timestamp` is the session start (UTC, boundary-supplied); `cwd`/`model`
/// mirror the footer's [`SessionInfo`] strings at recording time.
///
/// [`SessionInfo`]: crate::app::SessionInfo
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMeta {
    /// Unique session id — also embedded in the filename. Never parsed back
    /// (resume goes by *path*); uniqueness is all that matters.
    pub id: String,
    /// Session-start stamp (UTC `YYYY-MM-DDTHH:MM:SS.mmmZ`, codex's shape).
    pub timestamp: String,
    /// The working directory the session was recorded in.
    pub cwd: String,
    /// The backend's model id ([`ReplySource::model_name`]).
    ///
    /// [`ReplySource::model_name`]: crate::stream::ReplySource::model_name
    pub model: String,
    /// Who wrote the file (`"alter-zero"`) — codex records an `originator`.
    pub originator: String,
    /// The recording crate version (`CARGO_PKG_VERSION`).
    pub version: String,
    /// The id of the conversation this one is a copy of, set by a fork
    /// (codex's `forked_from_id`, `docs/sessions/fork.md`). Omitted when
    /// absent, so every other file reads as it always did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<String>,
    /// The git checkout the session began in — its branch and repository,
    /// read when the file was created (`docs/sessions/resume.md`). The
    /// `/resume` picker shows the branch and keeps to one repository with
    /// it. Omitted outside a checkout, so every other file reads as it
    /// always did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<SessionGit>,
}

/// What a session's [`SessionMeta`] records of the git checkout it began in.
/// Read from the checkout's own files when the rollout is created, never
/// updated afterwards: a branch switched mid-conversation leaves the one the
/// conversation started on.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SessionGit {
    /// The branch `HEAD` named; `None` on a detached `HEAD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The repository: the path of its shared git directory, the same for
    /// every worktree of one repository, which is what the picker's `Repo`
    /// filter compares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
}

/// One row of the `/resume` picker: the rollout file to load, its two sort
/// keys as seconds-ago values (frozen when the picker opens; the displayed
/// age is [`relative_age`] of the active sort key's value), what its meta
/// line recorded — the session id, the cwd (the `Cwd` filter compares it to
/// the picker's own) and the branch — and the first-user-message preview.
/// Built at the boundary from the head scan; held on [`App`] while the picker
/// is up.
///
/// [`App`]: crate::app::App
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionSummary {
    /// The rollout file this row resumes.
    pub path: PathBuf,
    /// Seconds since the file was last modified — the `Updated` sort key
    /// (codex's default sort) and its displayed age.
    pub updated_secs: u64,
    /// Seconds since the session started (the meta line's timestamp) — the
    /// `Created` sort key and its displayed age.
    pub created_secs: u64,
    /// The working directory the session's meta line recorded — matched
    /// verbatim against the picker's cwd by the `Cwd` filter (both sides are
    /// the same `Path::display` formatting; no normalization).
    pub cwd: String,
    /// The session's first user (or `!` shell) message, whitespace-flattened.
    pub preview: String,
    /// The conversation's thread title (`docs/screen/thread-title.md`): its
    /// file's newest `thread_title` record, cleaned as a resume cleans it —
    /// read from the file's tail by the boundary ([`newest_title`]) while
    /// the **Thread title** setting is on. `None` for a conversation never
    /// named, and whenever the setting is off.
    pub title: Option<String>,
    /// The session id its meta line recorded — what `--resume {id}` takes,
    /// and one of the fields the picker's search matches.
    pub id: String,
    /// The branch the session began on ([`SessionGit::branch`]); `None`
    /// on a detached checkout, outside one, or in a file from before
    /// sessions recorded it.
    pub branch: Option<String>,
    /// The repository the session began in ([`SessionGit::repo`]) — what
    /// the picker's `Repo` filter compares; `None` outside a checkout, or in
    /// a file from before sessions recorded it.
    pub repo: Option<String>,
    /// Whether the session was put away in the sessions root's `archived/`
    /// folder: the `/resume` picker lists it only under `Archived`, and
    /// `--continue` and `--resume {id}` don't find it.
    pub archived: bool,
}

impl SessionSummary {
    /// What the `/resume` picker calls the session — its row, its transcript
    /// preview's session line, the notice of a move: the conversation's
    /// thread title, or its first message when it has none
    /// (`docs/screen/thread-title.md`).
    #[must_use]
    pub fn name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.preview)
    }
}

/// One JSONL line: the write-time stamp plus the tagged record — codex's
/// `RolloutLine { timestamp, type, payload }` shape.
#[derive(Serialize, Deserialize)]
struct LineRecord {
    timestamp: String,
    #[serde(flatten)]
    item: ItemRecord,
}

/// The tagged per-line payload (codex's `RolloutItem`): a session-meta line or
/// one finished history item. Unknown `type`s fail to parse and are skipped by
/// the reader — the forward-compatibility contract.
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
enum ItemRecord {
    SessionMeta(SessionMeta),
    Message(MessageRecord),
    Tool(ToolRecord),
    Summary(SummaryRecord),
    Background(BackgroundRecord),
    /// A filesystem checkpoint (`docs/sessions/checkpoint.md`) — not a [`HistoryItem`]
    /// but recorded in the same file so a resume can reset the code. Parsed by
    /// [`parse_checkpoints`], skipped by [`parse_session`]. Old builds skip the
    /// unknown record type (the forward-compatibility contract).
    Checkpoint(CheckpointRecord),
    /// A `/compact` marker (`docs/context/compact.md`) — persists so a `/resume`
    /// stays compacted. Old builds skip the unknown record type (and see the
    /// full uncompacted context — the graceful degradation).
    Compaction(CompactionRecord),
    /// A resolved subagent group (`docs/agents/agent-tool.md`). Old builds skip the
    /// unknown record type (the forward-compatibility contract).
    AgentGroup(AgentGroupRecord),
    /// A background agent's completion notice (`docs/agents/agent-tool.md`).
    AgentNotice(AgentNoticeRecord),
    /// A settled thinking phase (`docs/rendering/thinking-stream.md`) — persists so a
    /// `/resume` brings the `Thought for …` cells and their chain-of-thought
    /// back. Old builds skip the unknown record type (the forward-compatibility
    /// contract).
    Reasoning(ReasoningRecord),
    /// A recap (`docs/slash-commands/recap.md`) — persists so a `/resume`
    /// shows where the work stood. Old builds skip the unknown record type
    /// (the forward-compatibility contract), which loses the model nothing:
    /// it never reads one.
    Recap(RecapRecord),
    /// A resolved task tool call (`docs/tools/task-tools.md`) — persists so a
    /// `/resume` restores the checklist from the last record's snapshot. Old
    /// builds skip the unknown record type (the forward-compatibility
    /// contract).
    TaskCall(TaskToolRecord),
    /// Hook-injected conversation text (`docs/extensions/hooks.md`) — persists so a
    /// `/resume`'s derived context still carries what the model read
    /// mid-turn, and the hooks' cell beside it. Old builds skip the unknown
    /// record type (the forward-compatibility contract), and a build from
    /// before the cell reads the text and ignores the report.
    HookNote(HookNoteRecord),
    /// A hook note with **no text** — the cell of hooks that gave the model
    /// nothing (`docs/extensions/hooks.md` *The hook-run cell*). A record type of its
    /// own so a build from before the cell skips it, rather than replaying an
    /// empty message as a `hook_note` it understands.
    HookReport(HookNoteRecord),
    /// The session's own model selection (`docs/sessions/session-model.md`) — not a
    /// [`HistoryItem`] but recorded in the same file, so a resume brings the
    /// conversation back on the model it ran on. The payload is the
    /// `config.json` entry's own shape. Parsed by [`parse_model`] (the newest
    /// wins), skipped by [`parse_session`]. Old builds skip the unknown
    /// record type (the forward-compatibility contract).
    Model(ModelSelection),
    /// One model request's usage as the provider reported it
    /// (`docs/sessions/rollout-records.md`) — codex's `token_usage_record`, written
    /// where the request finished. Not a [`HistoryItem`]: read back by
    /// [`parse_usage`], skipped by [`parse_session`], and skipped as an
    /// unknown record type by a build from before it.
    Usage(UsageRecord),
    /// The conversation's thread title (`docs/screen/thread-title.md`),
    /// written whenever it changes — the model record's pattern. Not a
    /// [`HistoryItem`]: read back by [`parse_thread_title`] (the newest
    /// wins), skipped by [`parse_session`], and skipped as an unknown record
    /// type by a build from before it.
    ThreadTitle(ThreadTitleRecord),
    /// A snapshot of this conversation's objective, status and cumulative
    /// progress (`docs/slash-commands/goal.md`).
    Goal(Goal),
    /// Only this explicit record clears a saved goal. A damaged snapshot
    /// leaves the last valid one in effect.
    GoalCleared,
    /// A background shell that ended, as the ↓ manager lists it
    /// (`docs/tools/background.md` *Finished shells*), so a resume lists it
    /// again. Not a [`HistoryItem`]: the transcript's record of the end is
    /// the [`Background`](Self::Background) notice, which not every shell
    /// leaves. Skipped by [`parse_session`], and as an unknown record type
    /// by a build from before it.
    BackgroundShell(BackgroundShellRecord),
    /// A call an MCP server went on with as a task when its turn did
    /// (`docs/extensions/mcp-tasks.md`), so a resume can ask after it. Over,
    /// it is a [`BackgroundShell`](Self::BackgroundShell) of the same id. Not
    /// a [`HistoryItem`], and skipped as that one is.
    McpTask(McpTaskTicket),
    /// A bounded prefix for the picker when a user message could exceed
    /// the head scan. Older readers skip it and read the full message.
    MessagePreview {
        text: String,
    },
}

/// A thread title on disk (`docs/screen/thread-title.md`).
#[derive(Serialize, Deserialize)]
struct ThreadTitleRecord {
    title: String,
}

/// One model request's usage, as the rollout keeps it
/// (`docs/sessions/rollout-records.md`): the provider's own counts for the request —
/// [`TokenUsage`]'s, `input` including every cached read and cache write,
/// `output` the reasoning — and where in the conversation it finished.
///
/// [`TokenUsage`]: crate::stream::TokenUsage
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestUsage {
    /// How many history items had been recorded when the request finished:
    /// its line sits right after them. Never written — the file's own order
    /// records it, and [`parse_usage`] reads it back from there.
    pub after: usize,
    /// The provider's counts.
    pub usage: crate::stream::TokenUsage,
    /// The subagent whose request it was, by the id its `agent_group` entry
    /// carries — `None` for the conversation's own.
    pub agent: Option<String>,
    /// A `/compact` (or auto-compact) summarization request: billed like any
    /// other, but part of no turn's `summary`.
    pub compact: bool,
}

/// A [`RequestUsage`] on disk: every count always written (a reader needs no
/// defaults), `serde(default)`ed on the way back in.
#[derive(Serialize, Deserialize)]
struct UsageRecord {
    #[serde(default)]
    input: u64,
    #[serde(default)]
    output: u64,
    #[serde(default)]
    cached: u64,
    #[serde(default)]
    cache_write: u64,
    #[serde(default)]
    reasoning: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    /// Written only on a compaction's request, so every other line keeps its
    /// shape.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    compact: bool,
}

impl From<&RequestUsage> for UsageRecord {
    fn from(record: &RequestUsage) -> Self {
        Self {
            input: record.usage.input,
            output: record.usage.output,
            cached: record.usage.cached,
            cache_write: record.usage.cache_write,
            reasoning: record.usage.reasoning,
            agent: record.agent.clone(),
            compact: record.compact,
        }
    }
}

impl UsageRecord {
    /// The record read back, placed after the `after` items before it.
    fn into_request(self, after: usize) -> RequestUsage {
        RequestUsage {
            after,
            usage: crate::stream::TokenUsage {
                input: self.input,
                output: self.output,
                cached: self.cached,
                cache_write: self.cache_write,
                reasoning: self.reasoning,
            },
            agent: self.agent,
            compact: self.compact,
        }
    }
}

/// A [`crate::app::HookNote`] on disk: the transcript heading, the verbatim
/// wire text and the hooks' cell (`docs/extensions/hooks.md`).
#[derive(Serialize, Deserialize)]
struct HookNoteRecord {
    label: String,
    #[serde(default)]
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    report: Option<HookReportRecord>,
    #[serde(default)]
    timestamp: String,
}

/// A [`crate::hooks::HookReport`] on disk — every row's words as the cell
/// showed them, so a `/resume` draws the record rather than today's wording.
#[derive(Serialize, Deserialize)]
struct HookReportRecord {
    event: String,
    #[serde(default)]
    hooks: Vec<RanHookRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
}

/// A [`crate::hooks::RanHook`] on disk.
#[derive(Serialize, Deserialize)]
struct RanHookRecord {
    command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    config: Option<String>,
    #[serde(default)]
    millis: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    said: Vec<HookSaidRecord>,
}

/// A [`crate::hooks::HookSaid`] on disk: its kind and its row.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum HookSaidRecord {
    Stopped { row: String },
    Feedback { row: String },
    Context { row: String, text: String },
    Message { row: String },
    Error { row: String },
}

impl From<&crate::hooks::HookReport> for HookReportRecord {
    fn from(report: &crate::hooks::HookReport) -> Self {
        use crate::hooks::HookSaid;
        Self {
            event: report.event.clone(),
            hooks: report
                .hooks
                .iter()
                .map(|hook| RanHookRecord {
                    command: hook.command.clone(),
                    config: hook.config.clone(),
                    millis: hook.millis,
                    said: hook
                        .said
                        .iter()
                        .map(|said| match said {
                            HookSaid::Stopped(row) => HookSaidRecord::Stopped { row: row.clone() },
                            HookSaid::Feedback(row) => {
                                HookSaidRecord::Feedback { row: row.clone() }
                            }
                            HookSaid::Context { row, text } => HookSaidRecord::Context {
                                row: row.clone(),
                                text: text.clone(),
                            },
                            HookSaid::Message(row) => HookSaidRecord::Message { row: row.clone() },
                            HookSaid::Error(row) => HookSaidRecord::Error { row: row.clone() },
                        })
                        .collect(),
                })
                .collect(),
            warnings: report.warnings.clone(),
        }
    }
}

impl From<HookReportRecord> for crate::hooks::HookReport {
    fn from(record: HookReportRecord) -> Self {
        use crate::hooks::{HookSaid, RanHook};
        Self {
            event: record.event,
            hooks: record
                .hooks
                .into_iter()
                .map(|hook| RanHook {
                    command: hook.command,
                    config: hook.config,
                    millis: hook.millis,
                    said: hook
                        .said
                        .into_iter()
                        .map(|said| match said {
                            HookSaidRecord::Stopped { row } => HookSaid::Stopped(row),
                            HookSaidRecord::Feedback { row } => HookSaid::Feedback(row),
                            HookSaidRecord::Context { row, text } => {
                                HookSaid::Context { row, text }
                            }
                            HookSaidRecord::Message { row } => HookSaid::Message(row),
                            HookSaidRecord::Error { row } => HookSaid::Error(row),
                        })
                        .collect(),
                })
                .collect(),
            warnings: record.warnings,
        }
    }
}

/// A [`TaskCallRecord`] on disk (`docs/tools/task-tools.md`): the call's texts plus
/// the **post-call snapshot** — every task and the id high-water mark — that
/// a `/resume` rebuilds the live list from.
///
/// [`TaskCallRecord`]: crate::app::TaskCallRecord
#[derive(Serialize, Deserialize)]
struct TaskToolRecord {
    name: String,
    args: String,
    /// The raw JSON arguments the call was made with — omitted when absent
    /// so a rollout written before the field existed still parses (and
    /// replays as `{}`, exactly as it did then).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    arguments: String,
    ok: bool,
    output: String,
    timestamp: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tasks: Vec<TaskEntryRecord>,
    #[serde(default, skip_serializing_if = "is_zero")]
    next_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    batch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position: Option<usize>,
}

/// One task of a snapshot on disk. `status` is the wire name
/// (`pending`/`in_progress`/`completed`); an unknown one parses as `pending`
/// (the conservative open state).
#[derive(Serialize, Deserialize)]
struct TaskEntryRecord {
    id: u64,
    subject: String,
    #[serde(default)]
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active_form: Option<String>,
    status: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    blocked_by: Vec<u64>,
}

/// A [`Reasoning`] on disk (`docs/rendering/thinking-stream.md`). `tokens` is whatever
/// the cell settled on — the provider's `reasoning_tokens` when its usage
/// frame arrived, else the token estimate — and `serde(default)`s to 0
/// (unknown), which hides the cell's clause.
///
/// [`Reasoning`]: crate::app::Reasoning
#[derive(Serialize, Deserialize)]
struct ReasoningRecord {
    text: String,
    timestamp: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    secs: u64,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    tokens: usize,
}

/// An [`AgentGroup`] on disk (`docs/agents/agent-tool.md`).
///
/// [`AgentGroup`]: crate::app::AgentGroup
#[derive(Serialize, Deserialize)]
struct AgentGroupRecord {
    background: bool,
    agents: Vec<AgentEntryRecord>,
    timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    batch: Option<u64>,
}

/// One [`AgentGroupEntry`] on disk. `status` is the lowercase status name; an
/// unknown one parses as `interrupted` (the conservative red).
///
/// [`AgentGroupEntry`]: crate::app::AgentGroupEntry
#[derive(Serialize, Deserialize)]
struct AgentEntryRecord {
    id: String,
    description: String,
    agent_type: String,
    prompt: String,
    status: String,
    tool_uses: usize,
    tokens: u64,
    secs: u64,
    result: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tool_headers: Vec<String>,
    output: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arguments: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position: Option<usize>,
}

/// An [`AgentNotice`] on disk (`docs/agents/agent-tool.md`).
///
/// [`AgentNotice`]: crate::app::AgentNotice
#[derive(Serialize, Deserialize)]
struct AgentNoticeRecord {
    id: String,
    description: String,
    status: String,
    secs: u64,
    result: String,
    timestamp: String,
    /// The messages the user sent the agent directly — absent from a record
    /// that names none, and from every rollout older than the field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    user_messages: Vec<String>,
    /// The user started the agent again rather than it settling
    /// (`docs/agents/agent-tools.md`) — omitted when false, so a completion's record
    /// keeps its shape (the background record's `waiting` rule).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    resumed: bool,
}

/// The lowercase on-disk name of an agent status.
const fn agent_status_name(status: AgentStatus) -> &'static str {
    match status {
        AgentStatus::Pending => "pending",
        AgentStatus::Running => "running",
        AgentStatus::Done => "done",
        AgentStatus::Failed => "failed",
        AgentStatus::Interrupted => "interrupted",
    }
}

/// The agent status a recorded name maps back to. Unknown names — and the
/// transient `pending`/`running` of a rollout cut short mid-run (a resumed
/// session's agents are gone) — read back as `interrupted`, the conservative
/// "this never finished" red.
fn agent_status_from(name: &str) -> AgentStatus {
    match name {
        "done" => AgentStatus::Done,
        "failed" => AgentStatus::Failed,
        _ => AgentStatus::Interrupted,
    }
}

/// A [`Compaction`] marker on disk (`docs/context/compact.md`): the model-written
/// handoff summary the context derivation bridges from, plus the gauge's
/// before/after token counts and the auto tag — `serde(default)`ed (and kept
/// off the wire at their defaults) so files from before the gauge still parse
/// and unchanged lines keep their shape.
///
/// [`Compaction`]: crate::app::Compaction
#[derive(Serialize, Deserialize)]
struct CompactionRecord {
    summary: String,
    timestamp: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    before: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    after: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    auto: bool,
    /// The summarization turn's runtime (the cell's ` · 36s` clause) —
    /// `serde(default)`ed like the gauge counts, 0 meaning unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    secs: u64,
    /// How many items just before a background compaction's marker its
    /// summary leaves out (`docs/context/background-compaction.md` *The marker*).
    /// Absent is the old rule — everything before the marker.
    #[serde(default, skip_serializing_if = "is_zero")]
    kept: u64,
    /// Written in the background — the cell's `· background` tag.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    background: bool,
}

/// `skip_serializing_if` helper for the gauge counts' 0-means-unknown default.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature serde requires
const fn is_zero(count: &u64) -> bool {
    *count == 0
}

/// [`is_zero`] for the `usize` counts (a thought's tokens).
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature serde requires
const fn is_zero_usize(count: &usize) -> bool {
    *count == 0
}

/// A [`Message`] on disk. `role` is the lowercase role name; an unknown role
/// (a future variant) skips the line on parse instead of failing the file.
#[derive(Serialize, Deserialize)]
struct MessageRecord {
    role: String,
    text: String,
    /// The display stamp the item carried (`hh:mm AM/PM`, possibly empty) —
    /// round-tripped verbatim; see `docs/rendering/timestamps.md`.
    timestamp: String,
    /// The Ctrl+V attachment paths a user message carried (`docs/context/context.md`).
    /// Omitted when empty, so imageless lines keep the pre-images shape and
    /// files written before the field still parse. Stored as plain strings
    /// (lossy-converted on write): serializing a non-UTF8 `PathBuf` is a
    /// serde_json *error*, which would break [`line`]'s infallibility and
    /// panic the recorder — a mangled path merely fails to open later and
    /// surfaces as the backend's `[image unavailable]` note.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<String>,
    /// Display this user prompt as a goal cell. Older readers still see
    /// an ordinary user message (docs/slash-commands/goal.md).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    goal: bool,
    /// The user sent it while a turn was still running
    /// ([`Message::queued`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    queued: bool,
    /// What it answers ([`Message::answering`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    answering: Vec<String>,
}

/// A finished [`ToolCall`] on disk. Only finished statuses exist in history,
/// so the status collapses to `ok: bool` — plus `backgrounded` for a call
/// resolved by moving to the background ([`ToolStatus::Backgrounded`]);
/// omitted when false, so files written before the field keep their shape and
/// still parse (`docs/tools/background.md`).
#[derive(Serialize, Deserialize)]
struct ToolRecord {
    name: String,
    args: String,
    ok: bool,
    /// How the call ran ([`crate::stream::ToolRun`], `docs/sessions/rollout-records.md`):
    /// the command's exit status when it exited during the call, how long
    /// the call ran, and why a failed one failed. Each omitted when absent,
    /// the `context_output` rule, so a call nothing measured keeps the line
    /// it always had — and a line from before the fields reads with none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
    /// [`crate::stream::ToolErrorKind::wire`]'s spelling; one this build
    /// does not know reads back as absent rather than failing the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error_kind: Option<String>,
    /// Whether the user made the call, by a skill of their own
    /// ([`crate::stream::ToolRun::started_by_user`]). Omitted when they
    /// didn't, which is also how a line from before the field reads.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    started_by_user: bool,
    output: String,
    timestamp: String,
    shell: bool,
    truncated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    backgrounded: bool,
    /// The model's **verbatim** JSON arguments ([`crate::app::ToolCall::arguments`])
    /// — what the derived context replays on the assistant `tool_calls`
    /// entry, so a resumed session's `write` still carries the content it
    /// wrote instead of the path alone (`docs/context/context.md`). Omitted when
    /// absent, the `context_output` rule, so files written before the field
    /// keep their shape and still parse — such a record falls back to the
    /// per-tool reconstruction, which is what it always used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arguments: Option<String>,
    /// The model-facing result of a permission-rejected call, when it differs
    /// from the displayed `output` (`docs/tools/permissions.md`) — carrying Tab's
    /// amended instructions. Omitted when absent, so files written before the
    /// field keep their shape and still parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context_output: Option<String>,
    /// The auto mode classifier's provenance note (`Allowed by auto mode
    /// classifier`, `docs/tools/permissions.md`) — the cell's dim trailing row.
    /// Omitted when absent, the `context_output` rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approval_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    call_id: Option<String>,
    /// The **parallel batch** this call was announced in
    /// ([`crate::app::ToolCall::batch`]) — what makes a resumed session's run
    /// of MCP cells collapse to the same one `Called deepwiki 2 times` line
    /// it had before the reload (`docs/extensions/mcp.md`). Omitted when absent, the
    /// `context_output` rule, so a lone call and every older file keep their
    /// shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    batch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position: Option<usize>,
    /// Whether the model made the call through `toolcall`
    /// ([`crate::app::ToolCall::via_toolcall`], `docs/tools/tool-search.md`),
    /// so a resumed session's replay wraps it again. Written only when set,
    /// so every other line keeps its shape and an older one reads as a
    /// direct call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    via_toolcall: bool,
}

/// A [`BackgroundNotice`] on disk — the completion notice of a background
/// shell (`docs/tools/background.md`), or of a task an MCP server ran
/// (`docs/extensions/mcp-tasks.md`). Old builds skip the unknown record type
/// (the forward-compatibility contract).
///
/// [`BackgroundNotice`]: crate::app::BackgroundNotice
#[derive(Serialize, Deserialize)]
struct BackgroundRecord {
    /// A server's task ended, not a shell ([`BgKind`]). Left out for a
    /// shell, whose record keeps its shape; a build that knows no tasks
    /// takes one for a command that ended with the same code.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mcp_task: bool,
    description: String,
    id: String,
    code: Option<i32>,
    killed: bool,
    /// An agent's `bashkill` stopped it, not the user — omitted when false,
    /// as every record from before the two were told apart has it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    by_agent: bool,
    output_tail: String,
    /// What else the model was told of the end — omitted when there was
    /// nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    /// What the server of a task asked the user on the way, and how each
    /// went — omitted when it asked nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answers: Option<String>,
    /// The launching subagent's type label, when a subagent launched the
    /// shell (`docs/agents/agent-tool.md`) — omitted when absent so old rollouts
    /// keep their shape and still parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
    /// The session stopped to ask for input rather than ending
    /// (`docs/tools/bash-tools.md`) — omitted when false, so a completion's record
    /// keeps its shape.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    waiting: bool,
    timestamp: String,
}

impl BackgroundRecord {
    /// Who stopped the shell, when somebody did.
    fn stopper(&self) -> Option<crate::background::Stopper> {
        use crate::background::Stopper;
        self.killed.then_some(if self.by_agent {
            Stopper::Agent
        } else {
            Stopper::User
        })
    }
}

/// A [`Checkpoint`] on disk (`docs/sessions/checkpoint.md`): the isolated-store commit
/// SHA and the history length it captures the code state at.
#[derive(Serialize, Deserialize)]
struct CheckpointRecord {
    commit: String,
    after: usize,
}

/// A finished [`BackgroundShell`] on disk (`docs/sessions/rollout-records.md`),
/// what it lacks left out.
#[derive(Serialize, Deserialize)]
struct BackgroundShellRecord {
    id: String,
    /// It was a task of an MCP server's, as in a [`BackgroundRecord`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mcp_task: bool,
    command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    /// The model started it, not the user's `!`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    from_model: bool,
    /// The subagent that started it, by the id its `agent_group` entry
    /// carries, and that agent's type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_type: Option<String>,
    /// None when a signal ended it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    killed: bool,
    duration_ms: u64,
    /// When it ended, in Unix seconds, as a `summary` line has a turn's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    finished_at: Option<i64>,
    /// The last lines it printed, those its page shows…
    #[serde(default, skip_serializing_if = "String::is_empty")]
    output: String,
    /// …whether there were more…
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    truncated: bool,
    /// …and whether they are a terminal session's screen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    screen: bool,
}

/// What a record is of, by its `mcp_task`.
const fn recorded_kind(mcp_task: bool) -> BgKind {
    if mcp_task {
        BgKind::McpTask
    } else {
        BgKind::Shell
    }
}

impl From<&BackgroundShell> for BackgroundShellRecord {
    fn from(shell: &BackgroundShell) -> Self {
        let origin = shell.origin.as_ref();
        let end = shell.ended;
        Self {
            id: shell.id.clone(),
            mcp_task: shell.kind == BgKind::McpTask,
            command: shell.command.clone(),
            description: shell.description.clone(),
            from_model: shell.from_model,
            agent: origin.map(|origin| origin.agent_id.clone()),
            agent_type: origin.map(|origin| origin.agent_type.clone()),
            exit_code: end.and_then(|end| end.code),
            killed: end.is_some_and(|end| end.killed),
            duration_ms: u64::try_from(shell.runtime.as_millis()).unwrap_or(u64::MAX),
            finished_at: end.and_then(|end| end.at),
            output: shell.output.clone(),
            truncated: shell.output_trimmed,
            screen: shell.is_screen,
        }
    }
}

impl BackgroundShellRecord {
    fn into_shell(self) -> BackgroundShell {
        let origin = self.agent.zip(self.agent_type);
        let mut shell = BackgroundShell {
            id: self.id,
            kind: recorded_kind(self.mcp_task),
            command: self.command,
            description: self.description,
            from_model: self.from_model,
            origin: origin.map(|(agent_id, agent_type)| BgOrigin {
                agent_id,
                agent_type,
            }),
            output: self.output,
            output_trimmed: self.truncated,
            is_screen: self.screen,
            most_lines: 0,
            runtime: Duration::from_millis(self.duration_ms),
            ended: Some(ShellEnd {
                code: self.exit_code,
                killed: self.killed,
                at: self.finished_at,
            }),
        };
        shell.count_lines();
        shell
    }
}

/// A [`TurnSummary`] on disk. `verb` maps back to its static on load — a
/// [`STATUS_VERBS`] past tense, a [`RETIRED_STATUS_VERBS`] or a
/// [`LEGACY_DONE_VERBS`] entry, `Done` for a verb this build doesn't know —
/// because `TurnSummary::verb` is
/// `&'static str`. The real usage (`tokens`/`cached`,
/// `docs/llm/prompt-caching.md`) is persisted — a fact of the turn, unlike the
/// transient `shells` count — and `serde(default)`ed so rollouts recorded
/// before the fields existed still parse.
#[derive(Serialize, Deserialize)]
struct SummaryRecord {
    verb: String,
    secs: u64,
    timestamp: String,
    #[serde(default)]
    tokens: usize,
    /// An interrupted turn's estimated share (`docs/input/interrupt.md`) — omitted
    /// when zero, so every finished turn's line is the one it always was.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    estimated: usize,
    #[serde(default)]
    cached: usize,
    #[serde(default)]
    cache_write: usize,
    /// When the turn finished, in Unix seconds (`docs/screen/status-indicator.md`
    /// *The finish time*) — omitted when unknown, so a line without it is
    /// the one older builds wrote, and theirs load with no finish time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    finished_at: Option<i64>,
}

/// A [`Recap`](crate::recap::Recap) on disk. The next action is left out
/// when the recap named none, and how long it took where that is not known.
#[derive(Serialize, Deserialize)]
struct RecapRecord {
    summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_action: Option<String>,
    timestamp: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    secs: u64,
}

/// One serialized JSONL line for `item`, stamped `stamp`. Serializing these
/// record types cannot fail (strings, bools, integers — no fallible impls, no
/// non-string map keys), hence the `expect`.
fn line(stamp: &str, item: ItemRecord) -> String {
    serde_json::to_string(&LineRecord {
        timestamp: stamp.to_string(),
        item,
    })
    .expect("session record types serialize infallibly")
}

/// [`line`] serialized straight into `out`, its newline included — the same
/// bytes, with no string of them built first. Only a failing `out` can fail.
fn write_line(out: &mut impl io::Write, stamp: &str, item: ItemRecord) -> io::Result<()> {
    serde_json::to_writer(
        &mut *out,
        &LineRecord {
            timestamp: stamp.to_string(),
            item,
        },
    )?;
    out.write_all(b"\n")
}

/// The lowercase on-disk name of `role`.
const fn role_name(role: Role) -> &'static str {
    match role {
        Role::User | Role::UserGoal => "user",
        Role::Assistant => "assistant",
        Role::Error => "error",
        Role::System => "system",
        Role::Local => "local",
        Role::Shell => "shell",
    }
}

/// The role a recorded name maps back to; `None` for a name this build
/// doesn't know (the line is skipped — forward compatibility).
fn role_from(name: &str) -> Option<Role> {
    match name {
        "user" => Some(Role::User),
        "assistant" => Some(Role::Assistant),
        "error" => Some(Role::Error),
        "system" => Some(Role::System),
        "local" => Some(Role::Local),
        "shell" => Some(Role::Shell),
        _ => None,
    }
}

/// The summary verbs older builds recorded, when the summary drew its verb
/// from a list of its own rather than the past tense of the verb the line
/// wore (`docs/screen/status-indicator.md`) — still mapped back by value, so a
/// resumed old conversation's `Finished for 12s` reads exactly as it was
/// recorded. `Done`, the first, doubles as the fallback for a verb this build
/// doesn't know at all.
const LEGACY_DONE_VERBS: &[&str] = &["Done", "Finished", "Completed", "Wrapped up", "Ready"];

/// The past tenses of status verbs the table has since retired as too
/// generic (`docs/screen/status-indicator.md` *The verb catalog*) — still mapped
/// back by value, so a conversation recorded while the line said
/// `Generating…` resumes reading `Generated for 12s`, as it was recorded.
const RETIRED_STATUS_VERBS: &[&str] = &["Worked", "Generated", "Computed", "Synthesized"];

/// The static matching a recorded summary verb — a [`STATUS_VERBS`] past
/// tense, a [`RETIRED_STATUS_VERBS`] or a [`LEGACY_DONE_VERBS`] entry — or
/// `Done` for one this build doesn't know: [`TurnSummary::verb`] is
/// `&'static str`.
fn done_verb(name: &str) -> &'static str {
    STATUS_VERBS
        .iter()
        .map(|verb| verb.done)
        .chain(RETIRED_STATUS_VERBS.iter().copied())
        .chain(LEGACY_DONE_VERBS.iter().copied())
        .find(|verb| *verb == name)
        .unwrap_or(LEGACY_DONE_VERBS[0])
}

/// Serialize the `session_meta` line (the first line of a new rollout file).
/// `stamp` is the write-time line stamp, boundary-supplied like the meta's own
/// session-start timestamp.
#[must_use]
pub fn meta_line(meta: &SessionMeta, stamp: &str) -> String {
    line(stamp, ItemRecord::SessionMeta(meta.clone()))
}

/// Serialize the session's model selection as a rollout line
/// (`docs/sessions/session-model.md`) — written right after the meta line, and again
/// whenever the selection changes, so the file's newest one is the model the
/// conversation runs on. `stamp` is the write-time line stamp.
#[must_use]
pub fn model_line(selection: &ModelSelection, stamp: &str) -> String {
    line(stamp, ItemRecord::Model(selection.clone()))
}

/// The model a rollout's conversation runs on: its **newest** `model` line
/// (`docs/sessions/session-model.md`, [`Rollout::model`], read here from a whole
/// text) — a `/model` pick, a Ctrl+T cycle or the probe's answer appends a
/// record rather than rewriting the file, so the last one that parses wins.
/// Malformed lines and other record types are skipped, like
/// [`parse_checkpoints`]; `None` when the file records none (a session on the
/// dummy, or one written by a build from before the record existed), in
/// which case a resume keeps the session's model.
#[must_use]
pub fn parse_model(text: &str) -> Option<ModelSelection> {
    Records::of(text).model
}

/// Serialize the conversation's thread title as a rollout line
/// (`docs/screen/thread-title.md`) — written whenever the title changes, as
/// the **last** line of whatever write carries it (an append, a new file's
/// first write, a rewrite), and again before [`TITLE_REACH`] bytes would lie
/// past it, so the file's newest one is the conversation's name and its
/// tail holds it. `stamp` is the write-time line stamp.
#[must_use]
pub fn thread_title_line(title: &str, stamp: &str) -> String {
    line(
        stamp,
        ItemRecord::ThreadTitle(ThreadTitleRecord {
            title: title.to_string(),
        }),
    )
}

/// The conversation's thread title as a rollout records it: its **newest**
/// `thread_title` line ([`Rollout::title`], read here from a whole text).
/// `None` when the file records none — a file from before the record, or a
/// conversation never named — which then resumes untitled until its next
/// message (`docs/screen/thread-title.md`).
#[must_use]
pub fn parse_thread_title(text: &str) -> Option<String> {
    Records::of(text).title
}

/// Serialize the conversation's goal as a rollout line. `None` records
/// an explicit clear (`docs/slash-commands/goal.md`).
#[must_use]
pub fn goal_line(goal: Option<&Goal>, stamp: &str) -> String {
    line(
        stamp,
        goal.cloned()
            .map_or(ItemRecord::GoalCleared, ItemRecord::Goal),
    )
}

/// Serialize one finished history item as a rollout line. `stamp` is the
/// write-time line stamp (UTC, boundary-supplied).
#[must_use]
pub fn item_line(item: &HistoryItem, stamp: &str) -> String {
    line(stamp, item_record(item))
}

/// The record one finished history item is written as.
fn item_record(item: &HistoryItem) -> ItemRecord {
    match item {
        HistoryItem::Message(message) => ItemRecord::Message(MessageRecord {
            role: role_name(message.role).to_string(),
            goal: message.role == Role::UserGoal,
            text: message.text.clone(),
            timestamp: message.timestamp.clone(),
            images: message
                .images
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
            queued: message.queued,
            answering: message.answering.clone(),
        }),
        // Only finished tools reach history, so status collapses to ok/failed
        // (a Running status — impossible here — would record as failed), plus
        // the backgrounded marker (recorded ok: a launch that handed off).
        HistoryItem::Tool(tool) => ItemRecord::Tool(ToolRecord {
            name: tool.name.clone(),
            args: tool.args.clone(),
            ok: matches!(tool.status, ToolStatus::Ok | ToolStatus::Backgrounded),
            exit_code: tool.run.exit_code,
            duration_ms: tool.run.duration_ms,
            error_kind: tool.run.error_kind.map(|kind| kind.wire().to_string()),
            started_by_user: tool.run.started_by_user,
            output: tool.output.clone(),
            timestamp: tool.timestamp.clone(),
            shell: tool.shell,
            truncated: tool.truncated,
            backgrounded: matches!(tool.status, ToolStatus::Backgrounded),
            context_output: tool.context_output.clone(),
            arguments: tool.arguments.clone(),
            approval_note: tool.approval_note.clone(),
            batch: tool.batch,
            call_id: tool.call_id.clone(),
            position: tool.position,
            via_toolcall: tool.via_toolcall,
        }),
        HistoryItem::Summary(summary) => ItemRecord::Summary(SummaryRecord {
            verb: summary.verb.to_string(),
            secs: summary.secs,
            timestamp: summary.timestamp.clone(),
            tokens: summary.tokens,
            estimated: summary.estimated,
            cached: summary.cached,
            cache_write: summary.cache_write,
            finished_at: summary.finished_at,
        }),
        HistoryItem::Background(notice) => ItemRecord::Background(BackgroundRecord {
            mcp_task: notice.kind == BgKind::McpTask,
            description: notice.description.clone(),
            id: notice.id.clone(),
            code: notice.code,
            killed: notice.stopper.is_some(),
            by_agent: notice.stopper == Some(crate::background::Stopper::Agent),
            note: notice.note.clone(),
            answers: notice.answers.clone(),
            output_tail: notice.output_tail.clone(),
            origin: notice.origin.clone(),
            waiting: notice.waiting,
            timestamp: notice.timestamp.clone(),
        }),
        HistoryItem::HookNote(note) => {
            let record = HookNoteRecord {
                label: note.label.clone(),
                text: note.text.clone(),
                report: note.report.as_ref().map(HookReportRecord::from),
                timestamp: note.timestamp.clone(),
            };
            // A cell with no text gave the model nothing: its own record
            // type, which a build from before the cell skips.
            if note.text.is_empty() && note.report.is_some() {
                ItemRecord::HookReport(record)
            } else {
                ItemRecord::HookNote(record)
            }
        }
        HistoryItem::Compaction(compaction) => ItemRecord::Compaction(CompactionRecord {
            summary: compaction.summary.clone(),
            timestamp: compaction.timestamp.clone(),
            before: compaction.before,
            after: compaction.after,
            auto: compaction.auto,
            secs: compaction.secs,
            kept: u64::try_from(compaction.kept).unwrap_or(u64::MAX),
            background: compaction.background,
        }),
        // The recorder mirrors history append-only, so a background entry's
        // later completion update (`App::settle_agent_completion`) never
        // rewrites this line — the AgentNotice line recorded after it carries
        // the outcome, and a resumed still-`running` entry reads back as
        // interrupted (agents don't survive a session).
        HistoryItem::AgentGroup(group) => ItemRecord::AgentGroup(AgentGroupRecord {
            background: group.background,
            agents: group
                .agents
                .iter()
                .map(|entry| AgentEntryRecord {
                    id: entry.id.clone(),
                    description: entry.description.clone(),
                    agent_type: entry.agent_type.clone(),
                    prompt: entry.prompt.clone(),
                    status: agent_status_name(entry.status).to_string(),
                    tool_uses: entry.tool_uses,
                    tokens: entry.tokens,
                    secs: entry.secs,
                    result: entry.result.clone(),
                    tool_headers: entry.tool_headers.clone(),
                    output: entry.output.clone(),
                    call_id: entry.call_id.clone(),
                    arguments: entry.arguments.clone(),
                    position: entry.position,
                })
                .collect(),
            timestamp: group.timestamp.clone(),
            batch: group.batch,
        }),
        HistoryItem::AgentNotice(notice) => ItemRecord::AgentNotice(AgentNoticeRecord {
            id: notice.id.clone(),
            description: notice.description.clone(),
            status: agent_status_name(notice.status).to_string(),
            secs: notice.secs,
            result: notice.result.clone(),
            timestamp: notice.timestamp.clone(),
            user_messages: notice.user_messages.clone(),
            resumed: notice.resumed,
        }),
        HistoryItem::Recap(recap) => ItemRecord::Recap(RecapRecord {
            summary: recap.summary.clone(),
            next_action: recap.next_action.clone(),
            timestamp: recap.timestamp.clone(),
            secs: recap.secs,
        }),
        HistoryItem::Reasoning(reasoning) => ItemRecord::Reasoning(ReasoningRecord {
            text: reasoning.text.clone(),
            timestamp: reasoning.timestamp.clone(),
            secs: reasoning.secs,
            tokens: reasoning.tokens,
        }),
        HistoryItem::TaskCall(record) => ItemRecord::TaskCall(TaskToolRecord {
            name: record.name.clone(),
            args: record.args.clone(),
            arguments: record.arguments.clone(),
            ok: record.ok,
            output: record.output.clone(),
            timestamp: record.timestamp.clone(),
            tasks: record
                .tasks
                .tasks()
                .iter()
                .map(|task| TaskEntryRecord {
                    id: task.id,
                    subject: task.subject.clone(),
                    description: task.description.clone(),
                    active_form: task.active_form.clone(),
                    status: task.status.wire().to_string(),
                    blocked_by: task.blocked_by.clone(),
                })
                .collect(),
            next_id: record.tasks.high_water(),
            call_id: record.call_id.clone(),
            batch: record.batch,
            position: record.position,
        }),
    }
}

/// Serialize one filesystem checkpoint as a rollout line (`docs/sessions/checkpoint.md`).
/// Interleaved with the item lines in the same file; extracted by
/// [`parse_checkpoints`] and ignored by [`parse_session`].
#[must_use]
pub fn checkpoint_line(checkpoint: &Checkpoint, stamp: &str) -> String {
    line(
        stamp,
        ItemRecord::Checkpoint(CheckpointRecord {
            commit: checkpoint.commit.clone(),
            after: checkpoint.after,
        }),
    )
}

/// Serialize a background shell that ended as a rollout line
/// (`docs/sessions/rollout-records.md`), read back into [`Rollout::shells`].
#[must_use]
pub fn background_shell_line(shell: &BackgroundShell, stamp: &str) -> String {
    line(stamp, ItemRecord::BackgroundShell(shell.into()))
}

/// Serialize a call an MCP server goes on with as a task as a rollout line
/// (`docs/sessions/rollout-records.md`), read back into [`Rollout::tasks`]
/// while it isn't over.
#[must_use]
pub fn mcp_task_line(ticket: &McpTaskTicket, stamp: &str) -> String {
    line(stamp, ItemRecord::McpTask(ticket.clone()))
}

/// Serialize one model request's usage as a rollout line
/// (`docs/sessions/rollout-records.md`). `stamp` is the write-time line stamp.
#[must_use]
pub fn usage_line(record: &RequestUsage, stamp: &str) -> String {
    line(stamp, ItemRecord::Usage(UsageRecord::from(record)))
}

/// The rollout lines for `items` — history from index `first` on — with each
/// request's `usage` line placed where the request finished: right before
/// the first item recorded after it ([`RequestUsage::after`]), or at the end
/// when nothing was recorded after it yet (`docs/sessions/rollout-records.md`). Every
/// line ends with a newline. The recorder's one writer for both of its
/// paths: an append (the items and usage new since its last write) and a
/// rewrite (everything, from `first` 0), so a rewrite re-places each usage
/// line exactly where the append had put it. `usage` is in the order the
/// requests finished, which is the order of their positions.
#[must_use]
pub fn history_lines(
    items: &[HistoryItem],
    first: usize,
    usage: &[RequestUsage],
    stamp: &str,
) -> String {
    let mut text = Vec::new();
    write_history_lines(&mut text, items, first, usage, stamp)
        .expect("writing into memory cannot fail");
    String::from_utf8(text).expect("serde_json writes UTF-8")
}

/// One eighth of the picker's 2 MiB head window. A control character can
/// take six bytes in JSON, and the meta and model need room too.
const LARGE_MESSAGE_BYTES: usize = 256 * 1024;

/// A large paste, including a first `/goal` objective, must remain
/// discoverable even if its JSON line spans the whole head scan. The first
/// user message may arrive after earlier appends of local notices, so each
/// large input carries its own prefix. The scan only takes the first one.
fn large_message_preview(item: &HistoryItem) -> Option<ItemRecord> {
    let HistoryItem::Message(message) = item else {
        return None;
    };
    if !message.role.is_user() || message.text.len() < LARGE_MESSAGE_BYTES {
        return None;
    }
    let text = message.text.trim_start();
    if text.is_empty() {
        return None;
    }
    // Inspect at most the title's input budget plus one character to know
    // whether to close the prefix with an ellipsis.
    let limit = crate::thread_title::TITLE_MESSAGE_MAX_CHARS;
    let prefix = text
        .char_indices()
        .nth(limit + 1)
        .map_or(text, |(end, _)| &text[..end]);
    Some(ItemRecord::MessagePreview {
        text: crate::frontmatter::truncate_chars(prefix, limit),
    })
}

/// [`history_lines`] written straight into `out` as each line is serialized —
/// the recorder's writer, so neither a rewrite of the whole file nor an
/// append builds its text whole first (`docs/performance/memory.md`). The same bytes.
/// Only a failing `out` can fail.
///
/// `items` is anything that lends history items one at a time: a slice of
/// the history, or a fork's original with only its pictured messages
/// changed (`Cow`s, `docs/sessions/fork.md`) — so no copy of the whole
/// history is made to write one that differs in a few messages.
pub fn write_history_lines<I>(
    out: &mut impl io::Write,
    items: I,
    first: usize,
    usage: &[RequestUsage],
    stamp: &str,
) -> io::Result<()>
where
    I: IntoIterator,
    I::Item: std::borrow::Borrow<HistoryItem>,
{
    use std::borrow::Borrow;
    let mut usage = usage.iter().peekable();
    for (offset, item) in items.into_iter().enumerate() {
        while let Some(record) = usage.next_if(|record| record.after <= first + offset) {
            write_line(out, stamp, ItemRecord::Usage(UsageRecord::from(record)))?;
        }
        let item = item.borrow();
        if let Some(preview) = large_message_preview(item) {
            write_line(out, stamp, preview)?;
        }
        write_line(out, stamp, item_record(item))?;
    }
    for record in usage {
        write_line(out, stamp, ItemRecord::Usage(UsageRecord::from(record)))?;
    }
    Ok(())
}

/// The usage a rewrite down to `len` history items keeps
/// (`docs/sessions/rollout-records.md`): every request whose place survives, as it
/// was. Past the cut, the conversation's own requests go with the turns they
/// made, as those turns' own lines do, while a subagent's stay — its request
/// was billed whatever became of the conversation around it, and a retry's
/// withdrawal or an undone submission can cut a place a background agent's
/// request finished at — moved to the end, `len`.
pub fn retain_usage(usage: &mut Vec<RequestUsage>, len: usize) {
    usage.retain_mut(|record| {
        if record.after <= len {
            return true;
        }
        record.after = len;
        record.agent.is_some()
    });
}

/// Everything a resume reads out of a rollout file, gathered in **one pass**
/// over it ([`parse_rollout`], `docs/sessions/resume.md`): the meta line, the history
/// items, the sidecars — the filesystem checkpoints
/// (`docs/sessions/checkpoint.md`), each request's usage where it finished
/// (`docs/sessions/rollout-records.md`), the newest model selection
/// (`docs/sessions/session-model.md`), the newest thread title
/// (`docs/screen/thread-title.md`), the goal (`docs/slash-commands/goal.md`)
/// and the background shells that ended (`docs/tools/background.md`) — and
/// whether the file's last line lost its newline.
#[derive(Debug, PartialEq)]
pub struct Rollout {
    /// The file's first parseable `session_meta` record (codex: the file's
    /// own meta is line 1, but the reader doesn't insist).
    pub meta: SessionMeta,
    /// The history items, in file order — [`parse_session`]'s.
    pub items: Vec<HistoryItem>,
    /// The checkpoints, in file order — [`parse_checkpoints`]'.
    pub checkpoints: Vec<Checkpoint>,
    /// Each request's usage, placed after the items ahead of it in the file
    /// — [`parse_usage`]'s.
    pub usage: Vec<RequestUsage>,
    /// The newest `model` record — [`parse_model`]'s.
    pub model: Option<ModelSelection>,
    /// The newest `thread_title` record — [`parse_thread_title`]'s.
    pub title: Option<String>,
    /// How far from the file's end that newest `thread_title` line starts,
    /// in bytes: the line and everything after it; 0 with no title. The
    /// recorder keeps it within [`TITLE_REACH`], and takes this over from
    /// the file it adopts (`docs/screen/thread-title.md`).
    pub title_reach: u64,
    /// The last valid `goal` after the most recent `goal_cleared` record.
    pub goal: Option<Goal>,
    /// The background shells that ended in the conversation, in file order:
    /// the newest, as many as the ↓ manager lists
    /// ([`App::finished_shells`](crate::app::App::finished_shells)).
    pub shells: Vec<BackgroundShell>,
    /// The tasks MCP servers go on with for the conversation, as far as the
    /// file knows: those it has no end of, in file order, and no more than
    /// of the shells, since each is asked after on a thread of its own.
    pub tasks: Vec<McpTaskTicket>,
    /// The file's last line lost its newline (a torn write): the recorder
    /// terminates it before its first append, rather than gluing the next
    /// item onto it.
    pub torn: bool,
}

/// A rollout's records as one pass over it gathers them: a [`Rollout`] that
/// may lack its meta line — which the four readers of a whole text answer
/// without.
#[derive(Default)]
struct Records {
    meta: Option<SessionMeta>,
    items: Vec<HistoryItem>,
    checkpoints: Vec<Checkpoint>,
    usage: Vec<RequestUsage>,
    model: Option<ModelSelection>,
    title: Option<String>,
    goal: Option<Goal>,
    shells: VecDeque<BackgroundShell>,
    tasks: VecDeque<McpTaskTicket>,
    /// Where the newest `thread_title` line starts, in bytes from the
    /// start of the read.
    title_start: Option<u64>,
    /// How many bytes the read held.
    len: u64,
    torn: bool,
}

impl Records {
    /// Read `reader` to its end a line at a time into one reused buffer, so
    /// a load holds the history it builds and one line of the file — never
    /// the whole file, and never a second history (`docs/performance/memory.md`). Every
    /// line goes through the one parse each reader always shared, a blank,
    /// malformed or unknown one skipped (codex's forward-compatible reader).
    /// A line that isn't UTF-8 fails the read with the error reading the
    /// file whole into a string gave: no UTF-8 sequence spans a newline byte,
    /// so the lines are UTF-8 exactly when the file is.
    fn read(mut reader: impl BufRead) -> io::Result<Self> {
        let mut records = Self::default();
        let mut line = String::new();
        loop {
            line.clear();
            let start = records.len;
            let read = reader.read_line(&mut line)?;
            if read == 0 {
                return Ok(records);
            }
            records.len += read as u64;
            records.torn = !line.ends_with('\n');
            match parse_line(&line) {
                // The first meta wins (codex: the file's own meta is line 1).
                Some(ItemRecord::SessionMeta(meta)) => {
                    records.meta.get_or_insert(meta);
                }
                Some(ItemRecord::Checkpoint(checkpoint)) => records.checkpoints.push(Checkpoint {
                    after: checkpoint.after,
                    commit: checkpoint.commit,
                }),
                // Placed after the items ahead of it: the file's order is the
                // record of where the request finished.
                Some(ItemRecord::Usage(usage)) => {
                    let after = records.items.len();
                    records.usage.push(usage.into_request(after));
                }
                // The newest wins: a pick, a Ctrl+T cycle or the probe's
                // answer appends a record rather than rewriting one.
                Some(ItemRecord::Model(selection)) => records.model = Some(selection),
                // The newest wins too: a changed title appends a record —
                // and where it starts is how far the listing must read back
                // to find it (docs/screen/thread-title.md).
                Some(ItemRecord::ThreadTitle(record)) => {
                    records.title = Some(record.title);
                    records.title_start = Some(start);
                }
                Some(ItemRecord::Goal(goal)) if goal.is_valid() => records.goal = Some(goal),
                Some(ItemRecord::GoalCleared) => records.goal = None,
                // Every shell that ended has a line, and only so many are
                // listed: the oldest give way as the file is read.
                Some(ItemRecord::BackgroundShell(shell)) => {
                    if records.shells.len() == BG_FINISHED_MAX {
                        records.shells.pop_front();
                    }
                    let shell = shell.into_shell();
                    records.tasks.retain(|task| task.id != shell.id);
                    records.shells.push_back(shell);
                }
                Some(ItemRecord::McpTask(ticket)) => {
                    if records.tasks.len() == BG_FINISHED_MAX {
                        records.tasks.pop_front();
                    }
                    records.tasks.push_back(ticket);
                }
                Some(record) => push_history_item(&mut records.items, record),
                None => {} // malformed or unknown-type line: skip, don't fail
            }
        }
    }

    /// The records of a whole text: reading a string cannot fail.
    fn of(text: &str) -> Self {
        Self::read(text.as_bytes()).expect("a string is UTF-8, and reading one cannot fail")
    }

    /// How far from the end of the read its newest `thread_title` line
    /// starts ([`Rollout::title_reach`]); 0 with no title.
    fn title_reach(&self) -> u64 {
        self.title_start.map_or(0, |start| self.len - start)
    }
}

/// Read a rollout file back in **one pass**: its meta, history items,
/// checkpoints, usage, model selection, title, goal, finished background
/// shells, MCP servers' tasks and torn tail (`docs/sessions/resume.md`,
/// `docs/performance/memory.md`) — what the `/resume` picker's load and
/// `--resume` / `--continue` hand the conversation and the recorder. `reader`
/// is read a line at a time, so the file is never held whole. `Ok(None)` when
/// no valid `session_meta` line exists (an empty or foreign file); `Err` when
/// reading fails or a line isn't UTF-8, exactly where reading the file into a
/// string failed.
pub fn parse_rollout(reader: impl BufRead) -> io::Result<Option<Rollout>> {
    let records = Records::read(reader)?;
    let title_reach = records.title_reach();
    let Records {
        meta,
        items,
        checkpoints,
        usage,
        model,
        title,
        goal,
        shells,
        tasks,
        torn,
        ..
    } = records;
    Ok(meta.map(|meta| Rollout {
        meta,
        items,
        checkpoints,
        usage,
        model,
        title,
        title_reach,
        goal,
        shells: shells.into(),
        tasks: tasks.into(),
        torn,
    }))
}

/// Extract the [`Checkpoint`]s recorded in a rollout's text, in file order —
/// the code-reset side channel a resume reads alongside the transcript
/// ([`Rollout::checkpoints`], read here from a whole text, meta line or not).
/// Malformed and non-checkpoint lines are skipped; an empty vec means the
/// session recorded no checkpoints (an older rollout, or a run with the
/// feature disabled), in which case a resume leaves the code untouched.
#[must_use]
pub fn parse_checkpoints(text: &str) -> Vec<Checkpoint> {
    Records::of(text).checkpoints
}

/// Parse a rollout's text back into its meta + history items, in file order
/// ([`parse_rollout`] over a whole text). Malformed lines, unknown record
/// types, and unknown roles are **skipped** (codex's forward-compatible
/// reader); `None` when no valid `session_meta` line exists (an empty or
/// foreign file). Items are collected whether they precede or follow the meta
/// line — in practice the meta is line 1, but the reader doesn't insist.
#[must_use]
pub fn parse_session(text: &str) -> Option<(SessionMeta, Vec<HistoryItem>)> {
    let Records { meta, items, .. } = Records::of(text);
    meta.map(|meta| (meta, items))
}

/// The usage of each model request a rollout recorded, in file order, each
/// placed after the history items that precede it in the file
/// (`docs/sessions/rollout-records.md`) — what a resume hands the recorder
/// ([`Rollout::usage`], read here from a whole text), so a later rewrite
/// keeps every `usage` line where it was. Positions count exactly the items
/// the same pass yields: a malformed line, an unknown record type, a message
/// in a role this build doesn't know and every sidecar move none. Empty for
/// a file with no usage lines (one recorded on the dummy, or by a build from
/// before them).
#[must_use]
pub fn parse_usage(text: &str) -> Vec<RequestUsage> {
    Records::of(text).usage
}

/// One rollout line's record, or `None` for a blank, malformed or
/// unknown-type line — which every reader skips (codex's forward-compatible
/// reader).
fn parse_line(line: &str) -> Option<ItemRecord> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    serde_json::from_str::<LineRecord>(line)
        .ok()
        .map(|record| record.item)
}

/// The `/resume` listing's read of a rollout's head (`docs/sessions/resume.md`): the
/// meta line and the first-user-message preview ([`preview_of`]'s) within
/// `max_lines` lines and `cap` bytes of `reader` — `None` unless both are
/// there, codex's eligibility. The head is read a line at a time as it always
/// was: a line the ceiling cuts fails to parse and is skipped, and the scan
/// stops at the first line that isn't UTF-8. But only a record that can
/// still answer is parsed — a line whose type a cheap peek reads as any
/// other (a tool's output, a thought, a sidecar) is stepped over without
/// building it — and the scan returns the moment it has both, so the usual
/// head (the meta, the model, the first message or its bounded preview) is
/// all it reads of a file.
#[must_use]
pub fn scan_head(
    reader: impl BufRead,
    max_lines: usize,
    cap: u64,
) -> Option<(SessionMeta, String)> {
    let mut reader = reader.take(cap);
    let mut line = String::new();
    let mut meta = None;
    let mut preview = None;
    for _ in 0..max_lines {
        line.clear();
        match reader.read_line(&mut line) {
            // The end, the ceiling, or a line that isn't UTF-8.
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // A record of a known type that can no longer change the answer —
        // the first meta and the first preview win — is not built at all.
        if let Some(kind) = record_kind(line.trim()) {
            let wanted = match kind.as_str() {
                "session_meta" => meta.is_none(),
                "message" | "message_preview" => preview.is_none(),
                _ => false,
            };
            if !wanted {
                continue;
            }
        }
        match parse_line(&line) {
            Some(ItemRecord::SessionMeta(parsed)) => {
                meta.get_or_insert(parsed);
            }
            Some(ItemRecord::Message(message)) if preview.is_none() => {
                preview =
                    role_from(&message.role).and_then(|role| message_preview(role, &message.text));
            }
            Some(ItemRecord::MessagePreview { text }) if preview.is_none() => {
                preview = message_preview(Role::User, &text);
            }
            _ => {}
        }
        if meta.is_some() && preview.is_some() {
            break;
        }
    }
    Some((meta?, preview?))
}

/// One line of a session's latest messages, as the expanded `/resume` row
/// shows them (`docs/sessions/resume.md`): who wrote it, and its words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcerptLine {
    /// [`Role::User`] or [`Role::Assistant`].
    pub role: Role,
    /// The line, its whitespace runs flattened to single spaces.
    pub text: String,
    /// Whether the line opens its message — the rest of a message continue
    /// it, so the row bullets only where one begins, as the transcript does.
    pub first: bool,
}

/// The newest `limit` non-blank lines of the user's and the assistant's
/// messages in `reader` — a rollout, or its tail — oldest first: the expanded
/// `/resume` row's look at where a conversation left off
/// (`docs/sessions/resume.md`). A message the assistant sent from the middle
/// of a turn is one of its own, though the file has it as a call
/// (`docs/llm/persistent-mode.md` *Telling the user*). Read a line at a time,
/// keeping only the newest `limit`; any other record is stepped over without
/// being built ([`scan_head`]'s peek), and so is a line that isn't UTF-8.
/// `mid_file` says the reader starts inside the file: everything up to its
/// first newline is a fragment, never a record.
///
/// # Errors
///
/// Whatever reading `reader` fails with.
pub fn recent_lines(
    mut reader: impl BufRead,
    mid_file: bool,
    limit: usize,
) -> io::Result<Vec<ExcerptLine>> {
    if mid_file {
        reader.skip_until(b'\n')?;
    }
    let mut kept = std::collections::VecDeque::with_capacity(limit + 1);
    let mut items = Vec::new();
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        if reader.read_until(b'\n', &mut bytes)? == 0 {
            break;
        }
        let Ok(line) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let may_say = match record_kind(line.trim()).as_deref() {
            None | Some("message") => true,
            Some("tool") => line.contains(SEND_MESSAGE_TOOL_DISPLAY),
            Some(_) => false,
        };
        let Some(record) = may_say.then(|| parse_line(line)).flatten() else {
            continue;
        };
        items.clear();
        push_history_item(&mut items, record);
        let (role, text) = match items.first() {
            Some(HistoryItem::Message(message)) if message.role.is_user() => {
                (Role::User, message.text.as_str())
            }
            Some(HistoryItem::Message(message)) if message.role == Role::Assistant => {
                (Role::Assistant, message.text.as_str())
            }
            Some(HistoryItem::Tool(call)) => match call.sent_message() {
                Some(text) => (Role::Assistant, text),
                None => continue,
            },
            _ => continue,
        };
        // Only this message's own newest lines can still be among the
        // newest overall, so a long one is never split whole.
        let lines = text.lines().filter(|text| !text.trim().is_empty());
        let newest = lines.clone().count().saturating_sub(limit);
        for (index, text) in lines.enumerate().skip(newest) {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let first = index == 0;
            kept.push_back(ExcerptLine { role, text, first });
            if kept.len() > limit {
                kept.pop_front();
            }
        }
    }
    Ok(kept.into())
}

/// How far from a rollout's end, in bytes, its newest `thread_title` line
/// may start: the recorder writes the title again before more than this
/// lies between that line's start and the end ([`Rollout::title_reach`]),
/// so the `/resume` listing finds a conversation's name in this much of its
/// tail ([`newest_title`], `docs/screen/thread-title.md`).
pub const TITLE_REACH: u64 = 32 * 1024;

/// The newest thread title in `tail` — a rollout's last [`TITLE_REACH`]
/// bytes, or the whole of a short one — cleaned as a resumed title is
/// ([`crate::thread_title::clean_title`]): the name the `/resume` picker
/// lists the conversation under (`docs/screen/thread-title.md`). `None`
/// when the tail holds no `thread_title` record, or its newest one cleans
/// to nothing. Lines are read newest first, and only one naming
/// `"thread_title"` is parsed at all, until one parses as the record: the
/// tool output around it is searched, never tokenized. A line that isn't
/// UTF-8 is stepped over. `mid_file` says the tail starts inside the file:
/// everything up to its first newline is a fragment, never a record.
#[must_use]
pub fn newest_title(tail: &[u8], mid_file: bool) -> Option<String> {
    let whole = if mid_file {
        let start = tail.iter().position(|&byte| byte == b'\n')? + 1;
        &tail[start..]
    } else {
        tail
    };
    whole
        .rsplit(|&byte| byte == b'\n')
        .filter_map(|line| std::str::from_utf8(line).ok())
        .filter(|line| line.contains("\"thread_title\""))
        .find_map(|line| match parse_line(line) {
            Some(ItemRecord::ThreadTitle(record)) => Some(record.title),
            _ => None,
        })
        .and_then(|title| crate::thread_title::clean_title(&title))
}

/// A rollout line's record type, read without building its payload: the
/// object's `type` when the line is an object naming one, once, as a string
/// — `None` for anything else (not an object, no `type`, a `type` repeated
/// or given otherwise), which a caller must parse whole to know.
fn record_kind(line: &str) -> Option<String> {
    serde_json::from_str::<KindPeek>(line).ok()?.0
}

/// [`record_kind`]'s reading of a line: each key compared where it lies,
/// every value but the `type` stepped over unread.
struct KindPeek(Option<String>);

impl<'de> Deserialize<'de> for KindPeek {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Peek;
        impl<'de> Visitor<'de> for Peek {
            type Value = KindPeek;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a rollout record")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<KindPeek, A::Error> {
                let mut kind = None;
                while let Some(KeyIsType(is_type)) = map.next_key()? {
                    if !is_type {
                        map.next_value::<IgnoredAny>()?;
                    } else if kind.is_some() {
                        return Err(de::Error::duplicate_field("type"));
                    } else {
                        kind = Some(map.next_value::<String>()?);
                    }
                }
                Ok(KindPeek(kind))
            }
        }
        deserializer.deserialize_map(Peek)
    }
}

/// An object key, read only for whether it is `type`.
struct KeyIsType(bool);

impl<'de> Deserialize<'de> for KeyIsType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Key;
        impl Visitor<'_> for Key {
            type Value = KeyIsType;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a key")
            }

            fn visit_str<E: de::Error>(self, key: &str) -> Result<KeyIsType, E> {
                Ok(KeyIsType(key == "type"))
            }
        }
        deserializer.deserialize_str(Key)
    }
}

/// Push the history item `record` is onto `items` — nothing for a record that
/// is none: the meta, a sidecar, a message in a role this build doesn't know.
/// The one conversion of the one pass ([`Records::read`]), so a usage line's
/// position can never count differently from the history it sits in.
fn push_history_item(items: &mut Vec<HistoryItem>, record: ItemRecord) {
    match record {
        ItemRecord::Message(message) => {
            if let Some(role) = role_from(&message.role) {
                let role = if role == Role::User && message.goal {
                    Role::UserGoal
                } else {
                    role
                };
                items.push(HistoryItem::Message(Message {
                    role,
                    text: message.text,
                    timestamp: message.timestamp,
                    images: message.images.into_iter().map(PathBuf::from).collect(),
                    queued: message.queued,
                    answering: message.answering,
                }));
            }
        }
        ItemRecord::Tool(tool) => items.push(HistoryItem::Tool(ToolCall {
            name: tool.name,
            args: tool.args,
            status: if tool.backgrounded {
                ToolStatus::Backgrounded
            } else if tool.ok {
                ToolStatus::Ok
            } else {
                ToolStatus::Failed
            },
            output: tool.output,
            timestamp: tool.timestamp,
            shell: tool.shell,
            truncated: tool.truncated,
            context_output: tool.context_output,
            arguments: tool.arguments,
            approval_note: tool.approval_note,
            batch: tool.batch,
            call_id: tool.call_id,
            position: tool.position,
            run: crate::stream::ToolRun {
                exit_code: tool.exit_code,
                duration_ms: tool.duration_ms,
                error_kind: tool
                    .error_kind
                    .as_deref()
                    .and_then(crate::stream::ToolErrorKind::from_wire),
                started_by_user: tool.started_by_user,
            },
            via_toolcall: tool.via_toolcall,
        })),
        ItemRecord::Summary(summary) => items.push(HistoryItem::Summary(TurnSummary {
            verb: done_verb(&summary.verb),
            secs: summary.secs,
            timestamp: summary.timestamp,
            // Not persisted: a resumed session's shells are gone, so the
            // suffix must not claim they still run (docs/tools/background.md).
            shells: 0,
            mcp_tasks: 0,
            tokens: summary.tokens,
            estimated: summary.estimated,
            cached: summary.cached,
            cache_write: summary.cache_write,
            finished_at: summary.finished_at,
        })),
        ItemRecord::Background(notice) => {
            items.push(HistoryItem::Background(crate::app::BackgroundNotice {
                kind: recorded_kind(notice.mcp_task),
                stopper: notice.stopper(),
                description: notice.description,
                id: notice.id,
                code: notice.code,
                output_tail: notice.output_tail,
                note: notice.note,
                answers: notice.answers,
                origin: notice.origin,
                waiting: notice.waiting,
                timestamp: notice.timestamp,
            }));
        }
        ItemRecord::AgentGroup(group) => {
            items.push(HistoryItem::AgentGroup(AgentGroup {
                background: group.background,
                agents: group
                    .agents
                    .into_iter()
                    .map(|entry| AgentGroupEntry {
                        id: entry.id,
                        description: entry.description,
                        agent_type: entry.agent_type,
                        prompt: entry.prompt,
                        status: agent_status_from(&entry.status),
                        tool_uses: entry.tool_uses,
                        tokens: entry.tokens,
                        secs: entry.secs,
                        result: entry.result,
                        tool_headers: entry.tool_headers,
                        output: entry.output,
                        call_id: entry.call_id,
                        arguments: entry.arguments,
                        position: entry.position,
                    })
                    .collect(),
                timestamp: group.timestamp,
                batch: group.batch,
            }));
        }
        ItemRecord::AgentNotice(notice) => {
            items.push(HistoryItem::AgentNotice(AgentNotice {
                id: notice.id,
                description: notice.description,
                status: agent_status_from(&notice.status),
                secs: notice.secs,
                result: notice.result,
                timestamp: notice.timestamp,
                user_messages: notice.user_messages,
                resumed: notice.resumed,
            }));
        }
        ItemRecord::HookNote(note) | ItemRecord::HookReport(note) => {
            items.push(HistoryItem::HookNote(crate::app::HookNote {
                label: note.label,
                text: note.text,
                report: note.report.map(crate::hooks::HookReport::from),
                timestamp: note.timestamp,
            }));
        }
        ItemRecord::Compaction(compaction) => {
            items.push(HistoryItem::Compaction(crate::app::Compaction {
                summary: compaction.summary,
                timestamp: compaction.timestamp,
                before: compaction.before,
                after: compaction.after,
                auto: compaction.auto,
                secs: compaction.secs,
                kept: usize::try_from(compaction.kept).unwrap_or(usize::MAX),
                background: compaction.background,
            }));
        }
        ItemRecord::Reasoning(reasoning) => {
            items.push(HistoryItem::Reasoning(crate::app::Reasoning {
                text: reasoning.text,
                secs: reasoning.secs,
                tokens: reasoning.tokens,
                timestamp: reasoning.timestamp,
            }));
        }
        ItemRecord::Recap(recap) => {
            items.push(HistoryItem::Recap(crate::recap::Recap {
                summary: recap.summary,
                next_action: recap.next_action,
                timestamp: recap.timestamp,
                secs: recap.secs,
            }));
        }
        ItemRecord::TaskCall(record) => {
            let tasks: Vec<crate::tasks::Task> = record
                .tasks
                .into_iter()
                .map(|task| crate::tasks::Task {
                    id: task.id,
                    subject: task.subject,
                    description: task.description,
                    active_form: task.active_form,
                    // An unknown status name reads as pending — the
                    // conservative open state.
                    status: crate::tasks::TaskStatus::from_wire(&task.status).unwrap_or_default(),
                    blocked_by: task.blocked_by,
                })
                .collect();
            items.push(HistoryItem::TaskCall(crate::app::TaskCallRecord {
                name: record.name,
                args: record.args,
                arguments: record.arguments,
                output: record.output,
                ok: record.ok,
                timestamp: record.timestamp,
                tasks: crate::tasks::TaskStore::from_parts(tasks, record.next_id),
                call_id: record.call_id,
                batch: record.batch,
                position: record.position,
            }));
        }
        // Checkpoints ride the same file but aren't transcript items —
        // `parse_checkpoints` reads them for the code reset. Skip here so
        // the loaded history matches what the user actually said. The
        // session's model record is the same kind of sidecar
        // (`parse_model`, docs/sessions/session-model.md), and so are a request's usage
        // (`parse_usage`, docs/sessions/rollout-records.md), the thread title
        // (`parse_thread_title`, docs/screen/thread-title.md), the goal
        // (docs/slash-commands/goal.md) and the finished background shells
        // (docs/tools/background.md). The meta is the caller's.
        ItemRecord::SessionMeta(_)
        | ItemRecord::Checkpoint(_)
        | ItemRecord::Model(_)
        | ItemRecord::Usage(_)
        | ItemRecord::ThreadTitle(_)
        | ItemRecord::Goal(_)
        | ItemRecord::GoalCleared
        | ItemRecord::BackgroundShell(_)
        | ItemRecord::McpTask(_)
        | ItemRecord::MessagePreview { .. } => {}
    }
}

/// The picker preview: the first user input in `items` — a user
/// message, or a [`Role::Shell`] header shown as `! {command}` (our `!` cells
/// are user input too; see `docs/sessions/resume.md`'s divergences) — with all
/// whitespace runs flattened to single spaces so a multiline message stays one
/// row. A whitespace-only message (a pasted blank can reach the record) is
/// skipped rather than claiming the preview as an empty — and unsearchable —
/// string. `None` when the session has no non-blank user input (such files
/// never list).
#[must_use]
pub fn preview_of(items: &[HistoryItem]) -> Option<String> {
    items.iter().find_map(|item| match item {
        HistoryItem::Message(message) => message_preview(message.role, &message.text),
        _ => None,
    })
}

/// The preview one message gives the picker ([`preview_of`], [`scan_head`]):
/// its text, every whitespace run flattened to one space, behind `! ` for a
/// shell header — `None` for a blank message (keep hunting for a real one) or
/// a role that isn't user input. Built at its exact size in one pass over the
/// words, so a large pasted first message is not first split into a list of
/// them.
fn message_preview(role: Role, text: &str) -> Option<String> {
    let prefix = match role {
        Role::User | Role::UserGoal => "",
        Role::Shell => "! ",
        Role::Assistant | Role::Error | Role::System | Role::Local => return None,
    };
    let words = text.split_whitespace();
    // Each word and the space after it, less the last one's: nothing at all
    // for a text with no words.
    let len = words.clone().map(|word| word.len() + 1).sum::<usize>();
    let len = len.checked_sub(1)?;
    let mut flat = String::with_capacity(prefix.len() + len);
    flat.push_str(prefix);
    for (index, word) in words.enumerate() {
        if index > 0 {
            flat.push(' ');
        }
        flat.push_str(word);
    }
    Some(flat)
}

/// Humanize how long ago something happened — codex's single-unit
/// `format_relative_time`: `now`, `{N}s ago`, `{N}m ago`, `{N}h ago`,
/// `{N}d ago` (integer division at each step).
#[must_use]
pub fn relative_age(secs: u64) -> String {
    if secs == 0 {
        return "now".to_string();
    }
    if secs < 60 {
        return format!("{secs}s ago");
    }
    let minutes = secs / 60;
    if minutes < 60 {
        return format!("{minutes}m ago");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours}h ago");
    }
    format!("{}d ago", hours / 24)
}

/// [`relative_age`]'s buckets spelled out — `just now`, `1 second ago`,
/// `5 minutes ago`, `2 days ago` — for the expanded `/resume` row, which has
/// the room (`docs/sessions/resume.md`).
#[must_use]
pub fn relative_age_long(secs: u64) -> String {
    let (count, unit) = match secs {
        0 => return "just now".to_string(),
        1..60 => (secs, "second"),
        60..3_600 => (secs / 60, "minute"),
        3_600..86_400 => (secs / 3_600, "hour"),
        _ => (secs / 86_400, "day"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

/// The `{id}` segment of a rollout file name — the inverse of
/// [`rollout_rel_path`]'s `rollout-YYYY-MM-DDThh-mm-ss-{id}.jsonl` shape,
/// which makes the recorder's session ids *addressable*: `--resume {id}`
/// finds its file by matching this against the arg (`docs/cli/cli.md`). `None`
/// for a name that isn't a rollout file or whose stamp doesn't have the
/// recorded shape (checked position-by-position, so a stray
/// `rollout-notes.jsonl` can't yield a garbage id); ids may themselves
/// contain `-` (nanos-pid hex), which is why the parse is fixed-width from
/// the left, never a split from the right.
#[must_use]
pub fn rollout_file_id(file_name: &str) -> Option<&str> {
    let rest = file_name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    // `YYYY-MM-DDThh-mm-ss` is exactly 19 bytes; the joining `-` is byte 19.
    // `str::get` also rejects a non-boundary slice, so multibyte junk in the
    // stamp position falls out as `None` rather than panicking.
    let stamp = rest.get(..19)?;
    let id = rest.get(20..)?;
    let stamp_ok = stamp.bytes().enumerate().all(|(i, b)| match i {
        4 | 7 | 13 | 16 => b == b'-',
        10 => b == b'T',
        _ => b.is_ascii_digit(),
    });
    (stamp_ok && rest.as_bytes()[19] == b'-' && !id.is_empty()).then_some(id)
}

/// The `YYYY/MM/DD` folder, relative to the sessions root, that the recorder
/// files a rollout of this name in ([`rollout_rel_path`]): the date in its
/// stamp. Where `/resume` puts an archived session back
/// (`docs/sessions/resume.md`); `None` for a name [`rollout_file_id`] rejects.
#[must_use]
pub fn rollout_day_dir(file_name: &str) -> Option<PathBuf> {
    rollout_file_id(file_name)?;
    // The stamp's shape is checked, so its date fields are ASCII digits.
    let stamp = file_name.strip_prefix("rollout-")?;
    let (year, month, day) = (stamp.get(..4)?, stamp.get(5..7)?, stamp.get(8..10)?);
    Some(PathBuf::from(year).join(month).join(day))
}

/// The newest-updated session recorded in `cwd` — the `--continue` pick
/// (`docs/cli/cli.md`): smallest `updated_secs` (ages are seconds-*ago*, frozen
/// at scan time) among the rows whose recorded cwd matches verbatim — the
/// picker's `Cwd`-filter rule, both sides the recorder's `Path::display`
/// formatting. `None` when no session was recorded here.
#[must_use]
pub fn latest_for_cwd<'a>(sessions: &'a [SessionSummary], cwd: &str) -> Option<&'a Path> {
    sessions
        .iter()
        .filter(|session| session.cwd == cwd)
        .min_by_key(|session| session.updated_secs)
        .map(|session| session.path.as_path())
}

/// The rollout file's path relative to the sessions root:
/// `YYYY/MM/DD/rollout-YYYY-MM-DDThh-mm-ss-{id}.jsonl` — codex's layout, with
/// `-` for `:` in the time so the name stays filesystem-safe. `date`/`time`
/// come from the boundary's clock (local time, like codex).
#[must_use]
pub fn rollout_rel_path(date: (i32, u32, u32), time: (u32, u32, u32), id: &str) -> PathBuf {
    let (year, month, day) = date;
    let (hour, minute, second) = time;
    PathBuf::from(format!("{year:04}"))
        .join(format!("{month:02}"))
        .join(format!("{day:02}"))
        .join(format!(
            "rollout-{year:04}-{month:02}-{day:02}T{hour:02}-{minute:02}-{second:02}-{id}.jsonl"
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::llm::{ModelSelection, ThinkingSettings};

    fn meta() -> SessionMeta {
        SessionMeta {
            id: "abc123".into(),
            timestamp: "2026-07-06T10:00:00.000Z".into(),
            cwd: "/home/user/repo".into(),
            model: "dummy_model_name".into(),
            originator: "alter-zero".into(),
            version: "0.1.0".into(),
            forked_from: None,
            git: None,
        }
    }

    fn message(role: Role, text: &str) -> HistoryItem {
        HistoryItem::Message(Message {
            role,
            text: text.into(),
            timestamp: "03:20 PM".into(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        })
    }

    // ===== the line format (docs/sessions/resume.md) =====

    #[test]
    fn meta_line_is_a_tagged_session_meta_json_line() {
        let line = meta_line(&meta(), "2026-07-06T10:00:00.000Z");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "session_meta");
        assert_eq!(value["timestamp"], "2026-07-06T10:00:00.000Z");
        assert_eq!(value["payload"]["id"], "abc123");
        assert_eq!(value["payload"]["cwd"], "/home/user/repo");
        assert_eq!(value["payload"]["model"], "dummy_model_name");
        // One line of JSONL: no embedded newline.
        assert!(!line.contains('\n'));
    }

    #[test]
    fn a_forks_meta_names_the_conversation_it_was_copied_from() {
        // docs/sessions/fork.md: a fork's file says which conversation it is
        // a copy of (codex's `forked_from_id`), so two files that open on the
        // same history are told apart and the original can be found.
        let fork = SessionMeta {
            id: "def456".into(),
            forked_from: Some("abc123".into()),
            ..meta()
        };
        let line = meta_line(&fork, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["payload"]["forked_from"], "abc123");
        let Some(ItemRecord::SessionMeta(parsed)) = parse_line(&line) else {
            panic!("a meta line parses back: {line}");
        };
        assert_eq!(parsed, fork);
    }

    #[test]
    fn a_conversation_no_fork_made_carries_no_forked_from() {
        // Omitted when absent, so every other file is byte-for-byte what it
        // was, and an older build's meta line reads as no fork
        // (docs/sessions/rollout-records.md).
        let line = meta_line(&meta(), "t");
        assert!(!line.contains("forked_from"), "{line}");
        let Some(ItemRecord::SessionMeta(parsed)) = parse_line(&line) else {
            panic!("a meta line parses back: {line}");
        };
        assert_eq!(parsed.forked_from, None);
    }

    #[test]
    fn a_meta_line_records_the_git_checkout_the_session_began_in() {
        // The picker shows each conversation's branch and can keep to one
        // repository (docs/sessions/resume.md): both are read where the
        // session began, so the file says them, whatever the checkout does
        // afterwards.
        let recorded = SessionMeta {
            git: Some(SessionGit {
                branch: Some("feature/picker".into()),
                repo: Some("/home/user/repo/.git".into()),
            }),
            ..meta()
        };
        let line = meta_line(&recorded, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["payload"]["git"]["branch"], "feature/picker");
        assert_eq!(value["payload"]["git"]["repo"], "/home/user/repo/.git");
        let Some(ItemRecord::SessionMeta(parsed)) = parse_line(&line) else {
            panic!("a meta line parses back: {line}");
        };
        assert_eq!(parsed, recorded);
    }

    #[test]
    fn a_detached_checkout_records_its_repository_without_a_branch() {
        let detached = SessionMeta {
            git: Some(SessionGit {
                branch: None,
                repo: Some("/home/user/repo/.git".into()),
            }),
            ..meta()
        };
        let line = meta_line(&detached, "t");
        assert!(!line.contains("branch"), "{line}");
        let Some(ItemRecord::SessionMeta(parsed)) = parse_line(&line) else {
            panic!("a meta line parses back: {line}");
        };
        assert_eq!(parsed, detached);
    }

    #[test]
    fn a_session_outside_git_and_an_older_meta_line_carry_no_git_record() {
        // Omitted when absent, so a file recorded outside a checkout reads as
        // it always did, and so does a meta line from before the field.
        let line = meta_line(&meta(), "t");
        assert!(!line.contains("\"git\""), "{line}");
        let older = r#"{"timestamp":"t","type":"session_meta","payload":{"id":"abc123","timestamp":"t","cwd":"/w","model":"m","originator":"alter-zero","version":"0.22.0"}}"#;
        let Some(ItemRecord::SessionMeta(parsed)) = parse_line(older) else {
            panic!("an older meta line still parses");
        };
        assert_eq!(parsed.git, None);
    }

    #[test]
    fn message_line_records_role_text_and_stamp() {
        let line = item_line(&message(Role::User, "hello there"), "t1");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "message");
        assert_eq!(value["timestamp"], "t1");
        assert_eq!(value["payload"]["role"], "user");
        assert_eq!(value["payload"]["text"], "hello there");
        assert_eq!(value["payload"]["timestamp"], "03:20 PM");
    }

    #[test]
    fn goal_cell_preserves_user_text_and_images_across_a_rollout() {
        let raw = r#"{"timestamp":"t","type":"message","payload":{"role":"user","text":"Review [Image #1]","timestamp":"03:20 PM","images":["shot.png"],"goal":true}}"#;
        let file = format!("{}\n{raw}\n", meta_line(&meta(), "t"));
        let (_, items) = parse_session(&file).unwrap();
        let encoded = item_line(&items[0], "t");
        assert!(encoded.contains(r#""goal":true"#), "{encoded}");
        assert!(encoded.contains(r#""role":"user""#));
        assert_eq!(preview_of(&items).as_deref(), Some("Review [Image #1]"));
        assert_eq!(recent(file.as_bytes(), false, 10)[0].0, Role::User);
        let messages = crate::context::context_messages(&items);
        assert_eq!(messages.len(), 1);
        assert!(
            messages[0]
                .text
                .contains(r#"User set the goal: "Review [Image #1: shot.png]""#)
        );
        assert_eq!(messages[0].images, [PathBuf::from("shot.png")]);
        assert_eq!(crate::ui::item_image_paths(&items[0]), ["shot.png"]);
        let HistoryItem::Message(m) = &items[0] else {
            panic!("lost goal message")
        };
        assert_eq!(
            crate::ui::message_lines(m.role, &m.text, 80)[0].to_string(),
            "● Goal set"
        );
    }

    #[test]
    fn local_goal_notices_round_trip_without_becoming_session_previews() {
        let raw = r#"{"timestamp":"t","type":"message","payload":{"role":"local","text":"Goal paused","timestamp":"03:20 PM"}}"#;
        let file = format!("{}\n{raw}\n", meta_line(&meta(), "t"));
        let (_, items) = parse_session(&file).expect("parses");
        assert_eq!(items.len(), 1, "the local notice belongs to the transcript");
        assert_eq!(item_line(&items[0], "t"), raw);
        assert_eq!(preview_of(&items), None);
        assert!(scan_head(file.as_bytes(), 10, 1024).is_none());
        assert!(recent(file.as_bytes(), false, 10).is_empty());
    }

    #[test]
    fn user_message_images_round_trip() {
        // The Ctrl+V attachment paths ride the message record so a /resume
        // restores them for the conversation context (docs/context/context.md).
        let item = HistoryItem::Message(Message {
            role: Role::User,
            text: "[Image #1] what is this?".into(),
            timestamp: "03:20 PM".into(),
            images: vec![PathBuf::from("/tmp/alter-zero-clipboard-a.png")],
            queued: false,
            answering: Vec::new(),
        });
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item]);
    }

    #[test]
    fn a_message_sent_while_a_turn_ran_round_trips() {
        // A resumed session still must not read it as an answer to the reply
        // it follows, and has only its word for what it does answer
        // (docs/tools/permissions.md).
        let message = |queued: bool, answering: &[&str]| {
            HistoryItem::Message(Message {
                role: Role::User,
                text: "then push".into(),
                timestamp: "03:20 PM".into(),
                images: Vec::new(),
                queued,
                answering: answering.iter().map(ToString::to_string).collect(),
            })
        };
        let items = [
            message(true, &["Push now?", "Nothing heard."]),
            message(true, &[]),
            message(false, &[]),
        ];
        let (_, parsed) = parse_session(&file_of(&items)).expect("parses");
        assert_eq!(parsed, items);
        let [answer, queued, ordinary] = items.map(|item| item_line(&item, "t"));
        assert!(
            answer.contains(r#""queued":true,"answering":["Push now?","Nothing heard."]"#),
            "{answer}"
        );
        assert!(queued.contains(r#""queued":true"#), "{queued}");
        assert!(!queued.contains("answering"), "{queued}");
        assert!(
            !ordinary.contains("queued"),
            "an ordinary message's line keeps the shape it had"
        );
    }

    #[test]
    fn a_hook_note_round_trips() {
        // Hook-injected conversation text persists so a /resume's derived
        // context still carries what the model read mid-turn (docs/extensions/hooks.md).
        let item = HistoryItem::HookNote(crate::app::HookNote {
            label: "Stop hook".into(),
            text: "Stop hook feedback:\ntests are red".into(),
            report: None,
            timestamp: "03:20 PM".into(),
        });
        let line = item_line(&item, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "hook_note");
        assert_eq!(value["payload"]["label"], "Stop hook");
        assert!(
            value["payload"].get("report").is_none(),
            "no report, no key: {line}"
        );
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item]);
    }

    /// A Stop hook's cell: one hook that blocked, one that broke beside it.
    fn stop_report() -> crate::hooks::HookReport {
        use crate::hooks::{HookReport, HookSaid, RanHook};
        HookReport {
            event: "Stop".into(),
            hooks: vec![
                RanHook {
                    command: "./check-git.sh".into(),
                    config: Some("~/.alter-zero/hooks.json".into()),
                    millis: 412,
                    said: vec![HookSaid::Feedback(
                        "Stop hook feedback: commit first".into(),
                    )],
                },
                RanHook {
                    command: "./notify.sh".into(),
                    config: None,
                    millis: 0,
                    said: vec![
                        HookSaid::Context {
                            row: "Context added by Stop hook".into(),
                            text: "a context".into(),
                        },
                        HookSaid::Stopped("Stopped by Stop hook: done".into()),
                        HookSaid::Message("Formatted 3 files".into()),
                        HookSaid::Error("Stop hook error: did not run: failed to spawn".into()),
                    ],
                },
            ],
            warnings: vec!["hooks.json: a warning".into()],
        }
    }

    #[test]
    fn a_hook_notes_cell_rides_beside_the_text_an_older_build_replays() {
        // docs/extensions/hooks.md *The hook-run cell*: the report persists so a
        // `/resume` draws the same cell — every row's words as shown — and a
        // note that carries text keeps its `hook_note` record, whose text a
        // build from before the cell still replays (it ignores the report).
        let item = HistoryItem::HookNote(crate::app::HookNote {
            label: "Stop hook".into(),
            text: "Stop hook feedback: commit first".into(),
            report: Some(stop_report()),
            timestamp: "03:20 PM".into(),
        });
        let line = item_line(&item, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "hook_note");
        assert_eq!(value["payload"]["text"], "Stop hook feedback: commit first");
        assert_eq!(
            value["payload"]["report"]["hooks"][0]["said"][0],
            serde_json::json!({"kind": "feedback", "row": "Stop hook feedback: commit first"})
        );
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item]);

        // The record an older build wrote — no report key — still reads.
        let old = r#"{"timestamp":"t","type":"hook_note","payload":{"label":"Stop hook","text":"keep going","timestamp":"03:20 PM"}}"#;
        let (_, parsed) =
            parse_session(&format!("{}\n{old}\n", meta_line(&meta(), "t0"))).expect("parses");
        assert_eq!(
            parsed,
            vec![HistoryItem::HookNote(crate::app::HookNote {
                label: "Stop hook".into(),
                text: "keep going".into(),
                report: None,
                timestamp: "03:20 PM".into(),
            })]
        );
    }

    #[test]
    fn a_cell_that_gave_the_model_nothing_is_a_record_an_older_build_skips() {
        // An older build reads `hook_note` text as a user message; a cell
        // with none would replay an empty one, so it is its own type.
        let item = HistoryItem::HookNote(crate::app::HookNote {
            label: "Stop hook".into(),
            text: String::new(),
            report: Some(stop_report()),
            timestamp: "03:20 PM".into(),
        });
        let line = item_line(&item, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "hook_report");
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item]);
    }

    /// A recap as the transcript records it.
    fn recap(next_action: Option<&str>) -> HistoryItem {
        HistoryItem::Recap(crate::recap::Recap {
            summary: "The parser is finished and its tests pass.".into(),
            next_action: next_action.map(str::to_string),
            timestamp: "03:20 PM".into(),
            secs: 4,
        })
    }

    #[test]
    fn a_recap_round_trips_as_a_record_an_older_build_skips() {
        // Its own record type (docs/slash-commands/recap.md): a `/resume`
        // shows where the work stood, and a build from before it skips a
        // line whose words the model never read anyway.
        let item = recap(Some("Run the whole suite."));
        assert_eq!(
            item_line(&item, "t"),
            r#"{"timestamp":"t","type":"recap","payload":{"summary":"The parser is finished and its tests pass.","next_action":"Run the whole suite.","timestamp":"03:20 PM","secs":4}}"#
        );
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item]);
    }

    #[test]
    fn a_recap_with_nothing_to_do_next_leaves_the_key_out() {
        let item = recap(None);
        let line = item_line(&item, "t");
        assert!(!line.contains("next_action"), "{line}");
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item.clone()]);
        assert_eq!(preview_of(&[item]), None, "it names no conversation");
    }

    #[test]
    fn a_recap_from_before_it_was_timed_still_parses() {
        // One nobody timed, as every recap a 0.25 session holds, writes the
        // line it always was and comes back with no time to tell.
        let mut item = recap(None);
        if let HistoryItem::Recap(recap) = &mut item {
            recap.secs = 0;
        }
        assert_eq!(
            item_line(&item, "t"),
            r#"{"timestamp":"t","type":"recap","payload":{"summary":"The parser is finished and its tests pass.","timestamp":"03:20 PM"}}"#
        );
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item]);
    }

    #[test]
    fn a_compaction_marker_round_trips() {
        // The /compact marker persists so a /resume stays compacted
        // (docs/context/compact.md); the summary — and the gauge's before/after token
        // counts + the auto tag + the turn's elapsed — are the payload.
        let item = HistoryItem::Compaction(crate::app::Compaction {
            summary: "we did the thing".into(),
            timestamp: "03:20 PM".into(),
            before: 88_000,
            after: 2_100,
            auto: true,
            secs: 36,
            kept: 5,
            background: true,
        });
        let line = item_line(&item, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "compaction");
        assert_eq!(value["payload"]["summary"], "we did the thing");
        assert_eq!(value["payload"]["secs"], 36);
        // A background compaction's kept tail and tag
        // (docs/context/background-compaction.md).
        assert_eq!(value["payload"]["kept"], 5);
        assert_eq!(value["payload"]["background"], true);
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item]);
    }

    #[test]
    fn a_thinking_phase_round_trips() {
        // A settled thought persists so a /resume brings back both the
        // `Thought for …` cell and the chain-of-thought its Ctrl+O expansion
        // shows (docs/rendering/thinking-stream.md).
        let item = HistoryItem::Reasoning(crate::app::Reasoning {
            text: "I should read the file first.".into(),
            secs: 65,
            tokens: 1_500,
            timestamp: "03:20 PM".into(),
        });
        let line = item_line(&item, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "reasoning");
        assert_eq!(value["payload"]["text"], "I should read the file first.");
        assert_eq!(value["payload"]["secs"], 65);
        assert_eq!(value["payload"]["tokens"], 1_500);
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item]);
    }

    #[test]
    fn a_task_call_line_round_trips_the_call_and_its_snapshot() {
        // The record carries the post-call snapshot — the tasks and the id
        // high-water mark — so `/resume` restores the checklist exactly
        // (docs/tools/task-tools.md).
        let mut store = crate::tasks::TaskStore::new();
        store
            .run_create(
                r#"{"subject":"Write tests","description":"cover the store","activeForm":"Writing tests"}"#,
            )
            .unwrap();
        store
            .run_create(r#"{"subject":"Ship it","description":"d"}"#)
            .unwrap();
        store
            .run_update(r#"{"taskId":"2","addBlockedBy":["1"],"status":"in_progress"}"#)
            .unwrap();
        let item = HistoryItem::TaskCall(crate::app::TaskCallRecord {
            arguments: r#"{"taskId":"1","status":"completed"}"#.to_string(),
            name: "TaskUpdate".into(),
            args: "#2 → in_progress".into(),
            output: "Updated task #2 status, blockedBy".into(),
            ok: true,
            timestamp: "03:20 PM".into(),
            tasks: store,
            call_id: None,
            position: None,
            batch: None,
        });
        let line = item_line(&item, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "task_call");
        assert_eq!(value["payload"]["name"], "TaskUpdate");
        assert_eq!(value["payload"]["next_id"], 2);
        assert_eq!(value["payload"]["tasks"][0]["subject"], "Write tests");
        assert_eq!(value["payload"]["tasks"][0]["active_form"], "Writing tests");
        assert_eq!(value["payload"]["tasks"][1]["status"], "in_progress");
        assert_eq!(value["payload"]["tasks"][1]["blocked_by"][0], 1);
        // The raw arguments ride the record too, so a resumed session's
        // derived context replays the call as the model made it
        // (docs/tools/task-tools.md).
        assert_eq!(
            value["payload"]["arguments"],
            r#"{"taskId":"1","status":"completed"}"#
        );
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        assert_eq!(parsed, vec![item]);
    }

    #[test]
    fn wire_identity_round_trips_on_every_call_record() {
        // The provider's call ids, the round's batch and an agent call's
        // verbatim arguments are what let a resumed session's derived
        // context match the prefix the provider cached
        // (docs/llm/prompt-caching.md): every one survives the rollout.
        let tool = HistoryItem::Tool(ToolCall {
            name: "Bash".into(),
            args: "ls".into(),
            status: ToolStatus::Ok,
            output: "a".into(),
            timestamp: "t".into(),
            shell: false,
            truncated: false,
            context_output: None,
            arguments: Some(r#"{"command":"ls"}"#.into()),
            approval_note: None,
            batch: Some(4),
            call_id: Some("call_provider_1".into()),
            position: Some(2),
            run: crate::stream::ToolRun::default(),
            via_toolcall: false,
        });
        let task = HistoryItem::TaskCall(crate::app::TaskCallRecord {
            name: "TaskUpdate".into(),
            args: "#1 → completed".into(),
            arguments: r#"{"taskId":"1","status":"completed"}"#.into(),
            output: "Updated task #1 status".into(),
            ok: true,
            timestamp: "t".into(),
            tasks: crate::tasks::TaskStore::new(),
            call_id: Some("call_provider_2".into()),
            batch: Some(4),
            position: Some(0),
        });
        let group = HistoryItem::AgentGroup(AgentGroup {
            background: false,
            agents: vec![AgentGroupEntry {
                id: "a1".into(),
                description: "Fetch".into(),
                agent_type: "explore".into(),
                prompt: "p".into(),
                status: AgentStatus::Done,
                tool_uses: 1,
                tokens: 2,
                secs: 3,
                result: "r".into(),
                tool_headers: Vec::new(),
                output: "framed".into(),
                call_id: Some("call_provider_3".into()),
                arguments: Some(
                    r#"{"description":"Fetch","prompt":"p","subagent_type":"explore"}"#.into(),
                ),
                position: Some(1),
            }],
            timestamp: "t".into(),
            batch: Some(4),
        });
        for item in [tool, task, group] {
            let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
            assert_eq!(parsed, vec![item]);
        }
    }

    #[test]
    fn a_call_made_through_toolcall_says_so_on_its_line_and_only_then() {
        // The replay wraps such a call again (docs/tools/tool-search.md), so
        // the flag survives a `/resume`; every other call keeps its line's
        // shape, and a line from before the field reads as a direct call.
        let call = |via_toolcall| ToolCall {
            name: "github - get_issue (MCP)".into(),
            args: "id: 7".into(),
            status: ToolStatus::Ok,
            output: "issue 7".into(),
            timestamp: "t".into(),
            shell: false,
            truncated: false,
            context_output: None,
            arguments: Some(r#"{"id":"7"}"#.into()),
            approval_note: None,
            batch: Some(1),
            call_id: Some("call_provider_1".into()),
            position: Some(0),
            run: crate::stream::ToolRun::default(),
            via_toolcall,
        };
        let wrapped = HistoryItem::Tool(call(true));
        let value: serde_json::Value =
            serde_json::from_str(&item_line(&wrapped, "t")).expect("valid JSON");
        assert_eq!(value["payload"]["via_toolcall"], true);
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&wrapped))).expect("parses");
        assert_eq!(parsed, vec![wrapped]);
        let direct = HistoryItem::Tool(call(false));
        let value: serde_json::Value =
            serde_json::from_str(&item_line(&direct, "t")).expect("valid JSON");
        assert!(value["payload"].get("via_toolcall").is_none(), "{value}");
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&direct))).expect("parses");
        assert_eq!(parsed, vec![direct]);
    }

    #[test]
    fn a_task_call_written_before_the_arguments_field_still_parses() {
        // Old rollouts have no `arguments` — they must load (replaying as
        // `{}`, exactly as they did then) rather than fail the whole file.
        let line = serde_json::json!({
            "type": "task_call",
            "timestamp": "t",
            "payload": {
                "name": "TaskCreate",
                "args": "Write tests",
                "ok": true,
                "output": "Task #1 created successfully: Write tests",
                "timestamp": "03:20 PM",
                "tasks": [{
                    "id": 1,
                    "subject": "Write tests",
                    "description": "d",
                    "status": "pending",
                    "blocked_by": [],
                }],
                "next_id": 1,
            }
        })
        .to_string();
        let text = format!("{}\n{line}\n", meta_line(&meta(), "t0"));
        let (_, parsed) = parse_session(&text).expect("an old rollout still parses");
        let [HistoryItem::TaskCall(record)] = parsed.as_slice() else {
            panic!("one task call, got {parsed:?}");
        };
        assert!(record.arguments.is_empty(), "absent, not invented");
        assert_eq!(record.tasks.tasks().len(), 1, "the snapshot still loads");
    }

    #[test]
    fn a_task_call_snapshot_keeps_its_high_water_mark_past_deletions() {
        // A store whose surviving ids sit below the mark (the last tasks were
        // deleted) must resume without reusing ids.
        let mut store = crate::tasks::TaskStore::new();
        store
            .run_create(r#"{"subject":"a","description":"d"}"#)
            .unwrap();
        store
            .run_create(r#"{"subject":"b","description":"d"}"#)
            .unwrap();
        store
            .run_update(r#"{"taskId":"2","status":"deleted"}"#)
            .unwrap();
        let item = HistoryItem::TaskCall(crate::app::TaskCallRecord {
            arguments: r#"{"taskId":"1","status":"completed"}"#.to_string(),
            name: "TaskUpdate".into(),
            args: "#2 → deleted".into(),
            output: "Updated task #2 deleted".into(),
            ok: true,
            timestamp: String::new(),
            tasks: store,
            call_id: None,
            position: None,
            batch: None,
        });
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&item))).expect("parses");
        let [HistoryItem::TaskCall(record)] = parsed.as_slice() else {
            panic!("one task call parses, got {parsed:?}");
        };
        assert_eq!(record.tasks.high_water(), 2, "the mark survives the trip");
    }

    #[test]
    fn a_reasoning_line_without_counts_parses_with_defaults() {
        // The forward-compatibility contract: a record missing the optional
        // counts loads with 0s, which simply hides the cell's clauses.
        let old = r#"{"timestamp":"t","type":"reasoning","payload":{"text":"hm","timestamp":""}}"#;
        let text = format!("{}\n{old}\n", meta_line(&meta(), "t0"));
        let (_, parsed) = parse_session(&text).expect("parses");
        let [HistoryItem::Reasoning(reasoning)] = parsed.as_slice() else {
            panic!("expected one reasoning item, got {parsed:?}");
        };
        assert_eq!(reasoning.text, "hm");
        assert_eq!(reasoning.secs, 0);
        assert_eq!(reasoning.tokens, 0);
    }

    #[test]
    fn a_compaction_line_without_token_info_parses_with_defaults() {
        // Rollouts written before the gauge fields still load (the
        // forward-compatibility contract) — counts default to 0, auto false,
        // the turn's elapsed 0 (hiding its clause).
        let old =
            r#"{"timestamp":"t","type":"compaction","payload":{"summary":"s","timestamp":""}}"#;
        let text = format!("{}\n{old}\n", meta_line(&meta(), "t0"));
        let (_, parsed) = parse_session(&text).expect("parses");
        let [HistoryItem::Compaction(compaction)] = parsed.as_slice() else {
            panic!("one compaction parses, got {parsed:?}");
        };
        assert_eq!(compaction.summary, "s");
        assert_eq!((compaction.before, compaction.after), (0, 0));
        assert!(!compaction.auto);
        assert_eq!(compaction.secs, 0);
        // …and from before background compaction: nothing kept (the old
        // rule, everything before the marker), no tag.
        assert_eq!(compaction.kept, 0);
        assert!(!compaction.background);
    }

    #[test]
    fn a_compaction_marker_that_kept_nothing_keeps_its_line_shape() {
        // The new fields stay off the wire at their defaults, so a manual
        // compaction's line is what it always was.
        let item = HistoryItem::Compaction(crate::app::Compaction {
            summary: "s".into(),
            timestamp: String::new(),
            before: 0,
            after: 0,
            auto: false,
            secs: 0,
            kept: 0,
            background: false,
        });
        let value: serde_json::Value =
            serde_json::from_str(&item_line(&item, "t")).expect("valid JSON");
        assert!(value["payload"].get("kept").is_none(), "{value}");
        assert!(value["payload"].get("background").is_none(), "{value}");
    }

    #[test]
    fn a_message_line_without_images_still_parses() {
        // Rollout files written before the images field omit it entirely —
        // they must keep loading (the forward-compatibility contract).
        let old = r#"{"timestamp":"t","type":"message","payload":{"role":"user","text":"hi","timestamp":""}}"#;
        let text = format!("{}\n{old}\n", meta_line(&meta(), "t0"));
        let (_, parsed) = parse_session(&text).expect("parses");
        let [HistoryItem::Message(message)] = parsed.as_slice() else {
            panic!("one message parses, got {parsed:?}");
        };
        assert_eq!(message.text, "hi");
        assert!(message.images.is_empty());
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn a_non_unicode_image_path_records_lossily_instead_of_panicking() {
        // Serializing a PathBuf that isn't Unicode is a serde_json error —
        // it must not break `line`'s infallibility and panic mid-session.
        // Use an invalid UTF-8 byte on Unix and a lone UTF-16 surrogate on Windows.
        #[cfg(unix)]
        let bad = {
            use std::os::unix::ffi::OsStrExt;
            PathBuf::from(std::ffi::OsStr::from_bytes(b"bad-\xff.png"))
        };
        #[cfg(windows)]
        let bad = {
            use std::os::windows::ffi::OsStringExt;
            let wide: Vec<_> = "bad-"
                .encode_utf16()
                .chain([0xD800])
                .chain(".png".encode_utf16())
                .collect();
            PathBuf::from(std::ffi::OsString::from_wide(&wide))
        };
        let item = HistoryItem::Message(Message {
            role: Role::User,
            text: "[Image #1]".into(),
            timestamp: String::new(),
            images: vec![bad],
            queued: false,
            answering: Vec::new(),
        });
        let line = item_line(&item, "t"); // must not panic
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(
            value["payload"]["images"][0].as_str(),
            Some("bad-\u{FFFD}.png")
        );
    }

    #[test]
    fn an_imageless_message_line_keeps_the_old_shape() {
        // No `images` key on the wire when there are none, so files stay
        // byte-identical to the pre-images format in the common case.
        let line = item_line(&message(Role::User, "hi"), "t");
        assert!(!line.contains("images"), "no empty images key: {line}");
    }

    #[test]
    fn multiline_and_quoted_text_stays_one_jsonl_line() {
        // The whole reason serde_json is here: arbitrary user text — quotes,
        // newlines, unicode — must survive without hand-rolled escaping.
        let tricky = "line one\nline \"two\" — emoji 🎉, CJK 汉字";
        let line = item_line(&message(Role::Assistant, tricky), "t");
        assert!(!line.contains('\n'), "JSONL lines never embed newlines");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["payload"]["text"], tricky);
    }

    // ===== round-trip through parse_session =====

    /// A session file built from `items` the way the recorder writes one.
    fn file_of(items: &[HistoryItem]) -> String {
        let mut text = meta_line(&meta(), "t0");
        text.push('\n');
        for item in items {
            text.push_str(&item_line(item, "t"));
            text.push('\n');
        }
        text
    }

    // ===== one line per model request (docs/sessions/rollout-records.md) =====

    fn request(after: usize, input: u64, output: u64) -> RequestUsage {
        RequestUsage {
            after,
            usage: crate::stream::TokenUsage {
                input,
                output,
                cached: input / 2,
                cache_write: 7,
                reasoning: output / 4,
            },
            agent: None,
            compact: false,
        }
    }

    /// A tool round as history records it: the prompt, the reply that asked
    /// for a call, the call, the answer, the turn's summary.
    fn tool_round() -> Vec<HistoryItem> {
        vec![
            message(Role::User, "run the tests"),
            message(Role::Assistant, "Running them."),
            HistoryItem::Tool(ToolCall {
                name: "Bash".into(),
                args: "cargo test".into(),
                status: ToolStatus::Ok,
                output: "Exit code: 0".into(),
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
            }),
            message(Role::Assistant, "All green."),
            HistoryItem::Summary(TurnSummary {
                verb: "Worked",
                secs: 4,
                timestamp: String::new(),
                shells: 0,
                mcp_tasks: 0,
                tokens: 0,
                estimated: 0,
                cached: 0,
                cache_write: 0,
                finished_at: None,
            }),
        ]
    }

    /// The `type` of every line of `text`, in order.
    fn kinds(text: &str) -> Vec<String> {
        text.lines()
            .map(|line| {
                let value: serde_json::Value = serde_json::from_str(line).expect("valid JSON");
                value["type"].as_str().unwrap_or_default().to_string()
            })
            .collect()
    }

    #[test]
    fn a_usage_line_records_one_requests_counts() {
        let line = usage_line(&request(1, 18_240, 312), "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "usage");
        assert_eq!(value["timestamp"], "t");
        let payload = &value["payload"];
        assert_eq!(payload["input"], 18_240);
        assert_eq!(payload["output"], 312);
        assert_eq!(payload["cached"], 9_120);
        assert_eq!(payload["cache_write"], 7);
        assert_eq!(payload["reasoning"], 78);
        // The conversation's own request names no agent, and the position
        // is the file's own order, never a field.
        assert!(payload.get("agent").is_none(), "{line}");
        assert!(payload.get("after").is_none(), "{line}");
        assert!(!line.contains('\n'));
    }

    #[test]
    fn every_count_is_written_even_a_zero() {
        // A reader needs no defaults.
        let line = usage_line(&request(0, 0, 0), "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        for count in ["input", "output", "cached", "cache_write", "reasoning"] {
            assert!(value["payload"][count].is_u64(), "{count}: {line}");
        }
    }

    #[test]
    fn a_subagents_request_names_the_agent() {
        let mut record = request(2, 900, 40);
        record.agent = Some("agent_7".into());
        let value: serde_json::Value =
            serde_json::from_str(&usage_line(&record, "t")).expect("valid JSON");
        assert_eq!(value["payload"]["agent"], "agent_7");
    }

    #[test]
    fn a_compactions_request_says_so() {
        // A `/compact` summarization request costs what any request does but
        // belongs to no turn's `summary`: the tag lets a script tell it apart
        // instead of inferring it from the `compaction` line after it.
        let mut record = request(4, 80_000, 2_000);
        record.compact = true;
        let line = usage_line(&record, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["payload"]["compact"], true);
        let plain: serde_json::Value =
            serde_json::from_str(&usage_line(&request(4, 10, 1), "t")).expect("valid JSON");
        assert!(
            plain["payload"].get("compact").is_none(),
            "an ordinary request carries no tag: {plain}"
        );
        // …and it reads back — placed after the no items before it here.
        let text = format!("{}\n{line}\n", meta_line(&meta(), "t0"));
        assert_eq!(
            parse_usage(&text),
            vec![RequestUsage { after: 0, ..record }]
        );
    }

    // ===== a rewrite and the usage it keeps (docs/sessions/rollout-records.md) =====

    fn agent_request(after: usize) -> RequestUsage {
        RequestUsage {
            agent: Some("agent_7".into()),
            ..request(after, 900, 40)
        }
    }

    #[test]
    fn a_rewrite_keeps_every_request_whose_place_survives() {
        let mut usage = vec![request(1, 10, 1), agent_request(2), request(3, 20, 2)];
        let kept = usage.clone();
        retain_usage(&mut usage, 3);
        assert_eq!(usage, kept);
    }

    #[test]
    fn the_conversations_own_requests_go_with_the_turns_a_rewrite_cuts() {
        // A backtrack takes the turns back, and the requests that made them
        // with them, as those turns' own lines go.
        let mut usage = vec![request(1, 10, 1), request(5, 20, 2), request(8, 30, 3)];
        retain_usage(&mut usage, 4);
        assert_eq!(usage, vec![request(1, 10, 1)]);
    }

    #[test]
    fn a_subagents_request_outlives_a_rewrite_that_cuts_its_place() {
        // A retry's withdrawal, an undone submission or a backtrack can cut
        // the place a background agent's request finished at; the request
        // was billed all the same, so its line stays, at the end.
        let mut usage = vec![request(1, 10, 1), agent_request(6), agent_request(9)];
        retain_usage(&mut usage, 4);
        assert_eq!(
            usage,
            vec![request(1, 10, 1), agent_request(4), agent_request(4)]
        );
    }

    #[test]
    fn usage_lines_sit_where_their_requests_finished() {
        // The request that asked for the call heads it; the one that read its
        // result follows it — so a step's cost reads off file order.
        let text = history_lines(
            &tool_round(),
            0,
            &[request(1, 1_000, 30), request(3, 1_400, 20)],
            "t",
        );
        assert_eq!(
            kinds(&text),
            [
                "message", "usage", "message", "tool", "usage", "message", "summary",
            ]
        );
    }

    #[test]
    fn an_append_places_usage_among_the_new_items_only() {
        // The recorder appends what is new since its last write: items from
        // `first` on, and the usage noted since — a request that finished
        // after the last item lands at the end.
        let history = tool_round();
        let text = history_lines(
            &history[3..],
            3,
            &[request(3, 1_400, 20), request(5, 1_500, 10)],
            "t",
        );
        assert_eq!(kinds(&text), ["usage", "message", "summary", "usage"]);
        // …and with no usage it is the items alone, as before.
        assert_eq!(
            history_lines(&history, 0, &[], "t"),
            history
                .iter()
                .map(|item| format!("{}\n", item_line(item, "t")))
                .collect::<String>()
        );
    }

    #[test]
    fn usage_reads_back_where_it_sits_and_history_ignores_it() {
        // A resume adopts the file's usage so a later rewrite keeps each line
        // where it was; the conversation itself is unchanged by them.
        let records = vec![request(1, 1_000, 30), request(3, 1_400, 20)];
        let mut text = meta_line(&meta(), "t0");
        text.push('\n');
        text.push_str(&history_lines(&tool_round(), 0, &records, "t"));
        assert_eq!(parse_usage(&text), records);
        let (_, items) = parse_session(&text).expect("parses");
        assert_eq!(items, tool_round(), "an older reader's view: no usage");
        // Rewritten from what was read back, the file is the same.
        let mut rewritten = meta_line(&meta(), "t0");
        rewritten.push('\n');
        rewritten.push_str(&history_lines(&items, 0, &parse_usage(&text), "t"));
        assert_eq!(rewritten, text);
    }

    #[test]
    fn a_usage_position_counts_only_the_items_history_keeps() {
        // A malformed line, a record of an unknown type, a message in a role
        // this build doesn't know and a sidecar are no history items, so they
        // move no usage line's position.
        let text = [
            meta_line(&meta(), "t0"),
            item_line(&message(Role::User, "go"), "t"),
            "not json".to_string(),
            r#"{"timestamp":"t","type":"from_the_future","payload":{}}"#.to_string(),
            r#"{"timestamp":"t","type":"message","payload":{"role":"robot","text":"x","timestamp":""}}"#
                .to_string(),
            checkpoint_line(
                &Checkpoint {
                    after: 1,
                    commit: "abc".into(),
                },
                "t",
            ),
            usage_line(&request(0, 10, 1), "t"),
            item_line(&message(Role::Assistant, "done"), "t"),
        ]
        .join("\n");
        let usage = parse_usage(&text);
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0].after, 1, "after the one item before it");
    }

    #[test]
    fn a_usage_line_missing_a_count_reads_it_as_zero() {
        let text = format!(
            "{}\n{}\n",
            meta_line(&meta(), "t0"),
            r#"{"timestamp":"t","type":"usage","payload":{"input":5,"output":2,"extra":true}}"#
        );
        let usage = parse_usage(&text);
        let [record] = usage.as_slice() else {
            panic!("one record: {usage:?}");
        };
        assert_eq!(
            record.usage,
            crate::stream::TokenUsage {
                input: 5,
                output: 2,
                ..crate::stream::TokenUsage::default()
            }
        );
        assert_eq!((record.after, record.agent.as_deref()), (0, None));
    }

    // ===== checkpoints (docs/sessions/checkpoint.md) =====

    #[test]
    fn checkpoint_line_is_a_tagged_json_line() {
        let cp = Checkpoint {
            after: 4,
            commit: "deadbeef".into(),
        };
        let line = checkpoint_line(&cp, "t9");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "checkpoint");
        assert_eq!(value["timestamp"], "t9");
        assert_eq!(value["payload"]["commit"], "deadbeef");
        assert_eq!(value["payload"]["after"], 4);
        assert!(!line.contains('\n'));
    }

    #[test]
    fn parse_checkpoints_extracts_them_in_file_order() {
        // A realistic file: meta, a turn, its checkpoint, another checkpoint.
        let mut text = file_of(&[message(Role::User, "hi"), message(Role::Assistant, "yo")]);
        text.push_str(&checkpoint_line(
            &Checkpoint {
                after: 0,
                commit: "pristine".into(),
            },
            "t",
        ));
        text.push('\n');
        text.push_str(&checkpoint_line(
            &Checkpoint {
                after: 2,
                commit: "after-turn".into(),
            },
            "t",
        ));
        text.push('\n');
        assert_eq!(
            parse_checkpoints(&text),
            vec![
                Checkpoint {
                    after: 0,
                    commit: "pristine".into()
                },
                Checkpoint {
                    after: 2,
                    commit: "after-turn".into()
                },
            ]
        );
    }

    #[test]
    fn checkpoint_lines_are_invisible_to_the_transcript_parse() {
        // A checkpoint line among the items must not become a history item —
        // resume loads the same transcript whether or not checkpoints exist.
        let items = vec![message(Role::User, "hi"), message(Role::Assistant, "yo")];
        let mut text = file_of(&items);
        text.push_str(&checkpoint_line(
            &Checkpoint {
                after: 2,
                commit: "abc".into(),
            },
            "t",
        ));
        text.push('\n');
        let (_, parsed) = parse_session(&text).expect("parses");
        assert_eq!(parsed, items, "checkpoints don't leak into the transcript");
        // …but the sidecar sees them.
        assert_eq!(parse_checkpoints(&text).len(), 1);
    }

    #[test]
    fn every_role_round_trips() {
        let items = vec![
            message(Role::User, "hi"),
            message(Role::Assistant, "hello"),
            message(Role::System, "notice"),
            message(Role::Local, "Goal paused"),
            message(Role::Error, "boom"),
            message(Role::Shell, "pwd"),
        ];
        let (parsed_meta, parsed) = parse_session(&file_of(&items)).expect("parses");
        assert_eq!(parsed_meta, meta());
        assert_eq!(parsed, items);
    }

    #[test]
    fn finished_tools_round_trip_ok_failed_and_truncated() {
        let ok_tool = HistoryItem::Tool(ToolCall {
            name: "search".into(),
            args: "query".into(),
            status: ToolStatus::Ok,
            output: "row one\nrow two".into(),
            timestamp: "03:21 PM".into(),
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
        });
        let failed_shell = HistoryItem::Tool(ToolCall {
            name: "tree ~/".into(),
            args: String::new(),
            status: ToolStatus::Failed,
            output: "huge\u{2026}".into(),
            timestamp: String::new(),
            shell: true,
            truncated: true,
            context_output: None,
            arguments: None,
            approval_note: None,
            batch: None,
            call_id: None,
            position: None,
            run: crate::stream::ToolRun::default(),
            via_toolcall: false,
        });
        let (_, parsed) =
            parse_session(&file_of(&[ok_tool.clone(), failed_shell.clone()])).expect("parses");
        assert_eq!(parsed, vec![ok_tool, failed_shell]);
    }

    #[test]
    fn a_rejected_tool_round_trips_its_model_facing_result() {
        // Without this the amend feedback survives the session but not a
        // `/resume` of it: the reloaded context would replay the one-line cell
        // and the model would lose the instructions (docs/tools/permissions.md).
        let rejected = HistoryItem::Tool(ToolCall {
            name: "Write".into(),
            args: "hello.py".into(),
            status: ToolStatus::Failed,
            output: "User rejected write to hello.py\nInstructions: use pathlib".into(),
            timestamp: "03:21 PM".into(),
            shell: false,
            truncated: false,
            context_output: Some(
                "The user doesn't want to proceed with this tool use. …\nThe user provided the \
                 following instructions instead: use pathlib"
                    .into(),
            ),
            arguments: None,
            approval_note: None,
            batch: None,
            call_id: None,
            position: None,
            run: crate::stream::ToolRun::default(),
            via_toolcall: false,
        });
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&rejected))).expect("parses");
        assert_eq!(parsed, vec![rejected]);
    }

    #[test]
    fn a_tool_call_round_trips_the_arguments_the_model_sent() {
        // A resumed session must replay the *whole* call: without the
        // arguments a `write` comes back as `{"path": …}` and the content it
        // wrote — which the short ack no longer repeats — is gone from the
        // conversation for good (`docs/context/context.md`).
        let arguments = r#"{"path":"a.py","content":"print(1)\n"}"#;
        let tool = HistoryItem::Tool(ToolCall {
            name: "Write".into(),
            args: "a.py".into(),
            arguments: Some(arguments.into()),
            status: ToolStatus::Ok,
            output: "Wrote 1 line to a.py\n1 print(1)".into(),
            timestamp: "03:21 PM".into(),
            shell: false,
            truncated: false,
            context_output: Some("File created successfully at: a.py".into()),
            approval_note: None,
            batch: None,
            call_id: None,
            position: None,
            run: crate::stream::ToolRun::default(),
            via_toolcall: false,
        });
        let file = file_of(std::slice::from_ref(&tool));
        let (_, parsed) = parse_session(&file).expect("parses");
        assert_eq!(parsed, vec![tool]);
        // A call with none keeps the pre-field line shape, so old readers and
        // old files stay compatible both ways.
        assert!(
            !file_of(&[HistoryItem::Tool(ToolCall {
                name: "Bash".into(),
                args: "ls".into(),
                arguments: None,
                status: ToolStatus::Ok,
                output: "Exit code: 0".into(),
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
            })])
            .contains("arguments"),
            "an empty field is omitted from the record"
        );
    }

    // ===== how a call ran (docs/sessions/rollout-records.md) =====

    /// A failed `bash` call that ran: what a reader of the rollout wants to
    /// count — its exit code, its runtime and why it failed.
    fn failed_command() -> HistoryItem {
        HistoryItem::Tool(ToolCall {
            name: "Bash".into(),
            args: "cargo test".into(),
            status: ToolStatus::Failed,
            output: "Exit code: 101\ntest result: FAILED".into(),
            timestamp: "03:21 PM".into(),
            shell: false,
            truncated: false,
            context_output: None,
            arguments: None,
            approval_note: None,
            batch: None,
            call_id: None,
            position: None,
            run: crate::stream::ToolRun {
                exit_code: Some(101),
                duration_ms: Some(48_213),
                error_kind: Some(crate::stream::ToolErrorKind::ToolError),
                started_by_user: false,
            },
            via_toolcall: false,
        })
    }

    #[test]
    fn a_tool_line_records_how_the_call_ran() {
        // The facts a failure-rate or per-step analysis reads, as data rather
        // than a regex over the `Exit code: N` frame.
        let line = item_line(&failed_command(), "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["payload"]["exit_code"], 101);
        assert_eq!(value["payload"]["duration_ms"], 48_213);
        assert_eq!(value["payload"]["error_kind"], "tool_error");
        // …beside the fields every reader already has.
        assert_eq!(value["payload"]["ok"], false);
        assert_eq!(
            value["payload"]["output"],
            "Exit code: 101\ntest result: FAILED"
        );
    }

    #[test]
    fn how_a_call_ran_survives_a_resume() {
        let tool = failed_command();
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&tool))).expect("parses");
        assert_eq!(parsed, vec![tool]);
    }

    #[test]
    fn that_the_user_made_a_call_survives_a_resume() {
        // Auto mode's reviewer goes by it in the next session too.
        let HistoryItem::Tool(mut call) = failed_command() else {
            unreachable!()
        };
        call.run.started_by_user = true;
        let tool = HistoryItem::Tool(call);
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&tool))).expect("parses");
        assert_eq!(parsed, vec![tool]);
    }

    #[test]
    fn a_call_with_no_facts_keeps_the_old_line_shape() {
        // Absent facts are omitted, so an older reader sees the line it knew.
        let HistoryItem::Tool(mut call) = failed_command() else {
            unreachable!()
        };
        call.run = crate::stream::ToolRun::default();
        let line = item_line(&HistoryItem::Tool(call), "t");
        for field in ["exit_code", "duration_ms", "error_kind", "started_by_user"] {
            assert!(!line.contains(field), "{field} omitted: {line}");
        }
    }

    #[test]
    fn a_tool_line_from_before_the_facts_reads_with_none() {
        let line = r#"{"timestamp":"t","type":"tool","payload":{"name":"Bash","args":"ls","ok":true,"output":"Exit code: 0","timestamp":"","shell":false,"truncated":false}}"#;
        let (_, items) =
            parse_session(&format!("{}\n{line}\n", meta_line(&meta(), "t0"))).expect("parses");
        let [HistoryItem::Tool(call)] = items.as_slice() else {
            panic!("one tool: {items:?}")
        };
        assert_eq!(call.run, crate::stream::ToolRun::default());
    }

    #[test]
    fn an_error_kind_this_build_does_not_know_reads_as_none() {
        // A newer build's kind drops the field, never the line.
        let line = r#"{"timestamp":"t","type":"tool","payload":{"name":"Bash","args":"ls","ok":false,"exit_code":2,"duration_ms":7,"error_kind":"sandbox_denied","output":"Exit code: 2","timestamp":"","shell":false,"truncated":false}}"#;
        let (_, items) =
            parse_session(&format!("{}\n{line}\n", meta_line(&meta(), "t0"))).expect("parses");
        let [HistoryItem::Tool(call)] = items.as_slice() else {
            panic!("one tool: {items:?}")
        };
        assert_eq!(
            call.run,
            crate::stream::ToolRun {
                exit_code: Some(2),
                duration_ms: Some(7),
                error_kind: None,
                started_by_user: false,
            }
        );
    }

    #[test]
    fn a_classifier_allowed_tool_round_trips_its_note() {
        // The `⎿ Allowed by auto mode classifier` row must survive a /resume
        // — it is the transcript's only record that no human approved the
        // call (docs/tools/permissions.md).
        let tool = HistoryItem::Tool(ToolCall {
            name: "Bash".into(),
            args: "ls -la".into(),
            status: ToolStatus::Ok,
            output: "Exit code: 0\ntotal 40".into(),
            timestamp: "03:21 PM".into(),
            shell: false,
            truncated: false,
            context_output: None,
            arguments: None,
            approval_note: Some("Allowed by auto mode classifier".into()),
            batch: None,
            call_id: None,
            position: None,
            run: crate::stream::ToolRun::default(),
            via_toolcall: false,
        });
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&tool))).expect("parses");
        assert_eq!(parsed, vec![tool]);
        // …and a call nobody noted keeps the pre-feature line shape.
        let plain = HistoryItem::Tool(ToolCall {
            name: "Bash".into(),
            args: "ls".into(),
            status: ToolStatus::Ok,
            output: "Exit code: 0".into(),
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
        });
        assert!(!item_line(&plain, "t").contains("approval_note"));
    }

    #[test]
    fn an_ordinary_tool_line_omits_the_context_output_field() {
        // Forward compatibility (the `backgrounded` rule): the field only
        // appears when it carries something, so ordinary rollout lines keep
        // the exact shape older builds already parse.
        let tool = HistoryItem::Tool(ToolCall {
            name: "Bash".into(),
            args: "ls".into(),
            status: ToolStatus::Ok,
            output: "Exit code: 0".into(),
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
        });
        let line = item_line(&tool, "t");
        assert!(!line.contains("context_output"), "not recorded: {line}");
    }

    #[test]
    fn every_status_verbs_past_tense_survives_a_round_trip() {
        // The summary names the past tense of the verb the line wore
        // (`Hatched for 12s`), and a resumed transcript must say the same —
        // restored by value to its static (STATUS_VERBS is a `const`, so
        // pointer identity can't be asserted).
        for verb in STATUS_VERBS {
            let summary = HistoryItem::Summary(TurnSummary {
                verb: verb.done,
                secs: 7,
                timestamp: "03:22 PM".into(),
                shells: 0,
                mcp_tasks: 0,
                tokens: 0,
                estimated: 0,
                cached: 0,
                cache_write: 0,
                finished_at: None,
            });
            let (_, parsed) =
                parse_session(&file_of(std::slice::from_ref(&summary))).expect("parses");
            assert_eq!(parsed, vec![summary]);
        }
    }

    #[test]
    fn a_legacy_summary_verb_still_loads_as_recorded() {
        // Rollouts written before the verbs were paired recorded `Finished`,
        // `Wrapped up`, … — a resumed old conversation keeps reading exactly
        // as it did.
        for verb in ["Done", "Finished", "Completed", "Wrapped up", "Ready"] {
            let file = format!(
                "{}\n{}\n",
                meta_line(&meta(), "t0"),
                format_args!(
                    r#"{{"timestamp":"t","type":"summary","payload":{{"verb":"{verb}","secs":3,"timestamp":""}}}}"#
                ),
            );
            let (_, parsed) = parse_session(&file).expect("parses");
            let HistoryItem::Summary(s) = &parsed[0] else {
                panic!("expected a summary");
            };
            assert_eq!(s.verb, verb);
        }
    }

    #[test]
    fn a_summary_verb_the_table_has_retired_still_loads_as_recorded() {
        // The past tenses of the verbs the table dropped as too generic
        // (docs/screen/status-indicator.md *The verb catalog*): a conversation
        // recorded while the line still said `Generating…` resumes reading
        // `Generated for 3s`, not `Done for 3s`.
        for verb in ["Worked", "Generated", "Computed", "Synthesized"] {
            let file = format!(
                "{}\n{}\n",
                meta_line(&meta(), "t0"),
                format_args!(
                    r#"{{"timestamp":"t","type":"summary","payload":{{"verb":"{verb}","secs":3,"timestamp":""}}}}"#
                ),
            );
            let (_, parsed) = parse_session(&file).expect("parses");
            let HistoryItem::Summary(s) = &parsed[0] else {
                panic!("expected a summary");
            };
            assert_eq!(s.verb, verb);
        }
    }

    #[test]
    fn an_unknown_summary_verb_falls_back_to_done() {
        // A file written by a build with different verbs still loads.
        let file = format!(
            "{}\n{}\n",
            meta_line(&meta(), "t0"),
            r#"{"timestamp":"t","type":"summary","payload":{"verb":"Vanished","secs":3,"timestamp":""}}"#,
        );
        let (_, parsed) = parse_session(&file).expect("parses");
        let HistoryItem::Summary(s) = &parsed[0] else {
            panic!("expected a summary");
        };
        assert_eq!(s.verb, "Done");
        assert_eq!(s.secs, 3);
    }

    #[test]
    fn malformed_and_unknown_lines_are_skipped_not_fatal() {
        // Codex's forward-compatible reader: garbage, blank lines, unknown
        // record types, and unknown roles all skip; the good items survive.
        let file = format!(
            "{}\n{{\n\n{}\nnot json at all\n{}\n{}\n",
            meta_line(&meta(), "t0"),
            r#"{"timestamp":"t","type":"world_state","payload":{"future":true}}"#,
            r#"{"timestamp":"t","type":"message","payload":{"role":"overseer","text":"?","timestamp":""}}"#,
            item_line(&message(Role::User, "kept"), "t"),
        );
        let (_, parsed) = parse_session(&file).expect("parses");
        assert_eq!(parsed, vec![message(Role::User, "kept")]);
    }

    #[test]
    fn a_file_without_a_meta_line_is_none() {
        let file = format!("{}\n", item_line(&message(Role::User, "hi"), "t"));
        assert_eq!(parse_session(&file), None);
        assert_eq!(parse_session(""), None);
        assert_eq!(parse_session("garbage\n"), None);
    }

    // ===== the picker preview (docs/sessions/resume.md) =====

    #[test]
    fn preview_is_the_first_user_message_flattened() {
        let items = vec![
            message(Role::System, "notice first"),
            message(Role::User, "fix the\n  wrap   bug"),
            message(Role::User, "second question"),
        ];
        assert_eq!(preview_of(&items).as_deref(), Some("fix the wrap bug"));
    }

    #[test]
    fn a_shell_header_previews_with_its_bang() {
        let items = vec![message(Role::Shell, "cargo test")];
        assert_eq!(preview_of(&items).as_deref(), Some("! cargo test"));
    }

    #[test]
    fn a_session_with_no_user_input_has_no_preview() {
        let items = vec![
            message(Role::Assistant, "unprompted?"),
            message(Role::Error, "boom"),
        ];
        assert_eq!(preview_of(&items), None);
        assert_eq!(preview_of(&[]), None);
    }

    #[test]
    fn a_whitespace_only_user_message_is_skipped_for_the_preview() {
        // A pure-whitespace first message (a whitespace paste can reach the
        // record) must not claim the preview as an empty — and unsearchable —
        // string; the hunt continues to the next real user input.
        let items = vec![
            message(Role::User, " \n \t "),
            message(Role::User, "real question"),
        ];
        assert_eq!(preview_of(&items).as_deref(), Some("real question"));
        // Only whitespace input in the whole session ⇒ no preview at all
        // (the session never lists, same as no user input).
        assert_eq!(preview_of(&[message(Role::User, "  ")]), None);
        assert_eq!(preview_of(&[message(Role::Shell, " \n")]), None);
    }

    #[test]
    fn a_session_is_named_by_its_title_or_else_its_first_message() {
        // The picker lists a conversation under the title it had on the
        // rule, and one never named under what was asked
        // (docs/screen/thread-title.md).
        let asked = SessionSummary {
            preview: "who is the current world chess champ".into(),
            ..SessionSummary::default()
        };
        assert_eq!(asked.name(), "who is the current world chess champ");
        let titled = SessionSummary {
            title: Some("Current world chess champ".into()),
            ..asked
        };
        assert_eq!(titled.name(), "Current world chess champ");
    }

    // ===== relative_age (codex's format_relative_time) =====

    #[test]
    fn relative_age_buckets_match_codex() {
        assert_eq!(relative_age(0), "now");
        assert_eq!(relative_age(1), "1s ago");
        assert_eq!(relative_age(59), "59s ago");
        assert_eq!(relative_age(60), "1m ago");
        assert_eq!(relative_age(3_599), "59m ago");
        assert_eq!(relative_age(3_600), "1h ago");
        assert_eq!(relative_age(86_399), "23h ago");
        assert_eq!(relative_age(86_400), "1d ago");
        assert_eq!(relative_age(864_000), "10d ago");
    }

    #[test]
    fn the_long_age_spells_its_one_unit_out() {
        // The expanded `/resume` row's wording of the same buckets.
        assert_eq!(relative_age_long(0), "just now");
        assert_eq!(relative_age_long(1), "1 second ago");
        assert_eq!(relative_age_long(59), "59 seconds ago");
        assert_eq!(relative_age_long(60), "1 minute ago");
        assert_eq!(relative_age_long(3_599), "59 minutes ago");
        assert_eq!(relative_age_long(3_600), "1 hour ago");
        assert_eq!(relative_age_long(7_200), "2 hours ago");
        assert_eq!(relative_age_long(86_400), "1 day ago");
        assert_eq!(relative_age_long(864_000), "10 days ago");
    }

    // ===== the latest messages (the expanded /resume row) =====

    /// Each recent line as `(role, text)`, for comparing.
    fn recent(reader: &[u8], mid_file: bool, limit: usize) -> Vec<(Role, String)> {
        recent_lines(reader, mid_file, limit)
            .expect("an in-memory read")
            .into_iter()
            .map(|line| (line.role, line.text))
            .collect()
    }

    #[test]
    fn the_recent_lines_are_the_newest_message_lines_oldest_first() {
        // What the user and the assistant last wrote, a line at a time in
        // the order it was written: blank lines skipped, whitespace runs
        // flattened, and anything that is not their message — a tool, an
        // error, a notice, the meta — left out.
        let text = [
            meta_line(&meta(), "t0"),
            item_line(&message(Role::User, "first question"), "t"),
            item_line(&message(Role::Assistant, "one\n\ntwo   words\n"), "t"),
            heavy_tool(1_000),
            item_line(&message(Role::Error, "a failure"), "t"),
            item_line(&message(Role::System, "a notice"), "t"),
            item_line(&message(Role::User, "  follow-up\twith a tab "), "t"),
            item_line(&message(Role::Assistant, "three\nfour\nfive"), "t"),
        ]
        .join("\n");
        let line = |role, text: &str| (role, text.to_string());
        assert_eq!(
            recent(text.as_bytes(), false, 6),
            [
                line(Role::Assistant, "one"),
                line(Role::Assistant, "two words"),
                line(Role::User, "follow-up with a tab"),
                line(Role::Assistant, "three"),
                line(Role::Assistant, "four"),
                line(Role::Assistant, "five"),
            ]
        );
        assert_eq!(
            recent(text.as_bytes(), false, 2),
            [line(Role::Assistant, "four"), line(Role::Assistant, "five")]
        );
    }

    #[test]
    fn a_message_sent_from_the_middle_of_a_turn_is_among_the_recent_lines() {
        // docs/llm/persistent-mode.md *Telling the user*: a call in the file,
        // and a reply to whoever was there. A session that was left while it
        // waited may end on one.
        let call = |name: &str, status, output: &str| {
            let HistoryItem::Tool(mut call) = failed_command() else {
                unreachable!()
            };
            call.name = name.into();
            call.status = status;
            call.output = output.into();
            item_line(&HistoryItem::Tool(call), "t")
        };
        let text = [
            item_line(&message(Role::User, "release it"), "t"),
            call(
                "SendUserMessage",
                ToolStatus::Ok,
                "All green.\n\n**Publish?**",
            ),
            // One a hook blocked reached nobody, and another call may print
            // the name.
            call("SendUserMessage", ToolStatus::Failed, "Blocked by a hook"),
            call("Bash", ToolStatus::Ok, "SendUserMessage(Publish?)"),
        ]
        .join("\n");
        let lines = recent_lines(text.as_bytes(), false, 6).expect("an in-memory read");
        let read: Vec<_> = lines
            .iter()
            .map(|line| (line.role, line.text.as_str(), line.first))
            .collect();
        assert_eq!(
            read,
            [
                (Role::User, "release it", true),
                (Role::Assistant, "All green.", true),
                (Role::Assistant, "**Publish?**", false),
            ]
        );
    }

    #[test]
    fn each_recent_line_says_whether_it_opens_its_message() {
        // The row bullets where a message begins, as the transcript does; a
        // message whose start fell out of the newest lines shows only its
        // continuation.
        let text = [
            item_line(&message(Role::User, "ask\n\nmore"), "t"),
            item_line(&message(Role::Assistant, "a\nb\nc"), "t"),
        ]
        .join("\n");
        let firsts = |limit| -> Vec<bool> {
            recent_lines(text.as_bytes(), false, limit)
                .expect("an in-memory read")
                .iter()
                .map(|line| line.first)
                .collect()
        };
        assert_eq!(firsts(5), [true, false, true, false, false]);
        assert_eq!(firsts(2), [false, false]);
    }

    #[test]
    fn a_read_from_inside_the_file_steps_over_the_line_it_starts_in() {
        // The boundary reads a rollout's tail, which starts inside a line:
        // everything up to the first newline is a fragment, never a record,
        // even when what is left of it parses.
        let whole = item_line(&message(Role::User, "kept"), "t");
        let text = format!("{whole}\n{whole}\n");
        assert_eq!(recent(text.as_bytes(), true, 6).len(), 1);
        assert_eq!(recent(text.as_bytes(), false, 6).len(), 2);
    }

    #[test]
    fn a_line_that_is_not_text_is_stepped_over() {
        // A damaged line ends nothing: the lines after it still count.
        let mut bytes = item_line(&message(Role::User, "before"), "t").into_bytes();
        bytes.extend_from_slice(b"\n\xff\xfe broken\n");
        bytes.extend_from_slice(item_line(&message(Role::Assistant, "after"), "t").as_bytes());
        assert_eq!(
            recent(&bytes, false, 6),
            [
                (Role::User, "before".to_string()),
                (Role::Assistant, "after".to_string())
            ]
        );
    }

    // ===== the file path (codex's layout) =====

    #[test]
    fn rollout_rel_path_pads_and_dashes_the_stamp() {
        assert_eq!(
            rollout_rel_path((2026, 7, 6), (3, 4, 5), "1a2b-3c"),
            PathBuf::from("2026/07/06/rollout-2026-07-06T03-04-05-1a2b-3c.jsonl"),
        );
    }

    // ===== the CLI id lookup (docs/cli/cli.md) =====

    #[test]
    fn rollout_file_id_inverts_rollout_rel_path() {
        // The id the recorder embeds — including its own `-` — comes back
        // out whole, so `--resume {id}` can match the file by name alone.
        let rel = rollout_rel_path((2026, 7, 31), (9, 5, 3), "18a9f2c33d41e5b6-1a2b");
        let name = rel.file_name().and_then(|n| n.to_str()).expect("a name");
        assert_eq!(rollout_file_id(name), Some("18a9f2c33d41e5b6-1a2b"));
    }

    #[test]
    fn rollout_file_id_rejects_foreign_names() {
        // No prefix/suffix, a malformed or missing stamp, or an empty id —
        // none of these may yield an id (a garbage match would resume the
        // wrong file).
        assert_eq!(rollout_file_id("session.jsonl"), None);
        assert_eq!(rollout_file_id("rollout-notes.jsonl"), None);
        assert_eq!(rollout_file_id("rollout-2026-07-31T09-05-03-abc.txt"), None);
        assert_eq!(rollout_file_id("rollout-2026-07-31T09-05-03-.jsonl"), None);
        assert_eq!(
            rollout_file_id("rollout-2026-07-31X09-05-03-abc.jsonl"),
            None
        );
        assert_eq!(
            rollout_file_id("rollout-2026-07-31T09:05:03-abc.jsonl"),
            None
        );
        assert_eq!(
            rollout_file_id("rollout-2026-07-3aT09-05-03-abc.jsonl"),
            None
        );
        assert_eq!(
            rollout_file_id("rollout-2026-07-31T09-05-03_abc.jsonl"),
            None
        );
        assert_eq!(rollout_file_id("rollout-2026-07-31T09-05-0-a.jsonl"), None);
    }

    #[test]
    fn a_rollout_name_says_which_day_folder_it_was_filed_in() {
        // Restoring an archived session puts it back where the recorder filed
        // it, and the stamp in its name is that folder's date.
        let rel = rollout_rel_path((2026, 7, 31), (9, 5, 3), "18a9f2c33d41e5b6-1a2b");
        let name = rel.file_name().and_then(|n| n.to_str()).expect("a name");
        assert_eq!(rollout_day_dir(name).as_deref(), rel.parent());
        assert_eq!(rollout_day_dir(name), Some(PathBuf::from("2026/07/31")));
        // A name without the recorded stamp has no folder to go back to.
        assert_eq!(rollout_day_dir("rollout-notes.jsonl"), None);
        assert_eq!(
            rollout_day_dir("rollout-2026-07-31X09-05-03-abc.jsonl"),
            None
        );
    }

    // ===== the --continue pick (docs/cli/cli.md) =====

    fn summary(path: &str, updated: u64, cwd: &str) -> SessionSummary {
        SessionSummary {
            path: PathBuf::from(path),
            updated_secs: updated,
            created_secs: updated,
            cwd: cwd.into(),
            preview: "hi".into(),
            ..SessionSummary::default()
        }
    }

    #[test]
    fn latest_for_cwd_picks_the_newest_updated_matching_row() {
        // Ages are seconds-AGO: the newest session is the SMALLEST value.
        let sessions = vec![
            summary("/s/old.jsonl", 500, "/home/user/repo"),
            summary("/s/other.jsonl", 10, "/elsewhere"),
            summary("/s/new.jsonl", 60, "/home/user/repo"),
        ];
        assert_eq!(
            latest_for_cwd(&sessions, "/home/user/repo"),
            Some(Path::new("/s/new.jsonl")),
        );
    }

    #[test]
    fn latest_for_cwd_is_none_without_a_matching_cwd() {
        // Another directory's sessions never continue here (and an empty
        // scan continues nothing) — the caller errors out instead.
        let sessions = vec![summary("/s/a.jsonl", 5, "/elsewhere")];
        assert_eq!(latest_for_cwd(&sessions, "/home/user/repo"), None);
        assert_eq!(latest_for_cwd(&[], "/home/user/repo"), None);
    }

    // ===== background shells (docs/tools/background.md) =====

    #[test]
    fn a_backgrounded_tool_round_trips_its_status() {
        let tool = HistoryItem::Tool(ToolCall {
            name: "Bash".into(),
            args: "ping -c 200 x.com".into(),
            status: ToolStatus::Backgrounded,
            output: "Command running in the background. Output is streaming to /tmp/a0/s1/bash_1.output.".into(),
            timestamp: "03:20 PM".into(),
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
        });
        let line = item_line(&tool, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["payload"]["backgrounded"], true);
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&tool))).expect("parses");
        assert_eq!(parsed, vec![tool]);
    }

    #[test]
    fn a_normal_tool_line_omits_the_backgrounded_field() {
        // Files written before the feature keep their exact shape — and old
        // lines (without the field) still parse as not-backgrounded.
        let tool = HistoryItem::Tool(ToolCall {
            name: "Bash".into(),
            args: "ls".into(),
            status: ToolStatus::Ok,
            output: "Exit code: 0".into(),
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
        });
        let line = item_line(&tool, "t");
        assert!(
            !line.contains("backgrounded"),
            "the field is skipped when false: {line}"
        );
        let old_line = r#"{"timestamp":"t","type":"tool","payload":{"name":"Bash","args":"ls","ok":true,"output":"Exit code: 0","timestamp":"","shell":false,"truncated":false}}"#;
        let text = format!("{}\n{old_line}\n", meta_line(&meta(), "t0"));
        let (_, parsed) = parse_session(&text).expect("parses");
        assert_eq!(parsed, vec![tool]);
    }

    #[test]
    fn a_background_notice_round_trips() {
        let notice = HistoryItem::Background(crate::app::BackgroundNotice {
            kind: BgKind::Shell,
            description: "Ping x.com 200 times".into(),
            id: "bash_1".into(),
            code: Some(0),
            stopper: None,
            output_tail: "64 bytes from x.com\n200 packets transmitted".into(),
            answers: None,
            note: None,
            origin: None,
            waiting: false,
            timestamp: "03:21 PM".into(),
        });
        let line = item_line(&notice, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "background");
        assert_eq!(value["payload"]["id"], "bash_1");
        assert!(
            !line.contains("origin"),
            "a main-conversation notice keeps the pre-origin shape: {line}"
        );
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&notice))).expect("parses");
        assert_eq!(parsed, vec![notice]);
    }

    #[test]
    fn a_subagent_launched_notice_round_trips_its_origin() {
        // The launcher label persists so a /resume still shows whose shell
        // it was (docs/agents/agent-tool.md).
        let notice = HistoryItem::Background(crate::app::BackgroundNotice {
            kind: BgKind::Shell,
            description: "Count 1-100".into(),
            id: "b12345678".into(),
            code: Some(0),
            stopper: None,
            output_tail: "100".into(),
            answers: None,
            note: None,
            origin: Some("general-purpose".into()),
            waiting: false,
            timestamp: String::new(),
        });
        let line = item_line(&notice, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["payload"]["origin"], "general-purpose");
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&notice))).expect("parses");
        assert_eq!(parsed, vec![notice]);
    }

    #[test]
    fn a_killed_signal_notice_round_trips_the_none_code() {
        let notice = HistoryItem::Background(crate::app::BackgroundNotice {
            kind: BgKind::Shell,
            description: "sleep 100".into(),
            id: "bash_2".into(),
            code: None,
            stopper: Some(crate::background::Stopper::User),
            output_tail: String::new(),
            answers: None,
            note: None,
            origin: None,
            waiting: false,
            timestamp: String::new(),
        });
        let line = item_line(&notice, "t");
        assert!(
            !line.contains("by_agent") && !line.contains("note"),
            "the record it always had: {line}"
        );
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&notice))).expect("parses");
        assert_eq!(parsed, vec![notice]);
    }

    #[test]
    fn a_notice_keeps_who_stopped_its_shell_and_what_the_model_was_told() {
        // Both are in the note the model read, which a resumed conversation
        // repeats word for word.
        let notice = HistoryItem::Background(crate::app::BackgroundNotice {
            kind: BgKind::Shell,
            description: "npm run dev".into(),
            id: "b1".into(),
            code: None,
            stopper: Some(crate::background::Stopper::Agent),
            output_tail: "ready".into(),
            answers: None,
            note: Some("Note: it left something running.".into()),
            origin: None,
            waiting: false,
            timestamp: String::new(),
        });
        let line = item_line(&notice, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["payload"]["killed"], true);
        assert_eq!(value["payload"]["by_agent"], true);
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&notice))).expect("parses");
        assert_eq!(parsed, vec![notice]);
    }

    #[test]
    fn a_waiting_notice_round_trips_and_an_ending_one_keeps_its_shape() {
        // A session that stopped to ask for input (docs/tools/bash-tools.md) keeps
        // saying so after a `/resume`; a completion's record stays as it was.
        let waiting = HistoryItem::Background(crate::app::BackgroundNotice {
            kind: BgKind::Shell,
            description: "npm create vite".into(),
            id: "b1".into(),
            code: None,
            stopper: None,
            output_tail: "Ok to proceed? (y)".into(),
            answers: None,
            note: None,
            origin: None,
            waiting: true,
            timestamp: String::new(),
        });
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&waiting))).expect("parses");
        assert_eq!(parsed, vec![waiting]);
        let ended = HistoryItem::Background(crate::app::BackgroundNotice {
            kind: BgKind::Shell,
            description: "sleep 1".into(),
            id: "b2".into(),
            code: Some(0),
            stopper: None,
            output_tail: String::new(),
            answers: None,
            note: None,
            origin: None,
            waiting: false,
            timestamp: String::new(),
        });
        assert!(!item_line(&ended, "t").contains("waiting"));
    }

    #[test]
    fn a_servers_tasks_notice_round_trips_and_a_shells_keeps_its_shape() {
        // The end of a call an MCP server kept as a task
        // (docs/extensions/mcp-tasks.md): the model goes on reading it as
        // that. To a build that knows no tasks it is a command that ended.
        let task = HistoryItem::Background(crate::app::BackgroundNotice {
            kind: BgKind::McpTask,
            description: "docs - render".into(),
            id: "mvyo7tkbe".into(),
            code: Some(1),
            stopper: None,
            output_tail: "No such page.".into(),
            answers: None,
            note: None,
            origin: None,
            waiting: false,
            timestamp: String::new(),
        });
        let value: serde_json::Value =
            serde_json::from_str(&item_line(&task, "t")).expect("valid JSON");
        assert_eq!(value["type"], "background");
        assert_eq!(value["payload"]["mcp_task"], true);
        assert_eq!(value["payload"]["code"], 1);
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&task))).expect("parses");
        assert_eq!(parsed, vec![task.clone()]);
        assert!(
            value["payload"].get("answers").is_none(),
            "it asked nothing"
        );
        let HistoryItem::Background(notice) = task else {
            unreachable!()
        };
        let shell = HistoryItem::Background(crate::app::BackgroundNotice {
            kind: BgKind::Shell,
            ..notice.clone()
        });
        assert!(!item_line(&shell, "t").contains("mcp_task"));
        // What the user answered on the way is there again after a resume.
        let answered = HistoryItem::Background(crate::app::BackgroundNotice {
            answers: Some("User accepted “Deploy it?”".into()),
            ..notice
        });
        let file = file_of(std::slice::from_ref(&answered));
        let (_, parsed) = parse_session(&file).expect("parses");
        assert_eq!(parsed, vec![answered]);
    }

    #[test]
    fn summary_shells_are_not_persisted() {
        // A resumed session's shells are gone — the parsed summary must not
        // claim they still run.
        let summary = HistoryItem::Summary(TurnSummary {
            verb: STATUS_VERBS[0].done,
            secs: 22,
            timestamp: String::new(),
            shells: 3,
            mcp_tasks: 0,
            tokens: 0,
            estimated: 0,
            cached: 0,
            cache_write: 0,
            finished_at: None,
        });
        let line = item_line(&summary, "t");
        assert!(!line.contains("shells"), "not recorded: {line}");
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&summary))).expect("parses");
        let HistoryItem::Summary(parsed) = &parsed[0] else {
            panic!("a summary parses back");
        };
        assert_eq!(parsed.shells, 0);
    }

    #[test]
    fn summary_usage_round_trips() {
        // The real billed tokens are a fact of the turn (unlike the transient
        // shells count) — a resumed transcript keeps them
        // (docs/llm/prompt-caching.md).
        let summary = HistoryItem::Summary(TurnSummary {
            verb: STATUS_VERBS[1].done,
            secs: 9,
            timestamp: String::new(),
            shells: 0,
            mcp_tasks: 0,
            tokens: 8_203,
            estimated: 0,
            cached: 8_063,
            cache_write: 1_204,
            finished_at: None,
        });
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&summary))).expect("parses");
        assert_eq!(parsed, vec![summary]);
    }

    #[test]
    fn an_interrupted_summarys_estimate_round_trips() {
        // The share no usage frame reported (docs/input/interrupt.md) is part of
        // the record, so a resumed interrupted turn keeps its `≈`.
        let summary = HistoryItem::Summary(TurnSummary {
            verb: STATUS_VERBS[0].done,
            secs: 8,
            timestamp: String::new(),
            shells: 0,
            mcp_tasks: 0,
            tokens: 20_000,
            estimated: 4_300,
            cached: 8_000,
            cache_write: 0,
            finished_at: None,
        });
        let (_, parsed) = parse_session(&file_of(std::slice::from_ref(&summary))).expect("parses");
        assert_eq!(parsed, vec![summary]);
    }

    #[test]
    fn a_summary_with_nothing_estimated_writes_the_line_it_always_did() {
        // Every finished turn estimates nothing, and its line keeps the shape
        // older builds wrote and read.
        let summary = HistoryItem::Summary(TurnSummary {
            verb: STATUS_VERBS[0].done,
            secs: 3,
            timestamp: String::new(),
            shells: 0,
            mcp_tasks: 0,
            tokens: 900,
            estimated: 0,
            cached: 0,
            cache_write: 0,
            finished_at: None,
        });
        let file = file_of(std::slice::from_ref(&summary));
        assert!(!file.contains("estimated"), "{file}");
    }

    #[test]
    fn a_summary_line_recorded_before_usage_existed_still_parses() {
        // Rollouts written by older builds have no tokens/cached keys — they
        // load with zeroes, never an error.
        let mut text = format!("{}\n", meta_line(&meta(), "t"));
        text.push_str(
            "{\"timestamp\":\"t\",\"type\":\"summary\",\"payload\":{\"verb\":\"Done\",\"secs\":4,\"timestamp\":\"\"}}\n",
        );
        let (_, parsed) = parse_session(&text).expect("an old line parses");
        let HistoryItem::Summary(parsed) = &parsed[0] else {
            panic!("a summary parses back");
        };
        assert_eq!((parsed.tokens, parsed.cached), (0, 0));
        assert_eq!(parsed.secs, 4);
        assert_eq!(parsed.finished_at, None, "no finish time was recorded");
    }

    #[test]
    fn a_summarys_finish_time_round_trips() {
        // When the turn finished is a fact of it: a resumed receipt still
        // says it (docs/screen/status-indicator.md *The finish time*).
        let summary = HistoryItem::Summary(TurnSummary {
            verb: STATUS_VERBS[0].done,
            secs: 3,
            timestamp: "11:14 PM".into(),
            shells: 0,
            mcp_tasks: 0,
            tokens: 0,
            estimated: 0,
            cached: 0,
            cache_write: 0,
            finished_at: Some(1_797_635_645),
        });
        let file = file_of(std::slice::from_ref(&summary));
        assert!(file.contains("\"finished_at\":1797635645"), "{file}");
        let (_, parsed) = parse_session(&file).expect("parses");
        assert_eq!(parsed, vec![summary]);
    }

    #[test]
    fn a_summary_without_a_finish_time_writes_the_line_it_always_did() {
        let summary = HistoryItem::Summary(TurnSummary {
            verb: STATUS_VERBS[0].done,
            secs: 3,
            timestamp: String::new(),
            shells: 0,
            mcp_tasks: 0,
            tokens: 0,
            estimated: 0,
            cached: 0,
            cache_write: 0,
            finished_at: None,
        });
        let file = file_of(std::slice::from_ref(&summary));
        assert!(!file.contains("finished_at"), "{file}");
    }

    #[test]
    fn agent_records_round_trip() {
        let group = HistoryItem::AgentGroup(AgentGroup {
            background: true,
            agents: vec![AgentGroupEntry {
                id: "a1".into(),
                description: "Fetch Warsaw".into(),
                agent_type: "general-purpose".into(),
                prompt: "weather?".into(),
                status: AgentStatus::Done,
                tool_uses: 2,
                tokens: 1600,
                secs: 39,
                result: "19°C".into(),
                tool_headers: vec!["Bash(curl)".into()],
                output: "launched".into(),
                call_id: None,
                position: None,
                arguments: None,
            }],
            timestamp: "t".into(),
            batch: None,
        });
        let notice = HistoryItem::AgentNotice(AgentNotice {
            id: "a1".into(),
            description: "Fetch Warsaw".into(),
            status: AgentStatus::Interrupted,
            secs: 12,
            result: String::new(),
            timestamp: "t".into(),
            user_messages: vec!["also check Manila".into()],
            resumed: false,
        });
        let text = format!(
            "{}\n{}\n{}\n",
            meta_line(&meta(), "s"),
            item_line(&group, "s"),
            item_line(&notice, "s"),
        );
        let (_, items) = parse_session(&text).expect("parses");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0], group);
        assert_eq!(items[1], notice);
        // A notice naming no user messages writes no field — the shape every
        // rollout older than it has, which reads back as naming none.
        let HistoryItem::AgentNotice(plain) = &notice else {
            unreachable!()
        };
        let plain = HistoryItem::AgentNotice(AgentNotice {
            user_messages: Vec::new(),
            ..plain.clone()
        });
        let line = item_line(&plain, "s");
        assert!(!line.contains("user_messages"), "{line}");
        let (_, items) =
            parse_session(&format!("{}\n{line}\n", meta_line(&meta(), "s"))).expect("parses");
        assert_eq!(items, [plain]);
        // A still-running recorded status reads back as interrupted (agents
        // don't survive a session).
        let running = item_line(
            &HistoryItem::AgentGroup(AgentGroup {
                background: true,
                agents: vec![AgentGroupEntry {
                    status: AgentStatus::Running,
                    ..match &group {
                        HistoryItem::AgentGroup(g) => g.agents[0].clone(),
                        _ => unreachable!(),
                    }
                }],
                timestamp: "t".into(),
                batch: None,
            }),
            "s",
        );
        let text = format!("{}\n{running}\n", meta_line(&meta(), "s"));
        let (_, items) = parse_session(&text).expect("parses");
        let HistoryItem::AgentGroup(g) = &items[0] else {
            panic!()
        };
        assert_eq!(g.agents[0].status, AgentStatus::Interrupted);
    }

    #[test]
    fn a_resume_notice_round_trips_with_how_the_run_before_it_ended() {
        // The note that the user started a settled agent again
        // (docs/agents/agent-tools.md) keeps its kind and the outcome the lead last
        // heard, so a resumed session replays the same note.
        let resumed = HistoryItem::AgentNotice(AgentNotice {
            id: "a1".into(),
            description: "Build the frontend".into(),
            status: AgentStatus::Failed,
            secs: 0,
            result: String::new(),
            timestamp: "t".into(),
            user_messages: vec!["carry on".into()],
            resumed: true,
        });
        let line = item_line(&resumed, "s");
        assert!(line.contains("\"resumed\":true"), "{line}");
        let (_, items) =
            parse_session(&format!("{}\n{line}\n", meta_line(&meta(), "s"))).expect("parses");
        assert_eq!(items, std::slice::from_ref(&resumed));
        // A completion notice writes no field — the shape every older rollout
        // has, which reads back as a completion.
        let HistoryItem::AgentNotice(notice) = &resumed else {
            unreachable!()
        };
        let completion = HistoryItem::AgentNotice(AgentNotice {
            resumed: false,
            ..notice.clone()
        });
        let line = item_line(&completion, "s");
        assert!(!line.contains("resumed"), "{line}");
        let (_, items) =
            parse_session(&format!("{}\n{line}\n", meta_line(&meta(), "s"))).expect("parses");
        assert_eq!(items, [completion]);
    }
    // ===== the session's own model (docs/sessions/session-model.md) =====

    fn selection() -> ModelSelection {
        ModelSelection::new("openrouter", "vendor/model-1")
            .with_vision(Some(true))
            .with_context(Some(128_000))
    }

    #[test]
    fn model_line_is_a_tagged_json_line_carrying_the_selection() {
        let line = model_line(&selection(), "t9");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "model");
        assert_eq!(value["timestamp"], "t9");
        assert_eq!(value["payload"]["provider"], "openrouter");
        assert_eq!(value["payload"]["model"], "vendor/model-1");
        assert_eq!(value["payload"]["vision"], true);
        assert_eq!(value["payload"]["context"], 128_000);
        assert!(
            value["payload"].get("thinking").is_none(),
            "an unknown fact stays off the line — config.json's own rule: {line}"
        );
        assert!(!line.contains('\n'));
    }

    #[test]
    fn parse_model_reads_the_newest_record_back_whole() {
        // A `/model` switch (or a Ctrl+T cycle, or the probe's answer)
        // APPENDS a record rather than rewriting the file, so the LAST one is
        // the session's model — with everything the session learned about it
        // (the thinking blob included) round-tripped.
        let first = ModelSelection::new("p", "old");
        let last = selection().with_thinking(Some(ThinkingSettings::unsupported()));
        let mut text = file_of(&[message(Role::User, "hi")]);
        text.push_str(&model_line(&first, "t"));
        text.push('\n');
        text.push_str(&item_line(&message(Role::Assistant, "yo"), "t"));
        text.push('\n');
        text.push_str(&model_line(&last, "t"));
        text.push('\n');
        assert_eq!(parse_model(&text), Some(last));
    }

    #[test]
    fn a_file_without_a_model_record_has_no_session_model() {
        // A rollout recorded on the dummy, or by a build from before the
        // record existed: nothing to restore — the session keeps its model.
        assert_eq!(parse_model(&file_of(&[message(Role::User, "hi")])), None);
        assert_eq!(parse_model(""), None);
        assert_eq!(parse_model("not json\n{\"type\":\"model\"}\n"), None);
    }

    #[test]
    fn parse_model_reads_a_record_naming_the_legacy_chatgpt_id_as_the_renamed_provider() {
        // A rollout recorded before the ChatGPT Codex provider was renamed
        // says `openai_chatgpt`; resuming it lands on the same provider
        // rather than on a `Can't resume on openai_chatgpt` toast
        // (docs/providers/chatgpt.md).
        let line = model_line(&selection(), "t").replace("\"openrouter\"", "\"openai_chatgpt\"");
        assert!(line.contains("openai_chatgpt"), "{line}");
        let text = format!("{}{line}\n", file_of(&[message(Role::User, "hi")]));
        let parsed = parse_model(&text).expect("the record parses");
        assert_eq!(parsed.provider, "chatgpt_codex");
        assert_eq!(parsed.model, selection().model);
    }

    #[test]
    fn model_lines_are_invisible_to_the_transcript_and_checkpoint_parses() {
        // The checkpoint rule: a sidecar record among the items must not
        // become a history item, and the other sidecar must not see it.
        let items = vec![message(Role::User, "hi"), message(Role::Assistant, "yo")];
        let mut text = file_of(&items);
        text.push_str(&model_line(&selection(), "t"));
        text.push('\n');
        let (_, parsed) = parse_session(&text).expect("parses");
        assert_eq!(
            parsed, items,
            "the model record doesn't leak into the transcript"
        );
        assert!(parse_checkpoints(&text).is_empty());
    }

    // ===== the conversation's goal (docs/slash-commands/goal.md) =====

    #[test]
    fn the_goal_and_its_clear_are_distinct_rollout_records() {
        // A clear needs its own tag. A missing or malformed goal payload
        // must never look like a request to erase a good snapshot.
        for record in [
            r#"{"timestamp":"t","type":"goal","payload":{"objective":"Read\nand report","status":"paused","tokens_used":17,"time_used_ms":1200,"token_budget":42}}"#,
            r#"{"timestamp":"t","type":"goal_cleared"}"#,
        ] {
            let item = parse_line(record).expect("a goal change must survive the rollout reader");
            let written = line("t", item);
            assert!(!written.contains('\n'));
            let json = |s: &str| serde_json::from_str::<serde_json::Value>(s).expect("JSON");
            assert_eq!(json(&written), json(record));
        }
        assert!(parse_line(r#"{"timestamp":"t","type":"goal"}"#).is_none());
    }

    #[test]
    fn a_rollout_keeps_the_last_valid_goal_without_shifting_history_or_usage() {
        let read = |text: &str| {
            parse_rollout(text.as_bytes())
                .expect("read")
                .expect("a rollout")
        };
        let items = vec![message(Role::User, "Audit")];
        let mut text = file_of(&items);
        assert_eq!(read(&text).goal, None, "an older file");

        let mut goal = Goal::new("Read the report".into());
        text.push_str(&goal_line(Some(&goal), "t"));
        text.push('\n');
        goal.objective = "Check \"éxample\"\nand report".into();
        goal.status = crate::goal::GoalStatus::Paused;
        goal.tokens_used = 17;
        goal.time_used_ms = 1200;
        goal.token_budget = Some(42);
        let valid = goal_line(Some(&goal), "t");
        let usage = request(1, 15, 2);
        for line in [
            valid.clone(),
            usage_line(&usage, "t"),
            valid.replace("paused", "unknown"),
            valid.replace("\"token_budget\":42", "\"token_budget\":0"),
            goal_line(Some(&Goal::new("  ".into())), "t"),
            r#"{"timestamp":"t","type":"goal"}"#.into(),
        ] {
            text.push_str(&line);
            text.push('\n');
        }
        text.push_str(r#"{"timestamp":"t","type":"goal","payload":"#);
        let rollout = read(&text);
        assert!(rollout.torn);
        assert_eq!(rollout.goal.as_ref(), Some(&goal));
        assert_eq!(rollout.items, items);
        assert_eq!(rollout.usage, vec![usage]);

        text.push('\n');
        text.push_str(&goal_line(None, "t"));
        assert_eq!(read(&text).goal, None, "the clear wins");
        text.push('\n');
        text.push_str(&valid);
        assert_eq!(read(&text).goal, Some(goal), "set again after clearing");
    }

    // ===== the thread title (docs/screen/thread-title.md) =====

    #[test]
    fn a_title_line_is_a_tagged_json_line_carrying_the_title() {
        let line = thread_title_line("World chess champion", "t9");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "thread_title");
        assert_eq!(value["timestamp"], "t9");
        assert_eq!(value["payload"]["title"], "World chess champion");
        assert!(!line.contains('\n'));
    }

    #[test]
    fn the_newest_title_record_names_the_conversation() {
        // A changed title APPENDS a record, the model's rule, so the last one
        // is the conversation's name.
        let mut text = file_of(&[message(Role::User, "hi")]);
        for title in ["World chess champion", "Fix the login timeout"] {
            text.push_str(&thread_title_line(title, "t"));
            text.push('\n');
            text.push_str(&item_line(&message(Role::User, "more"), "t"));
            text.push('\n');
        }
        assert_eq!(
            parse_thread_title(&text).as_deref(),
            Some("Fix the login timeout")
        );
        let rollout = parse_rollout(text.as_bytes())
            .expect("reads")
            .expect("a meta line");
        assert_eq!(rollout.title.as_deref(), Some("Fix the login timeout"));
    }

    #[test]
    fn a_file_without_a_title_record_has_no_title() {
        // A file from before the record, or a conversation never named: it
        // resumes untitled until its next message.
        assert_eq!(
            parse_thread_title(&file_of(&[message(Role::User, "hi")])),
            None
        );
        assert_eq!(
            parse_thread_title(r#"{"timestamp":"t","type":"thread_title"}"#),
            None
        );
    }

    #[test]
    fn title_lines_are_invisible_to_the_transcript_and_the_other_sidecars() {
        let items = vec![message(Role::User, "hi"), message(Role::Assistant, "yo")];
        let mut text = file_of(&items);
        text.push_str(&thread_title_line("Say hello", "t"));
        text.push('\n');
        let (_, parsed) = parse_session(&text).expect("parses");
        assert_eq!(parsed, items, "the title doesn't leak into the transcript");
        assert!(parse_checkpoints(&text).is_empty());
        assert!(parse_usage(&text).is_empty());
        assert_eq!(parse_model(&text), None);
    }

    #[test]
    fn a_rollout_says_how_far_from_its_end_its_newest_title_starts() {
        // The recorder keeps the newest title line within reach of the end
        // (docs/screen/thread-title.md), and a resume hands it the distance
        // its own read measured: that line and everything after it.
        let head = file_of(&[message(Role::User, "hi")]);
        let older = format!("{}\n", thread_title_line("Say hello", "t"));
        let newest = format!("{}\n", thread_title_line("World chess champion", "t"));
        let after = format!("{}\n", item_line(&message(Role::User, "more"), "t"));
        let text = format!("{head}{older}{after}{newest}{after}");
        let rollout = parse_rollout(text.as_bytes())
            .expect("reads")
            .expect("a meta line");
        assert_eq!(rollout.title_reach, (newest.len() + after.len()) as u64);
        let untitled = parse_rollout(head.as_bytes())
            .expect("reads")
            .expect("a meta line");
        assert_eq!(untitled.title_reach, 0, "no title, nothing to reach");
    }

    // ===== the title in /resume (docs/screen/thread-title.md) =====

    #[test]
    fn the_newest_title_in_a_tail_names_the_session() {
        // What the picker lists a session under: the last title record in
        // the window, past the items, usage and other sidecars after it.
        let text = [
            meta_line(&meta(), "t0"),
            item_line(&message(Role::User, "who is the champ"), "t"),
            thread_title_line("World chess champion", "t"),
            item_line(&message(Role::User, "plan a trip"), "t"),
            thread_title_line("Plan hiking trip to alps", "t"),
            heavy_tool(1_000),
            usage_line(&request(4, 10, 1), "t"),
            model_line(&selection(), "t"),
        ]
        .join("\n");
        assert_eq!(
            newest_title(text.as_bytes(), false).as_deref(),
            Some("Plan hiking trip to alps")
        );
        let unnamed = file_of(&[message(Role::User, "hi")]);
        assert_eq!(newest_title(unnamed.as_bytes(), false), None, "never named");
        assert_eq!(newest_title(b"", false), None);
    }

    #[test]
    fn a_tail_read_from_inside_the_file_steps_over_the_line_it_starts_in() {
        // The boundary reads a rollout's last bytes, which start inside a
        // line: up to the first newline is a fragment, never a record — even
        // a whole title line, which the boundary keeps by starting its read a
        // byte earlier.
        let title = thread_title_line("Say hello", "t");
        let text = format!("{title}\n{}\n", item_line(&message(Role::User, "hi"), "t"));
        assert_eq!(newest_title(text.as_bytes(), true), None);
        assert_eq!(
            newest_title(text.as_bytes(), false).as_deref(),
            Some("Say hello")
        );
    }

    #[test]
    fn only_a_title_record_names_the_session() {
        // A message quoting a title line, a malformed record, a line that
        // isn't text and a torn tail are none of them a name: the record
        // before them still is.
        let quoted = thread_title_line("Not the name", "t");
        let mut bytes = format!("{}\n", thread_title_line("The name", "t")).into_bytes();
        bytes.extend_from_slice(item_line(&message(Role::User, &quoted), "t").as_bytes());
        bytes.extend_from_slice(
            b"\n{\"timestamp\":\"t\",\"type\":\"thread_title\",\"payload\":{}}\n",
        );
        bytes.extend_from_slice(b"\xff\xfe \"thread_title\"\n");
        bytes.extend_from_slice(&quoted.as_bytes()[..quoted.len() / 2]);
        assert_eq!(newest_title(&bytes, false).as_deref(), Some("The name"));
    }

    #[test]
    fn a_title_read_from_a_tail_is_cleaned_as_a_resumed_one_is() {
        // A file edited by hand can't put a control sequence in the list,
        // and a newest record that cleans to nothing names nothing — as it
        // would name nothing on the rule (docs/screen/thread-title.md).
        let raw = "\u{1b}[31mWorld\u{202e} chess\n\"champion\".";
        let text = format!("{}\n", thread_title_line(raw, "t"));
        let cleaned = newest_title(text.as_bytes(), false);
        assert_eq!(cleaned, crate::thread_title::clean_title(raw));
        assert!(
            cleaned
                .as_deref()
                .is_some_and(|title| !title.contains('\u{1b}')),
            "{cleaned:?}"
        );
        let blank = format!(
            "{}\n{}\n",
            thread_title_line("An older name", "t"),
            thread_title_line(" \n\t ", "t")
        );
        assert_eq!(newest_title(blank.as_bytes(), false), None);
    }

    // ===== finished background shells (docs/tools/background.md) =====

    /// A subagent's test run that failed, with something to say in every
    /// field of its record.
    fn finished_shell() -> BackgroundShell {
        BackgroundShell {
            id: "bvyo7tkbe".into(),
            kind: BgKind::Shell,
            command: "cargo test --lib \\\n  -- \"parser\"".into(),
            description: Some("Run the parser's tests".into()),
            from_model: true,
            origin: Some(BgOrigin {
                agent_id: "a7k2m9x4q".into(),
                agent_type: "explore".into(),
            }),
            output: "running 3 tests\n\ntest parser::empty ... FAILED".into(),
            output_trimmed: true,
            is_screen: true,
            most_lines: 3,
            runtime: Duration::from_millis(90_250),
            ended: Some(ShellEnd {
                code: Some(101),
                killed: false,
                at: Some(1_766_677_000),
            }),
        }
    }

    /// The shells a resume of the file `text` brings back.
    fn shells_in(text: &str) -> Vec<BackgroundShell> {
        parse_rollout(text.as_bytes())
            .expect("reads")
            .expect("a meta line")
            .shells
    }

    #[test]
    fn a_finished_shell_round_trips_through_its_line() {
        let line = background_shell_line(&finished_shell(), "t9");
        assert!(!line.contains('\n'), "one line of JSONL: {line}");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "background_shell");
        assert_eq!(value["timestamp"], "t9");
        assert_eq!(value["payload"]["exit_code"], 101);
        assert_eq!(value["payload"]["duration_ms"], 90_250);
        assert_eq!(value["payload"]["agent"], "a7k2m9x4q");
        let text = format!("{}{line}\n", file_of(&[]));
        assert_eq!(shells_in(&text), [finished_shell()]);
    }

    #[test]
    fn a_shells_line_leaves_out_what_there_is_none_of() {
        // A `!` command stopped before it printed anything.
        let stopped = BackgroundShell {
            description: None,
            from_model: false,
            origin: None,
            output: String::new(),
            output_trimmed: false,
            is_screen: false,
            most_lines: 0,
            ended: Some(ShellEnd {
                code: None,
                killed: true,
                at: None,
            }),
            ..finished_shell()
        };
        let line = background_shell_line(&stopped, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        let payload = value["payload"].as_object().expect("an object");
        let mut keys: Vec<&str> = payload.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["command", "duration_ms", "id", "killed"]);
        let text = format!("{}{line}\n", file_of(&[]));
        assert_eq!(shells_in(&text), [stopped]);
    }

    #[test]
    fn a_finished_task_round_trips_as_one() {
        let task = BackgroundShell {
            kind: BgKind::McpTask,
            command: "docs - render".into(),
            ..finished_shell()
        };
        let line = background_shell_line(&task, "t");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["payload"]["mcp_task"], true);
        let text = format!("{}{line}\n", file_of(&[]));
        assert_eq!(shells_in(&text), [task]);
        assert!(!background_shell_line(&finished_shell(), "t").contains("mcp_task"));
    }

    // ===== the tasks MCP servers go on with (docs/extensions/mcp-tasks.md) =====

    fn ticket(id: &str) -> McpTaskTicket {
        McpTaskTicket {
            id: id.into(),
            server: "docs".into(),
            tool: "render".into(),
            task: "t-1".into(),
            connection: "sha256:ab".into(),
            created_at: Some(1_700_000_001),
            started_at: 1_700_000_000,
        }
    }

    fn tasks_in(text: &str) -> Vec<McpTaskTicket> {
        parse_rollout(text.as_bytes())
            .expect("read")
            .expect("a rollout")
            .tasks
    }

    #[test]
    fn a_servers_task_is_on_file_until_it_is_over() {
        let line = mcp_task_line(&ticket("m1"), "t9");
        let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON");
        assert_eq!(value["type"], "mcp_task");
        assert_eq!(value["timestamp"], "t9");
        assert_eq!(
            value["payload"],
            serde_json::json!({
                "id": "m1",
                "server": "docs",
                "tool": "render",
                "task": "t-1",
                "connection": "sha256:ab",
                "created_at": 1_700_000_001,
                "started_at": 1_700_000_000
            })
        );
        let mut text = file_of(&[message(Role::User, "hi")]);
        for id in ["m1", "m2"] {
            text.push_str(&mcp_task_line(&ticket(id), "t"));
            text.push('\n');
        }
        assert_eq!(tasks_in(&text), [ticket("m1"), ticket("m2")]);
        let over = BackgroundShell {
            id: "m1".into(),
            kind: BgKind::McpTask,
            ..finished_shell()
        };
        text.push_str(&background_shell_line(&over, "t"));
        text.push('\n');
        assert_eq!(tasks_in(&text), [ticket("m2")]);
        // No part of what was said, and nothing an older build trips on.
        let (_, items) = parse_session(&text).expect("parses");
        assert_eq!(items, [message(Role::User, "hi")]);
    }

    /// Its server may not say when it created it.
    #[test]
    fn a_task_nobody_knows_the_age_of_is_on_file_too() {
        let task = McpTaskTicket {
            created_at: None,
            ..ticket("m1")
        };
        let line = mcp_task_line(&task, "t");
        assert!(!line.contains("created_at"), "{line}");
        assert_eq!(tasks_in(&format!("{}{line}\n", file_of(&[]))), [task]);
    }

    #[test]
    fn a_rollout_brings_back_only_so_many_tasks() {
        // Each is asked after on a thread of its own.
        let mut text = file_of(&[]);
        for i in 0..70 {
            text.push_str(&mcp_task_line(&ticket(&format!("m{i}")), "t"));
            text.push('\n');
        }
        let ids: Vec<String> = tasks_in(&text).into_iter().map(|task| task.id).collect();
        let newest: Vec<String> = (6..70).map(|i| format!("m{i}")).collect();
        assert_eq!(ids, newest, "the newest, in file order");
    }

    #[test]
    fn a_rollout_brings_back_the_newest_shells_as_many_as_are_listed() {
        // Every shell that ended has a line, and the ↓ manager lists 64: a
        // resume holds no more than those.
        let mut text = file_of(&[message(Role::User, "hi")]);
        for i in 0..70 {
            let shell = BackgroundShell {
                id: format!("b{i}"),
                ..finished_shell()
            };
            text.push_str(&background_shell_line(&shell, "t"));
            text.push('\n');
        }
        let ids: Vec<String> = shells_in(&text).into_iter().map(|s| s.id).collect();
        let newest: Vec<String> = (6..70).map(|i| format!("b{i}")).collect();
        assert_eq!(ids, newest, "in file order");
    }

    #[test]
    fn shell_lines_are_invisible_to_the_transcript_and_the_other_sidecars() {
        let items = vec![message(Role::User, "hi"), message(Role::Assistant, "yo")];
        let mut text = file_of(&items);
        text.push_str(&background_shell_line(&finished_shell(), "t"));
        text.push('\n');
        assert_eq!(shells_in(&text).len(), 1);
        let (_, parsed) = parse_session(&text).expect("parses");
        assert_eq!(parsed, items, "the shell doesn't leak into the transcript");
        assert!(parse_checkpoints(&text).is_empty());
        assert!(parse_usage(&text).is_empty());
        assert_eq!(parse_model(&text), None);
        assert_eq!(parse_thread_title(&text), None);
    }

    // ===== one pass over the file (docs/performance/memory.md) =====

    /// The four readers exactly as they were before [`parse_rollout`]: each
    /// a pass of its own over the whole text — the oracle the one pass is
    /// held to.
    mod before {
        use super::super::*;

        pub(super) fn parse_session(text: &str) -> Option<(SessionMeta, Vec<HistoryItem>)> {
            let mut meta: Option<SessionMeta> = None;
            let mut items = Vec::new();
            for line in text.lines() {
                match parse_line(line) {
                    Some(ItemRecord::SessionMeta(parsed)) => {
                        meta.get_or_insert(parsed);
                    }
                    Some(record) => push_history_item(&mut items, record),
                    None => {}
                }
            }
            meta.map(|meta| (meta, items))
        }

        pub(super) fn parse_checkpoints(text: &str) -> Vec<Checkpoint> {
            text.lines()
                .filter_map(|line| serde_json::from_str::<LineRecord>(line.trim()).ok())
                .filter_map(|record| match record.item {
                    ItemRecord::Checkpoint(cp) => Some(Checkpoint {
                        after: cp.after,
                        commit: cp.commit,
                    }),
                    _ => None,
                })
                .collect()
        }

        pub(super) fn parse_model(text: &str) -> Option<ModelSelection> {
            text.lines().rev().find_map(|line| {
                match serde_json::from_str::<LineRecord>(line.trim()).ok()?.item {
                    ItemRecord::Model(selection) => Some(selection),
                    _ => None,
                }
            })
        }

        /// Not a reader from before the one pass — the title came after it —
        /// but written the way they were: a pass of its own, newest first.
        pub(super) fn parse_thread_title(text: &str) -> Option<String> {
            text.lines().rev().find_map(|line| {
                match serde_json::from_str::<LineRecord>(line.trim()).ok()?.item {
                    ItemRecord::ThreadTitle(record) => Some(record.title),
                    _ => None,
                }
            })
        }

        /// Nor is this one, for the shells came later still.
        pub(super) fn parse_shells(text: &str) -> Vec<BackgroundShell> {
            text.lines()
                .filter_map(|line| serde_json::from_str::<LineRecord>(line.trim()).ok())
                .filter_map(|record| match record.item {
                    ItemRecord::BackgroundShell(shell) => Some(shell.into_shell()),
                    _ => None,
                })
                .collect()
        }

        /// How far from the end of `text` its newest title line starts — a
        /// pass of its own too, measuring each line where it lies; 0 with
        /// no title.
        pub(super) fn title_reach(text: &str) -> u64 {
            let mut start = None;
            let mut at = 0;
            for line in text.split_inclusive('\n') {
                if let Ok(LineRecord {
                    item: ItemRecord::ThreadTitle(_),
                    ..
                }) = serde_json::from_str::<LineRecord>(line.trim())
                {
                    start = Some(at);
                }
                at += line.len();
            }
            start.map_or(0, |start| (text.len() - start) as u64)
        }

        pub(super) fn parse_usage(text: &str) -> Vec<RequestUsage> {
            let mut items = Vec::new();
            let mut usage = Vec::new();
            for line in text.lines() {
                match parse_line(line) {
                    Some(ItemRecord::Usage(record)) => usage.push(record.into_request(items.len())),
                    Some(record) => push_history_item(&mut items, record),
                    None => {}
                }
            }
            usage
        }

        /// The torn-tail test both load paths ran over the whole text.
        pub(super) fn torn(text: &str) -> bool {
            !text.is_empty() && !text.ends_with('\n')
        }

        /// The rollout lines as the recorder built them before they could be
        /// written straight to the file: one string of them all.
        pub(super) fn history_lines(
            items: &[HistoryItem],
            first: usize,
            usage: &[RequestUsage],
            stamp: &str,
        ) -> String {
            let mut text = String::new();
            let mut usage = usage.iter().peekable();
            for (offset, item) in items.iter().enumerate() {
                while let Some(record) = usage.next_if(|record| record.after <= first + offset) {
                    text.push_str(&usage_line(record, stamp));
                    text.push('\n');
                }
                text.push_str(&item_line(item, stamp));
                text.push('\n');
            }
            for record in usage {
                text.push_str(&usage_line(record, stamp));
                text.push('\n');
            }
            text
        }
    }

    /// One item of every kind history records, each in a shape some test
    /// above pins.
    fn sample_items() -> Vec<HistoryItem> {
        let mut items = tool_round();
        items.extend([
            message(Role::System, "notice"),
            message(Role::Local, "Goal paused"),
            message(Role::Error, "boom"),
            message(Role::Shell, "pwd"),
            message(Role::User, "line one\nline \"two\" — emoji 🎉, CJK 汉字"),
            HistoryItem::Message(Message {
                role: Role::User,
                text: "[Image #1] what is this?".into(),
                timestamp: "03:20 PM".into(),
                images: vec![PathBuf::from("/tmp/alter-zero-clipboard-a.png")],
                queued: false,
                answering: Vec::new(),
            }),
            failed_command(),
            HistoryItem::HookNote(crate::app::HookNote {
                label: "Stop hook".into(),
                text: "Stop hook feedback: commit first".into(),
                report: Some(stop_report()),
                timestamp: "03:20 PM".into(),
            }),
            HistoryItem::HookNote(crate::app::HookNote {
                label: "Stop hook".into(),
                text: String::new(),
                report: Some(stop_report()),
                timestamp: "03:20 PM".into(),
            }),
            HistoryItem::Compaction(crate::app::Compaction {
                summary: "we did the thing".into(),
                timestamp: "03:20 PM".into(),
                before: 88_000,
                after: 2_100,
                auto: true,
                secs: 36,
                kept: 5,
                background: true,
            }),
            HistoryItem::Compaction(crate::app::Compaction {
                summary: "by hand".into(),
                timestamp: String::new(),
                before: 0,
                after: 0,
                auto: false,
                secs: 0,
                kept: 0,
                background: false,
            }),
            HistoryItem::Reasoning(crate::app::Reasoning {
                text: "I should read the file first.".into(),
                secs: 65,
                tokens: 1_500,
                timestamp: "03:20 PM".into(),
            }),
            recap(Some("Run the whole suite.")),
            recap(None),
            HistoryItem::Background(crate::app::BackgroundNotice {
                kind: BgKind::Shell,
                description: "Ping x.com 200 times".into(),
                id: "bash_1".into(),
                code: None,
                stopper: Some(crate::background::Stopper::User),
                output_tail: "64 bytes from x.com".into(),
                answers: None,
                note: None,
                origin: Some("general-purpose".into()),
                waiting: false,
                timestamp: "03:21 PM".into(),
            }),
            HistoryItem::AgentGroup(AgentGroup {
                background: true,
                agents: vec![AgentGroupEntry {
                    id: "a1".into(),
                    description: "Fetch Warsaw".into(),
                    agent_type: "general-purpose".into(),
                    prompt: "weather?".into(),
                    status: AgentStatus::Done,
                    tool_uses: 2,
                    tokens: 1600,
                    secs: 39,
                    result: "19°C".into(),
                    tool_headers: vec!["Bash(curl)".into()],
                    output: "launched".into(),
                    call_id: Some("call_3".into()),
                    position: Some(1),
                    arguments: Some(r#"{"description":"Fetch Warsaw"}"#.into()),
                }],
                timestamp: "t".into(),
                batch: Some(4),
            }),
            HistoryItem::AgentNotice(AgentNotice {
                id: "a1".into(),
                description: "Fetch Warsaw".into(),
                status: AgentStatus::Interrupted,
                secs: 12,
                result: String::new(),
                timestamp: "t".into(),
                user_messages: vec!["also check Manila".into()],
                resumed: true,
            }),
            HistoryItem::TaskCall(crate::app::TaskCallRecord {
                name: "TaskUpdate".into(),
                args: "#1 → completed".into(),
                arguments: r#"{"taskId":"1","status":"completed"}"#.into(),
                output: "Updated task #1 status".into(),
                ok: true,
                timestamp: "t".into(),
                tasks: crate::tasks::TaskStore::new(),
                call_id: Some("call_2".into()),
                batch: Some(4),
                position: Some(0),
            }),
        ]);
        items
    }

    /// A line of every kind a rollout holds, and of every kind a reader
    /// steps over — the pool the mixed files below are drawn from.
    fn line_pool() -> Vec<String> {
        let mut pool = vec![
            meta_line(&meta(), "t0"),
            meta_line(
                &SessionMeta {
                    id: "second".into(),
                    ..meta()
                },
                "t1",
            ),
            model_line(&ModelSelection::new("p", "old"), "t"),
            model_line(
                &selection().with_thinking(Some(ThinkingSettings::unsupported())),
                "t",
            ),
            model_line(&selection(), "t").replace("\"openrouter\"", "\"openai_chatgpt\""),
            thread_title_line("World chess champion", "t"),
            thread_title_line("Fix the login timeout", "t"),
            goal_line(Some(&Goal::new("Check timeouts".into())), "t"),
            goal_line(None, "t"),
            background_shell_line(&finished_shell(), "t"),
            checkpoint_line(
                &Checkpoint {
                    after: 0,
                    commit: "pristine".into(),
                },
                "t",
            ),
            checkpoint_line(
                &Checkpoint {
                    after: 2,
                    commit: "after-turn".into(),
                },
                "t",
            ),
            usage_line(&request(1, 1_000, 30), "t"),
            usage_line(&agent_request(2), "t"),
            usage_line(
                &RequestUsage {
                    compact: true,
                    ..request(4, 80_000, 2_000)
                },
                "t",
            ),
            r#"{"timestamp":"t","type":"usage","payload":{"input":5,"output":2,"extra":true}}"#
                .to_string(),
            r#"{"timestamp":"t","type":"hook_note","payload":{"label":"Stop hook","text":"keep going","timestamp":"03:20 PM"}}"#
                .to_string(),
            // Records from before their later fields.
            r#"{"timestamp":"t","type":"compaction","payload":{"summary":"s","timestamp":""}}"#
                .to_string(),
            r#"{"timestamp":"t","type":"reasoning","payload":{"text":"hm","timestamp":""}}"#
                .to_string(),
            r#"{"timestamp":"t","type":"tool","payload":{"name":"Bash","args":"ls","ok":false,"exit_code":2,"duration_ms":7,"error_kind":"sandbox_denied","output":"Exit code: 2","timestamp":"","shell":false,"truncated":false}}"#
                .to_string(),
            // …and what a reader steps over.
            String::new(),
            "   ".to_string(),
            "{".to_string(),
            "not json at all".to_string(),
            r#"{"timestamp":"t","type":"world_state","payload":{"future":true}}"#.to_string(),
            r#"{"timestamp":"t","type":"message","payload":{"role":"overseer","text":"?","timestamp":""}}"#
                .to_string(),
            r#"{"type":"message","payload":{"role":"user","text":"no stamp","timestamp":""}}"#
                .to_string(),
            r#"{"timestamp":"t","type":"model"}"#.to_string(),
            r#"{"timestamp":"t","type":"thread_title","payload":{}}"#.to_string(),
            r#"{"timestamp":"t","type":"checkpoint","payload":{"commit":7,"after":1}}"#.to_string(),
            format!("  {}\t", item_line(&message(Role::User, "padded"), "t")),
        ];
        pool.extend(sample_items().iter().map(|item| item_line(item, "t")));
        pool
    }

    /// Files in the shapes the tests above build, and the edges a line
    /// reader can get wrong.
    fn fixture_files() -> Vec<String> {
        let items = sample_items();
        let mut placed = meta_line(&meta(), "t0");
        placed.push('\n');
        placed.push_str(&history_lines(
            &tool_round(),
            0,
            &[
                request(1, 1_000, 30),
                agent_request(3),
                request(3, 1_400, 20),
            ],
            "t",
        ));
        let cut = item_line(&message(Role::User, "cut short"), "t");
        let mut files = vec![
            String::new(),
            "\n".to_string(),
            "garbage\n".to_string(),
            file_of(&[]),
            file_of(&items),
            file_of(&items).replace('\n', "\r\n"),
            placed.clone(),
            placed.trim_end().to_string(),
            // A torn tail: the last line lost its newline, or half of it.
            format!(
                "{}{}",
                file_of(&items),
                item_line(&message(Role::User, "hi"), "t")
            ),
            format!("{}{}", file_of(&items), &cut[..cut.len() / 2]),
            // Items before the meta, a second meta, and none at all.
            format!(
                "{}\n{}{}\n",
                item_line(&message(Role::User, "early"), "t"),
                file_of(&items),
                meta_line(
                    &SessionMeta {
                        id: "later".into(),
                        ..meta()
                    },
                    "t9"
                ),
            ),
            history_lines(&items, 0, &[request(2, 10, 1)], "t"),
        ];
        // Sidecars among the items, newest model last.
        let mut sidecars = file_of(&items[..3]);
        for line in [
            model_line(&ModelSelection::new("p", "old"), "t"),
            checkpoint_line(
                &Checkpoint {
                    after: 3,
                    commit: "abc".into(),
                },
                "t",
            ),
            usage_line(&request(3, 99, 9), "t"),
            background_shell_line(&finished_shell(), "t"),
            thread_title_line("Say hello", "t"),
            item_line(&items[3], "t"),
            model_line(&selection(), "t"),
            thread_title_line("World chess champion", "t"),
            r#"{"timestamp":"t","type":"model"}"#.to_string(),
        ] {
            sidecars.push_str(&line);
            sidecars.push('\n');
        }
        files.push(sidecars);
        files
    }

    /// The one pass reads `text` exactly as the four readers did: the same
    /// meta and items, the same sidecars — each usage line placed after the
    /// same items — and the same torn tail, fed whole or a byte at a time.
    /// It measures the title's reach as a pass of its own does, and the
    /// `/resume` listing's tail reader, handed the whole text, names it as a
    /// resume does: the newest title, cleaned.
    fn assert_one_pass_matches(text: &str) {
        let rollout = parse_rollout(text.as_bytes()).expect("a string reads");
        assert_eq!(
            rollout.as_ref().map(|r| (r.meta.clone(), r.items.clone())),
            before::parse_session(text),
            "{text:?}"
        );
        if let Some(rollout) = &rollout {
            assert_eq!(
                rollout.checkpoints,
                before::parse_checkpoints(text),
                "{text:?}"
            );
            assert_eq!(rollout.usage, before::parse_usage(text), "{text:?}");
            assert_eq!(rollout.model, before::parse_model(text), "{text:?}");
            assert_eq!(rollout.title, before::parse_thread_title(text), "{text:?}");
            assert_eq!(rollout.shells, before::parse_shells(text), "{text:?}");
            assert_eq!(rollout.title_reach, before::title_reach(text), "{text:?}");
            assert_eq!(rollout.torn, before::torn(text), "{text:?}");
        }
        assert_eq!(
            newest_title(text.as_bytes(), false),
            before::parse_thread_title(text)
                .as_deref()
                .and_then(crate::thread_title::clean_title),
            "{text:?}"
        );
        // The readers of a whole text are views of the same pass, so they
        // answer as they did with or without a meta line.
        assert_eq!(parse_session(text), before::parse_session(text), "{text:?}");
        assert_eq!(
            parse_checkpoints(text),
            before::parse_checkpoints(text),
            "{text:?}"
        );
        assert_eq!(parse_usage(text), before::parse_usage(text), "{text:?}");
        assert_eq!(parse_model(text), before::parse_model(text), "{text:?}");
        assert_eq!(
            parse_thread_title(text),
            before::parse_thread_title(text),
            "{text:?}"
        );
        let trickled = std::io::BufReader::with_capacity(1, text.as_bytes());
        assert_eq!(parse_rollout(trickled).expect("reads"), rollout, "{text:?}");
    }

    #[test]
    fn one_pass_reads_every_fixture_as_the_four_readers_did() {
        for text in fixture_files() {
            assert_one_pass_matches(&text);
        }
    }

    #[test]
    fn one_pass_reads_mixed_files_as_the_four_readers_did() {
        // Files drawn from every kind of line, in any order, with either
        // line ending and with or without a torn tail.
        let pool = line_pool();
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % bound as u64).expect("below the bound")
        };
        for _ in 0..800 {
            let ending = if next(4) == 0 { "\r\n" } else { "\n" };
            let mut lines: Vec<&str> = (0..next(14))
                .map(|_| pool[next(pool.len())].as_str())
                .collect();
            if next(2) == 0 {
                lines.insert(0, pool[0].as_str());
            }
            let mut text = lines.join(ending);
            if !lines.is_empty() && next(3) != 0 {
                text.push_str(ending);
            }
            assert_one_pass_matches(&text);
        }
    }

    #[test]
    fn a_rollout_that_is_not_utf8_fails_as_reading_it_whole_did() {
        // `read_to_string` failed the whole load on one bad byte; the line
        // reader fails it the same way, with the same error.
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("rollout.jsonl");
        let mut bytes = file_of(&[message(Role::User, "hi")]).into_bytes();
        bytes.extend_from_slice(
            b"{\"timestamp\":\"t\",\"type\":\"message\",\"payload\":{\"role\":\"user\",\"text\":\"\xff\",\"timestamp\":\"\"}}\n",
        );
        bytes.extend_from_slice(item_line(&message(Role::User, "after"), "t").as_bytes());
        std::fs::write(&path, &bytes).expect("write");
        let whole = std::fs::read_to_string(&path).expect_err("not UTF-8");
        let file = std::fs::File::open(&path).expect("open");
        let lines = parse_rollout(std::io::BufReader::new(file)).expect_err("not UTF-8");
        assert_eq!(
            (lines.kind(), lines.to_string()),
            (whole.kind(), whole.to_string())
        );
    }

    #[test]
    fn a_read_that_fails_part_way_fails_the_load() {
        /// Serves `good` and then the disk goes away.
        struct Failing(std::io::Cursor<Vec<u8>>);
        impl std::io::Read for Failing {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                match std::io::Read::read(&mut self.0, buf)? {
                    0 => Err(std::io::Error::other("the disk went away")),
                    n => Ok(n),
                }
            }
        }
        let good = file_of(&sample_items()).into_bytes();
        let reader = std::io::BufReader::new(Failing(std::io::Cursor::new(good)));
        let error = parse_rollout(reader).expect_err("the read failed");
        assert_eq!(error.to_string(), "the disk went away");
    }

    // ===== the picker's head scan (docs/sessions/resume.md) =====

    #[test]
    fn an_oversized_first_goal_lists_without_reading_the_whole_message() {
        let goal = Goal::new(format!(
            "  Review\n  this {} at the end",
            "界".repeat(700_000)
        ));
        let item = message(Role::User, &goal.objective);
        let mut bytes = format!("{}\n", meta_line(&meta(), "t")).into_bytes();
        write_history_lines(&mut bytes, [&item], 0, &[], "t").expect("write");
        bytes.extend_from_slice(goal_line(Some(&goal), "t").as_bytes());
        let (_, preview) = scan_head(bytes.as_slice(), 210, 2 * 1024 * 1024)
            .expect("a multi-megabyte first goal must still list");
        assert!(preview.starts_with("Review this 界"));
        assert!(preview.ends_with('…'));
        assert!(preview.chars().count() <= crate::thread_title::TITLE_MESSAGE_MAX_CHARS);
        assert_eq!(
            scan_head(bytes.as_slice(), 2, 4096),
            Some((meta(), preview)),
            "the preview fits in the head, before the full message"
        );
        let rollout = parse_rollout(bytes.as_slice())
            .expect("read")
            .expect("a rollout");
        assert_eq!(rollout.items, [item], "one complete user message");
        assert_eq!(rollout.goal, Some(goal), "the complete objective");
    }

    #[test]
    fn an_oversized_user_preview_works_after_notices_and_json_escaping() {
        let mut bytes = format!("{}\n", meta_line(&meta(), "t")).into_bytes();
        let earlier = [
            message(Role::Local, &"Goal status ".repeat(25_000)),
            message(Role::User, &" ".repeat(300_000)),
        ];
        write_history_lines(&mut bytes, &earlier, 0, &[], "t").expect("write");
        assert!(scan_head(bytes.as_slice(), 210, 2 * 1024 * 1024).is_none());
        let item = message(
            Role::User,
            &format!("Inspect this {}", "\u{1}".repeat(400_000)),
        );
        write_history_lines(&mut bytes, [&item], earlier.len(), &[], "t").expect("append");
        let (_, preview) = scan_head(bytes.as_slice(), 210, 2 * 1024 * 1024)
            .expect("a large first input can arrive in a later append");
        assert!(preview.starts_with("Inspect this "));
    }

    /// The picker preview as it was before [`message_preview`], verbatim.
    fn preview_before(items: &[HistoryItem]) -> Option<String> {
        items.iter().find_map(|item| {
            let HistoryItem::Message(message) = item else {
                return None;
            };
            let flat = message
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if flat.is_empty() {
                return None;
            }
            match message.role {
                Role::User | Role::UserGoal => Some(flat),
                Role::Shell => Some(format!("! {flat}")),
                Role::Assistant | Role::Error | Role::System | Role::Local => None,
            }
        })
    }

    /// The listing's head read as `tui::resume` ran it before [`scan_head`]:
    /// up to `max_lines` lines under the `cap`-byte ceiling, stopping at the
    /// first that isn't UTF-8, then the whole head parsed into history and
    /// its preview taken — the oracle the scan is held to.
    fn head_before(bytes: &[u8], max_lines: usize, cap: u64) -> Option<(SessionMeta, String)> {
        use std::io::{BufRead, Read};
        let mut reader = std::io::BufReader::new(bytes).take(cap);
        let mut head = String::new();
        for _ in 0..max_lines {
            match reader.read_line(&mut head) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        let (meta, items) = before::parse_session(&head)?;
        Some((meta, preview_before(&items)?))
    }

    /// Byte ceilings that cut `bytes` everywhere worth cutting: around every
    /// line's end, inside each of a short file's characters, at a stride
    /// through a long one's lines, and nowhere at all.
    fn ceilings(bytes: &[u8]) -> Vec<u64> {
        let len = bytes.len();
        let stride = (len / 300).max(1);
        let mut caps: Vec<usize> = (0..=len + 1).step_by(stride).collect();
        for (at, byte) in bytes.iter().enumerate() {
            if *byte == b'\n' {
                caps.extend([at.saturating_sub(1), at, at + 1, at + 2]);
            }
        }
        caps.extend([len.saturating_sub(1), len]);
        let mut caps: Vec<u64> = caps.into_iter().map(|cap| cap as u64).collect();
        caps.push(u64::MAX);
        caps
    }

    fn assert_head_matches(bytes: &[u8], max_lines: usize, cap: u64) {
        let scanned = scan_head(bytes, max_lines, cap);
        assert_eq!(scanned, head_before(bytes, max_lines, cap), "{bytes:?}");
        let trickled = std::io::BufReader::with_capacity(1, bytes);
        assert_eq!(scan_head(trickled, max_lines, cap), scanned, "{bytes:?}");
    }

    /// A tool line of `bytes` bytes of output — what sits between a meta and
    /// a late first message.
    fn heavy_tool(bytes: usize) -> String {
        let HistoryItem::Tool(mut call) = failed_command() else {
            unreachable!()
        };
        call.output = "row\n".repeat(bytes / 4);
        item_line(&HistoryItem::Tool(call), "t")
    }

    #[test]
    fn the_head_scan_finds_what_the_whole_head_parse_found() {
        let meta_text = meta_line(&meta(), "t0");
        let model = model_line(&selection(), "t");
        let user = item_line(&message(Role::User, "fix the\n  wrap   bug"), "t");
        let typical = format!("{meta_text}\n{model}\n{user}\n{}\n", heavy_tool(4_000));
        let lines = |lines: &[&str]| lines.iter().map(|line| format!("{line}\n")).collect();
        let fixtures: Vec<String> = vec![
            String::new(),
            typical.clone(),
            typical.replace('\n', "\r\n"),
            // The message before its meta; no meta; no message; two metas.
            lines(&[&user, &model, &meta_text]),
            lines(&[&user, &model]),
            lines(&[&meta_text, &model, &heavy_tool(100)]),
            lines(&[
                &meta_line(
                    &SessionMeta {
                        id: "first".into(),
                        ..meta()
                    },
                    "t",
                ),
                &meta_text,
                &user,
            ]),
            // What the hunt steps over: a blank message, a reply, an unknown
            // role, a line without its stamp, heavy tools, garbage.
            lines(&[
                &meta_text,
                &item_line(&message(Role::User, " \n\t "), "t"),
                &item_line(&message(Role::Assistant, "unprompted?"), "t"),
                r#"{"timestamp":"t","type":"message","payload":{"role":"overseer","text":"?","timestamp":""}}"#,
                r#"{"type":"message","payload":{"role":"user","text":"no stamp","timestamp":""}}"#,
                &heavy_tool(20_000),
                "not json",
                "",
                &heavy_tool(30_000),
                &item_line(&message(Role::Shell, "cargo   test"), "t"),
                &user,
            ]),
            // A record type given as its variant index, an array, a type
            // repeated, a type padded with whitespace in the line.
            lines(&[
                &meta_text,
                r#"{"timestamp":"t","type":1,"payload":{"role":"user","text":"by index","timestamp":""}}"#,
            ]),
            lines(&[
                &meta_text,
                r#"["message",{"role":"user","text":"an array","timestamp":""}]"#,
                r#"{"timestamp":"t","type":"tool","type":"message","payload":{"role":"user","text":"twice","timestamp":""}}"#,
                &format!("   {}  ", item_line(&message(Role::User, "padded"), "t")),
            ]),
            // A bad byte in a line before the message stops the head there.
            [
                meta_text.as_str(),
                "\n{\"timestamp\":\"t\",\"type\":\"tool\",\"payload\":{\"output\":\"",
            ]
            .concat(),
        ];
        let mut byte_fixtures: Vec<Vec<u8>> =
            fixtures.into_iter().map(String::into_bytes).collect();
        let mut bad = format!("{meta_text}\n").into_bytes();
        bad.extend_from_slice(
            b"{\"timestamp\":\"t\",\"type\":\"tool\",\"payload\":{\"output\":\"\xff\"}}\n",
        );
        bad.extend_from_slice(format!("{user}\n").as_bytes());
        byte_fixtures.push(bad);
        let mut multibyte = format!("{meta_text}\n").into_bytes();
        multibyte.extend_from_slice(item_line(&message(Role::User, "日本語 é"), "t").as_bytes());
        byte_fixtures.push(multibyte);
        for bytes in &byte_fixtures {
            for cap in ceilings(bytes) {
                for max_lines in [0, 1, 2, 3, 6, 210] {
                    assert_head_matches(bytes, max_lines, cap);
                }
            }
        }
        // …and the cut that lands right after a message's closing brace,
        // before its newline, still previews it.
        let exact = (meta_text.len() + 1 + user.len()) as u64;
        let bytes = format!("{meta_text}\n{user}\n").into_bytes();
        assert_head_matches(&bytes, 210, exact);
        assert_eq!(
            scan_head(bytes.as_slice(), 210, exact).map(|(_, preview)| preview),
            Some("fix the wrap bug".to_string())
        );
    }

    #[test]
    fn the_head_scan_matches_the_whole_head_parse_on_mixed_files() {
        let mut pool = line_pool();
        pool.extend([
            heavy_tool(3_000),
            item_line(&message(Role::Shell, "ls"), "t"),
            item_line(&message(Role::User, "  "), "t"),
        ]);
        let mut state: u64 = 0xd1b5_4a32_d192_ed03;
        let mut next = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % bound as u64).expect("below the bound")
        };
        for _ in 0..600 {
            let text: String = (0..next(12))
                .map(|_| format!("{}\n", pool[next(pool.len())]))
                .collect();
            let cap = if next(3) == 0 {
                next(text.len() + 2) as u64
            } else {
                u64::MAX
            };
            assert_head_matches(text.as_bytes(), 1 + next(12), cap);
        }
    }

    /// A reader that hands out one line per fill and fails the test if it is
    /// asked for anything at or past `fence`.
    struct Fenced<'a> {
        bytes: &'a [u8],
        at: usize,
        fence: usize,
    }

    impl std::io::Read for Fenced<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let line = std::io::BufRead::fill_buf(self)?;
            let n = line.len().min(buf.len());
            buf[..n].copy_from_slice(&line[..n]);
            std::io::BufRead::consume(self, n);
            Ok(n)
        }
    }

    impl std::io::BufRead for Fenced<'_> {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            assert!(
                self.at < self.fence,
                "the scan read past what it needed (byte {} of a fence at {})",
                self.at,
                self.fence
            );
            let rest = &self.bytes[self.at..];
            let line = rest
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(rest.len(), |end| end + 1);
            Ok(&rest[..line])
        }

        fn consume(&mut self, amount: usize) {
            self.at += amount;
        }
    }

    #[test]
    fn the_head_scan_stops_reading_once_it_has_the_meta_and_a_preview() {
        // The usual head — the meta, the model, the first message — is all a
        // listing row needs; whatever the session did next is never read.
        let head = format!(
            "{}\n{}\n{}\n",
            meta_line(&meta(), "t0"),
            model_line(&selection(), "t"),
            item_line(&message(Role::User, "first question"), "t"),
        );
        let text = format!("{head}{}\n{}\n", heavy_tool(50_000), heavy_tool(50_000));
        let fenced = Fenced {
            bytes: text.as_bytes(),
            at: 0,
            fence: head.len(),
        };
        let (meta_read, preview) = scan_head(fenced, 210, 2 * 1024 * 1024).expect("lists");
        assert_eq!((meta_read, preview.as_str()), (meta(), "first question"));
    }

    #[test]
    fn the_kind_peek_names_only_a_type_it_can_read() {
        // A line's type is read without its payload; anything the peek
        // cannot read for certain is parsed whole.
        assert_eq!(record_kind(&heavy_tool(100)), Some("tool".into()));
        assert_eq!(
            record_kind(&meta_line(&meta(), "t")),
            Some("session_meta".into())
        );
        assert_eq!(
            record_kind(r#"{"timestamp":"t","type":"message","payload":{}}"#),
            Some("message".into())
        );
        for line in [
            "",
            "not json",
            r#"{"timestamp":"t","payload":{}}"#,
            r#"{"timestamp":"t","type":1,"payload":{}}"#,
            r#"{"timestamp":"t","type":"tool","type":"message","payload":{}}"#,
            r#"["tool"]"#,
        ] {
            assert_eq!(record_kind(line), None, "{line}");
        }
    }
    // ===== the recorder's writer (docs/performance/memory.md) =====

    #[test]
    fn the_lines_written_to_a_writer_are_the_lines_the_recorder_built() {
        // A rewrite streams the file now; it must still write exactly the
        // bytes the one big string held — every item, and each request's
        // usage line where it sat — for an append's slice and the whole.
        let items = sample_items();
        let usage = [
            request(1, 1_000, 30),
            agent_request(3),
            request(3, 1_400, 20),
            request(items.len() + 4, 9, 9),
        ];
        let cases: [(&[HistoryItem], usize, &[RequestUsage]); 5] = [
            (&items, 0, &usage),
            (&items[3..], 3, &usage[2..]),
            (&items, 0, &[]),
            (&[], 0, &usage),
            (&[], 0, &[]),
        ];
        for (items, first, usage) in cases {
            let expected = before::history_lines(items, first, usage, "t");
            let mut written = Vec::new();
            write_history_lines(&mut written, items, first, usage, "t").expect("writes");
            assert_eq!(String::from_utf8(written).expect("UTF-8"), expected);
            assert_eq!(history_lines(items, first, usage, "t"), expected);
        }
    }

    #[test]
    fn a_write_that_fails_fails_the_lines() {
        struct Full;
        impl std::io::Write for Full {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("no space left"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let error = write_history_lines(&mut Full, tool_round(), 0, &[], "t")
            .expect_err("the write failed");
        assert_eq!(error.to_string(), "no space left");
    }
}
