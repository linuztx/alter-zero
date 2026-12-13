//! The open-elsewhere notice: the conversation on screen is held by another
//! alter-zero, so it is shown read-only and this notice takes the composer's
//! seat. See `docs/sessions/session-lock.md`.
//!
//! A port of codex's `ReadOnlyThread::ExternalWriter` view. The page has **no
//! text entry** and owns every key once the startup review has had its say:
//! `r` asks the boundary to try the lock again, `f` to fork the conversation
//! into a copy of its own, `n` leaves it to its holder for a new
//! conversation (`/clear`'s), Esc opens the `/resume` picker (codex's command
//! center), ← returns to other live chats here, `q` and Ctrl+C quit,
//! and Ctrl+O / Ctrl+D still open the
//! transcript and the context — reading is what the view is for. Every other
//! key is swallowed, so nothing typed reaches the draft behind it.
//!
//! The lock is the boundary's (`src/tui/session_lock.rs`), so the boundary
//! shows the notice; nothing here takes it down but the conversation going —
//! a load, or `n`'s fresh slate: every way out of the read-only view leaves
//! this process a conversation it owns.

use super::*;

/// The notice's title, and what herdr says the pane waits on
/// (`docs/cli/herdr.md`) — codex's words.
pub const OPEN_ELSEWHERE_TITLE: &str = "This conversation is open in another app";

/// The toast a retry raises when the conversation is still held elsewhere,
/// over the transcript it re-read.
pub const STILL_OPEN_ELSEWHERE_NOTICE: &str = "Still open in another app";

/// The toast a fork confirms with: the copy is this process's from here on.
pub const FORKED_NOTICE: &str = "Forked into a new conversation";

/// The open notice's state (`None` on [`App`] when closed). Empty: the lock
/// and the path it guards are the boundary's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpenElsewhere;

impl App {
    /// Show the notice over the conversation just loaded read-only. Abandons
    /// any `?` band / palette / file picker (they share the composer the
    /// notice takes over) — every page's open rule. The draft stays, out of
    /// sight until the composer returns.
    pub fn show_open_elsewhere(&mut self) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.open_elsewhere = Some(OpenElsewhere);
    }

    /// Hold `text` — a message that cannot be sent into a conversation this
    /// process does not own, the `[PROMPT]` a `--continue "…"` named — in the
    /// composer instead, there when the composer returns (codex's
    /// `restore_user_message_to_composer`). After a draft, never over it.
    pub fn hold_in_composer(&mut self, text: &str) {
        let held = if self.input.is_empty() {
            text.to_string()
        } else {
            format!("{}\n{text}", self.input.text())
        };
        self.input.set_text(&held);
    }

    /// Keys while the notice is open — owns **every** key (routed in
    /// [`on_key`] right after the startup review): `r` retries, `f` forks,
    /// `n` clears to a new conversation as `/clear` does (the draft stays,
    /// the composer's again), Esc opens the `/resume` picker over it, `q` and
    /// Ctrl+C quit (no draft to clear first: it is out of sight), Ctrl+O and
    /// Ctrl+D open the two read-only views, and the rest — a chord on a
    /// letter included — do nothing.
    ///
    /// [`on_key`]: App::on_key
    pub(super) fn on_key_open_elsewhere(&mut self, key: KeyEvent) -> Action {
        if let Some(action) = self.on_key_overlay_toggle(key) {
            return action;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return Action::None;
        }
        match key.code {
            // There is no editable composer on this page. Don't strand a
            // running chat behind another process's read-only notice.
            KeyCode::Left if key.modifiers.is_empty() && !self.live_chats.is_empty() => {
                self.open_agent_center()
            }
            KeyCode::Char('r' | 'R') => Action::RetrySession,
            KeyCode::Char('f' | 'F') => Action::ForkSession,
            KeyCode::Char('n' | 'N') => {
                self.clear_conversation();
                Action::Clear
            }
            KeyCode::Char('q' | 'Q') => Action::Quit,
            KeyCode::Esc => Action::OpenResumePicker,
            _ => Action::None,
        }
    }
}
