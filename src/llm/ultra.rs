//! `ultra` — the thinking level that also hands work to subagents
//! (`docs/llm/ultra.md`).
//!
//! Codex lists `ultra` as the top rung of a ChatGPT model's ladder, and it is
//! a rung only on screen: the request carries the level the record names for
//! it (`ReasoningSupport::requested`), and what sets it apart is an
//! instruction to delegate without being asked. This module writes that
//! instruction and its withdrawal and decides when one is owed, read off the
//! conversation as its sibling [`super::persistent`] does. Pure.

use super::persistent::OwedNote;

/// The label of the [`crate::app::HookNote`] that turns delegation on or off
/// for the model.
pub const DELEGATION_NOTE_LABEL: &str = "Multi-agent mode";

/// Codex's words for the level, less what is not so here: a subagent of ours
/// launches no others, and the tool is `agent`.
const PROACTIVE: &str = include_str!("../../prompts/ultra_mode.md");

/// Codex's words for a level that is over.
const WITHDRAWN: &str =
    "Any earlier instruction enabling proactive multi-agent delegation no longer applies.";

fn note(body: &str) -> OwedNote {
    OwedNote {
        label: DELEGATION_NOTE_LABEL,
        text: format!("<multi_agent_mode>\n{}\n</multi_agent_mode>", body.trim()),
    }
}

/// The newest word on delegation among `held`, the `(label, text)` of a
/// context's notes, oldest first: whether it is in force.
fn told<'a>(held: impl IntoIterator<Item = (&'a str, &'a str)>) -> bool {
    let withdrawn = note(WITHDRAWN).text;
    held.into_iter()
        .filter(|(label, _)| *label == DELEGATION_NOTE_LABEL)
        .last()
        .is_some_and(|(_, text)| text != withdrawn)
}

/// What a turn must be told, given the notes its context already holds: the
/// instruction when the session delegates and the context does not say so,
/// its withdrawal when it is the other way round.
#[must_use]
pub fn note_owed<'a>(
    delegates: bool,
    held: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<OwedNote> {
    (told(held) != delegates).then(|| note(if delegates { PROACTIVE } else { WITHDRAWN }))
}

/// What a compaction must put back, given the notes from before it: the
/// instruction, when it was in force.
#[must_use]
pub fn note_to_restate<'a>(held: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<OwedNote> {
    told(held).then(|| note(PROACTIVE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(note: &OwedNote) -> (&str, &str) {
        (note.label, note.text.as_str())
    }

    #[test]
    fn delegation_is_told_once_and_withdrawn_once() {
        assert_eq!(note_owed(false, []), None, "never on: nothing to say");
        let on = note_owed(true, []).expect("told");
        assert_eq!(on.label, DELEGATION_NOTE_LABEL);
        assert!(
            on.text
                .starts_with("<multi_agent_mode>\nProactive multi-agent delegation is active."),
            "{}",
            on.text
        );
        assert!(on.text.contains("`agent` tool"), "{}", on.text);
        assert!(on.text.ends_with("\n</multi_agent_mode>"));
        assert_eq!(note_owed(true, [pair(&on)]), None);
        let off = note_owed(false, [pair(&on)]).expect("withdrawn");
        assert!(off.text.contains("no longer applies"), "{}", off.text);
        assert_eq!(note_owed(false, [pair(&on), pair(&off)]), None);
        assert_eq!(
            note_owed(true, [pair(&on), pair(&off)]),
            Some(on.clone()),
            "chosen again, it is told again"
        );
        assert_eq!(
            note_owed(true, [("Persistent mode", "x"), pair(&on)]),
            None,
            "another mode's note says nothing of this one"
        );
    }

    #[test]
    fn a_compaction_puts_back_only_what_was_in_force() {
        let on = note_owed(true, []).expect("told");
        let off = note_owed(false, [pair(&on)]).expect("withdrawn");
        assert_eq!(note_to_restate([]), None);
        assert_eq!(note_to_restate([pair(&on)]), Some(on.clone()));
        assert_eq!(note_to_restate([pair(&on), pair(&off)]), None);
    }
}
