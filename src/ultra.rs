//! What a conversation is told at a ChatGPT model's `ultra`
//! (`docs/llm/ultra.md`): to hand work to subagents without being asked, and
//! the line that takes it back. When it is said is `app/mode_notes.rs`'s.

use crate::context::internal_context;

/// codex's words for the level, but for what isn't so here: only the main
/// conversation launches agents, with the `agent` tool.
const DELEGATE: &str = "Proactive multi-agent delegation is active. It remains active until a \
     later message says it is off. User requests override this hint.\n\n\
     If at any point you can parallelize work by delegating tasks to another agent, you should \
     do so using the `agent` tool if it could save time or improve quality.";

/// What takes it back: said rather than left out, since the conversation still
/// carries it. codex forbids delegating unasked from here on. Here every other
/// level leaves that to the model, as before `ultra`.
const TAKEN_BACK: &str = "Proactive multi-agent delegation is off, and any earlier instruction \
     enabling it no longer applies.";

/// The note that says delegation is `on`, or off.
pub(crate) fn note(on: bool) -> String {
    internal_context("multi_agent_mode", if on { DELEGATE } else { TAKEN_BACK })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_are_wrapped_as_the_apps_own_words_and_name_the_tool() {
        let (on, off) = (note(true), note(false));
        for text in [&on, &off] {
            assert!(
                text.starts_with("<alter_zero_internal_context source=\"multi_agent_mode\">\n"),
                "{text}"
            );
            assert!(text.ends_with("\n</alter_zero_internal_context>"), "{text}");
        }
        let tool = format!("`{}`", crate::llm::tools::AGENT_TOOL_NAME);
        assert!(on.contains(&tool), "{on}");
        assert!(off.contains("no longer applies"), "{off}");
    }
}
