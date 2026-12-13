//! The agent command center, `/resume`'s live sibling (`docs/agents/agent-center.md`).
//! Only the scan and navigation state live here. Every key and every paint
//! re-derive the live rows; neither consumes a completion or opens a gate.

use std::path::Path;

use super::*;
use crate::herdr::agent_busy;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Filter {
    #[default]
    All,
    NeedsYou,
    Working,
    Ready,
    Inactive,
}

pub(crate) const FILTERS: [Filter; 5] = [
    Filter::All,
    Filter::NeedsYou,
    Filter::Working,
    Filter::Ready,
    Filter::Inactive,
];

/// The help window scrolls over these bindings, not the task list.
pub(crate) const SHORTCUTS: &[(&str, &str)] = &[
    ("↑↓ / k j", "Move between tasks"),
    ("ctrl+p / ctrl+n", "Previous / next task"),
    ("home / end · g G", "First / last task"),
    ("pgup / pgdn", "Move one page"),
    ("tab / shift+tab", "Next / previous status filter"),
    ("ctrl+g", "Group by directory or status"),
    ("/", "Search tasks, projects and IDs"),
    ("enter / →", "Open the task or resume a saved chat"),
    ("x", "Stop a running subagent"),
    ("a then y", "Archive a saved chat"),
    ("esc", "Clear search or close"),
    ("ctrl+c", "Close the command center"),
];

/// An index would change meaning as the roster settles or its rows expire.
#[derive(Debug)]
enum Target {
    Main,
    Agent(String),
    Saved(PathBuf),
}

#[derive(Debug, Default)]
pub(crate) struct AgentCenter {
    selected: Option<Target>,
    /// None while the worker is still out. The open round owns these files.
    sessions: Option<Vec<SessionSummary>>,
    pub filter: Filter,
    pub search: Option<TextArea>,
    pub help: Option<usize>,
    pub by_status: bool,
    page: usize,
    pub notice: Option<ResumeNotice>,
    pub confirming: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    Main,
    Agent(&'a AgentRun),
    Saved(&'a SessionSummary),
}

pub(crate) struct Task<'a> {
    pub source: Source<'a>,
    pub status: Filter,
    pub directory: &'a str,
}

impl Task<'_> {
    fn target(&self) -> Target {
        match self.source {
            Source::Main => Target::Main,
            Source::Agent(a) => Target::Agent(a.id.clone()),
            Source::Saved(s) => Target::Saved(s.path.clone()),
        }
    }

    fn matches(&self, target: &Target) -> bool {
        match (self.source, target) {
            (Source::Main, Target::Main) => true,
            (Source::Agent(a), Target::Agent(id)) => a.id == *id,
            (Source::Saved(s), Target::Saved(path)) => s.path == *path,
            _ => false,
        }
    }

    fn contains(&self, app: &App, query: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(query);
        match self.source {
            Source::Saved(s) => resume::matches_query(s, query, 0),
            _ if has(self.directory) || app.git_branch().is_some_and(has) => true,
            Source::Agent(a) => {
                has(&a.id) || has(&a.description) || has(&a.agent_type) || has(preview(&a.prompt))
            }
            Source::Main => {
                has("main")
                    || app.thread_title().is_some_and(has)
                    || app.center_prompt().is_some_and(has)
            }
        }
    }
}

/// A pasted prompt can be megabytes. Neither rendering a row nor searching
/// the inventory should copy it all on every keystroke or stream event.
pub(crate) fn preview(text: &str) -> &str {
    &text[..text.floor_char_boundary(4096)]
}

pub(crate) struct Tasks<'a> {
    pub rows: Vec<Task<'a>>,
    pub counts: [usize; FILTERS.len()],
    pub selected: Option<usize>,
}

impl AgentCenter {
    pub fn loading(&self) -> bool {
        self.sessions.is_none()
    }

    pub fn tasks<'a>(&'a self, app: &'a App) -> Tasks<'a> {
        let query = self
            .search
            .as_ref()
            .map_or(String::new(), |q| q.text().to_lowercase());
        let here = app
            .path_display()
            .cwd()
            .and_then(Path::to_str)
            .or_else(|| app.session.as_ref().map(|s| s.cwd.as_str()))
            .unwrap_or_default();
        let live = std::iter::once(None)
            .chain(app.visible_agents().into_iter().map(Some))
            .map(|agent| Task {
                source: agent.map_or(Source::Main, Source::Agent),
                status: app.center_status(agent),
                directory: here,
            });
        let saved = self.sessions.iter().flatten().map(|s| Task {
            source: Source::Saved(s),
            status: Filter::Inactive,
            directory: &s.cwd,
        });
        let mut counts = [0; FILTERS.len()];
        let mut rows: Vec<_> = live
            .chain(saved)
            .filter(|row| query.is_empty() || row.contains(app, &query))
            .filter(|row| {
                counts[Filter::All as usize] += 1;
                counts[row.status as usize] += 1;
                self.filter == Filter::All || self.filter == row.status
            })
            .collect();
        // Stable within each group: live roster in launch order, saved
        // sessions newest first. Keep this directory first when grouping.
        if self.by_status {
            rows.sort_by_key(|row| row.status);
        } else {
            rows.sort_by_key(|row| (row.directory != here, row.directory));
        }
        let selected = match &self.selected {
            Some(target) => rows.iter().position(|r| r.matches(target)),
            None => (!rows.is_empty()).then_some(0),
        };
        Tasks {
            rows,
            counts,
            selected,
        }
    }

    fn reset_selection(&mut self, app: &App) {
        self.selected = self.tasks(app).rows.first().map(Task::target);
    }

    fn handle(&mut self, app: &App, key: KeyEvent) -> Action {
        self.notice = None;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('c') {
            return Action::CloseAgentCenter;
        }
        if self.confirming {
            self.confirming = false;
            if key.code == KeyCode::Char('y')
                && key.modifiers.is_empty()
                && let Some(Target::Saved(path)) = &self.selected
            {
                return Action::ArchiveSession(path.clone());
            }
            return Action::None;
        }
        if let Some(index) = self.help {
            let last = SHORTCUTS.len() - 1;
            self.help = match key.code {
                KeyCode::Esc | KeyCode::Char('?') => None,
                KeyCode::Down | KeyCode::Char('j') => Some((index + 1).min(last)),
                KeyCode::Up | KeyCode::Char('k') => Some(index.saturating_sub(1)),
                KeyCode::PageUp | KeyCode::Home => Some(0),
                KeyCode::PageDown | KeyCode::End => Some(last),
                _ => Some(index),
            };
            return Action::None;
        }
        if key.code == KeyCode::Esc {
            if self.search.take().is_some() {
                if self.tasks(app).selected.is_none() {
                    self.reset_selection(app);
                }
                return Action::None;
            }
            return Action::CloseAgentCenter;
        }
        if ctrl && key.code == KeyCode::Char('g') {
            self.by_status = !self.by_status;
            return Action::None;
        }
        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            let back = key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
            self.filter = FILTERS[wrap_step(
                self.filter as usize,
                FILTERS.len(),
                if back { -1 } else { 1 },
            )];
            self.reset_selection(app);
            return Action::None;
        }
        if let Some(search) = &mut self.search {
            match key.code {
                KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                    search.insert_char(c)
                }
                KeyCode::Backspace => search.delete_backward(),
                KeyCode::Delete => search.delete_forward(),
                KeyCode::Left => {
                    search.move_left();
                    return Action::None;
                }
                KeyCode::Right => {
                    search.move_right();
                    return Action::None;
                }
                _ => return self.navigate(app, key),
            }
            self.reset_selection(app);
            return Action::None;
        }
        match key.code {
            KeyCode::Char('/') if !ctrl => self.search = Some(TextArea::new()),
            KeyCode::Char('?') if !ctrl => self.help = Some(0),
            _ => return self.navigate(app, key),
        }
        Action::None
    }

    fn navigate(&mut self, app: &App, key: KeyEvent) -> Action {
        let Tasks { rows, selected, .. } = self.tasks(app);
        let Some(last) = rows.len().checked_sub(1) else {
            return Action::None;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let plain = key.modifiers.is_empty() && self.search.is_none();
        let code = match key.code {
            KeyCode::Char('p') if ctrl => KeyCode::Up,
            KeyCode::Char('n') if ctrl => KeyCode::Down,
            KeyCode::Char('k') if plain => KeyCode::Up,
            KeyCode::Char('j') if plain => KeyCode::Down,
            KeyCode::Char('g') if plain => KeyCode::Home,
            KeyCode::Char('G') if !ctrl && self.search.is_none() => KeyCode::End,
            KeyCode::Right if plain => KeyCode::Enter,
            code => code,
        };
        let index = match code {
            KeyCode::Up => selected.map_or(last, |i| wrap_step(i, rows.len(), -1)),
            KeyCode::Down => selected.map_or(0, |i| wrap_step(i, rows.len(), 1)),
            KeyCode::Home => 0,
            KeyCode::End => last,
            KeyCode::PageUp => selected.unwrap_or(0).saturating_sub(self.page),
            KeyCode::PageDown => selected.unwrap_or(0).saturating_add(self.page).min(last),
            _ => {
                let Some(i) = selected else {
                    return Action::None;
                };
                match (code, rows[i].source) {
                    // A clipboard worker may have finished under the overlay.
                    // Do not silently carry its draft to a different chat.
                    (KeyCode::Enter, _) if !app.input.is_empty() && !app.modal_open() => {
                        self.notice = Some(ResumeNotice {
                            text: "A draft arrived — close the center to review it".into(),
                            failed: true,
                        });
                    }
                    (KeyCode::Enter, Source::Saved(s)) if app.center_can_switch() => {
                        return Action::ResumeSession(s.path.clone());
                    }
                    (KeyCode::Enter, Source::Saved(_)) => {
                        self.notice = Some(ResumeNotice {
                            text: "Wait for active and queued work to finish before resuming"
                                .into(),
                            failed: true,
                        });
                    }
                    (KeyCode::Enter, Source::Main) if app.agent_view.is_some() => {
                        return Action::LeaveAgentView;
                    }
                    (KeyCode::Enter, Source::Agent(a))
                        if app.agent_view.as_deref() != Some(&a.id) =>
                    {
                        return Action::ViewAgent(a.id.clone());
                    }
                    (KeyCode::Enter, _) => return Action::CloseAgentCenter,
                    (KeyCode::Char('x'), Source::Agent(a)) if plain && !a.status.is_final() => {
                        return Action::StopAgent(a.id.clone());
                    }
                    (KeyCode::Char('a'), Source::Saved(_)) if plain => {
                        self.selected = Some(rows[i].target());
                        self.confirming = true;
                    }
                    _ => {}
                }
                return Action::None;
            }
        };
        self.selected = Some(rows[index].target());
        Action::None
    }
}

impl App {
    pub(crate) fn center_prompt(&self) -> Option<&str> {
        self.history.iter().find_map(|item| match item {
            HistoryItem::Message(message) if matches!(message.role, Role::User | Role::Shell) => {
                Some(preview(&message.text))
            }
            _ => None,
        })
    }

    fn center_status(&self, agent: Option<&AgentRun>) -> Filter {
        let id = agent.map(|a| a.id.as_str());
        let approval = self
            .permission()
            .map(|p| &p.request)
            .into_iter()
            .chain(self.pending_permissions())
            .any(|p| p.agent_id.as_deref() == id);
        if approval
            || (agent.is_none() && self.has_pending_asks())
            || agent.is_some_and(|a| a.status == AgentStatus::Failed)
        {
            Filter::NeedsYou
        } else if agent.map_or_else(|| self.turn_active(), agent_busy) {
            Filter::Working
        } else {
            Filter::Ready
        }
    }

    /// Recheck at Enter: a completion may have started a follow-up since
    /// the last paint. Switching a transcript is not permission to stop it.
    fn center_can_switch(&self) -> bool {
        !self.turn_active()
            && self.background.is_empty()
            && !self.agents.iter().any(agent_busy)
            && self.queued.is_empty()
            && self.steered.is_empty()
            && !self.modal_open()
            && self.pending_bg.is_empty()
            && !self.has_pending_agent_notices()
            && self.background_compaction().is_none()
    }

    /// Plain Left and its footer invitation agree: a draft, even a space,
    /// still owns every cursor key. Other input owners route before this.
    pub(crate) fn agent_center_available(&self) -> bool {
        self.view == View::Conversation
            && self.input.is_empty()
            && !self.shell_mode
            && self.command_menu.is_none()
            && self.file_search.is_none()
            && self.skill_picker.is_none()
            && self.history_search.is_none()
            && !self.modal_open()
    }

    pub(super) fn open_agent_center(&mut self) -> Action {
        self.shortcuts_open = false;
        self.backtrack = Backtrack::default();
        self.agent_center = Some(AgentCenter {
            page: views::TOOL_VIEW_PAGE,
            selected: Some(self.agent_view.clone().map_or(Target::Main, Target::Agent)),
            ..AgentCenter::default()
        });
        self.view = View::AgentCenter;
        Action::OpenAgentCenter
    }

    /// Install the open round's directory listing without losing a search
    /// or moving off an agent the user picked during the scan.
    pub fn set_center_sessions(&mut self, sessions: Vec<SessionSummary>) {
        if let Some(mut center) = self.agent_center.take() {
            center.sessions = Some(sessions);
            if center.selected.is_none() {
                center.reset_selection(self);
            }
            self.agent_center = Some(center);
        }
    }

    /// Set the page stride to the number of actual tasks painted, not the
    /// height of the terminal (headers and group labels are not tasks).
    pub fn set_center_page(&mut self, tasks: usize) {
        if let Some(center) = &mut self.agent_center {
            center.page = tasks.max(1);
        }
    }

    /// A bracketed paste never runs a task shortcut or edits the underlying draft.
    pub fn paste_into_center_search(&mut self, text: &str) {
        if let Some(mut center) = self.agent_center.take() {
            if let Some(search) = &mut center.search {
                let flat = preview(text)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                search.insert_str(&flat.replace(char::is_control, ""));
                center.reset_selection(self);
            }
            self.agent_center = Some(center);
        }
    }

    /// Only a successful locked move retires a saved row.
    pub fn center_archive_result(&mut self, path: &Path, result: Result<(), String>) {
        let Some(mut center) = self.agent_center.take() else {
            return;
        };
        center.notice = Some(match result {
            Ok(()) => {
                if let Some(saved) = &mut center.sessions {
                    saved.retain(|s| s.path != path);
                }
                center.reset_selection(self);
                ResumeNotice {
                    text: ARCHIVED_NOTICE.into(),
                    failed: false,
                }
            }
            Err(text) => ResumeNotice { text, failed: true },
        });
        self.agent_center = Some(center);
    }

    pub(super) fn on_key_agent_center(&mut self, key: KeyEvent) -> Action {
        let mut center = self.agent_center.take().expect("the center owns the keys");
        let action = center.handle(self, key);
        match &action {
            Action::ViewAgent(id) => self.open_agent_view(id),
            Action::LeaveAgentView => self.close_agent_view(),
            Action::CloseAgentCenter | Action::ResumeSession(_) => {}
            _ => {
                self.agent_center = Some(center);
                return action;
            }
        }
        self.view = View::Conversation;
        action
    }
}
