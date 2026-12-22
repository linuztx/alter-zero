//! Putting something in front of the user: committed to scrollback, or shown
//! as a transient toast.
//!
//! **Invariant 4 lives here.** [`Session::commits_allowed`] is the single
//! predicate every commit site consults, and exactly one inline view holds
//! finished lines back: an open **agent session view**, whose screen shows a
//! different conversation (`App` records the item regardless, and the view's
//! purge-rebuild returns regenerate everything from that history). The
//! alternate-screen overlays (Ctrl+O / `/resume` / Ctrl+D) are deliberately
//! *not* gated any more: `InlineViewport::insert_before` only **queues**, and
//! nothing flushes the queue onto the alternate screen — so a commit made
//! under an overlay simply waits there, and the overlay's return flushes it
//! above the live region through the ordinary draw. Gating them instead (and
//! regenerating from history on return) could re-emit at most one screenful,
//! which silently dropped everything an overlay-covered turn produced beyond
//! it from the terminal — the scrollback hole. An open **permission prompt**
//! is not on the list either: its region sits at the bottom like any other,
//! so a cell resolving beneath it simply scrolls in above the question —
//! visible at once, Claude-Code style (`docs/tools/permissions.md`).
//!
//! Everything that commits mid-turn flushes the in-flight streamed segment
//! first ([`App::flush_streaming_segment`]), which is what makes a notice slot
//! *after* the text it interrupted in both scrollback and history — the same
//! ordering trick a tool call uses (invariant 4).
//!
//! The alternative to committing is [`Session::toast`]: a one-row,
//! self-clearing line above the box for confirmations and soft rejections the
//! user should see but never keep (`docs/screen/toast.md`). It never enters history.
//!
//! [`App::flush_streaming_segment`]: alter_zero::app::App::flush_streaming_segment

use std::time::{Duration, Instant};

use ratatui::text::Line;

use alter_zero::app::{
    AgentGroup, App, HistoryItem, Role, ToastKind, ToolCall, ToolPlacement, TurnSummary,
};
use alter_zero::hooks::HookReport;
use alter_zero::mcp::McpPromptCommand;
use alter_zero::ui;

use super::Session;

/// How long a transient toast stays above the box before it self-clears. See
/// `docs/screen/toast.md`.
const TOAST_TTL: Duration = Duration::from_secs(4);

impl Session<'_> {
    /// Whether finished lines may be committed (queued for the terminal's
    /// scrollback) right now (invariant 4 — see the module doc). Under an
    /// alternate-screen overlay the queued lines merely wait for the return's
    /// flush; an open agent session view defers to a history rebuild, and so
    /// does an active **view flow** — a screen-tall `/mcp`/`/hooks`
    /// page whose top sits in scrollback directly above the region: a commit
    /// flushed now would land *between* the flowed page and its painted tail,
    /// tearing it, so it waits in history for the flow-exit rebuild
    /// (`docs/architecture/view-flow.md`).
    pub(crate) fn commits_allowed(&self) -> bool {
        self.app.agent_view.is_none() && self.flowed_view.is_none()
    }

    /// Raise a transient toast and arm its expiry: set the text, stamp the
    /// deadline `TOAST_TTL` out, and ask the frame scheduler for a draw then —
    /// so it shows now (the caller schedules that frame) and self-clears later
    /// even with no turn active. The draw tick clears it when due and re-arms
    /// while it lingers. See `docs/screen/toast.md`.
    pub(crate) fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        // A headless run shows nothing: what an error toast would have said
        // is a warning on stderr instead, and an info toast is the step
        // log's (`--verbose`, docs/cli/headless.md).
        if self.headless {
            let error = kind == ToastKind::Error;
            let line = alter_zero::headless::toast_line(&text.into(), error, self.headless_verbose);
            super::headless::write(line.as_slice());
            return;
        }
        self.app.show_toast(text, kind);
        self.toast_deadline = Some(Instant::now() + TOAST_TTL);
        self.frame.schedule_frame_in(TOAST_TTL);
    }

    /// Commit the cell of the tool call that just resolved — the one commit
    /// site every resolution (`ToolEnd`, a rejection, an answer, a background
    /// launch, an interrupt) goes through.
    ///
    /// A read, a search, a listing, a shell command, a session step or an MCP
    /// call joins the **open collapsed group** and commits nothing — the
    /// strip shows the group until something that is not part of it arrives
    /// (`docs/tools/tool-groups.md`); any other call closes
    /// the group first, so the group's one line lands above the call's cell.
    /// What the call itself writes comes from [`ui::tool_commit_lines`],
    /// which reads the same history the resize repaint does: usually the
    /// resolved call's collapsed cell, but under **Verbose output** a call
    /// inside a **parallel MCP batch** holds its line until the run ends and
    /// then commits it as one aggregated `Called deepwiki 2 times` line
    /// (`docs/extensions/mcp.md`). Returns whether anything was due.
    ///
    /// The viewport is reseated first, like `StreamDone` does: a `!` shell
    /// turn's strip collapses the moment the call leaves the queue, and a
    /// draw tick racing in ahead of the back-to-back `StreamDone` would
    /// otherwise flush against the stale strip-inflated height and scroll the
    /// box off the bottom (invariant 3).
    pub(crate) fn commit_tool_cell(&mut self, committing: bool, width: u16) -> bool {
        match self.app.place_resolved_tool() {
            ToolPlacement::Held => return false,
            ToolPlacement::Commit { closed } => {
                if let Some(range) = closed {
                    self.commit_tool_group(range, committing, width);
                }
            }
        }
        let Some(lines) = ui::tool_commit_lines(
            &self.app.history,
            self.app.tool_queue(),
            width,
            self.app.path_display(),
            self.app.settings().verbose,
        ) else {
            return false;
        };
        if committing && !lines.is_empty() {
            let height = self.live_region_height();
            self.term.set_view_height(height);
            self.term.insert_before(lines);
            self.term.insert_before(vec![Line::default()]);
        }
        true
    }

    /// Close the open collapsed group, committing its one settled
    /// line — `Read 2 files, listed 1 directory (ctrl+o to expand)` — before
    /// whatever is not part of it reaches scrollback: a reply, a call of
    /// another kind, a steered message, a notice, the turn's end
    /// (`docs/tools/tool-groups.md`). A no-op with no group open, so every site
    /// that records something calls it unconditionally.
    pub(crate) fn close_tool_group(&mut self, committing: bool, width: u16) {
        if let Some(range) = self.app.close_tool_group() {
            self.commit_tool_group(range, committing, width);
        }
    }

    /// Commit the closed group over `range` of history. The App has already
    /// let the group go, so a commit the view defers (an agent session view,
    /// a flowed page) is regenerated by the rebuild from history.
    fn commit_tool_group(&mut self, range: std::ops::Range<usize>, committing: bool, width: u16) {
        if !committing {
            return;
        }
        let lines = ui::tool_group_lines(&self.app.history, range, width, self.app.path_display());
        // The group's live cell leaves the strip as its line commits, so the
        // viewport is reseated first (invariant 3).
        let height = self.live_region_height();
        self.term.set_view_height(height);
        self.term.insert_before(lines);
        self.term.insert_before(vec![Line::default()]);
    }

    /// Record a hook note and commit its cell — the `● Ran 1 Stop hook`
    /// the report draws (`docs/extensions/hooks.md` *The hook-run cell*); a note with no
    /// report records cell-less, as it always has. The caller has finalised
    /// the streamed text before it (invariant 4). A cell is no part of an
    /// open collapsed group, so the group's line commits above it, and the
    /// viewport is reseated first, the tool cell's dance (invariant 3).
    pub(crate) fn commit_hook_note(
        &mut self,
        label: &str,
        text: &str,
        report: Option<HookReport>,
        committing: bool,
        width: u16,
    ) {
        let cell = report
            .as_ref()
            .map(|report| ui::hook_report_lines(report, width));
        if cell.is_some() {
            self.close_tool_group(committing, width);
        }
        self.app.record_hook_note(label, text, report);
        if committing && let Some(lines) = cell {
            let height = self.live_region_height();
            self.term.set_view_height(height);
            self.term.insert_before(lines);
            self.term.insert_before(vec![Line::default()]);
        }
    }

    /// Record the text an MCP prompt loaded and commit the row it leaves
    /// under its command (`docs/extensions/mcp-prompts.md`), returning the
    /// text as the model reads it. The turn has streamed nothing yet, so there
    /// is no segment or group to settle first; the strip gives up the loading
    /// row, so the viewport is reseated (invariant 3).
    pub(crate) fn commit_prompt(&mut self, command: &McpPromptCommand, text: &str) -> String {
        let block = self.app.record_prompt(command, text);
        if self.commits_allowed()
            && let Some(HistoryItem::HookNote(note)) = self.app.history.last()
        {
            let row = ui::loaded_prompt_line(note);
            let height = self.live_region_height();
            self.term.set_view_height(height);
            self.term.insert_before(vec![row, Line::default()]);
        }
        block
    }

    /// Commit a one-off notice to scrollback + history, finalising any in-flight
    /// streamed segment first so the notice slots in order — the same flush
    /// trick a tool call uses. The shared body of [`Session::commit_error_notice`]
    /// and [`Session::commit_system_notice`] (they differ only in role and
    /// recorder). Only reached in the conversation view, so it never writes the
    /// alternate screen.
    fn commit_notice(&mut self, role: Role, record: fn(&mut App, &str), text: &str) {
        let width = self.term.screen().width;
        let committing = self.commits_allowed();
        // A notice is no part of an open collapsed group (docs/tools/tool-groups.md).
        self.close_tool_group(committing, width);
        if let Some(segment) = self.app.flush_streaming_segment()
            && committing
        {
            self.term.insert_before(self.render.finish(&segment, width));
            self.term.insert_before(vec![Line::default()]);
            self.render.reset();
        }
        record(&mut self.app, text);
        if committing {
            self.term
                .insert_before(ui::message_lines(role, text, width));
            self.term.insert_before(vec![Line::default()]);
        }
    }

    /// Commit a red error notice (a Ctrl+V clipboard failure, a failed
    /// `/resume` load) — [`Session::commit_notice`] as [`Role::Error`]. See
    /// `docs/input/image-paste.md`.
    pub(crate) fn commit_error_notice(&mut self, text: &str) {
        self.commit_notice(Role::Error, App::record_error_message, text);
    }

    /// Commit a cyan system notice — the empty `!` shell's hint —
    /// [`Session::commit_notice`] as [`Role::System`].
    pub(crate) fn commit_system_notice(&mut self, text: &str) {
        self.commit_notice(Role::System, App::record_system_message, text);
    }

    /// Keep a `/goal` cell or a recap in the transcript without adding model
    /// input.
    pub(crate) fn commit_local_notice(&mut self, text: &str) {
        self.commit_notice(Role::Local, App::record_local_message, text);
    }

    /// Commit a dead turn's remains to scrollback — the kept partial reply,
    /// every tool call the death resolved as failed (the running one and each
    /// `⎿ Waiting…` sibling of its batch), the agent group it interrupted, then
    /// the red notice, each with a trailing blank spacer — after reseating the
    /// viewport to its idle height (the `StreamDone` dance, so the box stays
    /// flush at the bottom as the streaming strip clears). The shape shared by
    /// the Esc interrupt ([`App::interrupt_turn`]) and a backend
    /// `StreamEvent::Error` ([`App::fail_stream`]); the caller guarantees the
    /// conversation view.
    ///
    /// `notice` is `None` for a `!` shell interrupt, whose `⎿ Interrupted by
    /// user` cell (its one `tools` entry) already says it — committing a second
    /// `Conversation interrupted` line would be redundant (`docs/input/interrupt.md`,
    /// req 2). A backend error always passes `Some` (the error text is its
    /// terminal notice).
    ///
    /// [`App::interrupt_turn`]: alter_zero::app::App::interrupt_turn
    /// [`App::fail_stream`]: alter_zero::app::App::fail_stream
    pub(crate) fn commit_turn_failure(
        &mut self,
        partial: Option<String>,
        tools: &[ToolCall],
        agents: Option<AgentGroup>,
        notice: Option<&str>,
    ) {
        // The caller guarantees the conversation view, but a backend error can
        // still land while a framed view's flow covers the screen — the
        // remains are recorded in history either way, and the flow-exit
        // rebuild regenerates them (`docs/architecture/view-flow.md`).
        if !self.commits_allowed() {
            return;
        }
        let width = self.term.screen().width;
        let height = self.live_region_height();
        self.term.set_view_height(height);
        if let Some(partial) = partial {
            self.term.insert_before(self.render.finish(&partial, width));
            self.term.insert_before(vec![Line::default()]);
        }
        // Every call the death resolved — the running one and each `⎿
        // Waiting…` sibling behind it, plus any MCP cells a run was holding —
        // in the batch's order (`docs/input/interrupt.md`, `docs/extensions/mcp.md`). Read
        // back off the history by count: the notice is already recorded
        // behind them, so the history no longer ends at a cell. The viewport
        // was reseated just above.
        let lines = ui::resolved_tools_commit_lines(
            &self.app.history,
            tools.len(),
            width,
            self.app.path_display(),
            self.app.settings().verbose,
        );
        if !lines.is_empty() {
            self.term.insert_before(lines);
            self.term.insert_before(vec![Line::default()]);
        }
        // The agent group the death resolved (its members marked interrupted) —
        // the red tree cell, before the notice (docs/agents/agent-tool.md).
        if let Some(group) = agents {
            self.term
                .insert_before(ui::agent_group_lines(&group, width));
            self.term.insert_before(vec![Line::default()]);
        }
        if let Some(notice) = notice {
            self.term
                .insert_before(ui::message_lines(Role::Error, notice, width));
            self.term.insert_before(vec![Line::default()]);
        }
    }

    /// Record a turn's receipt — the dim `Hatched for 12s · …` summary — and
    /// commit it under a blank spacer: the last thing a turn adds, whether it
    /// finished (`StreamDone`) or was interrupted under its notice
    /// (`docs/input/interrupt.md`). The caller settles the turn's held background
    /// completions first, so they land above it (`docs/tools/background.md`).
    pub(crate) fn commit_turn_summary(&mut self, summary: TurnSummary) {
        if self.commits_allowed() {
            let width = self.term.screen().width;
            self.term.insert_before(ui::summary_lines(&summary, width));
            self.term.insert_before(vec![Line::default()]);
        }
        self.app.record_turn_summary(summary);
    }
}
