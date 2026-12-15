//! This terminal's agent command center (docs/sessions/agent-center.md).
//!
//! The owner keeps running behind the local picker or the screen of a
//! different session. Only events from our own terminal go through this
//! switcher. A visitor's events always reach our own session (owner.rs).

mod local;
mod owner;
mod wire;

use std::collections::HashMap;
use std::future::pending;
use std::io;
use std::time::Duration;

use alter_zero::app::{AgentCenter, CenterAction, LiveSession, ToastKind};
use alter_zero::ui;
use ratatui::crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::widgets::Widget;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::{Session, actions::Flow, config, host};
use local::Directory;
use wire::{Incoming, Input, Update, Viewer, Visit};

type Job<T> = Option<JoinHandle<io::Result<T>>>;

pub(super) struct AgentHub {
    id: String,
    project: Option<String>,
    directory: Option<Directory>,
    server: Option<JoinHandle<()>>,
    incoming: mpsc::Receiver<Incoming>,
    viewers: HashMap<u64, Viewer>,
    picker: Option<AgentCenter>,
    discovery: Job<Vec<LiveSession>>,
    connecting: Job<Visit>,
    visit: Option<Visit>,
}

enum EventSource {
    Owner(Incoming),
    Found(io::Result<Vec<LiveSession>>),
    Connected(io::Result<Visit>),
    Display(Option<Update>),
}

pub(super) struct Wake(EventSource);

/// A job lives for one opening of the picker. Dropping its handle alone
/// would detach the job and leave a pending visitor changing a peer's size.
fn cancel<T>(job: &mut Job<T>) {
    if let Some(task) = job.take() {
        task.abort();
    }
}

async fn complete<T>(job: &mut Job<T>) -> io::Result<T> {
    let Some(task) = job else {
        return pending().await;
    };
    task.await?
}

impl Drop for AgentHub {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.abort();
        }
        cancel(&mut self.connecting);
        cancel(&mut self.discovery);
    }
}

/// Keep one line for the visitor's identity and way back whenever possible.
fn offer(area: Rect) -> (u16, u16) {
    (area.width.max(1), area.height.saturating_sub(1).max(1))
}

impl AgentHub {
    pub(super) fn new(session: &Session<'_>) -> Self {
        let (tx, incoming) = mpsc::channel(256);
        let id = format!("{:032x}", u128::from_le_bytes(host::random_bytes()));
        let directory = session
            .app
            .agent_center_enabled()
            .then(config::config_home)
            .flatten()
            .and_then(|home| Directory::for_home(&home).ok());
        let server = directory
            .as_ref()
            .and_then(|dir| dir.bind(&id).ok())
            .map(|listener| tokio::spawn(wire::serve(listener, tx)));
        Self {
            id,
            project: None,
            directory,
            server,
            incoming,
            viewers: HashMap::new(),
            picker: None,
            discovery: None,
            connecting: None,
            visit: None,
        }
    }

    /// A terminal without bracketed paste can have thousands of keys
    /// ready at once. Stop reading *only stdin* until the writer can keep
    /// up. Other events, including disconnects, still reach the loop.
    pub(super) fn input_ready(&self) -> impl Future<Output = ()> + use<> {
        let blocked = self.visit.as_ref().and_then(Visit::full_queue);
        async move {
            if let Some(keys) = blocked {
                drop(keys.reserve().await);
            }
        }
    }

    pub(super) async fn next(&mut self) -> Wake {
        Wake(tokio::select! {
            Some(event) = self.incoming.recv() => EventSource::Owner(event),
            result = complete(&mut self.discovery) => EventSource::Found(result),
            result = complete(&mut self.connecting) => EventSource::Connected(result),
            update = async {
                match &mut self.visit {
                    Some(visit) => visit.updates.recv().await,
                    None => pending().await,
                }
            } => EventSource::Display(update),
        })
    }

    pub(super) fn on_wake(&mut self, session: &mut Session<'_>, wake: Wake) -> io::Result<Flow> {
        match wake.0 {
            EventSource::Owner(event) => return self.incoming(session, event),
            EventSource::Found(result) => {
                self.discovery = None;
                match result {
                    Ok(mut cards) => {
                        // A lock notice is a way into its holder. Its own
                        // read-only process is never a second live row.
                        if let Some(id) = session
                            .recorder
                            .read_only_path()
                            .and_then(|path| path.file_name()?.to_str())
                            .and_then(alter_zero::session::rollout_file_id)
                            && let Some(index) =
                                cards.iter().position(|card| card.conversation == id)
                        {
                            cards.swap(0, index);
                        }
                        self.update_list(session, cards);
                    }
                    Err(_) => self.notice("Couldn’t list local sessions · ctrl+r to retry"),
                }
                self.scan(true);
                self.draw(session)?;
            }
            EventSource::Connected(result) => {
                self.connecting = None;
                if let Some(picker) = &mut self.picker {
                    picker.connecting = false;
                }
                // Keep the previous target and picker until even a resize
                // that raced the first frame has a live destination.
                let (w, h) = offer(session.term.physical_screen());
                match result {
                    Ok(visit) if visit.send(Input::Resize(w, h)) => {
                        self.visit = Some(visit);
                        self.close_picker(session)?;
                    }
                    _ => {
                        self.notice("Session changed or closed · ctrl+r to refresh");
                        self.scan(false);
                        self.draw(session)?;
                    }
                }
            }
            EventSource::Display(Some(Update::Screen {
                conversation,
                title,
                frame,
            })) => {
                if let Some(visit) = &mut self.visit {
                    visit.frame = frame;
                    visit.session.title = title;
                    visit.session.conversation = conversation;
                    if self.picker.is_none() {
                        self.draw(session)?;
                    }
                }
            }
            EventSource::Display(Some(Update::Center)) => {
                if let Some(visit) = &mut self.visit {
                    visit.remote_picker = true;
                }
                self.open(session)?;
            }
            EventSource::Display(None) => self.disconnected(session)?,
        }
        Ok(Flow::Continue)
    }

    /// Called only for the local terminal, including startup typeahead.
    pub(super) fn local(&mut self, session: &mut Session<'_>, event: Event) -> io::Result<Flow> {
        match event {
            Event::Resize(w, h) => {
                session.on_resize(w, h)?;
                self.resize_visitor(session)?;
                self.draw(session)?;
            }
            Event::Key(key) if key.kind != KeyEventKind::Press => {}
            event if self.picker.is_some() => self.picker_event(session, event)?,
            Event::Key(key)
                if key.code == KeyCode::Char('g') && key.modifiers == KeyModifiers::CONTROL =>
            {
                self.open(session)?
            }
            event if self.visit.is_some() => {
                let input = match event {
                    Event::Key(key) => Input::Key(key),
                    Event::Paste(text) => Input::Paste(text),
                    _ => return Ok(Flow::Continue),
                };
                self.forward(session, input)?;
            }
            event => match session.on_terminal_event(event)? {
                Flow::AgentCenter => self.open(session)?,
                flow => return Ok(flow),
            },
        }
        Ok(Flow::Continue)
    }

    fn resize_visitor(&mut self, session: &mut Session<'_>) -> io::Result<()> {
        let (w, h) = offer(session.term.physical_screen());
        self.forward(session, Input::Resize(w, h))
    }

    fn forward(&mut self, session: &mut Session<'_>, input: Input) -> io::Result<()> {
        if self.visit.as_ref().is_some_and(|visit| !visit.send(input)) {
            self.disconnected(session)?;
        }
        Ok(())
    }

    fn disconnected(&mut self, session: &mut Session<'_>) -> io::Result<()> {
        self.visit = None;
        self.picker = None;
        cancel(&mut self.connecting);
        self.open(session)?;
        self.notice("Session disconnected · ctrl+c to return home");
        self.draw(session)
    }

    fn notice(&mut self, message: &str) {
        if let Some(picker) = &mut self.picker {
            picker.notice = Some(message.to_owned());
        }
    }

    fn open(&mut self, session: &mut Session<'_>) -> io::Result<()> {
        if !session.app.agent_center_enabled() {
            session.toast(
                "Agent center disabled · unset ALTER_ZERO_AGENT_CENTER to enable",
                ToastKind::Info,
            );
            return Ok(());
        }
        if self.picker.is_some() {
            return Ok(());
        }
        session.term.begin_cover(session.app.view.is_overlay())?;
        let current = self
            .visit
            .as_ref()
            .map_or(&self.id, |visit| &visit.session.id);
        self.picker = Some(AgentCenter::new(self.id.clone(), current.clone()));
        if owner::available(session) || self.visit.is_some() || self.directory.is_none() {
            self.update_list(session, Vec::new());
        }
        if self.server.is_none() {
            self.notice("Local sharing unavailable · check the config and runtime directories");
        }
        self.scan(false);
        self.draw(session)
    }

    fn update_list(&mut self, session: &Session<'_>, mut sessions: Vec<LiveSession>) {
        if owner::available(session) {
            sessions.push(self.describe(session));
        }
        if let Some(visit) = &self.visit
            && !sessions.iter().any(|item| item.id == visit.session.id)
        {
            sessions.push(visit.session.clone());
        }
        if let Some(picker) = &mut self.picker {
            picker.update(sessions);
        }
    }

    fn scan(&mut self, delayed: bool) {
        cancel(&mut self.discovery);
        let Some(dir) = self.directory.clone() else {
            return;
        };
        let id = self.id.clone();
        self.discovery = Some(tokio::spawn(async move {
            if delayed {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            wire::discover(dir, id).await
        }));
    }

    fn picker_event(&mut self, session: &mut Session<'_>, event: Event) -> io::Result<()> {
        let Some(picker) = &mut self.picker else {
            return Ok(());
        };
        let action = match event {
            Event::Key(key) => {
                let page = ui::agent_center_page(session.term.physical_screen(), picker);
                picker.on_key(key, page)
            }
            Event::Paste(text) => {
                picker.paste(&text);
                CenterAction::Stay
            }
            _ => return Ok(()),
        };
        match action {
            CenterAction::Cancel => cancel(&mut self.connecting),
            CenterAction::Close => return self.close_picker(session),
            CenterAction::Open(id) if id == self.id => {
                self.visit = None;
                return self.close_picker(session);
            }
            CenterAction::Open(id)
                if self
                    .visit
                    .as_ref()
                    .is_some_and(|visit| visit.session.id == id) =>
            {
                return self.close_picker(session);
            }
            CenterAction::Open(_) => {
                if let Some(dir) = self.directory.clone()
                    && let Some(card) = picker.selected_session().cloned()
                {
                    let size = offer(session.term.physical_screen());
                    self.connecting = Some(tokio::spawn(Visit::start(dir, card, size)));
                    picker.connecting = true;
                }
            }
            CenterAction::Refresh => self.scan(false),
            CenterAction::Stay => {}
        }
        self.draw(session)
    }

    fn close_picker(&mut self, session: &mut Session<'_>) -> io::Result<()> {
        cancel(&mut self.connecting);
        cancel(&mut self.discovery);
        self.picker = None;
        if let Some(visit) = &mut self.visit {
            if std::mem::take(&mut visit.remote_picker) {
                self.forward(session, Input::Back)?;
            }
            self.draw(session)
        } else {
            self.return_home(session)
        }
    }

    fn return_home(&self, session: &mut Session<'_>) -> io::Result<()> {
        let overlay = session.app.view.is_overlay();
        session.overlay_resized |= session.term.end_cover(overlay)?;
        if overlay {
            session.draw_active_view()
        } else {
            session.overlay_return_repaint()
        }
    }

    /// These frames are terminal-local. In particular, receiving a frame
    /// must never request a new *owner* frame, even in a cycle of visitors.
    fn draw(&self, session: &mut Session<'_>) -> io::Result<()> {
        if let Some(picker) = &self.picker {
            session.term.draw_cover(|area, buf| {
                ui::render_agent_center(area, buf, picker);
                None
            })
        } else if let Some(visit) = &self.visit {
            session.term.draw_cover(|area, buf| {
                let header = u16::from(area.height > 1);
                if header > 0 {
                    ui::agent_mirror_header(&visit.session, area.width)
                        .render(Rect { height: 1, ..area }, buf);
                }
                visit
                    .frame
                    .paint(Rect::new(0, header, area.width, area.height - header), buf)
            })
        } else {
            Ok(())
        }
    }

    /// A worktree handover reuses this terminal. Leave it on the home
    /// screen and at its real size, even when the visitor requested a quit.
    pub(super) fn finish(mut self, session: &mut Session<'_>) -> io::Result<()> {
        if !self.viewers.is_empty() {
            self.viewers.clear();
            self.resize_owner(session)?;
        }
        if self.visit.is_some() || self.picker.is_some() {
            self.return_home(session)?;
        }
        Ok(())
    }
}
