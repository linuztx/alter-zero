//! The conversations the process holds, one [`Session`] each
//! (`docs/sessions/background-conversations.md`).
//!
//! One is **on screen**; the rest run **in the background**, each still a
//! whole session with nothing it owns shared: its `App`, its backend, its
//! agents and shells, its recorder and lock. What moves with the screen —
//! the terminal's viewport ([`Screen`](super::Screen)), the one stdin reader
//! (AGENTS.md invariant 1), the herdr pane, the MCP servers' event channel,
//! the input history and the looks — is swapped between two sessions when
//! another is shown ([`Conversations::show`]). A background session paints
//! into a viewport that drops everything, so the four invariants hold for it
//! by construction, and its handlers are the very code that runs on screen.
//!
//! [`Conversations::drive`] is the loop over them all. The conversation on
//! screen keeps the loop's order — a key first, then a due frame
//! (`docs/performance/input-latency.md`) — and its data channels and every
//! background session's are chosen fairly among themselves, a rotating
//! start among the background ones, so a flood on any side starves none.
//! A background session's draw ticks are drained and never painted
//! ([`Session::on_background_tick`]).
//!
//! At each background loop bottom its row is read again
//! ([`App::background_summary`](alter_zero::app::App::background_summary)):
//! a change is injected into the conversation on screen, whose agent command
//! center, quit confirmation and herdr report read it, and a change worth
//! hearing of is a toast there ([`conversation_news`]).

use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::Poll;
use std::time::{Duration, Instant};

use alter_zero::app::{
    BackgroundConversation, ConversationFacts, ToastKind, conversation_news, left_working_notice,
};
use alter_zero::llm::mcp::McpManager;
use alter_zero::secrets::SecretRegistry;

use super::Session;
use super::actions::Flow;
use super::event_loop::{Sources, Wake, next_event, next_wake, split};
use super::startup::{LoadedSession, Startup, StartupSession, SystemPromptFlags, take_session};
use super::worktree::{Carried, NextSession};

/// How many conversations with nothing under way the background keeps
/// live, so showing one again is a switch rather than a load. Past it, the
/// one shown least recently closes; a running one never does.
const CONVERSATIONS_IDLE_KEPT: usize = 4;

/// What the conversation on screen asked of the others, taken at its loop
/// bottom.
pub(crate) enum Request {
    /// Show the background conversation with this id.
    Show(u64),
    /// Start a new conversation beside the others and show it.
    New,
    /// Open the saved conversation at this path beside the others, or show
    /// it when it is already live.
    Open(PathBuf),
    /// Show a saved conversation `/resume` already took and read, while the
    /// one on screen keeps running in the background.
    OpenLoaded(Box<LoadedSession>),
    /// Stop the background conversation's turn.
    Stop(u64),
}

/// What a conversation opened beside the others shares with them, rather
/// than starting it again ([`Session::bootstrap_sibling`]).
pub(crate) struct Sibling {
    /// The MCP servers and their processes.
    pub(crate) mcp: McpManager,
    /// The secrets store, which `/secrets` edits in place.
    pub(crate) secrets: SecretRegistry,
    /// The directory the run started in, which keys the per-directory state.
    pub(crate) started_in: PathBuf,
}

/// One conversation the process holds.
struct Live<'t> {
    /// The handle its row names ([`BackgroundConversation::id`]).
    id: u64,
    /// Boxed, so a switch moves a pointer and not the session.
    session: Box<Session<'t>>,
    /// Its row as last read in the background, which the next reading is
    /// compared with; `None` while it is on screen.
    last: Option<BackgroundConversation>,
    /// When it was last on screen: past [`CONVERSATIONS_IDLE_KEPT`], the
    /// idle one shown least recently closes.
    shown_at: Instant,
}

impl Live<'_> {
    /// Its row now, read from its session.
    fn read(&mut self) -> BackgroundConversation {
        self.session.conversation_row(self.id)
    }
}

/// What woke the loop besides a key or a frame of the conversation on
/// screen.
enum Any {
    /// An event of the conversation on screen.
    Shown(Wake),
    /// An event of the background conversation at this index.
    Parked(usize, Wake),
    /// A frame tick of the background conversation at this index, drained
    /// and never painted.
    ParkedDraw(usize),
}

/// The conversations the process holds: the one on screen and the ones in
/// the background, in the order they were last on screen.
pub(crate) struct Conversations<'t> {
    shown: Live<'t>,
    parked: Vec<Live<'t>>,
    /// The id the next conversation gets.
    next_id: u64,
    /// The run's system prompt flags, which every conversation keeps.
    system_prompt: SystemPromptFlags,
    /// Where the next look over the background conversations starts, moved
    /// on after each that is served.
    rotation: usize,
}

impl<'t> Conversations<'t> {
    /// The process's conversations, `session` on screen and none beside it.
    pub(crate) fn new(session: Session<'t>, system_prompt: SystemPromptFlags) -> Self {
        Self {
            shown: Live {
                id: 0,
                session: Box::new(session),
                last: None,
                shown_at: Instant::now(),
            },
            parked: Vec::new(),
            next_id: 1,
            system_prompt,
            rotation: 0,
        }
    }

    /// Run until the process quits — `None` — or a `/worktree` switch asks
    /// for the session of another directory.
    pub(crate) async fn drive(&mut self) -> io::Result<Option<NextSession>> {
        // Keys typed while `InlineViewport::init`'s startup read waited on the
        // terminal: that read took them in, so they go first — through the
        // same handler, and ahead of anything the EventStream reads
        // (`term::query`).
        for event in self.shown.session.term.take_typeahead() {
            if self.shown.session.on_terminal_event(event)? == Flow::Quit {
                return Ok(self.shown.session.take_next_session());
            }
            self.after_shown()?;
        }
        loop {
            let rotation = self.rotation;
            let (events, draw, sources) = split(&mut self.shown.session);
            tokio::select! {
                biased;

                // 1. Terminal input, ahead of everything: a key waits behind
                //    nothing. The branch always matches (it binds the
                //    Option), so `select!` can never run out of armed
                //    branches.
                maybe_read = next_event(events) => {
                    // Stdin closing (or `read?` bailing below) can leave the
                    // loop with an overlay still up — no exit_overlay runs
                    // on these paths, so main's term.restore() leaves the
                    // alternate screen itself (term::OVERLAY_ACTIVE, the
                    // panic hook's net).
                    let Some(read) = maybe_read else { break }; // stdin closed
                    if self.shown.session.on_terminal_event(read?)? == Flow::Quit {
                        break;
                    }
                    self.after_shown()?;
                }

                // 2. A coalesced draw tick of the conversation on screen,
                //    ahead of whatever it would show: the background rows'
                //    clocks first, then the paint.
                Some(()) = draw.recv() => {
                    self.inject_rows();
                    self.shown.session.on_draw_tick()?;
                    self.after_shown()?;
                }

                // 3. Every other source, of every conversation, fairly.
                wake = next_any(sources, &mut self.parked, rotation) => match wake {
                    Any::Shown(wake) => {
                        let mcp = matches!(wake, Wake::Mcp(_));
                        if self.shown.session.on_wake(wake)? == Flow::Quit {
                            break;
                        }
                        // The shared servers changed under every
                        // conversation, not only the one their events reach.
                        if mcp {
                            for live in &mut self.parked {
                                live.session.refresh_shared_mcp();
                            }
                        }
                        self.after_shown()?;
                    }
                    Any::Parked(index, wake) => {
                        self.rotation = self.rotation.wrapping_add(1);
                        // A background conversation's handlers are the ones
                        // on screen; none it can reach ends the process,
                        // which only a key or a `/worktree` page does.
                        self.parked[index].session.on_wake(wake)?;
                        self.after_parked(index);
                    }
                    Any::ParkedDraw(index) => {
                        self.rotation = self.rotation.wrapping_add(1);
                        self.parked[index].session.on_background_tick();
                        self.after_parked(index);
                    }
                }
            }
        }
        Ok(self.shown.session.take_next_session())
    }

    /// The loop bottom of the conversation on screen, then what it asked of
    /// the others.
    fn after_shown(&mut self) -> io::Result<()> {
        self.shown.session.after_iteration();
        match self.shown.session.conversation_request.take() {
            Some(request) => self.serve(request),
            None => Ok(()),
        }
    }

    /// The loop bottom of the background conversation at `index`: its own
    /// bookkeeping, then its row read again, and what changed told to the
    /// conversation on screen.
    fn after_parked(&mut self, index: usize) {
        let live = &mut self.parked[index];
        live.session.after_iteration();
        // Nothing in the background asks to switch: no key reaches it.
        live.session.conversation_request = None;
        let row = live.read();
        let before = live.last.replace(row.clone());
        let news = before
            .as_ref()
            .and_then(|before| conversation_news(before, &row));
        let moved = before.is_none_or(|before| !same_row(&before, &row));
        let shown = &mut self.shown.session;
        if let Some((text, kind)) = news {
            shown.toast(text, kind);
        }
        if moved {
            self.inject_rows();
            let shown = &mut self.shown.session;
            shown.frame.schedule_frame();
            shown.sync_herdr();
            // A conversation that went idle may be one more than the
            // background keeps.
            self.close_idle_extras();
        }
    }

    /// Hand the conversation on screen the rows of the others, their
    /// running turns' clocks brought up to now, in the order they opened.
    fn inject_rows(&mut self) {
        let mut rows: Vec<BackgroundConversation> = self
            .parked
            .iter()
            .filter_map(|live| {
                let mut row = live.last.clone()?;
                if row.turn_running {
                    row.runtime = live.session.turn_runtime();
                }
                Some(row)
            })
            .collect();
        rows.sort_by_key(|row| row.id);
        self.shown.session.app.set_background_conversations(rows);
    }

    /// Do what the conversation on screen asked.
    fn serve(&mut self, request: Request) -> io::Result<()> {
        match request {
            Request::Show(id) => match self.index_of(id) {
                Some(index) => self.show(index, false),
                None => Ok(()),
            },
            Request::New => self.open(None),
            Request::Open(path) => {
                if let Some(index) = self.index_of_path(&path) {
                    return self.show(index, false);
                }
                // The lock first, then the read, as `/resume` takes one: a
                // conversation another alter-zero holds is refused, rather
                // than shown read-only beside the others.
                match take_session(path, true) {
                    Ok(loaded) => self.open(Some(Box::new(loaded))),
                    Err(refusal) => {
                        self.shown.session.toast(refusal, ToastKind::Error);
                        Ok(())
                    }
                }
            }
            Request::OpenLoaded(loaded) => self.open(Some(loaded)),
            Request::Stop(id) => {
                let Some(index) = self.index_of(id) else {
                    return Ok(());
                };
                let session = &mut self.parked[index].session;
                if session.app.turn_active() {
                    session.interrupt_turn()?;
                }
                self.after_parked(index);
                Ok(())
            }
        }
    }

    /// The background conversation with this id.
    fn index_of(&self, id: u64) -> Option<usize> {
        self.parked.iter().position(|live| live.id == id)
    }

    /// The background conversation recorded at `path`.
    fn index_of_path(&self, path: &Path) -> Option<usize> {
        self.parked
            .iter()
            .position(|live| live.session.recorder.active_path() == Some(path))
    }

    /// Open a conversation beside the others and show it: a new one, or
    /// the saved one `loaded` took and read.
    fn open(&mut self, loaded: Option<Box<LoadedSession>>) -> io::Result<()> {
        let shown = &self.shown.session;
        let sibling = Sibling {
            mcp: shown.mcp.clone(),
            secrets: shown.secrets.clone(),
            started_in: shown.started_in.clone(),
        };
        let startup = Startup {
            session: loaded.map(StartupSession::Load),
            prompt: None,
            // The mode the conversation on screen has; each keeps its own
            // from here, as a `/worktree` switch's does.
            permission_mode: shown.permissions.mode(),
            print: None,
            system_prompt: self.system_prompt.clone(),
        };
        let session = Session::bootstrap_sibling(startup, sibling)?;
        let id = self.next_id;
        self.next_id += 1;
        self.parked.push(Live {
            id,
            session: Box::new(session),
            last: None,
            shown_at: Instant::now(),
        });
        self.show(self.parked.len() - 1, true)
    }

    /// Show the background conversation at `index`: the screen, the stdin
    /// reader, the herdr pane and the MCP events move to it, with the input
    /// history, the looks and the `/settings` knobs; the one left goes to
    /// the background, or closes when there is nothing in it. `fresh` for a
    /// conversation never shown, whose banner makes its mascot's entrance.
    fn show(&mut self, index: usize, fresh: bool) -> io::Result<()> {
        {
            let left = &mut self.shown.session;
            let right = &mut self.parked[index].session;
            // The one left is back on its conversation, nothing open over
            // it, when it is next shown.
            left.app.close_agent_view();
            left.flowed_view = None;
            // Its history, read in the background at launch, is whole
            // before it moves.
            left.settle_input_history();
            std::mem::swap(&mut left.term, &mut right.term);
            std::mem::swap(&mut left.events, &mut right.events);
            std::mem::swap(&mut left.herdr, &mut right.herdr);
            std::mem::swap(&mut left.mcp_rx, &mut right.mcp_rx);
            std::mem::swap(&mut left.app.input_history, &mut right.app.input_history);
            right.app.set_theme(left.app.theme());
            right.app.set_mascot(left.app.mascot());
            right.app.set_spinner(left.app.spinner());
            let settings = *left.app.settings();
            right.adopt_settings(&settings);
        }
        self.shown.shown_at = Instant::now();
        std::mem::swap(&mut self.shown, &mut self.parked[index]);
        self.shown.last = None;
        // The one left, as its row reads now.
        let left = &mut self.parked[index];
        let row = left.read();
        let notice = left_working_notice(&row);
        let empty = left.session.app.history.is_empty() && !row.running;
        left.last = Some(row);
        if empty {
            let left = self.parked.remove(index);
            left.session.close("other");
        }
        self.inject_rows();
        let shown = &mut self.shown.session;
        // A failure seen is a failure no longer waiting on the user, and the
        // pane's hold on the one left goes with it.
        shown.turn_failure = None;
        if let Some(herdr) = shown.herdr.as_mut() {
            herdr.switched();
        }
        shown.overlay_resized = false;
        shown.note_user_activity();
        shown.refresh_shared_mcp();
        if fresh {
            shown.enter_from_banner();
        }
        shown.repaint_conversation()?;
        shown.frame.schedule_frame();
        if let Some(notice) = notice {
            shown.toast(notice, ToastKind::Info);
        }
        self.close_idle_extras();
        self.shown.session.after_iteration();
        Ok(())
    }

    /// Close the idle background conversations past
    /// [`CONVERSATIONS_IDLE_KEPT`], the one shown least recently first.
    fn close_idle_extras(&mut self) {
        loop {
            let idle = self
                .parked
                .iter()
                .filter(|live| live.last.as_ref().is_some_and(|row| !row.running))
                .count();
            if idle <= CONVERSATIONS_IDLE_KEPT {
                return;
            }
            let Some(index) = self
                .parked
                .iter()
                .enumerate()
                .filter(|(_, live)| live.last.as_ref().is_some_and(|row| !row.running))
                .min_by_key(|(_, live)| live.shown_at)
                .map(|(index, _)| index)
            else {
                return;
            };
            let live = self.parked.remove(index);
            live.session.close("other");
            self.inject_rows();
            self.shown.session.frame.schedule_frame();
        }
    }

    /// The process quits: every background conversation is closed, then
    /// the one on screen shut down. Returns the exit hint's session id, the
    /// one on screen's ([`Session::shutdown`]).
    pub(crate) fn shutdown(self) -> Option<String> {
        for live in self.parked {
            live.session.close("prompt_input_exit");
        }
        self.shown.session.shutdown()
    }

    /// A `/worktree` switch moves the process: every background
    /// conversation — idle, since a running one refuses the switch — closes
    /// first, then the one on screen is taken apart for the next directory
    /// ([`Session::hand_over`]).
    pub(crate) fn hand_over(self, next: NextSession) -> (Startup, Carried) {
        for live in self.parked {
            live.session.close("other");
        }
        self.shown.session.hand_over(next, self.system_prompt)
    }
}

/// Did the row change in anything but its running turn's clock?
fn same_row(before: &BackgroundConversation, after: &BackgroundConversation) -> bool {
    BackgroundConversation {
        runtime: after.runtime,
        ..before.clone()
    } == *after
}

/// The next event off the conversation on screen's data channels or any
/// background conversation's channels — one chosen fairly between the two
/// sides, so a flood on either starves neither.
async fn next_any(shown: Sources<'_>, parked: &mut [Live<'_>], rotation: usize) -> Any {
    tokio::select! {
        wake = next_wake(shown) => Any::Shown(wake),
        (index, wake) = next_parked(parked, rotation) => match wake {
            Some(wake) => Any::Parked(index, wake),
            None => Any::ParkedDraw(index),
        },
    }
}

/// The next event of any background conversation — `None` for a frame
/// tick — the look starting at `rotation` so each is served in turn. Never,
/// with none.
async fn next_parked(parked: &mut [Live<'_>], rotation: usize) -> (usize, Option<Wake>) {
    if parked.is_empty() {
        return std::future::pending().await;
    }
    let mut waits: Vec<ParkedWait<'_>> = parked
        .iter_mut()
        .map(|live| Box::pin(parked_wake(&mut live.session)) as ParkedWait<'_>)
        .collect();
    let count = waits.len();
    std::future::poll_fn(|cx| {
        for step in 0..count {
            let index = (rotation + step) % count;
            if let Poll::Ready(parked) = waits[index].as_mut().poll(cx) {
                return Poll::Ready((index, parked));
            }
        }
        Poll::Pending
    })
    .await
}

/// One background conversation's wait for its next event.
type ParkedWait<'a> = Pin<Box<dyn Future<Output = Option<Wake>> + 'a>>;

/// The next event of one background conversation: a data channel's event,
/// or `None` for a frame tick. It has no stdin reader.
async fn parked_wake(session: &mut Session<'_>) -> Option<Wake> {
    let (_, draw, sources) = split(session);
    tokio::select! {
        Some(()) = draw.recv() => None,
        wake = next_wake(sources) => Some(wake),
    }
}

impl Session<'_> {
    /// This conversation as a row of the one on screen, `id` its handle.
    /// A failed turn waits on the user until a turn starts again.
    pub(crate) fn conversation_row(&mut self, id: u64) -> BackgroundConversation {
        if self.app.turn_active() {
            self.turn_failure = None;
        }
        let facts = ConversationFacts {
            id,
            runtime: self.turn_runtime(),
            summarizing: self.compaction_worker.is_some(),
            waiting: alter_zero::herdr::activity(&self.app).waiting,
            failure: self.turn_failure.clone(),
            path: self.recorder.active_path().map(Path::to_path_buf),
        };
        self.app.background_summary(facts)
    }

    /// Whether this conversation has work under way — a turn, an agent, a
    /// shell, a summary or a prompt — as its row would say.
    pub(crate) fn conversation_running(&mut self) -> bool {
        self.conversation_row(0).running
    }

    /// How long the running turn has run; zero with none.
    fn turn_runtime(&self) -> Duration {
        self.clocks
            .turn_start
            .map_or(Duration::ZERO, |start| start.elapsed())
    }

    /// The MCP servers every conversation shares changed — a server
    /// connected, failed or was turned off, maybe by another conversation:
    /// this one's view of them, its backend's tools and the reminder's
    /// listing follow ([`Session::on_mcp_event`]'s tail).
    pub(crate) fn refresh_shared_mcp(&mut self) {
        self.app.update_mcp_snapshot(self.mcp.snapshot());
        self.models.refresh_mcp();
        self.sync_listings();
    }

    /// A turn of a background conversation failed: held for its row, one
    /// line, until it is shown or a turn starts again.
    pub(crate) fn hold_turn_failure(&mut self, error: &str) {
        let reason = error.split_whitespace().collect::<Vec<_>>().join(" ");
        self.turn_failure = Some(reason);
    }
}
