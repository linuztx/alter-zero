//! Local navigation between live sessions. Like the /resume picker, this owns
//! only selection and presentation, and the TUI acts on the returned action.
//! See `docs/sessions/command-center.md`.

use crate::app::{App, HistoryItem, Role, wrap_step};
use crate::textarea::TextArea;
use crate::thread_title::{TITLE_MAX_CHARS, TITLE_MESSAGE_MAX_CHARS, is_bidi_control};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use serde::{Deserialize, Serialize};

/// A request for input takes precedence over work in progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LiveStatus {
    NeedsInput,
    Working,
    Ready,
}

/// What the owner reports for discovery and the attached terminal's header.
/// Only `id` addresses a session. A PID can be reused, a title can change,
/// and two owners can both have blank conversations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveSession {
    pub id: String,
    pub pid: u32,
    pub title: String,
    pub cwd: String,
    pub model: String,
    pub status: LiveStatus,
    pub detail: String,
    pub prompt: String,
}

impl LiveSession {
    /// Public-facing metadata for one live owner. Only committed user input
    /// (already redacted at submit) supplies the previews. Drafts, form
    /// answers, permission bodies and tool output stay out of discovery.
    #[must_use]
    pub fn from_app(app: &App, id: &str, pid: u32) -> Self {
        let activity = crate::herdr::activity(app);
        let status = if activity.waiting.is_some() {
            LiveStatus::NeedsInput
        } else if activity.turn || activity.agents || !app.background().is_empty() {
            LiveStatus::Working
        } else {
            LiveStatus::Ready
        };
        let title = app
            .thread_title()
            .map(str::to_owned)
            .or_else(|| {
                app.history
                    .iter()
                    .find_map(|item| preview(item, TITLE_MAX_CHARS))
            })
            .unwrap_or_else(|| "New session".into());
        let prompt = app
            .history
            .iter()
            .rev()
            .find_map(|item| preview(item, TITLE_MESSAGE_MAX_CHARS))
            .unwrap_or_default();
        let (cwd, model) = app
            .session
            .as_ref()
            .map(|info| {
                (
                    bounded(display_chars(&info.cwd), 1024),
                    bounded(display_chars(&info.model), 128),
                )
            })
            .unwrap_or_default();
        Self {
            id: id.into(),
            pid,
            title,
            cwd,
            model,
            status,
            detail: activity
                .waiting
                .as_deref()
                .map(single_line)
                .unwrap_or_default(),
            prompt,
        }
    }
}

/// Like the /resume preview, with a bound on both the wire text and the
/// work to excerpt a large paste. Stop at the first character past the cap.
fn preview(item: &HistoryItem, limit: usize) -> Option<String> {
    let HistoryItem::Message(message) = item else {
        return None;
    };
    let prefix = match message.role {
        Role::User => "",
        Role::Shell => "! ",
        _ => return None,
    };
    let mut space = true;
    let words = display_chars(&message.text).filter_map(|c| {
        let repeated = space && c.is_whitespace();
        space = c.is_whitespace();
        (!repeated).then_some(if space { ' ' } else { c })
    });
    let mut text = bounded(words, limit - prefix.len());
    if text.ends_with(' ') {
        text.pop();
    }
    if text.is_empty() {
        return None;
    }
    text.insert_str(0, prefix);
    Some(text)
}

fn bounded(mut chars: impl Iterator<Item = char>, limit: usize) -> String {
    let mut text: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        text.pop();
        text.push('…');
    }
    text
}

/// A choice for this terminal alone. The owner's input stream never sees it.
#[derive(Debug, PartialEq, Eq)]
pub enum CenterAction {
    Stay,
    Close,
    Refresh,
    Switch(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grouping {
    Project,
    Status,
    Model,
}

pub(crate) const FILTERS: [Option<LiveStatus>; 4] = [
    None,
    Some(LiveStatus::NeedsInput),
    Some(LiveStatus::Working),
    Some(LiveStatus::Ready),
];

/// The launcher belongs to this terminal even while the view it replaces
/// belongs to another. The current view and the highlighted row may differ.
#[derive(Debug)]
pub struct CommandCenter {
    pub(crate) home: String,
    pub(crate) current: String,
    pub(crate) sessions: Vec<LiveSession>,
    pub(crate) grouping: Grouping,
    pub(crate) filter: Option<LiveStatus>,
    pub(crate) search: Option<TextArea>,
    pub(crate) message: Option<String>,
    selected: String,
    page: usize,
}

impl CommandCenter {
    #[must_use]
    pub fn new(home: String, current: String) -> Self {
        Self {
            home,
            selected: current.clone(),
            current,
            sessions: Vec::new(),
            grouping: Grouping::Project,
            filter: None,
            search: None,
            message: None,
            page: 1,
        }
    }

    /// Replace the discovery snapshot without moving the highlight to a
    /// different owner when a sibling changes status or a new one appears.
    pub fn refresh(&mut self, mut sessions: Vec<LiveSession>) {
        for session in &mut sessions {
            for field in [
                &mut session.title,
                &mut session.model,
                &mut session.cwd,
                &mut session.detail,
                &mut session.prompt,
            ] {
                if field.contains(|c: char| c.is_control() || is_bidi_control(c)) {
                    *field = single_line(field);
                }
            }
        }
        self.sessions = sessions;
        self.sort();
        self.reconcile_selection();
    }

    /// The attached owner went away while this terminal was browsing.
    /// Keep browsing in place. Closing the picker now returns home.
    pub fn lost_current(&mut self) {
        if self.current == self.home {
            return;
        }
        self.sessions.retain(|row| row.id != self.current);
        self.current.clone_from(&self.home);
        self.reconcile_selection();
    }

    fn reconcile_selection(&mut self) {
        if !self.sessions.iter().any(|row| row.id == self.selected) {
            self.selected.clone_from(&self.current);
        }
        if (self.filter.is_some() || self.search.is_some())
            && let Some(row) = self.target()
            && row.id != self.selected
        {
            self.selected = row.id.clone();
        }
    }

    fn sort(&mut self) {
        let here = self
            .sessions
            .iter()
            .find(|s| s.id == self.home)
            .map(|s| s.cwd.clone());
        self.sessions.sort_unstable_by(|a, b| {
            let group = match self.grouping {
                Grouping::Project => (Some(&a.cwd) != here.as_ref(), &a.cwd)
                    .cmp(&(Some(&b.cwd) != here.as_ref(), &b.cwd)),
                Grouping::Status => a.status.cmp(&b.status),
                Grouping::Model => a.model.cmp(&b.model),
            };
            group.then_with(|| {
                (a.id != self.home, a.pid, &a.id).cmp(&(b.id != self.home, b.pid, &b.id))
            })
        });
    }

    /// Number of visible sessions, excluding group labels and other chrome.
    pub fn set_page(&mut self, page: usize) {
        self.page = page.max(1);
    }

    /// Connection progress or a failure, shown until the next key.
    pub fn set_message(&mut self, message: Option<String>) {
        self.message = message.map(|text| single_line(&text));
    }

    /// Search first: counts on the status tabs describe all search matches.
    pub(crate) fn matches(&self) -> Vec<&LiveSession> {
        let query = self
            .search
            .as_ref()
            .map_or("", TextArea::text)
            .trim()
            .to_lowercase();
        self.sessions
            .iter()
            .filter(|s| {
                query.is_empty()
                    || [&s.title, &s.cwd, &s.model, &s.prompt, &s.detail]
                        .iter()
                        .any(|field| field.to_lowercase().contains(&query))
                    || format!("#{}", s.pid).contains(&query)
            })
            .collect()
    }

    pub(crate) fn visible<'a>(
        &self,
        mut rows: Vec<&'a LiveSession>,
    ) -> (Vec<&'a LiveSession>, usize) {
        if let Some(status) = self.filter {
            rows.retain(|row| row.status == status);
        }
        let selected = rows
            .iter()
            .position(|row| row.id == self.selected)
            .unwrap_or(0);
        (rows, selected)
    }

    fn target(&self) -> Option<&LiveSession> {
        let (rows, selected) = self.visible(self.matches());
        rows.get(selected).copied()
    }

    // Like /resume, a query edit or filter change selects the first match.
    // Remember its id so a late discovery cannot change what Enter opens.
    fn select_first(&mut self) {
        if let Some(row) = self.visible(self.matches()).0.first() {
            self.selected = row.id.clone();
        }
    }

    /// A paste edits the search only when the user opened it. Nothing here
    /// can leak through to either composer's hidden draft.
    pub fn on_paste(&mut self, text: &str) {
        self.message = None;
        if let Some(query) = &mut self.search {
            query.insert_str(&single_line(text));
            self.select_first();
        }
    }

    /// Handle a pager key without operating on the highlighted conversation.
    pub fn on_key(&mut self, key: KeyEvent) -> CenterAction {
        if key.kind != KeyEventKind::Press {
            return CenterAction::Stay;
        }
        self.message = None;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let code = match key.code {
            KeyCode::Char('p') if ctrl => KeyCode::Up,
            KeyCode::Char('n') if ctrl => KeyCode::Down,
            code => code,
        };
        match code {
            KeyCode::Char('c') if ctrl => return CenterAction::Close,
            KeyCode::Char('r') if ctrl => return CenterAction::Refresh,
            KeyCode::Char('g') if ctrl => {
                self.grouping = match self.grouping {
                    Grouping::Project => Grouping::Status,
                    Grouping::Status => Grouping::Model,
                    Grouping::Model => Grouping::Project,
                };
                self.sort();
            }
            KeyCode::F(6) => return CenterAction::Close,
            KeyCode::Esc if self.search.is_some() => {
                if let Some(row) = self.target() {
                    self.selected = row.id.clone();
                }
                self.search = None;
            }
            KeyCode::Esc => return CenterAction::Close,
            KeyCode::Char('/') if plain && self.search.is_none() => {
                self.search = Some(TextArea::new());
            }
            KeyCode::Char('h') if plain && self.search.is_none() && self.current != self.home => {
                return CenterAction::Switch(self.home.clone());
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let reverse =
                    code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
                let index = FILTERS.iter().position(|&f| f == self.filter).unwrap_or(0);
                self.filter =
                    FILTERS[wrap_step(index, FILTERS.len(), if reverse { -1 } else { 1 })];
                self.select_first();
            }
            KeyCode::Enter => {
                if let Some(row) = self.target() {
                    return if row.id == self.current {
                        CenterAction::Close
                    } else {
                        CenterAction::Switch(row.id.clone())
                    };
                }
            }
            KeyCode::Up
            | KeyCode::Down
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown => {
                let (rows, selected) = self.visible(self.matches());
                let last = rows.len().saturating_sub(1);
                let next = match code {
                    KeyCode::Up => wrap_step(selected, rows.len(), -1),
                    KeyCode::Down => wrap_step(selected, rows.len(), 1),
                    KeyCode::Home => 0,
                    KeyCode::End => last,
                    KeyCode::PageUp => selected.saturating_sub(self.page),
                    _ => selected.saturating_add(self.page).min(last),
                };
                if let Some(row) = rows.get(next) {
                    self.selected = row.id.clone();
                }
            }
            code => {
                if let Some(query) = &mut self.search {
                    let before = query.text().len();
                    match code {
                        KeyCode::Backspace => query.delete_backward(),
                        KeyCode::Delete => query.delete_forward(),
                        KeyCode::Left => query.move_left(),
                        KeyCode::Right => query.move_right(),
                        KeyCode::Char('a') if ctrl => query.move_home(),
                        KeyCode::Char('e') if ctrl => query.move_end(),
                        KeyCode::Char('u') if ctrl => query.clear(),
                        KeyCode::Char(c) if plain && !c.is_control() && !is_bidi_control(c) => {
                            query.insert_char(c)
                        }
                        _ => {}
                    }
                    if query.text().len() != before {
                        self.select_first();
                    }
                }
            }
        }
        CenterAction::Stay
    }
}

/// Peer metadata and search text cannot move the cursor or reverse labels.
pub(crate) fn single_line(text: &str) -> String {
    display_chars(text).collect()
}

fn display_chars(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .filter(|&c| !is_bidi_control(c))
        .map(|c| if c.is_control() { ' ' } else { c })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permission::{PermissionKind, PermissionRequest};
    use crate::stream::AgentSpec;

    #[test]
    fn discovery_uses_the_owners_published_messages_and_never_the_draft() {
        let mut app = App::new();
        app.input.set_text("private draft");
        app.record_system_message("private system notice");
        app.set_session_info("Vision", "~/repo");
        let empty = LiveSession::from_app(&app, "owner", 87);
        assert_eq!(empty.title, "New session");
        assert_eq!(empty.status, LiveStatus::Ready);
        assert_eq!((empty.id.as_str(), empty.pid), ("owner", 87));
        assert_eq!(
            (empty.model.as_str(), empty.cwd.as_str()),
            ("Vision", "~/repo")
        );
        assert!(empty.detail.is_empty() && empty.prompt.is_empty());

        app.record_user_message(" \n ");
        app.record_user_message(" Fix\n\t the \u{202e}parser ");
        app.record_user_message("Show the diff");
        app.record_error_message("private error");
        let row = LiveSession::from_app(&app, "owner", 87);
        assert_eq!(row.title, "Fix the parser");
        assert_eq!(row.prompt, "Show the diff");
        assert!(!serde_json::to_string(&row).unwrap().contains("private"));
        app.restore_thread_title(Some("Parser work".into()));
        assert_eq!(
            LiveSession::from_app(&app, "owner", 87).title,
            "Parser work"
        );
        app.settings_mut().thread_title = false;
        assert_eq!(
            LiveSession::from_app(&app, "owner", 87).title,
            "Fix the parser"
        );
    }

    #[test]
    fn previews_bound_pastes_and_shell_headers_keep_their_bang() {
        let mut app = App::new();
        app.begin_shell("pwd");
        let row = LiveSession::from_app(&app, "owner", 87);
        assert_eq!(row.title, "! pwd");
        assert_eq!(row.prompt, "! pwd");
        assert_eq!(row.status, LiveStatus::Working);

        let mut app = App::new();
        app.record_user_message(&"界".repeat(100_000));
        let row = LiveSession::from_app(&app, "owner", 87);
        for field in [row.title, row.prompt] {
            assert!(field.starts_with('界') && field.ends_with('…'));
            assert!(field.len() <= 2000);
        }
    }

    #[test]
    fn project_names_keep_real_spaces_but_cannot_insert_terminal_controls() {
        let mut app = App::new();
        app.set_session_info("Model\x1b", "~/two  spaces\u{2067}/tools");
        let row = LiveSession::from_app(&app, "owner", 87);
        assert_eq!(row.cwd, "~/two  spaces/tools");
        assert!(!row.model.contains(char::is_control));
    }

    #[test]
    fn a_stored_secret_reaches_discovery_only_as_its_placeholder() {
        use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};

        let mut store = SecretStore::new();
        store
            .apply(&SecretDraft {
                original: None,
                name: "TOKEN".into(),
                value: Some(SecretValue::new("private value")),
                context: String::new(),
            })
            .unwrap();
        let mut app = App::new();
        app.set_secret_redactor(SecretRegistry::new(store).redactor());
        let submitted = app.redact_typed("Check private value".into());
        app.record_user_message(&submitted);
        app.input.set_text("private value");
        let row = LiveSession::from_app(&app, "owner", 87);
        assert_eq!(row.title, "Check <secret:TOKEN>");
        assert_eq!(row.prompt, row.title);
        assert!(!serde_json::to_string(&row).unwrap().contains("private"));
    }

    #[test]
    fn a_request_for_input_overrides_an_active_turn_without_disclosing_its_body() {
        let mut app = App::new();
        app.begin_stream();
        assert_eq!(
            LiveSession::from_app(&app, "owner", 87).status,
            LiveStatus::Working
        );
        app.open_permission(PermissionRequest {
            id: "p1".into(),
            kind: PermissionKind::Bash,
            target: "cargo test".into(),
            body: "private body".into(),
            detail: None,
            agent: None,
            agent_id: None,
            check_failure: None,
        });
        let row = LiveSession::from_app(&app, "owner", 87);
        assert_eq!(row.status, LiveStatus::NeedsInput);
        assert_eq!(row.detail, "Bash command: cargo test");
        assert!(!serde_json::to_string(&row).unwrap().contains("private"));
    }

    #[test]
    fn background_shells_and_subagents_count_as_work_without_a_turn() {
        let mut app = App::new();
        app.bg_started("bash_1", "pwd", None, true, None);
        assert_eq!(
            LiveSession::from_app(&app, "owner", 87).status,
            LiveStatus::Working
        );
        let mut app = App::new();
        app.start_agent_group(
            true,
            &[AgentSpec {
                id: "child".into(),
                description: "Survey the tests".into(),
                agent_type: "explore".into(),
                prompt: "Private instructions".into(),
                background: true,
                call_id: None,
                arguments: None,
            }],
        );
        let row = LiveSession::from_app(&app, "owner", 87);
        assert_eq!(row.status, LiveStatus::Working);
        assert!(row.prompt.is_empty());
    }

    fn session(id: &str, pid: u32, cwd: &str, status: LiveStatus) -> LiveSession {
        LiveSession {
            id: id.into(),
            pid,
            title: format!("Task {id}"),
            cwd: cwd.into(),
            model: "example".into(),
            status,
            detail: String::new(),
            prompt: String::new(),
        }
    }

    fn agents() -> Vec<LiveSession> {
        let mut peer = session("other", 22, "/repo", LiveStatus::Working);
        peer.prompt = "Design the résumé".into();
        peer.model = "Vision".into();
        vec![
            session("third", 33, "/another", LiveStatus::NeedsInput),
            peer,
            session("home", 44, "/repo", LiveStatus::Ready),
        ]
    }

    fn picker(current: &str) -> CommandCenter {
        let mut center = CommandCenter::new("home".into(), current.into());
        center.refresh(agents());
        center
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn open(center: &mut CommandCenter) -> CenterAction {
        center.on_key(KeyCode::Enter.into())
    }

    fn switch(id: &str) -> CenterAction {
        CenterAction::Switch(id.into())
    }

    #[test]
    fn ctrl_p_and_ctrl_n_wrap_like_the_arrows_even_while_searching() {
        let mut center = picker("home");
        center.on_key(ctrl('p'));
        assert_eq!(open(&mut center), switch("third"));
        center.on_key(ctrl('n'));
        assert_eq!(open(&mut center), CenterAction::Close);

        center.on_key(KeyCode::Char('/').into());
        center.on_paste("/repo");
        center.on_key(ctrl('n'));
        assert_eq!(open(&mut center), switch("other"));
        center.on_key(ctrl('p'));
        assert_eq!(open(&mut center), CenterAction::Close);
        center.on_key(KeyCode::Char('n').into());
        assert_eq!(
            open(&mut center),
            CenterAction::Stay,
            "plain n edits search"
        );
    }

    #[test]
    fn lost_current_keeps_another_target_and_the_active_search_filter_and_group() {
        let mut center = picker("other");
        center.on_key(ctrl('g'));
        center.on_key(KeyCode::Tab.into());
        center.on_key(KeyCode::Char('/').into());
        center.on_paste("third");
        assert_eq!(open(&mut center), switch("third"));
        center.lost_current();
        assert_eq!(center.current, "home");
        assert!(!center.sessions.iter().any(|s| s.id == "other"));
        assert_eq!(center.grouping, Grouping::Status);
        assert_eq!(center.filter, Some(LiveStatus::NeedsInput));
        assert_eq!(center.search.as_ref().unwrap().text(), "third");
        assert_eq!(open(&mut center), switch("third"));
    }

    #[test]
    fn lost_current_falls_back_to_home_and_never_removes_home() {
        let mut center = picker("other");
        center.on_key(ctrl('g')); // Home is no longer the first row.
        center.lost_current();
        assert_eq!(open(&mut center), CenterAction::Close);
        assert_eq!(center.on_key(KeyCode::Char('h').into()), CenterAction::Stay);
        center.lost_current();
        assert_eq!(open(&mut center), CenterAction::Close);
    }

    #[test]
    fn lost_current_uses_a_visible_fallback_if_the_filter_excludes_home() {
        let mut center = picker("other");
        let mut rows = agents();
        rows.push(session("fourth", 45, "/repo", LiveStatus::Working));
        center.refresh(rows);
        center.on_key(KeyCode::Tab.into());
        center.on_key(KeyCode::Tab.into());
        assert_eq!(center.selected, "other");
        center.lost_current();
        assert_eq!(center.selected, "fourth");
        assert_eq!(open(&mut center), switch("fourth"));

        let mut center = picker("other");
        center.on_key(KeyCode::Char('/').into());
        center.on_paste("Vision");
        center.lost_current();
        assert_eq!(open(&mut center), CenterAction::Stay);
        assert_eq!(center.on_key(KeyCode::Esc.into()), CenterAction::Stay);
        assert_eq!(open(&mut center), CenterAction::Close);
    }

    #[test]
    fn current_is_selected_and_home_starts_the_first_project() {
        let mut center = picker("other");
        assert_eq!(open(&mut center), CenterAction::Close);
        assert_eq!(center.on_key(KeyCode::Char('h').into()), switch("home"));
        center.on_key(KeyCode::Home.into());
        assert_eq!(open(&mut center), switch("home"));
        center.on_key(KeyCode::Up.into());
        assert_eq!(open(&mut center), switch("third"));
        center.on_key(KeyCode::Down.into());
        assert_eq!(open(&mut center), switch("home"));
        center.on_key(KeyCode::End.into());
        assert_eq!(open(&mut center), switch("third"));
        let mut home = picker("home");
        assert_eq!(home.on_key(KeyCode::Char('h').into()), CenterAction::Stay);
        home.on_key(KeyCode::Down.into());
        assert_eq!(open(&mut home), switch("other"));
    }

    #[test]
    fn refreshing_and_regrouping_keep_the_same_target_even_when_rows_move() {
        let mut center = picker("home");
        center.on_key(KeyCode::Down.into());
        let mut rows = agents();
        rows.push(session("first", 1, "/repo", LiveStatus::Ready));
        rows.reverse();
        center.refresh(rows);
        assert_eq!(open(&mut center), switch("other"));
        center.on_key(ctrl('g'));
        assert_eq!(open(&mut center), switch("other"));
        center.on_key(KeyCode::Home.into());
        assert_eq!(open(&mut center), switch("third"), "needs input first");
        let mut rows = agents();
        rows.remove(0);
        center.refresh(rows);
        assert_eq!(
            open(&mut center),
            CenterAction::Close,
            "fallback to current"
        );
        center.refresh(Vec::new());
        assert_eq!(open(&mut center), CenterAction::Stay);
    }

    #[test]
    fn a_filter_or_search_match_keeps_its_identity_when_a_peer_joins_ahead_of_it() {
        for search in [false, true] {
            let mut center = picker("home");
            if search {
                center.on_key(KeyCode::Char('/').into());
                center.on_paste("third");
            } else {
                center.on_key(KeyCode::Tab.into());
            }
            assert_eq!(open(&mut center), switch("third"));
            let mut rows = agents();
            rows.push(session("third-party", 2, "/repo", LiveStatus::NeedsInput));
            center.refresh(rows);
            assert_eq!(open(&mut center), switch("third"));
        }
    }

    #[test]
    fn filters_cycle_both_ways_and_empty_matches_have_no_enter_target() {
        let mut center = picker("home");
        center.on_key(KeyCode::Tab.into());
        assert_eq!(open(&mut center), switch("third"));
        center.on_key(KeyCode::Tab.into());
        assert_eq!(open(&mut center), switch("other"));
        center.on_key(KeyCode::Tab.into());
        assert_eq!(open(&mut center), CenterAction::Close);
        center.on_key(KeyCode::BackTab.into());
        assert_eq!(open(&mut center), switch("other"));
        center.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT));
        assert_eq!(open(&mut center), switch("third"));
        center.refresh(agents().into_iter().skip(1).collect());
        assert_eq!(open(&mut center), CenterAction::Stay);
        center.on_key(KeyCode::BackTab.into());
        assert_eq!(open(&mut center), CenterAction::Close);
    }

    #[test]
    fn page_steps_use_the_measured_window_and_clamp_instead_of_wrapping() {
        let mut center = picker("home");
        center.set_page(2);
        center.on_key(KeyCode::PageDown.into());
        center.on_key(KeyCode::PageDown.into());
        assert_eq!(open(&mut center), switch("third"));
        center.set_page(0);
        center.on_key(KeyCode::PageUp.into());
        assert_eq!(open(&mut center), switch("other"));
        center.set_page(usize::MAX);
        center.on_key(KeyCode::PageDown.into());
        assert_eq!(open(&mut center), switch("third"));
        center.on_key(KeyCode::PageUp.into());
        assert_eq!(open(&mut center), CenterAction::Close);
    }

    #[test]
    fn search_takes_pastes_and_edits_graphemes_before_esc_restores_browsing() {
        for query in ["tAsK other", "22", "#22", "VISION", "RÉSUMÉ", "Design\nthe"] {
            let mut center = picker("home");
            center.on_paste("ignored");
            center.on_key(KeyCode::Char('/').into());
            center.on_paste(query);
            assert_eq!(open(&mut center), switch("other"), "{query}");
            center.on_paste("👩‍💻");
            assert_eq!(open(&mut center), CenterAction::Stay);
            center.on_key(KeyCode::Backspace.into());
            assert_eq!(open(&mut center), switch("other"));
            assert_eq!(center.on_key(KeyCode::Esc.into()), CenterAction::Stay);
            assert_eq!(open(&mut center), switch("other"), "keep the found row");
            assert_eq!(center.on_key(KeyCode::Esc.into()), CenterAction::Close);
        }
        let mut center = picker("third");
        center.on_key(KeyCode::Char('/').into());
        center.on_paste("otxr");
        center.on_key(KeyCode::Left.into());
        center.on_key(KeyCode::Backspace.into());
        assert_eq!(center.on_key(KeyCode::Char('h').into()), CenterAction::Stay);
        center.on_key(KeyCode::Char('e').into());
        assert_eq!(open(&mut center), switch("other"));
    }

    #[test]
    fn refresh_and_close_are_local_even_when_searching_and_release_is_ignored() {
        let mut center = picker("other");
        center.on_key(KeyCode::Char('/').into());
        assert_eq!(center.on_key(ctrl('r')), CenterAction::Refresh);
        assert_eq!(center.on_key(ctrl('c')), CenterAction::Close);
        assert_eq!(center.on_key(KeyCode::F(6).into()), CenterAction::Close);
        let mut enter = KeyEvent::from(KeyCode::Enter);
        enter.kind = KeyEventKind::Release;
        assert_eq!(center.on_key(enter), CenterAction::Stay);
    }

    #[test]
    fn a_paste_during_connection_supersedes_the_notice_without_starting_a_search() {
        let mut center = picker("home");
        center.set_message(Some("Connecting…".into()));
        center.on_paste("not a draft");
        assert_eq!(center.message, None);
        assert!(center.search.is_none());
        assert_eq!(open(&mut center), CenterAction::Close);
    }

    #[test]
    fn discovery_metadata_round_trips_with_unicode_and_every_status() {
        let rows = agents();
        let json = serde_json::to_vec(&rows).unwrap();
        assert_eq!(
            serde_json::from_slice::<Vec<LiveSession>>(&json).unwrap(),
            rows
        );
    }
}
