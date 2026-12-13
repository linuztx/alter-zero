//! The agent command center: one page listing the conversation and every
//! agent it started, which switches the screen to any of them — `←` on an
//! empty composer, or `/agents`. See `docs/agents/command-center.md`.
//!
//! A menu (`docs/architecture/tui-design.md` *The families*) after the ↓
//! manager's list ([`super::background`]): no text entry, the `❯` on the
//! highlighted row, every key owned while open. Its rows are **derived** on
//! every read from the roster, the retired list and the turn state — the
//! page stores only its tab and which row is highlighted, by id, so rows
//! that come and go underneath never leave it pointing at the wrong one.

use super::*;

/// The toast `/agents` answers with when the conversation has no agent to
/// list.
pub const AGENT_CENTER_EMPTY_NOTICE: &str = "No agents in this conversation";

/// The page's filters, in the order its strip shows them: codex's, without
/// its `Needs you` (a prompt that needs the user here is a modal over every
/// page, so no row could ever wait in it). A row's tab says **where** it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AgentCenterTab {
    /// Every row.
    #[default]
    All,
    /// Main while a turn runs; an agent whose run is under way.
    Working,
    /// Main when idle; an agent that settled and is still on the roster.
    Ready,
    /// An agent the roster swept after its linger, kept for the lead's
    /// resume (`docs/agents/agent-tools.md` *Retention*).
    Inactive,
}

impl AgentCenterTab {
    /// The tabs, in the strip's order.
    pub const ALL: [Self; 4] = [Self::All, Self::Working, Self::Ready, Self::Inactive];

    /// The tab's name on its chip.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Working => "Working",
            Self::Ready => "Ready",
            Self::Inactive => "Inactive",
        }
    }

    /// The tab `delta` steps along the strip, wrapping at either end.
    fn step(self, delta: isize) -> Self {
        let at = Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        Self::ALL[wrap_step(at, Self::ALL.len(), delta)]
    }

    /// Does this tab list a row whose own tab is `row`?
    #[must_use]
    pub fn holds(self, row: Self) -> bool {
        self == Self::All || self == row
    }
}

/// What a row's status column says — **how** the session is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentCenterStatus {
    /// Main's turn, or an agent's run (or the follow-up about to start
    /// one), is under way.
    Working,
    /// Main, idle.
    Ready,
    /// An agent that finished on its own.
    Done,
    /// An agent whose backend failed.
    Failed,
    /// An agent stopped before it finished.
    Stopped,
}

impl AgentCenterStatus {
    /// The status word.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::Ready => "Ready",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
        }
    }
}

/// One row of the page, derived from the roster ([`App::agent_center_rows`]).
#[derive(Debug, Clone, Copy)]
pub struct AgentCenterRow<'a> {
    /// The agent the row is, or `None` for the main conversation.
    pub run: Option<&'a AgentRun>,
    /// How it is.
    pub status: AgentCenterStatus,
    /// Where it is: [`AgentCenterTab::Working`], [`AgentCenterTab::Ready`]
    /// or [`AgentCenterTab::Inactive`], never `All`.
    pub tab: AgentCenterTab,
}

impl AgentCenterRow<'_> {
    /// The agent's id, or `None` for the main row.
    #[must_use]
    pub fn agent_id(&self) -> Option<&str> {
        self.run.map(|run| run.id.as_str())
    }
}

/// The open page's state (`None` on [`App`] when closed): its tab, and the
/// highlighted row — by id (`None` = main), with the index it was last at,
/// where the highlight falls when that row leaves the tab.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct AgentCenter {
    /// The tab on show.
    pub tab: AgentCenterTab,
    /// The highlighted row's agent id, `None` for main.
    selected: Option<String>,
    /// Where that row was in the tab's rows when last highlighted.
    index: usize,
}

/// The row's activity, from an agent's run: busy while its run is under way
/// or a Tab follow-up waits to start the next (herdr's busy rule), else how
/// it ended.
fn agent_status(run: &AgentRun) -> AgentCenterStatus {
    let busy = !run.status.is_final() || !run.queued.is_empty() || !run.followups.is_empty();
    if busy {
        return AgentCenterStatus::Working;
    }
    match run.status {
        crate::agents::AgentStatus::Done => AgentCenterStatus::Done,
        crate::agents::AgentStatus::Failed => AgentCenterStatus::Failed,
        _ => AgentCenterStatus::Stopped,
    }
}

/// An agent's row: its status, and its tab — Working while busy, else
/// Inactive once `swept` off the roster, Ready while still on it.
fn agent_row(run: &AgentRun, swept: bool) -> AgentCenterRow<'_> {
    let status = agent_status(run);
    let tab = if status == AgentCenterStatus::Working {
        AgentCenterTab::Working
    } else if swept {
        AgentCenterTab::Inactive
    } else {
        AgentCenterTab::Ready
    };
    AgentCenterRow {
        run: Some(run),
        status,
        tab,
    }
}

impl App {
    /// Every row the page could list, in its order — main, the roster's
    /// agents in launch order, the swept ones newest first — kept to those
    /// `tab` holds. A row the user cleared is never listed.
    #[must_use]
    pub fn agent_center_rows(&self, tab: AgentCenterTab) -> Vec<AgentCenterRow<'_>> {
        let main = if self.turn_active() {
            AgentCenterRow {
                run: None,
                status: AgentCenterStatus::Working,
                tab: AgentCenterTab::Working,
            }
        } else {
            AgentCenterRow {
                run: None,
                status: AgentCenterStatus::Ready,
                tab: AgentCenterTab::Ready,
            }
        };
        let roster = self
            .agents
            .iter()
            .filter(|run| !run.hidden)
            .map(|run| agent_row(run, false));
        let swept = self
            .retired_agents
            .iter()
            .rev()
            .filter(|run| !run.hidden)
            .map(|run| agent_row(run, true));
        std::iter::once(main)
            .chain(roster)
            .chain(swept)
            .filter(|row| tab.holds(row.tab))
            .collect()
    }

    /// The highlighted row's index among the open tab's rows: the row with
    /// the highlighted id, else the one that took its place, else the last —
    /// `None` when the page is closed or its tab lists nothing.
    #[must_use]
    pub fn agent_center_selected(&self) -> Option<usize> {
        let center = self.agent_center.as_ref()?;
        let rows = self.agent_center_rows(center.tab);
        Self::resolve_center_row(center, &rows)
    }

    /// [`agent_center_selected`](Self::agent_center_selected) over rows the
    /// caller already derived.
    fn resolve_center_row(center: &AgentCenter, rows: &[AgentCenterRow<'_>]) -> Option<usize> {
        let last = rows.len().checked_sub(1)?;
        Some(
            rows.iter()
                .position(|row| row.agent_id() == center.selected.as_deref())
                .unwrap_or_else(|| center.index.min(last)),
        )
    }

    /// Has the conversation an agent the page would list?
    pub(super) fn has_center_agents(&self) -> bool {
        self.agents
            .iter()
            .chain(self.retired_agents.iter())
            .any(|run| !run.hidden)
    }

    /// Would `←` open the page now? An empty composer outside shell mode,
    /// no band open, and an agent to list — the condition the roster's
    /// `← for agents` hint shows on, too.
    #[must_use]
    pub fn agent_center_openable(&self) -> bool {
        self.input.is_empty()
            && !self.shell_mode
            && !self.shortcuts_open
            && self.command_menu.is_none()
            && self.file_search.is_none()
            && self.skill_picker.is_none()
            && self.has_center_agents()
    }

    /// Open the page under **All**, on the session in view.
    pub fn open_agent_center(&mut self) {
        let in_view = self.agent_view.clone();
        self.open_agent_center_on(in_view);
    }

    /// Open the page under **All**, highlighting the agent `id` (`None` =
    /// main) — every page's open rule first: the bands, a primed backtrack,
    /// the ↓ focus and roster selection all give way to it.
    pub(super) fn open_agent_center_on(&mut self, id: Option<String>) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.agent_selection = None;
        self.background_focus = false;
        let rows = self.agent_center_rows(AgentCenterTab::All);
        let index = rows
            .iter()
            .position(|row| row.agent_id() == id.as_deref())
            .unwrap_or(0);
        let selected = rows
            .get(index)
            .and_then(|row| row.agent_id())
            .map(str::to_string);
        self.agent_center = Some(AgentCenter {
            tab: AgentCenterTab::All,
            selected,
            index,
        });
    }

    /// Close the page: the composer returns.
    pub fn close_agent_center(&mut self) {
        self.agent_center = None;
    }

    /// Highlight the open tab's row `index`.
    fn select_center_row(&mut self, index: usize) {
        let Some(tab) = self.agent_center.as_ref().map(|center| center.tab) else {
            return;
        };
        let selected = self
            .agent_center_rows(tab)
            .get(index)
            .and_then(|row| row.agent_id())
            .map(str::to_string);
        if let Some(center) = self.agent_center.as_mut() {
            center.selected = selected;
            center.index = index;
        }
    }

    /// Move to the tab `delta` steps along the strip, keeping the highlight
    /// on its row when the new tab lists it, else on the new tab's first.
    fn step_center_tab(&mut self, delta: isize) {
        let Some(center) = self.agent_center.as_ref() else {
            return;
        };
        let tab = center.tab.step(delta);
        let rows = self.agent_center_rows(tab);
        let index = rows
            .iter()
            .position(|row| row.agent_id() == center.selected.as_deref());
        let selected = match index {
            Some(_) => center.selected.clone(),
            None => rows.first().map_or_else(
                || center.selected.clone(),
                |row| row.agent_id().map(str::to_string),
            ),
        };
        if let Some(center) = self.agent_center.as_mut() {
            center.tab = tab;
            center.selected = selected;
            center.index = index.unwrap_or(0);
        }
    }

    /// Keys while the page is open — the ↓ manager's grammar. Owns **every**
    /// key (routed near the top of [`on_key`](App::on_key)): ↑/↓ move
    /// wrapping at the ends, Home/End jump, Tab and Shift+Tab walk the tabs,
    /// Enter switches the screen to the highlighted session and closes, `x`
    /// stops or clears an agent, Esc and Ctrl+C close. `←` and `→` do
    /// nothing, so the auto-repeat of the `←` that opened the page acts on
    /// nothing in it.
    pub(super) fn on_key_agent_center(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_agent_center();
            return Action::CloseAgentCenter;
        }
        let Some(center) = self.agent_center.as_ref() else {
            return Action::None;
        };
        let rows = self.agent_center_rows(center.tab);
        let len = rows.len();
        let current = Self::resolve_center_row(center, &rows);
        // What Enter and `x` act on, owned, so the rows' borrow ends here.
        let highlighted = current.and_then(|index| rows.get(index)).map(|row| {
            (
                row.agent_id().map(str::to_string),
                row.tab == AgentCenterTab::Inactive,
            )
        });
        match key.code {
            KeyCode::Up | KeyCode::Down => {
                if let Some(index) = current {
                    let delta = if key.code == KeyCode::Up { -1 } else { 1 };
                    self.select_center_row(wrap_step(index, len, delta));
                }
                Action::None
            }
            KeyCode::Home if len > 0 => {
                self.select_center_row(0);
                Action::None
            }
            KeyCode::End if len > 0 => {
                self.select_center_row(len - 1);
                Action::None
            }
            KeyCode::Tab => {
                self.step_center_tab(1);
                Action::None
            }
            KeyCode::BackTab => {
                self.step_center_tab(-1);
                Action::None
            }
            KeyCode::Enter => match highlighted {
                Some((None, _)) => {
                    self.close_agent_center();
                    if self.agent_view.take().is_some() {
                        Action::LeaveAgentView
                    } else {
                        Action::CloseAgentCenter
                    }
                }
                Some((Some(id), inactive)) => {
                    self.close_agent_center();
                    if self.agent_view.as_deref() == Some(id.as_str()) {
                        return Action::CloseAgentCenter;
                    }
                    if inactive {
                        self.revive_agent(&id);
                    }
                    self.open_agent_view(&id);
                    Action::ViewAgent(id)
                }
                None => Action::None,
            },
            KeyCode::Char('x')
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                match highlighted {
                    Some((Some(id), true)) => {
                        self.clear_retired_agent(&id);
                        Action::None
                    }
                    Some((Some(id), false)) => Action::StopAgent(id),
                    _ => Action::None,
                }
            }
            KeyCode::Esc => {
                self.close_agent_center();
                Action::CloseAgentCenter
            }
            _ => Action::None,
        }
    }
}
