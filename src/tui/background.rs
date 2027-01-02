//! Background shells: their events, and when their notices are allowed to
//! appear (`docs/tools/background.md`).
//!
//! A `bash` call that outlives its `wait` — or a `wait: 0` launch, or a Ctrl+B
//! hand-off — leaves a process running past the turn that started it, on its
//! own channel that is never swapped (unlike the reply channel), so shells
//! survive an interrupt and `/clear` kills them explicitly.
//!
//! A completion has to reach two audiences, and the split is the whole point of
//! [`Session::on_bg_event`]:
//!
//! - **The model, immediately.** The note goes onto the registry's notice board
//!   the moment the process exits, so an in-flight agent picks it up before its
//!   next round — a shell it just `kill`ed is known to it within the same turn.
//!   A shell launched *by a subagent* reports to that agent first, through the
//!   registry's pending-input seam.
//! - **The conversation, where the model read it.** The `● Background command
//!   "…" completed` cell is held until the in-flight agent announces it took
//!   the note ([`Session::settle_delivered_notice`], on
//!   `StreamEvent::NoticeDelivered`) — the round boundary that request went
//!   out from, right after the previous round's tool results, where the
//!   streaming buffer is empty (invariants 2/3). What no agent read settles
//!   at the turn's end ([`Session::settle_bg_completions`]) and rides the
//!   next turn's context. Settling at the first tool boundary instead put a
//!   note that landed while the model was generating a call *in front of*
//!   that call — so the transcript, and every later turn's context, said the
//!   model had read it and gone on regardless.
//!
//! With nothing in flight, a model-launched completion no agent read starts the
//! automatic follow-up turn instead, so the model can report the result.
//!
//! A session that stops to **ask for input** with nobody watching reaches
//! both audiences the same way (`docs/tools/bash-tools.md`) — the amber `● … is
//! waiting for input` cell, a note naming the session — while it runs on.
//!
//! A call an **MCP server keeps as a task** goes the same way once its turn
//! has gone on without it (`docs/extensions/mcp-tasks.md`), its events off the
//! MCP channel: listed with the shells, its end told as an exit is. Only the
//! process is somebody else's, so the manager stops it, not the registry, and
//! a quit leaves it be.

use ratatui::text::Line;

use alter_zero::app::{BgCompletion, BgKind};
use alter_zero::background::BgEvent;
use alter_zero::llm::mcp::{McpTaskEnd, McpTaskStart, McpTaskTicket};
use alter_zero::ui;

use super::Session;

impl Session<'_> {
    /// Fold one background-shell event into `App`: start or stop its runtime
    /// clock, append streamed output, or route a completion (see the module
    /// doc). An exit while nothing is in flight settles at once and may start the
    /// follow-up turn.
    pub(crate) fn on_bg_event(&mut self, event: BgEvent) {
        // Always retain the latest output for a later look and the exit
        // notice, but redraw for it only while it is on screen
        // (`App::bg_output_shown`). A server logging behind the composer
        // used to move the cursor on every line.
        let redraw = match &event {
            BgEvent::Output { id, .. } | BgEvent::Screen { id, .. } => self.app.bg_output_shown(id),
            _ => true,
        };
        match event {
            BgEvent::Started {
                id,
                command,
                description,
                from_model,
                origin,
                started,
            } => {
                self.bg_clocks.insert(id.clone(), started);
                self.app
                    .bg_started(&id, &command, description, from_model, origin);
            }
            BgEvent::Output { id, chunk } => self.app.bg_output(&id, &chunk),
            BgEvent::Screen { id, text } => self.app.bg_screen(&id, &text),
            BgEvent::Exited {
                id,
                code,
                killed,
                observed,
            } => {
                // Read once more: the ↓ manager goes on saying how long the
                // shell ran, and the last frame that read its clock may be
                // long past.
                if let Some(started) = self.bg_clocks.remove(&id) {
                    self.app.set_background_runtime(&id, started.elapsed());
                }
                match self.app.bg_exited(&id, code, killed) {
                    // An exit the model already read — a `bash_session` call
                    // reported it (docs/tools/interactive-shell.md): no notice
                    // is owed to anyone.
                    _ if observed => {}
                    Some(completion) => self.report_bg_completion(completion),
                    // Already swept (`/clear`): no note is owed, so the
                    // registry need not keep the exit claimable.
                    None => self.registry.forget_exit(&id),
                }
            }
            // A session nobody waits on stopped to ask for input
            // (docs/tools/bash-tools.md): reported the way an exit is, while the
            // shell keeps running and keeps its row.
            BgEvent::Waiting { id } => {
                if let Some(waiting) = self.app.bg_waiting(&id) {
                    self.report_bg_completion(waiting);
                }
            }
        }
        if redraw {
            self.frame.schedule_frame();
        }
    }

    /// Another conversation is on screen, which knows nothing of the shells
    /// and tasks the last one had running. Its own `tasks` are asked after
    /// from now on; the last one's are as they were once it is back.
    pub(crate) fn follow_tasks(&mut self, tasks: Vec<McpTaskTicket>) {
        self.bg_clocks.clear();
        self.mcp.follow_tasks(tasks);
    }

    /// A call goes on as a task of its MCP server's, or a resumed
    /// conversation has one that did: list it with the shells, start its
    /// clock, and put it on file. Not one a `/clear` has stopped since, whose
    /// end nobody would hear.
    pub(crate) fn on_task_started(&mut self, start: McpTaskStart) {
        let id = &start.ticket.id;
        if self.mcp.task_call(id).is_none() {
            return;
        }
        self.app
            .mcp_task_started(id, &start.call, start.message.as_deref());
        self.bg_clocks.insert(id.clone(), start.started);
        self.recorder.open_task(start.ticket);
        self.frame.schedule_frame();
    }

    /// Its server says what it is doing now, which only its page shows.
    pub(crate) fn on_task_news(&mut self, id: &str, message: &str) {
        self.app.mcp_task_news(id, message);
        if self.app.bg_output_shown(id) {
            self.frame.schedule_frame();
        }
    }

    /// It is over: told as a shell's exit is.
    pub(crate) fn on_task_ended(&mut self, id: &str, end: &McpTaskEnd) {
        if let Some(started) = self.bg_clocks.remove(id) {
            self.app.set_background_runtime(id, started.elapsed());
        }
        if let Some(completion) = self.app.mcp_task_ended(id, end) {
            self.report_bg_completion(completion);
        }
        self.mcp.done_with_task(id);
        self.frame.schedule_frame();
    }

    /// Give each running shell its runtime, off the clock its start handed
    /// over: the pure core reads none.
    pub(crate) fn read_bg_clocks(&mut self) {
        for (id, started) in &self.bg_clocks {
            self.app.set_background_runtime(id, started.elapsed());
        }
    }

    /// The quit stops the shells still running, and no loop is left to hear
    /// them end: record each as stopped, so a resume lists it with the rest
    /// (`docs/tools/background.md` *Finished shells*). That is no use of the
    /// conversation, whose file keeps its time.
    pub(crate) fn record_stopped_shells(&mut self) {
        if self.app.background().is_empty() {
            return;
        }
        self.read_bg_clocks();
        self.app.stop_background_shells();
        self.recorder.set_shells(self.app.finished_shells());
        self.recorder
            .sync_unasked(&self.app.history, self.app.history_generation());
    }

    /// Tell the model what a background shell did — it exited, or stopped to
    /// ask for input — and hold its notice until the model reads it.
    fn report_bg_completion(&mut self, completion: BgCompletion) {
        // The event says that the shell was stopped, the registry by whom.
        let completion = match self.registry.ended(&completion.id) {
            Some(ended) => completion.ended_as(&ended),
            None => completion,
        };
        // A subagent-launched shell reports to its launcher first: the note
        // queues onto that agent's seam and is heard at its next round
        // boundary — the same seam a user's chat message rides
        // (docs/input/queue.md). Queueing is **all** this does:
        // `StreamEvent::Steered` records the note on the agent's transcript
        // when the loop actually takes it, and the session view commits it
        // from there. Recording it here as well put it on the transcript
        // twice — once eagerly, once on the echo — permanently, in history,
        // the rollout and every rebuild.
        //
        // A launcher that already settled can't hear it: the shared board
        // takes the note instead, so the main turn (or the idle follow-up
        // turn) relays the outcome (docs/agents/agent-tool.md).
        //
        // Either way, a companion call may have got there first — a `bashsend`
        // into a session that ended while the model was writing it reports
        // the exit itself, and a look at a session shows the prompt a waiting
        // note would — and then the model has it: no note, no cell
        // (docs/tools/bash-tools.md *One notice per exit*). The registry answers
        // that under its own lock, atomically with the claim.
        let note = completion.note_to_model();
        let routed = match &completion.origin {
            Some(origin) => match self.agent_registry.route_shell_note(
                &origin.agent_id,
                &completion.id,
                &note.text,
                completion.waiting,
                &self.registry,
            ) {
                alter_zero::agents::Route::Covered => return,
                alter_zero::agents::Route::Routed(seq) => Some(seq),
                alter_zero::agents::Route::Unheard => None,
            },
            None => None,
        };
        // A routed note is the launcher's to read, never the lead's: its cell
        // settles at the turn's end — unless the agent's own call took the
        // note back first, which retracts its number like a board note's.
        let seq = match routed {
            Some(seq) => seq,
            None => {
                let (id, from_model) = (&completion.id, completion.from_model);
                let posted = if completion.waiting {
                    self.registry.post_waiting_notice(id, note.text, from_model)
                } else {
                    let post = || self.registry.post_exit_notice(id, note, from_model);
                    match completion.kind {
                        BgKind::Shell => post(),
                        // An `mcptaskoutput` may have told of its end first,
                        // which its keeper knows.
                        BgKind::McpTask => self.mcp.post_task_notice(id, post),
                    }
                };
                let Some(seq) = posted else {
                    return;
                };
                seq
            }
        };
        self.app.defer_bg_completion(completion, Some(seq));
        if !self.app.turn_active() {
            self.dispatch_after_turn();
        }
    }

    /// `x` in the ↓ manager: stop the task. The registry's `Exited` event then
    /// marks the shell stopped and commits the notice, or the MCP manager's
    /// `TaskEnded` a server's task.
    pub(crate) fn kill_background(&self, id: &str) {
        if !self.mcp.stop_task(id) {
            self.registry.kill(id);
        }
    }

    /// Ctrl+B on a running command: raise the latch the runner's poll loop
    /// consumes to hand its child off.
    pub(crate) fn move_to_background(&self) {
        self.registry.request_background();
    }

    /// Settle the notice the in-flight agent just read — board note `seq`
    /// (`StreamEvent::NoticeDelivered`): record + commit its held cell **here**,
    /// at the round boundary the model's request went out from, so history,
    /// scrollback and every later turn's context carry it exactly where the
    /// wire did (`docs/tools/background.md`). A note nobody holds a cell for (one
    /// whose cell already settled) changes nothing.
    pub(crate) fn settle_delivered_notice(&mut self, seq: u64) {
        if let Some(completion) = self.app.take_delivered_bg_completion(seq) {
            self.settle_bg_completion(&completion);
        } else if let Some(notice) = self.app.take_delivered_agent_notice(seq) {
            self.settle_agent_notice(&notice);
        }
    }

    /// Settle every notice still held — the ones no agent read: record +
    /// commit each in arrival order, shells then agents. Runs at every turn
    /// end (`StreamDone` — above its summary — a backend error, both Esc
    /// outcomes) and at an idle arrival; the next turn's context carries them
    /// from there. A note a report took back off the board before any model
    /// read it owes no cell (`docs/agents/agent-tools.md` *One notice per answer*).
    pub(crate) fn settle_bg_completions(&mut self) {
        for held in self.app.take_pending_bg_completions() {
            if !self.retracted(held.seq) {
                self.settle_bg_completion(&held.notice);
            }
        }
        // Background-agent completions settle at the same turn ends — the
        // green `● Agent "…" finished` / red stopped cell — and update the
        // recorded group entry so the Ctrl+O cell shows the final response
        // (docs/agents/agent-tool.md).
        for held in self.app.take_pending_agent_notices() {
            if self.retracted(held.seq) {
                // An `agentoutput` report took the note back before the lead
                // read it: the cell would record a notice nobody sent — but
                // the recorded group entry still learns the final state.
                self.app.settle_agent_completion(&held.notice);
                continue;
            }
            self.settle_agent_notice(&held.notice);
        }
    }

    /// Was held note `seq` taken back off the board unread?
    fn retracted(&self, seq: Option<u64>) -> bool {
        seq.is_some_and(|seq| self.registry.take_retracted(seq))
    }

    /// Record + commit one shell's notice cell — commits are view-gated
    /// (invariant 4: history always records; an overlay return repaints from
    /// it).
    fn settle_bg_completion(&mut self, completion: &BgCompletion) {
        // The notice lands after the reads before it, never among them
        // (docs/tools/tool-groups.md).
        let committing = self.commits_allowed();
        self.close_tool_group(committing, self.term.screen().width);
        let notice = self.app.record_background_notice(completion);
        if committing {
            let width = self.term.screen().width;
            // A completion can settle right after a turn whose strip just
            // collapsed — reseat the viewport like every post-stream commit
            // so the notice replaces the strip's rows in place (invariant 3).
            // Mid-turn this re-asserts the current strip-aware height (a
            // no-op sync; `paint_live` re-syncs before any pending flush).
            let height = self.live_region_height();
            self.term.set_view_height(height);
            self.term
                .insert_before(ui::background_notice_lines(&notice, width));
            self.term.insert_before(vec![Line::default()]);
        }
    }

    /// Record + commit one background agent's notice cell, updating its
    /// recorded group entry first so the Ctrl+O cell shows the final response
    /// (docs/agents/agent-tool.md).
    fn settle_agent_notice(&mut self, notice: &alter_zero::app::AgentNotice) {
        let committing = self.commits_allowed();
        self.close_tool_group(committing, self.term.screen().width);
        self.app.settle_agent_completion(notice);
        self.app.record_agent_notice(notice);
        if committing {
            let width = self.term.screen().width;
            let height = self.live_region_height();
            self.term.set_view_height(height);
            self.term
                .insert_before(ui::agent_notice_lines(notice, width));
            self.term.insert_before(vec![Line::default()]);
        }
    }
}
