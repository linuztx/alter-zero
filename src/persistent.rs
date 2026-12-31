//! What a conversation is told about persistent mode: the instructions it
//! works by while the mode is on, the line that takes them back, and which of
//! the two it heard last. The switch and the turns that carry them are
//! `app/persistent.rs`. See `docs/llm/persistent-mode.md` *What the model is
//! told*.

use crate::app::HistoryItem;
use crate::context::{internal_context, replayed_items};

/// What the model works by while the mode is on.
const INSTRUCTIONS: &str = include_str!("../prompts/persistent.md");

/// What takes them back: said rather than left out, since the conversation
/// still carries them.
const TAKEN_BACK: &str = "Persistent mode is off for this conversation and its instructions no \
     longer apply. Work as you did before it: do what the user asks, then end your turn. The \
     `sleep` tool is gone.";

/// The heading of the instructions in the Ctrl+O transcript, and what says
/// which of the two notes an item is.
pub(crate) const PERSISTENT_ON_LABEL: &str = "Persistent mode on";

/// The heading of the note that takes them back.
pub(crate) const PERSISTENT_OFF_LABEL: &str = "Persistent mode off";

/// What `item` says of the mode, when it is one of its two notes: that it
/// went on, or off.
fn says(item: &HistoryItem) -> Option<bool> {
    let HistoryItem::HookNote(note) = item else {
        return None;
    };
    match note.label.as_str() {
        PERSISTENT_ON_LABEL => Some(true),
        PERSISTENT_OFF_LABEL => Some(false),
        _ => None,
    }
}

/// Whether `item` is one of the mode's two notes.
pub(crate) fn is_note(item: &HistoryItem) -> bool {
    says(item).is_some()
}

/// Whether the conversation as the next request carries it says the mode is
/// on: the newest note still in it, none being off. One a compaction
/// summarized is gone — the summarizer never reads them.
pub(crate) fn told(history: &[HistoryItem]) -> bool {
    replayed_items(history)
        .rev()
        .find_map(says)
        .unwrap_or(false)
}

/// The label and the text of the note that says the mode went `on`, or off.
pub(crate) fn note(on: bool) -> (&'static str, String) {
    let (label, text) = if on {
        (PERSISTENT_ON_LABEL, INSTRUCTIONS.trim_end())
    } else {
        (PERSISTENT_OFF_LABEL, TAKEN_BACK)
    };
    (label, internal_context("persistent_mode", text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_are_wrapped_as_the_apps_own_words() {
        // The goal's wrapper, naming this source: a user message the user did
        // not write has to say so.
        for on in [true, false] {
            let (_, text) = note(on);
            assert!(
                text.starts_with("<alter_zero_internal_context source=\"persistent_mode\">\n"),
                "{text}"
            );
            assert!(text.ends_with("\n</alter_zero_internal_context>"), "{text}");
        }
    }

    #[test]
    fn the_instructions_name_the_tool_the_mode_waits_with() {
        let (label, text) = note(true);
        assert_eq!(label, PERSISTENT_ON_LABEL);
        assert!(text.contains("Persistent mode is on"), "{text}");
        assert!(
            text.contains(&format!("`{}`", crate::llm::sleep::SLEEP_TOOL_NAME)),
            "{text}"
        );
        // Every request of the conversation carries them.
        assert!(crate::tokens::estimate(&text) < 700, "{}", text.len());
        let (label, text) = note(false);
        assert_eq!(label, PERSISTENT_OFF_LABEL);
        assert!(text.contains("Persistent mode is off"), "{text}");
        assert!(text.contains("no longer apply"), "{text}");
    }
}
