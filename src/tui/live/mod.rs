//! One live owner per interactive chat. Its normal event loop processes all
//! keyboards. Each terminal alone decides which owner to display, including
//! when its own chat is being operated from another terminal.
//! See docs/sessions/command-center.md and docs/architecture/design.md.

mod endpoint;
mod transport;

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::Arc;
use std::time::Duration;

use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout_at};

use alter_zero::app::{Action, App, ToastKind};
use alter_zero::command_center::{CenterAction, CommandCenter, LiveSession};
use alter_zero::images::{FontSize, registry::with_terminal};
use alter_zero::term::SharedFrame;
use alter_zero::ui;

use super::actions::Flow;
use super::{Session, config};
pub(super) use transport::Notice;
use transport::{Host, Outbox, Screen, Size, Task};

/// The state of an interactive terminal. Its incoming peers and its own
/// outgoing attachment are deliberately independent, including in a cycle.
pub(super) struct Live {
    host: Host,
    peers: HashMap<u64, Peer>,
    round: u64,
    picker: Option<Picker>,
    attached: Option<Attached>,
    /// Keys behind a pending discovery, switch, or routing decision.
    /// They belong to this display, never a hidden session.
    typeahead: VecDeque<Event>,
}

/// One viewer of this process's chat. Never share the inline or transcript
/// caches across sizes, even with the terminal where the session started.
struct Peer {
    size: Size,
    font: Option<FontSize>,
    outbox: Outbox,
    opens: u64,
    decisions: u64,
    view: ui::MirrorView,
}

struct Picker {
    center: CommandCenter,
    round: u64,
    scan: Task,
    finding: bool,
    pending: Option<Connection>,
}

struct Connection {
    round: u64,
    keys: mpsc::Sender<Event>,
}

struct Attached {
    link: Connection,
    screen: Box<Screen>,
    /// Left, Enter or Tab can change which process should receive the next
    /// key. Keep typeahead until the owner tells us which one.
    decision_deadline: Option<Instant>,
    /// An explicit F6 has already handled any open request still in flight.
    opened_locally: bool,
}

fn needs_owner_ack(event: &Event) -> bool {
    // Keep at most one large paste in flight per attachment.
    matches!(event, Event::Paste(_))
        || matches!(event, Event::Key(key) if matches!(key.code, KeyCode::Enter | KeyCode::Tab)
        || (key.code == KeyCode::Left && key.modifiers.is_empty()))
}

fn forward(attached: &mut Attached, event: Event) -> bool {
    attached.decision_deadline =
        needs_owner_ack(&event).then(|| Instant::now() + Duration::from_secs(10));
    attached.link.keys.try_send(event).is_ok()
}

impl Live {
    pub(super) fn displays(&self) -> impl Iterator<Item = (Rect, Option<FontSize>)> + '_ {
        self.peers
            .values()
            .map(|peer| (peer.size.area(), peer.font))
    }

    fn home(&self, app: &App) -> LiveSession {
        LiveSession::from_app(app, &self.host.id, std::process::id())
    }

    fn next_round(&mut self) -> u64 {
        self.round = self.round.wrapping_add(1);
        self.round
    }

    /// Leave later keys in the terminal's own queue once we have a
    /// paste or a burst waiting for a routing decision. Unbounded input
    /// must neither exhaust this terminal nor disconnect the other one.
    pub(super) fn reading_input(&self) -> bool {
        self.typeahead.len() < 256 && !matches!(self.typeahead.back(), Some(Event::Paste(_)))
    }

    /// Only backpressure a long burst of raw keystrokes. The normal path,
    /// including a bracketed paste, does not clone a sender or await a permit.
    pub(super) fn full_keyboard(&self) -> Option<mpsc::Sender<Event>> {
        let link = &self.attached.as_ref()?.link;
        (self.picker.is_none() && link.keys.capacity() == 0).then(|| link.keys.clone())
    }

    fn covered(&self) -> bool {
        self.picker.is_some() || self.attached.is_some()
    }
}

/// Keep the live channel in the loop's fair set of worker sources. A disabled
/// listener has no receiver and contributes no wakeups.
pub(super) async fn next(live: &mut Option<Box<Live>>) -> Option<Notice> {
    let Some(live) = live else {
        return std::future::pending().await;
    };
    if let Some(a) = &live.attached
        && let Some(deadline) = a.decision_deadline
    {
        // Even if the owner's event loop is stuck, never hold input forever.
        return timeout_at(deadline, live.host.events.recv())
            .await
            .unwrap_or(Some(Notice::Ended(a.link.round)));
    }
    live.host.events.recv().await
}

/// Reserve one row for the live identity. On a tiny screen the chat gets
/// every row. Never send a zero-area resize to an owner.
fn chat_area(screen: Rect) -> Rect {
    let top = u16::from(screen.height >= 6);
    Rect::new(0, top, screen.width, screen.height - top)
}

fn requested_size(screen: Rect) -> Size {
    let area = chat_area(screen);
    Size(area.width.max(1), area.height.max(1))
}

impl Session<'_> {
    /// Registration is optional. An unavailable runtime directory or local
    /// transport must never keep the terminal from starting.
    pub(super) fn start_live_sessions(&mut self) {
        if config::env_flag("ALTER_ZERO_LIVE_SESSIONS")
            && let Some(root) = self.recorder.root()
            && let Ok(host) = Host::start(root)
        {
            self.live = Some(Box::new(Live {
                host,
                peers: HashMap::new(),
                round: 0,
                picker: None,
                attached: None,
                typeahead: VecDeque::new(),
            }));
            self.app.set_command_center_available(true);
        }
    }

    /// Route physical input only. In particular a peer never follows this
    /// terminal through a switch, and a peer's resize never resizes its host.
    pub(super) fn on_terminal_event(&mut self, event: Event) -> io::Result<Flow> {
        let Some(live) = &mut self.live else {
            return self.on_session_event(event, None);
        };
        if let Event::Resize(w, h) = event
            && live.covered()
        {
            let changed = self.term.resized(w, h);
            let Size(w, h) = requested_size(self.term.screen());
            if changed {
                for link in [
                    live.attached.as_ref().map(|a| &a.link),
                    live.picker.as_ref().and_then(|p| p.pending.as_ref()),
                ]
                .into_iter()
                .flatten()
                {
                    let _ = link.keys.try_send(Event::Resize(w, h));
                }
            }
            self.burst.reset();
            // Repaint immediately if we can. A shrink and regrow can
            // clip the screen without changing the owner's last frame.
            // For a different size, wait for the owner to rewrap.
            if live.picker.is_some()
                || live
                    .attached
                    .as_ref()
                    .is_some_and(|a| a.screen.frame.size() == (w, h))
            {
                self.draw_live_view()?;
            }
        } else if let Some(picker) = &mut live.picker {
            // Even "Left Down Enter" in a single terminal read must see
            // the discovered list. Esc after a queued search clears that
            // search, and Ctrl+C after h belongs at home. Neither can jump
            // ahead during discovery. A pending handshake can be cancelled.
            if picker.finding || picker.pending.is_some() {
                match &event {
                    Event::Key(k)
                        if k.kind == KeyEventKind::Press
                            && (picker.pending.is_some() || live.typeahead.is_empty())
                            && (matches!(k.code, KeyCode::Esc | KeyCode::F(6))
                                || k.code == KeyCode::Char('c')
                                    && k.modifiers.contains(KeyModifiers::CONTROL)) =>
                    {
                        live.typeahead.clear()
                    }
                    Event::Key(k) if k.kind != KeyEventKind::Press => return Ok(Flow::Continue),
                    Event::Key(_) | Event::Paste(_) => {
                        live.typeahead.push_back(event);
                        return Ok(Flow::Continue);
                    }
                    _ => return Ok(Flow::Continue),
                }
            }
            let action = match event {
                Event::Key(key) if key.kind == KeyEventKind::Press => picker.center.on_key(key),
                Event::Paste(text) => {
                    picker.center.on_paste(&text);
                    CenterAction::Stay
                }
                _ => return Ok(Flow::Continue),
            };
            self.center_action(action)?;
        } else if matches!(&event, Event::Key(k) if k.kind == KeyEventKind::Press && k.code == KeyCode::F(6) && k.modifiers.is_empty())
            && live.typeahead.is_empty()
        {
            if let Some(a) = &mut live.attached {
                a.opened_locally = a.decision_deadline.is_some();
            }
            self.open_command_center()?;
        } else if let Some(attached) = &mut live.attached {
            if matches!(&event, Event::Paste(_))
                || matches!(&event, Event::Key(k) if k.kind == KeyEventKind::Press)
            {
                if attached.decision_deadline.is_some() {
                    live.typeahead.push_back(event);
                } else if matches!(&event, Event::Paste(text) if text.len() > transport::MAX_PASTE)
                {
                    self.open_command_center()?;
                    if let Some(picker) = self.live.as_mut().and_then(|live| live.picker.as_mut()) {
                        picker.finding = false;
                        picker.center.set_message(Some(
                            "Paste over 8 MiB · esc to return and paste in parts".into(),
                        ));
                    }
                    self.draw_live_view()?;
                } else if !forward(attached, event) {
                    // Keep a stopped connection's remaining input away
                    // from the user's own prompt.
                    self.lost_live_view("Live input stopped · esc to return home")?;
                }
            }
        } else {
            return self.on_session_event(event, None);
        }
        Ok(Flow::Continue)
    }

    /// Replay once the destination is known. A new switch or a key that
    /// needs an acknowledgement naturally buffers the remaining events.
    fn replay_live_input(&mut self) -> io::Result<Flow> {
        if let Some(live) = &mut self.live {
            for event in std::mem::take(&mut live.typeahead) {
                if self.on_terminal_event(event)? == Flow::Quit {
                    return Ok(Flow::Quit);
                }
            }
        }
        Ok(Flow::Continue)
    }

    /// An unsolicited disconnect must not turn a half-typed remote
    /// command into a local one. Leave the picker up for a deliberate exit.
    fn lost_live_view(&mut self, message: &str) -> io::Result<()> {
        if let Some(live) = &mut self.live {
            live.attached = None;
            let round = live.next_round();
            let scan = live.host.discover(round);
            if let Some(picker) = &mut live.picker {
                // An old owner can exit while we are choosing another.
                // Neither a delayed probe nor the disconnect should cancel
                // the in-progress switch or clear the search.
                picker.center.lost_current();
                picker.round = round;
                picker.scan = scan;
                picker.finding = false;
                if picker.pending.is_none() {
                    live.typeahead.clear();
                    picker.center.set_message(Some(message.into()));
                }
            } else {
                live.typeahead.clear();
                let home = live.home(&self.app);
                let mut center = CommandCenter::new(home.id.clone(), home.id.clone());
                center.refresh(vec![home]);
                center.set_message(Some(message.into()));
                live.picker = Some(Picker {
                    round,
                    center,
                    scan,
                    finding: false,
                    pending: None,
                });
            }
        }
        self.draw_live_view()
    }

    pub(super) fn open_command_center(&mut self) -> io::Result<()> {
        let Some(live) = &mut self.live else {
            self.toast("Live sessions unavailable · check ALTER_ZERO_LIVE_SESSIONS and the sessions directory", ToastKind::Error);
            return Ok(());
        };
        if !live.covered() {
            self.term.begin_cover(self.app.view.is_overlay())?;
        }
        let home = live.home(&self.app);
        let current = live.attached.as_ref().map_or(&home, |a| &a.screen.row);
        let mut center = CommandCenter::new(home.id.clone(), current.id.clone());
        let mut rows = vec![home];
        if let Some(a) = &live.attached {
            rows.push(a.screen.row.clone());
        }
        center.refresh(rows);
        center.set_message(Some("Finding live sessions…".into()));
        let round = live.next_round();
        live.picker = Some(Picker {
            round,
            center,
            scan: live.host.discover(round),
            finding: true,
            pending: None,
        });
        self.draw_live_view()
    }

    /// A list page and a visual line both depend on the keyboard's own
    /// terminal. Give this key that geometry, then restore the owner's
    /// measurements for its next move (docs/input/textarea.md).
    pub(super) fn apply_session_key(&mut self, key: KeyEvent, source: Option<u64>) -> Action {
        let Some(live) = self.live.as_mut().filter(|l| !l.peers.is_empty()) else {
            return self.app.on_key(key);
        };
        if !self.app.view.is_overlay() && matches!(key.code, KeyCode::PageUp | KeyCode::PageDown) {
            // An inline page's overflow normally goes to local scrollback.
            // Only the keyboard reading that overflow moves its window.
            if let Some(peer) = source.and_then(|id| live.peers.get_mut(&id))
                && peer.view.inline_offset().is_some()
            {
                peer.view.observe_key(&self.app, key.code);
                self.frame.schedule_frame();
                return Action::None;
            }
        } else {
            for peer in live.peers.values_mut() {
                peer.view.observe_key(&self.app, key.code);
            }
        }
        let Some(peer) = source.and_then(|id| live.peers.get(&id)) else {
            return self.app.on_key(key);
        };
        if matches!(key.code, KeyCode::PageUp | KeyCode::PageDown)
            && let Some(picker) = &self.app.resume_picker
            && picker.preview.is_none()
        {
            let owner_page = picker.page;
            self.app
                .set_resume_page(ui::resume_page(&self.app, peer.size.area()));
            let action = self.app.on_key(key);
            self.app.set_resume_page(owner_page);
            return action;
        }
        let vertical = matches!(key.code, KeyCode::Up | KeyCode::Down)
            || (matches!(key.code, KeyCode::Char('p' | 'n'))
                && key.modifiers.contains(KeyModifiers::CONTROL));
        let owner = self.term.screen();
        if vertical && !self.app.view.is_overlay() && peer.size.0 != owner.width {
            let _ = ui::cursor_position(peer.size.area(), &self.app);
            let action = self.app.on_key(key);
            let _ = ui::cursor_position(owner, &self.app);
            return action;
        }
        self.app.on_key(key)
    }

    /// Called when a forwarded Left or /agents reaches the shared composer.
    /// Only the requesting terminal's next frame carries this instruction.
    pub(super) fn request_peer_center(&mut self, peer: u64) {
        if let Some(peer) = self.live.as_mut().and_then(|l| l.peers.get_mut(&peer)) {
            peer.opens = peer.opens.wrapping_add(1);
            self.frame.schedule_frame();
        }
    }

    fn center_action(&mut self, action: CenterAction) -> io::Result<()> {
        let Some(live) = &mut self.live else {
            return Ok(());
        };
        let Some(picker) = &mut live.picker else {
            return Ok(());
        };
        // Cancelling a connection invalidates any late first frame.
        picker.pending = None;
        picker.finding = false;
        match action {
            CenterAction::Close if live.attached.is_some() => live.picker = None,
            CenterAction::Close => return self.close_live_view(),
            CenterAction::Stay => {}
            CenterAction::Refresh => {
                live.round = live.round.wrapping_add(1);
                picker.round = live.round;
                picker.scan = live.host.discover(picker.round);
                picker.finding = true;
                picker.center.set_message(Some("Refreshing…".into()));
            }
            CenterAction::Switch(id) if id == live.host.id => return self.close_live_view(),
            CenterAction::Switch(id) => {
                // The existing view stays attached until the first frame of
                // the new one arrives. Esc always cancels a pending switch.
                live.round = live.round.wrapping_add(1);
                let round = live.round;
                match live.host.attach(
                    &id,
                    round,
                    requested_size(self.term.screen()),
                    self.term.image_capability().1,
                ) {
                    Ok(keys) => {
                        picker.pending = Some(Connection { round, keys });
                        picker.center.set_message(Some("Connecting…".into()));
                    }
                    Err(_) => picker
                        .center
                        .set_message(Some("Session unavailable · ctrl+r to refresh".into())),
                }
            }
        }
        self.draw_live_view()
    }

    fn draw_live_view(&mut self) -> io::Result<()> {
        let Some(live) = &mut self.live else {
            return Ok(());
        };
        let screen = self.term.screen();
        if let Some(picker) = &mut live.picker {
            let center = &mut picker.center;
            center.set_page(ui::command_center_page(screen, center));
            self.term.draw_panel(None, |area, buf| {
                ui::render_command_center(area, buf, center)
            })
        } else if let Some(a) = &live.attached {
            let area = chat_area(screen);
            let frame = &a.screen.frame;
            self.term.draw_panel(frame.cursor(area), |screen, buf| {
                if area.y != 0 {
                    ui::render_live_header(
                        Rect::new(0, 0, screen.width, 1),
                        buf,
                        &a.screen.row,
                        a.screen.inline_offset,
                    );
                }
                frame.paint(area, buf);
            })
        } else {
            Ok(())
        }
    }

    /// The home chat kept all its state while covered. Restore whichever
    /// screen *it* now shows, including an overlay opened by another keyboard.
    pub(super) fn close_live_view(&mut self) -> io::Result<()> {
        let Some(live) = &mut self.live else {
            return Ok(());
        };
        if !live.covered() {
            return Ok(());
        }
        live.picker = None;
        live.attached = None;
        live.typeahead.clear();
        let overlay = self.app.view.is_overlay();
        self.overlay_resized |= self.term.end_cover(overlay)?;
        if overlay {
            self.draw_active_view()
        } else {
            self.overlay_return_repaint()
        }
    }

    /// Send a new snapshot after the ordinary draw tick has settled the
    /// session state. No additional renderer or polling for an unshared chat.
    pub(super) fn publish_live_frames(&mut self) {
        let Some(live) = self.live.as_mut().filter(|l| !l.peers.is_empty()) else {
            return;
        };
        if self.app.open_elsewhere.is_some() {
            live.peers.clear();
            return;
        }
        let row = live.home(&self.app);
        for peer in live.peers.values_mut() {
            let preview = self
                .resume_preview
                .as_ref()
                .and_then(|p| p.for_viewer(peer.size.0, peer.font));
            let (buf, cursor) = with_terminal(peer.font, || {
                peer.view.render(&mut self.app, peer.size.area(), preview)
            });
            let frame = SharedFrame::capture(&buf, cursor, &self.cwd);
            let inline_offset = peer.view.inline_offset();
            peer.outbox.send_if_modified(|last| {
                if last.as_ref().is_some_and(|s| {
                    s.row == row
                        && s.frame == frame
                        && s.inline_offset == inline_offset
                        && s.opens == peer.opens
                        && s.decisions == peer.decisions
                }) {
                    return false;
                }
                *last = Some(Arc::new(Screen {
                    row: row.clone(),
                    frame,
                    inline_offset,
                    opens: peer.opens,
                    decisions: peer.decisions,
                }));
                true
            });
        }
    }

    pub(super) fn on_live_notice(&mut self, notice: Notice) -> io::Result<Flow> {
        let Some(live) = &mut self.live else {
            return Ok(Flow::Continue);
        };
        let writable = self.app.open_elsewhere.is_none();
        match notice {
            Notice::Probe(send) => {
                let _ = send.send(writable.then(|| live.home(&self.app)));
            }
            Notice::Attach {
                peer,
                size,
                font,
                outbox,
            } => {
                if writable {
                    live.peers.insert(
                        peer,
                        Peer {
                            size,
                            font,
                            outbox,
                            opens: 0,
                            decisions: 0,
                            view: ui::MirrorView::default(),
                        },
                    );
                    self.frame.schedule_frame();
                }
            }
            Notice::Input(id, event) => {
                if writable && let Some(peer) = live.peers.get_mut(&id) {
                    if let Event::Resize(w, h) = event {
                        peer.size = Size(w, h);
                        self.frame.schedule_frame();
                    } else {
                        if needs_owner_ack(&event) {
                            peer.decisions = peer.decisions.wrapping_add(1);
                            self.frame.schedule_frame();
                        }
                        return self.on_session_event(event, Some(id));
                    }
                }
            }
            Notice::Left(id) => {
                if live.peers.remove(&id).is_some() && self.resume_preview.is_some() {
                    self.frame.schedule_frame();
                }
            }
            Notice::Rows(round, mut rows) => {
                if live.picker.as_ref().is_some_and(|p| p.round == round) {
                    rows.push(live.home(&self.app));
                    // A slow owner can miss a probe and still be connected.
                    // Only its link's Ended notice can take it out of view.
                    if let Some(a) = &live.attached
                        && !rows.iter().any(|row| row.id == a.screen.row.id)
                    {
                        rows.push(a.screen.row.clone());
                    }
                    let mut ready = false;
                    if let Some(picker) = &mut live.picker {
                        ready = std::mem::take(&mut picker.finding);
                        if ready {
                            picker.center.set_message(None);
                        }
                        picker.center.refresh(rows);
                    }
                    self.draw_live_view()?;
                    if ready {
                        return self.replay_live_input();
                    }
                }
            }
            Notice::Frame(round, screen, done) => {
                let mut ready = false;
                let Size(w, h) = requested_size(self.term.screen());
                let fits = screen.frame.size() == (w, h);
                if fits
                    && let Some(picker) = &mut live.picker
                    && let Some(link) = picker.pending.take_if(|l| l.round == round)
                {
                    live.attached = Some(Attached {
                        link,
                        screen,
                        decision_deadline: None,
                        opened_locally: false,
                    });
                    live.picker = None;
                    self.draw_live_view()?;
                    ready = true;
                } else if let Some(a) = live.attached.as_mut().filter(|a| a.link.round == round) {
                    // Even a frame from before a resize may acknowledge
                    // an input or contain a request to open the picker.
                    let open = screen.opens != a.screen.opens && !a.opened_locally;
                    if screen.decisions != a.screen.decisions {
                        a.decision_deadline = None;
                        a.opened_locally = false;
                        ready = live.picker.is_none();
                    }
                    a.screen = screen;
                    if live.picker.is_none() {
                        if open {
                            self.open_command_center()?;
                        } else if fits {
                            self.draw_live_view()?;
                        }
                    }
                }
                let _ = done.send(());
                if ready {
                    return self.replay_live_input();
                }
            }
            Notice::Ended(round) => {
                if let Some(picker) = &mut live.picker
                    && picker.pending.take_if(|l| l.round == round).is_some()
                {
                    live.typeahead.clear();
                    picker
                        .center
                        .set_message(Some("Session unavailable · ctrl+r to refresh".into()));
                    self.draw_live_view()?;
                } else if live
                    .attached
                    .as_ref()
                    .is_some_and(|a| a.link.round == round)
                {
                    self.lost_live_view("Live session ended · esc to return home")?;
                }
            }
        }
        Ok(Flow::Continue)
    }
}
