//! What the model is told of the session's modes: persistent mode
//! (`docs/llm/persistent-mode.md`) and codex's `ultra` (`docs/llm/ultra.md`).
//! The words and the rules are `llm::persistent`'s and `llm::ultra`'s; this
//! reads the conversation they apply to and records what they answer, as
//! cell-less notes, `app::goal`'s way. Nothing is tracked: what the context
//! holds is what the model knows.

use super::*;
use crate::llm::persistent::{OwedNote, notes_owed, notes_to_restate};
use crate::llm::ultra;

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
    /// Whether the thinking level has the model hand work to subagents
    /// unasked. Persistent mode stands in for the level under it, so not
    /// while that is on.
    #[must_use]
    pub fn delegates(&self) -> bool {
        !self.persistent_on()
            && self
                .thinking
                .as_ref()
                .is_some_and(|state| state.support.delegates(state.mode))
    }

    /// Record what the turn about to open must be told: a mode's
    /// instructions once, their withdrawal once it is off, and a persistent
    /// turn's deadline. Called before the user's message is recorded, so that
    /// stays the last thing the model reads.
    pub fn note_turn_modes(&mut self) {
        let held = || notes(crate::context::in_context(&self.history));
        let mut owed: Vec<OwedNote> = ultra::note_owed(self.delegates(), held())
            .into_iter()
            .collect();
        owed.extend(notes_owed(
            self.persistent.as_ref(),
            held(),
            self.unix_clock.map(|clock| clock()),
        ));
        self.record_owed(owed);
    }

    /// A compaction at `marker` put the notes before it out of the context:
    /// put back the ones still in force. One made between turns
    /// (`mid_turn` false) leaves the deadline to the next turn.
    pub(super) fn restate_modes(&mut self, marker: usize, mid_turn: bool) {
        let HistoryItem::Compaction(compaction) = &self.history[marker] else {
            return;
        };
        let cut = marker - compaction.kept.min(marker);
        let kept: Vec<_> = notes(&self.history[cut..marker]).collect();
        let held = || notes(&self.history[..marker]);
        let owed = ultra::note_to_restate(held())
            .into_iter()
            .chain(notes_to_restate(held(), mid_turn))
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
