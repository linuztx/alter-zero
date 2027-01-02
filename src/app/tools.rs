//! Tool-call bookkeeping: the parallel batch queue, the running call's live
//! output, and how a call resolves.
//! See `docs/tools/tools.md` and `docs/tools/parallel-tools.md`.

use super::*;
use crate::stream::RoundCall;
use std::path::PathBuf;
use std::time::Duration;

/// The output recorded on a tool that was still running when the user
/// interrupted: it resolves as [`ToolStatus::Failed`] with this explanation
/// (codex: an aborted tool "may have partially executed").
pub const INTERRUPT_TOOL_OUTPUT: &str = "Interrupted by user";

/// The output recorded on a tool that was still running when the backend
/// reported a [`crate::stream::StreamEvent::Error`] — the turn died before the
/// tool's `ToolEnd` could arrive, so it resolves as [`ToolStatus::Failed`]
/// with this explanation ([`INTERRUPT_TOOL_OUTPUT`]'s error-path twin).
pub const ERROR_TOOL_OUTPUT: &str = "Interrupted by a backend error";

/// A call's wire identity as a batch announcement stamps it — the provider's
/// id, the call's position in its round, the model's verbatim arguments and
/// whether they came wrapped in a `toolcall` — `None` and `false` for a batch
/// no round announced. Named fields rather than a tuple: the id and the
/// arguments are both `Option<String>`, and a swap between them would still
/// compile.
#[derive(Debug, Clone, Default)]
struct Identity {
    call_id: Option<String>,
    position: Option<usize>,
    arguments: Option<String>,
    via_toolcall: bool,
}

/// A tool round as the backend announced it ([`StreamEvent::RoundCalls`]):
/// the batch id its records share, and its calls in the model's order with a
/// cursor per kind — the visible calls pair with the batch announcement in
/// order, the task calls with their results in order, the agent launches by
/// the ids their specs carry — so every record the round resolves into is
/// stamped with the provider's id for *that* call (`docs/llm/prompt-caching.md`).
#[derive(Debug)]
pub(crate) struct OpenRound {
    pub(super) batch: u64,
    calls: Vec<RoundCall>,
    batch_announced: bool,
    tasks_taken: usize,
}

/// Whether a round's call gets a cell: everything but a task call (no cell
/// anywhere, `docs/tools/task-tools.md`) and an agent launch (its own group
/// cell, `docs/agents/agent-tool.md`). The calls that do are what a batch
/// announcement lists, in the model's order — the main view's rule and a
/// subagent view's (`crate::agents::AgentRun`).
pub(crate) fn has_cell(call: &RoundCall) -> bool {
    !crate::tasks::is_task_tool(&call.name) && call.name != crate::llm::tools::AGENT_TOOL_NAME
}

impl OpenRound {
    /// The next task call of the round, in the model's order — task calls
    /// resolve through their own events, one per call, in that order
    /// (`docs/tools/task-tools.md`) — with its position in the round.
    pub(super) fn take_task_call(&mut self) -> Option<(usize, &RoundCall)> {
        let index = self.tasks_taken;
        self.tasks_taken += 1;
        self.calls
            .iter()
            .enumerate()
            .filter(|(_, call)| crate::tasks::is_task_tool(&call.name))
            .nth(index)
    }

    /// The round's calls that get a cell ([`has_cell`]) in the model's order,
    /// which is the order the batch announcement lists them in, each with
    /// its position in the round.
    fn visible(&self) -> impl Iterator<Item = (usize, &RoundCall)> {
        self.calls
            .iter()
            .enumerate()
            .filter(|(_, call)| has_cell(call))
    }

    /// Where the call `id` sits in the round — how a subagent launch, which
    /// carries its call's id on its spec, learns its position.
    pub(super) fn position_of(&self, id: &str) -> Option<usize> {
        self.calls.iter().position(|call| call.id == id)
    }
}

impl App {
    /// The backend announced a tool round ([`StreamEvent::RoundCalls`]): open
    /// it under a fresh batch id so the records its cells resolve into share
    /// one round and carry the provider's own call ids.
    pub fn open_round(&mut self, calls: Vec<RoundCall>) {
        // The round's calls are all made: nothing more of them streams
        // (docs/tools/write-streaming.md).
        self.tool_drafts.seal();
        self.next_batch += 1;
        self.round = Some(OpenRound {
            batch: self.next_batch,
            calls,
            batch_announced: false,
            tasks_taken: 0,
        });
    }

    /// The batch id of the round announced last, while one is open.
    #[must_use]
    pub fn open_round_batch(&self) -> Option<u64> {
        self.round.as_ref().map(|round| round.batch)
    }
    /// Announce a **parallel batch** of tool calls the model requested this
    /// round (each [`ToolCallSummary`]'s `name`/`args` for the `● name(args)`
    /// header), all queued as [`ToolStatus::Waiting`] so the live region shows
    /// every call at once — the ones not yet running as `⎿ Waiting…`. Sequential
    /// execution then flips them to `Running` one at a time via
    /// [`start_tool`](App::start_tool). Called by the boundary on a
    /// [`crate::stream::StreamEvent::ToolBatch`]; a backend that never batches
    /// (the `!` shell, the dummy's lone calls) skips it and a lone
    /// [`start_tool`](App::start_tool) still works. See `docs/tools/parallel-tools.md`.
    pub fn start_tool_batch(&mut self, items: &[ToolCallSummary]) {
        // The round came back: a request that was retrying, or waiting for a
        // lost connection, got through — the wires that deliver a call whole
        // stream no delta ahead of this (`docs/llm/offline.md`).
        if let Some(status) = self.status.as_mut() {
            status.recovered();
        }
        // One id per announced batch: what tells the renderer a run of MCP
        // cells was **parallel** (one `Called deepwiki 2 times` line) from two
        // sequential single calls that merely landed next to each other in
        // history (`docs/extensions/mcp.md`). The round announced ahead of this batch
        // (docs/llm/prompt-caching.md) names it and, in the model's order, the
        // provider's id of each visible call — the announcement lists exactly
        // those, in that order, so the k-th cell is the k-th visible call. A
        // count that disagrees stamps no ids rather than guessing; a batch no
        // round announced (the offline dummy, a scripted test) numbers itself.
        let (batch, ids): (u64, Vec<Identity>) = match self.round.as_mut() {
            Some(round) if !round.batch_announced => {
                round.batch_announced = true;
                let visible: Vec<(usize, &RoundCall)> = round.visible().collect();
                let ids = if visible.len() == items.len() {
                    visible
                        .iter()
                        .map(|(position, call)| Identity {
                            call_id: Some(call.id.clone()),
                            position: Some(*position),
                            arguments: Some(call.arguments.clone()),
                            via_toolcall: call.via_toolcall,
                        })
                        .collect()
                } else {
                    vec![Identity::default(); items.len()]
                };
                (round.batch, ids)
            }
            _ => {
                self.next_batch += 1;
                (self.next_batch, vec![Identity::default(); items.len()])
            }
        };
        // The round's previews are queued cells now: each `Write` cell takes
        // its own (docs/tools/write-streaming.md).
        self.tool_drafts
            .adopt(items.iter().map(|item| item.name.as_str()));
        self.tool_queue = items
            .iter()
            .zip(ids)
            .map(|(item, identity)| ToolCall {
                name: item.name.clone(),
                args: item.args.clone(),
                status: ToolStatus::Waiting,
                output: String::new(),
                timestamp: String::new(), // stamped when it finishes (see end_tool)
                shell: false,
                truncated: false,
                context_output: None,
                // The model's own arguments, from the round: what a call that
                // never reaches its `ToolStart` is recorded with — a waiting
                // sibling an Esc resolves still replays exactly as the model
                // made it (docs/input/interrupt.md). The call's own `ToolStart`
                // replaces them (`start_tool`): a `PreToolUse` hook may have
                // rewritten what runs.
                arguments: identity.arguments,
                approval_note: None,
                batch: Some(batch),
                call_id: identity.call_id,
                position: identity.position,
                run: crate::stream::ToolRun::default(),
                via_toolcall: identity.via_toolcall,
            })
            .collect();
    }

    /// Begin a tool call: mark it the running (blue) call at the front of the
    /// live queue so the bottom region shows it before any output arrives.
    ///
    /// If the front call is a `Waiting` batch sibling (`start_tool_batch`
    /// announced it), it is flipped to `Running` — the batch's `(name, args)` are
    /// authoritative and equal the ones passed here (both come from the same
    /// backend summary), so only the status changes, plus the `arguments`: the
    /// ones this call actually runs with, replacing whatever its round
    /// announced (a `PreToolUse` hook may have rewritten them,
    /// `docs/extensions/hooks.md`). Otherwise (an empty queue —
    /// the `!` shell, the dummy's lone calls) a fresh `Running` call is pushed, so
    /// the single-tool path is unchanged.
    ///
    /// `arguments` is the model's verbatim JSON, `None` when the caller has
    /// none ([`ToolCall::arguments`]). It is a **parameter, not a follow-up
    /// setter**, unlike [`set_tool_note`](App::set_tool_note): a note is
    /// optional and conditional, while every backend call has arguments, and
    /// a second call that a future path could forget would drop them
    /// silently — the derived context would quietly fall back to the lossy
    /// summary with nothing to notice.
    pub fn start_tool(&mut self, name: &str, args: &str, arguments: Option<&str>) {
        // A lone call (no batch announced it) is the round coming back too.
        if let Some(status) = self.status.as_mut() {
            status.recovered();
        }
        self.tool_live.reset();
        // A new command has run no time yet: the boundary injects its clock
        // before the next draw, and until then the previous command's last
        // reading must not stamp this call's first live rows
        // ([`LiveTail::apply`]).
        self.command_elapsed = None;
        self.tool_revision += 1;
        let arguments = arguments.map(str::to_string);
        if let Some(front) = self.tool_queue.front_mut()
            && front.status == ToolStatus::Waiting
        {
            front.status = ToolStatus::Running;
            front.arguments = arguments;
            return;
        }
        // A call no batch announced is its round's whole announcement — when
        // it is the only call: pushed behind live ones, pairing drafts by
        // order could hand a cell another's file, so nothing previews
        // (docs/tools/write-streaming.md).
        if self.tool_queue.is_empty() {
            self.tool_drafts.adopt([name]);
        } else {
            self.tool_drafts.clear();
        }
        self.tool_queue.push_back(ToolCall {
            name: name.to_string(),
            args: args.to_string(),
            arguments,
            status: ToolStatus::Running,
            output: String::new(),
            timestamp: String::new(), // stamped when it finishes (see end_tool)
            shell: false,
            truncated: false,
            context_output: None,
            approval_note: None,
            // A lone call is nobody's batch sibling.
            batch: None,
            call_id: None,
            position: None,
            run: crate::stream::ToolRun::default(),
            via_toolcall: false,
        });
    }

    /// Mark the running tool's output as **truncated** (set by the boundary just
    /// before [`end_tool`] when a `!` command's output exceeded the in-memory
    /// cap): the cell will append a dim `…` marker at the end of the expanded
    /// output. No-op when no tool is running. See `docs/input/shell-command.md`.
    ///
    /// [`end_tool`]: App::end_tool
    pub fn set_tool_truncated(&mut self) {
        if let Some(tool) = self.tool_queue.front_mut() {
            tool.truncated = true;
        }
    }

    /// Record how the **running** call ran — its exit code, its duration,
    /// why it failed — as the event resolving it stated
    /// ([`crate::stream::StreamEvent::ToolEnd`]'s `run` and its siblings'),
    /// set by the boundary just before the resolution so the recorded call
    /// and its rollout line keep them (`docs/sessions/rollout-records.md`). A no-op
    /// unless the front call is [`ToolStatus::Running`]: a batch sibling
    /// still waiting has not run.
    pub fn set_tool_run(&mut self, run: crate::stream::ToolRun) {
        if let Some(tool) = self.tool_queue.front_mut()
            && tool.status == ToolStatus::Running
        {
            tool.run = run;
        }
    }

    /// Record how the **running** tool came to run without the user — the
    /// auto mode classifier's `Allowed by auto mode classifier` — so the
    /// resolved cell appends it as a dim `⎿` row (the boundary's handler for
    /// [`crate::stream::StreamEvent::ToolNote`]; see `docs/tools/permissions.md`),
    /// after any note the call already carries ([`ToolCall::add_note`]). A
    /// no-op unless the front call is [`ToolStatus::Running`] — the note
    /// always follows its call's `ToolStart`.
    pub fn set_tool_note(&mut self, note: &str) {
        if let Some(tool) = self.tool_queue.front_mut()
            && tool.status == ToolStatus::Running
        {
            tool.add_note(note);
        }
    }

    /// Append a chunk of live output to the **running** tool at the front of the
    /// queue so its cell tails the output as it streams (the boundary's handler
    /// for [`crate::stream::StreamEvent::ToolOutput`]; see
    /// `docs/tools/tool-streaming.md`). A no-op unless the front call is
    /// [`ToolStatus::Running`] — a `Waiting` batch sibling has not started and an
    /// empty queue has nothing to tail. Does **not** count tokens: the tally is
    /// charged once from the authoritative `ToolEnd` output in
    /// [`end_tool`](App::end_tool), which overwrites this partial, so the live
    /// tail and the final cell never double-count. Text appended after a
    /// [`push_tool_screen`](App::push_tool_screen)'s live rows makes them
    /// final: the next screen update replaces nothing of them.
    pub fn push_tool_output(&mut self, chunk: &str) {
        if let Some(tool) = self.tool_queue.front_mut()
            && tool.status == ToolStatus::Running
        {
            let now = self.command_elapsed.unwrap_or_default();
            self.tool_live.append(&mut tool.output, chunk, now);
            self.tool_revision += 1;
        }
    }

    /// Apply a running command's live update to the call
    /// ([`crate::stream::StreamEvent::ToolScreen`],
    /// `docs/tools/interactive-shell.md`): `settled` is final text appended for
    /// good, `live` the rows that replace the `live` appended last time — so
    /// a redrawn progress bar is one row changing in place. Like
    /// [`push_tool_output`](App::push_tool_output) it counts no tokens and is
    /// a no-op unless the front call is running. Each live row that changed
    /// is stamped with the command's own clock as last injected
    /// ([`set_command_elapsed`](App::set_command_elapsed) — at most a frame
    /// stale), which is what lets the running cell's window follow the rows
    /// still moving ([`LiveTail::anchor`], `docs/tools/tool-streaming.md`).
    pub fn push_tool_screen(&mut self, settled: &str, live: &str) {
        if let Some(tool) = self.tool_queue.front_mut()
            && tool.status == ToolStatus::Running
        {
            let now = self.command_elapsed.unwrap_or_default();
            let sends = tool.output.is_empty()
                && tool.name == crate::llm::send_message::SEND_MESSAGE_TOOL_DISPLAY;
            self.tool_live.apply(&mut tool.output, settled, live, now);
            self.tool_revision += 1;
            if sends {
                self.cross_queued();
            }
        }
    }

    /// Replace the running call's header summary with the executor's refined
    /// one ([`crate::stream::StreamEvent::ToolTitle`]) — a `bash_session`
    /// call's session command beside its typed keys.
    pub fn set_tool_title(&mut self, title: &str) {
        if let Some(tool) = self.tool_queue.front_mut()
            && tool.status == ToolStatus::Running
        {
            title.clone_into(&mut tool.args);
            self.tool_revision += 1;
        }
    }

    /// The running call's revision — see the field.
    #[must_use]
    pub fn tool_revision(&self) -> u64 {
        self.tool_revision
    }

    /// The running call's live rows and when each last changed — what the
    /// running cell's window follows ([`LiveTail`]). Empty when no call is
    /// running, and for a call that has streamed no screen update.
    #[must_use]
    pub fn live_tail(&self) -> &LiveTail {
        &self.tool_live
    }

    /// The tool currently at the front of the live queue — the running (or, in
    /// the brief gap between a batch's calls, about-to-run) call, if any.
    #[must_use]
    pub fn current_tool(&self) -> Option<&ToolCall> {
        self.tool_queue.front()
    }

    /// The whole live tool queue, front-first: the running/next call followed by
    /// any [`ToolStatus::Waiting`] batch siblings. The renderer walks this to show
    /// every call in a parallel batch (the running one live, the rest as
    /// `⎿ Waiting…`). Empty when no tool is in flight. See `docs/tools/parallel-tools.md`.
    #[must_use]
    pub fn tool_queue(&self) -> &VecDeque<ToolCall> {
        &self.tool_queue
    }

    /// Finish the in-flight tool call with its final `output` and outcome
    /// (`ok` → [`ToolStatus::Ok`], else [`ToolStatus::Failed`]), record it in the
    /// history, and remove it from the front of the live queue — the next batch
    /// sibling (if any) becomes the front. Returns the finished call (for the
    /// event loop to commit to scrollback), or `None` if no tool was running.
    pub fn end_tool(&mut self, output: &str, ok: bool) -> Option<ToolCall> {
        let status = if ok {
            ToolStatus::Ok
        } else {
            ToolStatus::Failed
        };
        self.resolve_front_tool(output, None, status)
    }

    /// Resolve **every** call still in the live queue as
    /// [`ToolStatus::Failed`] with `output` — the running (or asked-about)
    /// front call and each `⎿ Waiting…` sibling behind it, in the batch's
    /// order — recording each one exactly as [`end_tool`](App::end_tool)
    /// would, and return them for the boundary to commit. What a turn's death
    /// owes its batch: an Esc ([`INTERRUPT_TOOL_OUTPUT`]) or a backend error
    /// ([`ERROR_TOOL_OUTPUT`]) ends every call the model asked for at once,
    /// and a call that never started is still a call the model made — its
    /// cell stays on screen and its record keeps it in the next request's
    /// context (`docs/input/interrupt.md`). Empty when nothing was in flight.
    ///
    /// Each record says why it failed (`kind`), and the running call how
    /// long it had run: the command clock the running cell displays, so to
    /// within a frame. A sibling still waiting never ran, so it has no
    /// duration (`docs/sessions/rollout-records.md`).
    ///
    /// A message the running call had sent by then stays sent: the user has
    /// read it (`docs/llm/persistent-mode.md` *Telling the user*).
    pub(super) fn fail_live_queue(
        &mut self,
        output: &str,
        kind: crate::stream::ToolErrorKind,
    ) -> Vec<ToolCall> {
        let ran_for = self.command_elapsed.map(crate::stream::ToolRun::millis);
        let mut resolved = Vec::with_capacity(self.tool_queue.len());
        while let Some(front) = self.tool_queue.front_mut() {
            let duration_ms = ran_for.filter(|_| front.status == ToolStatus::Running);
            let sent = front.sent_message().map(str::to_string);
            let run = match sent {
                Some(_) => crate::stream::ToolRun::default(),
                None => crate::stream::ToolRun::refused(kind),
            };
            front.run = crate::stream::ToolRun { duration_ms, ..run };
            let settled = match sent {
                Some(message) => self.answer_tool(&message, crate::llm::send_message::SENT),
                None => self.end_tool(output, false),
            };
            let Some(tool) = settled else { break };
            resolved.push(tool);
        }
        resolved
    }

    /// Resolve the in-flight call as **refused at the permission prompt**: red
    /// like any failure, with `display` on the cell and `result` — the longer
    /// stop-and-wait instruction the *model* reads, carrying Tab's amend
    /// feedback — kept beside it as [`ToolCall::context_output`] so the derived
    /// context replays what was really sent. The boundary's handler for
    /// [`crate::stream::StreamEvent::ToolRejected`]. See `docs/tools/permissions.md`.
    pub fn reject_tool(&mut self, display: &str, result: &str) -> Option<ToolCall> {
        self.resolve_front_tool(display, Some(result.to_string()), ToolStatus::Failed)
    }

    /// Resolve the in-flight call as **answered by the user** — the
    /// `AskUserQuestion` submission (`docs/tools/ask.md`): green, with the
    /// `User answered Alter Zero's questions:` cell text on `display` and the
    /// model-facing answers JSON kept beside it as
    /// [`ToolCall::context_output`], [`reject_tool`](Self::reject_tool)'s
    /// green twin. The boundary's handler for
    /// [`crate::stream::StreamEvent::ToolAnswered`].
    pub fn answer_tool(&mut self, display: &str, result: &str) -> Option<ToolCall> {
        self.resolve_front_tool(display, Some(result.to_string()), ToolStatus::Ok)
    }

    /// Resolve the in-flight tool call as **moved to the background** (a
    /// `run_in_background` bash call, or Ctrl+B on a running command):
    /// [`ToolStatus::Backgrounded`], with `output` holding the model-facing
    /// launch text (interim-output path + completion promise) that the cell never shows —
    /// it renders the fixed `⎿ Running in the background (↓ to manage)` row.
    /// The boundary's handler for `StreamEvent::ToolBackgrounded`. See
    /// `docs/tools/background.md`.
    pub fn background_tool(&mut self, output: &str) -> Option<ToolCall> {
        self.resolve_front_tool(output, None, ToolStatus::Backgrounded)
    }

    /// The shared tail of [`end_tool`]/[`reject_tool`]/[`background_tool`]: pop
    /// the front call, stamp + record it with `status`, and fold its output into
    /// the token tally (arrow up — uploaded back; the count is *added to*, never
    /// reset — see `docs/screen/status-indicator.md`). The tally charges the
    /// **model-facing** text ([`ToolCall::context_text`]), which is what the
    /// next request actually uploads — for a rejection that is the longer
    /// `context_output`, not the short cell line.
    ///
    /// [`end_tool`]: App::end_tool
    /// [`reject_tool`]: App::reject_tool
    /// [`background_tool`]: App::background_tool
    fn resolve_front_tool(
        &mut self,
        output: &str,
        context_output: Option<String>,
        status: ToolStatus,
    ) -> Option<ToolCall> {
        let mut tool = self.tool_queue.pop_front()?;
        // A resolved `Write` gives its draft up (docs/tools/write-streaming.md).
        self.tool_drafts.resolve(&tool.name);
        self.tool_live.reset();
        self.tool_revision += 1;
        tool.output = output.to_string();
        tool.context_output = context_output;
        tool.status = status;
        tool.timestamp = self.now_stamp();
        if let Some(turn) = self.status.as_mut() {
            turn.tokens += count_tokens(tool.context_text());
            turn.arrow = TokenArrow::Up;
        }
        self.history.push(HistoryItem::Tool(tool.clone()));
        Some(tool)
    }
}

/// Fold a running command's live update into its call's
/// `output` (`docs/tools/interactive-shell.md`): drop the `live_len` bytes of live
/// rows appended last time, append the `settled` text, then the new `live`
/// rows — whose length is returned for the next update. Shared by the main
/// session's [`App::push_tool_screen`] and a subagent's run.
pub fn apply_tool_screen(output: &mut String, live_len: usize, settled: &str, live: &str) -> usize {
    let keep = output.len().saturating_sub(live_len);
    if output.is_char_boundary(keep) {
        output.truncate(keep);
    }
    output.push_str(settled);
    output.push_str(live);
    live.len()
}

/// How long after the **newest** change a live row still counts as moving
/// ([`LiveTail::anchor`]): a row redrawn within this span of the latest
/// redraw keeps the running cell's window on it; one that has sat still for
/// longer — a download that finished while its siblings go on — has nothing
/// left to show, and gives the window up to the rows that do. Measured from
/// the newest change rather than the clock, so a stall holds the window where
/// it is instead of bouncing it (`docs/tools/tool-streaming.md` *The window follows
/// what is still moving*). Two seconds covers every progress display that
/// updates at least once a second.
pub const LIVE_ACTIVE_SPAN: Duration = Duration::from_secs(2);

/// The running call's **live rows**: the tail of its `output` that the next
/// screen update replaces ([`App::push_tool_screen`],
/// `docs/tools/interactive-shell.md`), and — per row — the command clock's reading
/// when its text last changed. The bookkeeping [`apply_tool_screen`] alone
/// leaves out, kept beside the queue rather than on the call because it is
/// live-only: a resolved cell has no moving rows.
///
/// It exists for one question the running cell asks every frame: which rows
/// are **still moving**? A terminal program that redraws in place — pacman's
/// parallel downloads, `docker pull`'s layers — leaves its finished rows
/// *below* the ones still changing, all within the screen's reach and so
/// all `live`, and a window pinned to the output's end showed exactly the
/// rows that had stopped while the motion hid behind `+N lines`
/// ([`anchor`](LiveTail::anchor), `docs/tools/tool-streaming.md`).
///
/// It also answers the cell's other per-frame question, **how many rows sit
/// above the window**, without measuring the whole output again
/// ([`settled_lines`](LiveTail::settled_lines)), and remembers **when the
/// output began** ([`began`](LiveTail::began)), which is what the cell waits
/// on before it opens the window at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveTail {
    /// How many bytes at the end of the output are the live rows.
    len: usize,
    /// One stamp per live row, in order: when its text last changed.
    changed: Vec<Duration>,
    /// The command clock's reading at the call's first output.
    began: Option<Duration>,
    /// The settled lines' display rows, counted as they settle — filled by
    /// the render path ([`settled_lines`](LiveTail::settled_lines)).
    counts: SettledCounts,
}

/// What the running cell knows of its output's **settled** lines: every
/// complete line before the live rows. That part of the output only ever
/// grows while the call runs — a screen update appends what scrolled out of
/// the terminal's reach and replaces only the live rows
/// ([`apply_tool_screen`]), a piped chunk only appends — so a line is
/// measured once, the frame it settles, rather than every frame after
/// (`docs/tools/tool-streaming.md` *A flood costs what it adds*).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettledLines {
    /// Where the counted lines end in the display body: just past a `'\n'`,
    /// or 0 when none has settled. The body from here on — a line still
    /// arriving, the live rows — is the caller's to measure.
    pub end: usize,
    /// How many lines those are.
    pub lines: usize,
    /// Their display rows at the width asked for.
    pub rows: usize,
    /// The last of them (as many as asked for), oldest first: each line's
    /// byte range in the body and its rows — what a window ending near the
    /// output's end can reach back into.
    pub recent: Vec<(std::ops::Range<usize>, usize)>,
}

/// The counts behind [`LiveTail::settled_lines`], and what they were taken
/// against. A render-path cache behind a `RefCell` — the textarea's
/// wrap-cache pattern — so it is no part of the tail's identity: tails that
/// agree on their live rows are equal whatever has been counted, and a
/// clone starts cold.
#[derive(Default)]
struct SettledCounts(std::cell::RefCell<Counts>);

/// The state inside [`SettledCounts`]: the rows, which depend on the width
/// they were counted at, and the lines, which do not — kept apart so the
/// two readers never undo each other's work.
#[derive(Default)]
struct Counts {
    rows: CountedRows,
    lines: CountedLines,
}

/// What [`LiveTail::line_count`] has counted.
#[derive(Default)]
struct CountedLines {
    /// Where the display body starts in the output.
    base: usize,
    /// The counted lines' end in the body (just past a `'\n'`, or 0).
    end: usize,
    lines: usize,
}

/// What [`LiveTail::settled_lines`] has counted.
#[derive(Default)]
struct CountedRows {
    /// The wrap width the rows were counted at.
    width: u16,
    /// Where the display body starts in the output (past a session frame).
    base: usize,
    /// How many recent lines are kept.
    keep: usize,
    /// The counted lines' end in the body (just past a `'\n'`, or 0).
    end: usize,
    lines: usize,
    rows: usize,
    recent: std::collections::VecDeque<(std::ops::Range<usize>, usize)>,
}

impl Clone for SettledCounts {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for SettledCounts {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for SettledCounts {}

impl std::fmt::Debug for SettledCounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SettledCounts(..)")
    }
}

impl LiveTail {
    /// The settled lines of a running call's display `body` — the suffix of
    /// its `output` the cell shows — each measured by `rows_of` at `width`,
    /// with the last `keep` of them by name ([`SettledLines`]). Brought up to
    /// date on the way out, which costs the lines settled since the last call
    /// and nothing more: the counts are kept across frames, and start over
    /// only when what they were taken against changes — the width, where the
    /// body starts, `keep`, or text they covered (a new call resets them,
    /// [`reset`](LiveTail::reset)).
    pub fn settled_lines(
        &self,
        output: &str,
        body: &str,
        width: u16,
        keep: usize,
        rows_of: impl Fn(&str) -> usize,
    ) -> SettledLines {
        let base = output.len().saturating_sub(body.len());
        let stable = self.settled_end(body);
        let mut cache = self.counts.0.borrow_mut();
        let counts = &mut cache.rows;
        let stale = counts.width != width
            || counts.base != base
            || counts.keep != keep
            || counts.end > stable
            || (counts.end > 0 && body.as_bytes()[counts.end - 1] != b'\n');
        if stale {
            *counts = CountedRows {
                width,
                base,
                keep,
                ..CountedRows::default()
            };
        }
        let mut at = counts.end;
        while at < stable {
            // `stable` is just past a newline, so every line here closes.
            let stop = body[at..stable].find('\n').map_or(stable, |i| at + i);
            let rows = rows_of(&body[at..stop]);
            counts.lines += 1;
            counts.rows += rows;
            counts.recent.push_back((at..stop, rows));
            if counts.recent.len() > keep {
                counts.recent.pop_front();
            }
            at = stop + 1;
        }
        counts.end = counts.end.max(stable);
        SettledLines {
            end: counts.end,
            lines: counts.lines,
            rows: counts.rows,
            recent: counts.recent.iter().cloned().collect(),
        }
    }

    /// How many display lines a running call's `body` — the suffix of its
    /// `output` the cell shows — holds: one per `'\n'`-separated line, a
    /// trailing newline opening none. The settled lines are counted once,
    /// as they settle ([`settled_lines`](LiveTail::settled_lines)'s rule,
    /// without the width), so this costs what printed since the last call
    /// plus the live rows.
    pub fn line_count(&self, output: &str, body: &str) -> usize {
        let base = output.len().saturating_sub(body.len());
        let stable = self.settled_end(body);
        let mut cache = self.counts.0.borrow_mut();
        let counts = &mut cache.lines;
        if counts.base != base
            || counts.end > stable
            || (counts.end > 0 && body.as_bytes()[counts.end - 1] != b'\n')
        {
            *counts = CountedLines {
                base,
                ..CountedLines::default()
            };
        }
        counts.lines += body.as_bytes()[counts.end..stable]
            .iter()
            .filter(|&&byte| byte == b'\n')
            .count();
        counts.end = counts.end.max(stable);
        let rest = &body[counts.end..];
        let open = if rest.is_empty() {
            0
        } else {
            rest.split('\n').count() - usize::from(rest.ends_with('\n'))
        };
        counts.lines + open
    }

    /// Where `body`'s settled lines end: just past the last newline before
    /// the live rows (the output's last `len` bytes), or 0.
    fn settled_end(&self, body: &str) -> usize {
        let live_start = body.len().saturating_sub(self.len);
        if body.is_char_boundary(live_start) {
            body[..live_start].rfind('\n').map_or(0, |i| i + 1)
        } else {
            0
        }
    }

    /// Fold one screen update into `output` ([`apply_tool_screen`]) and
    /// stamp the rows: a row whose text differs from the row it replaces is
    /// stamped `now`, one that reads the same keeps its stamp. `settled`
    /// lines shift the comparison — they are the old live block's first
    /// rows, out of reach now, so each new row is matched against the old
    /// row that many places down. A row with no counterpart (new, or past a
    /// shift the sender did not make) counts as changed, which at worst
    /// makes every row look live and the window the plain tail it always
    /// was.
    pub fn apply(&mut self, output: &mut String, settled: &str, live: &str, now: Duration) {
        let keep = output.len().saturating_sub(self.len);
        let old: Vec<&str> = if self.len > 0 && output.is_char_boundary(keep) {
            live_rows(&output[keep..])
        } else {
            Vec::new()
        };
        let shift = settled.matches('\n').count();
        let changed: Vec<Duration> = live_rows(live)
            .iter()
            .enumerate()
            .map(
                |(i, row)| match (old.get(i + shift), self.changed.get(i + shift)) {
                    (Some(was), Some(&stamp)) if was == row => stamp,
                    _ => now,
                },
            )
            .collect();
        self.len = apply_tool_screen(output, self.len, settled, live);
        self.changed = changed;
        self.printed(output, now);
    }

    /// Append `chunk` to `output` for good ([`App::push_tool_output`]): the
    /// live rows before it are final now, so the next update replaces
    /// nothing of them. `now` is the command clock's reading, as
    /// [`apply`](LiveTail::apply) takes it.
    pub fn append(&mut self, output: &mut String, chunk: &str, now: Duration) {
        output.push_str(chunk);
        self.settle();
        self.printed(output, now);
    }

    /// Remember the first time `output` had anything in it.
    fn printed(&mut self, output: &str, now: Duration) {
        if !output.is_empty() {
            self.began.get_or_insert(now);
        }
    }

    /// The command clock's reading when the call's output began, `None` until
    /// it prints. The running cell's tail opens a moment after this
    /// (`docs/tools/tool-streaming.md` *The tail waits out a burst*).
    #[must_use]
    pub const fn began(&self) -> Option<Duration> {
        self.began
    }

    /// Forget everything: a call started or resolved.
    pub fn reset(&mut self) {
        self.settle();
        self.began = None;
        self.counts = SettledCounts::default();
    }

    /// Forget the live rows only: appended text made them final. The
    /// settled lines' counts stay — the text they cover is unchanged, and
    /// the rows just made final are counted the next frame.
    fn settle(&mut self) {
        self.len = 0;
        self.changed.clear();
    }

    /// When each live row last changed, in row order — the last
    /// `changed().len()` display lines of the output.
    #[must_use]
    pub fn changed(&self) -> &[Duration] {
        &self.changed
    }

    /// The display line the running cell's window **ends at**, of `lines`
    /// display lines of the output: the lowest live row still moving — one
    /// changed within [`LIVE_ACTIVE_SPAN`] of the newest change — and the
    /// last line when none is (no live rows, or every one of them stopped).
    /// A command whose newest output is at its end — nearly every command —
    /// gets the tail it always had; one redrawing rows above finished ones
    /// gets the rows that move. The newest change itself is always within
    /// the span, so with any live row the answer is a live row.
    #[must_use]
    pub fn anchor(&self, lines: usize) -> usize {
        let last = lines.saturating_sub(1);
        let Some(&latest) = self.changed.iter().max() else {
            return last;
        };
        let rows = self.changed.len().min(lines);
        let base = lines - rows;
        (0..rows)
            .rev()
            .find(|&row| latest.saturating_sub(self.changed[row]) <= LIVE_ACTIVE_SPAN)
            .map_or(last, |row| base + row)
    }
}

/// The rows of a live block as the display splits them: none for an empty
/// block, else one per line, a trailing newline (which no sender adds)
/// closing the last row rather than opening an empty one.
fn live_rows(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .collect()
}

/// The lifecycle of a tool call — selects its bullet colour when rendered:
/// waiting is dim, running is blue, success green, failure red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    /// Queued in a parallel batch but not yet started — shown live as a dim
    /// `⎿ Waiting…` cell alongside the running call, until its own `ToolStart`
    /// flips it to [`Running`](ToolStatus::Running). Only a batched sibling is
    /// ever `Waiting`; a lone tool (the `!` shell, the dummy's single calls)
    /// starts `Running`. See `docs/tools/parallel-tools.md`.
    Waiting,
    /// Executing — shown live in the bottom region while it runs, its dim
    /// bullet blinking.
    Running,
    /// Finished successfully (green).
    Ok,
    /// Finished with an error (red).
    Failed,
    /// Resolved by moving to the **background** (a `run_in_background` bash
    /// call, or Ctrl+B on a running command): the process keeps running under
    /// the [`App::background`] registry while the cell resolves with a green
    /// bullet and the fixed `⎿ Running in the background (↓ to manage)` row —
    /// the stored `output` is the model-facing text (interim-output
    /// path), never displayed. See `docs/tools/background.md`.
    Backgrounded,
}

/// One tool invocation: its `name`, a short `args` summary, its lifecycle
/// `status`, and the (possibly multi-line) `output` it produced.
///
/// While running, `output` is empty/partial and `status` is
/// [`ToolStatus::Running`]; once finished it is recorded in [`App::history`] so
/// it repaints on resize and is listed in full in the Ctrl+O tool-output view.
/// Inline it renders collapsed (a one-line peek); the full `output` is only shown
/// in that separate view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub name: String,
    pub args: String,
    pub status: ToolStatus,
    pub output: String,
    /// Wall-clock stamp of when the call finished (set in [`App::end_tool`]).
    /// Recorded but not currently displayed — only user-message stamps show.
    /// Empty while running and when no clock is injected. See
    /// `docs/rendering/timestamps.md`.
    pub timestamp: String,
    /// Whether this is a `!` shell command (set by [`App::begin_shell`]). A
    /// shell call renders **headerless** — just its `⎿` output lines, flush
    /// under the [`Role::Shell`] header message recorded with it — instead of
    /// the `● name(args)` bullet header. See `docs/input/shell-command.md`.
    pub shell: bool,
    /// Set when a `!` shell command's output **exceeded the in-memory cap** and
    /// was cut: `output` holds only the retained head, and the cell appends a
    /// dim `…` marker at the end of the expanded output (`ui::tool_full_lines`)
    /// to show more was dropped. `false` for output kept in full. See
    /// `docs/input/shell-command.md`.
    pub truncated: bool,
    /// The **model-facing** tool result, when it differs from the displayed
    /// `output`. Set only by a permission rejection (`docs/tools/permissions.md`):
    /// the cell shows the short `User rejected write to hello.py` (plus the
    /// amended instructions) while the model reads the full stop-and-wait
    /// text. [`crate::context::context_messages`] replays *this* — via
    /// [`context_text`](ToolCall::context_text) — so a later turn's context
    /// carries exactly what the live loop sent, Tab's amend feedback
    /// included.
    ///
    /// `None` for every ordinary call, whose display *is* what the model read.
    /// (A [`ToolStatus::Backgrounded`] call splits the same way from the other
    /// side: its `output` holds the model-facing launch text and the cell's
    /// row is synthesized from the status.)
    pub context_output: Option<String>,
    /// How the call came to run **without the user's approval** — the auto
    /// mode classifier's `Allowed by auto mode classifier`
    /// (`docs/tools/permissions.md`). Set by [`App::set_tool_note`] right after
    /// the call starts; the resolved cell appends it as a dim `⎿` row (the
    /// example transcript's last line), and a `/resume` restores it. `None`
    /// for every call the user approved (or that needed no approval).
    pub approval_note: Option<String>,
    /// The model's **verbatim** JSON arguments for this call, beside the
    /// derived one-line `args` summary. This is what
    /// [`crate::context::context_messages`] replays on the assistant
    /// `tool_calls` entry, so a later turn sees the call the model really
    /// made: a `write`'s whole `content`, an `edit`'s two strings, a `bash`
    /// call's `timeout`. The summary alone was lossy — a `write` replayed as
    /// `{"file_path": …}`, its content gone — which is why the executor could
    /// not collapse its result to one line before (`docs/context/context.md`,
    /// `docs/tools/tools.md`).
    ///
    /// `None` for a `!` shell cell, a call the app synthesized itself, and
    /// every record written before the field existed — the summary
    /// reconstruction stays the fallback for those.
    pub arguments: Option<String>,
    /// The **parallel batch** this call was announced in
    /// ([`App::start_tool_batch`]), or `None` for a lone call. Every call of
    /// one round's batch shares the id, which is what lets the renderer
    /// collapse a run of MCP cells that really ran *in parallel* into one
    /// `Called deepwiki 2 times (ctrl+o to expand)` line without also
    /// collapsing two sequential calls that happen to sit next to each other
    /// in history. Round-trips through the rollout (`docs/extensions/mcp.md`).
    pub batch: Option<u64>,
    /// The provider's own id for this call — the `tool_calls[].id` the
    /// model's round carried and the wire echoed back with its result — so
    /// the next request's derived context can send the id the provider
    /// already cached rather than a synthesized `call_N`
    /// (`docs/llm/prompt-caching.md`). `None` on a record made before the field
    /// existed, a `!` shell run, or a call no round announced.
    pub call_id: Option<String>,
    /// The call's index in its round as the model made it (0-based) —
    /// `batch`'s companion, and what lets the derived context replay a
    /// round in the wire's order when its records landed in another: a
    /// subagent group resolves before the round's ordinary calls run, so
    /// `[bash, agent, read]` records as `[agent, bash, read]`
    /// (`docs/llm/prompt-caching.md`). `None` wherever `call_id` is.
    pub position: Option<usize>,
    /// Whether the model made this call through `toolcall`, the generic
    /// wires' entry to a deferred tool (`docs/tools/tool-search.md`): the
    /// record holds the call it wrapped, and the replay wraps it again, so
    /// the request says what the provider saw. Stamped from the round by its
    /// batch announcement ([`App::start_tool_batch`], and a subagent view's
    /// [`AgentRun`](crate::agents::AgentRun)); on the rollout's `tool` line
    /// only when set.
    pub via_toolcall: bool,
    /// How the call ran — its exit code, how long it ran, and why it failed
    /// (`docs/sessions/rollout-records.md`). Stated by the event that resolved it
    /// ([`App::set_tool_run`]), or stamped here when the app resolves the
    /// call itself (an Esc, a backend error); recorded on the rollout's
    /// `tool` line. All `None` for a call nothing measured: the offline
    /// demo's, and a record from before the field.
    pub run: crate::stream::ToolRun,
}

impl ToolCall {
    /// Add a provenance note after any this call already carries: one call
    /// can collect several — its approval, a `PreToolUse` hook's, a
    /// `PostToolUse` hook's — and its cell's one dim row shows them all, in
    /// the order they came, rather than the last alone.
    pub fn add_note(&mut self, note: &str) {
        match &mut self.approval_note {
            Some(notes) => {
                notes.push_str(" · ");
                notes.push_str(note);
            }
            None => self.approval_note = Some(note.to_string()),
        }
    }

    /// The message this call sent the user from the middle of a turn
    /// (`docs/llm/persistent-mode.md` *Telling the user*): words of the
    /// agent's as any reply's are, and shown as one. `None` for every other
    /// call, and for one that has yet to send its message or never did. A call
    /// can have sent it and still run, for a hook that is told of it.
    #[must_use]
    pub fn sent_message(&self) -> Option<&str> {
        let sent = match self.status {
            ToolStatus::Ok => true,
            ToolStatus::Running => !self.output.is_empty(),
            ToolStatus::Waiting | ToolStatus::Failed | ToolStatus::Backgrounded => false,
        };
        let sends = self.name == crate::llm::send_message::SEND_MESSAGE_TOOL_DISPLAY;
        (sends && sent).then_some(&self.output)
    }

    /// What the **model** read as this call's result — [`context_output`]
    /// when the display diverged from it, else the displayed `output`. The
    /// one seam [`crate::context::context_messages`] and the token tally read,
    /// so a rejection's replay can never drift from what was actually sent.
    ///
    /// [`context_output`]: ToolCall::context_output
    #[must_use]
    pub fn context_text(&self) -> &str {
        self.context_output.as_deref().unwrap_or(&self.output)
    }
}

/// How a file tool's path reads on the screen (`docs/tools/tools.md` *Path
/// display*): a `Read`/`Write`/`Edit` argument under the session's cwd shows
/// **relative** to it (`hello.py`, `src/app.rs`), one outside the cwd but
/// under the home directory shows **`~`-relative** (`~/hello.py`), and
/// anything else shows **absolute** (`/tmp/x.py`; another user's home is not
/// `~`). The `● Write({path})` header applies it at render time — inline, in
/// the live strip and in the Ctrl+O transcript alike, as do the permission
/// prompt's target row and the agent rows that name a file — while the
/// `Wrote N lines to {path}` / `Updated {path} (+A -D)` corner head under it
/// stays what the executor recorded: its own cwd-relative form
/// (`llm::tools::display_path`, a `../` climb outside the cwd). The record
/// underneath keeps the model's own absolute argument, which is what the
/// derived context (Ctrl+D), the rollout, the classifier's action log and
/// the permission rules read.
///
/// The rule itself is [`llm::tools::header_path`](crate::llm::tools::header_path),
/// the corner row's `display_path`'s sibling (pure and lexical: `.`/`..`
/// collapse, a relative input resolves against the cwd first, symlinks are
/// never consulted, containment is component-wise so `/home/user2` is not
/// under `/home/user`); this is the session policy that carries the two
/// directories to it. Injected at the I/O boundary
/// ([`App::set_path_display`]) like the clock; the [`VERBATIM`](Self::VERBATIM)
/// default — no cwd — leaves every path exactly as recorded, which is what
/// every unit test renders with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathDisplay {
    /// The absolute working directory, or `None` for the verbatim policy.
    cwd: Option<PathBuf>,
    /// The absolute home directory, when one is known.
    home: Option<PathBuf>,
    /// The session's scratchpad, when it has one (`docs/tools/scratchpad.md`).
    scratchpad: Option<PathBuf>,
}

impl PathDisplay {
    /// The policy that shortens nothing — the unit-test default, and what a
    /// session whose cwd is unreadable falls back to.
    pub const VERBATIM: Self = Self {
        cwd: None,
        home: None,
        scratchpad: None,
    };

    /// The policy for a session launched in `cwd` with the user's `home`. A
    /// relative `cwd` has nothing to relate a path to and yields the verbatim
    /// policy; a relative `home` is dropped, leaving no `~` rule.
    #[must_use]
    pub fn new(cwd: impl Into<PathBuf>, home: Option<PathBuf>) -> Self {
        let cwd: PathBuf = cwd.into();
        Self {
            cwd: cwd.is_absolute().then_some(cwd),
            home: home.filter(|home| home.is_absolute()),
            scratchpad: None,
        }
    }

    /// The same policy, knowing the session's scratchpad `dir` — an absolute
    /// one; a relative directory is no scratchpad at all.
    #[must_use]
    pub fn with_scratchpad(mut self, dir: Option<PathBuf>) -> Self {
        self.scratchpad = dir.filter(|dir| dir.is_absolute());
        self
    }

    /// Whether `path` names a file in a session's scratchpad — this
    /// session's own, wherever `ALTER_ZERO_SCRATCHPAD_DIR` put it, or any
    /// session's by the layout, so a resumed conversation still knows the
    /// files an earlier process wrote there
    /// ([`scratchpad::is_session_scratchpad`](crate::scratchpad::is_session_scratchpad)).
    /// What folds a `write`/`edit` into the collapsed group as a scratchpad
    /// edit (`docs/tools/tool-groups.md`).
    #[must_use]
    pub fn in_scratchpad(&self, path: &str) -> bool {
        let path = std::path::Path::new(path);
        self.scratchpad
            .as_deref()
            .is_some_and(|root| crate::scratchpad::contains(root, path))
            || crate::scratchpad::is_session_scratchpad(path)
    }

    /// The user's home directory, when the policy knows one — what the
    /// `/resume` picker folds a session's directory to `~` against
    /// (`docs/sessions/resume.md`). `None` under [`VERBATIM`](Self::VERBATIM).
    #[must_use]
    pub fn home(&self) -> Option<&std::path::Path> {
        self.home.as_deref()
    }

    /// `path` as the screen shows it — [`header_path`](crate::llm::tools::header_path)
    /// against the session's cwd and home: relative under the cwd (`.` for
    /// the cwd itself), `~`-relative under home (`~` for home itself),
    /// absolute otherwise — or unchanged under the verbatim policy.
    #[must_use]
    pub fn display(&self, path: &str) -> String {
        match &self.cwd {
            Some(cwd) => crate::llm::tools::header_path(path, cwd, self.home.as_deref()),
            None => path.to_string(),
        }
    }

    /// The `file://` target the header's shown path **links** to
    /// ([`links::file_url`](crate::links::file_url), `docs/rendering/links.md`): the
    /// file's absolute URI whatever short form [`display`](Self::display)
    /// painted, a relative argument resolved against the session's cwd.
    /// `None` when there is nothing to resolve a relative path against — the
    /// verbatim policy, whose absolute paths still link — or for an empty
    /// one; the header then paints the path plain.
    #[must_use]
    pub fn file_url(&self, path: &str) -> Option<String> {
        crate::links::file_url(path, self.cwd.as_deref())
    }
}

impl App {
    /// Inject the session's file-path display rule ([`PathDisplay`]) — called
    /// once at the I/O boundary with the process cwd and the user's home,
    /// like [`set_clock`](App::set_clock). Every `Read`/`Write`/`Edit` cell
    /// the session paints, inline or in the Ctrl+O transcript, reads its path
    /// through it; the records themselves are untouched.
    pub fn set_path_display(&mut self, paths: PathDisplay) {
        self.path_display = paths;
    }

    /// The session's file-path display rule — [`PathDisplay::VERBATIM`]
    /// until the boundary injects one.
    #[must_use]
    pub fn path_display(&self) -> &PathDisplay {
        &self.path_display
    }
}
