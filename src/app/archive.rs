//! The `/archive` confirmation: put the conversation away and start a new
//! one, asked first. See `docs/sessions/archive.md`.
//!
//! The `/export` page's shape ([`super::export`]): a composer-replacing page
//! with **no text entry**, two rows that are the two answers, the hardware
//! cursor hidden while its seat tracks the highlighted `❯`, every key owned
//! while open. The pure side asks and answers; the boundary moves the file
//! and, once it has, wipes the conversation through
//! [`App::conversation_archived`] (`tui::actions`).

use super::*;

/// The toast `/archive` answers with when the user has said nothing yet —
/// `/fork`'s rule: a conversation with no input of the user's never lists in
/// `/resume`, so it could not be found in the archive either.
pub const ARCHIVE_EMPTY_NOTICE: &str = "Nothing to archive";

/// The toast that confirms the archive, once the boundary has moved the
/// file and the new conversation has begun.
pub const ARCHIVED_NOTICE: &str = "Conversation archived — restore it from /resume";

/// The page's two answers, in the order they list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArchiveChoice {
    /// Keep the conversation: the page closes and nothing changes.
    Keep,
    /// Archive it and start a new one.
    Archive,
}

impl ArchiveChoice {
    /// The rows, in order: No first, so an Enter straight after `/archive`
    /// keeps the conversation.
    pub const ALL: [Self; 2] = [Self::Keep, Self::Archive];

    /// The row's label, the answer to the page's question.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Keep => "No, don't archive",
            Self::Archive => "Yes, archive",
        }
    }
}

/// The open `/archive` confirmation's state (`None` on [`App`] when
/// closed): which answer the `❯` sits on. Nothing else — the rows are a
/// const, and the warning is derived from the turn state on every frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchiveConfirm {
    /// Index of the highlighted row within [`ArchiveChoice::ALL`].
    pub selected: usize,
}

impl App {
    /// Open the `/archive` confirmation, the highlight on No. Abandons any
    /// `?` band / palette / file picker (they share the composer the page
    /// takes over) — every picker's open rule.
    pub fn open_archive_confirm(&mut self) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.archive_confirm = Some(ArchiveConfirm::default());
    }

    /// Dismiss the page (an answer, Esc or Ctrl+C): the composer returns.
    /// No view change — it was never an overlay.
    pub fn close_archive_confirm(&mut self) {
        self.archive_confirm = None;
    }

    /// The highlighted answer, if the page is open.
    #[must_use]
    pub fn highlighted_archive_choice(&self) -> Option<ArchiveChoice> {
        let confirm = self.archive_confirm.as_ref()?;
        ArchiveChoice::ALL.get(confirm.selected).copied()
    }

    /// Keys while the `/archive` confirmation is open — the `/export` page's
    /// grammar. Owns **every** key (routed at the top of [`on_key`]): ↑/↓
    /// move wrapping at the ends, Home/End jump, a digit jumps to its row
    /// **and picks it**, Enter picks the highlighted row, Esc and Ctrl+C
    /// close as No does. An answer closes the page; only Yes reaches the
    /// loop with work to do.
    ///
    /// [`on_key`]: App::on_key
    pub(super) fn on_key_archive_confirm(&mut self, key: KeyEvent) -> Action {
        // Ctrl+C closes the page (never quits — the picker family's rule).
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_archive_confirm();
            return Action::CloseArchiveConfirm;
        }
        let len = ArchiveChoice::ALL.len();
        let Some(confirm) = self.archive_confirm.as_mut() else {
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
            KeyCode::Enter => ArchiveChoice::ALL.get(confirm.selected).copied(),
            // Digits jump to their absolute row and pick it (the `/export`
            // page's rule). A digit past the rows names nothing.
            KeyCode::Char(c @ '1'..='9')
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                ArchiveChoice::ALL
                    .get((c as usize) - ('1' as usize))
                    .copied()
            }
            KeyCode::Esc => Some(ArchiveChoice::Keep),
            _ => None,
        };
        match picked {
            Some(choice) => {
                self.close_archive_confirm();
                match choice {
                    ArchiveChoice::Keep => Action::CloseArchiveConfirm,
                    ArchiveChoice::Archive => Action::ArchiveConversation,
                }
            }
            None => Action::None,
        }
    }

    /// The boundary put the conversation away (`/archive`, after a Yes):
    /// wipe to a fresh slate exactly as `/clear` does — the history, the
    /// running turn's state, the queue, the shells and agents the loop is
    /// killing beside this. The boundary calls it only once the file has
    /// moved, so a move that fails leaves the conversation on screen.
    pub fn conversation_archived(&mut self) {
        self.clear_conversation();
    }
}
