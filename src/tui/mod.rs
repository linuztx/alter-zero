//! The terminal shell around the [`alter_zero`] library: the async event loop
//! and every piece of real I/O it drives.
//!
//! `main.rs` opens the viewport and calls [`event_loop::run`]; everything else
//! about running the app lives in here, split one module per area the way
//! `app/` and `ui/` are (see `docs/architecture/module-layout.md`). The library stays pure —
//! `App` decides, `ui` renders, and this tree is the only place that reads a
//! clock, touches the filesystem, spawns a thread, or writes to a terminal.
//!
//! # The shape
//!
//! [`Session`] holds the loop's state and every handler is a method on it. That
//! is deliberate, and it is the same trick `app/mod.rs` plays with `App`: a
//! struct's private fields are visible to the module that defines it **and all
//! its descendants**, so each area module below can `impl Session` and reach
//! the state it needs directly. Before this, the same state was ~50 locals in
//! one 2,000-line function, threaded into helpers nine arguments at a time.
//!
//! Both ends of every channel live on it too — the senders *and* the receivers
//! the `select!` polls. That works because `select!` scopes its futures: the
//! nine it builds borrow nine distinct fields, and they are dropped before the
//! winning branch's body runs, so that body can take `&mut self`. Keeping the
//! receivers here is what lets `Session::abandon_inflight` swap the reply
//! channel in place instead of the loop threading a `&mut` receiver down
//! through three call layers.
//!
//! # Where things live
//!
//! | Module | Holds |
//! |--------|-------|
//! | `mod.rs` | The [`Session`] struct and [`StatusClocks`] — the shared state. |
//! | [`event_loop`] | [`event_loop::run`]: the `select!` over every source that wakes the loop, the loop-bottom work, the teardown. |
//! | [`actions`] | The [`alter_zero::app::Action`] dispatch — one method per key-press outcome. |
//! | [`turn`] | Starting and ending turns: user, queued, an MCP prompt's, `!` shell, background follow-up, `/compact`. |
//! | [`stream`] | Folding one streamed reply event into `App` + scrollback. |
//! | [`agent`] | Subagent events, the roster's clocks, the linger sweep (`docs/agents/agent-tool.md`). |
//! | [`background`] | Background-shell events and settling their notices (`docs/tools/background.md`). |
//! | [`permission`] | The permission gate's session rules and the prompt's answers (`docs/tools/permissions.md`). |
//! | [`view`] | Drawing: the inline region, the overlays, the repaints, the status clocks. |
//! | [`commit`] | Writing finished lines to scrollback — the one place invariant 4 is enforced. |
//! | [`models`] | The reply backend and everything that selects it (`docs/llm/llm.md`). |
//! | [`config`] | Reading the environment: providers, keys, settings, permission rules. |
//! | [`bootstrap`] | Assembling a [`Session`] before the first frame. |
//! | [`cd`] | `/cd`'s path: the directories listed under it, resolving and checking it, and the move it asks for (`docs/sessions/cd.md`). |
//! | [`tree`] | The working directory at the checkpoints: the snapshots, and the reset a rewind runs behind the screen (`docs/sessions/checkpoint.md`). |
//! | [`startup`] | The `--continue`/`--resume` argument resolution (`docs/cli/cli.md`). |
//! | [`headless`] | `alter-zero -p`: the same session with no screen — its loop, its streams, its exit status (`docs/cli/headless.md`). |
//! | [`recorder`] | Mirroring history to a rollout file (`docs/sessions/resume.md`). |
//! | [`refill`] | The rows a rebuilt screen left for later: rendered by the worker, written into the scrollback between frames (`docs/architecture/scrollback-refill.md`). |
//! | [`resume`] | Finding recorded sessions on disk. |
//! | [`session_lock`] | One alter-zero per conversation: the lock beside a rollout file, and who holds it (`docs/sessions/session-lock.md`). |
//! | [`settings`] | Applying a `/settings` knob the menu cycled (`docs/config/settings.md`). |
//! | [`telemetry`] | The once-a-day anonymous usage ping (once more on the day of an update): the install id, the notice, the send, the recorded day and version (`docs/distribution/telemetry.md`). |
//! | [`update`] | The once-a-day update check: the request, the card under the banner, the recorded day (`docs/distribution/update.md`). |
//! | [`announcements`] | What the author has to say or ask: the once-a-day request, `announcements.json`, and sending an answer (`docs/distribution/announcements.md`). |
//! | [`update_cli`] | The `alter-zero update` subcommand: the check, then the one-line installer over this binary (`docs/distribution/update.md`). |
//! | [`herdr`] | Telling the herdr pane this session runs in what it is doing: the loop-bottom sync into the library's tracker and worker, and the failed-turn hold (`docs/cli/herdr.md`). |
//! | [`history_store`] | The cross-session input history (`docs/input/history-persistence.md`). |
//! | [`shell`] | The `!` command runner (`docs/input/shell-command.md`). |
//! | [`switch`] | Ending the session and starting it again in another directory, for `/worktree` and `/cd`: what crosses, the hand-over, the landing (`docs/sessions/worktree.md`). |
//! | [`usage`] | The `/usage` page's reads, one worker per subscription, its clock and its minute refresh (`docs/slash-commands/usage.md`). |
//! | [`plugin_cli`] | The `alter-zero plugin` subcommands: resolving a plugin's name, the store operation, the printout (`docs/extensions/plugins.md`). |
//! | [`plugins`] | The plugins on in this directory, the `/plugins` page's worker, and the reload after a change (`docs/extensions/plugins.md`). |
//! | [`workers`] | The off-thread file-search / clipboard / model-list / usage / MCP-prompt / row-render jobs. |
//! | [`worktree`] | `/worktree`'s git runs on workers, and the check of the switch it ends in (`docs/sessions/worktree.md`). |
//! | [`host`] | Clocks, dates, the OS string, ids — the raw impurities. |

use std::collections::HashMap;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Instant;

use ratatui::crossterm::event::EventStream;

use alter_zero::agents::{AgentEvent, AgentRegistry};
use alter_zero::app::App;
use alter_zero::background::{BackgroundRegistry, BgEvent};
use alter_zero::checkpoint::CheckpointStore;
use alter_zero::clipboard::ClipboardLease;
use alter_zero::frame::FrameRequester;
use alter_zero::paste::PasteBurst;
use alter_zero::stream::{CancelToken, StreamEvent};
use alter_zero::term::InlineViewport;
use alter_zero::ui;

use self::history_store::{HistoryLoad, InputHistoryStore};
use self::models::ModelSession;
use self::permission::PermissionStore;
use self::recorder::SessionRecorder;
use self::workers::{
    DeviceEvent, FileSearchResult, ModelFetch, ProbeFetch, RenderWorker, Rendered,
};

pub(crate) mod actions;
pub(crate) mod agent;
pub(crate) mod announcements;
pub(crate) mod ask;
pub(crate) mod background;
pub(crate) mod bootstrap;
pub(crate) mod cd;
pub(crate) mod commit;
pub(crate) mod compaction;
pub(crate) mod config;
pub(crate) mod context_usage;
pub(crate) mod diff;
pub(crate) mod discord;
pub(crate) mod donate;
pub(crate) mod event_loop;
pub(crate) mod export;
pub(crate) mod git_diff_loader;
pub(crate) mod git_info;
pub(crate) mod headless;
pub(crate) mod herdr;
pub(crate) mod history_store;
pub(crate) mod host;
pub(crate) mod login;
pub(crate) mod mascot;
pub(crate) mod mcp;
pub(crate) mod mcp_cli;
pub(crate) mod models;
pub(crate) mod permission;
pub(crate) mod plugin_cli;
pub(crate) mod plugins;
pub(crate) mod prompt_suggestion;
pub(crate) mod recap;
pub(crate) mod recorder;
pub(crate) mod refill;
pub(crate) mod resume;
pub(crate) mod secrets;
pub(crate) mod session_lock;
pub(crate) mod settings;
pub(crate) mod shell;
pub(crate) mod side_job;
pub(crate) mod spinner;
pub(crate) mod sponsor;
pub(crate) mod startup;
pub(crate) mod stream;
pub(crate) mod switch;
pub(crate) mod telemetry;
pub(crate) mod terminal_title;
pub(crate) mod theme;
pub(crate) mod thread_title;
pub(crate) mod tree;
pub(crate) mod trust;
pub(crate) mod turn;
pub(crate) mod update;
pub(crate) mod update_cli;
pub(crate) mod usage;
pub(crate) mod view;
pub(crate) mod workers;
pub(crate) mod worktree;

/// Everything the running app owns outside the pure library: the terminal, the
/// conversation state, the renderers, the boundary's clocks, the registries and
/// stores, and the in-flight turn.
///
/// The fields are private and every area module reaches them directly through
/// its own `impl Session` block (see the module doc). The borrow of the viewport
/// is what makes this a `'t` — `main.rs` keeps ownership so it can restore the
/// terminal even if the loop returns an error.
pub(crate) struct Session<'t> {
    /// The custom inline viewport: scrollback commits, the live region, the
    /// alternate-screen overlays.
    term: &'t mut InlineViewport,
    /// The pure conversation state — the only thing that *decides* anything.
    app: App,
    /// Who replies, and how (`docs/llm/llm.md`).
    models: ModelSession,

    // ----- renderers and caches (all incremental; see docs/rendering/markdown.md) -----
    /// Commits the in-flight reply to scrollback as it streams — O(reply) over
    /// the whole stream, and the strip's cheap preview line.
    render: ui::StreamRender,
    /// The same, for an open agent session view's own transcript
    /// (`docs/agents/agent-tool.md`).
    agent_render: ui::StreamRender,
    /// The rows the last frame's streaming strip stood at, which the next one
    /// keeps for the cell to come, so the composer doesn't bob mid-turn
    /// (`docs/architecture/slow-stream.md`).
    strip_floor: ui::StripFloor,
    /// Which live cells blinked in the last frame, so a cell that opens does
    /// it on a lit bullet (`docs/rendering/tool-pulse.md`).
    blink: ui::BulletBlink,
    /// The Ctrl+O overlay's incrementally-built transcript, retained across
    /// closes and warmed at the loop bottom so it never opens cold
    /// (`docs/rendering/tool-view-performance.md`).
    transcript: ui::TranscriptCache,
    /// The worker that renders each committed item's rows for it, and the
    /// channel they come back on — off the loop thread, where a keystroke
    /// used to wait behind them (`docs/performance/input-latency.md`). It
    /// renders the rows above a rebuilt screen too (`refill`). No worker in a
    /// headless run, which has no pager and no screen.
    render_worker: Option<RenderWorker>,
    rendered_rx: tokio::sync::mpsc::UnboundedReceiver<Rendered>,
    /// What the last purge rebuild left to be written into the terminal's
    /// scrollback, behind the screen it painted
    /// (`docs/architecture/scrollback-refill.md`).
    refill: refill::Refill,
    /// The Ctrl+D overlay's built context window, rebuilt only when its
    /// signature changes — per frame the O(conversation) derivation starved
    /// the scroll keys on a big context (`docs/context/context.md`).
    context: ui::ContextCache,
    /// Detects a paste / fast-type burst so its redraws coalesce.
    burst: PasteBurst,

    // ----- the boundary's clocks and deadlines (the set_status_times pattern) -----
    /// The live status indicator's clocks.
    clocks: StatusClocks,
    /// When the transient toast above the box should self-clear (`docs/screen/toast.md`).
    toast_deadline: Option<Instant>,
    /// The `AskUserQuestion` idle clock (`docs/tools/ask.md`): read by the draw
    /// tick, started over by every key or paste, resolving the waiting
    /// questions unanswered on [`Self::ask`] when it runs out — on this
    /// thread, so an answer and the expiry can never race.
    ask_timer: alter_zero::ask::AskTimer,
    /// When each background shell's command started, so the manager's
    /// runtimes tick (`docs/tools/background.md`).
    bg_clocks: HashMap<String, Instant>,
    /// When each running subagent started, so the roster's elapsed ticks.
    agent_clocks: HashMap<String, Instant>,
    /// When each subagent's **open thinking phase** started — the per-agent
    /// sibling of `StatusClocks::thinking_start`, so its session view's
    /// status line shows `Thinking for Ns` and the settle knows the phase's
    /// wall-clock. An entry exists only while that agent is thinking
    /// (`docs/agents/agent-view-streaming.md`).
    agent_thinking_clocks: HashMap<String, Instant>,
    /// When each subagent's **current running command** started — the
    /// per-agent sibling of `StatusClocks::command_start`, injected each
    /// frame as `AgentRun::command_elapsed` so its session view's `bash`
    /// tail counts its `+N lines (Ns · wait …)` clock row from the call's own
    /// `ToolStart`, never from the agent's runtime. Inserted at that
    /// `ToolStart`; **pruned by the roster tick** from the run's own queue —
    /// an agent without a running front call loses its entry — rather than
    /// removed at each resolution path (`docs/agents/agent-view-streaming.md`).
    agent_command_clocks: HashMap<String, Instant>,
    /// When each finished subagent's row should sweep off the roster
    /// (`docs/agents/agent-tool.md`).
    agent_expiry: HashMap<String, Instant>,
    /// The agent whose session view was open at the last roster sweep. Its
    /// linger is held while the view is up, and the sweep that first finds
    /// the view gone starts the full linger over — however long ago the last
    /// frame came, since a still view books none (`docs/performance/idle-cpu.md`).
    swept_agent_view: Option<String>,

    // ----- the loop's own channels: what wakes it, and what it sends on -----
    //
    // Both ends live here. `select!` creates all of its futures up front, each
    // borrowing a *distinct field* of this struct, and scopes them so the branch
    // body that wins can still take `&mut self` — which is what lets a handler
    // both read a receiver and mutate everything else. `recv`/`try_recv` hand
    // back owned values, so no borrow outlives the call itself.
    /// Terminal input — the **sole** stdin reader (invariant 1). Created after
    /// the viewport's synchronous cursor query, in [`Session::bootstrap`].
    /// `None` in a headless run, which has no terminal to read — and must not
    /// open one: crossterm opens the controlling terminal as the stream is
    /// built (`docs/cli/headless.md`).
    events: Option<EventStream>,
    /// Whether this session runs **headless** — `alter-zero -p`, the same
    /// session over a viewport that paints nowhere (`docs/cli/headless.md`):
    /// nothing asked, nothing shown, toasts on stderr.
    headless: bool,
    /// A headless run's `--verbose`: its info toasts reach stderr too, beside
    /// the errors every headless run reports (`docs/cli/headless.md` *Output*).
    headless_verbose: bool,
    /// A headless run's reply budget (`--max-turns`), shared with every
    /// backend build — what the run reports as its `num_turns`. `None` in
    /// the TUI.
    round_budget: Option<alter_zero::llm::agent::RoundBudget>,
    /// Asks the frame scheduler for a redraw, and its coalesced, rate-limited
    /// draw ticks coming back.
    frame: FrameRequester,
    draw_rx: tokio::sync::mpsc::UnboundedReceiver<()>,
    /// Which of those ticks only the banner's mascot asked for — the frames
    /// that repaint its cells and nothing else
    /// (`docs/screen/mascot-animation.md` *A frame of its own*).
    frames: alter_zero::frame::FrameLedger,
    /// The reply channel a turn streams on. Both ends are swapped wholesale by
    /// [`Session::abandon_inflight`] so a detached backend can't reach the next
    /// turn (`docs/input/interrupt.md`).
    tx: tokio::sync::mpsc::UnboundedSender<StreamEvent>,
    reply_rx: tokio::sync::mpsc::UnboundedReceiver<StreamEvent>,
    /// Queries for the `@` file-search worker and its ranked matches, plus the
    /// last query sent — the dedupe that keeps an unchanged token from
    /// re-walking the tree (`docs/input/file-search.md`).
    file_req_tx: std::sync::mpsc::Sender<String>,
    file_rx: tokio::sync::mpsc::UnboundedReceiver<FileSearchResult>,
    last_file_query: Option<String>,
    /// Where this session's pasted images are saved —
    /// `{config_home}/image-cache/{session}`, numbered in paste order
    /// (`docs/input/image-paste.md`). Handed to each paste worker, which creates it.
    paste_dir: PathBuf,
    /// A Ctrl+V clipboard read's result channel (`docs/input/image-paste.md`).
    img_tx: tokio::sync::mpsc::UnboundedSender<Result<PathBuf, String>>,
    img_rx: tokio::sync::mpsc::UnboundedReceiver<Result<PathBuf, String>>,
    /// Git review workers report by generation so closed reviews cannot reopen.
    diff_tx: tokio::sync::mpsc::UnboundedSender<diff::DiffResult>,
    diff_rx: tokio::sync::mpsc::UnboundedReceiver<diff::DiffResult>,
    diff_generation: u64,
    /// The `/resume` picker's expanded-row reads (`docs/sessions/resume.md`):
    /// each answer carries the round of the picker that asked, bumped at
    /// every open, so a closed picker's late answer is dropped.
    excerpt_tx: tokio::sync::mpsc::UnboundedSender<resume::ExcerptResult>,
    excerpt_rx: tokio::sync::mpsc::UnboundedReceiver<resume::ExcerptResult>,
    /// The `/resume` picker's transcript preview: its workers' answers, by
    /// the same round, and the transcript they rendered, held while the
    /// preview shows it ([`resume::PreviewPage`]).
    preview_tx: tokio::sync::mpsc::UnboundedSender<resume::PreviewResult>,
    preview_rx: tokio::sync::mpsc::UnboundedReceiver<resume::PreviewResult>,
    resume_preview: Option<resume::PreviewPage>,
    /// The read the previews' one worker is out on, if any: a wish made
    /// meanwhile starts at its answer ([`resume::PreviewRead`]).
    preview_read: Option<resume::PreviewRead>,
    resume_round: u64,
    /// The `/login` workers' channel — a sign-in's device flow
    /// (`docs/providers/copilot.md`) or a local server's connection test
    /// (`docs/providers/local-models.md`), one at a time — the `CancelToken` Esc reaps
    /// either with, and when the shown code expires — the countdown the page
    /// ticks, injected per draw like every other clock.
    device_tx: tokio::sync::mpsc::UnboundedSender<DeviceEvent>,
    device_rx: tokio::sync::mpsc::UnboundedReceiver<DeviceEvent>,
    device_cancel: Option<CancelToken>,
    device_expires: Option<Instant>,
    /// The `/model` picker's fetch results (`docs/llm/llm.md`), and the startup
    /// capability probe's own channel — separate so a concurrently-open picker
    /// can't confuse the results (`docs/llm/reasoning.md`).
    model_tx: tokio::sync::mpsc::UnboundedSender<ModelFetch>,
    model_rx: tokio::sync::mpsc::UnboundedReceiver<ModelFetch>,
    /// The `/usage` page's reads (`docs/slash-commands/usage.md`): one worker per signed-in
    /// subscription reports here, and the token a closed page or a newer
    /// round cancels them with.
    usage_tx: tokio::sync::mpsc::UnboundedSender<usage::UsageResult>,
    usage_rx: tokio::sync::mpsc::UnboundedReceiver<usage::UsageResult>,
    usage_cancel: Option<CancelToken>,
    /// The `/plugins` page's operations (`docs/extensions/plugins.md`): the one job
    /// running reports here; the token Esc, a closed page or the quit stops
    /// it with; and when it began — the page's job clock.
    plugin_tx: tokio::sync::mpsc::UnboundedSender<plugins::PluginResult>,
    plugin_rx: tokio::sync::mpsc::UnboundedReceiver<plugins::PluginResult>,
    plugin_cancel: Option<CancelToken>,
    plugin_job_started: Option<Instant>,
    /// `/worktree`'s git runs (`docs/sessions/worktree.md`): each worker
    /// answers here with the round it was asked under; the token Esc or the
    /// page's close stops a creation with; and the workers that make or
    /// discard a checkout, which the session's end waits for.
    worktree_tx: tokio::sync::mpsc::UnboundedSender<worktree::WorktreeResult>,
    worktree_rx: tokio::sync::mpsc::UnboundedReceiver<worktree::WorktreeResult>,
    worktree_cancel: Option<CancelToken>,
    worktree_workers: Vec<JoinHandle<()>>,
    /// When the `/worktree` page last asked for the repository.
    worktree_read_at: Option<Instant>,
    /// A `/worktree` or `/cd` switch, checked, that the loop ended for: the
    /// session `event_loop::run` starts next.
    next_session: Option<switch::NextSession>,
    /// The probe's sender is kept because a probe is spawned more than
    /// once: at bootstrap, and by a resume whose recorded model has facts
    /// this session never learned (`docs/sessions/session-model.md`).
    probe_tx: tokio::sync::mpsc::UnboundedSender<ProbeFetch>,
    probe_rx: tokio::sync::mpsc::UnboundedReceiver<ProbeFetch>,
    /// Background shells (`docs/tools/background.md`) and subagents
    /// (`docs/agents/agent-tool.md`) — never swapped, because both outlive turns.
    bg_rx: tokio::sync::mpsc::UnboundedReceiver<BgEvent>,
    agent_rx: tokio::sync::mpsc::UnboundedReceiver<AgentEvent>,
    /// MCP server state changes (`docs/extensions/mcp.md`) — never swapped either;
    /// connections outlive turns like background shells.
    mcp_rx: tokio::sync::mpsc::UnboundedReceiver<alter_zero::llm::mcp::McpEvent>,
    /// The text of the MCP prompt a turn waits for
    /// (`docs/extensions/mcp-prompts.md`), and the round the last one was
    /// asked under: an answer to an older one is dropped.
    prompt_tx: tokio::sync::mpsc::UnboundedSender<workers::PromptLoad>,
    prompt_rx: tokio::sync::mpsc::UnboundedReceiver<workers::PromptLoad>,
    prompt_round: u64,
    /// The telemetry ping worker's report (`docs/distribution/telemetry.md`): the UTC day
    /// it delivered and the version the ping carried, which the **loop**
    /// then records in `telemetry.json` — the worker never writes the file,
    /// so it can't race the `/settings` toggle's write. Silent on failure.
    telemetry_tx: tokio::sync::mpsc::UnboundedSender<alter_zero::telemetry::Delivery>,
    telemetry_rx: tokio::sync::mpsc::UnboundedReceiver<alter_zero::telemetry::Delivery>,
    /// The UTC day this **session** last spawned a ping for, successful or
    /// not (`docs/distribution/telemetry.md`). Two jobs: the turn-start rollover check
    /// compares against it and returns without touching the file on the
    /// common path, and it bounds a failing collector to one attempt per day
    /// per session rather than one per turn — the file's `last_ping_day`,
    /// written only on a `2xx`, is still what retries the next launch.
    telemetry_attempted: Option<String>,
    /// The update check worker's report (`docs/distribution/update.md`): the newest
    /// release it found, which the **loop** then records in `update.json`
    /// and announces — the telemetry channel's twin.
    update_tx: tokio::sync::mpsc::UnboundedSender<String>,
    update_rx: tokio::sync::mpsc::UnboundedReceiver<String>,
    /// The UTC day this **session** last spawned a check for, so the
    /// turn-start rollover costs a string compare on the common path.
    update_attempted: Option<String>,
    /// A newer release learned of while a turn was streaming: its card must
    /// not land in the middle of a reply, so it waits here for the loop
    /// bottom to find the session idle (`Session::flush_pending_update_notice`).
    update_notice_pending: Option<String>,
    /// The announcement workers' reports (`docs/distribution/announcements.md`):
    /// what the day's request brought and whether an answer went, which the
    /// **loop** then records in `announcements.json`.
    announcements_tx: tokio::sync::mpsc::UnboundedSender<announcements::AnnouncementsReport>,
    announcements_rx: tokio::sync::mpsc::UnboundedReceiver<announcements::AnnouncementsReport>,
    /// The UTC day this **session** last listed them for.
    announcements_attempted: Option<String>,
    /// The release copies written beside edited built-ins this launch
    /// (`docs/extensions/builtin-updates.md`), until their card is committed — after
    /// the first frame, at a loop bottom with no overlay up and nothing
    /// streaming (`Session::flush_builtin_offers`).
    builtin_offers: Vec<std::path::PathBuf>,
    /// The line to the herdr pane this session runs in (`docs/cli/herdr.md`):
    /// what it is telling herdr and the worker that writes to herdr's
    /// socket. `None` outside herdr — and until bootstrap starts it after
    /// the first frame, so a slow socket can never delay that frame.
    herdr: Option<herdr::HerdrReporter>,
    /// The terminal's title as the session last wrote it
    /// (`docs/screen/terminal-title.md`): carried across a switch to another
    /// directory, so the terminal's own title is saved once and restored once.
    titles: Option<alter_zero::terminal_title::Titles>,
    /// The `@` file-search worker's handle, kept so the thread's lifetime is
    /// tied to the session's. Never joined.
    _file_worker: JoinHandle<()>,

    // ----- registries, the gate, the stores -----
    /// Background shells: the `run_in_background` launches, Ctrl+B hand-offs,
    /// and the shared notice board (`docs/tools/background.md`).
    registry: BackgroundRegistry,
    /// Subagents: the `agent` tool's roster and its threads
    /// (`docs/agents/agent-tool.md`).
    agent_registry: AgentRegistry,
    /// The **mid-turn message queue** (`docs/input/queue.md`): what the user
    /// submitted while a turn was already running, waiting for that turn's
    /// next round boundary. This side pushes; the backend thread drains.
    /// `App::steered` is the mirror the strip renders — and the one that
    /// survives a turn that ended without reading them, which is why the
    /// reclaim at every turn end goes through both.
    steer: alter_zero::steer::SteerQueue,
    /// Background compaction's slot (`docs/context/background-compaction.md`): the
    /// running turn's round tops ask it whether to start, swap in or wait for
    /// a summary; this side writes the summary and answers the swap. Every
    /// backend build attaches this one handle.
    compaction: alter_zero::compaction::CompactionSlot,
    /// The background summary's worker reports here: the summary, or why
    /// there is none.
    compaction_tx: tokio::sync::mpsc::UnboundedSender<workers::CompactionDone>,
    compaction_rx: tokio::sync::mpsc::UnboundedReceiver<workers::CompactionDone>,
    /// The background summary's worker while it writes: its job, its cancel
    /// token and when it started (the strip row's clock).
    compaction_worker: Option<compaction::CompactionWorker>,
    /// The compact hooks' reports from the background summary, held for the
    /// cells above its `Context compacted` line when it lands.
    compaction_hooks: Vec<(String, alter_zero::hooks::HookReport)>,
    /// The conversation epoch the slot was last kept for: a new one lets go
    /// of the slot's whole cycle (`App::history_epoch`).
    compaction_epoch: u64,
    /// The thread title's answers (`docs/screen/thread-title.md`): the
    /// backend's title thread sends here, on a channel of its own — never
    /// the turn's.
    title_tx: tokio::sync::mpsc::UnboundedSender<alter_zero::thread_title::TitleAnswer>,
    title_rx: tokio::sync::mpsc::UnboundedReceiver<alter_zero::thread_title::TitleAnswer>,
    /// The tool-permission gate and this project's saved rules
    /// (`docs/tools/permissions.md`).
    permissions: PermissionStore,
    /// The `AskUserQuestion` gate the modal's answers post on
    /// (`docs/tools/ask.md`) — always present (asking is not a permission), shared
    /// by every backend build.
    ask: alter_zero::ask::AskGate,
    /// The shared task list the task tools operate on
    /// (`docs/tools/task-tools.md`) — the loop syncs it to `App::tasks` after every
    /// history rewind so the model's next `tasklist` agrees with the strip.
    task_registry: alter_zero::tasks::TaskRegistry,
    /// The skills on disk (`docs/extensions/skills.md`) — the set every backend build
    /// offers the `skill` tool over, and the source of the
    /// `<system-reminder>` listing the derived context leads with. Re-walked
    /// as every turn starts and ends ([`Session::rescan_skills`]), so a skill
    /// added mid-session — or written by the agent itself — is live on the
    /// next turn instead of waiting for a restart.
    skill_registry: alter_zero::skills::SkillRegistry,
    /// The subagent definitions on disk (`docs/agents/subagents.md`) — the
    /// `agents/*.md` types a launch resolves `subagent_type` against, and the
    /// source of the agent half of the `<system-reminder>`. Re-walked at
    /// every turn start ([`Session::rescan_agents`]) beside the skills, so a
    /// type added mid-session — or written by the agent itself — is
    /// launchable on the next turn.
    subagents: alter_zero::subagents::SubagentRegistry,
    /// Where plugins are kept (`docs/extensions/plugins.md` *On disk*) — `None` without
    /// a config home, when there is nowhere to install one.
    plugin_store: Option<alter_zero::plugins::PluginStore>,
    /// What the plugins on in this directory add — read at bootstrap and
    /// again after every change the `/plugins` page makes
    /// ([`Session::reload_plugins`]); the skills and agent rescans append
    /// theirs to what the roots hold.
    plugins: alter_zero::plugins::LoadedPlugins,
    /// The user's secrets (`docs/slash-commands/secrets.md`) — the one store the `/secrets`
    /// page edits, the reminder lists and every tool call expands and
    /// redacts with. The same handle the shell registry carries to the
    /// executor, the `!` runner and every backend build.
    secrets: alter_zero::secrets::SecretRegistry,
    /// The MCP servers (`docs/extensions/mcp.md`): every declared server's live
    /// connection state, the tool specs the backend folds in, and the OAuth
    /// flows. Built at every bootstrap, whatever the `/settings` **MCP** row
    /// (seeded by `ALTER_ZERO_MCP`) says — it switches the manager on and off
    /// for the session, so there is always one to switch.
    mcp: alter_zero::llm::mcp::McpManager,
    /// Last personal MCP file checked during this session. A digest keeps
    /// credentials out of the change detector.
    mcp_revision: Option<String>,
    /// What the startup review decides over (`docs/config/config-review.md`):
    /// `trust.json`, the user's hooks file and the project's `.alter-zero`
    /// layer, read once at bootstrap — every review answer and `/hooks` or
    /// `/mcp` toggle records through it, and the hooks the session runs are
    /// its trusted share.
    trust: trust::TrustState,
    /// A `[PROMPT]` from the command line, held while the startup review
    /// asks what may run, so the first turn starts with its answers
    /// (`docs/config/config-review.md`).
    held_prompt: Option<String>,
    /// The `SKILL.md` files whose parse failure has already been raised as a
    /// toast, so the rescan doesn't repeat itself every turn. Re-seeded from
    /// each walk's errors, so a file that is fixed and broken again reports
    /// again (`alter_zero::skills::unreported_errors`).
    reported_skill_errors: std::collections::BTreeSet<std::path::PathBuf>,
    /// The agent definition files whose parse failure has already been raised
    /// as a toast — [`reported_skill_errors`](Self::reported_skill_errors)'s
    /// twin, one feature over (`alter_zero::subagents::unreported_errors`).
    reported_agent_errors: std::collections::BTreeSet<std::path::PathBuf>,
    /// Mirrors history to the `/resume` rollout file (`docs/sessions/resume.md`).
    recorder: SessionRecorder,
    /// The cross-session input history (`docs/input/history-persistence.md`).
    hist_store: InputHistoryStore,
    /// The input history still being read on its thread at startup, until
    /// the first thing that may need it seeds it (`docs/performance/startup.md`,
    /// [`settle_input_history`](Self::settle_input_history)).
    history_load: Option<HistoryLoad>,
    /// Per-turn working-directory snapshots (`docs/sessions/checkpoint.md`).
    checkpoints: CheckpointStore,
    /// Where the `/settings` knobs persist (`settings.json`, this directory's
    /// entry — `docs/config/per-directory-state.md`); `None` disables persistence,
    /// like `config.json`'s path (`docs/config/settings.md`). The live values
    /// themselves live on `App` — one copy, read where they are used; a save
    /// is a read-modify-write over the file itself, moving across only the
    /// key the user cycled, so an `ALTER_ZERO_*` override merged in at startup
    /// never becomes the saved default.
    settings_path: Option<PathBuf>,
    /// The spinner tip walk's position as `tips.json` last recorded it
    /// (`docs/screen/tips.md`): the loop bottom writes the file back only when
    /// `App::tip_cursor` has moved off it, so an ordinary iteration costs an
    /// integer compare and no I/O.
    tips_saved: Option<usize>,

    // ----- the in-flight turn -----
    /// One turn, including any wait for newly approved MCP servers or for an
    /// MCP prompt's text.
    inflight: Option<turn::InFlight>,
    /// Opening hooks for the submitted prompt (docs/slash-commands/goal.md).
    goal_clearance: Option<alter_zero::llm::PromptClearance>,
    /// Backend threads whose turn was interrupted or `/clear`ed: cancelled and
    /// **detached**, swept here when finished. Never joined on the loop — that
    /// was the interrupt-lag freeze (`docs/input/interrupt.md`).
    reaping: Vec<JoinHandle<()>>,
    /// The thread title's request in flight — its cancel token and thread —
    /// replaced by the next message's (`docs/screen/thread-title.md`).
    title_job: Option<(CancelToken, JoinHandle<()>)>,
    /// The conversation recap being written, if any
    /// (`docs/slash-commands/recap.md`).
    recap_job: Option<side_job::SideJob<alter_zero::recap::RecapAnswer>>,
    /// The next message's suggestion being written, if any
    /// (`docs/input/prompt-suggestion.md`).
    suggestion_job: Option<side_job::SideJob<alter_zero::prompt_suggestion::SuggestionAnswer>>,
    /// The folder being read for the directories under a `/cd`, if any
    /// (`docs/sessions/cd.md`).
    folder_read: Option<cd::FolderRead>,
    /// The directory a `/cd` names being looked at, if one is
    /// (`docs/sessions/cd.md`).
    cd_check: Option<cd::DirectoryCheck>,
    /// The files being reset to a rewind's checkpoint, if they are
    /// (`docs/sessions/checkpoint.md`).
    tree_reset: Option<tree::TreeReset>,
    /// The wait for a recap nobody asked for, which the event loop sleeps on
    /// while it runs.
    recap_timer: alter_zero::recap::AwayTimer,

    // ----- odds and ends the boundary has to remember -----
    /// Keeps the last native clipboard selection a copy made alive
    /// (Linux/arboard serves it from a thread tied to the `Clipboard`'s
    /// lifetime). `Session::copy_text` replaces it only with a new one, so a
    /// copy only the terminal took leaves it held. Held only for its `Drop` —
    /// never read (`docs/slash-commands/copy.md`).
    clipboard_lease: Option<ClipboardLease>,
    /// Whether the terminal was resized while an overlay covered the inline
    /// view, which upgrades that return's repaint to a purge rebuild
    /// (invariant 3).
    overlay_resized: bool,
    /// The signature of the framed-view rows currently **flowed** into
    /// scrollback — a screen-tall `/mcp`/`/hooks` page's top,
    /// committed above the live region so the terminal's own scrolling reads
    /// the whole page (`ui::view_flow`, `docs/architecture/view-flow.md`). `None` when
    /// nothing is flowed. The draw tick compares it against the current
    /// state's signature and answers any mismatch — a navigation, a resize,
    /// the close — with the standard purge rebuild, which re-establishes (or
    /// clears) the flow; while it is `Some`, scrollback commits pause
    /// ([`Session::commits_allowed`]) so nothing tears the flowed page.
    flowed_view: Option<u64>,
    /// The working directory: the tasks root, the checkpoint store, the
    /// `/resume` filter, and the footer's `~`-relative form all key off it.
    cwd: PathBuf,
    cwd_display: String,
    /// The directory this run's work in the project started in, which every
    /// per-directory file is keyed on (`docs/config/per-directory-state.md`):
    /// the permission rules, the settings, the `/model` choice, the looks, and
    /// the skills, MCP servers and plugins turned off. The [`cwd`](Self::cwd)
    /// until the session moves within the repository, which leaves it where
    /// it was (`docs/sessions/worktree.md`). A `/cd` out of the repository
    /// starts it again where it lands (`docs/sessions/cd.md`).
    started_in: PathBuf,
    /// Where the session worked before its last move: what `/cd -` goes back
    /// to (`docs/sessions/cd.md`). `None` until a run has moved.
    previous: Option<switch::Place>,
}

/// The live status indicator's clocks, bundled (the impurity kept at the
/// boundary): the pure `App` only ever sees the *computed* durations, via
/// `set_status_times`. See `docs/screen/status-indicator.md`.
pub(crate) struct StatusClocks {
    /// When the turn was submitted — the elapsed timer and the verb's shimmer
    /// phase. `None` when no turn is in flight.
    turn_start: Option<Instant>,
    /// When the current thinking phase began (`None` outside one).
    thinking_start: Option<Instant>,
    /// When the **current running command** (a model `bash` call, set at its
    /// `ToolStart`; or a `!` shell run, set in `Session::run_shell`) began —
    /// cleared when it resolves (`ToolEnd`/`ToolBackgrounded`) and at each turn
    /// start. Drives the delayed `(ctrl+b to run in background)` hint via
    /// `App::set_command_elapsed` (`docs/tools/background.md`).
    command_start: Option<Instant>,
    /// When the event loop started — the epoch of the **animation phase** every
    /// blinking bullet blinks against (`App::set_pulse`, `docs/rendering/tool-pulse.md`).
    /// Unlike the others this is never cleared: one monotonic clock, so a
    /// round's tool cells and its agent tree stay in step, and a background
    /// agent's live cell keeps animating between turns.
    loop_start: Instant,
    /// When a fresh banner last reached the screen — the epoch of the
    /// mascot's animation clock (`App::set_mascot_clock`,
    /// `docs/screen/mascot-animation.md`). Its own reading rather than
    /// `loop_start`, which is taken before the session-start checkpoint and
    /// can be seconds older: the mascot's entrance and greeting are scripted
    /// from the moment the user can see them. Taken by
    /// `Session::enter_from_banner` — at the first frame, a worktree
    /// switch's and on a `/mascot` choice, so the mascot of a banner that
    /// opens a session arrives — and by `Session::greet_from_banner` on
    /// `/clear`, so its fresh banner greets; never by a resize or a rewind,
    /// which only redraw the banner already there and pick the animation up
    /// where it is.
    banner_start: Option<Instant>,
}

impl StatusClocks {
    /// Idle clocks whose animation epoch is **now** — built once, at the top of
    /// the loop. No `Default`: `loop_start` is a real reading, and stamping it
    /// implicitly would let a stray `default()` silently restart every pulse.
    fn started_now() -> Self {
        Self {
            turn_start: None,
            thinking_start: None,
            command_start: None,
            loop_start: Instant::now(),
            banner_start: None,
        }
    }

    /// Start a turn's clocks: the elapsed timer runs, no thinking phase is
    /// open, and no command is running yet (a model `bash` call starts its own
    /// hint clock at its `ToolStart`).
    fn start_turn(&mut self) {
        self.turn_start = Some(Instant::now());
        self.thinking_start = None;
        self.command_start = None;
    }

    /// Stop tracking a finished (or abandoned) turn. `command_start` is left
    /// alone: each resolution path clears it explicitly.
    fn end_turn(&mut self) {
        self.turn_start = None;
        self.thinking_start = None;
    }
}
