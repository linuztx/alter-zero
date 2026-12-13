//! The agent command center: the conversation, every agent it launched and
//! the other conversations on one page, filtered by what each is doing,
//! opened with ← on an empty composer or `/agents`. See
//! `docs/agents/agent-command-center.md` and, for the other conversations,
//! `docs/sessions/background-conversations.md`.
//!
//! The `/worktree` page's checkout list ([`super::worktree`]) lends the
//! shape: a composer-replacing page with **no text entry**, the `❯` on the
//! highlighted row, the hardware cursor hidden while its seat tracks it, and
//! every key owned while open. The rows are **derived** on every frame from
//! the roster, the agents the sweep retired, and what the boundary reports of
//! the other conversations ([`App::agents_rows`]); the page keeps only its
//! tab, the highlighted row's id and the saved list it asked for, so a row
//! that changes state, leaves or arrives under the page moves nothing else.

use std::path::PathBuf;
use std::time::Duration;

use super::*;

use crate::session::SessionSummary;

/// How many saved conversations the page lists, newest first: the rest are
/// `/resume`'s to search.
pub const CONVERSATIONS_SAVED_MAX: usize = 5;

/// Where a background conversation stands, as its session reports it — the
/// tab its row lists under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConversationState {
    /// A turn, a `!` command, a queued message, an agent or a summary is
    /// under way.
    Working,
    /// A permission prompt or a question waits in it, or its last turn
    /// failed and it hasn't been shown since.
    NeedsYou,
    /// Nothing under way: ready for the next message (a shell of its may
    /// still run).
    Ready,
}

/// A conversation the process runs beside the one on screen
/// (`docs/sessions/background-conversations.md`), as the boundary reports
/// it at every loop bottom ([`App::set_background_conversations`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundConversation {
    /// The boundary's handle on its session: what Enter and `x` name.
    pub id: u64,
    /// What it is called: its thread title, else its first message.
    pub title: String,
    /// What it is doing, which tab lists it.
    pub state: ConversationState,
    /// How long its running turn has run; zero when none runs.
    pub runtime: Duration,
    /// What it waits on while it needs you: the prompt's message, as
    /// herdr's report reads it.
    pub waiting: Option<String>,
    /// Its agents at work.
    pub agents: usize,
    /// Its background shells still running.
    pub shells: usize,
    /// It has work under way, a shell's included: it is kept open while it
    /// does, and a quit asks before stopping it.
    pub running: bool,
    /// A turn of its is under way, which `x` stops.
    pub turn_running: bool,
    /// It needs you because its last turn failed, which it does until it is
    /// shown or its next turn starts; [`waiting`](Self::waiting) says why.
    pub failed: bool,
    /// Its rollout, which the saved rows leave out while it is live.
    pub path: Option<PathBuf>,
}

/// The page's tabs, in the order Tab walks them: codex's filters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AgentsFilter {
    /// Every row.
    #[default]
    All,
    /// The background conversations a prompt, a question or a failure waits
    /// in. An agent's prompt opens at once, over any view, so no agent of
    /// the conversation on screen ever waits here.
    NeedsYou,
    /// The conversation while a turn runs, every agent still running and
    /// every background conversation at work.
    Working,
    /// The conversations between turns, and every agent that finished.
    Ready,
    /// Every agent that was stopped or failed, and the saved conversations.
    Inactive,
}

impl AgentsFilter {
    /// The tabs, in order.
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::NeedsYou,
        Self::Working,
        Self::Ready,
        Self::Inactive,
    ];

    /// Does this tab list a row of `group`?
    #[must_use]
    pub fn admits(self, group: AgentsGroup) -> bool {
        match self {
            Self::All => true,
            Self::NeedsYou => group == AgentsGroup::NeedsYou,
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
    /// A background conversation waits on the user.
    NeedsYou,
    /// A turn or a run under way.
    Working,
    /// Idle, ready for the next message.
    Ready,
    /// Stopped, failed or saved: it does nothing until someone resumes it.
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
    /// The background conversation with this id.
    Conversation(u64),
    /// The saved conversation in this rollout.
    Saved(PathBuf),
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
    /// A conversation the process runs in the background.
    Conversation(&'a BackgroundConversation),
    /// A saved conversation of this directory, not open here.
    Saved(&'a SessionSummary),
}

impl AgentsRow<'_> {
    /// The row's id, what the highlight remembers.
    #[must_use]
    pub fn id(&self) -> AgentsRowId {
        match self {
            Self::Main { .. } => AgentsRowId::Main,
            Self::Agent { run, .. } => AgentsRowId::Agent(run.id.clone()),
            Self::Conversation(conversation) => AgentsRowId::Conversation(conversation.id),
            Self::Saved(summary) => AgentsRowId::Saved(summary.path.clone()),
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
            Self::Conversation(conversation) => match conversation.state {
                ConversationState::Working => AgentsGroup::Working,
                ConversationState::NeedsYou => AgentsGroup::NeedsYou,
                ConversationState::Ready => AgentsGroup::Ready,
            },
            Self::Saved(_) => AgentsGroup::Inactive,
        }
    }
}

/// The open agent command center's state (`None` on [`App`] when closed):
/// the tab, the highlighted row and the saved conversations listed for it.
/// Nothing else — the rows, the counts and the detail are derived from the
/// roster and the boundary's reports on every frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentsPage {
    /// The tab on show.
    pub filter: AgentsFilter,
    /// The highlighted row; when the tab no longer lists it, the highlight
    /// falls to the first row ([`App::agents_page_highlight`]).
    pub selected: AgentsRowId,
    /// This directory's saved conversations, newest first, once the worker
    /// opening the page asked for has answered
    /// ([`App::set_saved_conversations`]).
    pub saved: Vec<SessionSummary>,
}

impl App {
    /// The boundary's report of the conversations it runs beside this one,
    /// in the order their rows list — refreshed at every loop bottom
    /// (`docs/sessions/background-conversations.md`).
    pub fn set_background_conversations(&mut self, conversations: Vec<BackgroundConversation>) {
        self.background_conversations = conversations;
    }

    /// The conversations the boundary runs beside this one, as it last
    /// reported them.
    #[must_use]
    pub fn background_conversations(&self) -> &[BackgroundConversation] {
        &self.background_conversations
    }

    /// The worker's answer to [`Action::ListConversations`]: this
    /// directory's saved conversations, newest first. Dropped unless the page
    /// that asked under `round` is still the open one.
    pub fn set_saved_conversations(&mut self, round: u64, saved: Vec<SessionSummary>) {
        if round != self.agents_page_round {
            return;
        }
        if let Some(page) = self.agents_page.as_mut() {
            page.saved = saved;
        }
    }

    /// Every row the page can list, before its tab filters them: the
    /// conversation, the roster in its footer order, then the agents the
    /// sweep retired, newest first; then the background conversations, and
    /// the newest [`CONVERSATIONS_SAVED_MAX`] saved ones not live here. A
    /// row the user's `x` cleared stays off until the lead resumes its agent.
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
        let live = self
            .background_conversations
            .iter()
            .map(AgentsRow::Conversation);
        let saved = self
            .agents_page
            .iter()
            .flat_map(|page| &page.saved)
            .filter(|summary| {
                !self
                    .background_conversations
                    .iter()
                    .any(|live| live.path.as_ref() == Some(&summary.path))
            })
            .take(CONVERSATIONS_SAVED_MAX)
            .map(AgentsRow::Saved);
        std::iter::once(main)
            .chain(roster)
            .chain(retired)
            .chain(live)
            .chain(saved)
            .collect()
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

    /// Would ← open the page now? An empty composer with no band open and
    /// no `!` line — the condition the roster's `← for agents` hint is
    /// shown on, so the hint is never a key that does something else. There
    /// is always something to list: `main`, and `n` to start another.
    #[must_use]
    pub fn agents_hint_shown(&self) -> bool {
        self.view == View::Conversation
            && self.history_search.is_none()
            && self.input.is_empty()
            && !self.shell_mode
            && self.command_menu.is_none()
            && self.file_search.is_none()
            && !self.skill_band_active()
    }

    /// Open the page, its highlight on the conversation on screen — the
    /// agent whose session view is open, else `main` — and ask the boundary
    /// for this directory's saved conversations under a new round. Abandons
    /// any `?` band, palette, picker, roster selection or primed backtrack —
    /// every page's open rule.
    pub fn open_agents_page(&mut self) -> Action {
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
            saved: Vec::new(),
        });
        self.agents_page_round = self.agents_page_round.wrapping_add(1);
        Action::ListConversations(self.agents_page_round)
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
    /// clears an agent or stops a conversation's turn, `n` starts a new
    /// conversation, Tab and Shift+Tab walk the tabs, and Esc, ← and Ctrl+C
    /// close. Ctrl+O and Ctrl+D reach their overlays over it.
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
        // Each row's id and group, and whether `x` has something to stop or
        // clear: a retired agent's row (cleared from the page here) or a
        // conversation's running turn.
        let rows: Vec<(AgentsRowId, AgentsGroup, bool)> = self
            .agents_page_rows()
            .iter()
            .map(|row| {
                let flag = match row {
                    AgentsRow::Agent { retired, .. } => *retired,
                    AgentsRow::Conversation(conversation) => conversation.turn_running,
                    AgentsRow::Main { .. } | AgentsRow::Saved(_) => false,
                };
                (row.id(), row.group(), flag)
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
            KeyCode::Char('n') if unmodified => {
                self.close_agents_page();
                Action::NewConversation
            }
            KeyCode::Char('x') if unmodified => {
                let Some(index) = highlight else {
                    return Action::None;
                };
                let (id, group, retired) = rows[index].clone();
                if let AgentsRowId::Conversation(id) = id {
                    // `retired` is the turn running here. Stopped, the
                    // conversation is ready: on a tab that doesn't list it
                    // then, the next row takes the highlight, as after an
                    // agent's stop.
                    if !retired {
                        return Action::None;
                    }
                    if !page.filter.admits(AgentsGroup::Ready) {
                        let next = if index + 1 < len {
                            index + 1
                        } else {
                            index.wrapping_sub(1)
                        };
                        jump(page, next);
                    }
                    return Action::StopConversation(id);
                }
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
    /// roster first, since its view renders from its roster entry. Another
    /// conversation is the boundary's to show, or to open first when saved.
    fn open_agents_row(&mut self, id: AgentsRowId, retired: bool) -> Action {
        self.close_agents_page();
        match id {
            AgentsRowId::Conversation(id) => Action::ShowConversation(id),
            AgentsRowId::Saved(path) => Action::OpenConversation(path),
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
