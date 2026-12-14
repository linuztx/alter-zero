//! Local live attachments to the lock holder (`docs/agents/agent-center.md`).

mod screen;
mod socket;
mod viewer;
mod wire;

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    turn: u64,
    gate: Option<Gate>,
    agent: Option<String>,
}

impl Stamp {
    fn current(app: &App, turn: u64) -> Self {
        Self {
            turn,
            gate: Gate::current(app),
            agent: app.agent_view.clone(),
        }
    }

    fn same_page(&self, other: &Self) -> bool {
        self.turn == other.turn
            && self.agent == other.agent
            && self.gate.as_ref().map(Gate::page) == other.gate.as_ref().map(Gate::page)
    }
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    stamp: Stamp,
    receipt: u64,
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
    Act(Stamp, Vec<Press>),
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
    // The exact highlight after this keyboard's most recent action, not
    // the state after any intervening key from a different terminal.
    accepted_at: Option<Stamp>,
    last_status: Option<ChatStatus>,
}

struct Host {
    path: PathBuf,
    id: String,
    server: Job,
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

    pub(super) fn has_viewers(&self) -> bool {
        self.host
            .as_ref()
            .is_some_and(|host| host.peers.values().any(|p| p.screen.is_some()))
    }
}

impl Session<'_> {
    /// Run after recorder sync, including for a parked session. Bind only
    /// on a change of writer, and remember a failed bind until then too.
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
        if self
            .attachments
            .host
            .as_ref()
            .map(|h| (h.path.as_path(), h.id.as_str()))
            == path.map(|p| (p, id))
        {
            return;
        }
        self.attachments.host = None;
        if let Some(path) = path {
            self.attachments.host = Some(Host::new(path, id, self.session_read_tx.clone()));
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
        let status = self.app.chat_status();
        for peer in host.peers.values_mut() {
            let Ok(slot) = peer.output.try_reserve() else {
                if !peer.output.is_closed() {
                    self.frame.schedule_frame_in(Duration::from_millis(16));
                }
                continue;
            };
            if let Some(screen) = &mut peer.screen {
                let stamp = Stamp::current(&self.app, self.clocks.turn_epoch);
                let (paint, next) = screen.paint(&mut self.app, &self.secrets);
                if let Some(delay) = next {
                    self.frame.schedule_frame_in(delay);
                }
                slot.send(Update::Screen(Box::new(Snapshot {
                    accepted: peer.accepted_at.as_ref() == Some(&stamp),
                    stamp,
                    receipt: peer.receipt,
                    paint,
                })));
            } else if peer.last_status != Some(status) {
                slot.send(Update::Status(status));
                peer.last_status = Some(status);
            }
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
                    .filter(|h| h.server.token == token)
                else {
                    return Ok(());
                };
                match change {
                    wire::Change::Join(size, output) => {
                        host.peers.insert(
                            id,
                            Peer {
                                screen: size.map(|s| Box::new(screen::Screen::new(s))),
                                output,
                                receipt: 0,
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
                            && host.server.token == token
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
            Input::Resize(size) => {
                screen.resize(size);
                return Ok(true);
            }
            Input::Act(seen, presses) => (seen, presses),
        };
        peer.receipt = peer.receipt.wrapping_add(1);
        peer.accepted_at = None;
        self.tick_ask_clock();
        if seen != Stamp::current(&self.app, self.clocks.turn_epoch) {
            return Ok(true);
        }
        self.settle_input_history();
        for press in presses {
            if !seen.same_page(&Stamp::current(&self.app, self.clocks.turn_epoch)) {
                break;
            }
            self.note_user_activity();
            let key = match press {
                Press::Key(key) if key.kind == KeyEventKind::Press => key,
                Press::Key(_) => continue,
                Press::Paste(text) => {
                    if !screen.transcript_open() && !self.app.composer_replaced() {
                        let local = std::mem::replace(&mut self.app.view, View::Conversation);
                        self.on_paste(&text);
                        self.app.view = local;
                    }
                    continue;
                }
            };
            let action = screen.key(&mut self.app, key);
            match action {
                Action::OpenAgentCenter | Action::Quit => return Ok(false),
                Action::ToggleToolView => continue,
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

/// Run only conversation commands here. In particular a visitor cannot
/// close, clear, change checkout or replace the writer's session, nor open
/// a credential form or dispatch a shortcut into one.
fn conversation_key(app: &mut App, key: KeyEvent) -> Action {
    if app.composer_replaced() && !app.modal_open() {
        return if matches!(key.code, KeyCode::Left | KeyCode::Esc) {
            Action::OpenAgentCenter
        } else {
            Action::None
        };
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('d') {
        return Action::None;
    }
    if app.modal_open()
        && key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT | KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Enter | KeyCode::Char('1'..='9'))
    {
        return Action::None;
    }
    if matches!(key.code, KeyCode::Enter | KeyCode::Tab)
        && let Some(cmd) = app.highlighted_command()
        && !matches!(
            cmd.effect,
            CommandEffect::Agents
                | CommandEffect::Quit
                | CommandEffect::Init
                | CommandEffect::Compact
                | CommandEffect::ServiceTier(_)
                | CommandEffect::Copy
        )
    {
        return Action::None;
    }
    app.on_shared_key(key)
}

impl Host {
    fn new(path: &Path, id: &str, tx: wire::Sender) -> Self {
        Self {
            path: path.to_owned(),
            id: id.into(),
            server: wire::serve(path, id, tx),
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
    fn settling_a_turn_retires_its_input_even_before_the_next_prompt() {
        let mut clocks = crate::tui::StatusClocks::started_now();
        clocks.start_turn();
        let active = clocks.turn_epoch;
        clocks.end_turn();
        assert_ne!(clocks.turn_epoch, active);
    }

    #[test]
    fn shared_keys_never_reach_a_host_setup_page() {
        let mut app = App::new();
        app.open_theme_picker();
        let theme = app.highlighted_theme();
        conversation_key(&mut app, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(theme, app.highlighted_theme());
    }
}
