//! Live sessions side by side in one terminal — the boundary under the
//! **Agents** page (`docs/sessions/live-sessions.md`).
//!
//! A live session is a whole conversation: its `App`, its backend and its
//! turn, its shells and subagents, its gates, its recorder and checkpoints,
//! and both ends of the channels its workers report on. One is on screen,
//! and that one simply *is* the [`Session`]'s own fields. Every other one is
//! a [`Lane`] parked in [`Lanes`], holding exactly those fields and nothing
//! else. A parked session does not run differently: when one of its
//! channels has an event, the loop swaps it in ([`Session::exchange_lane`]),
//! runs the very handler the session on screen would, with the screen off
//! limits (`offscreen`: no commit, no repaint, no toast, and a frame
//! requester that asks nobody), runs its share of the loop-bottom
//! bookkeeping, and swaps it back out ([`Session::on_lane_wake`]). Switching
//! is that swap without the second half, then the purge rebuild a `/resume`
//! takes (invariant 3) — the conversation coming on screen is repainted
//! from its own history, its in-flight reply included.
//!
//! What belongs to the terminal or to the user rather than to one
//! conversation — the viewport, the input reader, the frame scheduler, the
//! skills, plugins, MCP connections and secrets, the workers behind the
//! pages, the cross-session input history — is the `Session`'s alone and
//! never moves, and `App::exchange_shared` keeps the `App` half of it (the
//! recall list, the `/settings` knobs, the theme, the toast) with whichever
//! conversation is on screen.

use std::collections::HashMap;
use std::path::PathBuf;
use std::task::{Context, Poll};
use std::thread::JoinHandle;
use std::time::Instant;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use alter_zero::agents::{AgentEvent, AgentRegistry};
use alter_zero::app::{
    App, LIVE_SESSIONS_FULL_NOTICE, LiveSessionRow, LiveSessionState, LiveSessions,
    MAX_LIVE_SESSIONS, PathDisplay, StatusVerb, ToastKind, live_session_news,
};
use alter_zero::background::{BackgroundRegistry, BgEvent};
use alter_zero::checkpoint::{self, CheckpointStore};
use alter_zero::permission::PermissionRequest;
use alter_zero::stream::{CancelToken, StreamEvent};
use alter_zero::ui;

use super::compaction::CompactionWorker;
use super::models::{ForkedSession, ModelSession};
use super::permission::PermissionStore;
use super::recorder::SessionRecorder;
use super::workers::CompactionDone;
use super::{Session, config, host};

/// One live session off screen: every field of [`Session`] that belongs to a
/// conversation rather than to the terminal or the user, held while another
/// conversation is on screen. [`Session::exchange_lane`] trades each one with
/// the session's own, which is the whole of a switch.
pub(crate) struct Lane {
    app: App,
    models: ModelSession,
    render: ui::StreamRender,
    agent_render: ui::StreamRender,
    turn_start: Option<Instant>,
    thinking_start: Option<Instant>,
    command_start: Option<Instant>,
    ask_timer: alter_zero::ask::AskTimer,
    bg_clocks: HashMap<String, Instant>,
    agent_clocks: HashMap<String, Instant>,
    agent_thinking_clocks: HashMap<String, Instant>,
    agent_command_clocks: HashMap<String, Instant>,
    agent_expiry: HashMap<String, Instant>,
    tx: UnboundedSender<StreamEvent>,
    reply_rx: UnboundedReceiver<StreamEvent>,
    paste_dir: PathBuf,
    bg_rx: UnboundedReceiver<BgEvent>,
    agent_rx: UnboundedReceiver<AgentEvent>,
    registry: BackgroundRegistry,
    agent_registry: AgentRegistry,
    steer: alter_zero::steer::SteerQueue,
    compaction: alter_zero::compaction::CompactionSlot,
    compaction_tx: UnboundedSender<CompactionDone>,
    compaction_rx: UnboundedReceiver<CompactionDone>,
    compaction_worker: Option<CompactionWorker>,
    compaction_hooks: Vec<(String, alter_zero::hooks::HookReport)>,
    compaction_epoch: u64,
    permissions: PermissionStore,
    ask: alter_zero::ask::AskGate,
    task_registry: alter_zero::tasks::TaskRegistry,
    recorder: SessionRecorder,
    checkpoints: CheckpointStore,
    inflight: Option<(CancelToken, JoinHandle<()>)>,
    /// A turn ended while this session was off screen, and the user has not
    /// been back since — the page's `finished`.
    unseen: bool,
}

impl Lane {
    /// The row this session gives the page.
    fn row(&self) -> LiveSessionRow {
        self.app
            .live_session_row(self.turn_start.map(|start| start.elapsed()), self.unseen)
    }
}

/// What woke the loop for a session off screen: one event off one of its
/// four channels — the same events, handled by the same methods, as the
/// session on screen's.
pub(crate) enum LaneWake {
    /// A streamed reply event ([`Session::on_reply_event`]).
    Reply(StreamEvent),
    /// A background shell's event ([`Session::on_bg_event`]).
    Background(BgEvent),
    /// A subagent's event ([`Session::on_agent_message`]).
    Agent(AgentEvent),
    /// Its background summary landed ([`Session::on_compaction_done`]).
    Compaction(CompactionDone),
}

/// How many channels a parked lane is polled on — [`LaneWake`]'s variants.
const LANE_SOURCES: usize = 4;

/// Every live session in the order they were opened, the one on screen
/// included as an empty slot: its state is the [`Session`]'s own fields.
pub(crate) struct Lanes {
    slots: Vec<Option<Box<Lane>>>,
    /// The slot of the session on screen — always the empty one.
    current: usize,
    /// Where the next poll starts, counted over every parked lane's every
    /// channel: moved past whichever answered, so one session streaming a
    /// long reply never starves another's news — the fairness `next_wake`
    /// keeps among the loop's own sources.
    next_poll: usize,
}

impl Lanes {
    /// One live session — the one on screen.
    pub(crate) fn new() -> Self {
        Self {
            slots: vec![None],
            current: 0,
            next_poll: 0,
        }
    }

    /// How many live sessions there are, the one on screen included.
    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    /// The page's number for the session on screen (from zero).
    pub(crate) const fn current(&self) -> usize {
        self.current
    }

    /// The sessions off screen.
    fn parked(&self) -> impl Iterator<Item = &Lane> {
        self.slots.iter().flatten().map(|lane| &**lane)
    }

    fn parked_mut(&mut self) -> impl Iterator<Item = &mut Lane> {
        self.slots.iter_mut().flatten().map(|lane| &mut **lane)
    }

    /// Take parked lane `index` out of its slot — `None` for the session on
    /// screen or a number past the list. Always put back ([`Self::put`]) or
    /// dropped by [`Self::remove`].
    fn take(&mut self, index: usize) -> Option<Box<Lane>> {
        self.slots.get_mut(index)?.take()
    }

    fn put(&mut self, index: usize, lane: Box<Lane>) {
        self.slots[index] = Some(lane);
    }

    /// Close slot `index` (a parked one), the numbers after it moving up.
    fn remove(&mut self, index: usize) -> Option<Box<Lane>> {
        let lane = self.take(index)?;
        self.slots.remove(index);
        if index < self.current {
            self.current -= 1;
        }
        self.next_poll = 0;
        Some(lane)
    }

    /// The next event off any parked lane's channels — `Pending` while none
    /// has one, every channel polled so each registers its waker.
    pub(crate) fn poll_wake(&mut self, cx: &mut Context<'_>) -> Poll<(usize, LaneWake)> {
        let total = self.slots.len() * LANE_SOURCES;
        for step in 0..total {
            let at = (self.next_poll + step) % total;
            let (index, source) = (at / LANE_SOURCES, at % LANE_SOURCES);
            let Some(lane) = self.slots[index].as_deref_mut() else {
                continue;
            };
            let polled = match source {
                0 => lane.reply_rx.poll_recv(cx).map(|e| e.map(LaneWake::Reply)),
                1 => lane
                    .bg_rx
                    .poll_recv(cx)
                    .map(|e| e.map(LaneWake::Background)),
                2 => lane.agent_rx.poll_recv(cx).map(|e| e.map(LaneWake::Agent)),
                _ => lane
                    .compaction_rx
                    .poll_recv(cx)
                    .map(|e| e.map(LaneWake::Compaction)),
            };
            // A lane holds a sender of each of its channels, so none closes
            // while it is parked: `Ready(None)` is nothing to report.
            if let Poll::Ready(Some(wake)) = polled {
                self.next_poll = (at + 1) % total;
                return Poll::Ready((index, wake));
            }
        }
        Poll::Pending
    }
}

/// The next event for a session off screen, or never while there is none —
/// one of the fair sources the loop's `next_wake` waits on.
pub(crate) async fn next_lane_wake(lanes: &mut Lanes) -> (usize, LaneWake) {
    std::future::poll_fn(|cx| lanes.poll_wake(cx)).await
}

/// Whether two states are the same kind — a working session's elapsed moves
/// with every event, and only a change of kind is worth a frame.
fn same_kind(a: LiveSessionState, b: LiveSessionState) -> bool {
    std::mem::discriminant(&a) == std::mem::discriminant(&b)
}

impl Session<'_> {
    /// Trade every conversation-owned field with `lane`'s, then hand the
    /// user's own `App` state back to whichever `App` is now on the session
    /// (`App::exchange_shared`). Self-inverse: a second call puts both back.
    fn exchange_lane(&mut self, lane: &mut Lane) {
        use std::mem::swap;
        swap(&mut self.app, &mut lane.app);
        self.app.exchange_shared(&mut lane.app);
        swap(&mut self.models, &mut lane.models);
        swap(&mut self.render, &mut lane.render);
        swap(&mut self.agent_render, &mut lane.agent_render);
        swap(&mut self.clocks.turn_start, &mut lane.turn_start);
        swap(&mut self.clocks.thinking_start, &mut lane.thinking_start);
        swap(&mut self.clocks.command_start, &mut lane.command_start);
        swap(&mut self.ask_timer, &mut lane.ask_timer);
        swap(&mut self.bg_clocks, &mut lane.bg_clocks);
        swap(&mut self.agent_clocks, &mut lane.agent_clocks);
        swap(
            &mut self.agent_thinking_clocks,
            &mut lane.agent_thinking_clocks,
        );
        swap(
            &mut self.agent_command_clocks,
            &mut lane.agent_command_clocks,
        );
        swap(&mut self.agent_expiry, &mut lane.agent_expiry);
        swap(&mut self.tx, &mut lane.tx);
        swap(&mut self.reply_rx, &mut lane.reply_rx);
        swap(&mut self.paste_dir, &mut lane.paste_dir);
        swap(&mut self.bg_rx, &mut lane.bg_rx);
        swap(&mut self.agent_rx, &mut lane.agent_rx);
        swap(&mut self.registry, &mut lane.registry);
        swap(&mut self.agent_registry, &mut lane.agent_registry);
        swap(&mut self.steer, &mut lane.steer);
        swap(&mut self.compaction, &mut lane.compaction);
        swap(&mut self.compaction_tx, &mut lane.compaction_tx);
        swap(&mut self.compaction_rx, &mut lane.compaction_rx);
        swap(&mut self.compaction_worker, &mut lane.compaction_worker);
        swap(&mut self.compaction_hooks, &mut lane.compaction_hooks);
        swap(&mut self.compaction_epoch, &mut lane.compaction_epoch);
        swap(&mut self.permissions, &mut lane.permissions);
        swap(&mut self.ask, &mut lane.ask);
        swap(&mut self.task_registry, &mut lane.task_registry);
        swap(&mut self.recorder, &mut lane.recorder);
        swap(&mut self.checkpoints, &mut lane.checkpoints);
        swap(&mut self.inflight, &mut lane.inflight);
    }

    /// Run `work` on parked lane `lane`'s conversation with the screen off
    /// limits: swapped in, `offscreen` set and a frame requester that asks
    /// nobody in place — so whatever the ordinary handlers would paint, commit,
    /// toast or draw is held back, and lives on in the history the switch's
    /// purge rebuild repaints — then swapped back out.
    fn run_offscreen<R>(&mut self, lane: &mut Lane, work: impl FnOnce(&mut Self) -> R) -> R {
        self.exchange_lane(lane);
        std::mem::swap(&mut self.frame, &mut self.offscreen_frame);
        self.offscreen = true;
        let result = work(self);
        self.offscreen = false;
        std::mem::swap(&mut self.frame, &mut self.offscreen_frame);
        self.exchange_lane(lane);
        result
    }

    /// One event for session `index`, off screen: the handler the session on
    /// screen would run, then its share of the loop bottom
    /// ([`Session::after_lane_iteration`]). A turn that ended marks the
    /// session `finished` until the user goes back to it, and a turn that
    /// ended or a prompt that began waiting on them is said in a toast
    /// ([`live_session_news`]).
    pub(crate) fn on_lane_wake(&mut self, index: usize, wake: LaneWake) {
        let Some(mut lane) = self.lanes.take(index) else {
            return;
        };
        let before = lane.row().state;
        self.run_offscreen(&mut lane, |session| {
            match wake {
                LaneWake::Reply(event) => session.on_reply_event(event),
                LaneWake::Background(event) => session.on_bg_event(event),
                LaneWake::Agent(event) => session.on_agent_message(event),
                LaneWake::Compaction(done) => session.on_compaction_done(done),
            }
            session.after_lane_iteration();
        });
        if matches!(before, LiveSessionState::Working(_)) && !lane.app.turn_active() {
            lane.unseen = true;
        }
        let after = lane.row().state;
        self.lanes.put(index, lane);
        if let Some(news) = live_session_news(index, before, after) {
            self.toast(news, ToastKind::Info);
        }
        // A frame only when the page has something new to show: every
        // streamed chunk of a session nobody is looking at must not cost
        // the one on screen a redraw.
        if !same_kind(before, after) {
            self.sync_live_sessions();
            self.frame.schedule_frame();
        }
    }

    /// Tell `App` about every live session — the hint's go-ahead and the
    /// page's rows, in the order they were opened — before each draw, the
    /// clocks' pattern. Never in a headless run, which has no screen to
    /// switch on, so ← stays the cursor's there.
    pub(crate) fn sync_live_sessions(&mut self) {
        if self.headless {
            return;
        }
        let current = self.lanes.current();
        let working = self.clocks.turn_start.map(|start| start.elapsed());
        let rows = (0..self.lanes.len())
            .map(|index| match self.lanes.slots[index].as_deref() {
                Some(lane) => lane.row(),
                None => self.app.live_session_row(working, false),
            })
            .collect();
        self.app
            .set_live_sessions(Some(LiveSessions { rows, current }));
    }

    /// Whether the open page shows a session working — its clock reads in
    /// seconds, so the draw tick keeps a slow frame going for it.
    pub(crate) fn sessions_page_ticking(&self) -> bool {
        self.app.sessions_picker.is_some()
            && self.app.live_sessions().is_some_and(|sessions| {
                sessions
                    .rows
                    .iter()
                    .any(|row| matches!(row.state, LiveSessionState::Working(_)))
            })
    }

    /// Bring every session off screen up to the one on screen's
    /// configuration ([`ModelSession::adopt_config`]) and the Checkpoints
    /// row: an integer compare each at every loop bottom where nothing
    /// changed (`docs/sessions/live-sessions.md` *Configuration*).
    pub(crate) fn keep_lanes_current(&mut self) {
        let checkpoints = self.app.settings().checkpoints_active();
        for lane in self.lanes.parked_mut() {
            lane.models.adopt_config(&self.models);
            lane.checkpoints.set_enabled(checkpoints);
        }
    }

    /// A rule the user just saved in this project — option 2 on a command,
    /// a PowerShell script or an MCP tool — reaches every other live session
    /// too, since "in this project" is where they all run; each one's
    /// waiting requests the rule now covers are approved with it.
    pub(crate) fn share_rule(&mut self, request: &PermissionRequest) {
        for lane in self.lanes.parked_mut() {
            if lane.permissions.learn_rule(request) {
                lane.permissions.approve_covered(&mut lane.app);
            }
        }
    }

    /// Every live session's rollout, the one on screen's included — none of
    /// them is a conversation for `/resume` to offer.
    pub(crate) fn live_rollouts(&self) -> Vec<&std::path::Path> {
        self.recorder
            .active_path()
            .into_iter()
            .chain(
                self.lanes
                    .parked()
                    .filter_map(|lane| lane.recorder.active_path()),
            )
            .collect()
    }

    /// The MCP manager's connections moved (`docs/extensions/mcp.md`): every
    /// session off screen re-checks its tool set too, the one on screen's
    /// rule ([`ModelSession::refresh_mcp`]).
    pub(crate) fn refresh_parked_mcp(&mut self) {
        for lane in self.lanes.parked_mut() {
            lane.models.refresh_mcp();
        }
    }

    /// Whether a session off screen still waits on the startup capability
    /// probe — one opened before it answered. The loop listens for the
    /// answer while any live session does.
    pub(crate) fn lanes_await_probe(&self) -> bool {
        self.lanes.parked().any(|lane| lane.models.probe_pending())
    }

    /// The probe answered: every session off screen still waiting on it
    /// learns the model's facts as the one on screen does
    /// ([`Session::apply_probe_answer`]) — the context window its background
    /// compaction reads among them.
    pub(crate) fn share_probe_answer(
        &mut self,
        provider: &str,
        result: &Result<Vec<alter_zero::llm::ModelEntry>, String>,
    ) {
        for index in 0..self.lanes.len() {
            let Some(mut lane) = self.lanes.take(index) else {
                continue;
            };
            if lane.models.probe_pending() {
                self.run_offscreen(&mut lane, |session| {
                    session.apply_probe_answer(provider, result);
                });
            }
            self.lanes.put(index, lane);
        }
    }

    // ----- the page's three answers -----

    /// `n` on the page: a new session, on screen at once, and the one it was
    /// opened from parked — still running whatever it was running. The new
    /// one is fresh in every way a conversation can be (its own id, temp
    /// tree, rollout, gates, registries and channels) and runs the same
    /// model, settings and permission mode as the one it was opened from
    /// (`docs/sessions/live-sessions.md` *Opening one*).
    pub(crate) fn open_lane(&mut self) -> std::io::Result<()> {
        if self.lanes.len() >= MAX_LIVE_SESSIONS {
            self.toast(LIVE_SESSIONS_FULL_NOTICE, ToastKind::Info);
            return Ok(());
        }
        let mut lane = Box::new(self.new_lane());
        // Its banner is a fresh one: the mascot greets it (the `/clear`
        // rule), and the one going off screen goes to rest with its screen.
        self.exchange_lane(&mut lane);
        lane.unseen = false;
        let outgoing = self.lanes.current;
        self.lanes.put(outgoing, lane);
        self.lanes.slots.push(None);
        self.lanes.current = self.lanes.slots.len() - 1;
        self.came_on_screen();
        // SessionStart(startup) for the new conversation, in the background,
        // as at launch (docs/extensions/hooks.md).
        self.models.fire_session_start();
        self.greet_from_banner();
        self.repaint_conversation()
    }

    /// Build a new live session's conversation state off the one on screen.
    fn new_lane(&self) -> Lane {
        let session_id = host::session_id();
        let session_tmp = config::session_tmp_root(&session_id);
        let scratchpad = config::prepare_scratchpad(&session_tmp);
        let (tx, reply_rx) = tokio::sync::mpsc::unbounded_channel();
        let (bg_tx, bg_rx) = tokio::sync::mpsc::unbounded_channel();
        let (agent_tx, agent_rx) = tokio::sync::mpsc::unbounded_channel();
        let (compaction_tx, compaction_rx) = tokio::sync::mpsc::unbounded_channel();
        // Its own registries and gates, built as bootstrap builds the first
        // session's: the subagents first, which the shells report through.
        let agent_registry = AgentRegistry::new(agent_tx);
        let registry =
            BackgroundRegistry::new(bg_tx, alter_zero::scratchpad::tasks_dir(&session_tmp))
                .with_detach_helper(std::env::current_exe().ok())
                .with_secrets(self.secrets.clone())
                .with_agents(agent_registry.clone());
        // This project's saved rules, and the mode the session on screen is
        // in — a seed, never saved.
        let permissions = PermissionStore::open(&self.cwd, self.permissions.mode());
        if let Some(gate) = permissions.gate() {
            gate.set_scratchpad(scratchpad.clone());
        }
        let ask = alter_zero::ask::AskGate::new();
        let task_registry = alter_zero::tasks::TaskRegistry::new();
        let steer = alter_zero::steer::SteerQueue::new();
        let compaction = alter_zero::compaction::CompactionSlot::new();
        let models = self.models.fork(&ForkedSession {
            session_id: &session_id,
            cwd: &self.cwd,
            scratchpad: scratchpad.as_deref(),
            registry: &registry,
            agents: &agent_registry,
            steer: &steer,
            compaction: &compaction,
            permissions: permissions.gate(),
            ask: Some(&ask),
            tasks: &task_registry,
        });
        let mut recorder = SessionRecorder::new(
            &models.model_name(),
            models.session_selection().cloned(),
            &self.cwd,
            session_id.clone(),
        );
        if let Some(cell) = models.hook_conversation() {
            recorder = recorder.with_conversation(cell);
        }
        // The checkpoint store is the cwd's, shared with every live session:
        // the new one snapshots its starting tree like the first one did, so
        // a backtrack to its first message restores it
        // (docs/sessions/checkpoint.md).
        let mut checkpoints = CheckpointStore::new(
            config::checkpoints_root().as_deref(),
            &self.cwd,
            self.checkpoints.is_capable(),
        );
        checkpoints.set_enabled(self.app.settings().checkpoints_active());
        if checkpoints.init().is_ok()
            && let Some(commit) = checkpoints.snapshot("session start")
        {
            recorder.record_checkpoint(checkpoint::Checkpoint { after: 0, commit });
        }
        let mut app = App::new();
        app.set_clock(host::local_timestamp);
        app.set_local_offset(host::local_offset);
        app.set_path_display(
            PathDisplay::new(self.cwd.clone(), host::home_dir()).with_scratchpad(scratchpad),
        );
        // The model's state as the session it was opened from has it — the
        // same selection runs here.
        app.thinking = self.app.thinking.clone();
        app.speed = self.app.speed.clone();
        app.set_permission_mode(permissions.mode());
        let first_verb_pin = std::env::var("ALTER_ZERO_FIRST_VERB").ok();
        app.seed_status_verbs(StatusVerb::opening_index(
            first_verb_pin.as_deref(),
            u64::from_le_bytes(host::random_bytes::<8>()),
        ));
        app.seed_mascot_motion(u64::from_le_bytes(host::random_bytes::<8>()));
        Lane {
            app,
            models,
            render: ui::StreamRender::new(),
            agent_render: ui::StreamRender::new(),
            turn_start: None,
            thinking_start: None,
            command_start: None,
            ask_timer: alter_zero::ask::AskTimer::new(),
            bg_clocks: HashMap::new(),
            agent_clocks: HashMap::new(),
            agent_thinking_clocks: HashMap::new(),
            agent_command_clocks: HashMap::new(),
            agent_expiry: HashMap::new(),
            tx,
            reply_rx,
            paste_dir: config::paste_store_dir(&session_id),
            bg_rx,
            agent_rx,
            registry,
            agent_registry,
            steer,
            compaction,
            compaction_tx,
            compaction_rx,
            compaction_worker: None,
            compaction_hooks: Vec::new(),
            compaction_epoch: 0,
            permissions,
            ask,
            task_registry,
            recorder,
            checkpoints,
            inflight: None,
            unseen: false,
        }
    }

    /// Enter or a digit on the page: session `index` comes on screen and the
    /// one there is parked, still running whatever it was running. The
    /// screen is rebuilt from the incoming conversation's history — a purge
    /// rebuild, the `/resume` shape, its in-flight reply caught up
    /// (invariant 3).
    pub(crate) fn switch_lane(&mut self, index: usize) -> std::io::Result<()> {
        let Some(mut lane) = self.lanes.take(index) else {
            return Ok(());
        };
        self.exchange_lane(&mut lane);
        // The session going off screen was just seen.
        lane.unseen = false;
        // The one coming on screen runs under the settings the user has now.
        self.models.adopt_config(&lane.models);
        let outgoing = self.lanes.current;
        self.lanes.put(outgoing, lane);
        self.lanes.current = index;
        self.came_on_screen();
        self.repaint_conversation()
    }

    /// `x` on the page: session `index` — never the one on screen, which the
    /// page refuses — stops for good: its turn, shells, subagents and
    /// background summary, its waiting prompts released, `SessionEnd` with
    /// `other`. Its rollout stays on disk for `/resume`.
    pub(crate) fn close_lane(&mut self, index: usize) {
        let Some(mut lane) = self.lanes.remove(index) else {
            return;
        };
        self.run_offscreen(&mut lane, |session| session.stop_conversation("other"));
        drop(lane);
        self.sync_live_sessions();
        self.frame.schedule_frame();
    }

    /// What every arrival on screen needs, a new session's and a switched
    /// one's alike: the caches keyed on a conversation's history generation
    /// start over (two conversations can share a number) and so does the
    /// herdr pane's failed-turn hold, the boundary's injections are made
    /// again for the `App` now on screen, and the pictures and the rows are
    /// this conversation's.
    fn came_on_screen(&mut self) {
        self.transcript.invalidate();
        self.context = ui::ContextCache::new();
        self.herdr_session_switched();
        self.checkpoints
            .set_enabled(self.app.settings().checkpoints_active());
        self.models.refresh_mcp();
        self.sync_setting_availability();
        self.sync_backend_info();
        // The skills, agent types, secrets and servers' instructions as they
        // stand now — a parked session last rendered them at its own turn
        // start, and a new one never has (docs/extensions/skills.md).
        self.sync_listings();
        let instructions = self
            .app
            .settings()
            .project_docs
            .then(|| alter_zero::project_doc::load_user_instructions(&self.cwd))
            .flatten();
        self.app.set_user_instructions(instructions);
        self.app.set_permission_mode(self.permissions.mode());
        self.sync_live_sessions();
        self.frame.schedule_frame();
    }

    /// Stop everything the conversation on the session's fields runs and
    /// end it for the hooks with `reason`: closing a live session (`other`)
    /// and each one off screen at the quit. The turn is cancelled and
    /// detached, never joined (the interrupt-lag freeze); a `!` command's
    /// child gets the quit's bounded window to be reaped.
    pub(crate) fn stop_conversation(&mut self, reason: &str) {
        self.recorder
            .sync(&self.app.history, self.app.history_generation());
        self.stop_inflight();
        self.let_go_of_compaction();
        self.registry.kill_all();
        self.agent_registry.kill_all();
        self.permissions.clear();
        self.ask.clear();
        self.models.end_conversation(reason);
    }

    /// At the quit, every session off screen is stopped the way the one on
    /// screen is ([`Session::stop_conversation`]), and the ids of those that
    /// recorded a conversation come back for the exit hint, in the page's
    /// order.
    pub(crate) fn stop_parked_lanes(&mut self, reason: &str) -> Vec<String> {
        let mut ids = Vec::new();
        for index in 0..self.lanes.len() {
            let Some(mut lane) = self.lanes.take(index) else {
                continue;
            };
            let id = self.run_offscreen(&mut lane, |session| {
                session.stop_conversation(reason);
                (!session.app.history.is_empty())
                    .then(|| session.recorder.session_id().map(str::to_string))
                    .flatten()
            });
            ids.extend(id);
            self.lanes.put(index, lane);
        }
        ids
    }
}
