//! The ← agents overview: the page that lists every conversation the screen
//! can show — the lead's and each subagent's — and switches between them,
//! and the one session switch every way of changing the conversation on
//! screen goes through (the overview, the footer roster, Alt+←/→).
//! See `docs/agents/agents-overview.md`.

use super::*;

/// A conversation the screen can show: codex's *thread*, in an app whose
/// subagents run in-process. Each keeps running whether or not it is on
/// screen, and its transcript is its own (`App::history` for the lead,
/// [`AgentRun::history`] for an agent), so putting one on screen is a purge
/// rebuild from that transcript, never a move of live state
/// (`docs/agents/agents-overview.md`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SessionRef {
    /// The main conversation — the lead agent's.
    Main,
    /// A subagent's own conversation, by its registry id.
    Agent(String),
}

/// Which way Alt+←/→ steps through [`App::sessions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStep {
    /// Toward `main` and the agents launched earlier, wrapping at the front.
    Previous,
    /// Toward the agents launched later, wrapping back to `main`.
    Next,
}

/// The open ← agents overview (`docs/agents/agents-overview.md`): which
/// session is highlighted — by identity, so a roster that grows or loses a
/// row under the page keeps the highlight on the same conversation — and the
/// row it last sat on, where the highlight lands when its own session leaves
/// the roster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentsOverview {
    selected: SessionRef,
    row: usize,
}

impl AgentsOverview {
    /// The highlighted session — what Enter puts on screen.
    #[must_use]
    pub const fn selected(&self) -> &SessionRef {
        &self.selected
    }
}

impl App {
    /// Every conversation the screen can show, in the order the overview
    /// lists them and Alt+←/→ walks them: `main`, then each agent the roster
    /// lists, in launch order — codex's first-seen order, which a later
    /// update never reshuffles. A row the user cleared is no session.
    #[must_use]
    pub fn sessions(&self) -> Vec<SessionRef> {
        std::iter::once(SessionRef::Main)
            .chain(
                self.visible_agents()
                    .into_iter()
                    .map(|agent| SessionRef::Agent(agent.id.clone())),
            )
            .collect()
    }

    /// The conversation on screen: an agent's while its session view is open,
    /// else `main`. Navigation starts from here — never from a highlight or a
    /// memory, which would make Alt+←/→ jump somewhere the user isn't
    /// looking (codex's `adjacent_thread_id` rule).
    #[must_use]
    pub fn viewed_session(&self) -> SessionRef {
        self.agent_view
            .as_ref()
            .map_or(SessionRef::Main, |id| SessionRef::Agent(id.clone()))
    }

    /// The open ← agents overview, if it is.
    #[must_use]
    pub const fn agents_overview(&self) -> Option<&AgentsOverview> {
        self.agents_overview.as_ref()
    }

    /// Should the footer offer `← for agents`? Exactly when ← would open the
    /// overview: an idle-looking composer — empty, no shell mode, no band —
    /// with another session to switch to, and the page not open already.
    #[must_use]
    pub fn agents_hint_visible(&self) -> bool {
        self.agents_overview.is_none() && self.agent_selectable()
    }

    /// Open the ← agents overview with the session on screen highlighted,
    /// dismissing what shared the composer's keys (the `?` band, a primed
    /// backtrack, the footer's shell highlight and roster selection).
    pub fn open_agents_overview(&mut self) {
        let selected = self.viewed_session();
        let row = self
            .sessions()
            .iter()
            .position(|session| *session == selected)
            .unwrap_or(0);
        self.shortcuts_open = false;
        self.backtrack = Backtrack::default();
        self.background_focus = false;
        self.agent_selection = None;
        self.agents_overview = Some(AgentsOverview { selected, row });
    }

    /// Close the ← agents overview; the composer returns on the next draw.
    pub fn close_agents_overview(&mut self) {
        self.agents_overview = None;
    }

    /// Put `target` on screen — the **one** switch: the overview's Enter,
    /// the footer roster's Enter and Alt+←/→ all come here, so they cannot
    /// disagree about what a switch does. The state changes now and the
    /// returned action tells the loop to purge-rebuild the screen from the
    /// target's transcript; `Action::None` when the target is already on
    /// screen or is no longer listed.
    pub fn switch_session(&mut self, target: SessionRef) -> Action {
        if target == self.viewed_session() {
            return Action::None;
        }
        match target {
            SessionRef::Main => {
                self.close_agent_view();
                Action::LeaveAgentView
            }
            SessionRef::Agent(id) => {
                if !self.visible_agents().iter().any(|agent| agent.id == id) {
                    return Action::None;
                }
                self.open_agent_view(&id);
                Action::ViewAgent(id)
            }
        }
    }

    /// The session one `step` from the one on screen, wrapping at both ends
    /// — `None` when there is no other session to step to.
    #[must_use]
    pub fn adjacent_session(&self, step: SessionStep) -> Option<SessionRef> {
        let sessions = self.sessions();
        let len = sessions.len();
        if len < 2 {
            return None;
        }
        let current = self.viewed_session();
        let at = sessions
            .iter()
            .position(|session| *session == current)
            .unwrap_or(0);
        let next = match step {
            SessionStep::Next => (at + 1) % len,
            SessionStep::Previous => (at + len - 1) % len,
        };
        sessions.into_iter().nth(next)
    }

    /// Alt+←/→ (and the Option+b/f a terminal may send for them): switch
    /// straight to the previous or next session, the overview unopened.
    pub(super) fn step_session(&mut self, step: SessionStep) -> Action {
        self.adjacent_session(step)
            .map_or(Action::None, |target| self.switch_session(target))
    }

    /// Re-seat the open overview after a row left the roster: the highlight
    /// stays on its session while that is still listed, moves to the row
    /// that took its place when it is not, and the page closes once no agent
    /// is left — a switcher over `main` alone has nothing to switch to (the
    /// ↓ shell manager's rule for its last shell, `docs/tools/background.md`).
    pub(super) fn reseat_agents_overview(&mut self) {
        let sessions = self.sessions();
        let Some(overview) = self.agents_overview.as_mut() else {
            return;
        };
        if sessions.len() < 2 {
            self.agents_overview = None;
            return;
        }
        match sessions
            .iter()
            .position(|session| *session == overview.selected)
        {
            Some(row) => overview.row = row,
            None => {
                let row = overview.row.min(sessions.len() - 1);
                overview.row = row;
                overview.selected = sessions[row].clone();
            }
        }
    }

    /// Keys while the ← agents overview is open — it owns **every** key,
    /// like the ↓ shell manager: ↑/↓ move the highlight (wrapping), Enter or
    /// → switch to the highlighted session and close the page, `x` stops the
    /// highlighted agent (or clears one that has settled), Esc, ← and Ctrl+C
    /// close it. See `docs/agents/agents-overview.md`.
    pub(super) fn on_key_agents_overview(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_agents_overview();
            return Action::None;
        }
        let sessions = self.sessions();
        let Some(overview) = self.agents_overview.as_mut() else {
            return Action::None;
        };
        match key.code {
            KeyCode::Up | KeyCode::Down => {
                let delta = if key.code == KeyCode::Up { -1 } else { 1 };
                // Step from where the highlighted session sits *now* — the
                // roster may have grown or shrunk under the page since the
                // last key — and only fall back to the remembered row when
                // that session has gone.
                let at = sessions
                    .iter()
                    .position(|session| *session == overview.selected)
                    .unwrap_or(overview.row);
                let row = wrap_step(at, sessions.len(), delta);
                if let Some(session) = sessions.get(row) {
                    overview.row = row;
                    overview.selected = session.clone();
                }
            }
            KeyCode::Enter | KeyCode::Right => {
                let target = overview.selected.clone();
                self.close_agents_overview();
                return self.switch_session(target);
            }
            KeyCode::Char('x') => {
                if let SessionRef::Agent(id) = &overview.selected {
                    return Action::StopAgent(id.clone());
                }
            }
            KeyCode::Esc | KeyCode::Left => self.close_agents_overview(),
            _ => {}
        }
        Action::None
    }
}
