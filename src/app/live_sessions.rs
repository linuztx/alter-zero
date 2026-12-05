//! The **Agents** page — the live sessions running side by side in this
//! terminal — and the `← for agents` hint that opens it. See
//! `docs/sessions/live-sessions.md`.
//!
//! Every live session is a whole conversation of its own; the boundary keeps
//! the ones off screen parked and runs them anyway (`tui::lanes`). All this
//! side knows is what the boundary reports — [`LiveSessions`], one
//! [`LiveSessionRow`] per session, injected like the clocks — and what the
//! user does with it: the page is a read-only composer-replacing picker with
//! no text entry (the `/export` page's frame), whose answers are
//! [`Action::SwitchSession`], [`Action::NewSession`] and
//! [`Action::CloseSession`]. What a row says of a session is derived from
//! that session's own `App` ([`App::live_session_row`]), and the state that
//! belongs to the user rather than to a conversation follows the focus
//! ([`App::exchange_shared`]).

use super::*;

/// How many live sessions can run at once: one digit each on the page.
pub const MAX_LIVE_SESSIONS: usize = 9;

/// The most characters of a conversation's first message a row's title keeps
/// — the page ellipsizes it to the width anyway, and a pasted first message
/// should cost a short string per frame, not its whole length.
pub const LIVE_SESSION_TITLE_MAX: usize = 120;

/// What `n` at the cap says.
pub const LIVE_SESSIONS_FULL_NOTICE: &str = "At most 9 agents can run at once";

/// What `x` on the session on screen says: the page never closes the
/// conversation the user is in.
pub const LIVE_SESSION_ON_SCREEN_NOTICE: &str = "Switch to another agent before closing this one";

/// What a live session is doing, as its row on the page says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveSessionState {
    /// A turn is running, and has been for this long.
    Working(Duration),
    /// A permission prompt or a question waits on the user.
    Waiting,
    /// A turn ended while the user was in another session, and they have not
    /// looked since.
    Finished,
    /// Nothing running and nothing new.
    Idle,
}

impl LiveSessionState {
    /// The state as the row reads: `working 1m 12s`, `waiting for you`,
    /// `finished`, `idle` — the elapsed in the status line's own units
    /// ([`format_elapsed`]).
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Working(elapsed) => format!("working {}", format_elapsed(elapsed.as_secs())),
            Self::Waiting => "waiting for you".to_string(),
            Self::Finished => "finished".to_string(),
            Self::Idle => "idle".to_string(),
        }
    }
}

/// What the user hears when session `index` (as the page numbers it, from
/// zero) changed while it was off screen — `before` and `after` the event the
/// boundary just ran for it: a turn that ended, or a prompt that began
/// waiting on them. `None` for everything else, every streamed chunk
/// included. The boundary raises it as a toast (`docs/sessions/live-sessions.md`
/// *News from the others*).
#[must_use]
pub fn live_session_news(
    index: usize,
    before: LiveSessionState,
    after: LiveSessionState,
) -> Option<String> {
    let number = index + 1;
    match (before, after) {
        (LiveSessionState::Waiting, _) => None,
        (_, LiveSessionState::Waiting) => {
            Some(format!("Agent {number} is waiting for you · {SWITCH_HINT}"))
        }
        (LiveSessionState::Working(_), LiveSessionState::Finished) => {
            Some(format!("Agent {number} finished · {SWITCH_HINT}"))
        }
        _ => None,
    }
}

/// How a news toast says where to look.
const SWITCH_HINT: &str = "← to switch";

/// One live session as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSessionRow {
    /// The conversation's first message on one line — the `/resume`
    /// picker's preview, cut to [`LIVE_SESSION_TITLE_MAX`] — or `None` before
    /// it has one (the page says `New session`).
    pub title: Option<String>,
    /// What it is doing.
    pub state: LiveSessionState,
}

/// Every live session, in the order they were opened, as the boundary last
/// reported them ([`App::set_live_sessions`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveSessions {
    /// One row per session.
    pub rows: Vec<LiveSessionRow>,
    /// Which row is the session on screen.
    pub current: usize,
}

/// The open Agents page's state (`None` on [`App`] when closed): which row
/// the `❯` sits on. The rows are [`App::live_sessions`]'.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionsPicker {
    /// Index of the highlighted row.
    pub selected: usize,
}

impl App {
    /// The boundary's report of every live session (`None` where there is no
    /// screen to switch on — a headless run, a unit test — which hides the
    /// hint and leaves ← to the cursor). Injected before each draw, the
    /// clocks' pattern; a page left highlighting a row that is gone is pulled
    /// back onto the list.
    pub fn set_live_sessions(&mut self, sessions: Option<LiveSessions>) {
        let len = sessions.as_ref().map_or(0, |sessions| sessions.rows.len());
        self.live_sessions = sessions;
        if let Some(picker) = self.sessions_picker.as_mut() {
            picker.selected = picker.selected.min(len.saturating_sub(1));
        }
    }

    /// What [`set_live_sessions`](Self::set_live_sessions) last injected.
    #[must_use]
    pub const fn live_sessions(&self) -> Option<&LiveSessions> {
        self.live_sessions.as_ref()
    }

    /// Whether the footer offers `← for agents`, and so whether ← opens the
    /// page: the boundary reports live sessions, and the composer is empty and
    /// plain — the conversation view, no palette, picker, page, prompt or
    /// band over it, no `!` shell mode, Ctrl+R search, primed backtrack, lit
    /// shell indicator or roster selection, and no subagent's own view (whose
    /// footer is about that agent). Codex's rule: the hint does not wait for a
    /// second session — it is how the user finds out they can start one.
    #[must_use]
    pub fn sessions_hint_visible(&self) -> bool {
        self.live_sessions.is_some()
            && self.view == View::Conversation
            && self.input.is_empty()
            && !self.shell_mode
            && self.history_search.is_none()
            && !self.backtrack.primed
            && !self.shortcuts_open
            && !self.background_focus
            && self.agent_selection.is_none()
            && self.agent_view.is_none()
            && self.command_menu.is_none()
            && self.file_search.is_none()
            && self.skill_picker.is_none()
            && self.sessions_picker.is_none()
            && self.ask.is_none()
            && self.resume_picker.is_none()
            && self.background_hint_elapsed_gate_open()
    }

    /// Every page and prompt that replaces the composer is closed — the list
    /// [`background_hint_elapsed`](Self::background_hint_elapsed) guards with.
    const fn background_hint_elapsed_gate_open(&self) -> bool {
        self.permission.is_none()
            && self.background_view.is_none()
            && self.model_picker.is_none()
            && self.key_onboarding.is_none()
            && self.settings_picker.is_none()
            && self.hooks_menu.is_none()
            && self.skills_menu.is_none()
            && self.mascot_picker.is_none()
            && self.spinner_picker.is_none()
            && self.theme_picker.is_none()
            && self.donate_picker.is_none()
            && self.sponsor_page.is_none()
            && self.discord_page.is_none()
            && self.secrets_page.is_none()
            && self.export_picker.is_none()
            && self.effort_picker.is_none()
            && self.context_usage.is_none()
            && self.usage_page.is_none()
            && self.mcp_menu.is_none()
            && self.plugins_menu.is_none()
            && self.config_review.is_none()
    }

    /// Open the Agents page, the highlight on the session on screen — ← on
    /// an empty composer ([`sessions_hint_visible`](Self::sessions_hint_visible)).
    pub(super) fn open_sessions_picker(&mut self) {
        let current = self
            .live_sessions
            .as_ref()
            .map_or(0, |sessions| sessions.current);
        self.sessions_picker = Some(SessionsPicker { selected: current });
    }

    /// Dismiss the page: the composer returns. No view change — it was
    /// never an overlay.
    pub fn close_sessions_picker(&mut self) {
        self.sessions_picker = None;
    }

    /// Keys while the Agents page is open. Owns **every** key (routed at the
    /// top of [`on_key`]): ↑/↓ move wrapping at the ends, Home/End jump, a
    /// digit jumps to its row **and switches**, Enter switches to the
    /// highlighted session (on the one on screen it only closes the page),
    /// `n` starts a new session, `x` closes the highlighted one but never the
    /// one on screen, and Esc, ← and Ctrl+C close the page.
    ///
    /// [`on_key`]: App::on_key
    pub(super) fn on_key_sessions_picker(&mut self, key: KeyEvent) -> Action {
        // Ctrl+C closes the page (never quits — the picker family's rule).
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_sessions_picker();
            return Action::CloseSessionsPicker;
        }
        let (len, current) = self
            .live_sessions
            .as_ref()
            .map_or((0, 0), |sessions| (sessions.rows.len(), sessions.current));
        let Some(picker) = self.sessions_picker.as_mut() else {
            return Action::None;
        };
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Up => picker.selected = wrap_step(picker.selected, len, -1),
            KeyCode::Down => picker.selected = wrap_step(picker.selected, len, 1),
            KeyCode::Home => picker.selected = 0,
            KeyCode::End => picker.selected = len.saturating_sub(1),
            KeyCode::Enter => {
                let selected = picker.selected;
                return self.pick_session(selected, current);
            }
            // Digits jump to their row and switch (the `/export` page's
            // jump-activate rule); one past the rows names nothing.
            KeyCode::Char(c @ '1'..='9') if plain => {
                let index = (c as usize) - ('1' as usize);
                if index < len {
                    return self.pick_session(index, current);
                }
            }
            KeyCode::Char('n') if plain => {
                if len >= MAX_LIVE_SESSIONS {
                    return Action::Toast(LIVE_SESSIONS_FULL_NOTICE.to_string());
                }
                self.close_sessions_picker();
                return Action::NewSession;
            }
            KeyCode::Char('x') if plain => {
                if picker.selected == current {
                    return Action::Toast(LIVE_SESSION_ON_SCREEN_NOTICE.to_string());
                }
                if picker.selected < len {
                    return Action::CloseSession(picker.selected);
                }
            }
            KeyCode::Esc | KeyCode::Left => {
                self.close_sessions_picker();
                return Action::CloseSessionsPicker;
            }
            _ => {}
        }
        Action::None
    }

    /// Enter or a digit chose row `index`: the page closes, and the answer is
    /// a switch — or nothing more when that row is the session on screen.
    fn pick_session(&mut self, index: usize, current: usize) -> Action {
        self.close_sessions_picker();
        if index == current {
            Action::CloseSessionsPicker
        } else {
            Action::SwitchSession(index)
        }
    }

    /// The row this conversation gives the page: its title — the first
    /// message, the `/resume` preview's rule — and its state. `working` is how
    /// long its turn has run (the boundary's clock), `unseen` whether a turn
    /// ended while the user was elsewhere. A prompt waiting on the user
    /// outranks the turn it blocks, and a running turn an unseen finish.
    #[must_use]
    pub fn live_session_row(&self, working: Option<Duration>, unseen: bool) -> LiveSessionRow {
        let state = if self.permission.is_some() || self.ask.is_some() {
            LiveSessionState::Waiting
        } else if self.turn_active() {
            LiveSessionState::Working(working.unwrap_or_default())
        } else if unseen {
            LiveSessionState::Finished
        } else {
            LiveSessionState::Idle
        };
        LiveSessionRow {
            title: session_title(&self.history),
            state,
        }
    }

    /// Trade the state that belongs to the **user** rather than to one
    /// conversation with `other` — the input history (↑ recall and the
    /// unpersisted drain), the `/settings` knobs, the theme, spinner and
    /// mascot choices, the tip walk, the secrets' metadata and redactor, the
    /// toast, the usage-since-launch ledger and the live sessions' report —
    /// so it stays with whichever `App` is on screen when the boundary swaps
    /// two conversations. Self-inverse: a second exchange puts everything
    /// back (`docs/sessions/live-sessions.md`).
    pub fn exchange_shared(&mut self, other: &mut Self) {
        std::mem::swap(&mut self.input_history, &mut other.input_history);
        std::mem::swap(&mut self.settings, &mut other.settings);
        std::mem::swap(&mut self.theme, &mut other.theme);
        std::mem::swap(&mut self.spinner, &mut other.spinner);
        std::mem::swap(&mut self.mascot, &mut other.mascot);
        std::mem::swap(&mut self.tip_cursor, &mut other.tip_cursor);
        std::mem::swap(&mut self.secret_metas, &mut other.secret_metas);
        std::mem::swap(&mut self.secret_redactor, &mut other.secret_redactor);
        std::mem::swap(&mut self.toast, &mut other.toast);
        std::mem::swap(&mut self.usage_since_launch, &mut other.usage_since_launch);
        std::mem::swap(&mut self.live_sessions, &mut other.live_sessions);
    }
}

/// A conversation's title: its first user (or `!` shell) message with every
/// whitespace run flattened to one space — `session::preview_of`'s rule —
/// stopping at [`LIVE_SESSION_TITLE_MAX`] characters, so the walk never reads
/// further into a long message than the title can show.
fn session_title(history: &[HistoryItem]) -> Option<String> {
    history.iter().find_map(|item| {
        let HistoryItem::Message(message) = item else {
            return None;
        };
        let prefix = match message.role {
            Role::User => "",
            Role::Shell => "! ",
            Role::Assistant | Role::Error | Role::System => return None,
        };
        let mut title = String::from(prefix);
        let mut count = prefix.chars().count();
        let mut words = 0;
        'words: for word in message.text.split_whitespace() {
            if words > 0 {
                if count >= LIVE_SESSION_TITLE_MAX {
                    break;
                }
                title.push(' ');
                count += 1;
            }
            words += 1;
            for ch in word.chars() {
                if count >= LIVE_SESSION_TITLE_MAX {
                    break 'words;
                }
                title.push(ch);
                count += 1;
            }
        }
        (words > 0).then_some(title)
    })
}
