//! What a conversation is told about persistent mode: the instructions it
//! works by while the mode is on, the line that takes them back, and which of
//! the two it heard last. The switch and the turns that carry them are
//! `app/persistent.rs`. See `docs/llm/persistent-mode.md` *What the model is
//! told*.

use crate::app::HistoryItem;
use crate::context::{internal_context, replayed_items};

/// What the model works by while the mode is on, where its own record says
/// nothing: every section of this app's own but the last, [`LIMITS`].
const INSTRUCTIONS: &str = include_str!("../prompts/persistent.md");

/// What the note ends on, whoever wrote the rest: longer work, but no wider a
/// licence.
const LIMITS: &str = "This mode changes how long you work, never what you may do: whatever \
     needed the user's approval before still does.";

/// The longest text of a record's that is taken: six times today's.
const INSTRUCTIONS_MAX_BYTES: usize = 32 * 1024;

/// What a record's text names that only codex has, so that the paragraph about
/// it is left out: its Up Next line, set with a tool nothing here offers, and
/// its deadline, which renews itself every twelve hours and so never arrives.
const ONLY_IN_CODEX: [&str; 2] = ["`update_up_next`", "system-provided deadline"];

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

/// The model's own instructions for the mode, from the text of its `record`,
/// as far as they hold in this app.
fn own_instructions(record: &str) -> Option<String> {
    if record.len() > INSTRUCTIONS_MAX_BYTES {
        return None;
    }
    let holds = |paragraph: &&str| !ONLY_IN_CODEX.iter().any(|only| paragraph.contains(only));
    let kept: Vec<&str> = record
        .trim()
        .split("\n\n")
        .map(str::trim_end)
        .filter(holds)
        .collect();
    let text = kept.join("\n\n");
    (!text.is_empty()).then_some(text)
}

/// The label and the text of the note that says the mode went `on`, or off.
/// `record` is what the model's own record has it told in the mode, once this
/// session has read that; without it, the app's own instructions do.
pub(crate) fn note(on: bool, record: Option<&str>) -> (&'static str, String) {
    let (label, text) = if on {
        let instructions = record
            .and_then(own_instructions)
            .unwrap_or_else(|| INSTRUCTIONS.trim_end().into());
        (PERSISTENT_ON_LABEL, format!("{instructions}\n\n{LIMITS}"))
    } else {
        (PERSISTENT_OFF_LABEL, TAKEN_BACK.into())
    };
    (label, internal_context("persistent_mode", &text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_are_wrapped_as_the_apps_own_words() {
        // The goal's wrapper, naming this source: a user message the user did
        // not write has to say so.
        for on in [true, false] {
            let (_, text) = note(on, None);
            assert!(
                text.starts_with("<alter_zero_internal_context source=\"persistent_mode\">\n"),
                "{text}"
            );
            assert!(text.ends_with("\n</alter_zero_internal_context>"), "{text}");
        }
    }

    #[test]
    fn the_instructions_name_the_tool_the_mode_waits_with() {
        let (label, text) = note(true, None);
        assert_eq!(label, PERSISTENT_ON_LABEL);
        assert!(text.contains("Persistent mode is on"), "{text}");
        assert!(
            text.contains(&format!("`{}`", crate::llm::sleep::SLEEP_TOOL_NAME)),
            "{text}"
        );
        // Every request of the conversation carries them.
        assert!(crate::tokens::estimate(&text) < 700, "{}", text.len());
        let (label, text) = note(false, None);
        assert_eq!(label, PERSISTENT_OFF_LABEL);
        assert!(text.contains("Persistent mode is off"), "{text}");
        assert!(text.contains("no longer apply"), "{text}");
    }

    /// A record's instructions in the live one's shape: sections of short
    /// paragraphs, two of them about what only codex has.
    const RECORD: &str = "## Overview\n\nYou are now in persistent mode.\n\n\
        The system-provided deadline refreshes every 12 hours. Do not rush.\n\n\
        Respect any time limit that the user sets. \n\n## Misc\n\n\
        Keep the turn open and use sleep between checks.\n\n\
        Call `update_up_next` before sleep. Clear Up Next when active work resumes.\n\n\
        ## Communication\n\n\
        Use `functions.send_message_to_user_async` when available, or commentary otherwise.\n";

    #[test]
    fn a_models_own_instructions_go_ahead_of_the_apps() {
        let (label, text) = note(true, Some(RECORD));
        assert_eq!(label, PERSISTENT_ON_LABEL);
        for said in [
            "## Overview\n\nYou are now in persistent mode.\n\nRespect any time limit",
            "use sleep between checks.\n\n## Communication",
            "or commentary otherwise.",
            LIMITS,
        ] {
            assert!(text.contains(said), "{said:?} is missing from {text}");
        }
        assert!(!text.contains(INSTRUCTIONS.trim()), "one or the other");
    }

    #[test]
    fn a_paragraph_about_what_only_codex_has_is_left_out() {
        // Its Up Next line, set with a tool no model is offered here, and its
        // deadline, which nothing here gives and which never arrives anyway.
        let (_, text) = note(true, Some(RECORD));
        for codex in ["update_up_next", "Up Next", "deadline"] {
            assert!(!text.contains(codex), "{codex:?} is still in {text}");
        }
    }

    #[test]
    fn a_record_with_nothing_usable_leaves_the_apps_own() {
        let ours = note(true, None);
        assert!(ours.1.contains(LIMITS), "{}", ours.1);
        let endless = "Keep at it. ".repeat(INSTRUCTIONS_MAX_BYTES / 12 + 1);
        for nothing in [
            "",
            " \n\n ",
            &endless,
            "Call `update_up_next` before sleep.",
        ] {
            assert_eq!(note(true, Some(nothing)), ours, "{} bytes", nothing.len());
        }
        assert_eq!(note(false, Some(RECORD)), note(false, None));
    }
}
