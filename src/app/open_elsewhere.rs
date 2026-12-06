//! The notice a conversation open in another app shows in place of the
//! composer — the read-only view's pure half. See
//! `docs/sessions/session-lock.md`.
//!
//! Another process holds the conversation's lock (`crate::session_lock`), so
//! the transcript on screen is a snapshot this app may read but never write.
//! The notice is a page like `/discord`'s — **no text entry**, every key
//! owned while it shows, the hardware cursor hidden on its seat — over a
//! grammar of its own: retry, fork, a new chat, quit. Whether a retry finds
//! the lock free is the boundary's question, so `r` only asks it; the other
//! keys decide here.

use super::*;

/// The notice's title row — codex's words.
pub const OPEN_ELSEWHERE_TITLE: &str = "This conversation is open in another app";

/// The line under the title: what to do about it.
pub const OPEN_ELSEWHERE_BODY: &str = "Close it there and press R to continue here.";

/// The toast a retry that found the lock still held raises — where codex
/// re-reads in silence, a key that seems to do nothing reads as a broken key.
pub const STILL_OPEN_ELSEWHERE_NOTICE: &str = "Still open in another app";

/// The toast a fork raises: the transcript on screen does not change, so
/// it says what happened to the conversation.
pub const FORKED_OPEN_ELSEWHERE_NOTICE: &str = "Continuing here as a new conversation";

/// The notice's state (`None` on [`App`] while the conversation is ours).
/// Empty: its words are consts, and the file it is about is the boundary's
/// to keep — the recorder that may not write it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpenElsewhere;

impl App {
    /// Show the notice in place of the composer. Abandons the `?` band, the
    /// palette and the pickers that share the composer — every page's open
    /// rule — and leaves the draft where it is, hidden until the composer
    /// returns.
    pub fn show_open_elsewhere(&mut self) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.open_elsewhere = Some(OpenElsewhere);
    }

    /// Keys while the notice is up. Owns **every** key (routed near the top
    /// of [`on_key`]): `r` asks the boundary to retry and keeps the notice,
    /// `f` forks — the composer comes back over the snapshot, now a new
    /// conversation — Esc leaves for a new chat (`/clear`'s path), `q` and
    /// Ctrl+C quit, Ctrl+O and Ctrl+D open the two overlays over the
    /// snapshot, and the rest do nothing: there is no field to take them.
    ///
    /// [`on_key`]: App::on_key
    pub(super) fn on_key_open_elsewhere(&mut self, key: KeyEvent) -> Action {
        if let Some(action) = self.on_key_overlay_toggle(key) {
            return action;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if control && key.code == KeyCode::Char('c') {
            // Nothing visible to clear first: the draft is hidden.
            return Action::Quit;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return Action::None;
        }
        match key.code {
            KeyCode::Char('r' | 'R') => Action::RetryOpenElsewhere,
            KeyCode::Char('f' | 'F') => {
                self.open_elsewhere = None;
                Action::ForkOpenElsewhere
            }
            KeyCode::Esc => {
                // `/clear`'s effect, which ends the notice with the
                // conversation it was about.
                self.clear_conversation();
                Action::Clear
            }
            KeyCode::Char('q' | 'Q') => Action::Quit,
            _ => Action::None,
        }
    }
}
