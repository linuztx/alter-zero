//! Subagents: their events, their roster, and the session view onto one
//! (`docs/agents/agent-tool.md`).
//!
//! The model's `agent` tool launches side-agents that run their own tool loops
//! on their own threads and report on a **dedicated** channel. That channel is
//! separate for a reason: agents outlive turns, while the reply channel is
//! swapped on every interrupt and `/clear`.
//!
//! [`Session::on_agent_event`] folds one event into its roster entry — which is
//! what the footer roster, the live group cell and the Ctrl+O cells all render
//! from — and, while the user is **inside that agent's session view**, commits it
//! to the screen incrementally through `agent_render`, mirroring
//! `Session::on_stream_event`'s commit shape over the agent's own state.
//!
//! Two things reach outside the roster:
//!
//! - **A permission request is the user's business, not the roster's.** It raises
//!   the same shared prompt the main turn does and stops there; the agent's own
//!   state is untouched while it waits (`docs/tools/permissions.md`).
//! - **A settled background agent posts its note on the shared board**, so the
//!   in-flight main turn hears it at its next round and an idle completion starts
//!   the follow-up turn — the background-shell pattern exactly.
//!
//! The clocks here are the boundary's: [`Session::tick_agent_roster`] injects each
//! running agent's elapsed before a draw and sweeps finished rows once their
//! `AGENT_LINGER` is up — deferred while the user is inside that agent's view, so
//! leaving restarts the full linger.

use std::time::{Duration, Instant};

use ratatui::text::Line;

use alter_zero::agents::{AGENT_LINGER, AgentEvent};
use alter_zero::app::{
    AgentNotice, AgentStop, CONNECTION_LOST_NOTICE, HistoryItem, Role, ToastKind, ToolStatus, View,
};
use alter_zero::session::RequestUsage;
use alter_zero::stream::{AgentChatDelivery, StreamEvent};
use alter_zero::ui;

use super::Session;

impl Session<'_> {
    /// Handle one message off the agent channel — a subagent's own event,
    /// its settle, or the lead's stop or resume of it (`docs/agents/agent-tools.md`)
    /// — without the idle follow-up dispatch [`Session::on_agent_message`]
    /// adds, so the group drain can run it mid-resolution.
    fn handle_agent_message(&mut self, message: AgentEvent) {
        match message {
            AgentEvent::Stream { id, event } => self.on_agent_event(&id, event, None),
            AgentEvent::Settled {
                id,
                event,
                observed,
                run,
            } => self.on_agent_event(&id, event, Some((observed, run))),
            AgentEvent::Stopped { id } => self.on_agent_stopped_by_lead(&id),
            AgentEvent::Resumed {
                id,
                description,
                agent_type,
                prompt,
            } => self.on_agent_resumed(&id, &description, &agent_type, &prompt),
        }
    }

    /// The lead stopped `id` with `agentkill`: settle its row locally, as the
    /// user's `x` does — the session view committing what the stop recorded —
    /// but owing no notice, since the lead's own result reported the stop.
    fn on_agent_stopped_by_lead(&mut self, id: &str) {
        let width = self.term.screen().width;
        let on_screen = self.viewing_agent(id);
        let recorded = self.begin_local_agent_settle(id, width);
        if self.app.stop_agent_by_lead(id) {
            if on_screen {
                self.commit_agent_tail(recorded, width);
            }
            self.agent_clocks.remove(id);
            self.agent_thinking_clocks.remove(id);
            let linger = self.app.agent(id).map_or(AGENT_LINGER, |run| run.linger());
            self.agent_expiry
                .insert(id.to_string(), Instant::now() + linger);
        }
    }

    /// The lead resumed `id` with `agentsend`: its row comes back — or, still
    /// lingering, stays — and its clock starts over for the continuation,
    /// whose first round announces the message (`docs/agents/agent-tools.md`).
    fn on_agent_resumed(&mut self, id: &str, description: &str, agent_type: &str, prompt: &str) {
        self.app.resume_agent(id, description, agent_type, prompt);
        self.agent_clocks.insert(id.to_string(), Instant::now());
        self.agent_expiry.remove(id);
    }

    /// Fold one subagent event into its roster entry, committing to the screen
    /// when the user is inside that agent's session view (see the module doc).
    /// `settle` is `Some` for a run's settle as the registry delivered it —
    /// `Some(true)` when an `agentoutput` already reported it, which owes
    /// no completion notice (`docs/agents/agent-tools.md`).
    pub(crate) fn on_agent_event(
        &mut self,
        id: &str,
        event: StreamEvent,
        settle: Option<(bool, u64)>,
    ) {
        let width = self.term.screen().width;
        // A subagent's permission request is the *user's* business, not the
        // roster's: raise the same shared prompt the main turn does, and stop —
        // the agent's own state is untouched while it waits
        // (docs/tools/permissions.md).
        if let StreamEvent::Permission(mut request) = event {
            // Stamp **which** agent asked. The backend fills the type (the
            // title's `· from the general-purpose agent`); only this channel
            // knows the id, and the prompt's context cells need it to tell
            // the viewed agent's own batch from another conversation's
            // (`docs/tools/permissions.md`).
            request.agent_id = Some(id.to_string());
            self.app.open_permission(request);
            return;
        }
        // A subagent's request is paid for by this conversation too: its
        // `usage` line, tagged with the agent, lands in the lead's rollout
        // where it finished — whatever the roster then makes of the event, a
        // late one included, since the provider billed it either way
        // (docs/sessions/rollout-records.md).
        if let StreamEvent::Usage(usage) = &event {
            self.recorder.record_usage(RequestUsage {
                after: self.app.history.len(),
                usage: *usage,
                agent: Some(id.to_string()),
                compact: false,
            });
        }
        // …and its background summary's, as a compaction's
        // (docs/context/background-compaction.md *Subagents*).
        if let StreamEvent::CompactionUsage(usage) = &event {
            self.recorder.record_usage(RequestUsage {
                after: self.app.history.len(),
                usage: *usage,
                agent: Some(id.to_string()),
                compact: true,
            });
        }
        // Screen commits pause while a framed view's flow covers the agent
        // session view (a menu opened from its palette, `docs/architecture/view-flow.md`)
        // — the flow-exit rebuild regenerates the agent transcript from its
        // history, exactly like the view's own returns.
        let viewing = self.viewing_agent(id);
        // Freeze the entry's runtime at its live value before a settling event
        // (the per-frame injection stops once the status is final) — the
        // runtime alone: the status verb moves only with a drawn frame, so a
        // settling turn's summary names the verb its view last showed
        // (docs/screen/status-indicator.md).
        if let Some(elapsed) = self.agent_clocks.get(id).map(Instant::elapsed) {
            self.app.freeze_agent_runtime(id, elapsed);
        }
        // A thinking phase opens: start its clock, and — with the display on
        // (`/settings` **Hide thinking**, read per phase like the main
        // session's) — open the agent's reasoning buffer below, which is the
        // whole gate. See `docs/agents/agent-view-streaming.md`.
        let opening = matches!(event, StreamEvent::ThinkingStart) && self.show_thinking();
        if matches!(event, StreamEvent::ThinkingStart) {
            self.agent_thinking_clocks
                .insert(id.to_string(), Instant::now());
            self.app.set_agent_thinking(id, Duration::ZERO);
        }
        // The command clock — the main turn's `StatusClocks::command_start`,
        // per agent: started at the call's `ToolStart` and injected each
        // frame as the `(Ns)` the session view's tail counts — the call's
        // own runtime, never the agent's. Nothing removes it here: which
        // clocks still apply is derived from the run's queue at each roster
        // tick (`tick_agent_roster`), so no resolution path has to remember
        // it (`docs/agents/agent-view-streaming.md`).
        if matches!(event, StreamEvent::ToolStart { .. }) {
            self.agent_command_clocks
                .insert(id.to_string(), Instant::now());
            self.app.set_agent_command_elapsed(id, Duration::ZERO);
        }
        // A retry voids the agent's failed attempt (docs/llm/offline.md *A
        // connection lost mid-reply*): withdrawn here, ahead of the fold, to
        // learn what the session view must give back — the fold's own
        // withdrawal then finds nothing. A phase it opened goes without
        // settling, so its clock stops; the view's render starts the next
        // attempt clean, and is rebuilt below once the fold has run.
        let retracted = if matches!(event, StreamEvent::Retrying { .. }) {
            self.agent_thinking_clocks.remove(id);
            let shown = self.agent_render_is_for(id) && self.agent_render.has_committed();
            let withdrawn = self.app.withdraw_agent_attempt(id);
            if self.agent_render_is_for(id) {
                self.agent_render.reset();
            }
            Some((withdrawn, shown))
        } else {
            None
        };
        // Settle the phase this event ends — the one settle helper, at all
        // three of its points: `ThinkingEnd`, a backend error, and a run that
        // ended still thinking. **Before** the segment flush below, because
        // the fold records the flushed text after the cell
        // (`AgentRun::flush_segment` runs inside `apply`, which comes last),
        // and screen order must match history order or a rebuild reorders
        // them (invariant 4). With no text buffered — the only state a real
        // backend reaches, since opening a phase flushes — both are no-ops
        // and the order does not arise.
        if matches!(
            event,
            StreamEvent::ThinkingEnd | StreamEvent::StreamDone | StreamEvent::Error(_)
        ) {
            self.settle_agent_reasoning(id, viewing, width);
        }
        // The view's segment boundaries: the agent's streamed text finalises
        // before a tool cell / the live thinking block / the end of the run,
        // exactly like the main loop's flush points. Committed BEFORE the fold
        // (the fold consumes the buffer).
        //
        // **Which events those are is the fold's own answer**
        // ([`AgentRun::will_flush_segment`]), not a list kept here: the
        // hand-kept one drifted, missing `HookNote` — whose arm flushes the
        // buffer — so a `SubagentStop` continuation dropped the reply's
        // withheld tail from the screen *and* left `agent_render` holding a
        // prefix of a buffer that no longer existed, which the continuation's
        // next `Chunk` then committed against
        // (`docs/agents/agent-view-streaming.md`). `ThinkingStart` stays separate
        // (`opening`): it flushes only when the display is on, and that gate
        // is the boundary's. The fold's answer is asked of the run itself,
        // because one boundary is a matter of state: the piece that opens a
        // previewed `write` (docs/tools/write-streaming.md).
        if self.agent_render_is_for(id)
            && (opening
                || self
                    .app
                    .agent(id)
                    .is_some_and(|run| run.will_flush_segment(&event)))
        {
            self.flush_agent_segment(viewing, width);
        }
        // A phase opening records the flushed segment on the agent's own
        // transcript and opens the buffer — the `ThinkingStart` dance, so the
        // `● Thinking…` header sits under the same blank spacer the settled
        // cell will take (`docs/rendering/thinking-stream.md`).
        if opening {
            self.app.begin_agent_reasoning(id);
        }
        // What the fold appends to the agent's transcript is what the screen
        // owes it — see `commit_agent_view_event`.
        let recorded = self.app.agent(id).map_or(0, |run| run.history.len());
        let was_final = self.app.agent(id).is_some_and(|run| run.status.is_final());
        let mut settled =
            self.app
                .apply_agent_settled(id, &event, matches!(settle, Some((true, _))));
        if matches!(event, StreamEvent::Usage(_)) {
            self.steer_goal_budget();
        }
        if viewing {
            self.commit_agent_view_event(&event, width, recorded);
        }
        // What the withdrawal took had reached the view's scrollback: rebuild
        // it from the agent's transcript, which no longer holds any of it —
        // saying why the text went first, since the rebuild paints the live
        // region at once (the main view's rule, `tui::stream`). A page over
        // the view has that text above it all the same; an overlay's return
        // rebuilds the view whatever went.
        if self.agent_render_is_for(id)
            && let Some((withdrawn, shown)) = retracted
        {
            if withdrawn.anything() {
                self.toast(CONNECTION_LOST_NOTICE, ToastKind::Info);
            }
            if self.app.view == View::Conversation && (shown || withdrawn.records > 0) {
                let _ = self.repaint_agent_view();
            }
        }
        // A message delivered into a settled run reopened it — the lead's
        // `agentsend`, or a message typed in the settle window
        // (docs/input/queue.md) — so the continuation's runtime counts from now,
        // and its row stops counting down to the sweep.
        if was_final && self.app.agent(id).is_some_and(|run| !run.status.is_final()) {
            self.agent_clocks.insert(id.to_string(), Instant::now());
            self.agent_expiry.remove(id);
        }
        // A background agent completed on its own: the model-facing note
        // goes on the shared board (from_model — its untaken presence at a
        // turn boundary starts the automatic follow-up turn), the notice
        // cell defers to the next safe boundary (docs/agents/agent-tool.md). Every
        // unobserved settle is accounted for with the registry, a notice owed
        // or not, and one an `agentoutput` report already covered posts
        // nothing and records no cell (docs/agents/agent-tools.md *One notice per
        // answer*).
        let mut seq = None;
        if let Some((false, run)) = settle {
            let context = settled.as_ref().map(AgentNotice::context_text);
            match self
                .agent_registry
                .post_notice(id, run, &self.registry, context)
            {
                alter_zero::agents::NoticePost::Posted(posted) => seq = posted,
                alter_zero::agents::NoticePost::Covered => {
                    if let Some(notice) = settled.take() {
                        self.app.settle_agent_completion(&notice);
                    }
                }
            }
        } else if let Some(notice) = settled.take() {
            // The user's queued message starting a settled agent again, which
            // the lead hears too (docs/agents/agent-tools.md) — not a run's end,
            // which arrives as its settle, naming the run.
            self.hold_agent_note(notice, id, None);
        }
        // Held until the lead reads the note (`StreamEvent::NoticeDelivered`),
        // so its cell lands where the lead heard it (docs/tools/background.md).
        if let Some(notice) = settled {
            self.app.defer_agent_notice(notice, seq);
        }
        if let Some(linger) = self
            .app
            .agent(id)
            .filter(|run| run.status.is_final())
            .map(|run| run.linger())
        {
            self.agent_clocks.remove(id);
            self.agent_expiry
                .insert(id.to_string(), Instant::now() + linger);
        }
    }

    /// Put `notice` on the shared board for the lead, tagged with agent `id`
    /// so a report of its answer can take it back, and hold its cell until
    /// the lead reads it (docs/tools/background.md *Where a notice lands*). A
    /// completion is a note whose unread presence at a turn's end starts the
    /// follow-up turn; a [`resumed`](AgentNotice::resumed) one is not — the
    /// run it announces has nothing to answer yet, and its own completion
    /// notice brings that turn — and the registry posts it only while that
    /// run is going: one already over, or stopped by the lead, owes neither
    /// the note nor its cell (docs/agents/agent-tools.md *A resume is news when it
    /// starts*).
    ///
    /// A completion is tagged with `run`, the run it ended — for the user's
    /// stop, the run `kill` reported — never with whichever run is going when
    /// it posts (docs/agents/agent-tools.md *A report covers one run*). An end that reached
    /// the loop without its settle, which no backend sends, goes untagged: a
    /// report never takes it back, so the lead may read that answer twice,
    /// but never under another run's number.
    fn hold_agent_note(&mut self, notice: AgentNotice, id: &str, run: Option<u64>) {
        let context = notice.context_text();
        let posted = if notice.resumed {
            self.agent_registry
                .post_resume_notice(id, &self.registry, context)
        } else {
            Some(self.registry.post_agent_notice(context, id, run))
        };
        if let Some(seq) = posted {
            self.app.defer_agent_notice(notice, Some(seq));
        }
    }

    /// Commit the viewed agent's run of streamed text before it is finalised
    /// — the tail `agent_render` withheld, then the spacer — and start the
    /// render over. The render starts over even when nothing is committed, a
    /// blank run or one a page covers, since the buffer its offsets count into
    /// goes either way ([`Session::flush_segment`]'s rule).
    ///
    /// One helper for both kinds of segment boundary: the event fold's flush
    /// block above, and the **local** settles that carry no event at all
    /// ([`Session::begin_local_agent_settle`], which finalise the same buffer
    /// through `AgentRun::interrupt`). Those used to skip it entirely, so a
    /// settled agent's partial reply lost its withheld tail from the view's
    /// scrollback and left the render stale for the chat continuation that
    /// follows (`docs/agents/agent-view-streaming.md`).
    fn flush_agent_segment(&mut self, committing: bool, width: u16) {
        if committing && let Some(text) = self.app.preview_text() {
            self.term
                .insert_before(self.agent_render.finish(text, width));
            self.term.insert_before(vec![Line::default()]);
        }
        self.agent_render.reset();
    }

    /// The pre-fold work the session view owes a **local** settle of `id` —
    /// one that carries no `StreamEvent`, so `on_agent_event`'s flush block
    /// never runs. Returns the agent's transcript length, for the
    /// [`commit_agent_tail`](Session::commit_agent_tail) that must follow the
    /// settle itself.
    ///
    /// `AgentRun::interrupt` finalises the same three things a settling event
    /// does — the open thought, the run of streamed text, the running call —
    /// and the first two have committers of their own that a bare
    /// `commit_agent_tail` never triggers. Without this the settled thought
    /// and the partial reply's withheld tail never reached the screen, and
    /// `agent_render` stayed holding a prefix of a buffer `flush_segment`
    /// had already taken — which the next chat continuation's `Chunk` then
    /// committed against (`docs/agents/agent-view-streaming.md`).
    ///
    /// **Three doors reach that settle**, and they all come through here: the
    /// roster's `x` ([`Session::stop_agent`]), and the turn-level resolutions
    /// that take a foreground group down with them —
    /// `App::resolve_live_agent_group`, reached from the backend `Error` arm
    /// and the Esc interrupt.
    fn begin_local_agent_settle(&mut self, id: &str, width: u16) -> usize {
        let on_screen = self.viewing_agent(id);
        self.settle_agent_reasoning(id, on_screen, width);
        if self.agent_render_is_for(id) {
            self.flush_agent_segment(on_screen, width);
        }
        self.app.agent(id).map_or(0, |run| run.history.len())
    }

    /// The viewed agent when the turn is about to settle it *locally* — it is
    /// a member of the live foreground group `App::resolve_live_agent_group`
    /// interrupts on a backend error or an Esc. `None` whenever no agent view
    /// is open, the viewed agent is not in that group, or it has already
    /// settled: nothing is being taken from under the screen, so the view
    /// owes nothing.
    fn viewed_agent_losing_its_turn(&self) -> Option<String> {
        // Only a turn that is actually in flight reaches
        // `App::resolve_live_agent_group` — both `fail_stream` and
        // `interrupt_turn` return early otherwise, and a pre-fold flush with
        // no settle behind it would reset the render while the buffer still
        // held its text, re-committing the whole reply on the next chunk.
        if !self.app.is_streaming() && !self.app.turn_active() {
            return None;
        }
        let id = self.app.agent_view.clone()?;
        let live = self.app.agent_group()?;
        if !live.ids.contains(&id) {
            return None;
        }
        self.app
            .agent(&id)
            .filter(|run| !run.status.is_final())
            .map(|_| id)
    }

    /// [`begin_local_agent_settle`](Session::begin_local_agent_settle) for the
    /// viewed agent when a turn-level resolution is about to take its group
    /// down — the backend `Error` arm and the Esc interrupt. Returns what the
    /// matching [`Session::finish_turn_agent_settle`] needs, or `None` when
    /// nothing on screen is being settled.
    pub(crate) fn begin_turn_agent_settle(&mut self, width: u16) -> Option<(String, usize)> {
        let id = self.viewed_agent_losing_its_turn()?;
        let recorded = self.begin_local_agent_settle(&id, width);
        Some((id, recorded))
    }

    /// Commit the cell the local settle recorded on the viewed agent's own
    /// transcript — the second half of [`Session::begin_turn_agent_settle`],
    /// run after the resolution itself.
    pub(crate) fn finish_turn_agent_settle(&mut self, owed: Option<(String, usize)>, width: u16) {
        if let Some((id, recorded)) = owed
            && self.viewing_agent(&id)
        {
            self.commit_agent_tail(recorded, width);
        }
    }

    /// Is the thinking display on? The `/settings` **Hide thinking** knob,
    /// read per phase — so flipping it mid-session takes effect on the very
    /// next one, exactly as the main session reads it (`docs/config/settings.md`).
    fn show_thinking(&self) -> bool {
        self.app.settings().show_thinking()
    }

    /// Close one subagent's thinking phase: record its `Thought for … · …
    /// tokens` cell on **that agent's** transcript and, when its session view
    /// is on screen, commit the collapsed line.
    ///
    /// The sibling of [`Session::settle_reasoning`], and the one settle helper
    /// for all three points a phase can end — its own `ThinkingEnd`, the
    /// agent's backend error, and a run that ended still thinking — plus the
    /// user's `x`, which settles through the pure `AgentRun::interrupt`.
    /// A no-op when no phase is open (the display is off, or it streamed no
    /// text), so the call sites need no condition of their own.
    ///
    /// **Reseat before you commit** (invariant 3): the strip loses the live
    /// block's rows as the cell lands, so the box must not rise off the
    /// bottom. See `docs/agents/agent-view-streaming.md`.
    fn settle_agent_reasoning(&mut self, id: &str, viewing: bool, width: u16) {
        let secs = self
            .agent_thinking_clocks
            .remove(id)
            .map_or(0, |start| start.elapsed().as_secs());
        let Some(reasoning) = self.app.finish_agent_reasoning(id, secs) else {
            return;
        };
        if !viewing {
            return;
        }
        let height = self.live_region_height();
        self.term.set_view_height(height);
        self.term
            .insert_before(ui::reasoning_lines(&reasoning, width));
        self.term.insert_before(vec![Line::default()]);
    }

    /// Is `id`'s session the conversation currently on the inline screen?
    ///
    /// Commits pause while a framed view's flow covers it (a menu opened from
    /// its palette, `docs/architecture/view-flow.md`) — the flow-exit rebuild regenerates
    /// the transcript from its history, exactly like the view's own returns.
    fn viewing_agent(&self, id: &str) -> bool {
        self.app.view == View::Conversation
            && self.agent_render_is_for(id)
            && self.flowed_view.is_none()
    }

    /// Is `id` the agent whose session view is open, and so the one whose
    /// reply `agent_render` holds — on screen, or under an overlay or a page?
    fn agent_render_is_for(&self, id: &str) -> bool {
        self.app.agent_view.as_deref() == Some(id)
    }

    /// Commit whatever was just appended to the **viewed** agent's transcript
    /// past `recorded` — each resolved call's collapsed cell, or the turn's
    /// summary — reseating the viewport first, since the strip loses the live
    /// cell (or the whole status line) as it lands (invariant 3).
    ///
    /// The one place the session view turns a transcript item into scrollback,
    /// shared by the event fold and the **local** settles that carry no event
    /// at all (the roster's `x` resolves the whole live batch itself). Keying
    /// on the recorded items rather than on what triggered them is what stops
    /// this view falling behind the main one again — see
    /// [`Session::commit_agent_view_event`].
    ///
    /// Every other item has its own committer and must **not** land twice: a
    /// flushed text segment belongs to `agent_render`
    /// ([`Session::on_agent_event`]'s flush block), a settled thought to
    /// [`Session::settle_agent_reasoning`], and a hook note is invisible
    /// inline by design (`docs/extensions/hooks.md`).
    fn commit_agent_tail(&mut self, recorded: usize, width: u16) {
        let Some(run) = self.app.viewed_agent() else {
            return;
        };
        let paths = self.app.path_display();
        // **Every** item past `recorded`, not only the last: a settle resolves
        // a whole batch at once — the running call and each `⎿ Waiting…`
        // sibling behind it (`AgentRun::interrupt`, `docs/input/interrupt.md`) — and
        // committing only the newest item is how a resolved cell goes missing.
        let owed: Vec<Vec<Line<'static>>> = (recorded..run.history.len())
            .filter_map(|index| match &run.history[index] {
                // A resolved call — its collapsed cell, through the same
                // history-derived builder the rebuild uses (the history up to
                // it), which also holds an MCP run's members until the run
                // ends (`docs/extensions/mcp.md`).
                HistoryItem::Tool(_) => ui::tool_commit_lines(
                    &run.history[..=index],
                    &run.tool_queue,
                    width,
                    paths,
                    true,
                ),
                // The turn's `Done for Ns · {n} tokens` receipt
                // (`docs/agents/agent-tool.md`).
                HistoryItem::Summary(summary) => Some(ui::summary_lines(summary, width)),
                // A message the user queued into this agent, now that its loop
                // has read it (`docs/input/queue.md`) — the bubble lands where the
                // agent saw it, not where it was typed.
                HistoryItem::Message(message) if message.role.is_user() => {
                    Some(ui::message_lines(message.role, &message.text, width))
                }
                // What the agent's SubagentStop hooks said — its `● Ran 1
                // SubagentStop hook` cell (docs/extensions/hooks.md *The hook-run
                // cell*); a note with no report stays cell-less.
                HistoryItem::HookNote(note) => note
                    .report
                    .as_ref()
                    .map(|report| ui::hook_report_lines(report, width)),
                // Its background summary, spliced in at its ceiling — the
                // `● Context compacted · … · background` cell, in place
                // (docs/context/background-compaction.md *Subagents*).
                HistoryItem::Compaction(compaction) => {
                    Some(ui::compaction_lines(compaction, width))
                }
                _ => None,
            })
            .filter(|lines| !lines.is_empty())
            .collect();
        if owed.is_empty() {
            return;
        }
        let height = self.live_region_height();
        self.term.set_view_height(height);
        for lines in owed {
            self.term.insert_before(lines);
            self.term.insert_before(vec![Line::default()]);
        }
    }

    /// The screen half of [`Session::on_agent_event`], for the agent whose
    /// session view is open: commit its streamed rows, whatever the fold just
    /// recorded on its transcript, and its error notice — reseating the
    /// viewport first when its strip collapses (invariant 3). `recorded` is
    /// the transcript's length *before* the fold.
    ///
    /// **Keyed on the item the fold appended, not on the event.** The event
    /// list is what drifted: `write`/`edit` moved onto the two-text
    /// `StreamEvent::ToolAnswered` when the file tools started handing the
    /// model a one-line ack, the main view's arm was updated and this one was
    /// not, so a subagent's file cells reached its transcript and stopped
    /// there — appearing only when a resize rebuilt the view from that same
    /// history (the reported bug, `docs/agents/agent-view-streaming.md`). Asking
    /// what `AgentRun::apply` actually recorded cannot fall behind a new
    /// resolution event the way a hand-kept list does, and it is the same
    /// question a rebuild answers, which is what keeps the two agreeing.
    ///
    /// Every other item has its own committer and must **not** be committed
    /// twice here: a flushed text segment belongs to `agent_render`
    /// ([`Session::on_agent_event`]'s flush block), a settled thought to
    /// [`Session::settle_agent_reasoning`], and a hook note is invisible
    /// inline by design (`docs/extensions/hooks.md`).
    fn commit_agent_view_event(&mut self, event: &StreamEvent, width: u16, recorded: usize) {
        if matches!(event, StreamEvent::Chunk(_)) {
            if let Some(text) = self.app.preview_text() {
                let lines = self.agent_render.commit(text, width);
                self.term.insert_before(lines);
            }
            return;
        }
        self.commit_agent_tail(recorded, width);
        // The red notice is the one thing a failure does *not* record on the
        // transcript (the run keeps only its `error` field), so it commits
        // here — after the cell the failure resolved, the main view's order.
        if let StreamEvent::Error(message) = event {
            let height = self.live_region_height();
            self.term.set_view_height(height);
            self.term
                .insert_before(ui::message_lines(Role::Error, message, width));
            self.term.insert_before(vec![Line::default()]);
        }
    }

    /// Drain the subagent channel before folding a group's resolution: the
    /// members' terminal events were enqueued *before* the backend sent the
    /// resolution, so taking them first is what makes the roster snapshots the
    /// recorded group entries are built from final (`docs/agents/agent-tool.md`).
    /// A chat continuation's start drains it for the same reason — the run it
    /// follows has ended in the registry, so its end is already enqueued.
    pub(crate) fn drain_agent_events(&mut self) {
        while let Ok(message) = self.agent_rx.try_recv() {
            self.handle_agent_message(message);
        }
    }

    /// A foreground group's members are settled — arm their linger sweeps (a
    /// background group's keep running).
    pub(crate) fn settle_group_members(&mut self, ids: Vec<String>) {
        let now = Instant::now();
        for id in ids {
            self.agent_clocks.remove(&id);
            // `or_insert`: a member the user already stopped is counting down
            // its own (longer) linger — the group's resolution must not
            // restart it, let alone shorten it to the natural one.
            if let Some(linger) = self
                .app
                .agent(&id)
                .filter(|run| run.status.is_final())
                .map(|run| run.linger())
            {
                self.agent_expiry.entry(id).or_insert(now + linger);
            }
        }
    }

    /// `x` on a roster row — the stop, then the clear (`docs/agents/agent-tool.md`).
    ///
    /// The **first** `x` cancels the subagent thread and settles the entry as
    /// interrupted; the row stays, red, for `AGENT_STOPPED_LINGER` (the
    /// entry's own [`linger`](alter_zero::agents::AgentRun::linger)) so the
    /// user sees what they stopped. A background agent's stopped notice
    /// settles like a completion (a foreground one resolves with its group
    /// when the backend's wait loop sees the kill), and with nothing in flight
    /// it starts the follow-up turn. The **second** `x` clears that row: the
    /// app hides it and the sweep collects the entry at the next tick.
    pub(crate) fn stop_agent(&mut self, id: &str) -> std::io::Result<()> {
        // Deliberately looser than `viewing_agent`: a *clear* must take the
        // screen back even from under a framed view's flow, since the view it
        // covers is about to stop existing.
        let viewing = self.app.agent_view.as_deref() == Some(id);
        // The stop resolves the agent's running call **locally** — no event
        // follows to carry its cell — so the session view commits what the
        // stop recorded, exactly as the fold does
        // (`docs/agents/agent-view-streaming.md`).
        let width = self.term.screen().width;
        let on_screen = self.viewing_agent(id);
        let recorded = self.begin_local_agent_settle(id, width);
        match self.app.stop_agent(id) {
            Some(AgentStop::Stopped(notice)) => {
                if on_screen {
                    self.commit_agent_tail(recorded, width);
                }
                let stop = self.agent_registry.kill(id);
                self.agent_clocks.remove(id);
                // The open thought settled above, through the same helper the
                // event path uses — this only makes sure no clock survives to
                // re-arm the phase on the next roster tick.
                self.agent_thinking_clocks.remove(id);
                let linger = self.app.agent(id).map_or(AGENT_LINGER, |run| run.linger());
                self.agent_expiry
                    .insert(id.to_string(), Instant::now() + linger);
                if let Some(notice) = notice {
                    if stop.watched {
                        // An `agentoutput` waiting on it reports the stop
                        // itself — the lead must not hear it twice
                        // (docs/agents/agent-tools.md *One notice per answer*).
                        self.app.settle_agent_completion(&notice);
                    } else {
                        // Tagged with the agent and the run it stopped, like
                        // every completion of its: an `agentoutput` that
                        // reports the stop first takes the note back
                        // (docs/agents/agent-tools.md *One notice per answer*).
                        self.hold_agent_note(notice, id, Some(stop.run));
                        if !self.app.turn_active() {
                            self.dispatch_after_turn();
                        }
                    }
                }
            }
            // Cleared: the row is already off the roster — expire the entry
            // now so the sweep (which also unregisters it) collects it on the
            // next tick, deferring only while its session view is open.
            Some(AgentStop::Cleared) => {
                self.agent_clocks.remove(id);
                self.agent_expiry.insert(id.to_string(), Instant::now());
                // The cleared agent was the session on screen — `App` closed
                // the view with the row, so take the screen back to the main
                // conversation (the Esc-from-the-view repaint).
                if viewing {
                    self.leave_agent_view()?;
                }
            }
            None => {}
        }
        self.frame.schedule_frame();
        Ok(())
    }

    /// Enter on a roster row: swap the screen to that agent's own inline session
    /// — purge + rebuild from its transcript, the `/clear` shape.
    pub(crate) fn enter_agent_view(&mut self) -> std::io::Result<()> {
        // What this view's Ctrl+D shows is the *viewed* type's — an
        // `agents/*.md` body replaces the persona per type, and its `tools:`
        // decides whether it was briefed at all — so both are resolved on
        // entry rather than once at startup (`docs/agents/subagents.md`).
        self.sync_agent_view_context();
        self.repaint_agent_view()
    }

    /// Esc (or Enter on `● main`): back to the main conversation — purge +
    /// rebuild from history, the in-flight partial included. The viewed agent's
    /// linger re-arms via the sweep (its deadline was pushed while viewed).
    pub(crate) fn leave_agent_view(&mut self) -> std::io::Result<()> {
        self.repaint_conversation()
    }

    /// Enter inside an agent session: deliver the draft to the agent. The
    /// **registry** decides how — it is the only thing that knows whether the
    /// loop is still running — and the view follows its answer
    /// (`docs/input/queue.md`):
    ///
    /// - **running** → the message joins that agent's queue, showing above the
    ///   box like the main session's steered rows, and reaches its loop at the
    ///   next round boundary. Nothing is committed and nothing is claimed on
    ///   its transcript: `StreamEvent::Steered` does both, when the agent
    ///   genuinely has it.
    /// - **idle** → a continuation run started with the message as its newest
    ///   user turn, so the transcript records it now and the bubble commits
    ///   here — an idle submit, one level down. An agent that had **settled**
    ///   is news to the lead, which last heard it end: the notice that it is
    ///   running again goes on the board like a completion's — read at the
    ///   lead's next round, or recorded at once when it is idle — so the
    ///   lead stops acting on "the agent failed" (docs/agents/agent-tools.md).
    ///
    /// `queued` marks one sent while the agent was running, which answers
    /// nothing the agent has said since (docs/tools/permissions.md).
    pub(crate) fn agent_chat(&mut self, id: &str, text: &str, queued: bool) {
        // The run it may start reads the files (docs/sessions/checkpoint.md).
        self.settle_tree();
        match self.models.backend().spawn_agent_chat(id, text, queued) {
            AgentChatDelivery::Queued => {
                self.app.queue_agent_chat(id, text);
                self.agent_expiry.remove(id);
            }
            AgentChatDelivery::Started => {
                // The registry restarted a settled run, whose terminal event
                // is already on the channel — sent with its settle, or
                // released just now from a waiting `agentoutput` — though
                // the roster may not have folded it: a Tab follow-up
                // dispatches from the draw tick. Fold it first, so the entry
                // reopens for this run instead of settling under it, which
                // would drop the run's events and its notice.
                self.drain_agent_events();
                let resumed = self.app.agent_chat(id, text);
                let width = self.term.screen().width;
                if self.viewing_agent(id) {
                    let height = self.live_region_height();
                    self.term.set_view_height(height);
                    self.term
                        .insert_before(ui::message_lines(Role::User, text, width));
                    self.term.insert_before(vec![Line::default()]);
                }
                self.agent_clocks
                    .entry(id.to_string())
                    .or_insert_with(Instant::now);
                self.agent_expiry.remove(id);
                if let Some(notice) = resumed {
                    self.hold_agent_note(notice, id, None);
                }
                // Idle: settle what is held now — the resume, which starts no
                // turn of its own, and any end the drain folded — as the
                // agent channel's own branch does (`on_agent_message`).
                if !self.app.turn_active() && self.app.has_pending_agent_notices() {
                    self.dispatch_after_turn();
                }
            }
            AgentChatDelivery::Declined => self.toast(
                "Agent chat is not available with this backend",
                ToastKind::Error,
            ),
        }
    }

    /// Dispatch each agent's next **Tab follow-up turn** once its loop has
    /// settled — [`Session::dispatch_after_turn`]'s `flush_next_queued`, one
    /// level down (`docs/input/queue.md`): one entry per settle, in submission
    /// order, each running as its own chat continuation.
    ///
    /// Run from the roster tick rather than from the terminal event's fold,
    /// for the reason the settle window exists at all
    /// ([`crate::agents::AgentRegistry::has_pending_inputs`]): the agent's own
    /// thread may still be starting a continuation for messages its last
    /// round never read, and a follow-up handed over in that window would be
    /// queued *into* that run as a steer rather than being the turn it was
    /// typed as. So the registry — never the roster, which lags it by an
    /// event — is asked whether a new turn can start, and a sweep that finds
    /// no one ready simply comes back next frame. `Declined` can only mean
    /// the slot is gone (a killed agent already dropped its follow-ups), so
    /// the entry is spent either way and nothing loops.
    fn dispatch_agent_followups(&mut self) {
        for id in self.app.agents_awaiting_followup() {
            if !self.models.backend().agent_ready_for_turn(&id) {
                continue;
            }
            let Some(text) = self.app.take_agent_followup(&id) else {
                continue;
            };
            self.agent_chat(&id, &text, true);
        }
    }

    /// Inject each running agent's elapsed before a draw (so the roster's
    /// counters tick), then arm and run the linger sweep over the finished ones.
    ///
    /// The arming is deliberately self-healing over *every* settle path — a group
    /// resolution, an Esc interrupt, a backend error, an `x` — so no path can
    /// strand a finished row on the roster.
    pub(crate) fn tick_agent_roster(&mut self) {
        // A settled agent with a Tab follow-up waiting starts it now — before
        // the linger sweep below, which would otherwise drop the row (and the
        // queue with it) out from under a message the user is watching.
        self.dispatch_agent_followups();
        for (id, started) in &self.agent_clocks {
            self.app.set_agent_runtime(id, started.elapsed());
        }
        // The open thinking phases' elapsed, the same injection: cleared
        // first, so an agent whose phase ended (its clock is gone) drops the
        // `Thinking for Ns` clause instead of freezing it
        // (`docs/agents/agent-view-streaming.md`).
        self.app.clear_agent_thinking();
        for (id, started) in &self.agent_thinking_clocks {
            self.app.set_agent_thinking(id, started.elapsed());
        }
        let now = Instant::now();
        let settled: Vec<(String, std::time::Duration)> = self
            .app
            .agents()
            .iter()
            .filter(|run| run.status.is_final())
            .map(|run| (run.id.clone(), run.linger()))
            .collect();
        for (id, linger) in settled {
            self.agent_expiry.entry(id).or_insert(now + linger);
        }
        // Sweep finished agents whose linger expired — deferred while the user is
        // inside that agent's session view (the deadline pushes forward, so
        // leaving restarts the full linger), and a timer whose agent reopened (a
        // chat continuation) is dropped. Only the **row** goes: the registry
        // keeps the agent's conversation and the roster retires its entry, so
        // the lead can still resume it (docs/agents/agent-tools.md *Retention*).
        //
        // The view just left counts as still open for this one sweep: a still
        // session view books no frames (`docs/performance/idle-cpu.md`), so
        // the last push can be minutes old by the key that leaves it, and
        // that sweep is what restarts the linger.
        let Session {
            agent_expiry,
            app,
            agent_thinking_clocks,
            swept_agent_view,
            ..
        } = self;
        let left = std::mem::replace(swept_agent_view, app.agent_view.clone());
        agent_expiry.retain(|id, deadline| {
            if app.agent(id).is_none_or(|run| !run.status.is_final()) {
                return false;
            }
            if app.agent_view.as_deref() == Some(id.as_str())
                || left.as_deref() == Some(id.as_str())
            {
                *deadline = now + app.agent(id).map_or(AGENT_LINGER, |run| run.linger());
                return true;
            }
            if now >= *deadline {
                app.remove_agent(id);
                agent_thinking_clocks.remove(id);
                return false;
            }
            true
        });
        // The running commands' elapsed, the same clear-then-inject — after
        // the sweep, so a swept agent's clock goes with it. Which clocks still
        // apply is **derived** from the roster, never tracked at each
        // resolution: a clock whose agent no longer has a running front call
        // — the call resolved on any of its four events, the run settled or
        // was stopped, the row swept — is dropped here, so no resolution path
        // has to remember to remove it (the thinking clock has one settle
        // helper to hang its removal on; a command has no such single
        // point). A resolved command's `(Ns)` thus drops rather than
        // freezes, and the next call's `ToolStart` starts from zero.
        self.app.clear_agent_command_elapsed();
        let app = &self.app;
        self.agent_command_clocks.retain(|id, _| {
            app.agent(id).is_some_and(|run| {
                run.tool_queue
                    .front()
                    .is_some_and(|call| call.status == ToolStatus::Running)
            })
        });
        for (id, started) in &self.agent_command_clocks {
            self.app.set_agent_command_elapsed(id, started.elapsed());
        }
    }

    /// Book the frames the roster's own work waits on, which nothing on
    /// screen books (`ui::animation_frame_in` books what moves there,
    /// `docs/performance/idle-cpu.md`): the sweep at the soonest linger
    /// deadline of a row not in view, and — while a Tab follow-up waits for
    /// its agent to settle — the next ask at the status cadence, since the
    /// registry turning ready sends no event ([`Self::dispatch_agent_followups`]).
    /// Neither under an overlay, where the chain stops too
    /// (`docs/architecture/overlay-repaint.md`): the return's first draw
    /// sweeps and dispatches whatever came due meanwhile.
    pub(crate) fn schedule_roster_frames(&self) {
        if self.app.view.is_overlay() {
            return;
        }
        let viewed = self.app.agent_view.as_deref();
        if let Some(deadline) = self
            .agent_expiry
            .iter()
            .filter(|(id, _)| Some(id.as_str()) != viewed)
            .map(|(_, deadline)| *deadline)
            .min()
        {
            self.frame
                .schedule_frame_in(deadline.saturating_duration_since(Instant::now()));
        }
        if !self.app.agents_awaiting_followup().is_empty() {
            self.frame.schedule_frame_in(ui::STATUS_FRAME_INTERVAL);
        }
    }
}

impl Session<'_> {
    /// The subagent channel's branch: handle the message, then — with nothing
    /// in flight and a settled background agent's note waiting — settle it at
    /// once and start the automatic follow-up turn (the background-shell
    /// pattern).
    pub(crate) fn on_agent_message(&mut self, message: AgentEvent) {
        self.handle_agent_message(message);
        if !self.app.turn_active() && self.app.has_pending_agent_notices() {
            self.dispatch_after_turn();
        }
        self.frame.schedule_frame();
    }
}
