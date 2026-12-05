//! The deck: the live sessions running side by side, and the switch between
//! them (`docs/sessions/live-sessions.md`).
//!
//! Each agent is a whole [`Session`], with its own conversation, backend,
//! gates, registries, rollout and channels. The one **on screen** holds the
//! real viewport ([`Term::Screen`]), the terminal's one `EventStream`
//! (invariant 1) and the herdr reporter. A **parked** one holds a sink
//! ([`Term::Sink`]) the size of the screen. Its handlers run as written, what
//! it would paint is dropped, and what it would commit waits in its history
//! (invariant 4, [`Session::commits_allowed`]) for the purge rebuild that
//! puts it back on screen (invariant 3).
//!
//! The loop ([`super::event_loop::run`]) waits on every session at once:
//! input and frames go to the session on screen, and the parked sessions'
//! data channels are polled beside its own ([`Deck::split`]). After every
//! iteration [`Deck::after_iteration`] rebuilds the roster the on-screen
//! `App` reads. The decisions are the pure core's
//! (`alter_zero::app::live_sessions`): what a parked session's change of
//! state announces, when a quit warns, which key a switch swallows. This
//! module only carries them out.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::Event;

use alter_zero::app::{
    LiveSession, LiveSessionState, ToastKind, live_notice, quit_warning, shown_state,
    switch_key_dropped, turn_finished,
};
use alter_zero::permission::PermissionMode;
use alter_zero::term::InlineViewport;
use alter_zero::ui;

use super::actions::Flow;
use super::startup::{Startup, SystemPromptFlags};
use super::{Session, Term};

/// How long a quit's warning holds. A second quit inside it stops every agent;
/// after it, the next quit warns again.
const QUIT_CONFIRM_WINDOW: Duration = Duration::from_secs(4);

/// Every live session, and what the deck remembers about each one.
pub(crate) struct Deck<'t> {
    /// The sessions in the order they were started: the roster's order.
    seats: Vec<Seat<'t>>,
    /// The seat on screen.
    active: usize,
    /// The command line's `--permission-mode`, which every new agent starts
    /// with, like a second launch with the same flags.
    permission_mode: Option<PermissionMode>,
    /// The command line's system prompt flags, likewise.
    system_prompt: SystemPromptFlags,
    /// Until when a quit goes through without asking again: set by a quit
    /// that warned ([`quit_warning`]).
    quit_armed: Option<Instant>,
    /// When the last switch happened, for the settle guard
    /// ([`switch_key_dropped`]).
    switched_at: Option<Instant>,
    /// The roster last handed to the on-screen `App`: compared, so it is
    /// handed over only when it changed.
    roster: Vec<LiveSession>,
    /// Bumped at every wait, so the parked sessions and their channels are
    /// polled from a different start each time ([`Parked`]).
    rotation: usize,
}

/// One live session and the deck's notes on it.
struct Seat<'t> {
    session: Session<'t>,
    /// The roster title ([`alter_zero::app::App::live_title`]), read again
    /// only when the history moved since `title_read`.
    title: Option<String>,
    /// The history (its generation and length) `title` was read from.
    title_read: Option<(u64, usize)>,
    /// The state the last roster sync saw, before `done` is applied: what the
    /// next sync compares against to tell what changed.
    state: LiveSessionState,
    /// A turn finished while this session was parked, and it has not been on
    /// screen since: the roster shows `done`.
    unread: bool,
    /// The rollout file the session writes, as the sibling guards last saw it.
    rollout: Option<PathBuf>,
}

impl<'t> Seat<'t> {
    const fn new(session: Session<'t>) -> Self {
        Self {
            session,
            title: None,
            title_read: None,
            state: LiveSessionState::Ready,
            unread: false,
            rollout: None,
        }
    }

    /// Read the title again if the history moved: a message joined, or a
    /// rewind, `/clear` or `/resume` replaced it. A compare otherwise, which is
    /// what every streamed chunk pays.
    fn read_title(&mut self) {
        let app = &self.session.app;
        let read = (app.history_generation(), app.history.len());
        if self.title_read != Some(read) {
            self.title = app.live_title();
            self.title_read = Some(read);
        }
    }
}

/// The parked sessions, borrowed for one wait beside the session on screen
/// ([`Deck::split`]).
pub(crate) struct Parked<'a, 't> {
    /// The seats before the one on screen…
    before: &'a mut [Seat<'t>],
    /// …and after it.
    after: &'a mut [Seat<'t>],
    /// The seat on screen, which `after` starts behind.
    active: usize,
    /// How many seats the deck holds, the one on screen included.
    seats: usize,
    /// This wait's turn of the rotation ([`Deck::rotation`]).
    rotation: usize,
}

impl<'t> Parked<'_, 't> {
    /// Whether no session is parked: the deck holds just the one on screen.
    pub(crate) const fn is_empty(&self) -> bool {
        self.before.is_empty() && self.after.is_empty()
    }

    /// This wait's turn of the rotation: where the polling starts.
    pub(crate) const fn rotation(&self) -> usize {
        self.rotation
    }

    /// The seat polled first in this wait. A parked session that always has
    /// an event ready therefore cannot keep the ones after it waiting.
    pub(crate) const fn first_seat(&self) -> usize {
        self.rotation % self.seats
    }

    /// Each parked session, with its seat, in seat order.
    pub(crate) fn sessions(&mut self) -> impl Iterator<Item = (usize, &mut Session<'t>)> {
        let active = self.active;
        self.before
            .iter_mut()
            .enumerate()
            .chain(
                self.after
                    .iter_mut()
                    .enumerate()
                    .map(move |(offset, seat)| (active + 1 + offset, seat)),
            )
            .map(|(index, seat)| (index, &mut seat.session))
    }
}

impl<'t> Deck<'t> {
    /// Boot the session `main` opened the terminal for: the deck's first
    /// seat, on screen.
    pub(crate) fn boot(term: &'t mut InlineViewport, startup: Startup) -> io::Result<Self> {
        let permission_mode = startup.permission_mode;
        let system_prompt = startup.system_prompt.clone();
        let session = Session::bootstrap(term, startup)?;
        Ok(Self {
            seats: vec![Seat::new(session)],
            active: 0,
            permission_mode,
            system_prompt,
            quit_armed: None,
            switched_at: None,
            roster: Vec::new(),
            rotation: 0,
        })
    }

    /// The session on screen.
    pub(crate) fn on_screen(&mut self) -> &mut Session<'t> {
        &mut self.seats[self.active].session
    }

    /// The session in `seat`, or the one on screen for `None`.
    pub(crate) fn session(&mut self, seat: Option<usize>) -> &mut Session<'t> {
        let seat = seat.unwrap_or(self.active);
        &mut self.seats[seat].session
    }

    /// The deck split for one wait: the session on screen, and the parked
    /// ones beside it. Each call moves the rotation on.
    pub(crate) fn split(&mut self) -> (&mut Session<'t>, Parked<'_, 't>) {
        self.rotation = self.rotation.wrapping_add(1);
        let (active, seats, rotation) = (self.active, self.seats.len(), self.rotation);
        let (before, rest) = self.seats.split_at_mut(active);
        let (screen, after) = rest
            .split_first_mut()
            .expect("the deck always holds the session on screen");
        let parked = Parked {
            before,
            after,
            active,
            seats,
            rotation,
        };
        (&mut screen.session, parked)
    }

    /// One terminal event, for the session on screen. A key or paste is
    /// dropped while the settle guard holds. Otherwise the session handles
    /// it, and the deck carries out the [`Flow`] it asks for: a switch, a new
    /// agent, an ended one, or a quit, which warns first while another agent
    /// is busy. Returns [`Flow::Quit`] or [`Flow::Continue`] only.
    pub(crate) fn on_terminal_event(&mut self, event: Event) -> io::Result<Flow> {
        let typed = matches!(event, Event::Key(_) | Event::Paste(_));
        let resize = match event {
            Event::Resize(width, height) => Some((width, height)),
            _ => None,
        };
        let modal_open = self.on_screen().app.modal_open();
        let settling = self
            .switched_at
            .is_some_and(|at| switch_key_dropped(at.elapsed(), modal_open));
        if typed && settling {
            return Ok(Flow::Continue);
        }
        let flow = self.on_screen().on_terminal_event(event)?;
        if let Some((width, height)) = resize {
            self.resize_sinks(width, height);
        }
        match flow {
            Flow::Continue => Ok(Flow::Continue),
            Flow::Quit => Ok(self.confirm_quit()),
            // The session that asked keeps its loop-bottom work before it is
            // parked: its rollout, its released prompts, its compaction tick.
            Flow::Switch(seat) => {
                self.on_screen().after_iteration();
                self.switch(seat)?;
                Ok(Flow::Continue)
            }
            Flow::NewSession => {
                self.on_screen().after_iteration();
                self.new_session()?;
                Ok(Flow::Continue)
            }
            Flow::EndSession(seat) => {
                self.on_screen().after_iteration();
                self.end_session(seat)?;
                Ok(Flow::Continue)
            }
        }
    }

    /// The loop-bottom work after an event for `woke` (`None`: the session on
    /// screen). That session's own [`Session::after_iteration`] runs, then the
    /// roster is rebuilt.
    pub(crate) fn after_iteration(&mut self, woke: Option<usize>) {
        self.session(woke).after_iteration();
        self.sync();
    }

    /// Tear every session down on the way out, the one on screen first, and
    /// return the ids of those that recorded a conversation, in that order,
    /// for the exit's `--resume` lines (`cli::resume_hints`).
    pub(crate) fn shutdown(mut self) -> Vec<String> {
        let on_screen = self.seats.remove(self.active);
        std::iter::once(on_screen)
            .chain(self.seats)
            .filter_map(|seat| {
                let mut session = seat.session;
                // A `/login` device flow's worker parks on a poll for minutes.
                // The quit arm cancels the on-screen one's; a parked one's, or
                // any after stdin closed, is cancelled here.
                session.cancel_device_login();
                session.shutdown()
            })
            .collect()
    }

    /// A quit asked for. It goes through at once unless another agent is busy
    /// and the last warning has lapsed. Then it warns, and arms the window in
    /// which a second quit goes through.
    fn confirm_quit(&mut self) -> Flow {
        let now = Instant::now();
        if self.quit_armed.is_some_and(|until| now < until) {
            return Flow::Quit;
        }
        let Some(warning) = quit_warning(&self.roster) else {
            return Flow::Quit;
        };
        self.quit_armed = Some(now + QUIT_CONFIRM_WINDOW);
        let session = self.on_screen();
        session.toast(warning, ToastKind::Info);
        session.frame.schedule_frame();
        Flow::Continue
    }

    /// Put the session in `seat` on screen. The one there gives up the
    /// viewport, the event stream and the herdr reporter and takes a sink.
    /// The incoming one takes them, is handed the roster, and is rebuilt from
    /// its history ([`Session::come_on_screen`]).
    fn switch(&mut self, seat: usize) -> io::Result<()> {
        if seat == self.active || seat >= self.seats.len() {
            return Ok(());
        }
        let outgoing = &mut self.seats[self.active].session;
        let screen = outgoing.term.screen();
        let term = std::mem::replace(&mut outgoing.term, Term::sink(screen));
        let events = outgoing.events.take();
        let herdr = outgoing.herdr.take();
        let incoming = &mut self.seats[seat];
        incoming.session.term = term;
        incoming.session.events = events;
        incoming.session.herdr = herdr;
        incoming.unread = false;
        self.active = seat;
        self.switched_at = Some(Instant::now());
        // Before the rebuild, not at the loop bottom: the incoming `App` holds
        // the roster from when it was last on screen (none, for a new agent),
        // and the rebuild's footer would show that for a frame.
        self.sync();
        self.on_screen().come_on_screen()
    }

    /// `/new`, or `n` on the page: boot another session on a sink beside the
    /// running ones, then switch to it. A boot that fails leaves the deck as
    /// it was, under a toast saying why.
    fn new_session(&mut self) -> io::Result<()> {
        let screen = self.on_screen().term.screen();
        let startup = Startup {
            session: None,
            prompt: None,
            permission_mode: self.permission_mode,
            print: None,
            system_prompt: self.system_prompt.clone(),
        };
        match Session::bootstrap_another(Term::sink(screen), startup) {
            Ok(mut session) => {
                // A fresh banner greets, as the first one did
                // (docs/screen/mascot-animation.md).
                session.greet_from_banner();
                self.seats.push(Seat::new(session));
                self.sync_siblings();
                self.switch(self.seats.len() - 1)
            }
            Err(err) => {
                let session = self.on_screen();
                session.toast(
                    format!("Could not start another agent: {err}"),
                    ToastKind::Error,
                );
                session.frame.schedule_frame();
                Ok(())
            }
        }
    }

    /// `x` on the page: end the agent in `seat`, which runs the same
    /// [`Session::shutdown`] as a quit. If it is the one on screen, the user
    /// lands on its neighbour first, with the page still open. The last agent
    /// is never ended here: the page refuses, since that would be a quit.
    fn end_session(&mut self, seat: usize) -> io::Result<()> {
        if self.seats.len() < 2 || seat >= self.seats.len() {
            return Ok(());
        }
        let was_on_screen = seat == self.active;
        if was_on_screen {
            let neighbour = if seat + 1 < self.seats.len() {
                seat + 1
            } else {
                seat - 1
            };
            self.switch(neighbour)?;
        }
        let ended = self.seats.remove(seat);
        if self.active > seat {
            self.active -= 1;
        }
        let mut session = ended.session;
        session.cancel_device_login();
        let recorded = session.shutdown().is_some();
        self.sync_siblings();
        // The page reopens on a roster that no longer has the ended agent.
        self.sync();
        let number = seat + 1;
        let notice = if recorded {
            format!("Ended agent {number} — /resume brings it back")
        } else {
            format!("Ended agent {number}")
        };
        let session = self.on_screen();
        if was_on_screen {
            session.app.open_sessions_page();
        }
        session.toast(notice, ToastKind::Info);
        session.frame.schedule_frame();
        Ok(())
    }

    /// Size every parked session's sink like the screen, so what they wrap
    /// while parked is wrapped at the width they come back to.
    fn resize_sinks(&mut self, width: u16, height: u16) {
        let active = self.active;
        for (index, seat) in self.seats.iter_mut().enumerate() {
            if index != active {
                seat.session.term.resized(width, height);
            }
        }
    }

    /// Rebuild the roster from each session's state and title.
    ///
    /// - A parked session's news (it started waiting, or its turn finished)
    ///   becomes a toast on screen ([`live_notice`]).
    /// - A turn that finished out of sight marks its row `done` until it is
    ///   looked at.
    /// - The roster goes to the on-screen `App` only when it changed.
    /// - The sibling guards follow any rollout file that moved.
    fn sync(&mut self) {
        let active = self.active;
        let mut changed = self.roster.len() != self.seats.len();
        let mut news = None;
        let mut rollouts_moved = false;
        for (index, seat) in self.seats.iter_mut().enumerate() {
            let now = seat.session.app.live_state();
            let current = index == active;
            if current {
                seat.unread = false;
            } else {
                seat.unread |= turn_finished(seat.state, now);
                if let Some(notice) = live_notice(index, seat.state, now) {
                    news = Some(notice);
                }
            }
            seat.state = now;
            seat.read_title();
            let state = shown_state(now, seat.unread);
            changed |= self.roster.get(index).is_none_or(|row| {
                row.state != state || row.current != current || row.title != seat.title
            });
            let rollout = seat.session.recorder.active_path();
            if rollout != seat.rollout.as_deref() {
                seat.rollout = rollout.map(Path::to_path_buf);
                rollouts_moved = true;
            }
        }
        if rollouts_moved {
            self.sync_siblings();
        }
        if changed {
            self.roster = self
                .seats
                .iter()
                .enumerate()
                .map(|(index, seat)| LiveSession {
                    title: seat.title.clone(),
                    state: shown_state(seat.state, seat.unread),
                    current: index == active,
                })
                .collect();
            let roster = self.roster.clone();
            let session = self.on_screen();
            session.app.set_live_sessions(roster);
            session.frame.schedule_frame();
        }
        if let Some(news) = news {
            let session = self.on_screen();
            session.toast(news, ToastKind::Info);
            session.frame.schedule_frame();
        }
    }

    /// Tell each session about the others (`docs/sessions/live-sessions.md`
    /// *What two agents in one directory share*): whether any share the
    /// working directory, which keeps a rewind from resetting the files under
    /// their turns, and which rollout files they write, which `/resume` leaves
    /// out.
    fn sync_siblings(&mut self) {
        let siblings = self.seats.len() > 1;
        let rollouts: Vec<Option<PathBuf>> = self
            .seats
            .iter()
            .map(|seat| seat.session.recorder.active_path().map(Path::to_path_buf))
            .collect();
        for (index, seat) in self.seats.iter_mut().enumerate() {
            seat.session.siblings = siblings;
            seat.session.sibling_rollouts = rollouts
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .filter_map(|(_, rollout)| rollout.clone())
                .collect();
        }
    }
}

impl Session<'_> {
    /// Take the screen after a switch (`docs/sessions/live-sessions.md`
    /// *A switch*).
    ///
    /// 1. Make this session's look the process's again: the palette, the
    ///    picture policy, and the settings rows that depend on the terminal.
    ///    All of these were last set by whichever session last booted or
    ///    was on screen.
    /// 2. Purge-rebuild the screen from this session's history and streaming
    ///    partial (invariant 3), as `/resume` and a resize do.
    /// 3. Tell herdr which session it is reporting now.
    fn come_on_screen(&mut self) -> io::Result<()> {
        ui::activate_theme(self.app.theme());
        self.sync_image_policy();
        self.sync_setting_availability();
        // Whatever the sink was resized to while parked, the rebuild below
        // lays out for the screen as it is now.
        self.overlay_resized = false;
        self.repaint_active_view()?;
        if let Some(herdr) = self.herdr.as_mut() {
            herdr.switched();
        }
        self.sync_herdr();
        self.frame.schedule_frame();
        Ok(())
    }
}
