//! Local live attachments to the lock holder (`docs/agents/agent-center.md`).

mod socket;
mod viewer;
mod wire;

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use alter_zero::app::{Action, App, ChatStatus, View};
use alter_zero::ui;
use ratatui::crossterm::event::KeyCode;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
pub(super) use viewer::offered;
pub(super) use wire::Delivery;

use super::Session;
use super::turn::TurnInput;
use wire::{Event, Job};

/// A connection may only act on the grant it actually saw. Even a return
/// to the same controller retires every command from its previous grant.
#[derive(Default)]
struct Lease {
    controller: Option<u64>,
    epoch: u64,
}

impl Lease {
    fn authorizes(&self, peer: u64, epoch: u64) -> bool {
        self.controller == Some(peer) && self.epoch == epoch
    }

    fn transfer(&mut self, peer: u64, epoch: u64) -> bool {
        if self.epoch != epoch {
            return false;
        }
        self.controller = (self.controller != Some(peer)).then_some(peer);
        self.epoch = self.epoch.wrapping_add(1);
        true
    }

    fn depart(&mut self, peer: u64) {
        if self.controller == Some(peer) {
            self.transfer(peer, self.epoch);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Size {
    width: u16,
    height: u16,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Gate {
    Permission {
        id: String,
        row: usize,
    },
    Ask {
        id: String,
        tab: usize,
        row: usize,
        editing: bool,
    },
}

impl Gate {
    fn current(app: &App) -> Option<Self> {
        if let Some(prompt) = app.ask() {
            return Some(Self::Ask {
                id: prompt.request.id.clone(),
                tab: prompt.tab,
                row: prompt.row,
                editing: prompt.editing(),
            });
        }
        app.permission().map(|p| Self::Permission {
            id: p.request.id.clone(),
            row: p.selected,
        })
    }

    /// A burst of navigation may advance the highlight, but never carry
    /// an unseen choice into another question, editor or permission.
    fn page(&self) -> (&str, Option<(usize, bool)>) {
        match self {
            Self::Permission { id, .. } => (id, None),
            Self::Ask {
                id, tab, editing, ..
            } => (id, Some((*tab, *editing))),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    epoch: u64,
    turn: u64,
    gate: Option<Gate>,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
struct Snapshot {
    status: ChatStatus,
    controlling: bool,
    stamp: Stamp,
    lines: Vec<String>,
    /// Every non-resize command is acknowledged in order. Coalescing
    /// output must never lose the last send's receipt.
    receipt: u64,
    refused: bool,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
enum Update {
    Status(ChatStatus),
    Mirror(Snapshot),
}

#[derive(Serialize, Deserialize)]
enum Input {
    Resize(Size),
    Toggle(u64),
    Act(Stamp, Command),
}

/// This is deliberately not KeyEvent or Action. A peer cannot dispatch a
/// local slash command, shell, rewind, file operation or arbitrary key.
#[derive(Serialize, Deserialize)]
enum Command {
    Message(String),
    Answer(String),
    Interrupt,
    Up,
    Down,
    Next,
    Previous,
    Enter,
    Choose(char),
}

struct Peer {
    size: Option<Size>,
    output: watch::Sender<Option<Arc<Update>>>,
    receipt: u64,
    refused: bool,
}

struct Host {
    path: PathBuf,
    id: String,
    server: Job,
    lease: Lease,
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
    pub(super) fn has_viewers(&self) -> bool {
        self.host
            .as_ref()
            .is_some_and(|host| host.peers.values().any(|p| p.size.is_some()))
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
        self.app.set_controlled_elsewhere(false);
        if let Some(path) = path {
            self.attachments.host = Some(Host::new(path, id, self.session_read_tx.clone()));
        }
    }

    /// Use the existing draw scheduler. A parked or covered chat normally
    /// has no animation chain, but a viewer still sees its elapsed clock.
    /// Never book a tick for inventory subscriptions, gates or idle chats.
    pub(super) fn publish_attachments(&mut self) {
        if (self.term.parked() || self.app.view.is_overlay()) && self.attachments.has_viewers() {
            if self.term.parked() {
                self.update_status_times();
            }
            if self.app.chat_status() == ChatStatus::Working {
                self.frame.schedule_frame_in(Duration::from_secs(1));
            }
        }
        let Some(host) = &mut self.attachments.host else {
            return;
        };
        if host.peers.is_empty() {
            return;
        }
        let status = self.app.chat_status();
        for (&id, peer) in &host.peers {
            let update = match peer.size {
                None => Update::Status(status),
                Some(size) => Update::Mirror(Snapshot {
                    status,
                    controlling: host.lease.controller == Some(id),
                    stamp: Stamp {
                        epoch: host.lease.epoch,
                        turn: self.clocks.turn_epoch,
                        gate: Gate::current(&self.app),
                    },
                    lines: ui::mirror_lines(
                        &self.app,
                        size.width.clamp(1, 320),
                        size.height.clamp(1, 160),
                    ),
                    receipt: peer.receipt,
                    refused: peer.refused,
                }),
            };
            peer.output.send_if_modified(|slot| {
                if slot.as_deref() == Some(&update) {
                    return false;
                }
                *slot = Some(Arc::new(update));
                true
            });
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
            Event::Frame(token, frame) => {
                if let Some(viewer) = self
                    .attachments
                    .viewer
                    .as_mut()
                    .filter(|v| v.job.token == token)
                {
                    if let Some(frame) = frame {
                        viewer.update(frame);
                    } else {
                        self.attachments.viewer = None;
                    }
                }
            }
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
                    wire::Change::Join(peer) => {
                        host.peers.insert(id, peer);
                    }
                    wire::Change::Leave => {
                        host.peers.remove(&id);
                        host.lease.depart(id);
                        self.app
                            .set_controlled_elsewhere(host.lease.controller.is_some());
                    }
                    wire::Change::Input(input) => self.apply_input(id, input)?,
                }
            }
        }
        self.frame.schedule_frame();
        Ok(())
    }

    fn apply_input(&mut self, id: u64, input: Input) -> io::Result<()> {
        let Some(host) = &mut self.attachments.host else {
            return Ok(());
        };
        let Some(peer) = host
            .peers
            .get_mut(&id)
            .filter(|p| p.size.is_some() && !p.output.is_closed())
        else {
            return Ok(());
        };
        if !matches!(input, Input::Resize(_)) {
            peer.receipt = peer.receipt.wrapping_add(1);
            peer.refused = true;
        }
        match input {
            Input::Resize(size) => peer.size = Some(size),
            Input::Toggle(epoch) => {
                if (host.lease.controller == Some(id) || available(&self.app))
                    && host.lease.transfer(id, epoch)
                {
                    self.app
                        .set_controlled_elsewhere(host.lease.controller.is_some());
                    peer.refused = false;
                }
            }
            Input::Act(stamp, command) => {
                if !host.lease.authorizes(id, stamp.epoch) || !can_act(&self.app) {
                    return Ok(());
                }
                self.tick_ask_clock();
                if stamp.turn != self.clocks.turn_epoch || stamp.gate != Gate::current(&self.app) {
                    return Ok(());
                }
                let Some(action) = command.apply(&mut self.app) else {
                    return Ok(());
                };
                self.note_user_activity();
                self.toast_masked_secrets();
                if let Action::Submit(text) = action {
                    self.start_turn(TurnInput {
                        texts: vec![text],
                        images: vec![],
                    });
                } else {
                    self.on_action(action)?;
                }
                if let Some(peer) = self
                    .attachments
                    .host
                    .as_mut()
                    .and_then(|h| h.peers.get_mut(&id))
                {
                    peer.refused = false;
                }
            }
        }
        Ok(())
    }
}

/// Don't take over an edit of a private answer or a local setup, restore
/// or confirmation page. A host can always reclaim, regardless of page.
fn available(app: &App) -> bool {
    // A grant can start in the middle of an unfilled question, but must
    // not let another controller submit somebody else's unfinished answer.
    can_act(app)
        && !app.ask().is_some_and(|p| {
            p.answers
                .iter()
                .any(|a| a.answered() || !a.other.is_empty() || !a.notes.is_empty())
        })
}

fn can_act(app: &App) -> bool {
    matches!(app.view, View::Conversation | View::AgentCenter)
        && !app.composer_replaced()
        && app.history_search.is_none()
        && !app.permission().is_some_and(|p| p.amend)
        && !app.ask().is_some_and(|p| {
            p.input_mode == alter_zero::app::AskInput::Notes
                || (p.editing() && !app.input.is_empty())
        })
}

impl Command {
    fn apply(self, app: &mut App) -> Option<Action> {
        let code = match self {
            Self::Message(text) => return app.attached_message(text),
            Self::Answer(text) => return app.attached_answer(text),
            Self::Interrupt => {
                return (app.turn_active() && !app.modal_open()).then_some(Action::Interrupt);
            }
            Self::Up => KeyCode::Up,
            Self::Down => KeyCode::Down,
            Self::Next => KeyCode::Tab,
            Self::Previous => KeyCode::BackTab,
            Self::Enter => KeyCode::Enter,
            Self::Choose(c) => KeyCode::Char(c),
        };
        app.attached_gate_key(code)
    }
}

impl Host {
    fn new(path: &Path, id: &str, tx: wire::Sender) -> Self {
        Self {
            path: path.to_owned(),
            id: id.into(),
            server: wire::serve(path, id, tx),
            lease: Lease::default(),
            peers: HashMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_never_takes_over_unsubmitted_answers_or_local_pages() {
        use alter_zero::ask::{AskQuestion, AskRequest};
        use ratatui::crossterm::event::{KeyEvent, KeyModifiers};
        let mut app = App::new();
        assert!(available(&app));
        app.open_theme_picker();
        assert!(!available(&app));
        app.close_theme_picker();
        let q = AskQuestion {
            question: "Coffee?".into(),
            header: "Coffee".into(),
            options: Vec::new(),
            multi_select: false,
        };
        app.open_ask(AskRequest {
            id: "q".into(),
            questions: vec![q.clone(), q],
        });
        let mut press = |code| app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        press(KeyCode::Char('1'));
        press(KeyCode::Char('s'));
        press(KeyCode::Enter);
        assert_eq!(app.ask().unwrap().tab, 1);
        assert!(!available(&app), "private answer on an earlier tab");
    }

    #[test]
    fn an_enter_targets_the_highlight_the_controller_saw() {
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
        app.set_controlled_elsewhere(true);
        let first = Gate::current(&app);
        app.attached_gate_key(KeyCode::Down);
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
    fn delayed_transfers_and_retired_controllers_cannot_act_on_the_next_grant() {
        let mut lease = Lease::default();
        assert!(!lease.authorizes(4, 0));
        assert!(lease.transfer(4, 0));
        assert!(lease.authorizes(4, 1));
        assert!(!lease.transfer(5, 0));
        assert!(!lease.authorizes(5, 1));
        assert!(lease.transfer(5, 1));
        lease.depart(4);
        assert!(lease.authorizes(5, 2));
        assert!(lease.transfer(4, 2));
        assert!(!lease.authorizes(4, 1));
        lease.depart(4);
        assert_eq!(lease.controller, None);
        assert!(!lease.transfer(5, 3));
    }
}
