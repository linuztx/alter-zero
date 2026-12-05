//! The agents overview (`←` for agents) and the **session switch**: the one
//! seam that decides which conversation the inline screen shows — the main
//! session or a subagent's own session view — and the page that lists them
//! all. See `docs/agents/agents-overview.md`.
//!
//! Codex's TUI renders one thread at a time, keeps every thread folding into
//! its own event store, and answers a switch by rebuilding the screen from
//! the target's store. This crate already has that shape — `history` for the
//! main session, `AgentRun::history` for each agent, a purge rebuild on every
//! switch — so what lives here is the part that was spread across key arms:
//! *which* sessions exist ([`App::session_targets`]), which one is on screen
//! ([`App::session_in_view`]), and the one function every user-driven switch
//! goes through ([`App::switch_session`]).

use super::*;

/// One conversation the inline screen can show: the main session, or a
/// subagent's own session view. Codex's thread, in a process that runs one
/// root conversation and its subagents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionTarget {
    /// The main session — the conversation the user started.
    Main,
    /// The subagent with this id (`AgentRun::id`).
    Agent(String),
}

/// The open agents overview's state (`None` on [`App`] when closed): which
/// session the `❯` sits on. A [`SessionTarget`] rather than an index, so a
/// roster that grows or shrinks underneath keeps the `❯` on the same session;
/// the rows themselves are derived from the roster on every draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentsOverview {
    /// The highlighted session.
    pub selected: SessionTarget,
}

impl App {
    /// Every session the user can switch to, in the order the overview lists
    /// them and Alt+←/→ walk them: the main session first, then the visible
    /// roster ([`visible_agents`](App::visible_agents)) in launch order.
    /// Derived per call — the roster is the one record of which agents exist.
    #[must_use]
    pub fn session_targets(&self) -> Vec<SessionTarget> {
        std::iter::once(SessionTarget::Main)
            .chain(
                self.visible_agents()
                    .into_iter()
                    .map(|run| SessionTarget::Agent(run.id.clone())),
            )
            .collect()
    }

    /// The session on screen: [`SessionTarget::Main`], or the agent whose
    /// session view is open. Derived from [`agent_view`](App::agent_view),
    /// never kept twice.
    #[must_use]
    pub fn session_in_view(&self) -> SessionTarget {
        self.agent_view
            .clone()
            .map_or(SessionTarget::Main, SessionTarget::Agent)
    }

    /// Can the keys reach the sessions? At least one visible agent to switch
    /// to, and an idle-looking composer: empty, not in shell mode, no palette
    /// or file picker open. The one gate for ← (the overview), Alt+←/→ (the
    /// cycle), ↓ into the footer roster, and the footer's `← for agents`
    /// hint, so the hint is on screen exactly when its key works.
    #[must_use]
    pub fn agents_navigable(&self) -> bool {
        !self.visible_agents().is_empty()
            && self.input.is_empty()
            && !self.shell_mode
            && self.command_menu.is_none()
            && self.file_search.is_none()
    }

    /// Switch the screen to `target` — the one seam every user-driven switch
    /// goes through (the overview's Enter, Alt+←/→, the roster's Enter). To an
    /// agent: open its session view, which also makes it the roster's
    /// remembered pick, and hand the boundary [`Action::ViewAgent`]. To main:
    /// close the view and hand it [`Action::LeaveAgentView`]. Both are answered
    /// with a purge rebuild from the target's own transcript. The session
    /// already in view, or an agent no longer listed, is [`Action::None`].
    pub fn switch_session(&mut self, target: &SessionTarget) -> Action {
        match target {
            SessionTarget::Main => {
                if self.agent_view.take().is_some() {
                    Action::LeaveAgentView
                } else {
                    Action::None
                }
            }
            SessionTarget::Agent(id) => {
                if self.agent_view.as_deref() == Some(id.as_str())
                    || !self.visible_agents().iter().any(|run| run.id == *id)
                {
                    return Action::None;
                }
                self.open_agent_view(id);
                Action::ViewAgent(id.clone())
            }
        }
    }

    /// Alt+← (`delta` −1) / Alt+→ (+1): switch to the previous / next session
    /// in [`session_targets`](App::session_targets) order, wrapping at both
    /// ends — Codex's ⌥←/⌥→. With one agent it toggles between main and it.
    pub fn cycle_session(&mut self, delta: isize) -> Action {
        let targets = self.session_targets();
        let current = self.session_in_view();
        let index = targets
            .iter()
            .position(|target| *target == current)
            .unwrap_or(0);
        let next = targets[wrap_step(index, targets.len(), delta)].clone();
        self.switch_session(&next)
    }

    /// Open the overview (← on an idle empty composer), the `❯` on the
    /// roster's remembered pick (`App::agent_selection_start`) — the agent
    /// last viewed or picked, else main — so ← then Enter goes back to it.
    /// Abandons whatever shared the composer, the roster's own `❯` included.
    pub fn open_agents_overview(&mut self) {
        let selected = self
            .session_targets()
            .get(self.agent_selection_start())
            .cloned()
            .unwrap_or(SessionTarget::Main);
        self.shortcuts_open = false;
        self.backtrack = Backtrack::default();
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.background_focus = false;
        self.agent_selection = None;
        self.agents_overview = Some(AgentsOverview { selected });
    }

    /// Close the overview; the composer returns on the next draw. No switch.
    pub fn close_agents_overview(&mut self) {
        self.agents_overview = None;
    }

    /// The roster just lost the agent `id` (a clear or a sweep), which stood
    /// at `index` in [`session_targets`](App::session_targets) before it
    /// left. An overview highlighting it hands the `❯` to the session that
    /// took its place — the one after it, or the one before at the end of the
    /// list — and an overview with no agent left to switch to closes.
    pub(super) fn agents_overview_lost(&mut self, id: &str, index: Option<usize>) {
        let targets = self.session_targets();
        let Some(overview) = self.agents_overview.as_mut() else {
            return;
        };
        if targets.len() < 2 {
            self.agents_overview = None;
            return;
        }
        if overview.selected == SessionTarget::Agent(id.to_string()) {
            let index = index.unwrap_or(0).min(targets.len() - 1);
            overview.selected = targets[index].clone();
        }
    }

    /// Where `id` stands in [`session_targets`](App::session_targets) — what
    /// [`agents_overview_lost`](App::agents_overview_lost) needs once it has
    /// gone.
    pub(super) fn session_index(&self, id: &str) -> Option<usize> {
        self.visible_agents()
            .iter()
            .position(|run| run.id == id)
            .map(|index| index + 1)
    }

    /// Keys while the overview is open — it owns **every** key (routed at the
    /// top of [`on_key`](App::on_key), beside the ↓ shell manager). ↑/↓ move,
    /// wrapping at the ends; Home/End jump; Enter or → switch to the
    /// highlighted session and close the page; `x` stops the highlighted agent
    /// (or clears a settled row); Esc and Ctrl+C close. ← does nothing: a held
    /// ← is a run of presses, and the first one opened the page the rest must
    /// not close again.
    pub(super) fn on_key_agents_overview(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_agents_overview();
            return Action::None;
        }
        let targets = self.session_targets();
        let Some(overview) = self.agents_overview.as_mut() else {
            return Action::None;
        };
        let index = targets
            .iter()
            .position(|target| *target == overview.selected)
            .unwrap_or(0);
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        // Enter, or a plain → (Codex's "open"), switches and closes the page.
        if key.code == KeyCode::Enter || (key.code == KeyCode::Right && plain) {
            let target = overview.selected.clone();
            self.close_agents_overview();
            return self.switch_session(&target);
        }
        let step = |delta| targets[wrap_step(index, targets.len(), delta)].clone();
        match key.code {
            KeyCode::Up => overview.selected = step(-1),
            KeyCode::Down => overview.selected = step(1),
            KeyCode::Home => overview.selected = targets[0].clone(),
            KeyCode::End => overview.selected = targets[targets.len() - 1].clone(),
            KeyCode::Char('x') if plain => {
                if let SessionTarget::Agent(id) = &overview.selected {
                    return Action::StopAgent(id.clone());
                }
            }
            KeyCode::Esc => self.close_agents_overview(),
            _ => {}
        }
        Action::None
    }
}
