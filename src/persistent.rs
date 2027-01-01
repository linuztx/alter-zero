//! What a conversation is told about persistent mode: the instructions it
//! works by while the mode is on, the ones that take their place, and the line
//! that takes them back. When they are said is `app/mode_notes.rs`'s. See
//! `docs/llm/persistent-mode.md` *What the model is told*.

use crate::context::internal_context;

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
/// its deadline, which either renews itself every twelve hours and so never
/// arrives, or is a day a year ahead.
const ONLY_IN_CODEX: [&str; 3] = [
    "`update_up_next`",
    "system-provided deadline",
    "task deadline is",
];

/// How a record's text names codex's own tools. A paragraph that uses one only
/// [`WHEN_AVAILABLE`] holds here as well.
const CODEX_TOOLS: [&str; 2] = ["`functions.", "`clock."];
const WHEN_AVAILABLE: &str = "when available";

/// What instructions open on where the conversation already works by others,
/// which it still carries.
const REPLACES: &str = "These persistent mode instructions replace all earlier persistent mode \
     instructions.";

/// What takes them back: said rather than left out, since the conversation
/// still carries them.
const TAKEN_BACK: &str = "Persistent mode is off for this conversation and its instructions no \
     longer apply. Work as you did before it: do what the user asks, then end your turn. The \
     `sleep` tool is gone.";

/// The model's own instructions for the mode, from the text of its `record`,
/// as far as they hold in this app. `None` for a text that works through
/// codex's tools: how it waits and what it says meanwhile is what the mode is.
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
    let needs_codex = |paragraph: &&str| {
        CODEX_TOOLS.iter().any(|tool| paragraph.contains(tool))
            && !paragraph.contains(WHEN_AVAILABLE)
    };
    if kept.iter().any(needs_codex) {
        return None;
    }
    let text = kept.join("\n\n");
    (!text.is_empty()).then_some(text)
}

/// What the model works by while the mode is on. `record` is what its own
/// record has it told, once this session has read that; without it, the app's
/// own instructions do.
fn instructions(record: Option<&str>) -> String {
    let text = record
        .and_then(own_instructions)
        .unwrap_or_else(|| INSTRUCTIONS.trim_end().into());
    format!("{text}\n\n{LIMITS}")
}

fn wrapped(text: &str) -> String {
    internal_context("persistent_mode", text)
}

/// The note that says the mode is `on`, with the [`instructions`] of it, or
/// off.
pub(crate) fn note(on: bool, record: Option<&str>) -> String {
    if on {
        wrapped(&instructions(record))
    } else {
        wrapped(TAKEN_BACK)
    }
}

/// The note that puts the instructions of the model's own `record` in the
/// place of `told`, the note the conversation works by. `None` where that one
/// has them already.
pub(crate) fn replacement(told: &str, record: &str) -> Option<String> {
    let instructions = instructions(Some(record));
    let note = wrapped(&format!("{REPLACES}\n\n{instructions}"));
    (told != wrapped(&instructions) && told != note).then_some(note)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_are_wrapped_as_the_apps_own_words() {
        // The goal's wrapper, naming this source: a user message the user did
        // not write has to say so.
        for on in [true, false] {
            let text = note(on, None);
            assert!(
                text.starts_with("<alter_zero_internal_context source=\"persistent_mode\">\n"),
                "{text}"
            );
            assert!(text.ends_with("\n</alter_zero_internal_context>"), "{text}");
        }
    }

    #[test]
    fn the_instructions_name_the_tool_the_mode_waits_with() {
        let text = note(true, None);
        assert!(text.contains("Persistent mode is on"), "{text}");
        assert!(
            text.contains(&format!("`{}`", crate::llm::sleep::SLEEP_TOOL_NAME)),
            "{text}"
        );
        // Every request of the conversation carries them.
        assert!(crate::tokens::estimate(&text) < 700, "{}", text.len());
        let text = note(false, None);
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
        let text = note(true, Some(RECORD));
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
        let text = note(true, Some(RECORD));
        for codex in ["update_up_next", "Up Next", "deadline"] {
            assert!(!text.contains(codex), "{codex:?} is still in {text}");
        }
    }

    #[test]
    fn a_date_the_work_is_due_by_is_left_out_as_well() {
        // The shape of it in the records of the models that have no word of
        // the mode among their levels yet: a day a year ahead.
        let dated = format!("{RECORD}\n\nThe task deadline is 2027-12-31 23:59:59 UTC.");
        assert_eq!(note(true, Some(&dated)), note(true, Some(RECORD)));
    }

    #[test]
    fn a_text_that_works_through_codexs_tools_leaves_the_apps_own() {
        // Those same records: what is said while work remains goes through a
        // tool no model is offered here, and the wait has another name. Taking
        // those paragraphs out would take the point with them.
        let ours = note(true, None);
        for counts_on in [
            "Because a `final` answer ends the turn, use `functions.send_user_message_async` \
             to deliver answers while useful work remains.",
            "You can use `clock.sleep` to wait for external events and conditions to change.",
        ] {
            let record = format!("## Overview\n\nYou are now in persistent mode.\n\n{counts_on}");
            assert_eq!(note(true, Some(&record)), ours, "{counts_on:?}");
        }
    }

    #[test]
    fn a_record_with_nothing_usable_leaves_the_apps_own() {
        let ours = note(true, None);
        assert!(ours.contains(LIMITS), "{ours}");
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
