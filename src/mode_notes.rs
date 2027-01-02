//! The notes that tell a conversation which modes it runs in, persistent mode
//! (`docs/llm/persistent-mode.md`) and a ChatGPT model's `ultra`
//! (`docs/llm/ultra.md`), and which of them it heard last. What they say is
//! `crate::persistent`'s and `crate::ultra`'s; the turns that carry them are
//! `app/mode_notes.rs`.

use crate::app::HistoryItem;
use crate::context::replayed_items;

/// A mode the model works by only once it is told, by a note as the mode goes
/// on and by another as it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// `/persistent`.
    Persistent,
    /// A ChatGPT model's `ultra`, which has it hand work to subagents.
    Delegation,
}

impl Mode {
    pub(crate) const ALL: [Self; 2] = [Self::Delegation, Self::Persistent];

    /// What heads the note that says the mode is on, or off, in the Ctrl+O
    /// transcript, and says which note an item is.
    pub(crate) const fn label(self, on: bool) -> &'static str {
        match (self, on) {
            (Self::Persistent, true) => "Persistent mode on",
            (Self::Persistent, false) => "Persistent mode off",
            (Self::Delegation, true) => "Automatic delegation on",
            (Self::Delegation, false) => "Automatic delegation off",
        }
    }
}

/// The mode `item` is a note of, whether it says on or off, and its words.
fn says(item: &HistoryItem) -> Option<(Mode, bool, &str)> {
    let HistoryItem::HookNote(note) = item else {
        return None;
    };
    Mode::ALL
        .into_iter()
        .flat_map(|mode| [(mode, true), (mode, false)])
        .find(|(mode, on)| note.label == mode.label(*on))
        .map(|(mode, on)| (mode, on, note.text.as_str()))
}

/// What heads the note that gives a turn in persistent mode its deadline
/// (`docs/llm/persistent-mode.md` *The time budget*).
pub(crate) const DEADLINE_LABEL: &str = "Task deadline";

/// What heads the one that takes back a deadline nothing can say anew.
pub(crate) const NO_DEADLINE_LABEL: &str = "Task deadline withdrawn";

/// What heads the note that says which of the user's messages were sent before
/// they could read the agent's last one (`docs/llm/persistent-mode.md` *Telling
/// the user*).
pub(crate) const CROSSED_LABEL: &str = "Sent before your message";

/// What `item` says of the deadline a persistent turn works to: the note that
/// gives it, or `Some(None)` where there is none any more. Whatever the mode
/// itself says takes back the time that was given before it.
fn says_of_deadline(item: &HistoryItem) -> Option<Option<&str>> {
    match item {
        HistoryItem::HookNote(note) if note.label == DEADLINE_LABEL => Some(Some(&note.text)),
        HistoryItem::HookNote(note) if note.label == NO_DEADLINE_LABEL => Some(None),
        _ => says(item)
            .is_some_and(|(mode, ..)| mode == Mode::Persistent)
            .then_some(None),
    }
}

/// Whether `item` is a note of a mode, or of the time it gives.
pub(crate) fn is_note(item: &HistoryItem) -> bool {
    says(item).is_some() || says_of_deadline(item).is_some()
}

/// The note the conversation works by in `mode`, as the next request carries
/// it: the newest one still in it, unless that says the mode is off. One a
/// compaction summarized is gone, since the summarizer never reads them.
pub(crate) fn in_force(history: &[HistoryItem], mode: Mode) -> Option<&str> {
    replayed_items(history)
        .rev()
        .filter_map(says)
        .find(|(of, ..)| *of == mode)
        .and_then(|(_, on, text)| on.then_some(text))
}

/// Whether the conversation was last told that `mode` is on. None being off.
pub(crate) fn told(history: &[HistoryItem], mode: Mode) -> bool {
    in_force(history, mode).is_some()
}

/// The note of the deadline the conversation works to, as the next request
/// carries it: the newest one said since the mode last spoke.
pub(crate) fn deadline(history: &[HistoryItem]) -> Option<&str> {
    replayed_items(history)
        .rev()
        .find_map(says_of_deadline)
        .flatten()
}

/// Whether the turn that is opening has its deadline already: nothing came
/// after that but what a turn opens on, its message and notes.
pub(crate) fn deadline_given(history: &[HistoryItem]) -> bool {
    let opening = |item: &&HistoryItem| match item {
        HistoryItem::HookNote(_) => true,
        HistoryItem::Message(message) => message.role.is_user(),
        _ => false,
    };
    let said = history.iter().rev().take_while(opening);
    said.filter_map(says_of_deadline)
        .next()
        .is_some_and(|deadline| deadline.is_some())
}
