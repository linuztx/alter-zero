//! The live sibling of the `/resume` picker. See `docs/sessions/agent-center.md`.
//!
//! Each terminal owns its picker. Its rows point to running processes and
//! its keys stay local even while another session is on screen.

use super::{KeyCode, KeyEvent, KeyModifiers, TextArea, wrap_step};
use ratatui::crossterm::event::KeyEventKind;
use serde::{Deserialize, Serialize};

/// Live sessions in attention order, also the order of the filter tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LiveStatus {
    NeedsInput,
    Working,
    Ready,
}

/// The small description a running session supplies during discovery.
/// `id` names its live endpoint, independent of the chat's saved rollout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveSession {
    pub id: String,
    /// Checked on attach, since a terminal can open a different chat.
    pub conversation: String,
    pub title: String,
    pub project: String,
    pub cwd: String,
    pub branch: Option<String>,
    pub model: String,
    pub prompt: String,
    pub activity: String,
    pub status: LiveStatus,
}

impl LiveSession {
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || [
                &self.title,
                &self.project,
                &self.cwd,
                self.branch.as_deref().unwrap_or_default(),
                &self.model,
                &self.prompt,
                &self.activity,
                &self.id,
            ]
            .iter()
            .any(|text| text.to_lowercase().contains(query))
    }
}

/// What the local event loop should do after a picker key.
#[derive(Debug, PartialEq, Eq)]
pub enum CenterAction {
    Stay,
    Close,
    /// Cancel the pending attachment, keeping the list and query open.
    Cancel,
    Open(String),
    Refresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CenterGroup {
    Project,
    Directory,
    Status,
    Model,
}

/// A live session picker. The highlighted row, home session, and currently
/// attached session can all differ.
#[derive(Debug)]
pub struct AgentCenter {
    sessions: Vec<LiveSession>,
    pub(crate) home: String,
    pub(crate) current: String,
    pub(crate) group: CenterGroup,
    pub(crate) filter: usize,
    pub(crate) search: Option<TextArea>,
    pub(crate) selected: usize,
    /// A completed scan can have no live owner for a locked home.
    pub(crate) discovered: bool,
    /// The terminal is waiting for another session's first frame.
    pub connecting: bool,
    /// A failed discovery or attachment, retained across automatic refreshes.
    pub notice: Option<String>,
}

impl AgentCenter {
    pub(crate) const FILTERS: [Option<LiveStatus>; 4] = [
        None,
        Some(LiveStatus::NeedsInput),
        Some(LiveStatus::Working),
        Some(LiveStatus::Ready),
    ];

    /// Open on the currently attached session in the first discovery result.
    #[must_use]
    pub fn new(home: String, current: String) -> Self {
        Self {
            sessions: Vec::new(),
            home,
            current,
            group: CenterGroup::Project,
            filter: 0,
            search: None,
            selected: 0,
            discovered: false,
            connecting: false,
            notice: None,
        }
    }

    /// Tab counts are computed over the search results, including sessions
    /// outside the highlighted tab.
    pub(crate) fn listed(&self) -> (Vec<&LiveSession>, [usize; 4]) {
        let query = self
            .search
            .as_ref()
            .map_or_else(String::new, |field| field.text().trim().to_lowercase());
        let mut counts = [0; 4];
        let mut rows = Vec::new();
        for row in self.sessions.iter().filter(|row| row.matches(&query)) {
            for (index, filter) in Self::FILTERS.iter().enumerate() {
                if filter.is_none_or(|status| status == row.status) {
                    counts[index] += 1;
                    if self.filter == index {
                        rows.push(row);
                    }
                }
            }
        }
        (rows, counts)
    }

    /// The full identity checked by the owner when a visitor attaches.
    #[must_use]
    pub fn selected_session(&self) -> Option<&LiveSession> {
        self.listed().0.get(self.selected).copied()
    }

    /// Follow the highlighted terminal through a sort or status change.
    /// If it closes, switches conversations or leaves the filter, show
    /// the new selection but don't let a pending Enter open it.
    pub fn update(&mut self, sessions: Vec<LiveSession>) {
        self.discovered = true;
        let (mut target, previous) = match self.selected_session() {
            Some(row) => (row.id.clone(), Some(row.conversation.clone())),
            None => (self.current.clone(), None),
        };
        // A read-only home has no row. The first candidate before sorting
        // is its live owner when known, so Enter can take control directly.
        if self.sessions.is_empty()
            && !sessions.iter().any(|s| s.id == target)
            && let Some(first) = sessions.first()
        {
            target.clone_from(&first.id);
        }
        self.sessions = sessions;
        self.sort();
        let (rows, _) = self.listed();
        let pos = rows.iter().position(|row| row.id == target);
        let changed = previous.is_some_and(|conversation| {
            pos.is_none_or(|index| rows[index].conversation != conversation)
        });
        self.selected = pos.unwrap_or_else(|| self.selected.min(rows.len().saturating_sub(1)));
        if changed && !self.connecting && self.notice.is_none() {
            self.notice = Some("Selection changed · esc to review".into());
        }
    }

    fn keep_selection(&mut self, change: impl FnOnce(&mut Self)) {
        let id = self
            .selected_session()
            .map_or(&self.current, |row| &row.id)
            .clone();
        change(self);
        let (rows, _) = self.listed();
        self.selected = rows
            .iter()
            .position(|row| row.id == id)
            .unwrap_or_else(|| self.selected.min(rows.len().saturating_sub(1)));
    }

    fn sort(&mut self) {
        // Within a group, keep home first, then order by a key which never
        // changes while the user reads the list or a title streams in.
        self.sessions.sort_by(|a, b| {
            match self.group {
                CenterGroup::Project => a.project.cmp(&b.project),
                CenterGroup::Directory => a.cwd.cmp(&b.cwd),
                CenterGroup::Status => a.status.cmp(&b.status),
                CenterGroup::Model => a.model.cmp(&b.model),
            }
            .then_with(|| (b.id == self.home).cmp(&(a.id == self.home)))
            .then_with(|| a.id.cmp(&b.id))
        });
    }

    /// A bracketed paste joins the search as one line. Nothing reaches the
    /// composer underneath, including a paste containing picker shortcuts.
    pub fn paste(&mut self, text: &str) {
        if self.connecting || self.notice.is_some() {
            return;
        }
        for word in text
            .split(|c: char| c.is_control() || c.is_whitespace())
            .filter(|s| !s.is_empty())
        {
            let field = self.search.get_or_insert_default();
            if !field.is_empty() {
                field.insert_char(' ');
            }
            field.insert_str(word);
            self.selected = 0;
        }
    }

    /// Handle one key with `page` sessions visible on this terminal.
    pub fn on_key(&mut self, key: KeyEvent, page: usize) -> CenterAction {
        if key.kind != KeyEventKind::Press {
            return CenterAction::Stay;
        }
        let ctrl = key.modifiers == KeyModifiers::CONTROL;
        let plain = KeyModifiers::SHIFT.contains(key.modifiers);
        if self.connecting {
            let action = match key.code {
                KeyCode::Esc => CenterAction::Cancel,
                KeyCode::Char('c') if ctrl => CenterAction::Close,
                _ => return CenterAction::Stay,
            };
            self.connecting = false;
            return action;
        }
        // A burst meant for a lost session may start with “h” or “r”.
        // Neither the home shortcut nor a refresh may release the guard.
        if self.notice.is_some() && plain && matches!(key.code, KeyCode::Char(_)) {
            return CenterAction::Stay;
        }
        if self.notice.is_none()
            && let Some(field) = &mut self.search
        {
            match key.code {
                KeyCode::Left => field.move_left(),
                KeyCode::Right => field.move_right(),
                KeyCode::Char('a') if ctrl => field.move_home(),
                KeyCode::Char('e') if ctrl => field.move_end(),
                KeyCode::Char(ch) if plain && !ch.is_control() => {
                    field.insert_char(ch);
                    self.selected = 0;
                }
                KeyCode::Backspace | KeyCode::Delete => {
                    if key.code == KeyCode::Delete {
                        field.delete_forward();
                    } else {
                        field.delete_backward();
                    }
                    self.selected = 0;
                }
                _ => return self.list_key(key, page),
            }
            return CenterAction::Stay;
        }
        self.list_key(key, page)
    }

    fn list_key(&mut self, key: KeyEvent, page: usize) -> CenterAction {
        let ctrl = key.modifiers == KeyModifiers::CONTROL;
        let plain = KeyModifiers::SHIFT.contains(key.modifiers);
        let (rows, _) = self.listed();
        let len = rows.len();
        let last = len.saturating_sub(1);
        match key.code {
            KeyCode::Char('c') if ctrl => return CenterAction::Close,
            // A disconnect can race input meant for the closed session.
            // Keep the warning and refuse Enter until the user dismisses it.
            KeyCode::Esc if self.notice.is_some() => self.notice = None,
            KeyCode::Esc if self.search.is_some() => {
                self.keep_selection(|center| center.search = None)
            }
            KeyCode::Esc => return CenterAction::Close,
            KeyCode::Enter if plain && self.notice.is_none() => {
                if let Some(row) = rows.get(self.selected) {
                    return CenterAction::Open(row.id.clone());
                }
            }
            KeyCode::Up => self.selected = wrap_step(self.selected, len, -1),
            KeyCode::Down => self.selected = wrap_step(self.selected, len, 1),
            KeyCode::Char('p') if ctrl => self.selected = wrap_step(self.selected, len, -1),
            KeyCode::Char('n') if ctrl => self.selected = wrap_step(self.selected, len, 1),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(page.max(1)),
            KeyCode::PageDown => {
                self.selected = self.selected.saturating_add(page.max(1)).min(last)
            }
            KeyCode::Tab | KeyCode::BackTab if plain => {
                let back =
                    key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
                self.keep_selection(|center| {
                    center.filter = wrap_step(
                        center.filter,
                        Self::FILTERS.len(),
                        if back { -1 } else { 1 },
                    );
                });
            }
            KeyCode::Char('g') if ctrl => self.keep_selection(|center| {
                center.group = match center.group {
                    CenterGroup::Project => CenterGroup::Directory,
                    CenterGroup::Directory => CenterGroup::Status,
                    CenterGroup::Status => CenterGroup::Model,
                    CenterGroup::Model => CenterGroup::Project,
                };
                center.sort();
            }),
            KeyCode::Char('r') if ctrl || plain => {
                self.notice = None;
                return CenterAction::Refresh;
            }
            KeyCode::Char('h') if plain => return CenterAction::Open(self.home.clone()),
            KeyCode::Char('/') if plain && self.notice.is_none() => {
                self.search = Some(TextArea::new())
            }
            _ => {}
        }
        CenterAction::Stay
    }
}
