//! `/persistent` in the session's state (`docs/llm/persistent-mode.md`): the
//! toggle, and the notes that tell the model of it. The rules are
//! `llm::persistent`'s; this reads the conversation they apply to and records
//! what they answer. Built from the speed tiers' half of `app::mod`, and its
//! notes from `app::goal`'s.

use super::*;
use crate::llm::persistent::{OwedNote, notes_owed, notes_to_restate};

/// The cell-less notes of `items`, as `(label, text)`.
fn notes<'a>(
    items: impl IntoIterator<Item = &'a HistoryItem>,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    items.into_iter().filter_map(|item| match item {
        HistoryItem::HookNote(note) => Some((note.label.as_str(), note.text.as_str())),
        _ => None,
    })
}

impl App {
    /// Inject the active model's persistent mode (a `/model` switch, the
    /// startup seed, a resume or the capability probe) — `None` for a model
    /// that does not offer it, which takes `/persistent` out of the palette.
    pub fn set_persistent(&mut self, persistent: Option<PersistentState>) {
        self.persistent = persistent;
    }

    /// Whether the session has persistent mode on.
    #[must_use]
    pub fn persistent_on(&self) -> bool {
        self.persistent.as_ref().is_some_and(|state| state.on)
    }

    /// `/persistent`: turn the mode on, or back off, and hand the loop the
    /// state it moved to. The row exists only while the model offers the
    /// mode, so a state that is gone is a no-op, as a tier's is.
    pub(super) fn toggle_persistent(&mut self) -> Action {
        match self.persistent.as_mut() {
            Some(state) => {
                state.on = !state.on;
                Action::SetPersistent(state.on)
            }
            None => Action::None,
        }
    }

    /// A thinking level was chosen, or the conversation cleared: the mode
    /// ends. Whether it was on.
    pub(super) fn leave_persistent(&mut self) -> bool {
        let was_on = self.persistent_on();
        if let Some(state) = self.persistent.as_mut() {
            state.on = false;
        }
        was_on
    }

    /// The toast that confirms a toggle: the level's own line where the
    /// model's record gave one, as a speed tier's repeats its own.
    #[must_use]
    pub fn persistent_notice(&self) -> String {
        match self.persistent.as_ref().filter(|state| state.on) {
            Some(state) if !state.support.description.is_empty() => {
                format!("Persistent mode: on — {}", state.support.description)
            }
            Some(_) => "Persistent mode: on".to_string(),
            None => "Persistent mode: off".to_string(),
        }
    }

    /// Record what the turn about to open must be told: the mode's
    /// instructions once, their withdrawal once it is off, and the turn's
    /// deadline. Called before the user's message is recorded, so that stays
    /// the last thing the model reads.
    pub fn note_persistent_turn(&mut self) {
        let owed = notes_owed(
            self.persistent.as_ref(),
            notes(crate::context::in_context(&self.history)),
            self.unix_clock.map(|clock| clock()),
        );
        self.record_owed(owed);
    }

    /// A compaction at `marker` put the notes before it out of the context:
    /// put back the ones still in force. One made between turns
    /// (`mid_turn` false) leaves the deadline to the next turn.
    pub(super) fn restate_persistent(&mut self, marker: usize, mid_turn: bool) {
        let HistoryItem::Compaction(compaction) = &self.history[marker] else {
            return;
        };
        let cut = marker - compaction.kept.min(marker);
        let kept: Vec<_> = notes(&self.history[cut..marker]).collect();
        let owed = notes_to_restate(notes(&self.history[..marker]), mid_turn)
            .into_iter()
            .filter(|note| !kept.contains(&(note.label, note.text.as_str())))
            .collect();
        self.record_owed(owed);
    }

    fn record_owed(&mut self, owed: Vec<OwedNote>) {
        for note in owed {
            self.record_hook_note(note.label, &note.text, None);
        }
    }
}
