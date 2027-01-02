//! The async event loop: a `select!` over every source that can wake the app.
//!
//! Twenty-four sources fan onto one thread — terminal input, coalesced draw
//! ticks, the streamed reply, `@` file-search results, finished Ctrl+V
//! clipboard reads, the git review's workers, the `/login` sign-in worker,
//! `/usage` reads, the `/plugins` page's jobs, `/model` list fetches, the
//! startup capability probe, background-shell events, subagent events, MCP
//! server events, an MCP prompt's text, the background summary's worker, the
//! conversation's title, its recap, the next message's suggestion, the
//! telemetry ping's report, the update check's, the collector's word on the
//! announcements, the rows the render worker has done, and the `/worktree`
//! page's git runs — and two timers, one for the next slice of a scrollback
//! being refilled and one for a recap nobody asked for.
//!
//! **Input and a due frame come first, in that order** (`biased`), and every
//! other source is chosen fairly among the rest ([`next_wake`]'s own
//! unbiased `select!`). A key is what the user is waiting on and a frame is
//! what shows it, and neither can crowd the others out: keys arrive at a
//! person's pace and frames at the scheduler's floor. The reverse was not
//! true. With every branch drawn at random a due frame won one poll in
//! fourteen against a reply channel that always had an event ready, so a fast
//! stream held each keystroke's paint behind a dozen more of its own events
//! (`docs/performance/input-latency.md`). A slice of the scrollback that is
//! due comes between the frame and the rest, for the same two reasons: a
//! stream must not hold it up, and its own pace keeps it out of the way
//! (`docs/architecture/scrollback-refill.md`).
//!
//! Every branch is one call on the [`Session`] that owns both ends of all the
//! channels, then [`Session::after_iteration`] for the loop-bottom bookkeeping.
//! That works — receiver and handler on the same struct — because `select!`
//! scopes its futures: each one it builds borrows a *distinct field*
//! ([`Sources`] names the data channels' fields one by one for that reason),
//! and all of them are dropped before the winning branch's body runs, so that
//! body is free to take `&mut session`. A handler that needs to drain a second
//! channel reads it the same way (`try_recv` returns an owned value, so no
//! borrow outlives the call).
//!
//! **Invariant 1:** the `EventStream` is the sole stdin reader.
//! `InlineViewport::init` already queried the cursor position over stdin,
//! synchronously, before that stream existed — a second reader would steal the
//! reply. Nothing here (and nothing in `workers`) may read stdin. The keys that
//! read took in on the way (typed while it waited) are replayed before the
//! first `select!`, through the same handler.
//!
//! ```text
//! keyboard / resize ──► EventStream ─┐  first
//! frame scheduler ───► draw-tick ────┤  second
//! reply backend ─────► tokio mpsc ───┤
//! file / image / model workers ──────┼─► select! ─► Session::on_* ─► schedule_frame
//! background shells + subagents ─────┘  fairly, among themselves
//!                                    └─ re-arm for when the screen next moves
//!                                       (ui::animation_frame_in: none if still)
//! ```

use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ratatui::crossterm::event::Event;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_stream::StreamExt;

use alter_zero::agents::AgentEvent;
use alter_zero::background::BgEvent;
use alter_zero::llm::mcp::McpEvent;
use alter_zero::prompt_suggestion::SuggestionAnswer;
use alter_zero::recap::RecapAnswer;
use alter_zero::stream::StreamEvent;
use alter_zero::telemetry::Delivery;
use alter_zero::term::InlineViewport;
use alter_zero::thread_title::TitleAnswer;

use super::Session;
use super::actions::Flow;
use super::announcements::AnnouncementEvent;
use super::cd::{Directories, Reached};
use super::diff::DiffResult;
use super::plugins::PluginResult;
use super::resume::{ExcerptResult, PreviewResult};
use super::startup::Startup;
use super::switch::{NextSession, RunFlags};
use super::usage::UsageResult;
use super::workers::{
    CompactionDone, DeviceEvent, FileSearchResult, ModelFetch, ProbeFetch, PromptLoad, Rendered,
};
use super::worktree::WorktreeResult;

/// Run the app to completion.
///
/// `startup` is the CLI's `--continue`/`--resume` directive plus the optional
/// `[PROMPT]`, applied before the first frame (`docs/cli/cli.md`). Returns the
/// active session's id when the run recorded a conversation — the exit hint
/// `main` prints after the terminal is restored — else `None`. `launch_dir`
/// is where the launching shell stands, read before `-C` moved the process:
/// herdr's resume command names the session's directory when it is not that
/// one (`docs/cli/herdr.md`).
///
/// A session that ends for a `/worktree` or `/cd` switch is taken apart and
/// the next one built in the new directory, on the same terminal, with the
/// same stdin reader (`docs/sessions/worktree.md`): everything the directory
/// decides is decided again the way a launch decides it.
pub(crate) async fn run(
    term: &mut InlineViewport,
    startup: Startup,
    launch_dir: Option<&Path>,
) -> io::Result<Option<String>> {
    let flags = RunFlags {
        system_prompt: startup.system_prompt.clone(),
        permission_mode: startup.permission_mode,
    };
    let mut startup = startup;
    let mut carried = None;
    loop {
        let mut session = Session::bootstrap(&mut *term, startup, carried.take(), launch_dir)?;
        let next = match drive(&mut session).await {
            Ok(Some(next)) => next,
            Ok(None) => return Ok(session.shutdown()),
            Err(error) => {
                // A write to a vanished terminal can fail before the reader
                // sees EOF. Stop shell children on either path (phase 197).
                session.shutdown();
                return Err(error);
            }
        };
        let (next_startup, next_carried) = session.hand_over(next, flags.clone());
        startup = next_startup;
        carried = Some(next_carried);
    }
}

/// Run `session`'s loop until it ends: `None` for a quit, or the session a
/// `/worktree` or `/cd` switch asked for.
async fn drive(session: &mut Session<'_>) -> io::Result<Option<NextSession>> {
    // A resize from while the app was starting, before the EventStream was
    // there to hear it: answered as any other.
    if let Some((width, height)) = session.term.unheard_resize() {
        session.on_terminal_event(Event::Resize(width, height))?;
    }
    // Keys typed while `InlineViewport::init`'s startup read waited on the
    // terminal: that read took them in, so they go first — through the same
    // handler, and ahead of anything the EventStream reads (`term::query`).
    for event in session.term.take_typeahead() {
        if session.on_terminal_event(event)? == Flow::Quit {
            return Ok(session.take_next_session());
        }
        session.after_iteration();
    }
    loop {
        let recap_due = session.recap_timer.due();
        let keys_from = session.keys_from();
        let refill_due = session.refill_due();
        // An answer to a `/cd` waits out whatever covers the box it was sent
        // from.
        let cd_can_land = session.app.cd_can_land();
        tokio::select! {
            biased;

            // 1. Terminal input, ahead of everything: a key waits behind
            //    nothing but a `/cd` or a `/worktree` it was typed right
            //    behind, and behind that not for long (docs/sessions/cd.md).
            maybe_read = next_event(&mut session.events), if keys_from.is_none() => {
                // Stdin closing (or `read?` bailing below) can leave the loop
                // with an overlay still up — no exit_overlay runs on these
                // paths, so main's term.restore() leaves the alternate screen
                // itself (term::OVERLAY_ACTIVE, the panic hook's net).
                let Some(read) = maybe_read else { break }; // stdin closed
                if session.on_terminal_event(read?)? == Flow::Quit {
                    break;
                }
            }

            // 2. A coalesced draw tick, ahead of whatever it would show:
            //    refresh the injected times, then paint. The scheduler emits
            //    at most one per frame floor, so painting first costs the
            //    sources below nothing they would notice.
            Some(()) = session.draw_rx.recv() => session.on_draw_tick()?,

            // 3. The next slice of what a rebuilt screen left the scrollback
            //    without (docs/architecture/scrollback-refill.md): by its own
            //    clock, so it costs the sources below no more than a frame
            //    does, and none of them can hold it up.
            () = until(refill_due) => session.refill_scrollback()?,

            // 4. Every other source, fairly among themselves. The branch
            //    always matches, so `select!` can never run out of armed
            //    ones.
            wake = next_wake(Sources {
                reply: &mut session.reply_rx,
                file: &mut session.file_rx,
                image: &mut session.img_rx,
                diff: &mut session.diff_rx,
                excerpt: &mut session.excerpt_rx,
                preview: &mut session.preview_rx,
                device: &mut session.device_rx,
                usage: &mut session.usage_rx,
                plugin: &mut session.plugin_rx,
                model: &mut session.model_rx,
                probe: &mut session.probe_rx,
                probe_pending: session.models.probe_pending(),
                background: &mut session.bg_rx,
                agent: &mut session.agent_rx,
                mcp: &mut session.mcp_rx,
                prompt: &mut session.prompt_rx,
                compaction: &mut session.compaction_rx,
                title: &mut session.title_rx,
                recap: session.recap_job.as_mut().map(|job| &mut job.answer),
                suggestion: session.suggestion_job.as_mut().map(|job| &mut job.answer),
                folder: session.folder_read.as_mut().map(|read| &mut read.answer),
                directory: session
                    .cd_check
                    .as_mut()
                    .filter(|_| cd_can_land)
                    .map(|check| &mut check.answer),
                tree: session.tree_reset.as_mut().map(|reset| &mut reset.answer),
                telemetry: &mut session.telemetry_rx,
                update: &mut session.update_rx,
                announcements: &mut session.announcements_rx,
                rendered: &mut session.rendered_rx,
                rendered_open: session.render_worker.is_some(),
                worktree: &mut session.worktree_rx,
            }) => {
                if session.on_wake(wake)? == Flow::Quit {
                    break;
                }
            }

            // 5. What the loop waits for by the clock, behind whatever has
            //    actually happened: a recap for a user who has been away a
            //    while (docs/slash-commands/recap.md), and the keys above.
            () = until(recap_due) => session.on_recap_due(),
            () = until(keys_from) => {}
        }
        session.after_iteration();
    }
    Ok(session.take_next_session())
}

/// What woke the loop besides a key or a frame — one event off one of the
/// data channels ([`next_wake`]).
enum Wake {
    /// A streamed reply event. App state is always updated; lines are only
    /// committed to scrollback in the conversation view (in an overlay we
    /// hold off and repaint on return).
    Reply(StreamEvent),
    /// A file-search result for the open `@` picker.
    File(FileSearchResult),
    /// A finished Ctrl+V clipboard read.
    Image(Result<PathBuf, String>),
    /// A git review worker's update.
    Diff(DiffResult),
    /// A session's latest messages, read for the `/resume` picker's
    /// expanded row (`docs/sessions/resume.md`).
    Excerpt(ExcerptResult),
    /// A session's whole conversation, rendered for the `/resume` picker's
    /// transcript preview (`docs/sessions/resume.md`).
    Preview(PreviewResult),
    /// The `/login` device flow's worker: the code to show, then the
    /// sign-in's verdict (`docs/providers/copilot.md`).
    Device(DeviceEvent),
    /// One subscription's `/usage` read (`docs/slash-commands/usage.md`).
    Usage(UsageResult),
    /// The `/plugins` page's one job — a read, an install, a clone —
    /// answered (`docs/extensions/plugins.md`).
    Plugin(PluginResult),
    /// A finished `/model` fetch from one provider's worker thread.
    Model(ModelFetch),
    /// The startup capability probe answered.
    Probe(ProbeFetch),
    /// A background-shell event from the registry's monitors.
    Background(BgEvent),
    /// A subagent event — its own stream, its settle, or the lead's stop or
    /// resume of it (`docs/agents/agent-tools.md`).
    Agent(AgentEvent),
    /// An MCP server's state changed (a connect resolved, an auth flow
    /// progressed) — `docs/extensions/mcp.md`.
    Mcp(McpEvent),
    /// The text of the MCP prompt a turn waits for
    /// (`docs/extensions/mcp-prompts.md`).
    Prompt(PromptLoad),
    /// The background summary was written, or failed
    /// (`docs/context/background-compaction.md`).
    Compaction(CompactionDone),
    /// A thread title request answered (`docs/screen/thread-title.md`).
    Title(TitleAnswer),
    /// The recap being written is, or failed
    /// (`docs/slash-commands/recap.md`).
    Recap(RecapAnswer),
    /// The next message's suggestion is written, or there is none
    /// (`docs/input/prompt-suggestion.md`).
    Suggestion(SuggestionAnswer),
    /// The directories in the folder a `/cd` being typed has reached
    /// (`docs/sessions/cd.md`).
    Folder(Directories),
    /// Where the `/cd` that was sent leads, or why it can't.
    Directory(Reached),
    /// The files are a rewind's checkpoint's now, or could not be made so
    /// (`docs/sessions/checkpoint.md`).
    Tree(bool),
    /// The day's telemetry ping was delivered (`docs/distribution/telemetry.md`).
    Telemetry(Delivery),
    /// The update check answered (`docs/distribution/update.md`).
    Update(String),
    /// The collector's announcements, or its word on an answer
    /// (`docs/distribution/announcements.md`).
    Announcements(AnnouncementEvent),
    /// Rows rendered off this thread, for the Ctrl+O transcript or for the
    /// scrollback above a rebuilt screen — or `None`: the worker is gone,
    /// which only a render that panicked does
    /// (`docs/performance/input-latency.md`).
    Rendered(Option<Rendered>),
    /// A `/worktree` git run answered (`docs/sessions/worktree.md`).
    Worktree(WorktreeResult),
}

/// The data channels [`next_wake`] waits on — each receiver borrowed by its
/// own field, so the loop's `select!` can hold them beside the terminal's
/// events and the draw ticks (the module docs).
struct Sources<'a> {
    reply: &'a mut UnboundedReceiver<StreamEvent>,
    file: &'a mut UnboundedReceiver<FileSearchResult>,
    image: &'a mut UnboundedReceiver<Result<PathBuf, String>>,
    diff: &'a mut UnboundedReceiver<DiffResult>,
    excerpt: &'a mut UnboundedReceiver<ExcerptResult>,
    preview: &'a mut UnboundedReceiver<PreviewResult>,
    device: &'a mut UnboundedReceiver<DeviceEvent>,
    usage: &'a mut UnboundedReceiver<UsageResult>,
    plugin: &'a mut UnboundedReceiver<PluginResult>,
    model: &'a mut UnboundedReceiver<ModelFetch>,
    probe: &'a mut UnboundedReceiver<ProbeFetch>,
    /// Whether the startup probe's answer is still wanted — a `/model`
    /// switch that raced it (and already knows its support first-hand) wins,
    /// so its channel is only read while this holds.
    probe_pending: bool,
    background: &'a mut UnboundedReceiver<BgEvent>,
    agent: &'a mut UnboundedReceiver<AgentEvent>,
    mcp: &'a mut UnboundedReceiver<McpEvent>,
    prompt: &'a mut UnboundedReceiver<PromptLoad>,
    compaction: &'a mut UnboundedReceiver<CompactionDone>,
    title: &'a mut UnboundedReceiver<TitleAnswer>,
    /// The channel of the recap being written, which goes with it.
    recap: Option<&'a mut UnboundedReceiver<RecapAnswer>>,
    /// The channel of the suggestion being written, which goes with it.
    suggestion: Option<&'a mut UnboundedReceiver<SuggestionAnswer>>,
    /// The channel of the folder being read, which goes with it.
    folder: Option<&'a mut UnboundedReceiver<Directories>>,
    /// The channel of the directory being looked at, which goes with it.
    directory: Option<&'a mut UnboundedReceiver<Reached>>,
    /// The channel of the reset under way, which goes with it.
    tree: Option<&'a mut UnboundedReceiver<bool>>,
    telemetry: &'a mut UnboundedReceiver<Delivery>,
    update: &'a mut UnboundedReceiver<String>,
    announcements: &'a mut UnboundedReceiver<AnnouncementEvent>,
    rendered: &'a mut UnboundedReceiver<Rendered>,
    /// Whether a render worker was started at all — a headless session has
    /// none, and its closed channel is nobody's news.
    rendered_open: bool,
    worktree: &'a mut UnboundedReceiver<WorktreeResult>,
}

/// The next event off any data channel. `select!` polls these branches in
/// randomized order, so none of them can starve another — the round-robin
/// fairness codex builds explicitly, kept among the sources that can each
/// arrive in a flood (a reply, a subagent's own stream, a shell's output).
async fn next_wake(sources: Sources<'_>) -> Wake {
    tokio::select! {
        Some(event) = sources.reply.recv() => Wake::Reply(event),
        Some(result) = sources.file.recv() => Wake::File(result),
        Some(result) = sources.image.recv() => Wake::Image(result),
        Some(result) = sources.diff.recv() => Wake::Diff(result),
        Some(result) = sources.excerpt.recv() => Wake::Excerpt(result),
        Some(result) = sources.preview.recv() => Wake::Preview(result),
        Some(event) = sources.device.recv() => Wake::Device(event),
        Some(result) = sources.usage.recv() => Wake::Usage(result),
        Some(result) = sources.plugin.recv() => Wake::Plugin(result),
        Some(fetch) = sources.model.recv() => Wake::Model(fetch),
        Some(answer) = sources.probe.recv(), if sources.probe_pending => Wake::Probe(answer),
        Some(event) = sources.background.recv() => Wake::Background(event),
        Some(event) = sources.agent.recv() => Wake::Agent(event),
        Some(event) = sources.mcp.recv() => Wake::Mcp(event),
        Some(load) = sources.prompt.recv() => Wake::Prompt(load),
        Some(done) = sources.compaction.recv() => Wake::Compaction(done),
        Some(answer) = sources.title.recv() => Wake::Title(answer),
        Some(answer) = next_answer(sources.recap) => Wake::Recap(answer),
        Some(answer) = next_answer(sources.suggestion) => Wake::Suggestion(answer),
        Some(found) = next_answer(sources.folder) => Wake::Folder(found),
        Some(reached) = next_answer(sources.directory) => Wake::Directory(reached),
        Some(reset) = next_answer(sources.tree) => Wake::Tree(reset),
        Some(delivered) = sources.telemetry.recv() => Wake::Telemetry(delivered),
        Some(latest) = sources.update.recv() => Wake::Update(latest),
        Some(event) = sources.announcements.recv() => Wake::Announcements(event),
        // No `Some(…)` pattern: this channel closing is itself the event.
        rows = sources.rendered.recv(), if sources.rendered_open => Wake::Rendered(rows),
        Some(result) = sources.worktree.recv() => Wake::Worktree(result),
        // Every channel closed (the session holds a sender of each, so this
        // is the teardown's own business): nothing more will arrive, and the
        // loop goes on serving keys and frames.
        else => std::future::pending().await,
    }
}

impl Session<'_> {
    /// Handle one data-channel event — the routing table from a [`Wake`] to
    /// the method of the area that owns it. [`Flow::Quit`] when the session
    /// ends: a `/worktree` creation's answer switches into the new checkout,
    /// and a `/cd`'s into the directory it names.
    fn on_wake(&mut self, wake: Wake) -> io::Result<Flow> {
        match wake {
            Wake::Reply(event) => self.on_reply_event(event),
            Wake::File(result) => self.on_file_matches(result),
            Wake::Image(result) => self.on_image_paste(result),
            Wake::Diff(result) => self.on_diff_result(result)?,
            Wake::Excerpt(result) => self.on_resume_excerpt(result),
            Wake::Preview(result) => self.on_resume_preview(result),
            Wake::Device(event) => self.on_device_event(event),
            Wake::Usage(result) => self.on_usage_result(result),
            Wake::Plugin(result) => self.on_plugin_result(result),
            Wake::Model(fetch) => self.on_model_fetch(fetch),
            Wake::Probe((provider, result)) => self.apply_capability_probe(&provider, result),
            Wake::Background(event) => self.on_bg_event(event),
            Wake::Agent(event) => self.on_agent_message(event),
            Wake::Mcp(event) => self.on_mcp_event(event),
            Wake::Prompt(load) => self.on_prompt_load(load),
            Wake::Compaction(done) => self.on_compaction_done(done),
            Wake::Title(answer) => self.on_thread_title(answer),
            Wake::Recap(answer) => self.on_recap(answer),
            Wake::Suggestion(answer) => self.on_prompt_suggestion(answer),
            Wake::Folder(found) => self.on_cd_directories(found),
            Wake::Directory(reached) => return Ok(self.on_cd_reached(reached)),
            Wake::Tree(reset) => self.on_tree_reset(reset),
            Wake::Telemetry(delivered) => self.on_telemetry_result(&delivered),
            Wake::Update(latest) => self.on_update_result(&latest),
            Wake::Announcements(event) => self.on_announcement_event(event),
            Wake::Rendered(Some(rows)) => self.on_rendered(rows),
            // The worker's thread ended, which it does only by panicking in
            // a render: the hook has printed why and put the terminal back,
            // and the session ends here as it did when this thread rendered
            // the item itself.
            Wake::Rendered(None) => {
                return Err(io::Error::other("the render worker stopped"));
            }
            Wake::Worktree(result) => return self.on_worktree_result(result),
        }
        Ok(Flow::Continue)
    }
}

/// The answer of a job that has a channel of its own — or never, with none
/// under way.
async fn next_answer<T>(answer: Option<&mut UnboundedReceiver<T>>) -> Option<T> {
    match answer {
        Some(answer) => answer.recv().await,
        None => std::future::pending().await,
    }
}

/// Sleep until `moment` — or for good, with nothing to wait for: no timer is
/// made then, so an ordinary turn of the loop pays nothing for this one. A
/// moment already here needs none either, and a timer made for it could lose
/// to a source that always has something ready.
async fn until(moment: Option<Instant>) {
    match moment {
        Some(moment) if moment <= Instant::now() => {}
        Some(moment) => tokio::time::sleep_until(moment.into()).await,
        None => std::future::pending().await,
    }
}

/// The next terminal event — or never, for a session with no terminal (a
/// headless one never comes through this loop; the arm stays armed either
/// way, so `select!` can never run out of branches).
async fn next_event(
    events: &mut Option<ratatui::crossterm::event::EventStream>,
) -> Option<io::Result<ratatui::crossterm::event::Event>> {
    match events {
        Some(events) => events.next().await,
        None => std::future::pending().await,
    }
}
