//! Live sessions: the agents one alter-zero runs side by side, as the pure
//! core sees them. See `docs/sessions/live-sessions.md`.
//!
//! The boundary's deck (`tui::deck`) owns the sessions themselves — each a
//! whole `tui::Session`, one on screen and the rest parked — and after every
//! loop iteration it hands the on-screen `App` the roster: one
//! [`LiveSession`] per agent, in the order they were started
//! ([`App::set_live_sessions`]). Everything here reads that list, so the
//! footer's `← for agents`, the **Agents** page and the switch keys always
//! agree with what is running.
//!
//! What this module decides:
//!
//! - **The door.** `←` on an empty composer opens the page, and `Alt+←`/`Alt+→`
//!   (or `Alt+b`/`Alt+f`) step to the previous or next agent, wrapping
//!   (`App::on_key_sessions_door`). With a draft they keep their cursor and
//!   word-motion meanings, and with no roster at all, as in a headless run,
//!   nothing changes.
//! - **The page's keys** (`App::on_key_sessions_page`): it owns every key
//!   while open, switches with Enter/→/a digit, starts an agent with `n`, and
//!   ends one with `x`, twice for one that is working or waiting.
//! - **What a session says about itself** ([`App::live_state`],
//!   [`App::live_title`]), which the deck collects into the roster.
//! - **The deck's rules**: when a quit must warn first ([`quit_warning`]),
//!   which key a switch must swallow ([`switch_key_dropped`]), and what a
//!   parked agent's change of state announces ([`live_notice`],
//!   [`turn_finished`], [`shown_state`]).

use super::views::TOOL_VIEW_PAGE;
use super::*;

/// The toast when `x` would end the only agent: ending it would be quitting,
/// and `/quit` already says that.
pub const SESSIONS_LAST_NOTICE: &str = "This is the only agent — /quit to leave";

/// The toast when `Alt+←`/`Alt+→` have nowhere to go: the one agent running
/// is the one on screen.
pub const SESSIONS_ALONE_NOTICE: &str = "No other agents running — /new starts one";

/// How long after a switch a key aimed at a permission prompt or a question
/// the switch revealed is dropped ([`switch_key_dropped`]): long enough for a
/// key typed against the old screen to arrive, short enough that a deliberate
/// answer is never lost.
pub const SWITCH_SETTLE: Duration = Duration::from_millis(300);

/// How far PageUp/PageDown move the page's highlight: the step every list
/// page shares.
const SESSIONS_PAGE: usize = TOOL_VIEW_PAGE;

/// How many characters of a conversation's first message make its title. The
/// page ellipsizes to its own width; this only keeps a pasted wall of text
/// from being flattened whole on every loop iteration.
const TITLE_MAX_CHARS: usize = 120;

/// What one agent is doing, as the roster shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiveSessionState {
    /// Idle with nothing new: never started, or seen since it last finished.
    Ready,
    /// A turn is running.
    Working,
    /// A permission prompt or a question is waiting for an answer.
    NeedsInput,
    /// A turn finished while another agent was on screen, and this one has
    /// not been looked at since ([`shown_state`]).
    Done,
}

impl LiveSessionState {
    /// Whether ending the agent would stop something it is in the middle of —
    /// what makes `x` ask twice and a quit warn first.
    #[must_use]
    pub const fn busy(self) -> bool {
        matches!(self, Self::Working | Self::NeedsInput)
    }
}

/// One agent on the roster ([`App::live_sessions`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSession {
    /// The conversation's first message on one line ([`App::live_title`]),
    /// or `None` for one that has none yet.
    pub title: Option<String>,
    /// What it is doing.
    pub state: LiveSessionState,
    /// Whether it is the agent on screen. Exactly one row is, on a roster the
    /// deck built.
    pub current: bool,
}

/// The open **Agents** page's state (`None` on [`App`] when closed).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionsPage {
    /// The highlighted row, an index into [`App::live_sessions`].
    pub selected: usize,
    /// The row a first `x` armed: the agent there is busy, so a second `x`
    /// ends it, and any other key disarms it.
    pub confirm_end: Option<usize>,
}

/// The warning a quit gives before it stops agents the user is not looking
/// at, or `None` when nothing busy would be stopped unseen. The agent on
/// screen never counts: quitting there was never asked about before.
#[must_use]
pub fn quit_warning(sessions: &[LiveSession]) -> Option<String> {
    let busy = sessions
        .iter()
        .filter(|session| !session.current && session.state.busy())
        .count();
    match busy {
        0 => None,
        1 => Some("1 other agent is still running — quit again to stop it".to_string()),
        n => Some(format!(
            "{n} other agents are still running — quit again to stop them"
        )),
    }
}

/// Whether a key arriving `since_switch` after a switch is dropped: only
/// while a permission prompt or a question is open (`modal_open`), and only
/// within [`SWITCH_SETTLE`]. A `y` typed in the old agent's composer must
/// never approve a tool call in the new one.
#[must_use]
pub fn switch_key_dropped(since_switch: Duration, modal_open: bool) -> bool {
    modal_open && since_switch < SWITCH_SETTLE
}

/// Whether a parked agent's turn just finished: it was working or waiting,
/// and now it is idle.
#[must_use]
pub const fn turn_finished(was: LiveSessionState, now: LiveSessionState) -> bool {
    was.busy() && matches!(now, LiveSessionState::Ready)
}

/// The state a row shows: an idle agent whose turn finished out of sight
/// (`unread`) is [`LiveSessionState::Done`] until it is looked at.
#[must_use]
pub const fn shown_state(raw: LiveSessionState, unread: bool) -> LiveSessionState {
    match raw {
        LiveSessionState::Ready if unread => LiveSessionState::Done,
        other => other,
    }
}

/// The toast a parked agent's change of state raises on the agent on screen,
/// naming it by its row on the page (`index`, from 0): it started waiting for
/// an answer, or its turn finished. Anything else is no news.
#[must_use]
pub fn live_notice(index: usize, was: LiveSessionState, now: LiveSessionState) -> Option<String> {
    let number = index + 1;
    if now == LiveSessionState::NeedsInput && was != LiveSessionState::NeedsInput {
        Some(format!(
            "Agent {number} needs your input — /agents to switch"
        ))
    } else if turn_finished(was, now) {
        Some(format!("Agent {number} finished — /agents to switch"))
    } else {
        None
    }
}

impl App {
    /// Take the roster the deck built. An open page keeps its highlight on a
    /// row that still exists, and drops an armed `x` when the list changed
    /// length: the armed row may be another agent now.
    pub fn set_live_sessions(&mut self, sessions: Vec<LiveSession>) {
        let resized = sessions.len() != self.live_sessions.len();
        self.live_sessions = sessions;
        let last = self.live_sessions.len().saturating_sub(1);
        if let Some(page) = self.sessions_page.as_mut() {
            page.selected = page.selected.min(last);
            if resized {
                page.confirm_end = None;
            }
        }
    }

    /// The roster's index of the agent on screen (0 when there is no roster).
    #[must_use]
    pub fn current_live_session(&self) -> usize {
        self.live_sessions
            .iter()
            .position(|session| session.current)
            .unwrap_or(0)
    }

    /// What this session is doing, for the roster: an open prompt outranks a
    /// running turn, since a turn waiting on the user is going nowhere.
    #[must_use]
    pub const fn live_state(&self) -> LiveSessionState {
        if self.modal_open() {
            LiveSessionState::NeedsInput
        } else if self.turn_active() {
            LiveSessionState::Working
        } else {
            LiveSessionState::Ready
        }
    }

    /// This session's title for the roster: its first user message (or `!`
    /// command), every whitespace run flattened to one space and cut at
    /// `TITLE_MAX_CHARS`. `None` until there is one.
    #[must_use]
    pub fn live_title(&self) -> Option<String> {
        self.history.iter().find_map(|item| match item {
            HistoryItem::Message(message) => title_of(message.role, &message.text),
            _ => None,
        })
    }

    /// Open the **Agents** page on the agent on screen. Takes the composer
    /// from the `?` band, the palette and the pickers, every page's rule.
    pub fn open_sessions_page(&mut self) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.sessions_page = Some(SessionsPage {
            selected: self.current_live_session(),
            confirm_end: None,
        });
    }

    /// Close the page: the composer comes back.
    pub fn close_sessions_page(&mut self) {
        self.sessions_page = None;
    }

    /// Whether `←` and the switch keys mean "agents" right now: a deck has
    /// reported a roster, and the composer is empty with nothing open on it.
    fn sessions_door(&self) -> bool {
        !self.live_sessions.is_empty()
            && self.input.is_empty()
            && !self.shell_mode
            && self.command_menu.is_none()
            && self.file_search.is_none()
            && self.skill_picker.is_none()
    }

    /// The footer's hint after its `←` key, where `←` means "agents" right
    /// now: `for agents` while this is the only one — the hint teaches the
    /// key — and `{n} agents` once there are others beside it. `None` with a
    /// draft, or with no deck.
    #[must_use]
    pub fn sessions_hint(&self) -> Option<String> {
        if !self.sessions_door() {
            return None;
        }
        Some(match self.live_sessions.len() {
            1 => "for agents".to_string(),
            n => format!("{n} agents"),
        })
    }

    /// Whether `key` is one of the door's right now — plain `←`, or
    /// `Alt+←`/`Alt+→`/`Alt+b`/`Alt+f` — so [`on_key_sessions_door`] takes it
    /// from the composer. False whenever there is a draft or no roster.
    ///
    /// [`on_key_sessions_door`]: App::on_key_sessions_door
    pub(super) fn sessions_door_takes(&self, key: KeyEvent) -> bool {
        let alt = key.modifiers == KeyModifiers::ALT;
        self.sessions_door()
            && match key.code {
                KeyCode::Left => alt || key.modifiers.is_empty(),
                KeyCode::Right | KeyCode::Char('b' | 'f') => alt,
                _ => false,
            }
    }

    /// A door key ([`sessions_door_takes`]): plain `←` opens the page,
    /// `Alt+←`/`Alt+b` step to the previous agent and `Alt+→`/`Alt+f` to the
    /// next.
    ///
    /// [`sessions_door_takes`]: App::sessions_door_takes
    pub(super) fn on_key_sessions_door(&mut self, key: KeyEvent) -> Action {
        match key.code {
            KeyCode::Left if key.modifiers.is_empty() => {
                self.open_sessions_page();
                Action::OpenSessionsPage
            }
            KeyCode::Left | KeyCode::Char('b') => self.step_session(-1),
            _ => self.step_session(1),
        }
    }

    /// Switch to the agent `delta` rows away, wrapping — or say there is none.
    fn step_session(&self, delta: isize) -> Action {
        let len = self.live_sessions.len();
        if len < 2 {
            return Action::Toast(SESSIONS_ALONE_NOTICE.to_string());
        }
        Action::SwitchSession(wrap_step(self.current_live_session(), len, delta))
    }

    /// Keys while the **Agents** page is open. It owns every key: ↑/↓ move
    /// (wrapping), PageUp/PageDown jump by [`SESSIONS_PAGE`] (clamped),
    /// Home/End to the ends, Enter, → or a digit switch, `n` starts an
    /// agent, `x` ends the highlighted one (twice when it is busy), and Esc,
    /// ← or Ctrl+C close the page. Any key but a second `x` disarms an armed
    /// one.
    pub(super) fn on_key_sessions_page(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_sessions_page();
            return Action::CloseSessionsPage;
        }
        let len = self.live_sessions.len();
        let Some(page) = self.sessions_page.as_mut() else {
            return Action::None;
        };
        let armed = page.confirm_end.take();
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Up => page.selected = wrap_step(page.selected, len, -1),
            KeyCode::Down => page.selected = wrap_step(page.selected, len, 1),
            KeyCode::PageUp => page.selected = page.selected.saturating_sub(SESSIONS_PAGE),
            KeyCode::PageDown => {
                page.selected = (page.selected + SESSIONS_PAGE).min(len.saturating_sub(1));
            }
            KeyCode::Home => page.selected = 0,
            KeyCode::End => page.selected = len.saturating_sub(1),
            KeyCode::Enter | KeyCode::Right => {
                let selected = page.selected;
                return self.pick_session(selected);
            }
            KeyCode::Char(c @ '1'..='9') if plain => {
                let index = (c as usize) - ('1' as usize);
                if index < len {
                    return self.pick_session(index);
                }
            }
            KeyCode::Char('n') if plain => {
                self.close_sessions_page();
                return Action::NewSession;
            }
            KeyCode::Char('x') if plain => {
                if len < 2 {
                    return Action::Toast(SESSIONS_LAST_NOTICE.to_string());
                }
                let index = page.selected;
                let busy = self
                    .live_sessions
                    .get(index)
                    .is_some_and(|session| session.state.busy());
                if busy && armed != Some(index) {
                    page.confirm_end = Some(index);
                    return Action::None;
                }
                return Action::EndSession(index);
            }
            KeyCode::Esc | KeyCode::Left => {
                self.close_sessions_page();
                return Action::CloseSessionsPage;
            }
            _ => {}
        }
        Action::None
    }

    /// Leave the page for the agent at `index`: a switch, or — for the agent
    /// already on screen — just the page closing.
    fn pick_session(&mut self, index: usize) -> Action {
        self.close_sessions_page();
        if index == self.current_live_session() {
            Action::CloseSessionsPage
        } else {
            Action::SwitchSession(index)
        }
    }
}

/// One message's title ([`App::live_title`]): `None` for a blank one or a
/// role that is not the user's input, so the hunt goes on.
fn title_of(role: Role, text: &str) -> Option<String> {
    let prefix = match role {
        Role::User => "",
        Role::Shell => "! ",
        Role::Assistant | Role::Error | Role::System => return None,
    };
    let mut title = String::from(prefix);
    let mut chars = 0;
    for word in text.split_whitespace() {
        for c in (chars > 0).then_some(' ').into_iter().chain(word.chars()) {
            if chars == TITLE_MAX_CHARS {
                // Cut where the cap falls, never behind a dangling space.
                title.truncate(title.trim_end().len());
                title.push('…');
                return Some(title);
            }
            title.push(c);
            chars += 1;
        }
    }
    (chars > 0).then_some(title)
}
