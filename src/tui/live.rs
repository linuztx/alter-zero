//! Several conversations live in one session: the one on screen, and the
//! others parked out of sight while they work
//! (`docs/sessions/live-conversations.md`).
//!
//! A conversation's state is a set of [`Session`] fields — its `App`, its
//! recorder, its reply channel and turn, its registries, its clocks, its half
//! of the [`ModelSession`](super::models::ModelSession). A parked conversation
//! is the values of those fields, held in a [`Conversation`]; switching swaps
//! them with the `Session`'s, field by field, so every handler goes on reading
//! `self.app` and `self.recorder` as it always did. A parked conversation's
//! events are handled the same way: swapped in over a viewport that paints
//! nowhere ([`Session::with_parked`]), handled by the ordinary handler, and
//! swapped back out.
//!
//! What stays with the screen — the terminal, the stdin reader, the frame
//! scheduler, the pages' workers — and what the process shares — settings,
//! MCP, the permission gate, plugins, skills, trust — never move.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::Instant;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use alter_zero::agents::{AgentEvent, AgentRegistry};
use alter_zero::app::{App, LiveConversation, LiveState, SavedConversation, ToastKind};
use alter_zero::background::{BackgroundRegistry, BgEvent};
use alter_zero::stream::{CancelToken, StreamEvent};
use alter_zero::thread_title::TitleAnswer;
use alter_zero::ui;

use super::Session;
use super::compaction::CompactionWorker;
use super::models::{ConversationHandles, ModelConversation};
use super::recorder::SessionRecorder;
use super::resume::{Titles, list_sessions};
use super::shell::{SHELL_POLL_INTERVAL, SHELL_QUIT_KILL_WINDOW};
use super::workers::{CompactionDone, ProbeFetch};

/// How many of this directory's saved conversations the command center
/// lists, newest first: codex's recent rows.
const SAVED_LISTED: usize = 10;

/// A listing of this directory's saved conversations, for the round the
/// command center asked under.
pub(crate) type SavedListing = (u64, Vec<SavedConversation>);

/// A conversation held off screen: the values of every field of [`Session`]
/// that belongs to one conversation (`docs/sessions/live-conversations.md`
/// *How it works*). The receivers are the loop's to poll
/// (`event_loop::next_parked`); everything else is only ever swapped.
pub(crate) struct Conversation {
    /// The handle a switch to it names, unique among the live ones.
    pub(super) id: u64,
    pub(super) app: App,
    render: ui::StreamRender,
    agent_render: ui::StreamRender,
    toast_deadline: Option<Instant>,
    bg_clocks: HashMap<String, Instant>,
    agent_clocks: HashMap<String, Instant>,
    agent_thinking_clocks: HashMap<String, Instant>,
    agent_command_clocks: HashMap<String, Instant>,
    agent_expiry: HashMap<String, Instant>,
    swept_agent_view: Option<String>,
    /// The status clocks that time this conversation's turn.
    pub(super) turn_start: Option<Instant>,
    thinking_start: Option<Instant>,
    command_start: Option<Instant>,
    tx: UnboundedSender<StreamEvent>,
    pub(super) reply_rx: UnboundedReceiver<StreamEvent>,
    probe_tx: UnboundedSender<ProbeFetch>,
    pub(super) probe_rx: UnboundedReceiver<ProbeFetch>,
    pub(super) bg_rx: UnboundedReceiver<BgEvent>,
    pub(super) agent_rx: UnboundedReceiver<AgentEvent>,
    registry: BackgroundRegistry,
    agent_registry: AgentRegistry,
    steer: alter_zero::steer::SteerQueue,
    compaction: alter_zero::compaction::CompactionSlot,
    compaction_tx: UnboundedSender<CompactionDone>,
    pub(super) compaction_rx: UnboundedReceiver<CompactionDone>,
    compaction_worker: Option<CompactionWorker>,
    compaction_hooks: Vec<(String, alter_zero::hooks::HookReport)>,
    compaction_epoch: u64,
    title_tx: UnboundedSender<TitleAnswer>,
    pub(super) title_rx: UnboundedReceiver<TitleAnswer>,
    ask: alter_zero::ask::AskGate,
    task_registry: alter_zero::tasks::TaskRegistry,
    recorder: SessionRecorder,
    inflight: Option<(CancelToken, JoinHandle<()>)>,
    title_job: Option<(CancelToken, JoinHandle<()>)>,
    pub(super) model: ModelConversation,
}

impl Session<'_> {
    /// Trade the conversation on screen's fields for `conv`'s: afterwards
    /// the `Session` holds the conversation `conv` held, and `conv` the one
    /// that was on screen. The `App`s keep their own process state; the
    /// caller moves it ([`App::adopt_process_state_from`]).
    fn swap_conversation(&mut self, conv: &mut Conversation) {
        use std::mem::swap;
        swap(&mut self.conversation_id, &mut conv.id);
        swap(&mut self.app, &mut conv.app);
        swap(&mut self.render, &mut conv.render);
        swap(&mut self.agent_render, &mut conv.agent_render);
        swap(&mut self.toast_deadline, &mut conv.toast_deadline);
        swap(&mut self.bg_clocks, &mut conv.bg_clocks);
        swap(&mut self.agent_clocks, &mut conv.agent_clocks);
        swap(
            &mut self.agent_thinking_clocks,
            &mut conv.agent_thinking_clocks,
        );
        swap(
            &mut self.agent_command_clocks,
            &mut conv.agent_command_clocks,
        );
        swap(&mut self.agent_expiry, &mut conv.agent_expiry);
        swap(&mut self.swept_agent_view, &mut conv.swept_agent_view);
        swap(&mut self.clocks.turn_start, &mut conv.turn_start);
        swap(&mut self.clocks.thinking_start, &mut conv.thinking_start);
        swap(&mut self.clocks.command_start, &mut conv.command_start);
        swap(&mut self.tx, &mut conv.tx);
        swap(&mut self.reply_rx, &mut conv.reply_rx);
        swap(&mut self.probe_tx, &mut conv.probe_tx);
        swap(&mut self.probe_rx, &mut conv.probe_rx);
        swap(&mut self.bg_rx, &mut conv.bg_rx);
        swap(&mut self.agent_rx, &mut conv.agent_rx);
        swap(&mut self.registry, &mut conv.registry);
        swap(&mut self.agent_registry, &mut conv.agent_registry);
        swap(&mut self.steer, &mut conv.steer);
        swap(&mut self.compaction, &mut conv.compaction);
        swap(&mut self.compaction_tx, &mut conv.compaction_tx);
        swap(&mut self.compaction_rx, &mut conv.compaction_rx);
        swap(&mut self.compaction_worker, &mut conv.compaction_worker);
        swap(&mut self.compaction_hooks, &mut conv.compaction_hooks);
        swap(&mut self.compaction_epoch, &mut conv.compaction_epoch);
        swap(&mut self.title_tx, &mut conv.title_tx);
        swap(&mut self.title_rx, &mut conv.title_rx);
        swap(&mut self.ask, &mut conv.ask);
        swap(&mut self.task_registry, &mut conv.task_registry);
        swap(&mut self.recorder, &mut conv.recorder);
        swap(&mut self.inflight, &mut conv.inflight);
        swap(&mut self.title_job, &mut conv.title_job);
        self.models.swap_conversation(&mut conv.model);
    }

    /// A new conversation, empty and off screen: channels, registries,
    /// queue, compaction slot, ask gate and task list of its own, a backend
    /// built over them on the model the screen's conversation runs, and a
    /// recorder that will create its file at its first record.
    fn fresh_conversation(&mut self) -> Conversation {
        let (tx, reply_rx) = unbounded_channel();
        let (probe_tx, probe_rx) = unbounded_channel();
        let (bg_tx, bg_rx) = unbounded_channel();
        let (agent_tx, agent_rx) = unbounded_channel();
        let (compaction_tx, compaction_rx) = unbounded_channel();
        let (title_tx, title_rx) = unbounded_channel();
        // The same wiring as bootstrap's: the agents first, since a
        // subagent's shell reports to its own agent's queue.
        let agent_registry = AgentRegistry::new(agent_tx);
        let registry = BackgroundRegistry::new(bg_tx, self.tasks_dir.clone())
            .with_detach_helper(self.detach_helper.clone())
            .with_secrets(self.secrets.clone())
            .with_agents(agent_registry.clone());
        let steer = alter_zero::steer::SteerQueue::new();
        let compaction = alter_zero::compaction::CompactionSlot::new();
        let ask = alter_zero::ask::AskGate::new();
        let task_registry = alter_zero::tasks::TaskRegistry::new();
        let model = self.models.new_conversation(ConversationHandles {
            registry: registry.clone(),
            agents: agent_registry.clone(),
            steer: steer.clone(),
            compaction: compaction.clone(),
            ask: (!self.headless).then(|| ask.clone()),
            tasks: task_registry.clone(),
        });
        let recorder = SessionRecorder::new(
            &self.models.model_name(),
            self.models.session_selection().cloned(),
            &self.cwd,
            super::host::session_id(),
        )
        .with_conversation(model.hook_conversation());
        // The reasoning and speed the model offers, as the screen's
        // conversation knows them; the rest of what an `App` is seeded with
        // is the process's, which the switch moves into it.
        let mut app = App::new();
        app.thinking.clone_from(&self.app.thinking);
        app.speed.clone_from(&self.app.speed);
        self.next_conversation_id += 1;
        Conversation {
            id: self.next_conversation_id,
            app,
            render: ui::StreamRender::new(),
            agent_render: ui::StreamRender::new(),
            toast_deadline: None,
            bg_clocks: HashMap::new(),
            agent_clocks: HashMap::new(),
            agent_thinking_clocks: HashMap::new(),
            agent_command_clocks: HashMap::new(),
            agent_expiry: HashMap::new(),
            swept_agent_view: None,
            turn_start: None,
            thinking_start: None,
            command_start: None,
            tx,
            reply_rx,
            probe_tx,
            probe_rx,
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
            title_tx,
            title_rx,
            ask,
            task_registry,
            recorder,
            inflight: None,
            title_job: None,
            model,
        }
    }

    /// Run `f` with the parked conversation at `index` swapped in, out of
    /// sight: over a viewport that paints nowhere, a frame requester nobody
    /// draws for, and none of the screen's flow — so its handlers run whole
    /// and the screen shows none of it. Its `App` holds the process state
    /// while it runs. Everything is put back, the same way, before this
    /// returns.
    pub(super) fn with_parked<R>(&mut self, index: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let mut parked = std::mem::take(&mut self.parked);
        let conv = &mut parked[index];
        self.swap_conversation(conv);
        self.app.adopt_process_state_from(&mut conv.app);
        std::mem::swap(&mut *self.term, &mut self.offscreen);
        std::mem::swap(&mut self.frame, &mut self.idle_frame);
        let flowed_view = self.flowed_view.take();
        let overlay_resized = std::mem::take(&mut self.overlay_resized);
        self.out_of_sight = true;

        let out = f(self);

        self.out_of_sight = false;
        self.overlay_resized = overlay_resized;
        self.flowed_view = flowed_view;
        std::mem::swap(&mut self.frame, &mut self.idle_frame);
        std::mem::swap(&mut *self.term, &mut self.offscreen);
        self.swap_conversation(conv);
        self.app.adopt_process_state_from(&mut conv.app);
        // The handler may have parked or closed nothing: the list is as it
        // was, and anything `f` pushed joins it.
        let pushed = std::mem::replace(&mut self.parked, parked);
        self.parked.extend(pushed);
        out
    }

    /// The parked conversation `id`'s place in the list.
    fn parked_index(&self, id: u64) -> Option<usize> {
        self.parked.iter().position(|conv| conv.id == id)
    }

    /// Whether the conversation on screen would go on without the user: its
    /// turn, an agent or a shell of its own runs, or one of its prompts
    /// waits — what leaving it parks rather than closes.
    fn conversation_works(&self) -> bool {
        self.inflight.is_some() || self.app.live_summary(0, None).state != LiveState::Ready
    }

    /// End the conversation swapped in, as a quit ends it: its last records
    /// written and its file let go, its turn, title request and background
    /// summary stopped, its shells and agents killed, and its `SessionEnd`
    /// fired with `reason`.
    pub(crate) fn wind_down_conversation(&mut self, reason: &str) {
        self.sync_rollout();
        // Another alter-zero's R takes the file now, not after the hooks
        // below (docs/sessions/session-lock.md).
        self.recorder.let_go();
        // Stop the turn without `join()`ing it (the interrupt-lag freeze),
        // but give a `!` command's runner a bounded window to kill its
        // child, which is a process of its own and would outlive us.
        if let Some((cancel, handle)) = self.inflight.take() {
            cancel.cancel();
            if self.app.status().is_some_and(|status| status.shell) {
                let deadline = Instant::now() + SHELL_QUIT_KILL_WINDOW;
                while !handle.is_finished() && Instant::now() < deadline {
                    std::thread::sleep(SHELL_POLL_INTERVAL / 2);
                }
            }
            self.reaping.push(handle);
        }
        self.let_go_of_compaction();
        self.stop_title_job();
        // Synchronous group kills, so nothing of it is orphaned
        // (docs/tools/background.md); the agents observe the cancel.
        self.registry.kill_all();
        self.agent_registry.kill_all();
        // After the turn and the agents stopped, so none of their hooks
        // lands after the end (docs/extensions/hooks.md).
        self.end_shown_conversation(reason);
    }

    /// Take the conversation on screen off it for `arriving`, which takes
    /// its place: the one leaving is parked while it works and closed when
    /// it does not (`docs/sessions/live-conversations.md`).
    fn step_aside(&mut self, mut arriving: Conversation) {
        let working = self.conversation_works();
        if !working {
            self.wind_down_conversation("resume");
        }
        self.swap_conversation(&mut arriving);
        self.app.adopt_process_state_from(&mut arriving.app);
        // `arriving` holds the conversation that left; a closed one is let
        // go with it.
        if working {
            self.parked.push(arriving);
        }
    }

    /// The screen catches up with the conversation now on it: the caches
    /// keyed on an `App`'s history drop what they held of the one before,
    /// its backend catches up with any knob changed while it was parked,
    /// the footer names its model, and the whole screen is rebuilt from it
    /// (a purge rebuild, AGENTS.md invariant 3).
    fn after_switch(&mut self) -> io::Result<()> {
        self.transcript.forget_history();
        self.context.release();
        self.models.ensure_current();
        self.sync_backend_info();
        self.publish_conversations();
        self.overlay_resized = false;
        self.repaint_active_view()
    }

    /// Tell the screen's `App` how every parked conversation is doing, and
    /// toast what changed that the user should hear: one starting to wait
    /// for them, or one finishing.
    pub(crate) fn publish_conversations(&mut self) {
        let list: Vec<LiveConversation> = self
            .parked
            .iter()
            .map(|conv| {
                conv.app
                    .live_summary(conv.id, conv.turn_start.map(|start| start.elapsed()))
            })
            .collect();
        if let Some(notice) = self.app.set_other_conversations(list) {
            self.toast(notice, ToastKind::Info);
            self.frame.schedule_frame();
        } else if self.app.agent_center.is_some() {
            self.frame.schedule_frame();
        }
    }

    /// The parked conversations' summaries, read again for a frame of the
    /// open command center, whose times move with the clock.
    pub(crate) fn refresh_conversations(&mut self) {
        if self.app.agent_center.is_some() && !self.parked.is_empty() {
            let list: Vec<LiveConversation> = self
                .parked
                .iter()
                .map(|conv| {
                    conv.app
                        .live_summary(conv.id, conv.turn_start.map(|start| start.elapsed()))
                })
                .collect();
            if let Some(notice) = self.app.set_other_conversations(list) {
                self.toast(notice, ToastKind::Info);
            }
        }
    }

    /// Enter on another live conversation in the command center: it takes
    /// the screen, and the one leaving is parked or closed. One that ended
    /// since the page drew it is no longer there to switch to.
    pub(crate) fn switch_conversation(&mut self, id: u64) -> io::Result<()> {
        let Some(index) = self.parked_index(id) else {
            return Ok(());
        };
        let arriving = self.parked.remove(index);
        self.step_aside(arriving);
        self.after_switch()
    }

    /// Open the saved conversation at `path` beside the ones live here — a
    /// `/resume` pick, or Enter on a saved row in the command center
    /// (`docs/sessions/live-conversations.md`). A conversation already live
    /// here is switched to, never locked a second time; a failed read
    /// leaves everything as it was, under a red notice. Whether another
    /// conversation took the screen, which was then rebuilt.
    pub(crate) fn open_conversation(&mut self, path: PathBuf) -> io::Result<bool> {
        if self.recorder.active_path() == Some(path.as_path()) {
            return Ok(false);
        }
        if let Some(id) = self
            .parked
            .iter()
            .find(|conv| conv.recorder.active_path() == Some(path.as_path()))
            .map(|conv| conv.id)
        {
            self.switch_conversation(id)?;
            return Ok(true);
        }
        // The lock before the read, so what is read is what this process
        // will extend (the `/resume` pick's rule, docs/sessions/session-lock.md).
        let lock = super::session_lock::acquire(&path);
        let Some(rollout) = super::resume::read_rollout(&path) else {
            self.commit_error_notice(&format!("Failed to load session: {}", path.display()));
            return Ok(false);
        };
        let arriving = self.fresh_conversation();
        self.step_aside(arriving);
        // The working tree is put back to the conversation's checkpoint only
        // when no other conversation is live to be working on it.
        let alone = self.parked.is_empty();
        let resumed = match lock {
            Ok(lock) => Some(self.take_conversation(path, rollout, lock, alone)),
            Err(super::session_lock::OpenElsewhere) => {
                self.show_read_only(path, rollout.items, rollout.title);
                None
            }
        };
        self.after_switch()?;
        if let Some(resumed) = resumed {
            self.toast_resumed(resumed);
        }
        Ok(true)
    }

    /// `x` on a parked conversation whose turn runs: the turn stops, as Esc
    /// stops one on screen. Its agents and shells run on, as they do there.
    pub(crate) fn stop_conversation(&mut self, id: u64) -> io::Result<()> {
        let Some(index) = self.parked_index(id) else {
            return Ok(());
        };
        let stopped = self.with_parked(index, |session| {
            let stopped = if session.app.turn_active() {
                session.interrupt_turn()
            } else {
                Ok(())
            };
            session.after_conversation_iteration();
            stopped
        });
        self.publish_conversations();
        stopped
    }

    /// `x` on any other parked conversation: it ends, as a quit would end
    /// it, and is a saved conversation from then on.
    pub(crate) fn close_conversation(&mut self, id: u64) {
        let Some(index) = self.parked_index(id) else {
            return;
        };
        self.with_parked(index, |session| session.wind_down_conversation("resume"));
        self.parked.remove(index);
        self.publish_conversations();
    }

    /// End every parked conversation, each swapped in — the quit's share
    /// of [`Session::wind_down`] beyond the conversation on screen.
    pub(crate) fn wind_down_parked(&mut self, reason: &str) {
        for index in 0..self.parked.len() {
            self.with_parked(index, |session| session.wind_down_conversation(reason));
        }
        self.parked.clear();
    }

    /// Approve every waiting request the gate's rules now cover — a standing
    /// rule just granted, a looser mode — the parked conversations' as well
    /// as the screen's: the posture is the process's, so a rule reaches
    /// every conversation it covers.
    pub(crate) fn approve_covered_everywhere(&mut self) {
        self.permissions.approve_covered(&mut self.app);
        if self.parked.is_empty() {
            return;
        }
        for conv in &mut self.parked {
            self.permissions.approve_covered(&mut conv.app);
        }
        self.publish_conversations();
    }

    /// List this directory's saved conversations for the command center on
    /// a worker: the newest few not live here, under the round the page
    /// opened with ([`App::set_saved_conversations`]).
    pub(crate) fn list_saved_conversations(&self) {
        let round = self.app.saved_round();
        let root = self.recorder.root().map(Path::to_path_buf);
        let cwd = self.cwd.display().to_string();
        let titles = Titles::shown(self.app.settings().thread_title);
        let live: Vec<PathBuf> = std::iter::once(&self.recorder)
            .chain(self.parked.iter().map(|conv| &conv.recorder))
            .filter_map(|recorder| recorder.active_path().map(Path::to_path_buf))
            .collect();
        let tx = self.saved_tx.clone();
        std::thread::spawn(move || {
            let saved = list_sessions(root.as_deref(), None, titles)
                .into_iter()
                .filter(|summary| summary.cwd == cwd && !live.contains(&summary.path))
                .take(SAVED_LISTED)
                .map(|summary| SavedConversation {
                    title: summary.name().to_string(),
                    age_secs: summary.updated_secs,
                    path: summary.path,
                })
                .collect();
            let _ = tx.send((round, saved));
        });
    }

    /// This directory's saved conversations, listed: the open page takes
    /// them, unless it asked again since.
    pub(crate) fn on_saved_listing(&mut self, (round, saved): SavedListing) {
        self.app.set_saved_conversations(round, saved);
        if self.app.agent_center.is_some() {
            self.frame.schedule_frame();
        }
    }
}
