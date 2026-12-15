//! Local live attachments to the lock holder (`docs/agents/agent-center.md`).

mod screen;
mod socket;
mod viewer;
mod wire;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alter_zero::app::{Action, App, AskInput, ChatStatus, CommandEffect, View};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
pub(super) use viewer::offered;
pub(super) use wire::Delivery;

use super::Session;
use wire::{Event, Job};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Size {
    width: u16,
    height: u16,
    /// No cell size means this terminal cannot paint pictures.
    font: Option<alter_zero::images::FontSize>,
}

impl Size {
    fn screen(self) -> Rect {
        Rect::new(0, 0, self.width.clamp(1, 320), self.height.clamp(1, 160))
    }
}

/// Never send a queued Enter to a different choice, tab, prompt or turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Gate {
    Permission {
        id: String,
        row: usize,
        amend: bool,
    },
    Ask {
        id: String,
        tab: usize,
        row: usize,
        choice_revision: u64,
        editing: bool,
        notes: bool,
    },
}

impl Gate {
    fn current(app: &App) -> Option<Self> {
        if let Some(p) = app.ask() {
            return Some(Self::Ask {
                id: p.request.id.clone(),
                tab: p.tab,
                row: p.row,
                choice_revision: p.choice_revision,
                editing: p.editing(),
                notes: p.input_mode == AskInput::Notes,
            });
        }
        app.permission().map(|p| Self::Permission {
            id: p.request.id.clone(),
            row: p.selected,
            amend: p.amend,
        })
    }

    fn page(&self) -> (&str, Option<usize>, bool, bool) {
        match self {
            Self::Permission { id, amend, .. } => (id, None, *amend, false),
            Self::Ask {
                id,
                tab,
                editing,
                notes,
                ..
            } => (id, Some(*tab), *editing, *notes),
        }
    }
}

/// Separate where keys go from what Enter would choose there. Like view
/// flow, sign the stable inputs, not animated rows or the time on a page.
/// Only the writer computes these fingerprints; visitors just echo them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Menu {
    page: u64,
    choice: u64,
}

fn sign(value: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

impl Menu {
    const HISTORY: &str = "history";

    fn current(app: &App) -> Option<Self> {
        use alter_zero::app::{
            BackgroundView, HooksLevel, PluginsConfirm, PluginsPage, PluginsTab,
        };

        fn menu(page: impl Hash, choice: impl Hash) -> Menu {
            Menu {
                page: sign(page),
                choice: sign(choice),
            }
        }

        Some(if original_terminal_page(app) {
            menu("private", ())
        } else if app.history_search.is_some() {
            menu(Self::HISTORY, ())
        } else if let Some(p) = &app.model_picker {
            // A provider fetch can replace the row at the same index.
            let model = p.highlighted().map(|m| (&m.provider, &m.id));
            menu("model", (model, &p.query))
        } else if let Some(p) = &app.settings_picker {
            menu("settings", (p.selected, &p.query))
        } else if let Some(p) = &app.theme_picker {
            menu("theme", (p.selected, &p.query))
        } else if let Some(p) = &app.mascot_picker {
            menu("mascot", (p.selected, &p.query))
        } else if let Some(p) = &app.spinner_picker {
            menu("spinner", (p.selected, &p.query))
        } else if let Some(p) = &app.skills_menu {
            // A sibling's plugin reload can replace the highlighted skill
            // without moving the selection. Borrow the unfiltered row
            // directly; a search uses the toggle's own matching rules.
            let skill = if p.query.is_empty() {
                p.skills
                    .get(p.selected)
                    .map(|s| sign((&s.name, !p.disabled.contains(&s.name))))
            } else {
                app.highlighted_skill().map(|s| sign((s.name, s.enabled)))
            };
            menu("skills", (p.selected, &p.query, skill))
        } else if let Some(p) = &app.hooks_menu {
            match p.level {
                HooksLevel::Events { selected } => menu("events", selected),
                HooksLevel::Matchers { event, selected } => menu(("matchers", event), selected),
                HooksLevel::Hooks {
                    event,
                    matcher,
                    selected,
                } => menu(("hooks", event, matcher), selected),
                HooksLevel::Detail {
                    event,
                    matcher,
                    hook,
                } => menu(("hook", event, matcher, hook), ()),
            }
        } else if let Some(p) = &app.plugins_menu {
            let target = match &p.page {
                PluginsPage::List => match &p.tab {
                    PluginsTab::All => sign("all"),
                    PluginsTab::Installed => sign("installed"),
                    PluginsTab::Marketplace(name) => sign(("market", name)),
                    PluginsTab::Add => sign("sources"),
                },
                PluginsPage::Plugin(id) => sign(("plugin", id)),
                PluginsPage::Add => sign("add"),
                PluginsPage::Confirm(PluginsConfirm::Uninstall(id)) => sign(("uninstall", id)),
                PluginsPage::Confirm(PluginsConfirm::RemoveMarketplace { name, .. }) => {
                    sign(("remove", name))
                }
            };
            // A sibling can replace the package, toggle it or change which
            // actions a digit picks without moving the highlight. Sign the
            // inputs to plugin_actions without building the rows on each key.
            let plugin = match &p.page {
                PluginsPage::Plugin(id) => p.plugin(id),
                _ => p.highlighted_plugin(),
            }
            .map(|row| {
                let install = row
                    .installed
                    .as_ref()
                    .map(|state| (&state.record, state.enabled, state.in_place));
                (&row.id, install, row.unavailable.is_some())
            });
            menu(
                ("plugins", target, app.plugins_job_round()),
                (plugin, p.selected, &p.query, p.input.text()),
            )
        } else if let Some(p) = &app.donate_picker {
            menu("donate", p.selected)
        } else if let Some(p) = &app.sponsor_page {
            menu("sponsor", p.selected)
        } else if app.discord_page.is_some() {
            menu("discord", ())
        } else if let Some(p) = &app.export_picker {
            menu("export", p.selected)
        } else if let Some(p) = &app.effort_picker {
            menu("effort", p.mode.label())
        } else if let Some(p) = &app.context_usage {
            menu("context", p.selected)
        } else if let Some(p) = &app.usage_page {
            menu("usage", p.highlighted().map(|s| &s.provider))
        } else if let Some(p) = &app.background_view {
            match p {
                BackgroundView::List { selected } => {
                    menu("shells", app.background().get(*selected).map(|s| &s.id))
                }
                BackgroundView::Details { id } => menu(("shell", id), ()),
            }
        } else {
            return None;
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    turn: u64,
    history: u64,
    draft: u64,
    shell: bool,
    mode: Option<u8>,
    menu: Option<Menu>,
    completion: Option<u64>,
    gate: Option<Gate>,
    agent: Option<String>,
}

impl Stamp {
    fn current(app: &App, turn: u64) -> Self {
        Self {
            turn,
            history: app.history_epoch(),
            draft: app.input.revision(),
            shell: app.shell_mode,
            // Opaque to the viewer: only this writer compares the mode.
            mode: app.permission_mode().map(|mode| mode as u8),
            menu: Menu::current(app),
            completion: app
                .highlighted_command()
                .map(|cmd| sign(('/', cmd.name)))
                .or_else(|| app.highlighted_file().map(|file| sign(('@', &file.path))))
                .or_else(|| {
                    app.highlighted_skill_match()
                        .map(|skill| sign(('$', skill.name)))
                }),
            gate: Gate::current(app),
            agent: app.agent_view.clone(),
        }
    }

    fn draft_visible(&self) -> bool {
        self.gate.is_none() && self.menu.is_none()
    }

    fn is_history_search(&self) -> bool {
        self.gate.is_none() && self.menu.is_some_and(|m| m.page == sign(Menu::HISTORY))
    }

    fn same_page(&self, other: &Self) -> bool {
        // One keyboard can still edit a draft (including a leading `!`),
        // filter or move a highlight inside a burst. Another keyboard's
        // edits must pass full equality before a batch can start.
        self.turn == other.turn
            && self.history == other.history
            && self.menu.map(|m| m.page) == other.menu.map(|m| m.page)
            && self.agent == other.agent
            && self.gate.as_ref().map(Gate::page) == other.gate.as_ref().map(Gate::page)
    }
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    stamp: Stamp,
    receipt: u64,
    // A batch may have been applied before another keyboard moved. Its
    // text is not recoverable a second time even if `accepted` is false.
    applied: usize,
    // One-based index in this batch, zero for navigation and no-op edits.
    last_edit: usize,
    accepted: bool,
    paint: screen::Paint,
}

#[derive(Serialize, Deserialize)]
enum Update {
    Status(ChatStatus),
    Screen(Box<Snapshot>),
}

#[derive(Serialize, Deserialize)]
enum Input {
    Resize(Size),
    Shown(String),
    Notice(Notice),
    Act(Stamp, Vec<Press>),
}

/// Only a fixed vocabulary can be requested for this peer's toast row.
#[derive(Clone, Copy, Serialize, Deserialize)]
enum Notice {
    PasteLimit,
    Full,
    Held,
}

impl Notice {
    fn text(self) -> &'static str {
        match self {
            Self::PasteLimit => "Paste too large — paste up to 1 MiB at a time",
            Self::Full => "Input queue full — wait for the chat and retry",
            Self::Held => "Text not sent — Ctrl+Y to restore it to the draft",
        }
    }
}

#[derive(Serialize, Deserialize)]
enum Press {
    Key(KeyEvent),
    Paste(String),
}

struct Peer {
    screen: Option<Box<screen::Screen>>,
    output: mpsc::Sender<Update>,
    receipt: u64,
    applied: usize,
    last_edit: usize,
    // Only the writer supplies text: a fixed wire notice or a local key's
    // soft rejection. Never replace another keyboard's toast with either.
    notice: Option<(String, Instant)>,
    // The exact highlight after this keyboard's most recent action, not
    // the state after any intervening key from a different terminal.
    accepted_at: Option<Stamp>,
    last_status: Option<ChatStatus>,
}

struct Host {
    path: Option<PathBuf>,
    id: String,
    server: wire::Server,
    peers: HashMap<u64, Peer>,
}

/// Owned by the writer, not its screen. A status subscription is not a
/// viewer and cannot keep an otherwise idle writer alive.
#[derive(Default)]
pub(super) struct Attachments {
    host: Option<Host>,
    inventory: Option<Job>,
    viewer: Option<viewer::Viewer>,
}

impl Attachments {
    pub(super) fn viewing(&self) -> bool {
        self.viewer.is_some()
    }

    /// Only an explicit clear carries live terminals to a new recording.
    /// A resume, fork or archive still drops the old server altogether.
    pub(super) fn clearing(&mut self) {
        if let Some(host) = &mut self.host {
            host.peers.retain(|_, peer| peer.screen.is_some());
            host.path = None;
            host.server.withdraw();
        }
    }

    pub(super) fn cleared(&mut self, id: &str) {
        if let Some(host) = &mut self.host {
            id.clone_into(&mut host.id);
        }
    }

    pub(super) fn has_viewers(&self) -> bool {
        self.host
            .as_ref()
            .is_some_and(|host| host.peers.values().any(|p| p.screen.is_some()))
    }
}

impl Session<'_> {
    /// Run after recorder sync, including for a parked session. A path
    /// identifies the lock holder, not necessarily a successful bind.
    pub(super) fn sync_attachments(&mut self) {
        if self.headless {
            return;
        }
        if self.app.view != View::AgentCenter {
            self.attachments.inventory = None;
        }
        if self.app.center_preview().is_none() {
            self.attachments.viewer = None;
        }
        let path = self.recorder.locked_path();
        let id = self.recorder.conversation_id();
        let host = &mut self.attachments.host;
        if let Some(current) = host
            && current.id == id
            && current.path.is_none()
        {
            // First message after /clear: preserve the established screens.
            current.path = path.map(Path::to_owned);
        } else if !host
            .as_ref()
            .is_some_and(|h| h.id == id && h.path.as_deref() == path)
        {
            *host = path.map(|path| Host::new(path, id, self.session_read_tx.clone()));
        }
        if let Some(host) = host
            && let Some(path) = path
            && let Some(delay) = host.server.advertise(path, id)
        {
            self.frame.schedule_frame_in(delay);
        }
    }

    /// One writable slot per connection. Coalesce *before* advancing the
    /// commit frontier: a slow reader can skip clocks but never lose rows.
    pub(super) fn publish_attachments(&mut self) {
        if self.term.parked() && self.attachments.has_viewers() {
            self.update_status_times();
            self.expire_toast();
        }
        let Some(host) = &mut self.attachments.host else {
            return;
        };
        if host.peers.is_empty() {
            return;
        }
        let mut classifier = false;
        let status = self.app.chat_status();
        for peer in host.peers.values_mut() {
            let Ok(slot) = peer.output.try_reserve() else {
                if !peer.output.is_closed() {
                    self.frame.schedule_frame_in(Duration::from_millis(16));
                }
                continue;
            };
            if let Some(screen) = &mut peer.screen {
                // Read the live log only once for all viewers that can
                // actually receive a classifier frame on this tick.
                if !classifier && screen.classifier_open() {
                    super::view::inject_classifier_context(
                        &mut self.app,
                        &self.agent_registry,
                        self.models.backend(),
                    );
                    classifier = true;
                }
                let stamp = Stamp::current(&self.app, self.clocks.turn_epoch);
                // Use the normal toast layout for just this screen. Do not
                // put a visitor's queue errors into the writer's history,
                // toast deadline or another screen's frame.
                let saved = peer.notice.as_ref().and_then(|(notice, until)| {
                    let wait = until.checked_duration_since(Instant::now())?;
                    self.frame.schedule_frame_in(wait);
                    let saved = self.app.toast().cloned();
                    self.app
                        .show_toast(notice.as_str(), alter_zero::app::ToastKind::Info);
                    Some(saved)
                });
                let (paint, next) = screen.paint(&mut self.app, &self.secrets);
                if let Some(toast) = saved {
                    match toast {
                        Some(t) => self.app.show_toast(t.text, t.kind),
                        None => self.app.clear_toast(),
                    }
                } else {
                    peer.notice = None;
                }
                if let Some(delay) = next {
                    self.frame.schedule_frame_in(delay);
                }
                slot.send(Update::Screen(Box::new(Snapshot {
                    accepted: peer.accepted_at.as_ref() == Some(&stamp),
                    stamp,
                    receipt: peer.receipt,
                    applied: peer.applied,
                    last_edit: peer.last_edit,
                    paint,
                })));
            } else if peer.last_status != Some(status) {
                slot.send(Update::Status(status));
                peer.last_status = Some(status);
            }
        }
        if classifier {
            self.app.set_classifier_context(None);
        }
    }

    pub(super) fn on_attachment(&mut self, event: wire::Delivery) -> io::Result<()> {
        match event.take() {
            Event::Status(token, path, status) => {
                if self
                    .attachments
                    .inventory
                    .as_ref()
                    .is_some_and(|j| j.token == token)
                {
                    self.app.set_external_status(&path, status);
                }
            }
            Event::Frame(token, frame) => return self.receive_screen(token, frame),
            Event::Host(token, id, change) => {
                let Some(host) = self
                    .attachments
                    .host
                    .as_mut()
                    .filter(|h| h.server.job.token == token)
                else {
                    return Ok(());
                };
                match change {
                    wire::Change::Join(rollout, size, output) => {
                        // A handshake started before /clear is not an
                        // established screen and cannot follow the reset.
                        if host.id != rollout || host.path.is_none() {
                            return Ok(());
                        }
                        host.peers.insert(
                            id,
                            Peer {
                                screen: size.map(|s| Box::new(screen::Screen::new(s, &self.cwd))),
                                output,
                                receipt: 0,
                                applied: 0,
                                last_edit: 0,
                                notice: None,
                                accepted_at: None,
                                last_status: None,
                            },
                        );
                    }
                    wire::Change::Leave => {
                        host.peers.remove(&id);
                    }
                    wire::Change::Input(input) => {
                        // Borrow one keyboard independently of the owning
                        // Session, which may itself be visiting another chat.
                        let Some(mut peer) = host.peers.remove(&id) else {
                            return Ok(());
                        };
                        if self.apply_input(&mut peer, input)?
                            && let Some(host) = &mut self.attachments.host
                            && host.server.job.token == token
                        {
                            host.peers.insert(id, peer);
                        }
                    }
                }
            }
        }
        self.frame.schedule_frame();
        Ok(())
    }

    /// False closes this keyboard's connection, not the writer or its turn.
    fn apply_input(&mut self, peer: &mut Peer, input: Input) -> io::Result<bool> {
        let Some(screen) = &mut peer.screen else {
            return Ok(false);
        };
        if peer.output.is_closed() {
            return Ok(false);
        }
        let (seen, presses) = match input {
            Input::Shown(id) => {
                // A resize or another keyboard may have overtaken this
                // screen. Never announce a different request on its behalf.
                if self.app.permission().is_some_and(|p| p.request.id == id) {
                    self.permissions.mark_shown(&self.app);
                }
                return Ok(true);
            }
            Input::Notice(notice) => {
                peer.notice = Some((
                    notice.text().into(),
                    Instant::now() + super::commit::TOAST_TTL,
                ));
                return Ok(true);
            }
            Input::Resize(size) => {
                screen.resize(size);
                return Ok(true);
            }
            Input::Act(seen, presses) => (seen, presses),
        };
        peer.receipt = peer.receipt.wrapping_add(1);
        peer.applied = 0;
        peer.last_edit = 0;
        peer.accepted_at = None;
        self.tick_ask_clock();
        if seen != Stamp::current(&self.app, self.clocks.turn_epoch) {
            return Ok(true);
        }
        peer.notice = None;
        self.settle_input_history();
        for press in presses {
            if !seen.same_page(&Stamp::current(&self.app, self.clocks.turn_epoch)) {
                break;
            }
            peer.applied += 1;
            self.note_user_activity();
            let before = self.app.shared_edit_marker();
            let handled = match press {
                Press::Key(key) if key.kind == KeyEventKind::Press => {
                    Some((key, screen.key(&mut self.app, key)))
                }
                Press::Key(_) => continue,
                Press::Paste(text) => {
                    if !screen.pager_open()
                        && (self.app.modal_open() || !original_terminal_page(&self.app))
                    {
                        let local = std::mem::replace(&mut self.app.view, View::Conversation);
                        self.on_paste(&text);
                        self.app.view = local;
                    }
                    None
                }
            };
            // A swallowed paste is no more an edit than a cursor move.
            // Only the press index goes back to the keyboard.
            if self.app.shared_edit_marker() != before {
                peer.last_edit = peer.applied;
            }
            let Some((key, action)) = handled else {
                continue;
            };
            match action {
                Action::OpenAgentCenter | Action::Quit => return Ok(false),
                Action::Toast(text) => {
                    peer.notice = Some((text, Instant::now() + super::commit::TOAST_TTL));
                }
                // Ctrl+O or Ctrl+D then Home may navigate the pager,
                // but q then Enter must never confirm a hidden selection.
                Action::ToggleToolView | Action::ToggleContextDebug if screen.pager_open() => {
                    continue;
                }
                Action::ToggleToolView | Action::ToggleContextDebug => break,
                // Agent navigation changes the chat being displayed. Never
                // make a hidden viewport paint over the host's local overlay.
                Action::LeaveAgentView | Action::ViewAgent(_) if self.app.view.is_overlay() => {
                    self.overlay_resized = true;
                }
                _ => {
                    self.toast_masked_secrets();
                    self.on_action(action)?;
                }
            }
            self.after_key(&key);
        }
        peer.accepted_at = Some(Stamp::current(&self.app, self.clocks.turn_epoch));
        Ok(true)
    }
}

/// The private form stays private underneath a shared tool prompt. Both
/// keys and pastes go to the prompt first (including the amend field).
fn original_terminal_page(app: &App) -> bool {
    app.key_onboarding.is_some()
        || app.secrets_page.is_some()
        || app.mcp_menu.is_some()
        || app.config_review.is_some()
        || app.open_elsewhere.is_some()
        || app.archive_confirm.is_some()
        || app.worktree_page.is_some()
}

fn conversation_key(app: &mut App, key: KeyEvent) -> Action {
    if !app.modal_open() && original_terminal_page(app) {
        return if matches!(key.code, KeyCode::Left | KeyCode::Esc) {
            Action::OpenAgentCenter
        } else {
            Action::None
        };
    }
    if app.modal_open()
        && key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT | KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Enter | KeyCode::Char('1'..='9'))
    {
        return Action::None;
    }
    // Only private forms, session/checkout switches and host overlays
    // need special treatment. Let the ordinary palette run everything
    // else, including its busy checks and the highlighted abbreviation.
    if (key.code == KeyCode::Enter
        || (key.code == KeyCode::Tab && !key.modifiers.contains(KeyModifiers::SHIFT)))
        && !app.modal_open()
        && !app.composer_replaced()
        && let Some(cmd) = app.highlighted_command()
        && matches!(
            cmd.effect,
            CommandEffect::Login
                | CommandEffect::Secrets
                | CommandEffect::Mcp
                | CommandEffect::Archive
                | CommandEffect::Fork
                | CommandEffect::Resume
                | CommandEffect::Worktree
                | CommandEffect::Diff
        )
    {
        app.input.clear();
        app.command_menu = None;
        return Action::Toast(format!("Run /{} in the original terminal", cmd.name));
    }
    app.on_shared_key(key)
}

impl Host {
    fn new(path: &Path, id: &str, tx: wire::Sender) -> Self {
        Self {
            path: Some(path.to_owned()),
            id: id.into(),
            server: wire::serve(tx),
            peers: HashMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_enter_targets_the_highlight_this_keyboard_saw() {
        use alter_zero::ask::{AskQuestion, AskRequest};
        let mut app = App::new();
        app.open_ask(AskRequest {
            id: "gate".into(),
            questions: vec![AskQuestion {
                question: "Next?".into(),
                header: "Step".into(),
                options: Vec::new(),
                multi_select: false,
            }],
        });
        let first = Gate::current(&app);
        app.on_shared_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert!(first != Gate::current(&app));
    }

    #[test]
    fn a_checkbox_changes_the_answer_revision_not_the_page() {
        use alter_zero::ask::{AskOption, AskQuestion, AskRequest};
        let mut app = App::new();
        app.open_ask(AskRequest {
            id: "gate".into(),
            questions: vec![AskQuestion {
                question: "Pick colours?".into(),
                header: "Colours".into(),
                options: ["blue", "green"]
                    .map(|label| AskOption {
                        label: label.into(),
                        description: String::new(),
                        preview: None,
                    })
                    .into(),
                multi_select: true,
            }],
        });
        let initial = Stamp::current(&app, 1);
        app.on_key(key(KeyCode::Enter));
        assert!(app.ask().unwrap().answers[0].selected.contains(&0));
        let checked = Stamp::current(&app, 1);
        assert!(initial.same_page(&checked));
        assert_ne!(initial, checked, "delayed Enter could undo the toggle");
        conversation_key(&mut app, key(KeyCode::Char('1')));
        assert!(app.ask().unwrap().answers[0].selected.is_empty());
        assert_ne!(initial, Stamp::current(&app, 1), "revision went backwards");
    }

    #[test]
    fn a_file_highlight_or_same_index_refresh_retires_the_previous_enter() {
        use alter_zero::file_search::FileMatch;
        let mut app = App::new();
        app.on_paste("@a");
        let matches = |paths: [&str; 2]| {
            paths
                .map(|s| FileMatch {
                    path: s.into(),
                    score: 1,
                })
                .into()
        };
        app.set_file_matches("a", matches(["apple", "apricot"]), false);
        let first = Stamp::current(&app, 1);
        app.on_key(key(KeyCode::Down));
        let second = Stamp::current(&app, 1);
        app.set_file_matches("a", matches(["apple", "avocado"]), false);
        let refreshed = Stamp::current(&app, 1);
        assert!(first.same_page(&second) && second.same_page(&refreshed));
        conversation_key(&mut app, key(KeyCode::Enter));
        assert_eq!(app.input.text(), "avocado ");
        assert_ne!(first, second);
        assert_ne!(second, refreshed);
        assert!(
            !serde_json::to_string(&refreshed)
                .unwrap()
                .contains("avocado")
        );
    }

    #[test]
    fn a_skill_highlight_retires_the_previous_tab() {
        use alter_zero::skills::SkillMetadata;
        let mut app = App::new();
        app.set_skills(
            ["apple", "apricot"]
                .map(|name| SkillMetadata {
                    name: name.into(),
                    description: String::new(),
                    dir: PathBuf::from(name),
                    path: PathBuf::from(name).join("SKILL.md"),
                    plugin: None,
                })
                .into(),
        );
        app.on_key(key(KeyCode::Char('$')));
        let first = Stamp::current(&app, 1);
        app.on_key(key(KeyCode::Down));
        let second = Stamp::current(&app, 1);
        assert!(first.same_page(&second));
        conversation_key(&mut app, key(KeyCode::Tab));
        assert_eq!(app.input.text(), "$apricot ");
        assert_ne!(first, second);
    }

    fn skills_menu() -> App {
        use alter_zero::skills::SkillMetadata;
        let mut app = App::new();
        let skills = [
            ("first", "other"),
            ("apple:sync", "Zip"),
            ("pear:sync", "Zip"),
        ]
        .map(|(name, description)| SkillMetadata {
            name: name.into(),
            description: description.into(),
            dir: PathBuf::from(name),
            path: PathBuf::from(name).join("SKILL.md"),
            plugin: None,
        });
        app.open_skills_menu(skills.into(), Default::default(), true, Vec::new());
        app
    }

    #[test]
    fn a_skill_refresh_cannot_redirect_space_at_the_same_filtered_index() {
        let mut app = skills_menu();
        conversation_key(&mut app, key(KeyCode::Char('z')));
        assert_eq!(app.highlighted_skill().unwrap().name, "apple:sync");
        let before = Stamp::current(&app, 1);
        // A sibling disabled the first matching plugin. The row index,
        // search and first unfiltered skill are all unchanged.
        app.skills_menu.as_mut().unwrap().skills.remove(1);
        let after = Stamp::current(&app, 1);
        assert_eq!(
            conversation_key(&mut app, key(KeyCode::Char(' '))),
            Action::SkillToggled {
                name: "pear:sync".into(),
                enabled: false,
            }
        );
        assert!(before.same_page(&after));
        assert_ne!(before, after, "late Space would disable pear instead");
    }

    #[test]
    fn a_late_skill_toggle_cannot_undo_another_keyboards_choice() {
        let mut app = skills_menu();
        let enabled = Stamp::current(&app, 1);
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            Action::SkillToggled {
                name: "first".into(),
                enabled: false,
            }
        );
        let disabled = Stamp::current(&app, 1);
        assert!(enabled.same_page(&disabled));
        assert_ne!(enabled, disabled, "late Enter would re-enable the skill");
    }

    #[test]
    fn either_keyboard_can_change_permissions_but_not_from_a_stale_mode() {
        use alter_zero::permission::PermissionMode;
        for settings in [false, true] {
            let mut app = App::new();
            app.set_permission_mode(Some(PermissionMode::Edit));
            let change = if settings {
                app.open_settings();
                app.settings_picker.as_mut().unwrap().query = "permission mode".into();
                KeyCode::Enter
            } else {
                KeyCode::BackTab
            };
            let edit = Stamp::current(&app, 1);
            assert_eq!(
                conversation_key(&mut app, key(change)),
                Action::SetPermissionMode(PermissionMode::Auto)
            );
            let auto = Stamp::current(&app, 1);
            assert_ne!(
                edit, auto,
                "another edit → auto could instead enable master"
            );
            assert_eq!(
                app.on_key(key(change)),
                Action::SetPermissionMode(PermissionMode::Master)
            );
            assert_ne!(auto, Stamp::current(&app, 1));
        }
    }

    #[test]
    fn a_submit_targets_the_draft_and_mode_the_keyboard_saw() {
        let mut app = App::new();
        app.on_paste("Review the patch");
        let seen = Stamp::current(&app, 1);
        app.on_paste(" and summarize it");
        let edited = Stamp::current(&app, 1);
        assert_ne!(seen, edited, "late Enter submitted a different draft");
        assert!(seen.same_page(&edited), "one keyboard can type then submit");
        app.input.set_text("Review the match");
        assert_ne!(seen, Stamp::current(&app, 1), "same length, new draft");
        app.input.move_left();
        let moved = Stamp::current(&app, 1);
        app.input.move_right();
        assert_ne!(moved, Stamp::current(&app, 1), "paste destination moved");
        let message = Stamp::current(&app, 1);
        app.shell_mode = true;
        let shell = Stamp::current(&app, 1);
        assert_ne!(message, shell, "chat Enter became shell Enter");
        assert!(message.same_page(&shell));
        assert!(!serde_json::to_string(&shell).unwrap().contains("Review"));
    }

    #[test]
    fn exiting_search_then_editing_cannot_reuse_a_preview_stamp() {
        let mut app = App::new();
        app.input_history.record("apple");
        let before = Stamp::current(&app, 1);
        app.on_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
        assert!(!before.same_page(&Stamp::current(&app, 1)));
        app.on_key(key(KeyCode::Char('a')));
        app.on_key(key(KeyCode::Enter));
        let first = Stamp::current(&app, 1);
        app.on_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
        app.on_key(key(KeyCode::Char('a')));
        app.on_key(key(KeyCode::Esc));
        app.input.set_text("berry");
        assert_ne!(first, Stamp::current(&app, 1));
    }

    #[test]
    fn settling_a_turn_retires_its_input_even_before_the_next_prompt() {
        let mut clocks = crate::tui::StatusClocks::started_now();
        clocks.start_turn();
        let active = clocks.turn_epoch;
        clocks.end_turn();
        assert_ne!(clocks.turn_epoch, active);
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn command(app: &mut App, name: &str, confirm: KeyCode) -> Action {
        for c in format!("/{name}").chars() {
            conversation_key(app, key(KeyCode::Char(c)));
        }
        conversation_key(app, key(confirm))
    }

    #[test]
    fn a_shared_clear_runs_the_real_reset_even_during_a_turn() {
        for confirm in [KeyCode::Enter, KeyCode::Tab] {
            let mut app = App::new();
            app.record_user_message("old turn");
            app.begin_stream();
            assert_eq!(command(&mut app, "cl", confirm), Action::Clear);
            assert!(app.history.is_empty());
            assert!(!app.turn_active());
            assert!(app.input.is_empty());
            assert!(app.command_menu.is_none());
        }
    }

    #[test]
    fn an_idle_clear_fences_keys_already_in_flight() {
        let mut app = App::new();
        app.record_user_message("old turn");
        let before = Stamp::current(&app, 0);
        for c in "/clear".chars() {
            app.on_key(key(KeyCode::Char(c)));
        }
        assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Clear);
        assert!(!before.same_page(&Stamp::current(&app, 0)));
    }

    #[test]
    fn enter_cannot_clear_instead_of_the_command_another_keyboard_saw() {
        let mut app = App::new();
        for c in "/co".chars() {
            app.on_key(key(KeyCode::Char(c)));
        }
        let copy = Stamp::current(&app, 0);
        app.on_key(key(KeyCode::Backspace));
        let clear = Stamp::current(&app, 0);
        assert_ne!(copy, clear);
        assert!(
            copy.same_page(&clear),
            "one keyboard can still type a command in a burst"
        );
    }

    #[test]
    fn closing_a_page_cannot_send_a_late_choice_to_the_composer() {
        let mut app = App::new();
        app.open_theme_picker();
        let page = Stamp::current(&app, 0);
        app.on_key(key(KeyCode::Esc));
        assert!(!page.same_page(&Stamp::current(&app, 0)));
    }

    #[test]
    fn shared_chat_commands_dispatch_just_like_the_local_palette() {
        for cmd in alter_zero::app::COMMANDS {
            if matches!(
                cmd.name.as_ref(),
                "login" | "secrets" | "mcp" | "archive" | "fork" | "resume" | "worktree" | "diff"
            ) {
                continue;
            }
            for confirm in [KeyCode::Enter, KeyCode::Tab] {
                let mut local = App::new();
                let mut shared = App::new();
                for app in [&mut local, &mut shared] {
                    app.record_user_message("example");
                }
                for c in format!("/{}", cmd.name).chars() {
                    local.on_key(key(KeyCode::Char(c)));
                }
                let expected = local.on_key(key(confirm));
                let actual = command(&mut shared, &cmd.name, confirm);
                assert_eq!(actual, expected, "/{} with {confirm:?}", cmd.name);
                assert!(shared.input.is_empty());
                assert!(shared.command_menu.is_none());
            }
        }
    }

    #[test]
    fn original_terminal_commands_are_consumed_with_an_actionable_hint() {
        for name in [
            "login", "secrets", "mcp", "archive", "fork", "resume", "worktree", "diff",
        ] {
            let mut app = App::new();
            app.record_user_message("keep me");
            assert_eq!(
                command(&mut app, name, KeyCode::Tab),
                Action::Toast(format!("Run /{name} in the original terminal"))
            );
            assert!(app.input.is_empty());
            assert!(app.command_menu.is_none());
            assert!(!app.composer_replaced());
            assert_eq!(app.history.len(), 1);
        }
    }

    #[test]
    fn either_keyboard_can_navigate_a_shared_page_and_escape_closes_it() {
        let mut app = App::new();
        app.open_theme_picker();
        let theme = app.highlighted_theme();
        conversation_key(&mut app, key(KeyCode::Down));
        assert_ne!(theme, app.highlighted_theme());
        assert_eq!(
            conversation_key(&mut app, key(KeyCode::Esc)),
            Action::CloseThemePicker
        );
        assert!(!app.composer_replaced());
    }

    #[test]
    fn a_shared_menu_fences_a_late_enter_but_not_the_same_keyboards_move() {
        let mut app = App::new();
        app.open_settings();
        let first = Stamp::current(&app, 0);
        conversation_key(&mut app, key(KeyCode::Down));
        let second = Stamp::current(&app, 0);
        assert_ne!(first, second);
        assert!(first.same_page(&second));
        app.close_settings();
        app.open_theme_picker();
        assert!(!first.same_page(&Stamp::current(&app, 0)));
        let unfiltered = Stamp::current(&app, 0);
        conversation_key(&mut app, key(KeyCode::Char('d')));
        assert_ne!(unfiltered, Stamp::current(&app, 0));
    }

    #[test]
    fn a_burst_cannot_follow_a_hook_down_to_its_trust_action() {
        use alter_zero::app::HooksLevel;
        let mut app = App::new();
        app.open_hooks_menu(Default::default(), None, true);
        app.hooks_menu.as_mut().unwrap().level = HooksLevel::Hooks {
            event: 0,
            matcher: None,
            selected: 0,
        };
        let list = Stamp::current(&app, 0);
        app.hooks_menu.as_mut().unwrap().level = HooksLevel::Detail {
            event: 0,
            matcher: None,
            hook: 0,
        };
        assert!(!list.same_page(&Stamp::current(&app, 0)));
    }

    #[test]
    fn a_plugin_toggle_cannot_reverse_a_change_from_another_chat() {
        use alter_zero::plugins::{PluginLayout, PluginStore, build_catalog};
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(PluginLayout::under(dir.path()), None);
        std::fs::write(
            store.layout.registry_file(),
            r#"{"plugins":{"pear@demo":{}}}"#,
        )
        .unwrap();
        for detail in [false, true] {
            let mut app = App::new();
            let mut catalog = build_catalog(&store, "test", &[]);
            app.open_plugins_menu(true, catalog.clone());
            if detail {
                app.on_key(key(KeyCode::Enter));
            }
            let enabled = Stamp::current(&app, 1);
            catalog.plugins[0].installed.as_mut().unwrap().enabled = false;
            app.refresh_plugin_catalog(catalog);
            assert_ne!(enabled, Stamp::current(&app, 1), "detail: {detail}");
        }
    }

    #[test]
    fn a_joined_toggle_cannot_follow_a_replacement_with_the_same_name_and_state() {
        use alter_zero::plugins::{PluginLayout, PluginStore, build_catalog};
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(PluginLayout::under(dir.path()), None);
        let catalog = |digest: &str| {
            store
                .record(|registry| {
                    registry
                        .plugins
                        .entry("pear@demo".into())
                        .or_default()
                        .digest = Some(digest.into());
                })
                .unwrap();
            build_catalog(&store, "test", &[])
        };
        for detail in [false, true] {
            let mut app = App::new();
            app.open_plugins_menu(true, catalog("old"));
            if detail {
                app.on_key(key(KeyCode::Enter));
            }
            let before = Stamp::current(&app, 1);
            app.refresh_plugin_catalog(catalog("old"));
            assert_eq!(before, Stamp::current(&app, 1));
            app.refresh_plugin_catalog(catalog("replacement"));
            assert_ne!(before, Stamp::current(&app, 1), "detail: {detail}");
        }
    }

    #[test]
    fn a_joined_digit_cannot_pick_a_different_plugin_action_after_refresh() {
        use alter_zero::plugins::{PluginLayout, PluginStore, build_catalog};
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(PluginLayout::under(dir.path()), None);
        std::fs::write(
            store.layout.registry_file(),
            r#"{"plugins":{"pear@demo":{}}}"#,
        )
        .unwrap();
        let mut app = App::new();
        let mut catalog = build_catalog(&store, "test", &[]);
        app.open_plugins_menu(true, catalog.clone());
        app.on_key(key(KeyCode::Enter));
        let before = Stamp::current(&app, 1);
        // The highlight stays on Disable, but 2 now means Update, not Uninstall.
        catalog.plugins[0].unavailable = None;
        app.refresh_plugin_catalog(catalog);
        let after = Stamp::current(&app, 1);
        assert!(before.same_page(&after));
        assert_ne!(before, after);
    }

    #[test]
    fn a_provider_refresh_cannot_redirect_a_selection_at_the_same_index() {
        let mut app = App::new();
        app.open_model_picker("");
        let set = |app: &mut App, provider: &str| {
            app.set_models(vec![alter_zero::llm::ModelEntry {
                provider: provider.into(),
                id: "example".into(),
                display_name: "Example".into(),
                reasoning: None,
                vision: None,
                context: None,
                service_tiers: vec![],
            }]);
        };
        set(&mut app, "first");
        let before = Stamp::current(&app, 0);
        set(&mut app, "second");
        assert_ne!(before, Stamp::current(&app, 0));
    }

    #[test]
    fn a_permission_over_a_private_form_still_protects_the_paste_destination() {
        use alter_zero::permission::{PermissionKind, PermissionRequest};
        let mut app = App::new();
        app.open_secrets_page();
        app.open_permission(PermissionRequest {
            id: "gate".into(),
            kind: PermissionKind::Write,
            target: "example".into(),
            body: String::new(),
            detail: None,
            agent: None,
            agent_id: None,
            check_failure: None,
        });
        assert!(original_terminal_page(&app));
        conversation_key(&mut app, key(KeyCode::Tab));
        assert!(app.permission().unwrap().amend);
        assert!(original_terminal_page(&app));
    }

    #[test]
    fn shared_keys_never_reach_a_host_setup_page() {
        let mut app = App::new();
        app.open_secrets_page();
        conversation_key(&mut app, key(KeyCode::Char('a')));
        assert!(app.secrets_page.as_ref().unwrap().form.is_none());
        app.close_secrets_page();
        app.open_archive_confirm();
        let selected = app.archive_confirm.as_ref().unwrap().selected;
        conversation_key(&mut app, key(KeyCode::Down));
        assert_eq!(selected, app.archive_confirm.as_ref().unwrap().selected);
    }
}
