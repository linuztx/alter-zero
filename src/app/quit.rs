//! The quit confirmation: quitting while another conversation is running
//! asks first. See `docs/sessions/background-conversations.md` *Quitting*.
//!
//! The `/archive` confirmation's shape ([`super::archive`]): a
//! composer-replacing page with **no text entry**, two rows that are the two
//! answers, the safe one first and highlighted, the hardware cursor hidden
//! while its seat tracks the `❯`, every key owned while open. Every way to
//! quit that a user asks for goes through [`App::quit_or_ask`]; stdin closing
//! still quits at once, at the boundary.

use super::*;

/// The page's two answers, in the order they list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuitChoice {
    /// Keep the app running: the page closes and nothing changes.
    Stay,
    /// Stop every conversation and quit.
    Quit,
}

impl QuitChoice {
    /// The rows, in order: Stay first, so an Enter straight away changes
    /// nothing.
    pub const ALL: [Self; 2] = [Self::Stay, Self::Quit];
}

/// The open quit confirmation's state (`None` on [`App`] when closed): which
/// answer the `❯` sits on. Nothing else — the count in its question is
/// derived from the boundary's report on every frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuitConfirm {
    /// Index of the highlighted row within [`QuitChoice::ALL`].
    pub selected: usize,
}

impl App {
    /// How many background conversations have work under way — what a quit
    /// would stop. Idle ones don't count: they are saved, and quitting loses
    /// nothing of theirs.
    #[must_use]
    pub fn running_conversations(&self) -> usize {
        self.background_conversations
            .iter()
            .filter(|conversation| conversation.running)
            .count()
    }

    /// A quit the user asked for — Ctrl+C or Esc on an empty composer,
    /// `/quit`, the open-elsewhere notice's — happens at once, unless another
    /// conversation is running: then the confirmation asks first.
    pub(super) fn quit_or_ask(&mut self) -> Action {
        if self.running_conversations() == 0 {
            return Action::Quit;
        }
        self.open_quit_confirm();
        Action::None
    }

    /// Open the quit confirmation, the highlight on Stay. Abandons any `?`
    /// band / palette / file picker and a primed backtrack — every page's
    /// open rule.
    pub fn open_quit_confirm(&mut self) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.quit_confirm = Some(QuitConfirm::default());
    }

    /// Dismiss the page (an answer, Esc or Ctrl+C): what it covered returns.
    pub fn close_quit_confirm(&mut self) {
        self.quit_confirm = None;
    }

    /// The highlighted answer, if the page is open.
    #[must_use]
    pub fn highlighted_quit_choice(&self) -> Option<QuitChoice> {
        let confirm = self.quit_confirm.as_ref()?;
        QuitChoice::ALL.get(confirm.selected).copied()
    }

    /// Keys while the quit confirmation is open — the `/archive` page's
    /// grammar. Owns **every** key (routed near the top of [`on_key`]): ↑/↓
    /// move wrapping at the ends, Home/End jump, a digit jumps to its row
    /// **and picks it**, Enter picks the highlighted row, Esc and Ctrl+C
    /// close as Stay does — Ctrl+C closes a page rather than quit. An answer
    /// closes the page; only Quit reaches the loop.
    ///
    /// [`on_key`]: App::on_key
    pub(super) fn on_key_quit_confirm(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_quit_confirm();
            return Action::None;
        }
        let len = QuitChoice::ALL.len();
        let Some(confirm) = self.quit_confirm.as_mut() else {
            return Action::None;
        };
        let picked = match key.code {
            KeyCode::Up => {
                confirm.selected = wrap_step(confirm.selected, len, -1);
                None
            }
            KeyCode::Down => {
                confirm.selected = wrap_step(confirm.selected, len, 1);
                None
            }
            KeyCode::Home => {
                confirm.selected = 0;
                None
            }
            KeyCode::End => {
                confirm.selected = len.saturating_sub(1);
                None
            }
            KeyCode::Enter => QuitChoice::ALL.get(confirm.selected).copied(),
            KeyCode::Char(c @ '1'..='9')
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                QuitChoice::ALL.get((c as usize) - ('1' as usize)).copied()
            }
            KeyCode::Esc => Some(QuitChoice::Stay),
            _ => None,
        };
        match picked {
            Some(choice) => {
                self.close_quit_confirm();
                match choice {
                    QuitChoice::Stay => Action::None,
                    QuitChoice::Quit => Action::Quit,
                }
            }
            None => Action::None,
        }
    }
}
