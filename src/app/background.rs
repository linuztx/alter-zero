//! Background shells: the roster behind `run_in_background` and Ctrl+B, the
//! ↓ manager band, and the completion notices they post.
//! See `docs/tools/background.md`.

use super::*;
use crate::background::{Ended, Ending, Note, Stopper};
use crate::llm::mcp::{McpTaskEnd, McpTaskOutcome, TASK_OUTPUT_TOOL};
use crate::pty::report::tail_start;

/// What runs in the background under a [`BackgroundShell`]'s name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BgKind {
    /// A shell of this app's.
    #[default]
    Shell,
    /// A call an MCP server keeps as a task and goes on with by itself
    /// (`docs/extensions/mcp-tasks.md`). Its outcome is put in a shell's
    /// terms, an exit code of 0 for one that is done and of 1 for one that
    /// failed, none when nobody can say, so whatever keeps or sorts shells
    /// keeps and sorts it too; only the words differ.
    McpTask,
}

/// One background shell's completion, or that of an MCP server's task,
/// committed to history as a one-line
/// notice cell (`● Background command "{description}" completed (exit code
/// 0)` — green bullet on success, red on failure or a stop). The
/// `output_tail` rides the item for the model's context
/// ([`crate::context::context_messages`]) but is never rendered — the model
/// summarises it in the automatic follow-up turn. See `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundNotice {
    pub kind: BgKind,
    /// The human description shown in the headline: the model-supplied
    /// `description` argument, falling back to the command line. A task's
    /// is its call, `docs - render`.
    pub description: String,
    /// The registry task id (`bvyo7tkbe`, …) — the record's internal key
    /// (never model-facing: the launch text and the context note both
    /// identify the shell by its description alone) — or what the model
    /// calls an MCP server's task, which its note names.
    pub id: String,
    /// The exit code, or `None` when the process died to a signal.
    pub code: Option<i32>,
    /// Who stopped it, when somebody did: the user (the manager's `x`), or
    /// an agent's `bashkill`. Of a task it says no more than that somebody
    /// did, its server perhaps.
    pub stopper: Option<Stopper>,
    /// The last lines of output at exit, or the whole of what a task
    /// returned — context-only, never rendered.
    pub output_tail: String,
    /// What else the model is told of the end, like the output never
    /// rendered: that the command left something running, which stopped with
    /// it (`docs/tools/bash-tools.md`).
    pub note: Option<String>,
    /// What the server of a task asked the user while it ran, and how each
    /// went (`docs/extensions/mcp-elicitation.md`): the row under the
    /// headline, which the model doesn't read.
    pub answers: Option<String>,
    /// The launching subagent's **type label** (`general-purpose`), when a
    /// subagent launched the shell — the headline's ` · from the {type}
    /// agent` suffix and the context note's attribution
    /// (`docs/agents/agent-tool.md`). `None` = the main conversation.
    pub origin: Option<String>,
    /// The session did not end: it **stopped to ask for input** nobody was
    /// there to see (`docs/tools/bash-tools.md`). Still running, so the note names
    /// its session for `bashsend`/`bashkill`, and `output_tail` is its
    /// screen; `code` and `stopper` say nothing.
    pub waiting: bool,
    /// Wall-clock stamp of when the completion was recorded. Recorded but not
    /// displayed, like tool stamps. See `docs/rendering/timestamps.md`.
    pub timestamp: String,
}

impl BackgroundNotice {
    /// How it ended, where the end is of what this conversation began: a
    /// session that asks for input goes on, and a subagent's command is no
    /// action of this one's.
    #[must_use]
    pub fn ending(&self) -> Option<Ending> {
        (!self.waiting && self.origin.is_none()).then_some(Ending::Work {
            kind: self.kind,
            code: self.code,
            stopper: self.stopper,
        })
    }

    /// Did the command succeed (exit code 0, and nobody stopped it)? Picks
    /// the notice bullet colour: green for success, red otherwise — amber for
    /// a session [`waiting`](Self::waiting) for input, which has not ended.
    #[must_use]
    pub fn ok(&self) -> bool {
        !self.waiting && self.stopper.is_none() && self.code == Some(0)
    }

    /// The rendered one-liner: `Background command "{description}" {outcome}`
    /// — plus a ` · from the {type} agent` suffix when a subagent launched
    /// the shell — or `MCP task "docs - render" completed`.
    #[must_use]
    pub fn headline(&self) -> String {
        let mut headline = self.subject();
        headline.push(' ');
        headline.push_str(&self.outcome_phrase());
        if let Some(origin) = &self.origin {
            headline.push_str(&format!(" · from the {origin} agent"));
        }
        headline
    }

    /// What the notice is about, as its headline and the model's note begin.
    fn subject(&self) -> String {
        let what = match self.kind {
            BgKind::Shell => "Background command",
            BgKind::McpTask => "MCP task",
        };
        format!("{what} \"{}\"", self.description)
    }

    /// The outcome clause of the headline / context note — an ended shell's
    /// in the words a companion call naming it uses too
    /// ([`crate::background::exit_outcome`]). A task has no exit code to
    /// name, and may have been stopped by its server.
    #[must_use]
    pub fn outcome_phrase(&self) -> String {
        if self.waiting {
            return "is waiting for input".to_string();
        }
        let outcome = match (self.kind, self.code) {
            (BgKind::Shell, code) => return crate::background::exit_outcome(code, self.stopper),
            (BgKind::McpTask, _) if self.stopper.is_some() => "was stopped",
            (BgKind::McpTask, Some(0)) => "completed",
            (BgKind::McpTask, Some(_)) => "failed",
            (BgKind::McpTask, None) => "has an unknown outcome",
        };
        outcome.to_string()
    }

    /// The model-facing context note: the headline plus the output tail (the
    /// bracketed user-role form `context::context_messages` sends). Also the
    /// automatic follow-up turn's prompt text. A subagent-launched shell is
    /// attributed (`launched by the {type} agent`) so the reader knows whose
    /// task it belonged to.
    ///
    /// A session [`waiting`](Self::waiting) for input is still running, so its
    /// note names the session — the id `bashsend` and `bashkill` take — and
    /// shows its screen rather than a final output. A task's names the task,
    /// by the id the model was given when the call was left to the
    /// background: two of one tool read alike but for that. It goes straight
    /// on to what the call came to.
    #[must_use]
    pub fn context_text(&self) -> String {
        let tail = if self.output_tail.trim().is_empty() {
            "(no output)"
        } else {
            self.output_tail.trim_end_matches('\n')
        };
        let origin = self
            .origin
            .as_ref()
            .map(|agent| format!(" (launched by the {agent} agent)"))
            .unwrap_or_default();
        let head = format!(
            "[background] {}{origin} {}",
            self.subject(),
            self.outcome_phrase()
        );
        if self.waiting {
            return format!(
                "{head} (session {}).\nScreen (tail):\n{tail}\n\
                 Answer it with bashsend, or stop it with bashkill.",
                self.id,
            );
        }
        let note = self.note.as_ref().map(|note| format!("\n\n{note}"));
        let note = note.unwrap_or_default();
        match self.kind {
            BgKind::Shell => format!("{head}.\nFinal output (tail):\n{tail}{note}"),
            BgKind::McpTask => format!("{head} (task {}).\n{tail}{note}", self.id),
        }
    }
}

/// One background shell, as the pure state sees it (the process itself lives
/// in the boundary's `background::BackgroundRegistry`; its events — start,
/// output lines, exit — are applied here): a running one
/// ([`App::background`]), or one that has [`ended`](Self::ended) and that the
/// ↓ manager still lists ([`App::finished_shells`]). See
/// `docs/tools/background.md`.
///
/// A task an MCP server runs is one too, by its [`kind`](Self::kind): the
/// same list, pages, notices and counts look after both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundShell {
    /// The registry task id (`bvyo7tkbe`, …), or what the MCP manager calls
    /// a task (`mvyo7tkbe`).
    pub id: String,
    pub kind: BgKind,
    /// The command line, shown in the ↓ manager's list and details view: of
    /// a task, its call (`docs - render`).
    pub command: String,
    /// The model-supplied description (notices fall back to the command).
    pub description: Option<String>,
    /// Whether the model launched it — its completion then auto-starts a
    /// follow-up turn; a user-launched (`!` + Ctrl+B) shell only commits the
    /// notice.
    pub from_model: bool,
    /// The launching **subagent** (id + type), when one launched it — named on
    /// both of the ↓ manager's pages and used to route the completion
    /// note back into that agent's loop (`docs/agents/agent-tool.md`). `None` = the
    /// main conversation.
    pub origin: Option<crate::background::BgOrigin>,
    /// The live output **tail** (capped at `BG_TAIL_MAX_BYTES`, trimmed to
    /// line boundaries) — what the details view's output box tails and the
    /// completion notice snapshots. The full output is teed to the task's
    /// interim-output file at the boundary. Once the shell has ended, the
    /// lines its page shows are all that is kept. A task's is what its server
    /// said of it, a line each time, and then what the call came to.
    pub output: String,
    /// Whether `output` has let older lines go.
    pub output_trimmed: bool,
    /// Whether `output` is a terminal session's screen, a picture whose
    /// columns line up, rather than a pipe's log.
    pub is_screen: bool,
    /// The most [`output_lines`](Self::output_lines) there have been at once,
    /// counted as far as `BG_OUTPUT_LINES`. The details page's box keeps a
    /// row for each: neither a program that clears its screen to draw it
    /// again nor a long line that pushes several out of the tail moves the
    /// page.
    pub most_lines: usize,
    /// How long the shell has been running — boundary-injected before each
    /// draw ([`App::set_background_runtime`], the `set_status_times` pattern)
    /// — or, once it has [`ended`](Self::ended), how long it ran.
    pub runtime: Duration,
    /// How it ended; `None` while it runs.
    pub ended: Option<ShellEnd>,
}

/// How a background shell ended ([`App::bg_exited`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellEnd {
    /// The exit code, or `None` when a signal ended it.
    pub code: Option<i32>,
    /// Whether it was stopped: by the ↓ manager's `x`, the model's
    /// `bashkill` or an interrupted wait — or, a task, by its own server.
    pub killed: bool,
    /// When, in Unix seconds, so the page can say it against the clock it is
    /// read by ([`FinishClock`]) — `None` without one
    /// ([`App::set_unix_clock`]).
    pub at: Option<i64>,
}

impl ShellEnd {
    /// Did the command succeed: exit code 0, and nobody stopped it?
    #[must_use]
    pub fn ok(self) -> bool {
        !self.killed && self.code == Some(0)
    }
}

impl BackgroundShell {
    /// The lines of [`output`](Self::output) worth showing: the blank ones at
    /// either end say nothing.
    pub fn output_lines(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.output.trim_matches('\n').lines()
    }

    /// Bring [`most_lines`](Self::most_lines) up to date with a changed
    /// `output`. Read from the end, so a flood of output costs a few lines an
    /// event rather than the whole tail.
    pub(crate) fn count_lines(&mut self) {
        let lines = self.output_lines().rev().take(BG_OUTPUT_LINES).count();
        self.most_lines = self.most_lines.max(lines);
    }

    /// The shell ended, as `end` says. Its output changes no more and nothing
    /// scrolls it, so the lines its page shows are kept and the rest of the
    /// tail is let go; and the page holds a row for each of those, no longer
    /// for lines a cleared screen once had.
    fn finish(&mut self, end: ShellEnd) {
        let output = self.output.trim_matches('\n');
        let start = output
            .rmatch_indices('\n')
            .map(|(at, _)| at + 1)
            .skip(BG_OUTPUT_LINES - 1)
            // On a blank line the text would open on the blank rows
            // `output_lines` drops, and the page would lose one.
            .find(|&at| !output[at..].starts_with('\n'))
            .unwrap_or(0);
        self.output_trimmed |= start > 0;
        self.output = output[start..].to_string();
        self.most_lines = 0;
        self.count_lines();
        self.ended = Some(end);
    }
}

/// The most lines of a shell's output the ↓ manager's details page shows.
pub(crate) const BG_OUTPUT_LINES: usize = 10;

/// The retained size of a background shell's in-memory output tail. Trimmed
/// from the **front** on line boundaries, so the details view / completion
/// notice always see the newest lines.
const BG_TAIL_MAX_BYTES: usize = 16 * 1024;

/// How many finished shells the ↓ manager lists, the newest. Each holds at
/// most [`BG_TAIL_MAX_BYTES`] of output, so an app that runs shells all day
/// keeps a bounded amount of them (`docs/performance/memory.md`).
pub(crate) const BG_FINISHED_MAX: usize = 64;

/// How much of a finished shell's tail rides its completion notice into the
/// model's context — enough to summarise from without bloating every later
/// turn (the full output is still in the task's interim-output file).
const BG_NOTICE_TAIL_MAX_BYTES: usize = 4 * 1024;

/// …and at most this many lines of it.
const BG_NOTICE_TAIL_MAX_LINES: usize = 30;

/// What a background shell left behind when it exited ([`App::bg_exited`]) —
/// held in `App::pending_bg` and settled at the next **safe boundary**
/// (a tool resolution / segment flush mid-turn, else the turn end; at once
/// while idle): the loop records a [`BackgroundNotice`] for it, its
/// [`context_text`](BgCompletion::context_text) having already been posted
/// onto the registry's notice board for the in-flight agent. See
/// `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgCompletion {
    pub id: String,
    pub kind: BgKind,
    pub command: String,
    pub description: Option<String>,
    pub from_model: bool,
    /// The launching subagent, when one did — the boundary routes the note
    /// into that agent's running loop first, falling back to the shared
    /// board when it already settled (`docs/agents/agent-tool.md`).
    pub origin: Option<crate::background::BgOrigin>,
    /// Exit code, or `None` when the process died to a signal.
    pub code: Option<i32>,
    /// Who stopped it, when somebody did.
    pub stopper: Option<Stopper>,
    /// The output tail at exit (already capped for the notice) — or, for a
    /// session [`waiting`](Self::waiting), its screen as it asks. For a task,
    /// all its call came to: its result is nowhere else, and is capped as
    /// any call's is.
    pub output_tail: String,
    /// What else the model is told of the end ([`BackgroundNotice::note`]).
    pub note: Option<String>,
    /// What the user answered on the way ([`BackgroundNotice::answers`]).
    pub answers: Option<String>,
    /// Not an exit: the session stopped to ask for input nobody saw
    /// ([`App::bg_waiting`], `docs/tools/bash-tools.md`), and runs on.
    pub waiting: bool,
}

impl BgCompletion {
    /// The notice's display description: the model's `description` argument,
    /// falling back to the command line.
    #[must_use]
    pub fn display_description(&self) -> &str {
        self.description.as_deref().unwrap_or(&self.command)
    }

    /// This completion with what the registry remembers of the shell's end
    /// ([`BackgroundRegistry::ended`]), more than its `Exited` says: who
    /// stopped it, or else what it left running or cut off, which the model
    /// is told of as in a call's own report.
    ///
    /// [`BackgroundRegistry::ended`]: crate::background::BackgroundRegistry::ended
    #[must_use]
    pub fn ended_as(self, ended: &crate::background::EndedSession) -> Self {
        let left = match ended.stopper {
            Some(_) => None,
            None => crate::llm::left_behind::note(&self.command, ended.stranded),
        };
        Self {
            stopper: ended.stopper,
            note: left.map(str::to_string),
            ..self
        }
    }

    /// The model-facing context note — byte-identical to the
    /// [`BackgroundNotice::context_text`] the settle later records for this
    /// completion, so the note the in-flight agent injects mid-turn and the
    /// one every later turn's derived context replays never diverge (the
    /// timestamp, stamped only at settle, plays no part in the text).
    #[must_use]
    pub fn context_text(&self) -> String {
        self.notice(String::new()).context_text()
    }

    /// The note the model is told this by.
    #[must_use]
    pub fn note_to_model(&self) -> Note {
        let notice = self.notice(String::new());
        Note {
            text: notice.context_text(),
            ended: notice.ending().map(|how| Ended {
                what: notice.description,
                how,
            }),
        }
    }

    /// The notice this completion is recorded as, stamped `timestamp`.
    fn notice(&self, timestamp: String) -> BackgroundNotice {
        BackgroundNotice {
            kind: self.kind,
            description: self.display_description().to_string(),
            id: self.id.clone(),
            code: self.code,
            stopper: self.stopper,
            output_tail: self.output_tail.clone(),
            note: self.note.clone(),
            answers: self.answers.clone(),
            origin: self.origin_label(),
            waiting: self.waiting,
            timestamp,
        }
    }

    /// The launching subagent's type label, when one launched the shell —
    /// what the notice displays and persists.
    #[must_use]
    pub fn origin_label(&self) -> Option<String> {
        self.origin.as_ref().map(|origin| origin.agent_type.clone())
    }
}

/// A notice held for the conversation until the model reads it — a shell's
/// [`BgCompletion`] or an agent's [`AgentNotice`] — beside the number of the
/// board note carrying it to the model
/// ([`PendingNotice::seq`](crate::background::PendingNotice::seq); `None` when
/// none does: a subagent's shell reports to that agent's own queue).
///
/// The number is what places the notice in the conversation: the in-flight
/// agent announces each note it reads
/// ([`StreamEvent::NoticeDelivered`](crate::stream::StreamEvent::NoticeDelivered))
/// and the loop records the held notice right there, which is the one place
/// the transcript can put it without claiming the model read it earlier than
/// it did. What no agent reads settles at the turn's end, to ride the next
/// turn's context. See `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held<T> {
    pub seq: Option<u64>,
    pub notice: T,
}

/// Which page of the ↓ background manager band is showing. The band is
/// **inline** (it replaces the composer, exactly like the `/model` picker —
/// never an alternate-screen [`View`]) and owns every key while open. See
/// `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackgroundView {
    /// The shells that run ([`App::background`]), a selectable row each, and
    /// under them the row that opens the finished ones. Never empty in the
    /// app: the band opens from the footer indicator, which has a shell to
    /// count, and one that ends goes from its row to that last one — the
    /// renderer's `No background shells` page is the defensive fallback for a
    /// band opened with neither.
    List {
        /// The highlighted row: a running shell's index, or one past the last
        /// for the finished ones' row, a stop once there are any. It stays on
        /// what it is on as shells start and end.
        selected: usize,
    },
    /// The shells that have finished ([`App::finished_shells`]), a selectable
    /// row each.
    Earlier {
        /// The highlighted row, which follows its shell as others join them.
        selected: usize,
    },
    /// One shell's details: how it stands and its command over its output
    /// box. Keyed by id, so the page stays on its shell whatever the others
    /// do, and as it ends.
    Details { id: String },
}

/// The completion-notice tail of a shell's output: the last
/// [`BG_NOTICE_TAIL_MAX_LINES`] lines, additionally capped at
/// [`BG_NOTICE_TAIL_MAX_BYTES`] (front-trimmed on line, then char,
/// boundaries) — what rides the notice into the model's context.
fn notice_tail(output: &str) -> String {
    let trimmed = output.trim_end_matches('\n');
    if trimmed.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = trimmed.split('\n').collect();
    let keep = lines.len().min(BG_NOTICE_TAIL_MAX_LINES);
    let mut tail = lines[lines.len() - keep..].join("\n");
    let start = tail_start(&tail, BG_NOTICE_TAIL_MAX_BYTES);
    tail.drain(..start);
    tail
}

impl App {
    /// The running background shells, oldest first (see `docs/tools/background.md`).
    #[must_use]
    pub fn background(&self) -> &[BackgroundShell] {
        &self.background
    }

    /// How many of `kind` are running.
    #[must_use]
    pub fn running_count(&self, kind: BgKind) -> usize {
        self.background
            .iter()
            .filter(|job| job.kind == kind)
            .count()
    }

    /// The shells that ended in this conversation, newest first: what the ↓
    /// manager lists as earlier in the session, up to `BG_FINISHED_MAX`.
    #[must_use]
    pub const fn finished_shells(&self) -> &VecDeque<BackgroundShell> {
        &self.finished_shells
    }

    /// The shell with this registry id, running or finished.
    #[must_use]
    pub fn background_shell(&self, id: &str) -> Option<&BackgroundShell> {
        let mut shells = self.background.iter().chain(&self.finished_shells);
        shells.find(|shell| shell.id == id)
    }

    /// The shell the ↓ manager's details page is watching, if that page is
    /// open: the one place a shell's output is drawn
    /// ([`ui::background_view_lines`](crate::ui::background_view_lines)).
    #[must_use]
    pub fn watched_background_shell(&self) -> Option<&BackgroundShell> {
        let Some(BackgroundView::Details { id }) = &self.background_view else {
            return None;
        };
        self.background_shell(id)
    }

    /// Whether shell `id`'s output is on screen: its details page is open
    /// and neither an overlay nor a modal covers it. A chunk
    /// ([`bg_output`](App::bg_output)) or a screen
    /// ([`bg_screen`](App::bg_screen)) for a shell that isn't changes nothing
    /// a frame would show, so the loop books no frame for it: a background
    /// shell that keeps printing must not keep an idle app drawing
    /// (`docs/performance/idle-cpu.md`). The chunk is still kept, for the
    /// page and the completion notice, and an overlay's return repaints the
    /// region whole.
    #[must_use]
    pub fn bg_output_shown(&self, id: &str) -> bool {
        !self.view.is_overlay()
            && !self.modal_open()
            && self
                .watched_background_shell()
                .is_some_and(|shell| shell.id == id)
    }

    /// Is the footer's shell indicator lit (↓ pressed, Enter pending)?
    /// [`ui::footer_model_line`] paints that segment on cyan while it is.
    ///
    /// [`ui::footer_model_line`]: crate::ui::footer_model_line
    #[must_use]
    pub const fn background_focused(&self) -> bool {
        self.background_focus
    }

    /// A background shell started (the registry's `BgEvent::Started`): list it
    /// so the footer count, the summary suffix, and the ↓ manager see it —
    /// the one shared list, whatever session view is up, so a subagent's
    /// launch stacks into the same count (`origin` says whose it is).
    pub fn bg_started(
        &mut self,
        id: &str,
        command: &str,
        description: Option<String>,
        from_model: bool,
        origin: Option<crate::background::BgOrigin>,
    ) {
        self.list_running(BackgroundShell {
            id: id.to_string(),
            kind: BgKind::Shell,
            command: command.to_string(),
            description,
            from_model,
            origin,
            output: String::new(),
            output_trimmed: false,
            is_screen: false,
            most_lines: 0,
            runtime: Duration::ZERO,
            ended: None,
        });
    }

    /// A call goes on in the background as a task its MCP server runs
    /// ([`McpEvent::TaskStarted`](crate::llm::mcp::McpEvent::TaskStarted)),
    /// with what the server last said it is doing: list it with the shells.
    /// The lead made the call, so its end starts the turn that reports it.
    pub fn mcp_task_started(&mut self, id: &str, call: &str, message: Option<&str>) {
        self.list_running(BackgroundShell {
            id: id.to_string(),
            kind: BgKind::McpTask,
            command: call.to_string(),
            description: None,
            from_model: true,
            origin: None,
            output: String::new(),
            output_trimmed: false,
            is_screen: false,
            most_lines: 0,
            runtime: Duration::ZERO,
            ended: None,
        });
        if let Some(message) = message {
            self.mcp_task_news(id, message);
        }
    }

    /// What the call that began task `id` was given, `scene: "intro"`, which
    /// tells it from another of the same tool. It is read off the call's own
    /// cell, whose text for the model names the task: there a secret is still
    /// the placeholder the model wrote. `None` for a call that was given
    /// nothing, or that is no longer in the conversation.
    #[must_use]
    pub fn mcp_task_arguments(&self, id: &str) -> Option<String> {
        let call = self.history.iter().rev().find_map(|item| match item {
            HistoryItem::Tool(tool) => (tool.status == ToolStatus::Backgrounded
                && crate::mcp::is_mcp_display_name(&tool.name)
                && tool.context_text().contains(id))
            .then_some(tool),
            _ => None,
        })?;
        Some(crate::mcp::pretty_args(&call.args)).filter(|given| !given.is_empty())
    }

    /// The server of task `id` says what it is doing now: one more line of
    /// what its page shows. Unknown ids are dropped, as a chunk is
    /// ([`bg_output`](App::bg_output)).
    pub fn mcp_task_news(&mut self, id: &str, message: &str) {
        self.bg_output(id, &format!("{}\n", message.trim_end()));
    }

    /// Task `id` is over: it goes to the finished ones with what its call
    /// came to under what its server said of it, and the completion that
    /// carries all of that to the model is returned, as an exit's is
    /// ([`bg_exited`](App::bg_exited)).
    pub fn mcp_task_ended(&mut self, id: &str, end: &McpTaskEnd) -> Option<BgCompletion> {
        self.mcp_task_news(id, &end.text);
        let (code, killed) = match end.how {
            McpTaskOutcome::Done => (Some(0), false),
            McpTaskOutcome::Failed => (Some(1), false),
            McpTaskOutcome::Stopped => (None, true),
            McpTaskOutcome::Unknown => (None, false),
        };
        let mut completion = self.bg_exited(id, code, killed)?;
        completion.output_tail.clone_from(&end.text);
        completion.answers.clone_from(&end.answers);
        if end.image {
            completion.output_tail = format!(
                "{}\n\n[It returned a picture too: {TASK_OUTPUT_TOOL} shows it, with task_id {id}.]",
                end.text.trim_end()
            );
        }
        Some(completion)
    }

    /// Put what has just started on the list of what runs. It joins just
    /// above the finished ones' row, which a highlight there stays on: `x`
    /// must not find a shell nobody chose under it.
    fn list_running(&mut self, shell: BackgroundShell) {
        if let Some(BackgroundView::List { selected }) = &mut self.background_view
            && *selected == self.background.len()
            && !self.finished_shells.is_empty()
        {
            *selected += 1;
        }
        self.background.push(shell);
    }

    /// Append a chunk of a background shell's live output (the registry's
    /// `BgEvent::Output`), keeping only the newest `BG_TAIL_MAX_BYTES` —
    /// trimmed from the front on line boundaries so the details view always
    /// tails whole lines. Unknown ids (a chunk racing its shell's removal)
    /// are dropped.
    pub fn bg_output(&mut self, id: &str, chunk: &str) {
        let Some(shell) = self.background.iter_mut().find(|shell| shell.id == id) else {
            return;
        };
        shell.output.push_str(chunk);
        let start = tail_start(&shell.output, BG_TAIL_MAX_BYTES);
        if start > 0 {
            shell.output.drain(..start);
            shell.output_trimmed = true;
        }
        shell.count_lines();
    }

    /// Replace a TTY session's output with its screen as it now stands (the
    /// registry's `BgEvent::Screen` — `docs/tools/interactive-shell.md`): a
    /// terminal is a picture, not a log, so each screen supersedes the last
    /// and the details box shows what a terminal would. Unknown ids (a screen
    /// racing its shell's removal) are dropped.
    pub fn bg_screen(&mut self, id: &str, text: &str) {
        if let Some(shell) = self.background.iter_mut().find(|shell| shell.id == id) {
            shell.output.clear();
            shell.output.push_str(text);
            shell.is_screen = true;
            shell.count_lines();
        }
    }

    /// Inject a background shell's runtime before a draw (the
    /// [`set_status_times`](App::set_status_times) pattern — the started
    /// clocks live at the boundary). Unknown ids are ignored.
    pub fn set_background_runtime(&mut self, id: &str, runtime: Duration) {
        if let Some(shell) = self.background.iter_mut().find(|shell| shell.id == id) {
            shell.runtime = runtime;
        }
    }

    /// A background shell exited (the registry's `BgEvent::Exited`): it goes
    /// from the running shells to the [finished ones](App::finished_shells),
    /// and its completion is returned for the loop to settle — deferred to
    /// the next safe boundary while a turn is in flight
    /// ([`defer_bg_completion`](App::defer_bg_completion)), else settled at
    /// once. The ↓ manager stays where it is: a details page goes on showing
    /// its shell, whose end is what it was opened to see, and a highlight
    /// stays on its own. Only the page of the oldest finished shell, pushed
    /// off the end of the list, goes back to it. Closed, it has no way in
    /// once the last one has ended. `None` for an unknown id (already swept —
    /// e.g. by `/clear` — so no notice is owed).
    pub fn bg_exited(&mut self, id: &str, code: Option<i32>, killed: bool) -> Option<BgCompletion> {
        let index = self.background.iter().position(|shell| shell.id == id)?;
        let mut shell = self.background.remove(index);
        if self.background.is_empty() {
            // The footer's indicator goes with the last shell — nothing left
            // to keep lit, or for a hidden Enter to open.
            self.background_focus = false;
        }
        let completion = BgCompletion {
            id: shell.id.clone(),
            kind: shell.kind,
            command: shell.command.clone(),
            description: shell.description.clone(),
            from_model: shell.from_model,
            origin: shell.origin.clone(),
            code,
            // Which of the two that can stop one, the registry knows
            // ([`BgCompletion::ended_as`]).
            stopper: killed.then_some(Stopper::User),
            note: None,
            answers: None,
            output_tail: notice_tail(&shell.output),
            waiting: false,
        };
        shell.finish(ShellEnd {
            code,
            killed,
            at: self.unix_clock.map(|clock| clock()),
        });
        self.finished_shells.push_front(shell);
        let pushed_off = (self.finished_shells.len() > BG_FINISHED_MAX)
            .then(|| self.finished_shells.pop_back())
            .flatten();
        let last = self.finished_shells.len() - 1;
        match &mut self.background_view {
            // Enter and `x` go on meaning the row the user chose. The rows
            // under the shell that ended are one up, and its own highlight
            // goes to the last of them, the finished ones', where it is now.
            Some(BackgroundView::List { selected }) => {
                if *selected == index {
                    *selected = self.background.len();
                } else if *selected > index {
                    *selected -= 1;
                }
            }
            // It joined them at the top.
            Some(BackgroundView::Earlier { selected }) => *selected = (*selected + 1).min(last),
            Some(BackgroundView::Details { id })
                if pushed_off.is_some_and(|shell| shell.id == *id) =>
            {
                self.background_view = Some(BackgroundView::Earlier { selected: last });
            }
            _ => {}
        }
        Some(completion)
    }

    /// List the finished shells a conversation was recorded with, in the
    /// order they ended (`session::Rollout::shells`): for a resume, a fork or
    /// a switch to another directory, once the load has cleared the list.
    /// Their ends are old news, so no notice is owed for them.
    pub fn restore_finished_shells(&mut self, recorded: Vec<BackgroundShell>) {
        let newest = recorded.into_iter().rev().take(BG_FINISHED_MAX);
        self.finished_shells = newest.collect();
    }

    /// The app is closing, which stops the shells still running: list them
    /// as stopped, since no event loop is left to hear them end
    /// ([`bg_exited`](App::bg_exited)). They are what a resume is most likely
    /// to be asked for, the dev server among them. The tasks of MCP servers
    /// stay: those go on, and a resume follows them again
    /// (`docs/extensions/mcp-tasks.md`).
    pub fn stop_background_shells(&mut self) {
        let end = ShellEnd {
            code: None,
            killed: true,
            at: self.unix_clock.map(|clock| clock()),
        };
        let stops = |job: &mut BackgroundShell| job.kind == BgKind::Shell;
        for mut shell in self.background.extract_if(.., stops) {
            shell.finish(end);
            self.finished_shells.push_front(shell);
        }
        self.finished_shells.truncate(BG_FINISHED_MAX);
    }

    /// A background session stopped to ask for input nobody saw (the
    /// registry's `BgEvent::Waiting`, `docs/tools/bash-tools.md`): its notice, for
    /// the loop to settle like a completion's — posted for the model, and
    /// recorded at the next safe boundary — while the shell **stays** in the
    /// list, still running. `None` for an unknown id.
    #[must_use]
    pub fn bg_waiting(&self, id: &str) -> Option<BgCompletion> {
        let shell = self.background.iter().find(|shell| shell.id == id)?;
        Some(BgCompletion {
            id: shell.id.clone(),
            kind: shell.kind,
            command: shell.command.clone(),
            description: shell.description.clone(),
            from_model: shell.from_model,
            origin: shell.origin.clone(),
            code: None,
            stopper: None,
            output_tail: notice_tail(&shell.output),
            note: None,
            answers: None,
            waiting: true,
        })
    }

    /// Hold a completion that landed mid-turn until the model reads it —
    /// `seq` the board note that carries it there ([`Held`]).
    pub fn defer_bg_completion(&mut self, completion: BgCompletion, seq: Option<u64>) {
        self.pending_bg.push_back(Held {
            seq,
            notice: completion,
        });
    }

    /// The held completion board note `seq` carried — the in-flight agent
    /// just read it (`StreamEvent::NoticeDelivered`), so it settles now, in
    /// that place. `None` when no held completion is that note's.
    pub fn take_delivered_bg_completion(&mut self, seq: u64) -> Option<BgCompletion> {
        let index = self
            .pending_bg
            .iter()
            .position(|held| held.seq == Some(seq))?;
        self.pending_bg.remove(index).map(|held| held.notice)
    }

    /// Drain the held completions (empty when none is held) — what no agent
    /// read: the loop settles them at every turn end (`StreamDone`, `Error`,
    /// and the Esc interrupt alike) and at an idle arrival, to ride the next
    /// turn's context. See `docs/tools/background.md`.
    pub fn take_pending_bg_completions(&mut self) -> Vec<Held<BgCompletion>> {
        self.pending_bg.drain(..).collect()
    }

    /// Record a completion's [`BackgroundNotice`] in history (stamped like
    /// every recorded item) and return it for the loop to commit to
    /// scrollback. The notice is what repaints on resize, lists in the Ctrl+O
    /// transcript, and rides the derived context to the model.
    pub fn record_background_notice(&mut self, completion: &BgCompletion) -> BackgroundNotice {
        let notice = completion.notice(self.now_stamp());
        self.history.push(HistoryItem::Background(notice.clone()));
        notice
    }

    /// Can Ctrl+B move the current command to the background? True while the
    /// front tool is a **running command** — a model shell launch, a
    /// companion waiting on its session (the wait ends, the session runs on
    /// — `docs/tools/interactive-shell.md`) or a `!`
    /// shell turn — the only runners that poll the registry's background
    /// request — **or while a foreground agent group runs** (its wait reads
    /// the same latch, which wakes it, and hands the rest of the group over,
    /// `docs/agents/agent-tool.md`) **or while an `agentoutput` waits** on an agent
    /// (the wait ends, the agent runs on — `docs/agents/agent-tools.md`), an
    /// `mcptaskoutput` on a server's task (`docs/extensions/mcp-tasks.md`),
    /// and a persistent turn's `sleep` (`docs/llm/persistent-mode.md`). See
    /// `docs/tools/background.md`.
    #[must_use]
    pub fn can_move_to_background(&self) -> bool {
        if self
            .agent_group
            .as_ref()
            .is_some_and(|group| !group.background)
        {
            return true;
        }
        self.tool_queue.front().is_some_and(|tool| {
            tool.status == ToolStatus::Running
                && (tool.shell
                    || matches!(
                        tool.name.as_str(),
                        "Bash"
                            | crate::llm::tools::POWERSHELL_DISPLAY
                            | crate::llm::tools::POWERSHELL_WAIT_DISPLAY
                            | crate::llm::tools::BASH_SEND_DISPLAY
                            | crate::llm::tools::BASH_WAIT_DISPLAY
                            | crate::llm::tools::BASH_SESSION_TOOL_DISPLAY
                            | crate::llm::tools::AGENT_OUTPUT_DISPLAY
                            | crate::llm::mcp::TASK_OUTPUT_DISPLAY
                            | crate::llm::sleep::SLEEP_TOOL_DISPLAY
                    ))
        })
    }

    /// Should ↓ light up the footer's shell indicator? Only from an
    /// idle-looking composer — empty, not in shell mode, no palette/file band
    /// open — and only while a shell is actually **running**: the highlight
    /// lands *on* the footer's `{n} shell(s)` segment, so with no segment
    /// there is nothing to light and ↓ keeps its history-recall/cursor
    /// meaning. The manager has no hidden keybinding — no count, no way in,
    /// to the [finished ones](App::finished_shells) either.
    pub(super) fn background_focusable(&self) -> bool {
        !self.background.is_empty()
            && self.input.is_empty()
            && !self.shell_mode
            && self.command_menu.is_none()
            && self.file_search.is_none()
    }

    /// Open the ↓ manager band on the shell list, dismissing whatever shared
    /// the composer (the shortcuts band; the pickers own their keys, so they
    /// can't be open here) — including the footer highlight the band replaces.
    pub fn open_background_view(&mut self) {
        self.shortcuts_open = false;
        self.backtrack = Backtrack::default();
        self.background_focus = false;
        self.background_view = Some(BackgroundView::List { selected: 0 });
    }

    /// Keys while the footer's shell indicator is lit — the step ↓ takes
    /// *before* the band opens (Claude-Code-style, `docs/tools/background.md`).
    /// `Enter` opens the manager the indicator points at; `Esc`, `↑` and
    /// `Ctrl+C` dismiss the highlight; a second `↓` keeps it (there is only
    /// the one indicator). Returns `None` for every other key — the highlight
    /// clears and the key goes on to do its normal job (codex's
    /// reset-after-activity, the `?` band's rule).
    pub(super) fn on_key_background_focus(&mut self, key: KeyEvent) -> Option<Action> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.background_focus = false;
            return Some(Action::None);
        }
        match key.code {
            // A *plain* Enter opens the band. Alt/Shift+Enter stay the newline
            // keys (docs/input/shift-enter.md) — they fall through below, dismissing
            // the highlight and inserting the newline, like Ctrl+J does.
            KeyCode::Enter
                if !key
                    .modifiers
                    .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT) =>
            {
                self.open_background_view();
                Some(Action::None)
            }
            // A second ↓ steps past the shell indicator into the agent
            // roster's selection when one is listed (`docs/agents/agent-tool.md`) —
            // onto the last picked agent's row when there is one, else
            // `● main`; with no roster it keeps the highlight (the one
            // indicator).
            KeyCode::Down => {
                if self.agent_selectable() {
                    self.background_focus = false;
                    self.agent_selection = Some(self.agent_selection_start());
                }
                Some(Action::None)
            }
            KeyCode::Esc | KeyCode::Up => {
                self.background_focus = false;
                Some(Action::None)
            }
            _ => {
                self.background_focus = false;
                None
            }
        }
    }

    /// Close the ↓ manager band; the composer returns on the next draw.
    pub fn close_background_view(&mut self) {
        self.background_view = None;
    }

    /// Keys while the ↓ background manager band is open — it owns **every**
    /// key (routed at the top of [`on_key`](App::on_key)), like the `/model`
    /// picker. Its lists: ↑/↓ move wrapping at the ends, Enter views what is
    /// highlighted, `x` stops it. Details: Esc/Enter/Space close, `x` stops.
    /// `x` does nothing where nothing runs, ← goes back to the page that
    /// leads here, and Esc/Ctrl+C close from any. See
    /// `docs/tools/background.md`.
    pub(super) fn on_key_background(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_background_view();
            return Action::None;
        }
        let Some(view) = self.background_view.as_mut() else {
            return Action::None;
        };
        match view {
            BackgroundView::List { selected } => {
                // The finished ones' row is a stop once there are any.
                let stops = self.background.len() + usize::from(!self.finished_shells.is_empty());
                let shell = self.background.get(*selected);
                match key.code {
                    KeyCode::Up => *selected = wrap_step(*selected, stops, -1),
                    KeyCode::Down => *selected = wrap_step(*selected, stops, 1),
                    KeyCode::Enter => {
                        if let Some(id) = shell.map(|shell| shell.id.clone()) {
                            *view = BackgroundView::Details { id };
                        } else if !self.finished_shells.is_empty() {
                            *view = BackgroundView::Earlier { selected: 0 };
                        }
                    }
                    KeyCode::Char('x') => {
                        if let Some(shell) = shell {
                            return Action::KillBackground(shell.id.clone());
                        }
                    }
                    KeyCode::Esc => self.close_background_view(),
                    _ => {}
                }
            }
            BackgroundView::Earlier { selected } => {
                let len = self.finished_shells.len();
                match key.code {
                    KeyCode::Up => *selected = wrap_step(*selected, len, -1),
                    KeyCode::Down => *selected = wrap_step(*selected, len, 1),
                    KeyCode::Enter => {
                        if let Some(shell) = self.finished_shells.get(*selected) {
                            let id = shell.id.clone();
                            *view = BackgroundView::Details { id };
                        }
                    }
                    KeyCode::Left => {
                        let selected = self.background.len();
                        *view = BackgroundView::List { selected };
                    }
                    KeyCode::Esc => self.close_background_view(),
                    _ => {}
                }
            }
            BackgroundView::Details { id } => match key.code {
                // To its row, wherever that is by now.
                KeyCode::Left => {
                    let mut finished = self.finished_shells.iter();
                    *view = if let Some(selected) = finished.position(|shell| shell.id == *id) {
                        BackgroundView::Earlier { selected }
                    } else {
                        let mut running = self.background.iter();
                        let selected = running.position(|shell| shell.id == *id).unwrap_or(0);
                        BackgroundView::List { selected }
                    };
                }
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char(' ') => self.close_background_view(),
                KeyCode::Char('x') if self.background.iter().any(|shell| shell.id == *id) => {
                    return Action::KillBackground(id.clone());
                }
                _ => {}
            },
        }
        Action::None
    }
}
