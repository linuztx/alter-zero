//! The agent command center, `/resume`'s live sibling (`docs/agents/agent-center.md`).
//! Every key and every paint re-derive the live rows. Only the explicitly
//! granted controller may submit a prompt or respond to a pending gate.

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

/// The two reasons a row needs attention share a filter, not a marker.
/// Keep the distinction in a peer projection so changing between them
/// wakes an open center even when its counts do not change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TaskStatus {
    NeedsInput,
    Error,
    Working,
    Ready,
    Inactive,
}

impl TaskStatus {
    fn live(needs_input: bool, failed: bool, busy: bool) -> Self {
        if needs_input {
            Self::NeedsInput
        } else if failed {
            Self::Error
        } else if busy {
            Self::Working
        } else {
            Self::Ready
        }
    }

    pub(crate) fn filter(self) -> Filter {
        match self {
            Self::NeedsInput | Self::Error => Filter::NeedsYou,
            Self::Working => Filter::Working,
            Self::Ready => Filter::Ready,
            Self::Inactive => Filter::Inactive,
        }
    }
}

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
    ("n", "Start a new chat"),
    ("x", "Stop a running subagent"),
    ("a then y", "Archive a saved chat"),
    ("esc", "Clear search or close"),
    ("ctrl+c", "Close the command center"),
];

/// Where the command center should put the terminal next. A saved chat is
/// opened by path; a resident chat is never read back or locked again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatTarget {
    New,
    Saved(PathBuf),
    /// Continue independently from a chat held by another terminal.
    Fork(PathBuf),
    Live(String),
}

/// An index would change meaning as the roster settles or its rows expire.
#[derive(Debug)]
enum Target {
    Main,
    Agent(String),
    Live(String),
    Saved(PathBuf),
}

/// As much of another running conversation as a picker needs. Its status
/// covers the whole roster, unlike Main in the focused conversation.
#[derive(Debug)]
pub(super) struct LiveChat {
    row: SessionSummary,
    status: TaskStatus,
    busy: bool,
}

#[derive(Debug, Default)]
pub(crate) struct AgentCenter {
    selected: Option<Target>,
    /// None while the worker is still out. The open round owns these files.
    sessions: Option<Vec<SessionSummary>>,
    /// Status-only subscriptions, never writers or locally focusable peers.
    external: std::collections::HashMap<PathBuf, TaskStatus>,
    pub filter: Filter,
    pub search: Option<TextArea>,
    pub help: Option<usize>,
    pub by_status: bool,
    page: usize,
    pub notice: Option<ResumeNotice>,
    pub confirming: bool,
    /// A worker is taking the lock and reading a saved chat. Only cancel
    /// can act until it returns; key repeats must not start another read.
    pub opening: bool,
    /// A held chat pages over the list, never in place of the source chat.
    pub preview: Option<ResumePreview>,
    pub watching: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    Main,
    Agent(&'a AgentRun),
    Live(&'a SessionSummary),
    Saved(&'a SessionSummary),
}

pub(crate) struct Task<'a> {
    pub source: Source<'a>,
    pub status: TaskStatus,
    pub directory: &'a str,
}

impl Task<'_> {
    fn target(&self) -> Target {
        match self.source {
            Source::Main => Target::Main,
            Source::Agent(a) => Target::Agent(a.id.clone()),
            Source::Live(s) => Target::Live(s.id.clone()),
            Source::Saved(s) => Target::Saved(s.path.clone()),
        }
    }

    fn matches(&self, target: &Target) -> bool {
        match (self.source, target) {
            (Source::Main, Target::Main) => true,
            (Source::Agent(a), Target::Agent(id)) => a.id == *id,
            (Source::Live(s), Target::Live(id)) => s.id == *id,
            (Source::Saved(s), Target::Saved(path)) => s.path == *path,
            _ => false,
        }
    }

    fn contains(&self, app: &App, query: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(query);
        match self.source {
            Source::Live(s) | Source::Saved(s) => resume::matches_query(s, query, 0),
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
        let chats = app.live_chats.iter().map(|chat| Task {
            source: Source::Live(&chat.row),
            status: chat.status,
            directory: &chat.row.cwd,
        });
        let saved = self.sessions.iter().flatten().map(|s| Task {
            source: Source::Saved(s),
            status: self
                .external
                .get(&s.path)
                .copied()
                .unwrap_or(TaskStatus::Inactive),
            directory: &s.cwd,
        });
        let mut counts = [0; FILTERS.len()];
        let mut rows: Vec<_> = live
            .chain(chats)
            .chain(saved)
            .filter(|row| query.is_empty() || row.contains(app, &query))
            .filter(|row| {
                counts[Filter::All as usize] += 1;
                let group = row.status.filter();
                counts[group as usize] += 1;
                self.filter == Filter::All || self.filter == group
            })
            .collect();
        // Stable within each group: live roster in launch order, saved
        // sessions newest first. Keep this directory first when grouping.
        if self.by_status {
            rows.sort_by_key(|row| row.status.filter());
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
        if self.preview.is_some() {
            return self.handle_preview(app, key);
        }
        if self.opening {
            return if key.code == KeyCode::Esc {
                Action::CloseAgentCenter
            } else {
                Action::None
            };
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
            KeyCode::Char('n') if key.modifiers.is_empty() => {
                if !self.draft_arrived(app) {
                    return Action::SwitchChat(ChatTarget::New);
                }
            }
            KeyCode::Char('/') if !ctrl => self.search = Some(TextArea::new()),
            KeyCode::Char('?') if !ctrl => self.help = Some(0),
            _ => return self.navigate(app, key),
        }
        Action::None
    }

    fn handle_preview(&mut self, app: &App, key: KeyEvent) -> Action {
        if !key.modifiers.is_empty() {
            return Action::None;
        }
        match key.code {
            KeyCode::Left | KeyCode::Esc | KeyCode::Char('q') => {
                self.opening = false;
                self.preview = None;
            }
            _ if self.opening => {}
            KeyCode::Char(c @ ('r' | 'f' | 'n')) => {
                if !self.draft_arrived(app)
                    && let Some(preview) = &self.preview
                {
                    return Action::SwitchChat(match c {
                        'r' => ChatTarget::Saved(preview.path.clone()),
                        'f' => ChatTarget::Fork(preview.path.clone()),
                        _ => ChatTarget::New,
                    });
                }
            }
            // ← returns to the list, so neither arrow steps by entry here.
            KeyCode::Right => {}
            code => {
                if let Some(preview) = &mut self.preview {
                    preview.scroll_by_key(code);
                }
            }
        }
        Action::None
    }

    // A clipboard worker may have finished under the overlay. Don't
    // silently carry its draft to another chat or discard it on exit.
    fn draft_arrived(&mut self, app: &App) -> bool {
        if app.input.is_empty() || app.modal_open() || app.controlled_elsewhere() {
            return false;
        }
        self.notice = Some(ResumeNotice {
            text: "A draft arrived — close the center to review it".into(),
            failed: true,
        });
        true
    }

    fn navigate(&mut self, app: &App, key: KeyEvent) -> Action {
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
        if code == KeyCode::Enter && self.draft_arrived(app) {
            return Action::None;
        }
        let Tasks { rows, selected, .. } = self.tasks(app);
        let Some(last) = rows.len().checked_sub(1) else {
            return Action::None;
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
                    (KeyCode::Enter, Source::Live(s)) => {
                        return Action::SwitchChat(ChatTarget::Live(s.id.clone()));
                    }
                    (KeyCode::Enter, Source::Saved(s)) => {
                        return Action::SwitchChat(ChatTarget::Saved(s.path.clone()));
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
                    (KeyCode::Char('x'), Source::Agent(a))
                        if plain && !app.controlled_elsewhere() && !a.status.is_final() =>
                    {
                        return Action::StopAgent(a.id.clone());
                    }
                    (KeyCode::Char('a'), Source::Saved(_))
                        if plain && rows[i].status == TaskStatus::Inactive =>
                    {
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

    /// A failed reply ends on its error notice; a failed `!` command ends
    /// on its own cell. Neither a user stop nor an earlier failure during a
    /// retry is an outstanding error. Never scan the transcript on a wake.
    fn center_turn_failed(&self) -> bool {
        !self.turn_active()
            && match self.history.last() {
                Some(HistoryItem::Message(m)) => {
                    m.role == Role::Error && m.text != INTERRUPT_NOTICE
                }
                Some(HistoryItem::Tool(t)) => {
                    t.shell
                        && t.status == ToolStatus::Failed
                        && t.run.error_kind != Some(crate::stream::ToolErrorKind::Interrupted)
                }
                _ => false,
            }
    }

    fn center_status(&self, agent: Option<&AgentRun>) -> TaskStatus {
        let id = agent.map(|a| a.id.as_str());
        let approval = self
            .permission()
            .map(|p| &p.request)
            .into_iter()
            .chain(self.pending_permissions())
            .any(|p| p.agent_id.as_deref() == id);
        TaskStatus::live(
            approval || (agent.is_none() && self.has_pending_asks()),
            agent.map_or_else(
                || self.center_turn_failed(),
                |a| a.status == AgentStatus::Failed,
            ),
            agent.map_or_else(|| self.turn_active(), agent_busy),
        )
    }

    /// Recheck at Enter: a completion may have started a follow-up since
    /// the last paint. Switching a transcript is not permission to stop it.
    pub fn chat_is_idle(&self) -> bool {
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

    /// A whole conversation, including its background agents, in one row.
    #[must_use]
    pub fn chat_status(&self) -> TaskStatus {
        TaskStatus::live(
            self.modal_open() || self.has_pending_asks() || !self.pending_permissions().is_empty(),
            self.center_turn_failed()
                || self
                    .agents
                    .iter()
                    .any(|a| !a.hidden && a.status == AgentStatus::Failed),
            !self.chat_is_idle(),
        )
    }

    /// Apply a reachable writer's report to this inventory only. Its row
    /// still opens by path and must contend for the normal writer lock.
    pub fn set_external_status(&mut self, path: &Path, status: TaskStatus) {
        if let Some(center) = &mut self.agent_center {
            if status == TaskStatus::Inactive {
                center.external.remove(path);
            } else {
                center.external.insert(path.to_owned(), status);
            }
        }
    }

    /// Whether the host terminal is observing rather than controlling.
    #[must_use]
    pub const fn controlled_elsewhere(&self) -> bool {
        self.controlled_elsewhere
    }

    /// The lock holder changes this only when granting or revoking control.
    pub fn set_controlled_elsewhere(&mut self, controlled: bool) {
        self.controlled_elsewhere = controlled;
    }

    /// A submitted text message, not a terminal key sequence. In particular,
    /// neither a leading `!` nor a slash opens a local command, and the
    /// host's draft, paste substitutions and image attachments stay put.
    pub fn attached_message(&mut self, text: String) -> Option<Action> {
        if !self.controlled_elsewhere || self.modal_open() || text.trim().is_empty() {
            return None;
        }
        // Recall belongs to a terminal. Recalling this literal text there
        // could turn a visitor's message into a local command.
        let text = self.redact_typed(text);
        Some(if self.turn_steerable() {
            self.attached_steers.push(self.steered.len());
            self.steered.push_back(text.clone());
            Action::Steer(text)
        } else if self.is_streaming() {
            self.queued.push_back(QueuedTurn::Messages {
                attached: true,
                texts: vec![text],
                images: vec![],
            });
            Action::None
        } else {
            Action::Submit(text)
        })
    }

    /// Accept a complete answer, never the visitor's keystrokes. A literal
    /// paste placeholder cannot expand into the host's stashed composer.
    pub fn attached_answer(&mut self, text: String) -> Option<Action> {
        if !self.controlled_elsewhere || !self.ask()?.editing() || !self.input.is_empty() {
            return None;
        }
        let pasted = std::mem::take(&mut self.pasted);
        self.input.set_text(&text);
        let action = self.on_key_ask(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        self.pasted = pasted;
        Some(action)
    }

    /// Route only a modal choice to the existing gate. Do not route through
    /// the currently focused page, which may be the host's own overlay.
    pub fn attached_gate_key(&mut self, code: KeyCode) -> Option<Action> {
        if !self.controlled_elsewhere
            || !matches!(
                code,
                KeyCode::Up
                    | KeyCode::Down
                    | KeyCode::Enter
                    | KeyCode::Char('1'..='9')
                    | KeyCode::Tab
                    | KeyCode::Right
                    | KeyCode::BackTab
            )
        {
            return None;
        }
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        if let Some(prompt) = self.ask() {
            if prompt.editing() {
                return None;
            }
            let action = self.on_key_ask(key);
            // Reopening Other normally seeds the editor with the previous
            // answer. Attached viewers edit a replacement in their own field.
            if self.ask().is_some_and(AskPrompt::editing) {
                self.input.clear();
            }
            return Some(action);
        }
        if self.permission()?.amend
            || matches!(code, KeyCode::Tab | KeyCode::BackTab | KeyCode::Right)
        {
            return None;
        }
        Some(self.on_key_permission(key))
    }

    /// Publish only the fields a different chat can see. On a streaming
    /// event the common case compares the existing status and borrows the
    /// title: no allocation, inventory scan or request for a new frame.
    pub fn sync_live_chat(&mut self, other: &Self, id: &str, path: Option<&Path>) -> bool {
        let busy = !other.chat_is_idle();
        let status = other.chat_status();
        let title = other.thread_title();
        if let Some(chat) = self.live_chats.iter_mut().find(|chat| chat.row.id == id) {
            chat.busy = busy;
            // A new file can materialize after the first projection, even
            // when the status and title have not changed.
            if let Some(path) = path
                && chat.row.path != path
            {
                chat.row.path = path.to_path_buf();
            }
            if chat.status == status && chat.row.title.as_deref() == title {
                return false;
            }
            chat.status = status;
            chat.row.title = title.map(str::to_owned);
        } else {
            self.live_chats.push(LiveChat {
                row: SessionSummary {
                    id: id.to_owned(),
                    path: path.unwrap_or_else(|| Path::new("")).to_path_buf(),
                    cwd: other
                        .path_display()
                        .cwd()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    preview: other.center_prompt().unwrap_or(id).to_owned(),
                    title: title.map(str::to_owned),
                    branch: other.git_branch().map(str::to_owned),
                    ..SessionSummary::default()
                },
                status,
                busy,
            });
        }
        true
    }

    /// Focus changed: the next owner receives the new set of peers.
    pub fn clear_live_chats(&mut self) {
        self.live_chats.clear();
    }

    /// A checkout restore or directory change must not pull the ground out
    /// from under a turn, an unanswered prompt or queued work in another chat.
    #[must_use]
    pub fn other_chat_busy(&self) -> bool {
        self.live_chats.iter().any(|chat| chat.busy)
    }

    /// Both pickers must omit other live writers, including one whose first
    /// file appeared while the directory scan was running.
    pub(super) fn omit_live_chats(&self, sessions: &mut Vec<SessionSummary>) {
        sessions.retain(|s| {
            !self.live_chats.iter().any(|c| {
                c.row.id == s.id || (!c.row.path.as_os_str().is_empty() && c.row.path == s.path)
            })
        });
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
    pub fn set_center_sessions(&mut self, mut sessions: Vec<SessionSummary>) {
        self.omit_live_chats(&mut sessions);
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
            if !center.opening
                && center.preview.is_none()
                && let Some(search) = &mut center.search
            {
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

    /// The saved row under the cursor. Its recorded id, not merely its
    /// path, must match what a worker reads, even after a rename.
    #[must_use]
    pub fn center_session(&self) -> Option<&SessionSummary> {
        let center = self.agent_center.as_ref()?;
        let Target::Saved(path) = center.selected.as_ref()? else {
            return None;
        };
        center.sessions.as_ref()?.iter().find(|s| s.path == *path)
    }

    /// A writer appeared here between the scan and the lock attempt.
    #[must_use]
    pub fn has_live_chat(&self, id: &str) -> bool {
        self.live_chats.iter().any(|chat| chat.row.id == id)
    }

    /// A contested open leaves the center and its source conversation
    /// intact. A refused retry keeps the same scroll position.
    pub fn follow_center_chat(&mut self) {
        let Some(center) = self.agent_center.as_mut().filter(|c| c.opening) else {
            return;
        };
        center.opening = false;
        if center.preview.is_some() {
            center.notice = Some(ResumeNotice {
                text: STILL_OPEN_ELSEWHERE_NOTICE.into(),
                failed: false,
            });
        } else if let Some(Target::Saved(path)) = &center.selected {
            center.preview = Some(ResumePreview::loading(path.clone()));
            center.watching = false;
        }
    }

    /// Keep a failed open or fork on its originating page.
    pub fn center_open_failed(&mut self, text: String) {
        if let Some(center) = self.agent_center.as_mut().filter(|c| c.opening) {
            center.opening = false;
            center.notice = Some(ResumeNotice { text, failed: true });
        }
    }

    /// The read-only transcript, if the center is following a saved chat.
    #[must_use]
    pub fn center_preview(&self) -> Option<&ResumePreview> {
        self.agent_center.as_ref()?.preview.as_ref()
    }

    /// A failed watch can still leave a readable snapshot on screen.
    pub fn set_center_preview(&mut self, readable: bool, watching: bool) {
        if let Some(center) = &mut self.agent_center
            && let Some(preview) = &mut center.preview
        {
            center.watching = watching;
            preview.state = if readable {
                ResumePreviewState::Ready
            } else {
                ResumePreviewState::Unreadable
            };
        }
    }

    /// Follow new records only while the reader is at the bottom.
    pub fn settle_center_scroll(&mut self, max: usize) {
        if let Some(preview) = self.agent_center.as_mut().and_then(|c| c.preview.as_mut()) {
            views::settle_window(&mut preview.scroll, &mut preview.follow, max);
        }
    }

    /// Only the still-open center can receive its saved chat. An image paste
    /// may have landed after Enter; leave its owner and draft intact.
    pub fn finish_center_open(&mut self) -> bool {
        let Some(mut center) = self.agent_center.take() else {
            return false;
        };
        if !center.opening || center.draft_arrived(self) {
            center.opening = false;
            self.agent_center = Some(center);
            return false;
        }
        self.view = View::Conversation;
        true
    }

    pub(super) fn on_key_agent_center(&mut self, key: KeyEvent) -> Action {
        let mut center = self.agent_center.take().expect("the center owns the keys");
        let action = center.handle(self, key);
        match &action {
            Action::ViewAgent(id) => self.open_agent_view(id),
            Action::LeaveAgentView => self.close_agent_view(),
            Action::SwitchChat(ChatTarget::Saved(_) | ChatTarget::Fork(_)) => {
                center.opening = true;
                self.agent_center = Some(center);
                return action;
            }
            Action::CloseAgentCenter | Action::SwitchChat(_) => {}
            _ => {
                self.agent_center = Some(center);
                return action;
            }
        }
        self.view = View::Conversation;
        action
    }
}
