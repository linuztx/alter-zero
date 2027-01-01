//! Persistent mode's switch, its palette row and its toast
//! (`docs/llm/persistent-mode.md`). The note a turn opens with is
//! `app/mode_notes.rs`'s.

use super::*;
use crate::mode_notes::{self, Mode};

/// What the mode is for, codex's words for it: the palette row's description
/// and the reason the toast gives.
const PURPOSE: &str = "Keep working on long-running tasks";

/// Why the mode does not come on with the **Tools** setting off, as `/goal`
/// has it of a goal.
const TOOLS_OFF: &str = "Persistent mode needs tools. Turn on Tools in /settings";

impl App {
    /// Whether the conversation runs in persistent mode, from its next turn
    /// on while one is running. With the **Tools** setting off none does: the
    /// model is offered nothing to work or to wait with, so the mode is put
    /// aside until they are back.
    #[must_use]
    pub fn is_persistent(&self) -> bool {
        self.settings.tools && self.left_persistent()
    }

    /// Whether the mode was left on, whether or not a turn can run in it now.
    fn left_persistent(&self) -> bool {
        self.thinking.as_ref().is_some_and(|state| state.persistent)
    }

    /// Put the mode where the boundary restored it (a resumed or forked
    /// conversation's own). Never on for a model that does not list it, or
    /// is not known to ([`hold_persistent`](Self::hold_persistent)).
    pub fn set_persistent(&mut self, on: bool) {
        self.persistent_held = false;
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
        let owes = |state: &ThinkingState| state.support.owes_instructions();
        self.is_persistent() && self.thinking.as_ref().is_some_and(owes)
    }

    /// Whether the listing has something to say that the next turn opens on:
    /// whether its model has the mode at all, while that is
    /// [held](Self::hold_persistent), or what the model is told in it. A
    /// conversation told that already opens on no more of it, whatever this
    /// session has read, unless it works to a deadline: that was an earlier
    /// turn's, and how long the next one has is the listing's to say.
    #[must_use]
    pub fn awaits_persistent(&self) -> bool {
        self.persistent_held && self.settings.tools
            || self.owes_persistent_instructions()
                && (!mode_notes::told(&self.history, Mode::Persistent)
                    || mode_notes::deadline(&self.history).is_some())
    }

    /// Whether the conversation is in the mode, or was left in it and waits
    /// for its tools ([`is_persistent`](Self::is_persistent)) or to hear that
    /// its model has it ([`hold_persistent`](Self::hold_persistent)).
    #[must_use]
    pub fn wants_persistent(&self) -> bool {
        self.left_persistent() || self.persistent_held
    }

    /// Hold the mode for a conversation left in it, while a listing is on its
    /// way that will say whether the model has it: one out of the environment,
    /// of which no file says anything, or one picked from a list an older build
    /// kept. The answer settles it ([`App::set_thinking`]), and so does
    /// anything the user chooses first; one that never comes is the boundary's
    /// to end it over. Nothing is held of a model that is known.
    pub fn hold_persistent(&mut self, held: bool) {
        let unsaid = self
            .thinking
            .as_ref()
            .is_none_or(|state| state.support.can_persist.is_none());
        self.persistent_held = held && unsaid;
    }

    /// `/persistent`: switch the mode and hand the loop
    /// [`Action::SetPersistent`]. Its row exists only while the model lists
    /// the mode, so anywhere else this is a no-op, as a speed tier's is.
    pub(super) fn toggle_persistent(&mut self) -> Action {
        if !self.can_persist() {
            return Action::None;
        }
        if !self.settings.tools {
            return Action::Toast(TOOLS_OFF.into());
        }
        self.set_persistent(!self.is_persistent());
        Action::SetPersistent
    }

    /// The toast a switch ends in: `Persistent mode: on — …`, what the mode
    /// is for — or, with a turn's request `under_way` in what it opened in,
    /// that the switch waits for the next one. A turn whose request has yet to
    /// go out takes it along.
    #[must_use]
    pub fn persistent_notice(&self, under_way: bool) -> String {
        match (self.is_persistent(), under_way) {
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
