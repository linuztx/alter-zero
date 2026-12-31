//! Persistent mode's switch and the note a turn opens with
//! (`docs/llm/persistent-mode.md`). What the notes say is
//! `crate::persistent`.

use super::*;
use crate::persistent;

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
        self.owes_persistent_instructions() && !persistent::told(&self.history)
    }

    /// `/persistent`: switch the mode and hand the loop
    /// [`Action::SetPersistent`]. Its row exists only while the model lists
    /// the mode, so anywhere else this is a no-op, as a speed tier's is.
    pub(super) fn toggle_persistent(&mut self) -> Action {
        if !self.can_persist() {
            return Action::None;
        }
        let on = !self.is_persistent();
        self.set_persistent(on);
        Action::SetPersistent(on)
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

    /// Tell the conversation what the mode is now, if it was last told
    /// otherwise: the instructions, or the line that takes them back. Called
    /// as a turn opens, before its message is recorded, and again as its
    /// request is derived, for the turns that open on none.
    pub fn sync_persistent_note(&mut self) {
        let on = self.is_persistent();
        if on != persistent::told(&self.history) {
            self.record_persistent_note(on);
        }
    }

    /// Say the mode went `on`, or off, at the end of the conversation — with
    /// nothing inline: the toast and the footer say so to the user, and the
    /// Ctrl+O transcript shows what the model was told.
    fn record_persistent_note(&mut self, on: bool) {
        let record = self
            .thinking
            .as_ref()
            .and_then(|state| state.support.persistent_instructions.as_deref());
        let (label, text) = persistent::note(on, record);
        self.record_hook_note(label, &text, None);
    }

    /// Put the instructions back behind a background summary that took them
    /// from the turn it landed in (`docs/context/background-compaction.md`):
    /// `told` is whether that turn had them. It runs on in the mode it opened
    /// in, whatever the switch says by now.
    pub(super) fn restate_persistent_note(&mut self, told: bool) {
        if told && !persistent::told(&self.history) {
            self.record_persistent_note(true);
        }
    }

    /// Take back the note that the message just removed came with, so an
    /// undone or rewound conversation is what it was before that message. The
    /// next turn says it again, if it still holds.
    pub(super) fn withdraw_persistent_note(&mut self) {
        if self.history.last().is_some_and(persistent::is_note) {
            self.history.pop();
        }
    }
}
