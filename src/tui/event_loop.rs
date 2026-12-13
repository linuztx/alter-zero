//! The async event loop: a `select!` over every source that can wake the app.
//!
//! Some two dozen sources fan onto one thread — terminal input, coalesced
//! draw ticks, the streamed reply, `@` file-search results, finished Ctrl+V
//! clipboard reads, the git review's workers, the `/resume` picker's reads,
//! the `/login` sign-in worker, `/usage` reads, the `/plugins` page's jobs,
//! `/model` list fetches, the startup capability probe, background-shell
//! events, subagent events, MCP server events, the background summary's
//! worker, the thread title's answers, the telemetry ping's report, the
//! update check's, the rows the transcript worker has rendered, the
//! `/worktree` page's git runs, and the saved conversations the agent
//! command center lists.
//!
//! **One loop drives every conversation the process holds**
//! (`docs/sessions/background-conversations.md`). Each is a whole
//! [`Session`]; [`super::conversations`] owns them and runs the `select!`
//! described here: the shown session's input and due frame first, then one
//! wake off the shown session's channels or any parked session's. This
//! module keeps what one session brings to it — its sources ([`split`]),
//! the wake they answer with ([`next_wake`]) and its handler
//! ([`Session::on_wake`]).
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
//! first `select!`, through the same handler. There is one stream however
//! many conversations run: a switch hands it to the session it shows, and a
//! parked session's is `None`.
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

use ratatui::crossterm::event::EventStream;

use super::Session;
use super::actions::Flow;
use super::conversations::Conversations;
use super::diff::DiffResult;
use super::plugins::PluginResult;
use super::resume::{ExcerptResult, PreviewResult, SavedList};
use super::startup::Startup;
use super::usage::UsageResult;
use super::workers::{CompactionDone, DeviceEvent, FileSearchResult, ModelFetch, ProbeFetch};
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
/// A session that ends for a `/worktree` switch is taken apart and the next
/// one built in the new directory, on the same terminal, with the same
/// stdin reader (`docs/sessions/worktree.md`): everything the directory
/// decides is decided again the way a launch decides it. Conversations
/// opened beside it close first; the switch is refused while one works.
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
        let session = Session::bootstrap(&mut *term, startup, carried.take(), launch_dir)?;
        // The conversations the process holds: this one on screen, and any
        // opened beside it (docs/sessions/background-conversations.md).
        let mut conversations = Conversations::new(session, system_prompt.clone());
        let Some(next) = conversations.drive().await? else {
            return Ok(conversations.shutdown());
        };
        let (next_startup, next_carried) = conversations.hand_over(next);
        startup = next_startup;
        carried = Some(next_carried);
    }
}

/// A session's stdin reader, its frame ticks and its data channels, each
/// borrowed by its own field, so the loop's `select!` can hold all three at
/// once (the module docs). A background conversation's reader is `None`.
pub(super) fn split<'a>(
    session: &'a mut Session<'_>,
) -> (
    &'a mut Option<EventStream>,
    &'a mut UnboundedReceiver<()>,
    Sources<'a>,
) {
    let Session {
        events,
        draw_rx,
        reply_rx,
        file_rx,
        img_rx,
        diff_rx,
        excerpt_rx,
        preview_rx,
        device_rx,
        usage_rx,
        plugin_rx,
        model_rx,
        probe_rx,
        models,
        bg_rx,
        agent_rx,
        mcp_rx,
        compaction_rx,
        title_rx,
        telemetry_rx,
        update_rx,
        transcript_rx,
        transcript_worker,
        worktree_rx,
        saved_rx,
        ..
    } = session;
    let sources = Sources {
        reply: reply_rx,
        file: file_rx,
        image: img_rx,
        diff: diff_rx,
        excerpt: excerpt_rx,
        preview: preview_rx,
        device: device_rx,
        usage: usage_rx,
        plugin: plugin_rx,
        model: model_rx,
        probe: probe_rx,
        probe_pending: models.probe_pending(),
        background: bg_rx,
        agent: agent_rx,
        mcp: mcp_rx,
        compaction: compaction_rx,
        title: title_rx,
        telemetry: telemetry_rx,
        update: update_rx,
        transcript: transcript_rx,
        transcript_open: transcript_worker.is_some(),
        worktree: worktree_rx,
        saved: saved_rx,
    };
    (events, draw_rx, sources)
}

/// What woke the loop besides a key or a frame — one event off one of the
/// data channels ([`next_wake`]).
pub(super) enum Wake {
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
    /// This directory's saved conversations, read for the agent command
    /// center (`docs/sessions/background-conversations.md`).
    Saved(SavedList),
}

/// The data channels [`next_wake`] waits on — each receiver borrowed by its
/// own field, so the loop's `select!` can hold them beside the terminal's
/// events and the draw ticks (the module docs).
pub(super) struct Sources<'a> {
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
    compaction: &'a mut UnboundedReceiver<CompactionDone>,
    title: &'a mut UnboundedReceiver<TitleAnswer>,
    telemetry: &'a mut UnboundedReceiver<Delivery>,
    update: &'a mut UnboundedReceiver<String>,
    transcript: &'a mut UnboundedReceiver<ui::RenderedTranscriptItem>,
    /// Whether a transcript worker was started at all — a headless session
    /// has none, and its closed channel is nobody's news.
    transcript_open: bool,
    worktree: &'a mut UnboundedReceiver<WorktreeResult>,
    saved: &'a mut UnboundedReceiver<SavedList>,
}

/// The next event off any data channel. `select!` polls these branches in
/// randomized order, so none of them can starve another — the round-robin
/// fairness codex builds explicitly, kept among the sources that can each
/// arrive in a flood (a reply, a subagent's own stream, a shell's output).
pub(super) async fn next_wake(sources: Sources<'_>) -> Wake {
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
        Some(done) = sources.compaction.recv() => Wake::Compaction(done),
        Some(answer) = sources.title.recv() => Wake::Title(answer),
        Some(delivered) = sources.telemetry.recv() => Wake::Telemetry(delivered),
        Some(latest) = sources.update.recv() => Wake::Update(latest),
        // No `Some(…)` pattern: this channel closing is itself the event.
        done = sources.transcript.recv(), if sources.transcript_open => Wake::Transcript(done),
        Some(result) = sources.worktree.recv() => Wake::Worktree(result),
        Some(list) = sources.saved.recv() => Wake::Saved(list),
        // Every channel closed (the session holds a sender of each, so this
        // is the teardown's own business): nothing more will arrive, and the
        // loop goes on serving keys and frames.
        else => std::future::pending().await,
    }
}

impl Session<'_> {
    /// Handle one data-channel event — the routing table from a [`Wake`] to
    /// the method of the area that owns it. [`Flow::Quit`] when the session
    /// ends: a `/worktree` creation's answer switches into the new checkout.
    pub(super) fn on_wake(&mut self, wake: Wake) -> io::Result<Flow> {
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
            Wake::Saved(list) => self.on_saved_conversations(list),
        }
        Ok(Flow::Continue)
    }
}

/// The next terminal event — or never, for a session with no terminal (a
/// headless one never comes through this loop; the arm stays armed either
/// way, so `select!` can never run out of branches).
pub(super) async fn next_event(
    events: &mut Option<ratatui::crossterm::event::EventStream>,
) -> Option<io::Result<ratatui::crossterm::event::Event>> {
    match events {
        Some(events) => events.next().await,
        None => std::future::pending().await,
    }
}
