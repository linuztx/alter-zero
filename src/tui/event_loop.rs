//! The async event loop: a `select!` over every source that can wake the app.
//!
//! Each chat’s sources fan onto one thread — terminal input, coalesced draw
//! ticks, the streamed reply, `@` file-search results, finished Ctrl+V
//! clipboard reads, the git review's workers, the `/login` sign-in worker,
//! `/usage` reads, the `/plugins` page's jobs, `/model` list fetches, the
//! startup capability probe, background-shell events, subagent events, MCP
//! server events, the background summary's worker, the telemetry ping's
//! report, the update check's, the rows the transcript worker has
//! rendered, and the `/worktree` page's git runs.
//!
//! **Input and a due frame come first, in that order** (`biased`), and every
//! other source is chosen fairly among the rest ([`next_wake`]'s own
//! unbiased `select!`). A key is what the user is waiting on and a frame is
//! what shows it, and neither can crowd the others out: keys arrive at a
//! person's pace and frames at the scheduler's floor. The reverse was not
//! true. With every branch drawn at random a due frame won one poll in
//! fourteen against a reply channel that always had an event ready, so a fast
//! stream held each keystroke's paint behind a dozen more of its own events
//! (`docs/performance/input-latency.md`).
//!
//! Every branch is one call on the [`Session`] that owns both ends of all the
//! channels, then [`Session::after_iteration`] for the loop-bottom bookkeeping.
//! That works — receiver and handler on the same struct — because `select!`
//! scopes its futures: each one it builds borrows a *distinct field*
//! ([`Session::sources`] splits these borrows for every chat),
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

use tokio::sync::mpsc::UnboundedReceiver;
use tokio_stream::StreamExt;

use alter_zero::agents::AgentEvent;
use alter_zero::background::BgEvent;
use alter_zero::llm::mcp::McpEvent;
use alter_zero::stream::StreamEvent;
use alter_zero::telemetry::Delivery;
use alter_zero::term::InlineViewport;
use alter_zero::thread_title::TitleAnswer;
use alter_zero::ui;

use super::Session;
use super::actions::Flow;
use super::diff::DiffResult;
use super::plugins::PluginResult;
use super::resume::{PreviewResult, SessionRead};
use super::startup::{Startup, SystemPromptFlags};
use super::usage::UsageResult;
use super::workers::{CompactionDone, DeviceEvent, FileSearchResult, ModelFetch, ProbeFetch};
use super::worktree::{NextSession, WorktreeResult};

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
/// A session that ends for a `/worktree` switch is taken apart and the next
/// one built in the new directory, on the same terminal, with the same
/// stdin reader (`docs/sessions/worktree.md`): everything the directory
/// decides is decided again the way a launch decides it.
pub(crate) async fn run(
    term: &mut InlineViewport,
    startup: Startup,
    launch_dir: Option<&Path>,
) -> io::Result<Option<String>> {
    // The run's system prompt flags, which every session it starts keeps.
    let system_prompt = startup.system_prompt.clone();
    let mut startup = startup;
    let mut carried = None;
    loop {
        let mut session = Session::bootstrap(&mut *term, startup, carried.take(), launch_dir)?;
        let mut peers = Vec::new();
        let result = drive(&mut session, &mut peers, &system_prompt).await;
        // A directory change is only offered when every peer is idle. A
        // quit (or terminal error) must tear down *all* the owners, too.
        for chat in peers {
            chat.shutdown();
        }
        let Some(next) = (match result {
            Ok(next) => next,
            Err(error) => {
                session.shutdown();
                return Err(error);
            }
        }) else {
            return Ok(session.shutdown());
        };
        let (next_startup, next_carried) = session.hand_over(next, system_prompt.clone());
        startup = next_startup;
        carried = Some(next_carried);
    }
}

/// Run `session`'s loop until it ends: `None` for a quit, or the session a
/// `/worktree` switch asked for.
async fn drive<'t>(
    session: &mut Session<'t>,
    peers: &mut Vec<Session<'t>>,
    prompt: &SystemPromptFlags,
) -> io::Result<Option<NextSession>> {
    #[cfg(unix)]
    session.sync_attachments();
    // Keys typed while `InlineViewport::init`'s startup read waited on the
    // terminal: that read took them in, so they go first — through the same
    // handler, and ahead of anything the EventStream reads (`term::query`).
    for event in session.term.take_typeahead() {
        if session.on_terminal_event(event)? == Flow::Quit {
            return Ok(session.take_next_session());
        }
        session.sync_trust_decisions(peers);
        session.after_iteration();
        if let Some(target) = session.switch_chat.take() {
            session.focus_chat(target, peers, prompt)?;
        }
    }
    let mut cursor = 0;
    loop {
        let theme = session.app.theme();
        let (events, draw, sources) = session.sources();
        tokio::select! {
            biased;

            // 1. Terminal input, ahead of everything: a key waits behind
            //    nothing. The branch always matches (it binds the Option), so
            //    `select!` can never run out of armed branches.
            maybe_read = next_event(events) => {
                // Stdin closing (or `read?` bailing below) can leave the loop
                // with an overlay still up — no exit_overlay runs on these
                // paths, so main's term.restore() leaves the alternate screen
                // itself (term::OVERLAY_ACTIVE, the panic hook's net).
                let Some(read) = maybe_read else { break }; // stdin closed
                if session.on_terminal_event(read?)? == Flow::Quit {
                    break;
                }
                // Only the original terminal can answer a configuration review.
                session.sync_trust_decisions(peers);
            }

            // 2. A coalesced draw tick, ahead of whatever it would show:
            //    refresh the injected times, then paint. The scheduler emits
            //    at most one per frame floor, so painting first costs the
            //    sources below nothing they would notice.
            Some(()) = draw.recv() => {
                session.on_draw_tick()?;
                #[cfg(unix)]
                session.publish_attachments();
            },

            // 3. Fair between the focused chat and its peers, and among
            //    the workers within each chat. Only the owner folds a wake.
            (owner, wake) = next_chat(sources, peers, &mut cursor) => {
                if let Some(index) = owner {
                    let (before, tail) = peers.split_at_mut(index);
                    let (chat, after) = tail.split_first_mut().expect("the peer that woke us");
                    let epoch = chat.app.history_epoch();
                    let others = std::iter::once(&mut *session).chain(before).chain(after);
                    chat.on_wake(wake, others)?;
                    chat.after_iteration();
                    if epoch != chat.app.history_epoch() {
                        // A joined keyboard cleared a parked chat. Its
                        // previous ID now belongs to a saved file, not a
                        // second resident session. Rebuild only on reset.
                        session.app.clear_live_chats();
                        for peer in peers.iter() {
                            session.show_peer(peer);
                        }
                    } else {
                        session.show_peer(chat);
                    }
                    if theme != ui::active_theme() {
                        session.sync_chat_themes(peers)?;
                    }
                    continue;
                }
                if session.on_wake(wake, peers.iter_mut())? == Flow::Quit {
                    break;
                }
            }
        }
        session.after_iteration();
        if theme != session.app.theme() {
            session.sync_chat_themes(peers)?;
        }
        if let Some(target) = session.switch_chat.take() {
            session.focus_chat(target, peers, prompt)?;
        }
    }
    Ok(session.take_next_session())
}

impl Session<'_> {
    fn sources(
        &mut self,
    ) -> (
        &mut Option<ratatui::crossterm::event::EventStream>,
        &mut UnboundedReceiver<()>,
        Sources<'_>,
    ) {
        (
            &mut self.events,
            &mut self.draw_rx,
            Sources {
                reply: &mut self.reply_rx,
                file: &mut self.file_rx,
                image: &mut self.img_rx,
                diff: &mut self.diff_rx,
                session_read: &mut self.session_read_rx,
                preview: &mut self.preview_rx,
                device: &mut self.device_rx,
                usage: &mut self.usage_rx,
                plugin: &mut self.plugin_rx,
                model: &mut self.model_rx,
                probe: &mut self.probe_rx,
                probe_pending: self.models.probe_pending(),
                background: &mut self.bg_rx,
                agent: &mut self.agent_rx,
                mcp: &mut self.mcp_rx,
                compaction: &mut self.compaction_rx,
                title: &mut self.title_rx,
                telemetry: &mut self.telemetry_rx,
                update: &mut self.update_rx,
                transcript: &mut self.transcript_rx,
                transcript_open: self.transcript_worker.is_some(),
                worktree: &mut self.worktree_rx,
            },
        )
    }
}

/// No per-turn forwarder, polling timer or second event loop. Each recv
/// registers this task's waker and is cancellation-safe. Start just past
/// the last peer served so one chat's flood cannot starve another.
async fn next_chat(
    focused: Sources<'_>,
    peers: &mut [Session<'_>],
    cursor: &mut usize,
) -> (Option<usize>, Wake) {
    if peers.is_empty() {
        return (None, next_wake(focused).await);
    }
    let background = std::future::poll_fn(|cx| {
        for offset in 0..peers.len() {
            let index = (*cursor + offset) % peers.len();
            let (_, draw, sources) = peers[index].sources();
            let event = std::pin::pin!(async {
                tokio::select! {
                    Some(()) = draw.recv() => Wake::BackgroundTick,
                    wake = next_wake(sources) => wake,
                }
            });
            if let std::task::Poll::Ready(wake) = event.poll(cx) {
                *cursor = index + 1;
                return std::task::Poll::Ready((Some(index), wake));
            }
        }
        std::task::Poll::Pending
    });
    tokio::select! {
        wake = next_wake(focused) => (None, wake),
        pair = background => pair,
    }
}

/// What woke the loop besides a key or a frame — one event off one of the
/// data channels ([`next_wake`]).
enum Wake {
    /// Hidden conversations keep deadlines, never paint or animate.
    BackgroundTick,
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
    /// The `/agents` inventory or messages for the `/resume` picker's
    /// expanded row (`docs/sessions/resume.md`).
    SessionRead(SessionRead),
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
    /// The background summary was written, or failed
    /// (`docs/context/background-compaction.md`).
    Compaction(CompactionDone),
    /// A thread title request answered (`docs/screen/thread-title.md`).
    Title(TitleAnswer),
    /// The day's telemetry ping was delivered (`docs/distribution/telemetry.md`).
    Telemetry(Delivery),
    /// The update check answered (`docs/distribution/update.md`).
    Update(String),
    /// A history item's rows for the Ctrl+O transcript, rendered off this
    /// thread — or `None`: the worker is gone, which only a render that
    /// panicked does (`docs/performance/input-latency.md`).
    Transcript(Option<ui::RenderedTranscriptItem>),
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
    session_read: &'a mut UnboundedReceiver<SessionRead>,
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
    compaction: &'a mut UnboundedReceiver<CompactionDone>,
    title: &'a mut UnboundedReceiver<TitleAnswer>,
    telemetry: &'a mut UnboundedReceiver<Delivery>,
    update: &'a mut UnboundedReceiver<String>,
    transcript: &'a mut UnboundedReceiver<ui::RenderedTranscriptItem>,
    /// Whether a transcript worker was started at all — a headless session
    /// has none, and its closed channel is nobody's news.
    transcript_open: bool,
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
        Some(result) = sources.session_read.recv() => Wake::SessionRead(result),
        Some(result) = sources.preview.recv() => Wake::Preview(result),
        Some(event) = sources.device.recv() => Wake::Device(event),
        Some(result) = sources.usage.recv() => Wake::Usage(result),
        Some(result) = sources.plugin.recv() => Wake::Plugin(result),
        Some(fetch) = sources.model.recv() => Wake::Model(fetch),
        Some(answer) = sources.probe.recv(), if sources.probe_pending => Wake::Probe(answer),
        Some(event) = sources.background.recv() => Wake::Background(event),
        Some(event) = sources.agent.recv() => Wake::Agent(event),
        Some(event) = sources.mcp.recv() => Wake::Mcp(event),
        Some(done) = sources.compaction.recv() => Wake::Compaction(done),
        Some(answer) = sources.title.recv() => Wake::Title(answer),
        Some(delivered) = sources.telemetry.recv() => Wake::Telemetry(delivered),
        Some(latest) = sources.update.recv() => Wake::Update(latest),
        // No `Some(…)` pattern: this channel closing is itself the event.
        done = sources.transcript.recv(), if sources.transcript_open => Wake::Transcript(done),
        Some(result) = sources.worktree.recv() => Wake::Worktree(result),
        // Every channel closed (the session holds a sender of each, so this
        // is the teardown's own business): nothing more will arrive, and the
        // loop goes on serving keys and frames.
        else => std::future::pending().await,
    }
}

impl<'t> Session<'t> {
    /// Handle one data-channel event — the routing table from a [`Wake`] to
    /// the method of the area that owns it. [`Flow::Quit`] when the session
    /// ends: a `/worktree` creation's answer switches into the new checkout.
    fn on_wake<'a>(
        &mut self,
        wake: Wake,
        others: impl Iterator<Item = &'a mut Self>,
    ) -> io::Result<Flow>
    where
        't: 'a,
    {
        match wake {
            Wake::BackgroundTick => {
                self.tick_agent_roster();
                self.tick_ask_clock();
                self.schedule_roster_frames();
                #[cfg(unix)]
                self.publish_attachments();
            }
            Wake::Reply(event) => self.on_reply_event(event),
            Wake::File(result) => self.on_file_matches(result),
            Wake::Image(result) => self.on_image_paste(result),
            Wake::Diff(result) => self.on_diff_result(result)?,
            Wake::SessionRead(result) => self.on_session_read(result)?,
            Wake::Preview(result) => self.on_resume_preview(result),
            Wake::Device(event) => self.on_device_event(event),
            Wake::Usage(result) => self.on_usage_result(result),
            Wake::Plugin(result) => self.on_plugin_result(result, others),
            Wake::Model(fetch) => self.on_model_fetch(fetch),
            Wake::Probe((provider, result)) => self.apply_capability_probe(&provider, result),
            Wake::Background(event) => self.on_bg_event(event),
            Wake::Agent(event) => self.on_agent_message(event),
            Wake::Mcp(event) => self.on_mcp_event(event),
            Wake::Compaction(done) => self.on_compaction_done(done),
            Wake::Title(answer) => self.on_thread_title(answer),
            Wake::Telemetry(delivered) => self.on_telemetry_result(&delivered),
            Wake::Update(latest) => self.on_update_result(&latest),
            Wake::Transcript(Some(done)) => self.on_transcript_item(done),
            // The worker's thread ended, which it does only by panicking in
            // a render: the hook has printed why and put the terminal back,
            // and the session ends here as it did when this thread rendered
            // the item itself.
            Wake::Transcript(None) => {
                return Err(io::Error::other("the transcript worker stopped"));
            }
            Wake::Worktree(result) => return self.on_worktree_result(result),
        }
        Ok(Flow::Continue)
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
