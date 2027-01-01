//! The built-in offline backend: [`DummyAi`].
//!
//! It is the demo's stand-in for a real model and the only backend
//! `scripts/smoke.sh` can drive deterministically, so every UI feature that a
//! provider would otherwise be needed to exercise has a scripted turn here.
//! The split keeps those jobs apart:
//!
//! - `scenario` — the registry: which demo a prompt selects. **Adding a demo
//!   is one entry there plus its turn function** (`docs/testing/dummy-backend.md`).
//! - `script` — the canned replies and the streaming primitives.
//! - `turns` — the **pure** scripted turns (`Cue → Vec<StreamEvent>`),
//!   unit-testable event-by-event.
//! - `gated` — the turns that *ask*, blocking on the permission gate the way
//!   a real backend's tool thread does (`docs/tools/permissions.md`).
//! - `title` — the conversation's title, picked from the latest message
//!   (`docs/screen/thread-title.md`).
//! - `recap` — where the conversation stands, for `/recap`
//!   (`docs/slash-commands/recap.md`).
//! - `suggestion` — the next demo to try, dim in the empty box
//!   (`docs/input/prompt-suggestion.md`).
//!
//! This module holds only the driver: select the scenario for the prompt, then
//! either play its script back with the delays that make streaming visible, or
//! hand a gated demo the channel and let it ask.

use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedSender;

use crate::context::ContextMessage;
use crate::llm::agent::{AppCall, PendingInput};
use crate::llm::recap::NO_RECAP;
use crate::llm::secret_exec::run_with_secrets;
use crate::llm::skill::{SkillRun, SkillStarter, SkillStarts};
use crate::prompt_suggestion::{SuggestionAnswer, SuggestionRequest};
use crate::recap::{NoRecap, RecapAnswer, RecapRequest};
use crate::thread_title::{TitleAnswer, TitleRequest};

use self::scenario::{Cue, Play, Stage, StartedSkill};
use super::{CancelToken, ReplySource, StreamEvent};

pub(super) mod agent;
mod gated;
pub(super) mod recap;
pub(super) mod scenario;
pub(super) mod script;
pub(super) mod suggestion;
pub(super) mod title;
mod turns;

pub use self::script::{MARKDOWN_TOUR, TOKEN_MAX_CHARS, chunks, dummy_response, image_ack, tokens};
pub use self::turns::AGENT_DELAY;

/// The full ordered sequence of events for one dummy turn — the **pure** twin
/// of [`DummyAi::spawn`], and the entry point every offline test drives.
///
/// The scenario registry picks the turn (`docs/testing/dummy-backend.md`): a "table"
/// prompt streams the markdown-table demo, an "agents" prompt the subagent
/// group, a "parallel" prompt the vivid three-`Bash` batch, `/compact`'s
/// request a text-only summary, and anything else the default turn — half the
/// reply, a thinking phase, a `Read`+`Bash` batch, the rest of the reply.
///
/// No gate and no registry are in play here, so the gated, asked and agent
/// demos are skipped and *every* prompt resolves to a script. Deterministic,
/// so a turn's whole event order is unit-testable; [`DummyAi`] plays the same
/// script back with delays.
#[must_use]
pub fn turn_events(prompt: &str, image_count: usize) -> Vec<StreamEvent> {
    let cue = Cue::new(prompt, image_count);
    match scenario::select(&cue, false, false, false).play {
        Play::Script(script) => script(&cue),
        // Unreachable: selecting with nothing attached skips every gated,
        // asked and agent entry. Answering with the default turn beats
        // panicking.
        Play::Gated(_) | Play::Asked(_) | Play::Agent(_) => turns::tools_turn(&cue),
    }
}

/// How long [`DummyAi`] waits after a turn starts before streaming its first
/// chunk — so the status indicator (the spinner, the ticking elapsed timer, and
/// the `↑ N tokens` count for the just-sent user message) is visible *before*
/// any reply text appears. The status animates during this pause because the
/// draw loop re-arms a frame every 32ms while a turn is active (see `main.rs`),
/// and an Esc reaps the thread promptly (the wait is an interruptible
/// `nap`). Configurable per backend via [`DummyAi::with_startup_delay`] (the
/// app reads `ALTER_ZERO_STARTUP_DELAY_MS`; tests use a short delay).
pub const STARTUP_DELAY: Duration = Duration::from_secs(3);

/// Delay between streamed chunks. Small enough to feel responsive, large
/// enough that the word-by-word reveal is visible. The default of
/// [`DummyAi::with_chunk_delay`], which the app overrides from
/// `ALTER_ZERO_CHUNK_DELAY_MS` to mimic a slow model (`docs/architecture/slow-stream.md`).
pub const CHUNK_DELAY: Duration = Duration::from_millis(45);

/// How long a dummy tool "runs" — the pause between its `ToolStart` and
/// `ToolEnd` — so the blue running state is visible before it resolves.
pub const TOOL_DELAY: Duration = Duration::from_millis(450);

/// How long each frame of a scripted terminal screen holds before the next
/// replaces it — slow enough to watch a progress bar move in place.
pub const SCREEN_FRAME_DELAY: Duration = Duration::from_millis(250);

/// Delay after `ThinkingStart` and after each `ThinkingChunk`, so the
/// reasoning trickles — visibly, in the live block (`docs/rendering/thinking-stream.md`)
/// — and the token tally ticks while the model "thinks". The phase's total
/// length is one step per event — `(1 + chunks) × THINK_CHUNK_DELAY` (≈2s for
/// the canned reasoning's twelve words), long enough that `Thinking for Ns`
/// ticks from 0s.
pub const THINK_CHUNK_DELAY: Duration = Duration::from_millis(150);

/// The built-in canned-reply backend used by the demo.
#[derive(Debug, Clone)]
pub struct DummyAi {
    /// Pause before the first streamed event so the status indicator shows
    /// first ([`STARTUP_DELAY`] by default; the app overrides it from
    /// `ALTER_ZERO_STARTUP_DELAY_MS`, tests use a short value).
    startup_delay: Duration,
    /// Pause after every streamed piece of reply text (and each live tool
    /// output line) — [`CHUNK_DELAY`] by default; the app overrides it from
    /// `ALTER_ZERO_CHUNK_DELAY_MS`, which is how the offline backend mimics
    /// a model streaming a few tokens a second (`docs/architecture/slow-stream.md`).
    chunk_delay: Duration,
    /// Whether the demos take their pauses ([`Pace`]): they do unless the
    /// chunk delay is zero or a test plays them unpaced.
    pub(in crate::stream) pace: Pace,
    /// The shared tool-permission gate, when the app attached one — lets the
    /// **offline** dummy drive the whole approval round trip for a prompt
    /// mentioning "permission" (`docs/tools/permissions.md`, `smoke.sh` Phase 55).
    permissions: Option<crate::permission::PermissionGate>,
    /// The shared ask gate, when the app attached one — lets the offline
    /// dummy drive the whole `AskUserQuestion` round trip for a prompt
    /// mentioning "ask" + "question" (`docs/tools/ask.md`).
    ask: Option<crate::ask::AskGate>,
    /// The shared subagent registry, when the app attached one — the channel
    /// the "subagent" demo streams a launched agent's own round on, so the
    /// agent **session view** is drivable offline
    /// (`docs/agents/agent-view-streaming.md`).
    agents: Option<crate::agents::AgentRegistry>,
    /// The session's mid-turn message queue (`docs/input/queue.md`), so the whole
    /// round trip is drivable offline: a scripted turn takes what the user
    /// queued once each **tool round resolves** — its batch's last call, the
    /// dummy's honest stand-in for a real round boundary — and announces it with
    /// [`StreamEvent::Steered`] exactly as `run_agent` does.
    steer: crate::steer::SteerQueue,
    /// The session's background registry, when the app attached one — its
    /// **notice board** is read at the same round boundaries the queue is,
    /// each note announced with [`StreamEvent::NoticeDelivered`] as
    /// `run_agent` announces it, so a background notice that lands mid-turn
    /// settles in the offline demo exactly as it does live
    /// (`docs/tools/background.md`).
    background: Option<crate::background::BackgroundRegistry>,
    /// The session's scratchpad, when it has one — where the scratchpad demo
    /// writes, so its calls fold into the collapsed group as they would live
    /// (`docs/tools/tool-groups.md` *Scratchpad edits*).
    scratchpad: Option<std::path::PathBuf>,
    /// The session's skills, when the app attached them: a message that opens
    /// with one's `/name` loads it as it would live
    /// (`docs/input/slash-skills.md`).
    skills: Option<crate::skills::SkillRegistry>,
    /// The session's MCP servers, when the app attached them: those skills
    /// may be theirs (`docs/extensions/mcp-skills.md`).
    mcp: Option<crate::llm::mcp::McpManager>,
}

impl Default for DummyAi {
    fn default() -> Self {
        Self {
            startup_delay: STARTUP_DELAY,
            chunk_delay: CHUNK_DELAY,
            pace: Pace::WATCHED,
            permissions: None,
            ask: None,
            agents: None,
            steer: crate::steer::SteerQueue::new(),
            background: None,
            scratchpad: None,
            skills: None,
            mcp: None,
        }
    }
}

impl DummyAi {
    /// The default dummy: a [`STARTUP_DELAY`] pause before streaming.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A dummy with a custom pre-stream pause — the app threads
    /// `ALTER_ZERO_STARTUP_DELAY_MS` through here, and tests pass a short delay.
    #[must_use]
    pub fn with_startup_delay(startup_delay: Duration) -> Self {
        Self {
            startup_delay,
            ..Self::default()
        }
    }

    /// A dummy pacing its reply at `chunk_delay` per streamed piece — the app
    /// threads `ALTER_ZERO_CHUNK_DELAY_MS` through here so the demo streams
    /// as slowly as a struggling model, and the smoke suite drives the
    /// inline pipeline at that pace (`docs/architecture/slow-stream.md`).
    ///
    /// Zero is for a run nobody watches (`alter-zero -p`): it takes the
    /// demos' other pauses out too (`Pace`), the thinking and the tool that
    /// "runs" among them. The startup delay is a knob of its own and stays.
    #[must_use]
    pub fn with_chunk_delay(mut self, chunk_delay: Duration) -> Self {
        self.chunk_delay = chunk_delay;
        if chunk_delay.is_zero() {
            self.pace = Pace::UNPACED;
        }
        self
    }

    /// The same dummy with every demo's pauses taken out ([`Pace`]) — for a
    /// test that asserts what a demo *does*, so its outcome never waits on
    /// how loaded the machine running it is.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn unpaced(mut self) -> Self {
        self.pace = Pace::UNPACED;
        self
    }

    /// Tell the dummy the session's scratchpad, where its scratchpad demo
    /// writes (`docs/tools/tool-groups.md` *Scratchpad edits*).
    #[must_use]
    pub fn with_scratchpad(mut self, dir: Option<std::path::PathBuf>) -> Self {
        self.scratchpad = dir;
        self
    }

    /// Attach the session's skills, so a message that opens with one's
    /// `/name` starts it (`docs/input/slash-skills.md`).
    #[must_use]
    pub fn with_skills(mut self, registry: crate::skills::SkillRegistry) -> Self {
        self.skills = Some(registry);
        self
    }

    /// Attach the session's MCP servers, so a skill of theirs is started by
    /// its name too.
    #[must_use]
    pub fn with_mcp(mut self, servers: crate::llm::mcp::McpManager) -> Self {
        self.mcp = Some(servers);
        self
    }

    /// Attach the session's permission gate, so a prompt mentioning
    /// "permission" plays the scripted `Write` approval — the offline mirror of
    /// what a real backend's `write` call does (`docs/tools/permissions.md`).
    #[must_use]
    pub fn with_permissions(mut self, gate: crate::permission::PermissionGate) -> Self {
        self.permissions = Some(gate);
        self
    }

    /// Attach the session's ask gate, so a prompt mentioning "ask" and
    /// "question" plays the scripted `AskUserQuestion` round trip — the
    /// offline mirror of the real tool (`docs/tools/ask.md`).
    #[must_use]
    pub fn with_ask(mut self, gate: crate::ask::AskGate) -> Self {
        self.ask = Some(gate);
        self
    }

    /// Attach the session's subagent registry, enabling the "subagent" demo:
    /// the launched agent's own round streams on that channel, which is what
    /// makes the agent session view drivable with no network
    /// (`docs/agents/agent-view-streaming.md`).
    #[must_use]
    pub fn with_agents(mut self, registry: crate::agents::AgentRegistry) -> Self {
        self.agents = Some(registry);
        self
    }

    /// Attach the session's mid-turn message queue, so a scripted turn takes
    /// what the user queued into it once its tool round resolves — the
    /// offline mirror of a real round boundary (`docs/input/queue.md`).
    #[must_use]
    pub fn with_steer(mut self, queue: crate::steer::SteerQueue) -> Self {
        self.steer = queue;
        self
    }

    /// Attach the session's background registry, so a scripted turn reads its
    /// notice board once its tool round resolves — the offline mirror of the
    /// real agent's round-top take (`docs/tools/background.md`).
    #[must_use]
    pub fn with_background(mut self, registry: crate::background::BackgroundRegistry) -> Self {
        self.background = Some(registry);
        self
    }
}

impl ReplySource for DummyAi {
    /// Pauses for the startup delay, then plays the scenario the prompt selects
    /// (`docs/testing/dummy-backend.md`).
    ///
    /// A **scripted** one is [`turn_events`]' list, replayed with the delays
    /// that make streaming visible: the reply word-by-word ([`CHUNK_DELAY`]
    /// between words) with a parallel batch interleaved — announced up front,
    /// so the not-yet-run calls show `⎿ Waiting…` while the front one runs —
    /// pausing [`TOOL_DELAY`] after each `ToolStart` so the running state shows
    /// before it resolves, ending in [`StreamEvent::StreamDone`]. A **gated**
    /// one instead streams as it goes, blocking on the attached permission gate
    /// for each call's answer (`docs/tools/permissions.md`); it is only ever selected
    /// when [`with_permissions`](DummyAi::with_permissions) supplied a gate.
    ///
    /// Either way it stops early — sending nothing further — if `cancel` is
    /// tripped or the receiver has hung up. With `images` attached the reply
    /// opens with an acknowledgement (the dummy has no vision; see
    /// `docs/input/image-paste.md`).
    fn spawn(
        &self,
        prompt: String,
        images: Vec<PathBuf>,
        _context: Vec<ContextMessage>, // canned replies — no context to use
        tx: UnboundedSender<StreamEvent>,
        cancel: CancelToken,
    ) -> JoinHandle<()> {
        let mut dummy = self.clone();
        // The dummy can't read the files, only acknowledge how many arrived.
        let image_count = images.len();
        let messages = self.steer.take_opening(&prompt);
        thread::spawn(move || {
            // Pause before streaming so the status indicator is visible first
            // (interruptibly — an Esc during the wait reaps the thread at once).
            nap(dummy.startup_delay, &cancel);
            if cancel.is_cancelled() {
                return;
            }
            let pace = dummy.pace;
            let cue = Cue::new(&prompt, image_count)
                .with_scratchpad(dummy.scratchpad.take())
                .with_skills(dummy.start_skills(&messages, &cancel));
            let replay =
                |events| dummy.replay(events, &tx, &cancel, |delay| pace.nap(delay, &cancel));
            let Self {
                permissions,
                ask,
                agents,
                ..
            } = &dummy;
            match scenario::select(&cue, permissions.is_some(), ask.is_some(), agents.is_some())
                .play
            {
                // A gated demo asks, blocking on the permission gate exactly
                // as a real backend's tool thread does, and streams as it
                // resolves. Selection only offers one when the gate was
                // attached, so the fallback arm is unreachable by
                // construction; a script is the safe answer.
                Play::Gated(play) => match permissions {
                    Some(gate) => play(&Stage {
                        gate,
                        tx: &tx,
                        cancel: &cancel,
                        pace,
                    }),
                    None => replay(turns::tools_turn(&cue)),
                },
                // The ask demo raises the question modal and blocks on the
                // ask gate the same way (`docs/tools/ask.md`).
                Play::Asked(play) => match ask {
                    Some(gate) => play(&scenario::AskStage {
                        gate,
                        tx: &tx,
                        cancel: &cancel,
                        pace,
                    }),
                    None => replay(turns::tools_turn(&cue)),
                },
                // The subagent demo streams on the agent channel too, from
                // the launched agent's own thread (docs/agents/agent-view-streaming.md).
                Play::Agent(play) => match agents {
                    Some(registry) => play(&scenario::AgentStage {
                        agents: registry,
                        tx: &tx,
                        cancel: &cancel,
                        // A subagent's own call asks on the same gate the
                        // main turn's does; `None` when permissions are off
                        // (docs/tools/permissions.md).
                        gate: permissions.as_ref(),
                        pace,
                    }),
                    None => replay(turns::tools_turn(&cue)),
                },
                Play::Script(script) => replay(script(&cue)),
            }
        })
    }

    /// The dummy's placeholder model id (a real backend reports its real one).
    fn model_name(&self) -> String {
        "dummy_model_name".to_string()
    }

    /// Names the demo's conversation `title::TITLE_DELAY` after the message
    /// — inside the reply's startup pause, so the title shows first — from
    /// the latest message's words (`title::demo_title`). A prompt its hook
    /// demo refuses is never titled, as a real backend's refused prompt
    /// never is.
    fn spawn_thread_title(
        &self,
        request: TitleRequest,
        tx: UnboundedSender<TitleAnswer>,
        cancel: CancelToken,
    ) -> Option<JoinHandle<()>> {
        let pace = self.pace;
        Some(thread::spawn(move || {
            if scenario::blocks_prompt(&Cue::new(request.latest(), 0)) {
                return;
            }
            pace.nap(title::TITLE_DELAY, &cancel);
            if cancel.is_cancelled() {
                return;
            }
            let _ = tx.send(TitleAnswer {
                round: request.round(),
                title: title::demo_title(&request),
            });
        }))
    }

    /// Recaps the demo's conversation `recap::DEMO_RECAP_DELAY` after it is
    /// asked (`recap::demo_recap`).
    fn spawn_recap(
        &self,
        request: RecapRequest,
        tx: UnboundedSender<RecapAnswer>,
        cancel: CancelToken,
    ) -> Option<JoinHandle<()>> {
        let pace = self.pace;
        Some(thread::spawn(move || {
            pace.nap(recap::DEMO_RECAP_DELAY, &cancel);
            let _ = tx.send(RecapAnswer {
                round: request.round(),
                recap: recap::demo_recap(&request).ok_or_else(|| NoRecap {
                    reason: NO_RECAP.to_string(),
                    try_again: false,
                }),
                usage: None,
            });
        }))
    }

    /// Suggests the next demo `suggestion::SUGGESTION_DELAY` after it is asked
    /// (`suggestion::demo_suggestion`).
    fn spawn_prompt_suggestion(
        &self,
        request: SuggestionRequest,
        tx: UnboundedSender<SuggestionAnswer>,
        cancel: CancelToken,
    ) -> Option<JoinHandle<()>> {
        let pace = self.pace;
        Some(thread::spawn(move || {
            pace.nap(suggestion::SUGGESTION_DELAY, &cancel);
            let _ = tx.send(SuggestionAnswer {
                round: request.round(),
                suggestion: suggestion::demo_suggestion(&request),
                usage: None,
            });
        }))
    }

    /// A message sent into the demo subagent's session (`docs/input/queue.md`). The
    /// **registry** decides, exactly as it does for a real backend: a running
    /// agent takes it onto its queue for the next round boundary, a settled
    /// one gets a short scripted continuation round. Declined without a
    /// registry attached — there is no agent to talk to.
    fn spawn_agent_chat(&self, id: &str, text: &str, queued: bool) -> super::AgentChatDelivery {
        let Some(registry) = &self.agents else {
            return super::AgentChatDelivery::Declined;
        };
        if registry.queue_user_input(id, text) {
            return super::AgentChatDelivery::Queued;
        }
        let Some((messages, cancel)) = registry.begin_continuation(id) else {
            return super::AgentChatDelivery::Declined;
        };
        registry.note_user_message(id, text, messages.last().filter(|_| !queued));
        agent::spawn_chat_continuation(registry.clone(), id.to_string(), cancel, self.pace);
        super::AgentChatDelivery::Started
    }

    fn agent_ready_for_turn(&self, id: &str) -> bool {
        self.agents
            .as_ref()
            .is_some_and(|registry| registry.ready_for_turn(id))
    }

    fn reclaim_agent_input(&self, id: &str) -> Option<String> {
        self.agents.as_ref()?.take_last_input(id)
    }
}

impl DummyAi {
    /// Load the skills `messages` open on as a real turn does, each once and
    /// with the stored secrets hidden: the app's calls and what the loader
    /// answers them (`docs/testing/dummy-backend.md` *A skill started by its
    /// name*).
    fn start_skills(&self, messages: &[String], cancel: &CancelToken) -> Vec<StartedSkill> {
        let Some(registry) = &self.skills else {
            return Vec::new();
        };
        let secrets = self
            .background
            .as_ref()
            .and_then(crate::background::BackgroundRegistry::secrets);
        let starter = SkillStarter::new(registry.clone(), true);
        let run = SkillRun::new(
            Some(registry.clone()),
            self.mcp.clone(),
            None,
            SkillStarts::opening_on(Some(starter), messages),
        );
        let mut started: Vec<StartedSkill> = Vec::new();
        for input in run.take_starts() {
            let PendingInput::Start(AppCall { call, .. }) = input else {
                continue;
            };
            if !started
                .iter()
                .any(|(made, _)| made.arguments == call.arguments)
            {
                let answer = run_with_secrets(secrets, &call, &mut |_| {}, |call, _| {
                    run.run(call, None, cancel)
                });
                started.push((call, answer));
            }
        }
        started
    }

    /// Take what is waiting and announce it the way `run_agent` does —
    /// notices first, each by its board number, the user's messages last.
    /// `false` once the receiver has hung up.
    fn deliver(&self, tx: &UnboundedSender<StreamEvent>) -> bool {
        let notices = self
            .background
            .as_ref()
            .map(crate::background::BackgroundRegistry::take_pending_notices)
            .unwrap_or_default();
        let notices = notices
            .into_iter()
            .map(|note| StreamEvent::NoticeDelivered { seq: note.seq });
        let steered = self
            .steer
            .take()
            .into_iter()
            .map(|sent| StreamEvent::Steered { text: sent.text });
        notices.chain(steered).all(|event| tx.send(event).is_ok())
    }

    /// Play a scripted turn onto the channel: send each event, then pause for as
    /// long as [`pace`] says so the reply visibly streams — every piece of reply
    /// text `chunk_delay` apart. Stops early — sending nothing further — the
    /// moment `cancel` is tripped or the receiver hangs up.
    ///
    /// **A resolved tool round is a round boundary here** (`docs/input/queue.md`): the
    /// point a real agent loop builds its next request at is the end of the
    /// round — its announced batch's **last** call resolved — so that is where a
    /// message the user queued mid-turn is taken and announced with
    /// [`StreamEvent::Steered`], and where a background note waiting on the board
    /// is read and announced with [`StreamEvent::NoticeDelivered`]
    /// (`docs/tools/background.md`). A call no batch announced is a round of its own.
    /// Without this the offline demo would show a queued row that only ever moved
    /// at the end of the turn — the behaviour this whole seam replaced — and
    /// taking them after a batch's *first* call recorded both inside a round the
    /// model never saw them in.
    pub(super) fn replay(
        &self,
        events: Vec<StreamEvent>,
        tx: &UnboundedSender<StreamEvent>,
        cancel: &CancelToken,
        mut pause_for: impl FnMut(Duration),
    ) {
        // The announced batch's calls still to resolve.
        let mut unresolved = 0usize;
        for event in events {
            if cancel.is_cancelled() {
                return; // asked to stop — drop the rest quietly
            }
            if let StreamEvent::ToolBatch(calls) = &event {
                unresolved = calls.len();
            }
            let resolves = matches!(
                event,
                StreamEvent::ToolEnd { .. }
                    | StreamEvent::ToolAnswered { .. }
                    | StreamEvent::ToolRejected { .. }
                    | StreamEvent::ToolBackgrounded { .. }
            );
            let pause = pace(&event, self.chunk_delay);
            if tx.send(event).is_err() {
                return; // receiver gone — stop quietly
            }
            if resolves {
                unresolved = unresolved.saturating_sub(1);
                if unresolved == 0 && !self.deliver(tx) {
                    return;
                }
            }
            if let Some(pause) = pause {
                pause_for(pause);
            }
        }
    }
}

/// How long to pause *after* sending `event`, so a scripted turn plays back at
/// human speed: a tool "runs" for [`TOOL_DELAY`] (grey) before its `ToolEnd`
/// resolves it, the model "thinks" one [`THINK_CHUNK_DELAY`] step per reasoning
/// event, and every word/output line trickles at `chunk_delay` —
/// [`CHUNK_DELAY`] unless the backend was built slower. `None` means the next
/// event follows immediately.
fn pace(event: &StreamEvent, chunk_delay: Duration) -> Option<Duration> {
    match event {
        StreamEvent::Chunk(_) => Some(chunk_delay),
        StreamEvent::ToolStart { .. } => Some(TOOL_DELAY),
        // A foreground agent group "runs" between its announcement
        // and its resolution so the live tree cell shows; a
        // background launch resolves at once (docs/agents/agent-tool.md).
        StreamEvent::AgentBatch { background, .. } if !background => Some(AGENT_DELAY),
        // Each streamed output line pauses like a word so the live
        // cell visibly tails (docs/tools/tool-streaming.md).
        StreamEvent::ToolOutput(_) => Some(chunk_delay),
        // A terminal session's frame holds long enough to be seen before
        // the next replaces it (docs/tools/interactive-shell.md).
        StreamEvent::ToolScreen { .. } => Some(SCREEN_FRAME_DELAY),
        // Each task-tool call pauses like a running tool so the checklist
        // under the status line visibly grows row by row
        // (docs/tools/task-tools.md).
        StreamEvent::TaskCall { .. } => Some(TOOL_DELAY),
        // A call's argument pieces trickle like reply text, so a `write`
        // streams into its cell at a readable pace (docs/tools/write-streaming.md);
        // the piece that names the call pauses like a thought.
        StreamEvent::ToolCallDelta(piece) if piece.name.is_empty() => Some(chunk_delay),
        StreamEvent::ThinkingStart
        | StreamEvent::ThinkingChunk(_)
        | StreamEvent::ToolCallDelta(_) => Some(THINK_CHUNK_DELAY),
        _ => None,
    }
}

/// How a demo plays its pauses. Every demo is paced for a person — a pause
/// after each word, a tool that "runs" for [`TOOL_DELAY`], a subagent that
/// waits for the user to reach its session view. A run with no chunk delay
/// ([`DummyAi::with_chunk_delay`]) and a test that asserts what a demo *does*
/// take those pauses out, so neither waits on a show nobody watches. A wait
/// on another thread is not a pause, and stays a [`nap`] either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::stream) struct Pace {
    paced: bool,
}

impl Pace {
    /// The pauses the demos were written with: what a person watches.
    pub(in crate::stream) const WATCHED: Pace = Pace { paced: true };

    /// No pauses at all.
    pub(in crate::stream) const UNPACED: Pace = Pace { paced: false };

    /// Pause for `dur` as part of how the demo looks — or, unpaced, not at
    /// all.
    pub(in crate::stream) fn nap(self, dur: Duration, cancel: &CancelToken) {
        if self.paced {
            nap(dur, cancel);
        }
    }
}

/// Sleep `dur`, in short slices, returning early the moment `cancel` is
/// tripped — so a quit during a long tool "run" is still reaped promptly.
fn nap(dur: Duration, cancel: &CancelToken) {
    let started = Instant::now();
    while let Some(slice) = next_slice(dur, started.elapsed()) {
        if cancel.is_cancelled() {
            return;
        }
        thread::sleep(slice);
    }
}

/// The next slice of a pause of `dur` that `gone` of has passed, or `None`
/// once it is over. It goes by the time that really passed, not by the sleep
/// asked for: a machine may hold a slice far longer (a hosted macOS runner
/// holds 20 ms for some 95), and counting the asking made a twelve-second
/// demo there run past a sixty-second watchdog.
pub(in crate::stream) fn next_slice(dur: Duration, gone: Duration) -> Option<Duration> {
    const SLICE: Duration = Duration::from_millis(20);
    let left = dur.saturating_sub(gone);
    (!left.is_zero()).then(|| SLICE.min(left))
}
