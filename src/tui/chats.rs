//! One screen, many interactive conversations (`docs/agents/agent-center.md`).
//! Like `/worktree`, a switch hands on the sole reader. Unlike `/worktree`,
//! it does not end a busy conversation. The loop keeps driving its original
//! channels and recorder; the next focus rebuilds from its own history.

use std::io;
use std::mem::swap;
use std::ops::{Deref, DerefMut};

use alter_zero::app::{ChatTarget, ToastKind, View};
use alter_zero::plugins::LoadedPlugins;
use alter_zero::term::InlineViewport;

use super::Session;
use super::resume::SessionRead;
use super::session_lock;
use super::startup::{LoadedSession, Startup, StartupSession, SystemPromptFlags, load_rollout};

const CHAT_GONE: &str = "Chat no longer listed — pick it again";

/// A destination ready to focus, as distinct from a picker's request to
/// load one. A saved conversation arrives with its writer lock already held.
pub(super) enum Focus {
    New,
    Live(String),
    Saved(Box<LoadedSession>),
    Fork(Box<alter_zero::session::Rollout>),
}

#[derive(PartialEq, Eq)]
enum OpenMode {
    Saved,
    Retry,
    Fork,
}

/// A contended lock needs no read here: the follower will subscribe
/// *before* its initial read. A fork reads without taking the source lock.
fn open_chat(path: std::path::PathBuf, id: &str, mode: OpenMode) -> Result<Option<Focus>, String> {
    let lock = match mode {
        OpenMode::Fork => None,
        OpenMode::Saved | OpenMode::Retry => match session_lock::acquire(&path) {
            Err(_) => return Ok(None),
            // Ordinary opens support filesystems without locks. A handoff
            // from a known writer needs positive proof of ownership.
            Ok(None) if mode == OpenMode::Retry => {
                return Err("Cannot verify ownership — retry or fork".into());
            }
            Ok(lock) => lock,
        },
    };
    let rollout = load_rollout(&path)?;
    if rollout.meta.id != id {
        return Err("Chat changed — reopen the command center".into());
    }
    if mode == OpenMode::Fork {
        if rollout.torn {
            return Err("Incomplete save — retry the fork".into());
        }
        return Ok(Some(Focus::Fork(Box::new(rollout))));
    }
    Ok(Some(Focus::Saved(Box::new(LoadedSession {
        path,
        rollout,
        lock: Ok(lock),
    }))))
}

/// `main` owns the real viewport even on error. A parked chat has a no-I/O
/// sink for the occasional unconditional repaint, *not* unattended `-p`
/// semantics: questions and approvals still block their own tool thread.
pub(super) enum Screen<'t> {
    Attached(&'t mut InlineViewport),
    Parked(Box<InlineViewport>),
}

impl Screen<'_> {
    pub(super) fn parked(&self) -> bool {
        matches!(self, Self::Parked(_))
    }
}

impl Deref for Screen<'_> {
    type Target = InlineViewport;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Attached(term) => term,
            Self::Parked(term) => term,
        }
    }
}

impl DerefMut for Screen<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Attached(term) => term,
            Self::Parked(term) => term,
        }
    }
}

impl<'t> Session<'t> {
    /// Keep servicing turns, deadlines and Esc during the potentially long
    /// rollout read. A late answer drops its lock with the answer itself.
    pub(super) fn request_chat(&mut self, target: ChatTarget) {
        // A fresh chat can also outlive a cancelled saved-chat read.
        self.chat_open_round = self.chat_open_round.wrapping_add(1);
        let mode = match target {
            ChatTarget::Fork(_) => OpenMode::Fork,
            ChatTarget::Saved(_) if self.app.center_preview().is_some() => OpenMode::Retry,
            _ => OpenMode::Saved,
        };
        self.switch_chat = match target {
            ChatTarget::New => Some(Focus::New),
            ChatTarget::Live(id) => Some(Focus::Live(id)),
            ChatTarget::Saved(path) | ChatTarget::Fork(path) => {
                let Some(row) = self.app.center_session().filter(|s| s.path == path) else {
                    self.app.center_open_failed(CHAT_GONE.into());
                    return;
                };
                let id = row.id.clone();
                let round = (self.resume_round, self.chat_open_round);
                let tx = self.session_read_tx.clone();
                std::thread::spawn(move || {
                    let result = open_chat(path, &id, mode);
                    let _ = tx.send(SessionRead::Opened(round, id, result));
                });
                None
            }
        };
    }

    pub(super) fn on_chat_open(&mut self, id: String, result: Result<Option<Focus>, String>) {
        if !self.app.center_opening() {
            return;
        }
        let target = match result {
            Err(reason) => return self.app.center_open_failed(reason),
            Ok(Some(target)) => target,
            Ok(None) => {
                if self.app.has_live_chat(&id) {
                    Focus::Live(id)
                } else {
                    // A refresh may have removed or replaced the selected
                    // row while the worker was trying the writer lock.
                    if self.app.center_session().is_none_or(|row| row.id != id) {
                        return self.app.center_open_failed(CHAT_GONE.into());
                    }
                    self.app.follow_center_chat();
                    #[cfg(unix)]
                    if self.app.center_preview().is_some() {
                        self.follower = None;
                        self.attach_viewer();
                        return;
                    }
                    self.start_follow();
                    return;
                }
            }
        };
        self.switch_chat = Some(target);
    }

    /// A wake is only a hint: the loop must take the shared lock itself.
    /// A cancelled attempt leaves no target or rollout with the worker.
    pub(super) fn on_chat_store_ready(&mut self, round: u64, result: Result<(), String>) {
        self.waiting_for_store = false;
        if let Some(target) = self.waiting_chat.take()
            && self.app.center_opening()
        {
            // A wake can serve a newer attempt; an error belongs only to
            // the one that observed it. Always try the lock again on wake.
            if let Err(error) = result
                && round == self.chat_open_round
            {
                self.app
                    .center_open_failed(format!("Couldn't open chat — {error}"));
            } else {
                self.switch_chat = Some(target);
            }
        }
    }

    /// A stream delta normally changes nothing visible in another chat.
    pub(super) fn show_peer(&mut self, peer: &Self) {
        if self.app.sync_live_chat(
            &peer.app,
            peer.recorder.conversation_id(),
            peer.recorder.active_path(),
        ) && self.app.view == View::AgentCenter
        {
            self.frame.schedule_frame();
        }
    }

    /// The palette is shared by every renderer on this thread. A joined
    /// keyboard can now change it even while its chat is parked. Only the
    /// chat that ran the command has already updated its App and repainted.
    pub(super) fn sync_chat_themes(&mut self, peers: &mut [Self]) -> io::Result<()> {
        let theme = alter_zero::ui::active_theme();
        if self.app.theme() != theme {
            self.app.set_theme(theme);
            self.repaint_active_view()?;
            self.frame.schedule_frame();
        }
        for peer in peers {
            peer.app.set_theme(theme);
            peer.frame.schedule_frame();
        }
        Ok(())
    }

    /// Only called after the key's bookkeeping. Take the destination first:
    /// a stale selection or a missing file must leave the source intact.
    pub(super) fn focus_chat(
        &mut self,
        target: Focus,
        peers: &mut Vec<Self>,
        prompt: &SystemPromptFlags,
    ) -> io::Result<()> {
        // A local startup must see one complete package tree through
        // its review and SessionStart dispatch. A live chat has both
        // already: switching to one never waits on the plugin store.
        let live = match &target {
            Focus::Live(_) => true,
            Focus::Saved(loaded) => peers
                .iter()
                .any(|peer| peer.recorder.conversation_id() == loaded.rollout.meta.id),
            Focus::New | Focus::Fork(_) => false,
        };
        let next = if !live
            && super::config::plugins_enabled()
            && let Some(store) = self.plugin_store.clone()
        {
            let mut pending = Some(target);
            let Some(next) = store.try_read_committed(|store| {
                // Validate the registry before closing the center or starting
                // any session work. The snapshot itself goes into bootstrap.
                let known_store = std::iter::once(&*self).chain(peers.iter()).any(|chat| {
                    !chat.plugins.packages.is_empty()
                        || chat
                            .plugin_refresh
                            .as_ref()
                            .is_some_and(|p| p.has_runtime_change())
                });
                let plugins = match LoadedPlugins::for_chat(
                    store,
                    &self.started_in.display().to_string(),
                    known_store,
                ) {
                    Ok(plugins) => plugins,
                    Err(error) => {
                        self.app
                            .center_open_failed(format!("Couldn't open chat — {error}"));
                        self.frame.schedule_frame();
                        return Ok(None);
                    }
                };
                self.finish_chat_open(pending.take().expect("one open"), peers, prompt, plugins)
            }) else {
                self.waiting_chat = pending;
                // Coalesce retries, including Esc followed by a new open.
                if !self.waiting_for_store {
                    self.waiting_for_store = true;
                    let tx = self.session_read_tx.clone();
                    let round = self.chat_open_round;
                    std::thread::spawn(move || {
                        let _ = tx.send(SessionRead::StoreReady(round, store.wait_for_commit()));
                    });
                }
                return Ok(());
            };
            next
        } else {
            self.finish_chat_open(target, peers, prompt, LoadedPlugins::default())
        };
        let mut next = match next {
            Ok(Some(next)) => next,
            Ok(None) => return Ok(()),
            Err(reason) => {
                self.term.exit_overlay()?;
                self.toast(reason, ToastKind::Error);
                return self.overlay_return_repaint();
            }
        };
        // Don't reveal the old chat while loading a conversation or
        // starting its backend. Invalidate a late /diff overlay as well.
        self.diff_generation = self.diff_generation.wrapping_add(1);
        self.overlay_resized = false;
        self.app.clear_live_chats();
        self.app.close_agent_view();
        // The terminal, its process-level services and input recall follow
        // focus. No turn, gate, worker or recording channel crosses chats.
        swap(&mut self.term, &mut next.term);
        swap(&mut self.events, &mut next.events);
        swap(&mut self.herdr, &mut next.herdr);
        swap(&mut self.clipboard_lease, &mut next.clipboard_lease);
        swap(&mut self.app.input_history, &mut next.app.input_history);
        swap(&mut self.hist_store, &mut next.hist_store);
        swap(&mut self.telemetry_tx, &mut next.telemetry_tx);
        swap(&mut self.telemetry_rx, &mut next.telemetry_rx);
        swap(&mut self.telemetry_attempted, &mut next.telemetry_attempted);
        swap(&mut self.update_tx, &mut next.update_tx);
        swap(&mut self.update_rx, &mut next.update_rx);
        swap(&mut self.update_attempted, &mut next.update_attempted);
        swap(
            &mut self.update_notice_pending,
            &mut next.update_notice_pending,
        );
        next.app.set_theme(self.app.theme());
        next.app.settings_mut().telemetry = self.app.settings().telemetry;
        next.app.settings_mut().update_check = self.app.settings().update_check;
        swap(self, &mut next);

        // An idle chat is recoverable from disk; a live or unsaved one is
        // not. A chat finishing out of focus stays Ready until revisited.
        #[cfg(unix)]
        let attached = next.attachments.has_viewers();
        #[cfg(not(unix))]
        let attached = false;
        // Workers send before dropping their sender. Check senders first
        // so a result queued mid-check stays with this chat. Closing the
        // plugin page can cancel a job, but cannot undo a registry change.
        let paste_pending = next.img_tx.strong_count() > 1 || !next.img_rx.is_empty();
        let plugin_pending = next.plugin_tx.strong_count() > 1 || !next.plugin_rx.is_empty();
        if next.recorder.read_only_path().is_some()
            || (!attached
                && !paste_pending
                && !plugin_pending
                && next.app.chat_is_idle()
                && next.app.input.is_empty()
                && next.inflight.is_none()
                && (next.app.history.is_empty() || next.recorder.active_path().is_some()))
        {
            next.wind_down("resume");
            self.inherit_plugin_refresh(next.plugin_refresh.take());
            // Only a read-only resume can retire with a job in flight. Keep
            // the completion, not the borrowed transcript or another writer.
            if plugin_pending {
                self.inherit_plugin_results(next.plugin_rx);
            }
        } else {
            peers.push(next);
        }
        for peer in peers {
            self.show_peer(peer);
        }
        self.sync_git_branch();
        self.sync_secrets();
        self.sync_setting_availability();
        self.sync_image_policy();
        self.note_user_activity();
        self.update_status_times();
        self.after_iteration();
        self.term.exit_overlay()?;
        self.repaint_active_view()?;
        self.frame.schedule_frame();
        Ok(())
    }

    fn finish_chat_open(
        &mut self,
        target: Focus,
        peers: &mut Vec<Self>,
        prompt: &SystemPromptFlags,
        plugins: LoadedPlugins,
    ) -> Result<Option<Self>, String> {
        if self.app.view == View::AgentCenter && !self.app.finish_center_open() {
            return Ok(None);
        }
        self.follower = None;
        self.take_chat(target, peers, prompt, plugins).map(Some)
    }

    fn take_chat(
        &self,
        target: Focus,
        peers: &mut Vec<Self>,
        prompt: &SystemPromptFlags,
        plugins: LoadedPlugins,
    ) -> Result<Self, String> {
        let session = match target {
            Focus::Live(id) => {
                let index = peers
                    .iter()
                    .position(|chat| chat.recorder.conversation_id() == id)
                    .ok_or("Chat no longer open — pick it again")?;
                return Ok(peers.remove(index));
            }
            Focus::Fork(rollout) => Some(StartupSession::Fork(rollout)),
            Focus::Saved(loaded) => {
                if let Some(index) = peers
                    .iter()
                    .position(|chat| chat.recorder.conversation_id() == loaded.rollout.meta.id)
                {
                    return Ok(peers.remove(index));
                }
                Some(StartupSession::Load(loaded))
            }
            Focus::New => None,
        };
        let startup = Startup {
            session,
            prompt: None,
            // A sibling may have saved a stricter mode since this gate opened.
            // Only the actual launch flag outranks the environment and file.
            permission_mode: self.permissions.cli_mode,
            print: None,
            system_prompt: prompt.clone(),
        };
        Self::assemble(
            Screen::Parked(Box::new(InlineViewport::headless())),
            startup,
            None,
            None,
            Some((self, plugins)),
        )
        .map_err(|err| format!("Couldn't open chat: {err}"))
    }
}
