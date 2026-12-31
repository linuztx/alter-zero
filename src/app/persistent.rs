//! Persistent mode's switch, its palette row and its toast
//! (`docs/llm/persistent-mode.md`). The note a turn opens with is
//! `app/mode_notes.rs`'s.

use super::*;
use crate::mode_notes::{self, Mode};

/// What the mode is for, codex's words for it: the palette row's description
/// and the reason the toast gives.
const PURPOSE: &str = "Keep working on long-running tasks";

impl App {
    /// Whether the conversation runs in persistent mode, from its next turn
    /// on while one is running.
    #[must_use]
    pub fn is_persistent(&self) -> bool {
        self.thinking.as_ref().is_some_and(|state| state.persistent)
    }

    /// Put the mode where the boundary restored it (a resumed or forked
    /// conversation's own). Never on for a model that does not list it.
    pub fn set_persistent(&mut self, on: bool) {
        let on = on && self.can_persist();
        if let Some(state) = self.thinking.as_mut() {
            state.persistent = on;
        }
    }

    /// Whether the active model lists the mode.
    fn can_persist(&self) -> bool {
        self.thinking
            .as_ref()
            .is_some_and(|state| state.support.can_persist == Some(true))
    }

    /// Whether the conversation is in the mode without this session having
    /// read what its model is told in it, which the boundary then asks the
    /// listing for ([`ReasoningSupport::owes_instructions`]).
    #[must_use]
    pub fn owes_persistent_instructions(&self) -> bool {
        self.thinking
            .as_ref()
            .is_some_and(|state| state.persistent && state.support.owes_instructions())
    }

    /// Whether that is something the next turn opens on: one the conversation
    /// was told already opens on no more, whatever this session has read.
    #[must_use]
    pub fn awaits_persistent_instructions(&self) -> bool {
        self.owes_persistent_instructions() && !mode_notes::told(&self.history, Mode::Persistent)
    }

    /// `/persistent`: switch the mode and hand the loop
    /// [`Action::SetPersistent`]. Its row exists only while the model lists
    /// the mode, so anywhere else this is a no-op, as a speed tier's is.
    pub(super) fn toggle_persistent(&mut self) -> Action {
        if !self.can_persist() {
            return Action::None;
        }
        self.set_persistent(!self.is_persistent());
        Action::SetPersistent
    }

    /// The toast a switch ends in: `Persistent mode: on — …`, what the mode
    /// is for — or, while a turn runs in what it opened in, that the switch
    /// waits for the next one.
    #[must_use]
    pub fn persistent_notice(&self) -> String {
        match (self.is_persistent(), self.turn_active()) {
            (true, false) => format!("Persistent mode: on — {PURPOSE}"),
            (false, false) => "Persistent mode: off".to_string(),
            (true, true) => "Persistent mode: on, from the next turn".to_string(),
            (false, true) => "Persistent mode: off, from the next turn".to_string(),
        }
    }

    /// The palette's row for the mode: there only while the model lists it,
    /// and never in an agent's view, since the main conversation alone can
    /// run in it.
    pub(super) fn persistent_command(&self) -> Option<SlashCommand> {
        if !self.can_persist() || self.agent_view.is_some() {
            return None;
        }
        let does = if self.is_persistent() {
            "Turn persistent mode off"
        } else {
            PURPOSE
        };
        Some(SlashCommand::builtin(
            "persistent",
            does,
            CommandEffect::Persistent,
        ))
    }
}
