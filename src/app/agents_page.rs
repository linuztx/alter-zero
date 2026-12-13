//! The agent command center: the conversation and every agent it launched
//! on one page, filtered by what each is doing, opened with ← on an empty
//! composer or `/agents`. See `docs/agents/agent-command-center.md`.
//!
//! The `/worktree` page's checkout list ([`super::worktree`]) lends the
//! shape: a composer-replacing page with **no text entry**, the `❯` on the
//! highlighted row, the hardware cursor hidden while its seat tracks it, and
//! every key owned while open. The rows are **derived** on every frame from
//! the roster and the agents the sweep retired ([`App::agents_rows`]); the
//! page keeps only its tab and the highlighted row's id, so a row that
//! changes state, leaves or arrives under the page moves nothing else.

use super::*;

/// The toast `/agents` answers with when the conversation has no agent to
/// list — `/export`'s rule: a page with nothing to show never opens.
pub const AGENTS_EMPTY_NOTICE: &str = "No agents yet — ask the model to launch one";

/// The page's tabs, in the order Tab walks them (codex's filters, less its
/// *Needs you*: a permission prompt here opens at once, over any view, so
/// nothing waits on the user unseen).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AgentsFilter {
    /// Every row.
    #[default]
    All,
    /// The conversation while a turn runs, and every agent still running.
    Working,
    /// The conversation between turns, and every agent that finished.
    Ready,
    /// Every agent that was stopped or failed.
    Inactive,
}

impl AgentsFilter {
    /// The tabs, in order.
    pub const ALL: [Self; 4] = [Self::All, Self::Working, Self::Ready, Self::Inactive];

    /// Does this tab list a row of `group`?
    #[must_use]
    pub fn admits(self, group: AgentsGroup) -> bool {
        match self {
            Self::All => true,
            Self::Working => group == AgentsGroup::Working,
            Self::Ready => group == AgentsGroup::Ready,
            Self::Inactive => group == AgentsGroup::Inactive,
        }
    }

    /// The tab `delta` steps along, wrapping at the ends (Tab and
    /// Shift+Tab).
    #[must_use]
    fn step(self, delta: isize) -> Self {
        let index = Self::ALL
            .iter()
            .position(|filter| *filter == self)
            .unwrap_or_default();
        Self::ALL[wrap_step(index, Self::ALL.len(), delta)]
    }
}

/// What a row is doing, which decides the tab it lists under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentsGroup {
    /// A turn or a run under way.
    Working,
    /// Idle, ready for the next message.
    Ready,
    /// Stopped or failed: it does nothing until someone resumes it.
    Inactive,
}

/// Which row is highlighted: an id, not an index, so the highlight stays
/// on its row as rows above it come and go.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum AgentsRowId {
    /// The conversation the lead holds — the roster's `● main` row.
    #[default]
    Main,
    /// The agent with this id.
    Agent(String),
}

/// One row of the page, derived from the roster ([`App::agents_rows`]).
#[derive(Debug, Clone, Copy)]
pub enum AgentsRow<'a> {
    /// The conversation the lead holds; `working` while its turn runs.
    Main {
        /// A turn is under way.
        working: bool,
    },
    /// An agent of the conversation.
    Agent {
        /// Its roster entry, or the one the sweep retired.
        run: &'a AgentRun,
        /// The sweep took its row off the roster: opening it brings it back
        /// ([`App::revive_agent`]).
        retired: bool,
    },
}

impl AgentsRow<'_> {
    /// The row's id, what the highlight remembers.
    #[must_use]
    pub fn id(&self) -> AgentsRowId {
        match self {
            Self::Main { .. } => AgentsRowId::Main,
            Self::Agent { run, .. } => AgentsRowId::Agent(run.id.clone()),
        }
    }

    /// What the row is doing, which tab lists it.
    #[must_use]
    pub const fn group(&self) -> AgentsGroup {
        match self {
            Self::Main { working: true } => AgentsGroup::Working,
            Self::Main { working: false } => AgentsGroup::Ready,
            Self::Agent { run, .. } => match run.status {
                AgentStatus::Pending | AgentStatus::Running => AgentsGroup::Working,
                AgentStatus::Done => AgentsGroup::Ready,
                AgentStatus::Interrupted | AgentStatus::Failed => AgentsGroup::Inactive,
            },
        }
    }
}

/// The open agent command center's state (`None` on [`App`] when closed):
/// the tab and the highlighted row. Nothing else — the rows, the counts
/// and the detail are derived from the roster on every frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentsPage {
    /// The tab on show.
    pub filter: AgentsFilter,
    /// The highlighted row; when the tab no longer lists it, the highlight
    /// falls to the first row ([`App::agents_page_highlight`]).
    pub selected: AgentsRowId,
}

impl App {
    /// Every row the page can list, before its tab filters them: the
    /// conversation, the roster in its footer order, then the agents the
    /// sweep retired, newest first. A row the user's `x` cleared stays off
    /// until the lead resumes its agent.
    #[must_use]
    pub fn agents_rows(&self) -> Vec<AgentsRow<'_>> {
        let main = AgentsRow::Main {
            working: self.turn_active(),
        };
        let roster = self
            .visible_agents()
            .into_iter()
            .map(|run| AgentsRow::Agent {
                run,
                retired: false,
            });
        let retired = self
            .retired_agents
            .iter()
            .rev()
            .filter(|run| !run.hidden)
            .map(|run| AgentsRow::Agent { run, retired: true });
        std::iter::once(main).chain(roster).chain(retired).collect()
    }

    /// The rows the open page lists, under its tab.
    #[must_use]
    pub fn agents_page_rows(&self) -> Vec<AgentsRow<'_>> {
        let filter = self
            .agents_page
            .as_ref()
            .map_or(AgentsFilter::All, |page| page.filter);
        self.agents_rows()
            .into_iter()
            .filter(|row| filter.admits(row.group()))
            .collect()
    }

    /// The highlighted row's index in [`agents_page_rows`]: the remembered
    /// row while the tab lists it, else the first. `None` when the page is
    /// closed or its tab lists nothing.
    ///
    /// [`agents_page_rows`]: App::agents_page_rows
    #[must_use]
    pub fn agents_page_highlight(&self) -> Option<usize> {
        let page = self.agents_page.as_ref()?;
        let rows = self.agents_page_rows();
        if rows.is_empty() {
            return None;
        }
        Some(
            rows.iter()
                .position(|row| row.id() == page.selected)
                .unwrap_or(0),
        )
    }

    /// How many rows `filter`'s tab lists — the count on its chip.
    #[must_use]
    pub fn agents_filter_count(&self, filter: AgentsFilter) -> usize {
        self.agents_rows()
            .iter()
            .filter(|row| filter.admits(row.group()))
            .count()
    }

    /// Has the conversation an agent to list? The page never opens on
    /// the `main` row alone.
    #[must_use]
    pub fn agents_page_available(&self) -> bool {
        self.agents.iter().any(|run| !run.hidden)
            || self.retired_agents.iter().any(|run| !run.hidden)
    }

    /// Would ← open the page now? An empty composer with no band open and
    /// no `!` line, in a conversation that has an agent to list — the
    /// condition the roster's `← for agents` hint is shown on, so the hint
    /// is never a key that does something else.
    #[must_use]
    pub fn agents_hint_shown(&self) -> bool {
        self.view == View::Conversation
            && self.history_search.is_none()
            && self.input.is_empty()
            && !self.shell_mode
            && self.command_menu.is_none()
            && self.file_search.is_none()
            && !self.skill_band_active()
            && self.agents_page_available()
    }

    /// Open the page, its highlight on the conversation on screen — the
    /// agent whose session view is open, else `main`. Abandons any `?`
    /// band, palette, picker, roster selection or primed backtrack — every
    /// page's open rule.
    pub fn open_agents_page(&mut self) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.agent_selection = None;
        self.background_focus = false;
        let selected = self
            .agent_view
            .clone()
            .map_or(AgentsRowId::Main, AgentsRowId::Agent);
        self.agents_page = Some(AgentsPage {
            filter: AgentsFilter::All,
            selected,
        });
    }

    /// Dismiss the page: the composer returns.
    pub fn close_agents_page(&mut self) {
        self.agents_page = None;
    }

    /// Bring a retired agent back onto the roster, as it was when the sweep
    /// took it — the user opened it from the page. The sweep collects it
    /// again once its linger runs out, deferred while its view is open.
    pub fn revive_agent(&mut self, id: &str) {
        if self.agents.iter().any(|run| run.id == id) {
            return;
        }
        let Some(index) = self.retired_agents.iter().position(|run| run.id == id) else {
            return;
        };
        if let Some(run) = self.retired_agents.remove(index) {
            self.agents.push(run);
            self.agents_generation += 1;
        }
    }

    /// Keys while the agent command center is open. Owns **every** key
    /// (routed at the top of [`on_key`]): ↑/↓ move wrapping at the ends,
    /// Home/End jump, Enter and → open the highlighted row, `x` stops or
    /// clears an agent, Tab and Shift+Tab walk the tabs, and Esc, ← and
    /// Ctrl+C close. Ctrl+O and Ctrl+D reach their overlays over it.
    ///
    /// [`on_key`]: App::on_key
    pub(super) fn on_key_agents_page(&mut self, key: KeyEvent) -> Action {
        if let Some(action) = self.on_key_overlay_toggle(key) {
            return action;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_agents_page();
            return Action::None;
        }
        let rows: Vec<(AgentsRowId, AgentsGroup, bool)> = self
            .agents_page_rows()
            .iter()
            .map(|row| {
                let retired = matches!(row, AgentsRow::Agent { retired: true, .. });
                (row.id(), row.group(), retired)
            })
            .collect();
        let highlight = self.agents_page_highlight();
        let Some(page) = self.agents_page.as_mut() else {
            return Action::None;
        };
        // The key starts from the row on screen, whichever it is.
        if let Some(index) = highlight {
            page.selected = rows[index].0.clone();
        }
        let unmodified = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let len = rows.len();
        let jump = |page: &mut AgentsPage, to: usize| {
            if let Some((id, ..)) = rows.get(to) {
                page.selected = id.clone();
            }
        };
        match key.code {
            KeyCode::Esc | KeyCode::Left => {
                self.close_agents_page();
                Action::None
            }
            KeyCode::Up => {
                if let Some(index) = highlight {
                    jump(page, wrap_step(index, len, -1));
                }
                Action::None
            }
            KeyCode::Down => {
                if let Some(index) = highlight {
                    jump(page, wrap_step(index, len, 1));
                }
                Action::None
            }
            KeyCode::Home => {
                jump(page, 0);
                Action::None
            }
            KeyCode::End => {
                jump(page, len.saturating_sub(1));
                Action::None
            }
            KeyCode::Tab => {
                page.filter = page.filter.step(1);
                Action::None
            }
            KeyCode::BackTab => {
                page.filter = page.filter.step(-1);
                Action::None
            }
            KeyCode::Enter | KeyCode::Right => match highlight {
                Some(index) => {
                    let (id, _, retired) = rows[index].clone();
                    self.open_agents_row(id, retired)
                }
                None => Action::None,
            },
            KeyCode::Char('x') if unmodified => {
                let Some(index) = highlight else {
                    return Action::None;
                };
                let (id, group, retired) = rows[index].clone();
                let AgentsRowId::Agent(id) = id else {
                    return Action::None;
                };
                // A row the `x` takes off the tab hands the highlight to the
                // row that takes its place, so `x` after `x` works down the
                // list: a clear always, a stop when the tab doesn't list what
                // a stopped agent becomes.
                let clears = retired || group != AgentsGroup::Working;
                if clears || !page.filter.admits(AgentsGroup::Inactive) {
                    let next = if index + 1 < len {
                        index + 1
                    } else {
                        index.wrapping_sub(1)
                    };
                    jump(page, next);
                }
                if retired {
                    if let Some(run) = self.retired_agents.iter_mut().find(|run| run.id == id) {
                        run.hidden = true;
                    }
                    self.agents_generation += 1;
                    return Action::None;
                }
                Action::StopAgent(id)
            }
            _ => Action::None,
        }
    }

    /// Enter on a row: show its conversation and close the page. The one on
    /// screen already only closes it; a retired agent comes back to the
    /// roster first, since its view renders from its roster entry.
    fn open_agents_row(&mut self, id: AgentsRowId, retired: bool) -> Action {
        self.close_agents_page();
        match id {
            AgentsRowId::Main => {
                if self.agent_view.is_none() {
                    return Action::None;
                }
                self.close_agent_view();
                Action::LeaveAgentView
            }
            AgentsRowId::Agent(id) => {
                if self.agent_view.as_deref() == Some(id.as_str()) {
                    return Action::None;
                }
                if retired {
                    self.revive_agent(&id);
                }
                self.open_agent_view(&id);
                Action::ViewAgent(id)
            }
        }
    }
}
