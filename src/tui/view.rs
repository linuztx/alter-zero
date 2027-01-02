//! Painting: the inline live region, the alternate-screen overlays, and the
//! repaints that rebuild the conversation from source.
//!
//! Two pure decisions from `ui` drive everything here, and this module is only
//! their boundary half:
//!
//! - **How tall the region is.** [`Session::live_region_height`] asks the same
//!   question the next draw will, which is why a post-stream commit can reseat
//!   the viewport *before* flushing (invariant 3 — otherwise the box rises off
//!   the bottom and leaves blank rows beneath it).
//! - **When the screen rebuilds.** A full rebuild (`InlineViewport::reflow`)
//!   purges the terminal's scrollback and repaints the whole conversation
//!   from history — every resize, `/clear`, and history rewind takes it. An
//!   ordinary overlay return does **not**: everything that committed while
//!   the overlay covered the screen sits in the viewport's pending queue, so
//!   one ordinary draw flushes it above the live region and the terminal's
//!   own scrollback survives untouched ([`Session::overlay_return_repaint`]).
//!   Only a resize that landed under the overlay forces the purge (the
//!   emulator reflowed the main screen underneath, and the queued lines were
//!   rendered at the stale width).
//!
//! A repaint must not lose the in-flight partial reply — it lives in the
//! streaming buffer, not `history` — so the rebuild writes its finished rows
//! under the history, in the same frame (`ui::repaint_screen`,
//! `docs/architecture/flicker.md`). Nor may it reserve rows for a picture it
//! can no longer draw: the purge drops every encoded picture with the
//! scrollback, so each rebuild first looks again for the pictures' files
//! ([`recheck_pictures`]).
//!
//! The clock injections live here too ([`Session::update_status_times`]): time
//! is impure, so the pure `App`/`ui` only ever see already-computed durations.
//! So does the re-arm after each paint: the next frame is booked for when the
//! screen next changes with the clock alone, and none while nothing on it
//! moves (`docs/performance/idle-cpu.md`).

use std::io;
use std::time::Instant;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::text::Line;

use alter_zero::app::{App, DebugPage, HistoryItem, View};
use alter_zero::images;
use alter_zero::paste;
use alter_zero::term::InlineViewport;
use alter_zero::ui;

use super::Session;
use super::resume::PreviewPage;

/// How often an open `/login` device page redraws — the granularity of the
/// `mm:ss` countdown that is its only moving part. See `docs/providers/copilot.md`.
const DEVICE_TICK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// Upper bound on the rows a purge rebuild (`/clear`, resize, a history
/// rewind) re-renders into scrollback. A purge drops the terminal's own
/// scrollback, so the whole conversation is rebuilt from history — capped here
/// so a pathologically long conversation can't turn one resize into an
/// unbounded write. codex bounds its resize reflow the same way (per-terminal
/// 1k–10k rows); 10k is effectively "everything" for any real conversation.
pub(crate) const RESIZE_REFLOW_MAX_ROWS: usize = 10_000;

impl Session<'_> {
    /// The live region's height for the current state and screen size — exactly
    /// what the next [`Session::draw_conversation`] will use. Shared so a
    /// post-stream commit can reserve that same idle height before flushing the
    /// final lines (see `InlineViewport::set_view_height`).
    pub(crate) fn live_region_height(&self) -> u16 {
        live_region_height(&self.app, self.term.screen())
    }

    /// Write the live status's times onto `App` before a draw: how long the turn
    /// has run (whole seconds for display; sub-second for the shimmer phase) and
    /// the current thinking-phase duration (`Some` while thinking). Time is
    /// impure, so this is the boundary's job — the pure `App`/`ui` only ever see
    /// the already-computed values. No-op when no turn is in flight.
    pub(crate) fn update_status_times(&mut self) {
        let elapsed = self
            .clocks
            .turn_start
            .map_or(std::time::Duration::ZERO, |start| start.elapsed());
        let thinking = self.clocks.thinking_start.map(|start| start.elapsed());
        self.app.set_status_times(elapsed, thinking);
        // The current running command's own elapsed (None when none is
        // running): the `(Ns)` its cell displays (docs/tools/tool-streaming.md) and,
        // masked, the delayed Ctrl+B hint's gate (docs/tools/background.md).
        self.app
            .set_command_elapsed(self.clocks.command_start.map(|start| start.elapsed()));
        // How long the background summary has been written for — the row
        // under the status line (docs/context/background-compaction.md).
        self.app.set_compaction_elapsed(self.compaction_elapsed());
        // …and a recap, whose row wears a clock of its own
        // (docs/slash-commands/recap.md).
        self.update_recap_clock();
        // How long a `/cd`'s directory has been looked at, for the row that
        // says so (docs/sessions/cd.md).
        if let Some(elapsed) = self.cd_elapsed() {
            self.app.set_cd_elapsed(elapsed);
        }
        // …and `/worktree`'s repository read, for the page that waits for it
        // (docs/sessions/worktree.md).
        if let Some(since) = self.worktree_read_since() {
            self.app.set_worktree_elapsed(since.elapsed());
        }
        // The animation phase for the live region's pulsing bullets — a phase,
        // not a measurement: nothing displays it (docs/rendering/tool-pulse.md).
        let now = self.clocks.loop_start.elapsed();
        self.app.set_pulse(now);
        // …which starts over, lit, for a cell this frame opens.
        self.blink.settle(&mut self.app);
        self.update_mascot_clock();
        // The open collapsed group's `⎿` row steps through its calls on
        // the same clock, each value held long enough to read
        // (docs/tools/tool-groups.md *The hint row*).
        self.app.advance_group_hint(now);
        // The `/usage` page's countdowns run on the wall clock
        // (docs/slash-commands/usage.md).
        if self.app.usage_page.is_some() {
            self.app.set_usage_now(super::host::unix_secs_signed());
        }
        // …and so does the `/model` page's `updated 2h ago`
        // (docs/llm/model-cache.md).
        if self.app.model_picker.is_some() {
            self.app
                .set_model_picker_now(super::host::unix_secs_signed());
        }
        // How long a `/login` device code has left, when one is on screen
        // (docs/providers/copilot.md).
        if self.app.device_login_active() {
            let now = Instant::now();
            self.app.set_device_remaining(
                self.device_expires
                    .map(|at| at.saturating_duration_since(now)),
            );
        }
    }

    /// Schedule the redraw for a just-handled key. A plain typed character that
    /// lands in a `PasteBurst` asks for a *relaxed* frame a beat out instead of
    /// an immediate one; every other key (and the first characters of a run)
    /// paints at once — an **input frame**, which is not held to the 120 fps
    /// floor a streaming reply's frames keep, nor to one of its own
    /// (`docs/performance/input-latency.md`). The scheduler keeps the soonest pending
    /// deadline, and that 120 fps floor, not the burst branch, is what
    /// coalesces a paste run's relaxed frames into a few paints (see
    /// `alter_zero::paste`).
    pub(crate) fn schedule_for_key(&mut self, key: &KeyEvent) {
        let plain_char =
            matches!(key.code, KeyCode::Char(_)) && !key.modifiers.contains(KeyModifiers::CONTROL);
        if !plain_char {
            self.burst.reset(); // a navigation/submit key ends any burst
        }
        if plain_char && self.burst.note_char(std::time::Instant::now()) {
            self.frame.schedule_frame_in(paste::BURST_CHAR_INTERVAL);
        } else {
            self.frame.schedule_input_frame();
        }
    }

    /// The framed-view rows that must be **flowed** into scrollback for the
    /// current state — a screen-tall `/mcp`/`/hooks` page's top —
    /// or `None` when nothing flows (`ui::view_flow`, `docs/architecture/view-flow.md`).
    /// Capped like every purge-rebuild write.
    pub(crate) fn current_view_flow(&self) -> Option<ui::ViewFlow> {
        let screen = self.term.screen();
        ui::view_flow(
            &self.app,
            screen.width,
            screen.height,
            RESIZE_REFLOW_MAX_ROWS,
        )
    }

    /// Whether the flow committed to scrollback no longer matches the current
    /// state — the page navigated, the search narrowed, the menu closed, a
    /// modal covered it — so this draw tick must purge-rebuild instead of
    /// painting in place: the rebuild re-establishes the current flow, or
    /// clears it and returns the composer (`docs/architecture/view-flow.md`). Cheap when
    /// no framed view is open and nothing is flowed (both sides `None`).
    pub(crate) fn view_flow_stale(&self) -> bool {
        let screen = self.term.screen();
        ui::view_flow_signature(
            &self.app,
            screen.width,
            screen.height,
            RESIZE_REFLOW_MAX_ROWS,
        ) != self.flowed_view
    }

    /// Whether this draw tick must purge-rebuild the conversation instead of
    /// painting the live region in place — the boundary read behind the pure
    /// `ui::modal_needs_rebuild`: the just-closed prompt's noted one-way move,
    /// or the still-open prompt about to seat short of the screen bottom it was
    /// painted flush against (a batch's back-to-back prompts of different
    /// heights — see the draw tick's rebuild arm and `docs/tools/permissions.md`).
    pub(crate) fn modal_rebuild_due(&self) -> bool {
        ui::modal_needs_rebuild(
            ui::region_is_modal(&self.app),
            self.term.modal_scrolled(),
            self.term.painted_bottom(),
            self.term.view_top(),
            self.term.pending_rows(),
            self.live_region_height(),
            self.term.screen().height,
        )
    }

    /// The strip's streaming preview: **the rows scrollback does not hold
    /// yet** — the uncommitted tail of the render, which is the reply's last
    /// row for settled prose, every wrapped row of a withheld source line, the
    /// whole forming table, and nothing at all once every row that says
    /// something is committed (`docs/architecture/slow-stream.md`) — capped to
    /// `ui::stream_preview_max_rows` so a tall tail tail-follows on a small
    /// screen, and computed cheaply by `ui::StreamRender::preview`; `None`
    /// when idle or while a tool runs (the tool's own header previews
    /// instead).
    /// Called before every conversation-view draw so the status animation never
    /// pays to re-render the whole reply, and **injects the row count into
    /// `App`** (`App::set_stream_preview_rows`) so `ui::preview_rows` — and with
    /// it [`Session::live_region_height`], the strip layout, and the cursor seat
    /// — reserve exactly the rows the strip draws. See `docs/rendering/markdown.md`,
    /// `docs/rendering/table-streaming.md`.
    ///
    /// **Whose reply** is the view's question, not the loop's: with an agent
    /// session view open the screen shows that agent's conversation, so the
    /// frontier comes from its buffer through `agent_render` — the very
    /// render `Session::commit_agent_view_event` commits with, which is what
    /// makes `committed ++ preview` the reply there too. Previewing the main
    /// buffer instead (or, as before, not at all) left a subagent's forming
    /// table on screen nowhere: withheld by the commit, one row of it in the
    /// strip (`docs/agents/agent-view-streaming.md`).
    fn stream_preview_lines(&mut self) -> Option<Vec<Line<'static>>> {
        let screen = self.term.screen();
        let max_rows = ui::stream_preview_max_rows(&self.app, screen.width, screen.height);
        let preview = self.app.preview_text().and_then(|text| {
            let (idle, render) = match self.app.viewed_agent() {
                Some(run) => (run.tool_queue.is_empty(), &mut self.agent_render),
                None => (self.app.current_tool().is_none(), &mut self.render),
            };
            idle.then(|| render.preview(text, screen.width, max_rows))
        });
        self.app.set_stream_preview_rows(
            preview
                .as_ref()
                .map_or(1, |p| u16::try_from(p.len()).unwrap_or(u16::MAX)),
        );
        preview
    }

    /// Render the live region at its current grown height and place the cursor.
    /// The composer keeps its cursor even while a reply streams (codex-style —
    /// typing mid-turn edits the draft, Enter queues it); only the overlays hide
    /// it (`enter_overlay`).
    ///
    /// A permission prompt needs no branch of its own: the height is its
    /// `ui::permission_height` and `render_live` paints it in the composer's
    /// place, so the region simply grows to the prompt like any other view — the
    /// chat above it scrolling into real scrollback (`InlineViewport` notes that
    /// one-way move for the close's purge rebuild; `docs/tools/permissions.md`).
    pub(crate) fn draw_conversation(&mut self) -> io::Result<()> {
        // One frame: the height, the paint and the cursor seat each ask what
        // the strip's live cells are, and share one build of them
        // (`ui::frame`, `docs/performance/input-latency.md`).
        ui::frame(|| {
            // Compute the strip preview cheaply once per frame (O(one line); a
            // forming table re-renders just its own block), so the status
            // animation never re-renders the whole reply — and inject its row
            // count so the layout reserves it. See `docs/rendering/markdown.md`,
            // `docs/rendering/table-streaming.md`.
            let preview = self.stream_preview_lines();
            // What settled since the last frame may have shrunk the strip by
            // more than it commits: the rows between are held for a moment,
            // so the composer stays where it is
            // (docs/architecture/slow-stream.md).
            let screen = self.term.screen();
            self.strip_floor.settle(
                &mut self.app,
                screen.width,
                screen.height,
                self.term.pending_rows(),
            );
            let height = self.live_region_height();
            self.pose_banner();
            let app = &self.app;
            // `term` places the cursor from the final (content-anchored)
            // viewport via `ui::cursor_position`, which mirrors render_live's
            // layout exactly.
            self.term.draw(
                height,
                |area, buf| ui::render_live_with_preview(area, buf, app, preview.as_deref()),
                app,
            )
        })
    }

    /// Hand the viewport the banner's pose for the frame about to be drawn —
    /// or let the banner go (`docs/screen/mascot-animation.md`).
    ///
    /// While the conversation is empty the banner is still **anchored**
    /// above the live region, repaintable in place: this frame shows it as
    /// `ui::banner_frame_lines` says — the mascot mid-blink, or standing
    /// still, which repaints nothing. The moment a cell is recorded (or a
    /// turn is in flight to record one) the banner is released instead: the
    /// viewport puts it back to the rows it was committed as, in the same
    /// frame that writes the first cell under it, and from then on it is
    /// scrollback. A viewport with no anchor — a resumed conversation, a
    /// banner scrolled off a short terminal — has nothing to pose.
    fn pose_banner(&mut self) {
        if !self.term.has_anchor() {
            return;
        }
        let width = self.term.screen().width;
        if !self.app.banner_is_live() {
            self.term.release_anchor();
        } else if self.app.mascot_animates() && ui::banner_shows_art(&self.app, width) {
            self.term
                .pose_anchor(ui::banner_frame_lines(&self.app, width));
        } else {
            // Nothing of it moves — the animation is off, or the terminal
            // too narrow for the art: the banner stands as it was
            // committed, and no frame builds its rows to learn that.
            self.term.still_anchor();
        }
    }

    /// Write the mascot's animation clock onto `App`: time since the banner
    /// first reached the screen (`docs/screen/mascot-animation.md`).
    fn update_mascot_clock(&mut self) {
        self.app.set_mascot_clock(
            self.clocks
                .banner_start
                .map_or(std::time::Duration::ZERO, |start| start.elapsed()),
        );
    }

    /// A frame **only the banner's mascot asked for**
    /// (`docs/screen/mascot-animation.md` *A frame of its own*): its clock, its
    /// pose, the cells of the banner that differ — and nothing else. No
    /// other clock is read and the live region is not rendered, since
    /// nothing in it can have changed: whatever else moves by itself asks
    /// for its own frames, and this one would not be the banner's alone.
    fn draw_banner_frame(&mut self) -> io::Result<()> {
        self.update_mascot_clock();
        self.pose_banner();
        self.term.draw_anchor(&self.app)?;
        self.schedule_mascot_frame();
        Ok(())
    }

    /// Ask for the frame the mascot's next pose is due at, when one is
    /// moving on screen. The banner keeps no chain at all: it stands still
    /// for seconds at a time, so each frame asks when its pose next changes
    /// and one frame is scheduled for exactly then — a blink costs four,
    /// and an idle session sleeps between them (`docs/screen/mascot-animation.md`).
    ///
    /// That frame is asked for **on the banner's account**
    /// ([`draw_banner_frame`](Self::draw_banner_frame)) unless the `/mascot`
    /// picker is open: its preview moves inside the live region, which only
    /// a whole frame repaints.
    fn schedule_mascot_frame(&self) {
        let Some(wait) = self.mascot_frame_due() else {
            return;
        };
        if self.app.highlighted_mascot().is_some() {
            self.frame.schedule_frame_in(wait);
        } else {
            self.frame.schedule_banner_frame_in(wait);
        }
    }

    /// How long until the mascot's next animation frame is due, or `None`
    /// when no mascot is moving on screen — asked after every draw
    /// (`docs/screen/mascot-animation.md`). The banner counts only while the
    /// viewport still holds it anchored (so: on screen, over an empty
    /// conversation) and the terminal is wide enough to draw its art.
    fn mascot_frame_due(&self) -> Option<std::time::Duration> {
        let width = self.term.screen().width;
        let banner = self.term.has_anchor() && ui::banner_shows_art(&self.app, width);
        self.app.mascot_frame_in(banner)
    }

    /// Start the mascot's animation over, so the banner about to be shown
    /// **greets** — the sweep of light, the mascot's own move, a blink
    /// (`docs/screen/mascot-animation.md`). `/clear` calls it: its fresh
    /// banner is the same session's. A rebuild that only redraws the banner
    /// already there — a resize, a rewind to an empty conversation — never
    /// does, so a dragged window edge does not greet on every step.
    pub(crate) fn greet_from_banner(&mut self) {
        self.start_banner(false);
    }

    /// Start the mascot's animation over, so the banner about to be shown
    /// makes its mascot's **entrance** and then greets
    /// (`docs/screen/mascot-animation.md` *The entrance*): the crest
    /// hatching, the gem spinning in out of a spark. The banners that open
    /// a session call it — the first frame, a worktree switch's first
    /// frame, and a `/mascot` choice, whose mascot arrives.
    pub(crate) fn enter_from_banner(&mut self) {
        self.start_banner(true);
    }

    /// Take the epoch of the mascot's animation clock now, and tell `App`
    /// whether the banner it counts from makes an entrance.
    fn start_banner(&mut self, entrance: bool) {
        self.clocks.banner_start = Some(std::time::Instant::now());
        self.app.set_mascot_entrance(entrance);
    }

    /// Render the full-screen tool-output overlay. Resolves the ←/→ steps
    /// (and the scrolls pressed behind them) waiting against the transcript as built and clamps the scroll to the
    /// current screen (so the last line can reach the bottom but not scroll
    /// past it), then paints the view onto the alternate screen — the header
    /// of the cell the window opens inside pinned over its top
    /// (`docs/rendering/transcript-navigation.md`).
    pub(crate) fn draw_tool_view(&mut self) -> io::Result<()> {
        let screen = self.term.screen();
        // An agent session view's Ctrl+O shows the *viewed agent's* transcript —
        // a fresh, bounded build (docs/agents/agent-tool.md); the main cache below is
        // untouched, so the ordinary open stays warm.
        if let Some(page) = ui::agent_transcript(&self.app, screen.width) {
            let max = ui::tool_view_max_scroll_for(page.lines.len(), screen.height);
            if !self.app.tool_moves.is_empty() {
                let starts: Vec<usize> = page.entries.iter().map(|entry| entry.start).collect();
                self.app.resolve_tool_moves(&starts, max);
            }
            self.app.settle_tool_scroll(max);
            let app = &self.app;
            return self
                .term
                .draw_overlay(|area, buf| ui::render_tool_view(area, buf, app, &page));
        }
        // A backtrack preview open/step requested a scroll to its highlighted
        // message (docs/input/backtrack.md): apply the pure decision once — consumed,
        // so it never fights the user's own scrolling — before the normal clamp.
        if self.app.take_backtrack_scroll() {
            let selection = self.transcript.selection(&self.app, screen.width);
            if let Some(scroll) =
                ui::backtrack_scroll_for(selection, self.app.tool_scroll, screen.height)
            {
                self.app.apply_backtrack_scroll(scroll);
            }
        }
        // Build the transcript at most once here (the cache skips even that
        // while the user only scrolls): the same cached lines feed the clamp and
        // the render, so a scroll keypress no longer re-highlights all of
        // history (twice).
        let max = ui::tool_view_max_scroll_for(
            self.transcript.line_count(&self.app, screen.width),
            screen.height,
        );
        // A ←/→ press lands against the transcript as built — its width, its
        // wrapping — before the settle clamps it; the same cached build. The
        // moves a frame received replay in the order they came.
        if !self.app.tool_moves.is_empty() {
            let starts: Vec<usize> = self
                .transcript
                .entries(&self.app, screen.width)
                .iter()
                .map(|entry| entry.start)
                .collect();
            self.app.resolve_tool_moves(&starts, max);
        }
        self.app.settle_tool_scroll(max);
        let app = &self.app;
        let transcript = &mut self.transcript;
        self.term
            .draw_overlay(|area, buf| transcript.render(area, buf, app))
    }

    /// Render the full-screen `/resume` session picker onto the alternate screen
    /// (the transcript overlay's twin). The app learns how many sessions a
    /// page is at this height. Under its transcript preview, the
    /// held transcript is followed first — let go once the preview closed,
    /// asked for again at a new width — then a pending ←/→ step lands and
    /// the window settles against it as built, the Ctrl+O pager's order.
    /// See `docs/sessions/resume.md`.
    pub(crate) fn draw_resume_picker(&mut self) -> io::Result<()> {
        self.follow_resume_preview();
        let screen = self.term.screen();
        self.app.set_resume_page(ui::resume_page(&self.app, screen));
        if let Some(page) = self.resume_preview.as_ref().and_then(PreviewPage::page) {
            let max = ui::resume_preview_max_scroll(page.len(), screen.height);
            let stepping = self
                .app
                .resume_picker
                .as_ref()
                .and_then(|picker| picker.preview.as_ref())
                .is_some_and(|preview| !preview.moves.is_empty());
            let starts = if stepping {
                page.entry_starts()
            } else {
                Vec::new()
            };
            self.app.resolve_resume_preview_moves(&starts, max);
            self.app.settle_resume_preview_scroll(max);
        }
        let app = &self.app;
        let page = self.resume_preview.as_ref().and_then(PreviewPage::page);
        self.term
            .draw_overlay(|area, buf| ui::render_resume_picker(area, buf, app, page))
    }

    /// Render the Ctrl+D context-debug view onto the alternate screen — the
    /// transcript pager's raw-context sibling: resolve a pending ←/→ step and
    /// settle the scroll against the current screen, then paint. The page
    /// comes from the loop-owned [`ui::ContextCache`] — the view redraws every
    /// animation frame while a turn runs, and rebuilding the O(conversation)
    /// derivation per frame starved the scroll keys on a big context (the
    /// "Ctrl+D freezes" bug) — so the clamp, the step and the render share
    /// one build. See `docs/context/context.md`.
    pub(crate) fn draw_context_view(&mut self) -> io::Result<()> {
        // Tab's other page is a different body under the same chrome, and it
        // is built fresh from the backend rather than served from the cache
        // (`docs/tools/permissions.md`).
        if self.app.debug_page == DebugPage::Classifier {
            return self.draw_classifier_page();
        }
        let screen = self.term.screen();
        let body = self.context.body(&self.app, screen.width);
        let max = ui::tool_view_max_scroll_for(body.len(), screen.height);
        // A ←/→ press lands against the page as built — its width, its
        // wrapping — before the settle clamps it.
        self.app.resolve_debug_moves(&body.headers, max);
        self.app.settle_debug_scroll(max);
        let app = &self.app;
        self.term
            .draw_overlay(|area, buf| ui::render_context_view(area, buf, app, body))
    }

    /// Render the Ctrl+D view's **classifier page** (Tab) onto the alternate
    /// screen — the same chrome, a different body (`docs/tools/permissions.md`).
    ///
    /// The block is pulled from the **backend** per draw rather than cached:
    /// it grows as the turn runs (every tool call appends a line) and rolls
    /// its windows as the conversation goes on, so a page left open must show
    /// the log as it lands. With no turn to add to it, it is derived from the
    /// conversation as the next one's will be, so a resumed session's page
    /// says what its first verdict would be told. Cheap by construction — the
    /// block is bounded by `classifier::context`'s caps, which is why this
    /// needs no `ContextCache` sibling.
    fn draw_classifier_page(&mut self) -> io::Result<()> {
        // Whose review log? An open agent session view debugs the **viewed
        // agent's** run, so its classifier page must show that agent's own
        // context — its launch prompt and its own calls, the block its own
        // verdicts were actually reviewed against. The lead's log describes
        // decisions nobody on that screen made. (The other Ctrl+D page has
        // always swapped this way — `ui::context_lines`' first branch keys on
        // `viewed_agent` — this one simply never did.) An agent the registry
        // no longer holds yields `None`, which renders as the page's empty
        // placeholder rather than silently falling back to the lead.
        // See `docs/tools/permissions.md` / `docs/agents/agent-tool.md`.
        if self.inflight.is_none() {
            self.derive_classifier_log();
        }
        let context = match self.app.agent_view.as_deref() {
            Some(id) => self.agent_registry.classifier_context(id),
            None => self.models.backend().classifier_context(),
        };
        self.app.set_classifier_context(context);
        let screen = self.term.screen();
        let body = ui::classifier_body(&self.app, screen.width);
        let max = ui::tool_view_max_scroll_for(body.len(), screen.height);
        self.app.resolve_debug_moves(&body.headers, max);
        self.app.settle_classifier_scroll(max);
        let app = &self.app;
        self.term
            .draw_overlay(|area, buf| ui::render_context_view(area, buf, app, &body))
    }

    /// Paint whichever view is current — the draw tick's whole body.
    pub(crate) fn draw_active_view(&mut self) -> io::Result<()> {
        match self.app.view {
            // The modal (permission-prompt) region needs a purge rebuild
            // instead of an in-place paint — two cases, one pure decision
            // (`ui::modal_needs_rebuild`, `docs/tools/permissions.md`). The prompt
            // just CLOSED after the screen moved one-way under it — its own
            // growth scrolled chat into scrollback (the ordinary case), a commit
            // beneath it scrolled, or a rebuild reseated it (a mid-prompt
            // resize's purge, an overlay return whose prompt opened
            // underneath): the plain collapse cannot refill what moved. Or the
            // prompt is still OPEN and this frame would SHRINK the region seated
            // at the screen bottom — a batch's back-to-back prompts of different
            // heights (the tall body-capped one answered, a short one opening as
            // the resolved cell commits out of the live region), which used to
            // strand the open prompt above a band of blank rows until it was
            // answered. Purge-rebuild instead: region flush at the bottom,
            // scrollback rebuilt from history, nothing lost or doubled — and a
            // rebuild under a still-open prompt re-arms the note
            // (`InlineViewport::reflow`), so its eventual close still purges.
            // (An open agent session view rebuilds itself —
            // `repaint_active_view` routes there.) See
            // `InlineViewport::take_modal_scrolled` and `docs/tools/permissions.md`.
            // …or a framed view's FLOW went stale — its page navigated, its
            // menu closed, a modal covered it, or a page that must flow has
            // no flow committed yet: the same purge rebuild re-establishes
            // the current flow, or clears it and returns the composer
            // (`docs/architecture/view-flow.md`; the flow check runs first so a prompt
            // opening over a flowed menu cleans the flow in the very rebuild
            // that seats the prompt).
            // …or the rows the last rebuild left for later can't be written
            // any more (docs/architecture/scrollback-refill.md).
            View::Conversation => {
                // The two checks and the paint are one frame: each reads the
                // strip's live cells, and they share one build of them
                // (`ui::frame`, `docs/performance/input-latency.md`). The rebuild is a
                // frame of its own — it looks for the pictures' files again
                // first, which can change what a cell reserves.
                let painted = ui::frame(|| {
                    if self.view_flow_stale() || self.modal_rebuild_due() || self.refill_overtaken()
                    {
                        return Ok(false);
                    }
                    self.draw_conversation().map(|()| true)
                })?;
                if painted {
                    return Ok(());
                }
                let _ = self.term.take_modal_scrolled();
                self.repaint_active_view()
            }
            View::ToolOutput => self.draw_tool_view(),
            View::ResumePicker => self.draw_resume_picker(),
            View::DiffReview => self.draw_diff_review(),
            View::ContextDebug => self.draw_context_view(),
        }
    }

    /// Rebuild whatever the inline screen is showing — the **agent session
    /// view** when one is open (a purge rebuild of the agent's transcript),
    /// else the main conversation. The shared resize / rewind repaint
    /// (`docs/agents/agent-tool.md`).
    pub(crate) fn repaint_active_view(&mut self) -> io::Result<()> {
        if self.app.agent_view.is_some() {
            self.repaint_agent_view()
        } else {
            self.repaint_conversation()
        }
    }

    /// Catch the inline screen up when an alternate-screen overlay closes.
    ///
    /// Everything that committed while the overlay was up — streamed rows,
    /// tool cells, thought cells, queued user bubbles, the turn's summary —
    /// sits in the viewport's pending queue (`InlineViewport::insert_before`
    /// only queues, and nothing flushes onto the alternate screen), so the
    /// ordinary [`Session::draw_conversation`] flushes it above the live
    /// region and repaints the box, exactly as if the overlay had never been
    /// up: the terminal's own scrollback survives, and nothing is lost or
    /// doubled. The retired history-window rebuild could re-emit at most one
    /// screenful, which silently dropped the rest of an overlay-covered turn
    /// from the terminal — the scrollback-hole bug.
    ///
    /// Two cases still need the full purge rebuild: a **resize landed under
    /// the overlay** (the emulator reflowed the main screen and the queued
    /// lines were rendered at the stale width — `overlay_resized`, consumed
    /// here so only this return purges), and an open **agent session view**,
    /// which always rebuilds from its own transcript (`docs/agents/agent-tool.md`;
    /// its purge drops the queue, whose lines its history regenerates).
    pub(crate) fn overlay_return_repaint(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.overlay_resized) || self.app.agent_view.is_some() {
            self.repaint_active_view()
        } else {
            self.draw_conversation()
        }
    }

    /// Rebuild the inline conversation from `App`'s retained history,
    /// re-wrapped to the current width — scrollback purge, tail and live
    /// region in one synchronized frame (`InlineViewport::reflow`). Used
    /// after a resize, on `/clear`, and by every history rewind (a backtrack,
    /// a `/resume` load, an interrupt-undo); an ordinary overlay return
    /// instead just flushes its queued commits
    /// ([`Session::overlay_return_repaint`]).
    ///
    /// The purge drops the terminal's scrollback, so the **whole** history is
    /// repainted (bounded by [`RESIZE_REFLOW_MAX_ROWS`]) — otherwise older
    /// turns would be lost from the purged scrollback — and the finished rows
    /// of a reply in flight with it, from `App`'s streaming buffer. The
    /// screen's rows are rendered here and go out in the rebuild's frame; the
    /// ones above them are rendered by the worker and written between the
    /// frames after it (`ui::repaint_screen`, [`super::refill`],
    /// `docs/architecture/scrollback-refill.md`).
    pub(crate) fn repaint_conversation(&mut self) -> io::Result<()> {
        let screen = self.term.screen();
        let verbose = self.app.settings().verbose;
        // Only what has actually reached scrollback: the open collapsed
        // group, or a parallel MCP run still in flight, has cells recorded
        // but held, and the strip is showing them
        // (`docs/tools/tool-groups.md`, `docs/extensions/mcp.md`).
        let held = self.app.tool_group_range().map(|range| range.start);
        let history =
            ui::committed_history(&self.app.history, self.app.tool_queue(), held, verbose);
        recheck_pictures(history);
        let replies = self.transcript.reply_rows(&self.app, screen.width);
        let rebuild = ui::Rebuild {
            history,
            streaming: self.app.streaming_text(),
            width: screen.width,
            max_rows: RESIZE_REFLOW_MAX_ROWS,
            paths: self.app.path_display(),
            verbose,
            replies: replies.as_ref(),
        };
        let (tail, above) =
            ui::repaint_screen(&rebuild, &mut self.render, rows_to_paint(self.term));
        self.reflow_transcript(tail, above)
    }

    /// Rebuild the screen as an **agent session view** (`docs/agents/agent-tool.md`):
    /// purge scrollback + screen (the `/clear` shape — the main conversation
    /// returns the same way), then the banner over the agent's own transcript,
    /// with the live region (the agent's strip + the labelled composer + footer +
    /// roster) painted below in the same synchronized frame. Its reply in
    /// flight goes through `agent_render`, so later chunks append seamlessly.
    ///
    /// The view keeps a cell per call, as Verbose output draws them: its
    /// commits are keyed on the records its own run makes
    /// (`docs/tools/tool-groups.md`).
    pub(crate) fn repaint_agent_view(&mut self) -> io::Result<()> {
        let screen = self.term.screen();
        let Some(run) = self.app.viewed_agent() else {
            return Ok(());
        };
        let history = ui::committed_history(&run.history, &run.tool_queue, None, true);
        recheck_pictures(history);
        let rebuild = ui::Rebuild {
            history,
            streaming: run.streaming.as_deref(),
            width: screen.width,
            max_rows: RESIZE_REFLOW_MAX_ROWS,
            paths: self.app.path_display(),
            verbose: true,
            replies: None,
        };
        let (tail, above) =
            ui::repaint_screen(&rebuild, &mut self.agent_render, rows_to_paint(self.term));
        self.reflow_transcript(tail, above)
    }

    /// The half of a purge rebuild the two views share: `tail` under the
    /// banner, a flowed page's top under that, and the live region at the
    /// bottom, in one synchronized frame. Where rows go `above` the tail that
    /// are still to be rendered, the banner goes over those.
    ///
    /// The caller built `tail` first because it takes the reply's finished
    /// rows, which leaves the strip only the ones after them: measured before
    /// it, the preview held them all, and the region shrank a frame later.
    fn reflow_transcript(
        &mut self,
        tail: Vec<Line<'static>>,
        mut above: Option<ui::ScrollbackRefill>,
    ) -> io::Result<()> {
        let screen = self.term.screen();
        // The rebuild's own frame: the height, the flow and the paint share
        // one build of the strip's live cells (`ui::frame`,
        // `docs/performance/input-latency.md`).
        ui::frame(|| -> io::Result<()> {
            // The preview comes FIRST: it injects the strip's preview row
            // count (`set_stream_preview_rows` — a forming table previews
            // multi-row) that `live_region_height` below must reserve
            // (docs/rendering/table-streaming.md).
            let preview = self.stream_preview_lines();
            // Laid out afresh, the strip has no last frame to keep level with.
            self.strip_floor
                .restart(&mut self.app, screen.width, screen.height);
            let height = self.live_region_height();
            // Re-emit the header banner atop the rebuilt tail — it lives
            // outside `history` and would otherwise be lost (docs/screen/header.md).
            // A rebuild of an empty conversation writes the banner and
            // nothing under it: it stays repaintable where it lands, exactly
            // as at launch (docs/screen/mascot-animation.md).
            // What isn't working is said again under the banner: its cell is
            // no part of `history` either, and the purge took it
            // (docs/screen/warnings.md). The banner then stands still, since
            // only rows right above the region can be repainted.
            self.sync_live_warnings();
            let trouble = ui::warning_lines(&self.app.warnings().said(), screen.width);
            let bare = tail.is_empty() && self.app.banner_is_live() && trouble.is_empty();
            let banner = ui::header_lines(&self.app, screen.width);
            let banner = if trouble.is_empty() {
                banner
            } else {
                ui::banner_tail(banner, trouble)
            };
            let mut tail = match &mut above {
                Some(above) => {
                    above.under(banner);
                    tail
                }
                None => ui::banner_tail(banner, tail),
            };
            // A screen-tall framed view flows its page top into scrollback:
            // the rows ride the tail's very end, so they land directly above
            // the live region — the page reads whole across the seam.
            // Recomputed here, at the one place every purge rebuild goes
            // through, so a resize or a rewind under an open menu re-flows at
            // the new state for free; the stored signature is what the draw
            // tick compares (`docs/architecture/view-flow.md`).
            let flow = self.current_view_flow();
            self.flowed_view = flow.as_ref().map(|flow| flow.signature);
            // …unless a flowed page sits between it and the region.
            let anchor = (bare && flow.is_none()).then(|| tail.clone());
            if let Some(flow) = flow {
                tail.extend(flow.lines);
            }
            let app = &self.app;
            self.term.reflow_screen(
                tail,
                above.is_some(),
                height,
                |area, buf| ui::render_live_with_preview(area, buf, app, preview.as_deref()),
                app,
            )?;
            if let Some(banner) = anchor {
                self.term.anchor_above(banner);
            }
            Ok(())
        })?;
        self.begin_refill(above);
        Ok(())
    }
}

/// How many rows of a purge rebuild are rendered before it paints: two
/// screens', so a conversation no longer than that is written whole, there
/// and then — or all of them, for a terminal whose scrollback can't be
/// written after its screen (`docs/architecture/scrollback-refill.md`).
fn rows_to_paint(term: &InlineViewport) -> usize {
    if term.can_refill_scrollback() {
        2 * usize::from(term.screen().height)
    } else {
        RESIZE_REFLOW_MAX_ROWS
    }
}

/// Look again for the file behind every picture `history` shows, before it is
/// laid out — so a picture whose file is gone reserves no rows
/// (`docs/rendering/images.md`, *A picture whose file is gone*).
///
/// A `read` names its picture's size in its own fact line and a resumed
/// conversation keeps that line, while the file can be long gone — a
/// screenshot the agent saved under `/tmp`, wiped by a reboot, used to come
/// back as a screenful of blank rows. And a paste has no fact line at all,
/// so this is also where a loaded conversation's pastes get their sizes
/// back. One header read per picture ([`super::workers::image_dimensions`]);
/// the decision is [`images::recheck_pictures`]'s.
pub(crate) fn recheck_pictures(history: &[HistoryItem]) {
    images::recheck_pictures(history.iter().flat_map(ui::item_image_paths), |path| {
        super::workers::image_dimensions(std::path::Path::new(path))
    });
}

/// The live region's height for `app` at the current screen size — exactly what
/// the next draw will use.
///
/// A free function (not a [`Session`] method) because the commit paths call it
/// while `app` is already borrowed out of `self`.
fn live_region_height(app: &App, screen: ratatui::layout::Rect) -> u16 {
    // The `AskUserQuestion` modal replaces the whole region — checked first,
    // like its render branch (the modals queue, so at most one is open;
    // docs/tools/ask.md).
    if let Some(height) = ui::ask_height(app, screen.width, screen.height) {
        return height;
    }
    // So does what an MCP server asks (docs/extensions/mcp-elicitation.md).
    if let Some(height) = ui::elicit_height(app, screen.width, screen.height) {
        return height;
    }
    // A pending tool-permission request replaces the whole region — the
    // streaming strip included, since the turn is blocked on the answer. It is
    // modal, so it is checked first (docs/tools/permissions.md).
    if let Some(height) = ui::permission_height(app, screen.width, screen.height) {
        return height;
    }
    // The startup review replaces the composer next — only a modal outranks
    // it, its render branch's order (docs/config/config-review.md).
    if let Some(height) = ui::config_review_height(app, screen.width, screen.height) {
        return height;
    }
    // The open-elsewhere notice next, its render branch's order too
    // (docs/sessions/session-lock.md).
    if let Some(height) = ui::open_elsewhere_height(app, screen.width, screen.height) {
        return height;
    }
    // The inline `/model` picker, `/login` flow, `/settings` menu and ↓
    // background manager each replace the **composer** with their own framed
    // body — never the streaming strip, whose rows they reserve above
    // themselves so opening one mid-turn can't hide the running turn (see
    // docs/llm/llm.md / docs/config/settings.md / docs/tools/background.md); the open one's
    // height stands in for the composer's.
    if let Some(height) = ui::model_picker_height(app, screen.width, screen.height) {
        return height;
    }
    if let Some(height) = ui::key_onboarding_height(app, screen.width, screen.height) {
        return height;
    }
    // The inline `/settings` menu, likewise (docs/config/settings.md).
    if let Some(height) = ui::settings_height(app, screen.width, screen.height) {
        return height;
    }
    // The inline `/mascot` picker, likewise (docs/screen/mascot.md).
    if let Some(height) = ui::mascot_picker_height(app, screen.width, screen.height) {
        return height;
    }
    // The inline `/spinner` picker, likewise (docs/screen/spinner.md).
    if let Some(height) = ui::spinner_picker_height(app, screen.width, screen.height) {
        return height;
    }
    // The inline `/theme` picker, likewise (docs/rendering/theme.md).
    if let Some(height) = ui::theme_picker_height(app, screen.width, screen.height) {
        return height;
    }
    // The inline `/skills` menu, likewise (docs/extensions/skills.md).
    if let Some(height) = ui::skills_menu_height(app, screen.width, screen.height) {
        return height;
    }
    // The read-only `/hooks` menu, likewise (docs/extensions/hooks-menu.md).
    if let Some(height) = ui::hooks_menu_height(app, screen.width, screen.height) {
        return height;
    }
    // The `/secrets` page, likewise (docs/slash-commands/secrets.md).
    if let Some(height) = ui::secrets_picker_height(app, screen.width, screen.height) {
        return height;
    }
    // The read-only `/donate` page, likewise (docs/slash-commands/donate.md).
    if let Some(height) = ui::donate_picker_height(app, screen.width, screen.height) {
        return height;
    }
    // The read-only `/sponsor` page, likewise (docs/slash-commands/sponsor.md).
    if let Some(height) = ui::sponsor_page_height(app, screen.width, screen.height) {
        return height;
    }
    // The read-only `/discord` page, likewise (docs/slash-commands/discord.md).
    if let Some(height) = ui::discord_page_height(app, screen.width, screen.height) {
        return height;
    }
    // The read-only `/export` page, likewise (docs/slash-commands/export.md).
    if let Some(height) = ui::export_picker_height(app, screen.width, screen.height) {
        return height;
    }
    // The `/archive` confirmation, likewise (docs/sessions/archive.md).
    if let Some(height) = ui::archive_confirm_height(app, screen.width, screen.height) {
        return height;
    }
    // The `/warnings` page, likewise (docs/screen/warnings.md).
    if let Some(height) = ui::warnings_page_height(app, screen.width, screen.height) {
        return height;
    }
    // The goal editor keeps the composer. Only the two confirmations
    // replace it (docs/slash-commands/goal.md).
    if let Some(height) = ui::goal_confirm_height(app, screen.width, screen.height) {
        return height;
    }
    // The `/worktree` page, likewise (docs/sessions/worktree.md).
    if let Some(height) = ui::worktree_page_height(app, screen.width, screen.height) {
        return height;
    }
    // The `/effort` slider, likewise (docs/slash-commands/effort.md).
    if let Some(height) = ui::effort_picker_height(app, screen.width, screen.height) {
        return height;
    }
    // The read-only `/context` page, likewise (docs/context/context-usage.md).
    if let Some(height) = ui::context_usage_height(app, screen.width, screen.height) {
        return height;
    }
    // The read-only `/usage` page, likewise (docs/slash-commands/usage.md).
    if let Some(height) = ui::usage_page_height(app, screen.width, screen.height) {
        return height;
    }
    // The `/mcp` manager, likewise (docs/extensions/mcp.md).
    if let Some(height) = ui::mcp_menu_height(app, screen.width, screen.height) {
        return height;
    }
    // The `/plugins` page, likewise (docs/extensions/plugins.md).
    if let Some(height) = ui::plugins_menu_height(app, screen.width, screen.height) {
        return height;
    }
    if let Some(height) = ui::background_view_height(app, screen.width, screen.height) {
        return height;
    }
    let band = ui::band_rows(app, screen.width);
    ui::live_height(
        app.composer(),
        screen.width,
        screen.height,
        ui::strip_has_status(app),
        ui::fitted_preview_rows(app, screen.width, screen.height),
        ui::hang_rows(app, screen.width),
        ui::queued_rows(app, screen.width),
        ui::toast_rows(app),
        band,
        ui::footer_rows(app, band),
        ui::agent_list_rows(app),
    )
}

impl Session<'_> {
    /// Ctrl+O: `App::on_key` already flipped the view — sync the overlay. The
    /// transcript cache is deliberately RETAINED across the close
    /// (`docs/rendering/tool-view-performance.md`): its frozen prefix is what makes the
    /// next Ctrl+O instant, and the loop-bottom `transcript.warm` keeps appending
    /// to it as items commit.
    pub(crate) fn toggle_tool_view(&mut self) -> io::Result<()> {
        if self.app.view == View::ToolOutput {
            self.term.enter_overlay()?;
            // Paint the overlay now rather than on the next tick — the
            // freshly-cleared alt screen would show as a black flash for a frame
            // otherwise.
            self.draw_tool_view()
        } else {
            self.term.exit_overlay()?;
            // Catch the inline view up on whatever committed — or was
            // dispatched off the queue — while the overlay was showing: it all
            // sits in the pending queue, and this draw flushes it above the
            // live region, keeping the terminal's own scrollback (invariant 4
            // / Phase 7). A resize under the overlay forces the purge-rebuild
            // every resize gets, and an open agent session view rebuilds
            // itself (docs/agents/agent-tool.md).
            self.overlay_return_repaint()
        }
    }

    /// Ctrl+D: the raw-context view — the same overlay dance as Ctrl+O
    /// (`docs/context/context.md`).
    pub(crate) fn toggle_context_debug(&mut self) -> io::Result<()> {
        if self.app.view == View::ContextDebug {
            self.term.enter_overlay()?;
            self.draw_context_view()
        } else {
            // Return the rendered window's memory with the view: the cache
            // makes redraws cheap while it is up, but kept past the close it
            // is a second full rendered copy of the conversation resident
            // for the rest of the session. The next Ctrl+D rebuilds once.
            self.context.release();
            // …and the classifier page's injected block, which the next open
            // refreshes from the backend anyway.
            self.app.set_classifier_context(None);
            self.term.exit_overlay()?;
            self.overlay_return_repaint()
        }
    }
}

impl Session<'_> {
    /// A coalesced draw tick: refresh the injected times, expire the toast, sweep
    /// the agent roster, paint — then **re-arm** the next frame for what moves
    /// with no event at all ([`ui::animation_frame_in`]): at the status cadence
    /// while a turn's status line is up (codex's status-widget pattern), so the
    /// verb's shimmer sweeps and the timer advances through a tool run or a
    /// thinking pause; else one frame where the region next changes — a
    /// blink's edge, a counter's next second — or none at all. The chain seeds
    /// from the Submit keypress and stops by itself on the first draw with
    /// nothing moving (`docs/performance/idle-cpu.md`).
    pub(crate) fn on_draw_tick(&mut self) -> io::Result<()> {
        // A frame nothing has asked for since the last one began but the
        // banner's mascot is the banner's alone: its cells, and none of the
        // work below (`docs/screen/mascot-animation.md` *A frame of its own*).
        let banner_alone = self.frames.banner_alone(self.frame.asked());
        if banner_alone && self.app.view == View::Conversation {
            return self.draw_banner_frame();
        }
        self.update_status_times();
        // Each background shell's runtime, so the manager's pages tick
        // (docs/tools/background.md).
        self.read_bg_clocks();
        // …and each running agent's, plus the linger sweep (docs/agents/agent-tool.md).
        self.tick_agent_roster();
        self.expire_toast();
        self.tick_speed_pause();
        // Before the paint: a question whose idle clock ran out closes in
        // this very frame (docs/tools/ask.md).
        self.tick_ask_clock();
        // …and an open `/usage` page due its minute refresh starts it, the
        // page keeping its own slow frame (docs/slash-commands/usage.md).
        self.tick_usage_page();
        self.tick_plugins_page();
        self.draw_active_view()?;
        // What the region shows next changes with the clock alone: the status
        // line's animation, a bullet's blink, the roster's counters, the ↓
        // manager's Runtime, the `/model` picker's `updated 2h ago` — each
        // booked for when it next moves, and nothing
        // for a still region: a permission prompt or a finished agent's view
        // left open costs no frames until something happens. None of it
        // re-arms under an alternate-screen overlay, where none of it is on
        // screen and a repaint for no reason costs the user their text
        // selection (`App::wants_animation_frames`,
        // `docs/architecture/overlay-repaint.md`); the chain re-seeds on the
        // first draw after the return (`docs/performance/idle-cpu.md`).
        if let Some(wait) = ui::animation_frame_in(&self.app) {
            self.frame.schedule_frame_in(wait);
        }
        // …and what the roster's own work waits on: a settled row's sweep,
        // a follow-up waiting for its agent (docs/agents/agent-tool.md).
        self.schedule_roster_frames();
        self.schedule_mascot_frame();
        // The `/login` device page keeps its own, much slower chain. Its only
        // moving part is an `mm:ss` countdown, so a frame a second is exactly
        // the rate its content changes at — and every frame costs a cursor
        // Hide plus a re-seat, which at the status chain's thirty a second is
        // what a terminal with a cursor-trail animation renders as a permanent
        // shimmer over the page (`docs/providers/copilot.md`).
        if self.app.device_login_active() {
            self.frame.schedule_frame_in(DEVICE_TICK_INTERVAL);
        }
        Ok(())
    }

    /// Read whether fast mode is paused, so this very frame's footer says so
    /// or stops saying so; while it is, keep a frame pending for the moment
    /// it is over, which no event marks — [`expire_toast`](Self::expire_toast)'s
    /// re-arming. See `docs/llm/fast-mode.md`.
    fn tick_speed_pause(&mut self) {
        let left = self.models.speed_paused_for(std::time::Instant::now());
        self.app.set_speed_paused(left.is_some());
        if let Some(left) = left {
            self.frame.schedule_frame_in(left);
        }
    }

    /// Expire the transient toast when its deadline passes (so this very frame
    /// paints without it); while it still lingers, keep a frame pending for the
    /// eventual clear — a coalesced keystroke frame can consume the one
    /// [`Session::toast`] scheduled, so re-arming here guarantees the clear fires.
    /// See `docs/screen/toast.md`.
    fn expire_toast(&mut self) {
        if let Some(deadline) = self.toast_deadline {
            let now = std::time::Instant::now();
            if now >= deadline {
                self.app.clear_toast();
                self.toast_deadline = None;
            } else {
                self.frame.schedule_frame_in(deadline - now);
            }
        }
    }
}
