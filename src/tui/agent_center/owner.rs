//! Describe a running session and route its visitors to the same event
//! handlers as the local keyboard (docs/sessions/agent-center.md).
//! The status is the one reported to herdr (docs/cli/herdr.md).

use std::io;
use std::sync::Arc;

use alter_zero::app::{App, HistoryItem, LiveSession, LiveStatus, Role};
use alter_zero::{herdr, ui};
use ratatui::crossterm::event::Event;

use super::super::{Session, actions::Flow, git_info, host};
use super::AgentHub;
use super::wire::{self, Incoming, Input};

/// Bounded plain text only, even for a pasted file or multi-line command.
fn preview(text: &str) -> String {
    text.chars()
        .take(200)
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn prompts(app: &App) -> impl DoubleEndedIterator<Item = &str> {
    app.history.iter().filter_map(|item| match item {
        HistoryItem::Message(message) if matches!(message.role, Role::User | Role::Shell) => {
            Some(message.text.as_str())
        }
        _ => None,
    })
}

fn title(app: &App) -> String {
    preview(
        app.thread_title()
            .or_else(|| prompts(app).next())
            .unwrap_or_default(),
    )
}

fn project(session: &Session<'_>) -> String {
    let checkout = git_info::checkout(&session.cwd);
    let root = checkout
        .as_ref()
        .and_then(|git| git.repo.parent())
        .unwrap_or(&session.cwd);
    ui::display_cwd(root, host::home_dir().as_deref())
}

pub(super) fn available(session: &Session<'_>) -> bool {
    session.app.open_elsewhere.is_none() && session.recorder.read_only_path().is_none()
}

impl AgentHub {
    pub(super) fn describe(&mut self, session: &Session<'_>) -> LiveSession {
        let app = &session.app;
        let activity = herdr::activity(app);
        let status = if activity.waiting.is_some() {
            LiveStatus::NeedsInput
        } else if activity.turn || activity.agents || !app.background().is_empty() {
            LiveStatus::Working
        } else {
            LiveStatus::Ready
        };
        let detail = activity
            .waiting
            .as_deref()
            .or_else(|| app.current_tool().map(|call| call.name.as_str()))
            .or_else(|| app.streaming_text())
            .or_else(|| {
                app.history.iter().rev().find_map(|item| match item {
                    HistoryItem::Message(message)
                        if matches!(message.role, Role::Assistant | Role::Error) =>
                    {
                        Some(message.text.as_str())
                    }
                    _ => None,
                })
            });
        let info = app.session.as_ref();
        LiveSession {
            id: self.id.clone(),
            conversation: session.recorder.conversation_id().to_owned(),
            title: title(app),
            project: self.project.get_or_insert_with(|| project(session)).clone(),
            cwd: info.map(|info| info.cwd.clone()).unwrap_or_default(),
            branch: app.git_branch().map(preview),
            model: info.map(|info| preview(&info.model)).unwrap_or_default(),
            prompt: preview(prompts(app).next_back().unwrap_or_default()),
            activity: preview(detail.unwrap_or_default()),
            status,
        }
    }

    pub(super) fn incoming(
        &mut self,
        session: &mut Session<'_>,
        incoming: Incoming,
    ) -> io::Result<Flow> {
        match incoming {
            Incoming::Inspect(reply) => {
                let _ = reply.send(available(session).then(|| self.describe(session)));
            }
            Incoming::Join(id, conversation, viewer) => {
                if available(session) && session.recorder.conversation_id() == conversation {
                    self.viewers.insert(id, viewer);
                    self.resize_owner(session)?;
                    session.frame.schedule_input_frame();
                }
            }
            Incoming::Leave(id) => {
                if self.viewers.remove(&id).is_some() {
                    self.resize_owner(session)?;
                }
            }
            Incoming::Input(id, input) => {
                let Some(viewer) = self.viewers.get_mut(&id) else {
                    return Ok(Flow::Continue);
                };
                let event = match input {
                    Input::Resize(w, h) => {
                        viewer.size = (w, h);
                        self.resize_owner(session)?;
                        return Ok(Flow::Continue);
                    }
                    Input::Back => {
                        viewer.paused = false;
                        return Ok(Flow::Continue);
                    }
                    _ if viewer.paused => return Ok(Flow::Continue),
                    Input::Key(key) => Event::Key(key),
                    Input::Paste(text) => Event::Paste(text),
                };
                // Deliberately bypass the owner's local switcher: even two
                // terminals visiting one another always edit the right app.
                match session.on_terminal_event(event)? {
                    Flow::AgentCenter => viewer.open_center(),
                    flow => return Ok(flow),
                }
            }
        }
        Ok(Flow::Continue)
    }

    /// All viewers get a readable chat at the narrowest shared dimensions.
    /// A change goes through the ordinary resize/reflow path exactly once.
    pub(super) fn resize_owner(&self, session: &mut Session<'_>) -> io::Result<()> {
        if session.app.attached_terminals != self.viewers.len() {
            session.app.attached_terminals = self.viewers.len();
            session.frame.schedule_frame();
        }
        let limit = self
            .viewers
            .values()
            .map(|viewer| viewer.size)
            .reduce(|(w, h), (x, y)| (w.min(x), h.min(y)));
        let physical = session.term.physical_screen();
        let initial = if limit.is_some() && !session.term.is_sharing() {
            session.shared_tail()
        } else {
            Vec::new()
        };
        session.term.set_share_limit(limit, &initial);
        if session.term.size_changed(physical.width, physical.height) {
            session.on_resize(physical.width, physical.height)?;
        }
        Ok(())
    }

    /// A screen belongs to the conversation, never to the local switcher.
    /// Skip all serialization (including a title lookup) with no visitors.
    pub(in crate::tui) fn publish(&mut self, session: &mut Session<'_>) -> io::Result<()> {
        if self.viewers.is_empty() {
            return Ok(());
        }
        if available(session) {
            let Some(frame) = session.term.take_shared_frame(&session.cwd) else {
                return Ok(());
            };
            if let Ok(bytes) = wire::screen(
                session.recorder.conversation_id(),
                title(&session.app),
                frame,
            ) {
                for viewer in self.viewers.values() {
                    viewer.show(Arc::clone(&bytes));
                }
                return Ok(());
            }
        }
        // The recording became read-only or the screen couldn't be sent.
        // Break the connection rather than allowing blind input.
        self.viewers.clear();
        self.resize_owner(session)
    }
}
