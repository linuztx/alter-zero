//! Collapsed tool groups (`docs/tools/tool-groups.md`): Claude Code's non-verbose
//! tool view, where a run of reads, searches, listings, shell commands, the
//! steps that work a running program, a persistent turn's sleeps and MCP
//! calls shows as one cell — `● Reading 2 files, listing 1 directory…` while
//! it runs, `Ran 1 shell command, called Deepwiki, read 2 files (ctrl+o to
//! expand)` once it is over — instead of a cell per call.
//!
//! The grouping is a property of the **history**, like the parallel MCP run
//! (`docs/extensions/mcp.md`), so scrollback and every rebuild derive it from the same
//! place: [`group_run`] finds a group wherever one starts, and the open one
//! — still collecting calls, so not yet in scrollback — is the history from
//! [`App::tool_group_range`]'s start on, held by the commit path until
//! something that is not part of it arrives.

use std::collections::{HashSet, VecDeque};
use std::ops::Range;
use std::time::Duration;

use super::{
    App, ERROR_TOOL_OUTPUT, HistoryItem, INTERRUPT_TOOL_OUTPUT, PathDisplay, ToolCall, ToolDraft,
    ToolStatus,
};
use crate::read_only::ReadKind;

/// How long each call's value holds the open group's `⎿` row before the next
/// call's replaces it — the reference's `MIN_HINT_DISPLAY_MS`. A parallel
/// batch of reads resolves in milliseconds, so a row that followed the newest
/// call showed only the last one's value (`docs/tools/tool-groups.md` *The hint
/// row*).
pub const GROUP_HINT_HOLD: Duration = Duration::from_millis(700);

/// What a call adds to a group: one of its clauses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GroupKind {
    /// A search: `grep`, `rg`, `find`, …
    Search,
    /// A file read: the `read` tool, `cat`, `head`, …
    Read,
    /// A directory listing: `ls`, `tree`, `du`.
    List,
    /// A `write` or `edit` of a file in a session's scratchpad — scratch
    /// work, where the reference folds it (`docs/tools/tool-groups.md` *Scratchpad
    /// edits*).
    ScratchpadEdit,
    /// A `bash` command that is no read — a build, a test run, a script
    /// (`docs/tools/tool-groups.md` *Shell commands*).
    Command,
    /// A `bashsend`: input typed into a session `bash` left running
    /// (`docs/tools/tool-groups.md` *Session steps*).
    SessionSend,
    /// A `bashwait` on a running session.
    SessionWait,
    /// A `bashkill` stopping a running session.
    SessionKill,
    /// A `bashlist` of the running sessions.
    SessionList,
    /// A `sleep`: a persistent turn waiting between checks
    /// (`docs/llm/persistent-mode.md`).
    Sleep,
    /// A `current_time`: such a turn reading the clock.
    Clock,
    /// A call to an MCP server's tool — any server, any tool, the way any
    /// `bash` command joins (`docs/tools/tool-groups.md` *MCP calls*).
    Mcp,
    /// A read of an MCP server's resource (`docs/extensions/mcp-resources.md`).
    Resource,
    /// A listing of them.
    ResourceList,
}

impl GroupKind {
    /// Whether the kind is a step that works a running session — typed
    /// input, a wait or a stop, each naming the session it worked.
    #[must_use]
    pub const fn is_session_step(self) -> bool {
        matches!(
            self,
            Self::SessionSend | Self::SessionWait | Self::SessionKill
        )
    }
}

impl From<ReadKind> for GroupKind {
    fn from(kind: ReadKind) -> Self {
        match kind {
            ReadKind::Search => Self::Search,
            ReadKind::Read => Self::Read,
            ReadKind::List => Self::List,
        }
    }
}

/// What a call adds to a group, however it resolved — `None` for a call that
/// never joins one: anything but a `Read`, a `Bash` command (one that only
/// reads by [`crate::read_only::read_kind`] is that read, any other a
/// [`GroupKind::Command`]), a PowerShell launch (always a command), a
/// session step (`bashsend`, `bashwait`, `bashkill`, `bashlist`, and the
/// legacy `bash_session` as the step its call does now), a persistent turn's
/// `sleep` or `current_time`, a `Write`/`Edit` of a file in a session's scratchpad
/// ([`PathDisplay::in_scratchpad`]) or an MCP call (its display name's
/// `{server} - {tool} (MCP)` shape, [`crate::mcp::is_mcp_display_name`]); a
/// `!` command the user ran; a command started in the background, whose cell
/// is the process it left running; and a read of an **image**, whose cell is
/// the picture drawn under it (`docs/rendering/images.md`) — folded into a
/// group's line it would draw nothing.
#[must_use]
pub fn group_kind(tool: &ToolCall, paths: &PathDisplay) -> Option<GroupKind> {
    use crate::llm::tools::{
        BASH_KILL_DISPLAY, BASH_LIST_DISPLAY, BASH_SEND_DISPLAY, BASH_SESSION_TOOL_DISPLAY,
        BASH_WAIT_DISPLAY, POWERSHELL_DISPLAY, POWERSHELL_KILL_DISPLAY, POWERSHELL_LIST_DISPLAY,
        POWERSHELL_WAIT_DISPLAY,
    };
    if tool.shell {
        return None;
    }
    match tool.name.as_str() {
        "Read" if crate::llm::tools::is_image_path(&tool.args) => None,
        "Read" => Some(GroupKind::Read),
        "Bash" | POWERSHELL_DISPLAY if backgrounds(tool) => None,
        "Bash" => Some(
            crate::read_only::read_kind(&tool.args).map_or(GroupKind::Command, GroupKind::from),
        ),
        POWERSHELL_DISPLAY => Some(GroupKind::Command),
        BASH_SEND_DISPLAY => Some(GroupKind::SessionSend),
        BASH_WAIT_DISPLAY | POWERSHELL_WAIT_DISPLAY => Some(GroupKind::SessionWait),
        BASH_KILL_DISPLAY | POWERSHELL_KILL_DISPLAY => Some(GroupKind::SessionKill),
        BASH_LIST_DISPLAY | POWERSHELL_LIST_DISPLAY => Some(GroupKind::SessionList),
        BASH_SESSION_TOOL_DISPLAY => Some(legacy_step(tool)),
        crate::llm::sleep::SLEEP_TOOL_DISPLAY => Some(GroupKind::Sleep),
        crate::llm::current_time::CURRENT_TIME_TOOL_DISPLAY => Some(GroupKind::Clock),
        "Write" | "Edit" if paths.in_scratchpad(&tool.args) => Some(GroupKind::ScratchpadEdit),
        name if crate::mcp::is_mcp_display_name(name) => Some(GroupKind::Mcp),
        crate::llm::mcp::READ_RESOURCE_DISPLAY => Some(GroupKind::Resource),
        crate::llm::mcp::LIST_RESOURCES_DISPLAY => Some(GroupKind::ResourceList),
        _ => None,
    }
}

/// The step a call to the **legacy** `bash_session` tool takes — the tool it
/// replays as now ([`crate::llm::tools::legacy_session_call`]): a kill, typed
/// input, else a wait.
fn legacy_step(tool: &ToolCall) -> GroupKind {
    use crate::llm::tools::{BASH_KILL_TOOL, BASH_SEND_TOOL};
    let arguments = tool.arguments.as_deref().unwrap_or_default();
    match crate::llm::tools::legacy_session_call(arguments).0 {
        BASH_KILL_TOOL => GroupKind::SessionKill,
        BASH_SEND_TOOL => GroupKind::SessionSend,
        _ => GroupKind::SessionWait,
    }
}

/// The session a session step worked — its `session_id` argument — or
/// `None` for a call whose arguments name none.
#[must_use]
pub fn step_session(tool: &ToolCall) -> Option<String> {
    let arguments = tool.arguments.as_deref()?;
    crate::llm::tools::parse_args::<crate::llm::tools::KillArgs>(arguments)
        .ok()
        .map(|args| args.session_id.trim().to_string())
        .filter(|id| !id.is_empty())
}

/// The session a `bash` call left running — the one its report's frame names
/// (`Running (session …)`, `Stopped (session …)`, `docs/tools/interactive-shell.md`)
/// — or `None` for a call whose command exited inside it.
fn launched_session(tool: &ToolCall) -> Option<&str> {
    use crate::pty::report::Frame;
    let first = tool.output.lines().next()?;
    match crate::pty::report::parse_frame(first)? {
        Frame::Running { session, .. } | Frame::Stopped { session } => Some(session),
    }
}

/// Whether `session` is a **read**'s: the `bash` call whose report left it
/// running (`launched_session`) — a search past its `wait` — only reads by
/// [`crate::read_only::read_kind`]. It is looked for anywhere in `history`,
/// the open group or before it, so a step that sees the read end counts no
/// failure and wears no exit tail however long the read took and whatever
/// the model said in between: `grep`'s exit 1 is its answer whenever it
/// arrives (`docs/tools/tool-groups.md` *Failures*). `false` for a session no call
/// in `history` left running — one started in the background, one from
/// before a rewind, a subagent's — since nothing says it is a read.
#[must_use]
pub fn read_session(history: &[HistoryItem], session: &str) -> bool {
    history
        .iter()
        .rev()
        .find_map(|item| match item {
            HistoryItem::Tool(tool)
                if tool.name == "Bash"
                    && !tool.shell
                    && launched_session(tool) == Some(session) =>
            {
                Some(crate::read_only::read_kind(&tool.args).is_some())
            }
            _ => None,
        })
        .unwrap_or(false)
}

/// A shell launch's own description of its command — the `description`
/// argument the schema asks for, "what the command does in 5-10 words" —
/// cleaned for a one-row headline (`docs/tools/tool-groups.md` *Shell commands*):
/// control characters dropped, whitespace runs (newlines included) one space,
/// and a closing `.` or `…` given way to the headline's own `…`. `None` for
/// any other call, a call whose verbatim arguments the record lacks, and a
/// description with nothing left to say.
#[must_use]
pub fn group_description(tool: &ToolCall) -> Option<String> {
    if tool.shell {
        return None;
    }
    let wire = crate::llm::tools::shell_launch_wire_name(&tool.name)?;
    let raw = crate::llm::tools::call_description(wire, tool.arguments.as_deref()?)?;
    let printable: String = raw
        .chars()
        .filter(|c| c.is_whitespace() || !c.is_control())
        .collect();
    let flat = crate::llm::tools::flatten_one_line(&printable);
    let headline = flat.trim_end_matches(['.', '…']).trim_end();
    (!headline.is_empty()).then(|| headline.to_string())
}

/// How many lines a scratchpad edit added and removed — the `+55 -2` its
/// clause wears.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditLines {
    /// Lines added.
    pub added: usize,
    /// Lines removed.
    pub removed: usize,
}

impl std::ops::AddAssign for EditLines {
    fn add_assign(&mut self, other: Self) {
        self.added += other.added;
        self.removed += other.removed;
    }
}

/// The lines a **resolved** `write`/`edit` changed, read off its cell's head
/// (`llm::tools::write_report`/`update_report`): `Wrote {N} lines to …` for
/// a new file, `Updated … (+A -D)` for an overwrite or an edit, and the
/// legacy `Created … ({N} lines)` old rollouts carry. Nothing for `No
/// changes to …`, an error, or any other output.
#[must_use]
pub fn edit_lines(tool: &ToolCall) -> EditLines {
    let head = tool.output.lines().next().unwrap_or_default();
    let number = |text: &str| text.parse::<usize>().ok();
    if let Some(rest) = head.strip_prefix("Wrote ")
        && let Some(added) = rest.split(' ').next().and_then(number)
    {
        return EditLines { added, removed: 0 };
    }
    if head.starts_with("Updated ")
        && let Some(open) = head.rfind("(+")
        && let Some((added, removed)) = head[open + 2..]
            .strip_suffix(')')
            .and_then(|counts| counts.split_once(" -"))
        && let (Some(added), Some(removed)) = (number(added), number(removed))
    {
        return EditLines { added, removed };
    }
    if head.starts_with("Created ")
        && let Some(open) = head.rfind(" (")
        && let Some(added) = head[open + 2..].split(' ').next().and_then(number)
    {
        return EditLines { added, removed: 0 };
    }
    EditLines::default()
}

/// The lines a scratchpad edit that has **not run yet** will add: a
/// `write`'s own content — from the `draft` that streamed it when there is
/// one, else from the call's verbatim arguments — and nothing for an `edit`,
/// whose diff only running it reports.
#[must_use]
pub fn pending_edit_lines(tool: &ToolCall, draft: Option<&str>) -> EditLines {
    if tool.name != "Write" {
        return EditLines::default();
    }
    let added = match draft {
        Some(content) => content.lines().count(),
        None => tool
            .arguments
            .as_deref()
            .and_then(|arguments| {
                crate::llm::tools::parse_args::<crate::llm::tools::WriteArgs>(arguments).ok()
            })
            .map_or(0, |args| args.content.lines().count()),
    };
    EditLines { added, removed: 0 }
}

/// Whether the launch explicitly backgrounds (`wait: 0` or its legacy
/// flag). Only Bash also treats a trailing `&` as a background shortcut.
fn backgrounds(tool: &ToolCall) -> bool {
    let args = tool.arguments.as_deref().and_then(|arguments| {
        crate::llm::tools::parse_args::<crate::llm::tools::BashArgs>(arguments).ok()
    });
    if tool.name == crate::llm::tools::POWERSHELL_DISPLAY {
        return args.is_some_and(|args| args.explicit_background());
    }
    args.map_or_else(
        || crate::llm::tools::without_trailing_ampersand(&tool.args) != tool.args,
        |args| args.background(),
    )
}

/// Whether a **resolved** record belongs in a group: a call of a group kind
/// that ran — whether it succeeded or failed in the running (a search that
/// found nothing exits 1, a missing file fails the read, a test run exits
/// 101; the model reads the error either way, and Ctrl+O keeps it) — rather
/// than one that never ran or never finished: refused at the prompt or by
/// the classifier, blocked by a hook, cut by Esc or a backend error, refused
/// by the tool-call limit, stopped at its time limit, or moved to the
/// background. Each of those keeps a cell of its own.
///
/// The record's own reason decides a failure — its [`ToolRun::error_kind`]
/// (`docs/sessions/rollout-records.md`): only [`ToolErrorKind::ToolError`], *it ran
/// and failed*, joins. A record without one (the offline demo's, one from
/// before the field) is read the way it always was: a refusal carries the
/// longer text the model read beside it, an interrupt its fixed output.
///
/// A scratchpad edit joins only once it **succeeded**: one that failed or was
/// refused did not happen, so it keeps its red cell and the line's "made N
/// edits" stays true. A `sleep` the same way: one that failed never slept.
///
/// [`ToolRun::error_kind`]: crate::stream::ToolRun::error_kind
/// [`ToolErrorKind::ToolError`]: crate::stream::ToolErrorKind::ToolError
#[must_use]
pub fn is_group_member(tool: &ToolCall, paths: &PathDisplay) -> bool {
    match group_kind(tool, paths) {
        None => return false,
        Some(GroupKind::ScratchpadEdit | GroupKind::Sleep) => {
            return tool.status == ToolStatus::Ok;
        }
        Some(_) => {}
    }
    match tool.status {
        ToolStatus::Ok => true,
        ToolStatus::Failed => match tool.run.error_kind {
            Some(kind) => kind == crate::stream::ToolErrorKind::ToolError,
            None => {
                tool.context_output.is_none()
                    && !matches!(
                        tool.output.as_str(),
                        INTERRUPT_TOOL_OUTPUT
                            | ERROR_TOOL_OUTPUT
                            | crate::llm::agent::TOOL_LIMIT_OUTPUT
                    )
            }
        },
        ToolStatus::Waiting | ToolStatus::Running | ToolStatus::Backgrounded => false,
    }
}

/// Whether `item` lets a group run on through it: a task call and a
/// cell-less hook note have no cell inline at all, and a thought the model
/// has while the group is open is part of the run its line stands for rather
/// than ending it — shown only in the Ctrl+O transcript (`docs/tools/tool-groups.md`
/// *Thoughts*). A hook note carrying the hooks' cell is a cell of its own
/// (`docs/extensions/hooks.md` *The hook-run cell*), so the group ends there.
fn passes_through(item: &HistoryItem) -> bool {
    match item {
        HistoryItem::TaskCall(_) | HistoryItem::Reasoning(_) => true,
        HistoryItem::HookNote(note) => !note.has_cell(),
        _ => false,
    }
}

/// The group `items` opens with, as how many items it spans: from its first
/// member through every member and pass-through item up to the first item
/// that is neither — a reply, a call of another kind, a refused read, a
/// user message, the turn's end. `None` when `items` does not open with a
/// member. A lone read is a group of one.
#[must_use]
pub fn group_run(items: &[HistoryItem], paths: &PathDisplay) -> Option<usize> {
    let HistoryItem::Tool(first) = items.first()? else {
        return None;
    };
    if !is_group_member(first, paths) {
        return None;
    }
    Some(
        items
            .iter()
            .take_while(|item| match item {
                HistoryItem::Tool(tool) => is_group_member(tool, paths),
                other => passes_through(other),
            })
            .count(),
    )
}

/// Where the run of members the history ends on starts — the group a turn
/// in flight would be holding — or `None` when the history does not end on
/// one (nothing but members and the items a group runs through since the
/// last item that is neither).
fn trailing_group_start(history: &[HistoryItem], paths: &PathDisplay) -> Option<usize> {
    let joins = |item: &HistoryItem| matches!(item, HistoryItem::Tool(tool) if is_group_member(tool, paths));
    let after = history
        .iter()
        .rposition(|item| !joins(item) && !passes_through(item))
        .map_or(0, |breaker| breaker + 1);
    (after..history.len()).find(|&at| joins(&history[at]))
}

/// A group's clauses: how many searches, files read, listings, scratchpad
/// edits, shell commands, session steps, sleeps and MCP calls it holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupCounts {
    /// Search commands — each one counts, the reference's "patterns".
    pub searches: usize,
    /// Files read — each `Read` path once however often it was read, plus
    /// every reading command (whose files the words do not name).
    pub reads: usize,
    /// Listing commands.
    pub lists: usize,
    /// Scratchpad edits — every `write`/`edit` call counts, the reference's
    /// "scratchpad edits".
    pub edits: usize,
    /// The lines those edits added and removed.
    pub lines: EditLines,
    /// Shell commands — each one counts, however often it ran.
    pub commands: usize,
    /// The commands that **failed** — exited non-zero or died of a signal,
    /// shown as `· 1 errored`, since such a command still ran — each counted
    /// once: a command that exited inside its own call is one, and a session
    /// is one however many of its steps saw it fail (`docs/tools/tool-groups.md`
    /// *Failures*). A read's failure is its answer, so reads count none.
    pub failed: usize,
    /// Sessions typed into, each once.
    pub sends: usize,
    /// Sessions waited on, each once.
    pub waits: usize,
    /// Sessions stopped, each once.
    pub kills: usize,
    /// Listings of the running sessions — shown without a number, since a
    /// listing names no session.
    pub session_lists: usize,
    /// Times a persistent turn slept.
    pub sleeps: usize,
    /// Times it read the clock, shown without a number.
    pub clock_checks: usize,
    /// MCP calls — each one counts, however often it asked the same thing
    /// (`docs/tools/tool-groups.md` *MCP calls*).
    pub mcp_calls: usize,
    /// The servers those calls reached, as their records name them (the
    /// configured spelling — capitalized only where the line is drawn), each
    /// once, in the order the run first called it.
    pub mcp_servers: Vec<String>,
    /// The MCP calls that **failed** — ran, and the server answered with an
    /// error or could not answer at all — shown as `· 1 errored` after the
    /// MCP clause, apart from the commands' [`failed`](GroupCounts::failed).
    pub mcp_failed: usize,
    /// The servers' resources read, each once however often it was. One that
    /// couldn't be is a read's answer, as a file that isn't there is.
    pub resources: usize,
    /// Listings of them, shown without a number.
    pub resource_lists: usize,
}

impl GroupCounts {
    /// Whether nothing is counted at all.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.searches == 0
            && self.reads == 0
            && self.lists == 0
            && self.edits == 0
            && self.commands == 0
            && self.sends == 0
            && self.waits == 0
            && self.kills == 0
            && self.session_lists == 0
            && self.sleeps == 0
            && self.clock_checks == 0
            && self.mcp_calls == 0
            && self.resources == 0
            && self.resource_lists == 0
    }

    /// Count one more scratchpad edit — a `write` the model is still
    /// writing, which no call holds yet — with the lines it adds.
    pub fn add_edit(&mut self, lines: EditLines) {
        self.edits += 1;
        self.lines += lines;
    }
}

/// Count `calls` by their [`group_kind`] (calls of no kind count nothing).
/// A scratchpad edit's lines are counted once it **resolved**
/// ([`edit_lines`]); one still queued or running counts as an edit, and its
/// pending lines are the caller's to add ([`pending_edit_lines`]), since only
/// the caller knows the draft that may carry them. A session step counts its
/// session once per kind ([`step_session`]), and a failed command once — by
/// the session it ran in, where it ran in one ([`GroupCounts::failed`]),
/// never a read's ([`read_session`], over `history`: the conversation up to
/// the last of `calls`). An MCP call counts every time, its server once, and
/// a failure of its own ([`GroupCounts::mcp_failed`]).
#[must_use]
pub fn group_counts<'a>(
    calls: impl IntoIterator<Item = &'a ToolCall>,
    history: &[HistoryItem],
    paths: &PathDisplay,
) -> GroupCounts {
    let mut counts = GroupCounts::default();
    let mut read: HashSet<&str> = HashSet::new();
    // Each session step's session, by kind — a step naming none counts alone.
    let mut sessions: HashSet<(GroupKind, String)> = HashSet::new();
    let mut failed_sessions: HashSet<String> = HashSet::new();
    let mut failed_alone = 0;
    for call in calls {
        let Some(kind) = group_kind(call, paths) else {
            continue;
        };
        let session = if kind.is_session_step() {
            step_session(call)
        } else {
            launched_session(call).map(str::to_string)
        };
        match kind {
            GroupKind::Search => counts.searches += 1,
            GroupKind::List => counts.lists += 1,
            GroupKind::Read if call.name == "Read" => {
                if read.insert(call.args.as_str()) {
                    counts.reads += 1;
                }
            }
            GroupKind::Read => counts.reads += 1,
            // `docs: file:///a.md` is no path: the two share no name.
            GroupKind::Resource => {
                if read.insert(call.args.as_str()) {
                    counts.resources += 1;
                }
            }
            GroupKind::ResourceList => counts.resource_lists += 1,
            GroupKind::ScratchpadEdit => {
                counts.edits += 1;
                if call.status == ToolStatus::Ok {
                    counts.lines += edit_lines(call);
                }
            }
            GroupKind::Command => counts.commands += 1,
            GroupKind::SessionSend | GroupKind::SessionWait | GroupKind::SessionKill => {
                let first = session.clone().is_none_or(|id| sessions.insert((kind, id)));
                if first {
                    match kind {
                        GroupKind::SessionSend => counts.sends += 1,
                        GroupKind::SessionWait => counts.waits += 1,
                        _ => counts.kills += 1,
                    }
                }
            }
            GroupKind::SessionList => counts.session_lists += 1,
            GroupKind::Sleep => counts.sleeps += 1,
            GroupKind::Clock => counts.clock_checks += 1,
            GroupKind::Mcp => {
                counts.mcp_calls += 1;
                if let Some(server) = crate::mcp::display_server(&call.name)
                    && !counts.mcp_servers.iter().any(|known| known == server)
                {
                    counts.mcp_servers.push(server.to_string());
                }
                if call.status == ToolStatus::Failed {
                    counts.mcp_failed += 1;
                }
            }
        }
        let commands = kind == GroupKind::Command || kind.is_session_step();
        if commands && call.status == ToolStatus::Failed {
            match session {
                // A read's exit code is its answer, whichever step sees it.
                Some(id) if kind.is_session_step() && read_session(history, &id) => {}
                Some(id) => {
                    failed_sessions.insert(id);
                }
                None => failed_alone += 1,
            }
        }
    }
    counts.failed = failed_sessions.len() + failed_alone;
    counts
}

/// The calls at the front of a live tool queue that join the open group —
/// every one up to the first call of another kind, which keeps its own cell
/// (and closes the group when it starts).
pub fn leading_group_calls<'a>(
    queue: &'a VecDeque<ToolCall>,
    paths: &'a PathDisplay,
) -> impl Iterator<Item = &'a ToolCall> {
    queue
        .iter()
        .take_while(move |tool| group_kind(tool, paths).is_some())
}

/// Which of the open group's calls its `⎿` row is showing, and since when —
/// stepped by [`App::advance_group_hint`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct GroupHint {
    /// The value on the row, as an index into [`App::group_hint_items`].
    shown: usize,
    /// The frame clock's reading when that call went up; `None` until a tick
    /// has seen the row.
    since: Option<Duration>,
}

/// One value the open group's `⎿` row can show
/// ([`App::group_hint_items`]).
#[derive(Debug, Clone, Copy)]
pub enum GroupHintItem<'a> {
    /// A call the group holds, or one leading the live queue.
    Call(&'a ToolCall),
    /// A scratchpad `write` the model is still writing, its path out
    /// ([`App::is_group_draft`]).
    Draft(&'a ToolDraft),
}

impl<'a> GroupHintItem<'a> {
    /// What the value is about: a call's summary — its path or its command —
    /// or the draft's path.
    #[must_use]
    pub fn target(&self) -> &'a str {
        match self {
            Self::Call(tool) => &tool.args,
            Self::Draft(draft) => draft.path().unwrap_or_default(),
        }
    }
}

/// Where the call the boundary just resolved goes
/// ([`App::place_resolved_tool`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolPlacement {
    /// It joined the open group: nothing reaches scrollback until the group
    /// closes.
    Held,
    /// It commits as its own cell — after the group it closed, when it closed
    /// one: `closed` is the held range of history to commit first.
    Commit { closed: Option<Range<usize>> },
}

impl App {
    /// Place the call just resolved — the last record of the history — the
    /// one decision every resolution (`ToolEnd`, a rejection, an answer, a
    /// background launch) makes before it commits (`docs/tools/tool-groups.md`). A
    /// group member is **held** in the open group, opening one at itself
    /// when none is; anything else closes the open group ahead of itself.
    /// With **Verbose output** on nothing is ever held.
    pub fn place_resolved_tool(&mut self) -> ToolPlacement {
        let len = self.history.len();
        let member = matches!(
            self.history.last(),
            Some(HistoryItem::Tool(tool)) if is_group_member(tool, &self.path_display)
        );
        if member && !self.settings.verbose {
            self.tool_group.get_or_insert(len - 1);
            return ToolPlacement::Held;
        }
        let end = if member { len } else { len.saturating_sub(1) };
        let closed = self
            .tool_group
            .take()
            .map(|start| start..end)
            .filter(|range| !range.is_empty());
        if closed.is_some() {
            self.group_hint = GroupHint::default();
        }
        ToolPlacement::Commit { closed }
    }

    /// Close the open group, handing back the range of history it held for
    /// the boundary to commit — `None` when no group is open. Called wherever
    /// something that is not part of the group is about to reach scrollback:
    /// a reply, a call of another kind, a steered message, a notice, the
    /// turn's end.
    pub fn close_tool_group(&mut self) -> Option<Range<usize>> {
        let start = self.tool_group.take()?;
        self.group_hint = GroupHint::default();
        let range = start..self.history.len();
        (!range.is_empty()).then_some(range)
    }

    /// The range of history the open group holds — recorded, but not yet in
    /// scrollback; what every rebuild leaves out while the strip shows it.
    /// `None` when no group is open.
    #[must_use]
    pub fn tool_group_range(&self) -> Option<Range<usize>> {
        self.tool_group
            .map(|start| start.min(self.history.len())..self.history.len())
    }

    /// Let go of the open group without committing it — the history it held
    /// is rendered by the rebuild that follows (a **Verbose output** flip,
    /// a cleared or rewound conversation).
    pub(super) fn drop_tool_group(&mut self) {
        self.tool_group = None;
        self.group_hint = GroupHint::default();
    }

    /// Hold the reads a turn in flight already committed as cells of their
    /// own, when **Verbose output** turns off under it: the rebuild the row
    /// triggers paints them as the open group, and the next read joins them
    /// — so a later rebuild draws the one line scrollback will show, never a
    /// line for the reads before the switch and another for the ones after.
    /// Nothing is held between turns (a rebuild draws a settled run's line by
    /// itself), nor once something has ended the run: reply text, a call of
    /// another kind running or being written (a write into the scratchpad is
    /// part of the run), a subagent launch.
    pub(super) fn hold_trailing_group(&mut self) {
        let moved_on = self
            .streaming_text()
            .is_some_and(|text| !text.trim().is_empty())
            || self
                .tool_queue
                .front()
                .is_some_and(|tool| group_kind(tool, &self.path_display).is_none())
            || self.draft_ends_group()
            || self.agent_group().is_some();
        if self.settings.verbose || !self.is_streaming() || self.tool_group.is_some() || moved_on {
            return;
        }
        self.tool_group = trailing_group_start(&self.history, &self.path_display);
        // The row names the newest of them: the ones before it were cells.
        let held = self.group_hint_items(false).len();
        self.group_hint = GroupHint {
            shown: held.saturating_sub(1),
            since: None,
        };
    }

    /// The open group's values in the order they came — the calls it holds,
    /// then the members leading the live queue that have started, then the
    /// scratchpad writes still being generated ([`group_drafts`](App::group_drafts))
    /// — every value the `⎿` row steps through; before any of them, the
    /// batch's first call, about to run. With `with_queue` false, the held
    /// calls alone: the permission prompt's still frame, where the call being
    /// asked about has a cell of its own. Empty with **Verbose output** on.
    #[must_use]
    pub fn group_hint_items(&self, with_queue: bool) -> Vec<GroupHintItem<'_>> {
        if self.settings.verbose {
            return Vec::new();
        }
        let mut items: Vec<GroupHintItem<'_>> =
            self.held_group_calls().map(GroupHintItem::Call).collect();
        if with_queue {
            let leading: Vec<&ToolCall> =
                leading_group_calls(&self.tool_queue, &self.path_display).collect();
            let started = leading
                .iter()
                .take_while(|tool| tool.status == ToolStatus::Running)
                .count();
            items.extend(
                leading[..started]
                    .iter()
                    .map(|tool| GroupHintItem::Call(tool)),
            );
            items.extend(self.group_drafts().map(GroupHintItem::Draft));
            if items.is_empty() {
                items.extend(leading.first().map(|tool| GroupHintItem::Call(tool)));
            }
        }
        items
    }

    /// The calls the open group holds — its members in the history, in the
    /// order they ran. Empty with no group open.
    pub fn held_group_calls(&self) -> impl Iterator<Item = &ToolCall> {
        self.tool_group_range()
            .map_or(&self.history[..0], |range| &self.history[range])
            .iter()
            .filter_map(|item| match item {
                HistoryItem::Tool(tool) if is_group_member(tool, &self.path_display) => Some(tool),
                _ => None,
            })
    }

    /// What the open group's live cell says it is doing in place of its
    /// clauses, when the value on its `⎿` row says so itself
    /// (`docs/tools/tool-groups.md` *Shell commands*): a shell command's own
    /// [description](group_description), or — for typed input or a wait,
    /// which go on with what the launch started — the description of the
    /// described command in the open group that started its session, which
    /// its own report frame names. `None` for everything else on the row (a
    /// read, a search, an undescribed command, a step whose launch is not in
    /// the group, and a stop, which ends what that description describes),
    /// which keeps the clauses.
    #[must_use]
    pub fn group_headline(&self, with_queue: bool) -> Option<String> {
        let GroupHintItem::Call(tool) = self.group_hint(with_queue)? else {
            return None;
        };
        let kind = group_kind(tool, &self.path_display)?;
        if kind == GroupKind::Command {
            return group_description(tool);
        }
        if !matches!(kind, GroupKind::SessionSend | GroupKind::SessionWait) {
            return None;
        }
        let session = step_session(tool)?;
        let launch = self
            .held_group_calls()
            .filter(|call| group_kind(call, &self.path_display) == Some(GroupKind::Command))
            .filter(|call| launched_session(call) == Some(session.as_str()))
            .last()?;
        group_description(launch)
    }

    /// The value the open group's `⎿` row shows — the one
    /// [`advance_group_hint`](App::advance_group_hint) has stepped to among
    /// [`group_hint_items`](App::group_hint_items). `None` when there is no
    /// group to show.
    #[must_use]
    pub fn group_hint(&self, with_queue: bool) -> Option<GroupHintItem<'_>> {
        let items = self.group_hint_items(with_queue);
        let last = items.len().checked_sub(1)?;
        Some(items[self.group_hint.shown.min(last)])
    }

    /// Whether `draft` — a `write` the model is still generating — is part
    /// of the open group rather than a cell of its own: a write into a
    /// session's scratchpad, once its path is out, with **Verbose output**
    /// off (`docs/tools/tool-groups.md` *Scratchpad edits*).
    #[must_use]
    pub fn is_group_draft(&self, draft: &ToolDraft) -> bool {
        !self.settings.verbose
            && draft
                .path()
                .is_some_and(|path| self.path_display.in_scratchpad(path))
    }

    /// The writes still being generated that are part of the group
    /// ([`is_group_draft`](App::is_group_draft)), in the order each opened.
    pub fn group_drafts(&self) -> impl Iterator<Item = &ToolDraft> {
        self.tool_drafts
            .previews()
            .filter(|draft| self.is_group_draft(draft))
    }

    /// Whether a write still being generated ends the open group: the
    /// round's first call, once its path is out and lies outside every
    /// scratchpad. Until then nothing says where it writes, so the group
    /// stays open over its cell (`docs/tools/tool-groups.md` *Scratchpad
    /// edits*). Behind another call it ends nothing yet: that one runs
    /// first, and may join (*What closes a group*).
    #[must_use]
    pub fn draft_ends_group(&self) -> bool {
        self.tool_drafts
            .first()
            .filter(|draft| draft.is_previewed())
            .and_then(ToolDraft::path)
            .is_some_and(|path| !self.path_display.in_scratchpad(path))
    }

    /// Step the open group's `⎿` row on the boundary's frame clock `now`
    /// (injected before each draw, beside [`set_pulse`](App::set_pulse)):
    /// once the call on the row has held it for [`GROUP_HINT_HOLD`], the
    /// next call that ran replaces it — one step per hold, in the order the
    /// calls ran, so a batch that resolves within a frame shows every value
    /// instead of its last (the reference throttles the row instead, which
    /// drops a value that arrives during the hold). A group with nothing to
    /// show resets the row, so the next one starts from its own first call.
    pub fn advance_group_hint(&mut self, now: Duration) {
        let reached = self.group_hint_items(true).len();
        let Some(last) = reached.checked_sub(1) else {
            self.group_hint = GroupHint::default();
            return;
        };
        let hint = &mut self.group_hint;
        hint.shown = hint.shown.min(last);
        let since = *hint.since.get_or_insert(now);
        if hint.shown < last && now.saturating_sub(since) >= GROUP_HINT_HOLD {
            hint.shown += 1;
            hint.since = Some(now);
        }
    }

    /// How long after the frame clock's `now` the open group's `⎿` row, as
    /// shown with `with_queue` ([`group_hint`](App::group_hint)), next steps:
    /// a [`GROUP_HINT_HOLD`] after its value went up — `None` once it shows
    /// the last value it can reach, and with no group. The permission
    /// prompt's still frame shows the held calls alone, so the strip's row
    /// can have a step left that the prompt's never takes. What the draw tick
    /// books a frame for when nothing else on screen moves
    /// (`docs/performance/idle-cpu.md`).
    #[must_use]
    pub fn group_hint_step_in(&self, with_queue: bool, now: Duration) -> Option<Duration> {
        let reached = self.group_hint_items(true).len().checked_sub(1)?;
        let shown_last = self.group_hint_items(with_queue).len().checked_sub(1)?;
        if self.group_hint.shown >= reached.min(shown_last) {
            return None;
        }
        // A row no tick has seen yet starts its hold at the next one.
        let since = self.group_hint.since.unwrap_or(now);
        Some((since + GROUP_HINT_HOLD).saturating_sub(now))
    }
}
