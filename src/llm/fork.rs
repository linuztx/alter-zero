//! The `fork` agent's starting context (`docs/agents/fork-agent.md`): a copy
//! of the lead's conversation as it stands at the launch, closed off so it
//! reads as a whole conversation, then the fork's note and its task.
//!
//! Pure: [`fork_messages`] builds a fork's first request list out of the
//! lead's, which [`super::agent::run_agent`] hands its launcher
//! (`docs/agents/agent-tool.md`).

use super::ChatMessage;

/// What every call of the launching message reads in a fork's copy. The
/// round's calls — the fork's own launch among them — run in the
/// conversation it was forked from, and every wire wants each call answered
/// before the next user message. One text for every call, so sibling forks
/// of a round share their prefix through it.
pub(crate) const FORK_PLACEHOLDER_RESULT: &str =
    "This call runs in the conversation you were forked from, not in this copy.";

/// The note every fork reads after the conversation it inherits, ahead of its
/// type's directive and its task: what it is, what it cannot do, and who
/// reads its answer — authored in `prompts/fork.md`.
pub(crate) const FORK_NOTE: &str = include_str!("../../prompts/fork.md");

/// A fork's first request list: the lead's conversation as it stands at the
/// launch (`lead`, its system prompt first), each call of its last assistant
/// message that has no result yet answered with [`FORK_PLACEHOLDER_RESULT`],
/// then [`FORK_NOTE`] with the type's `directive` after it, then the `task`.
///
/// The lead's messages lead **unchanged** — the point of a fork: on the
/// lead's model and tools, its request opens with the prefix the lead's
/// last one sent, which the provider has cached (`docs/llm/prompt-caching.md`).
/// The copy shares the lead's text rather than copying it: a message's text
/// is a shared handle ([`super::MessageText`]).
pub(crate) fn fork_messages(
    lead: &[ChatMessage],
    directive: Option<&str>,
    task: &str,
) -> Vec<ChatMessage> {
    let mut messages = Vec::with_capacity(lead.len() + 8);
    messages.extend_from_slice(lead);
    // The launching message is the last with calls, and only results may
    // follow it: anything else after it means its calls were settled.
    let launching = lead
        .iter()
        .rposition(|message| !message.tool_calls.is_empty())
        .filter(|&at| lead[at + 1..].iter().all(|m| m.tool_call_id.is_some()));
    if let Some(at) = launching {
        let answered: Vec<&str> = lead[at + 1..]
            .iter()
            .filter_map(|message| message.tool_call_id.as_deref())
            .collect();
        for call in &lead[at].tool_calls {
            if !answered.contains(&call.id.as_str()) {
                messages.push(ChatMessage::tool_result(
                    call.id.clone(),
                    FORK_PLACEHOLDER_RESULT,
                ));
            }
        }
    }
    let note = FORK_NOTE.trim();
    messages.push(ChatMessage::user(
        match directive.map(str::trim).filter(|d| !d.is_empty()) {
            Some(directive) => format!("{note}\n\n{directive}"),
            None => note.to_string(),
        },
    ));
    messages.push(ChatMessage::user(task));
    messages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{ChatMessage, ToolCallSpec};

    fn calls(ids: &[(&str, &str)]) -> ChatMessage {
        ChatMessage::assistant_tool_calls(
            "",
            ids.iter()
                .map(|(id, name)| ToolCallSpec::function(*id, *name, "{}"))
                .collect(),
        )
    }

    /// The lead's conversation at a launch: its system prompt, its context,
    /// and the message whose calls launch the fork.
    fn lead(launching: ChatMessage) -> Vec<ChatMessage> {
        vec![
            ChatMessage::system("the lead's system prompt"),
            ChatMessage::user("<system-reminder>the session</system-reminder>"),
            ChatMessage::user("fix the parser"),
            ChatMessage::assistant("Reading it."),
            launching,
        ]
    }

    fn note() -> String {
        FORK_NOTE.trim().to_string()
    }

    #[test]
    fn a_fork_starts_from_the_whole_conversation_then_its_note_and_task() {
        // The lead's list leads unchanged — system prompt and all — so the
        // fork's first request reads the prefix the provider has cached.
        let lead = lead(calls(&[("c1", "agent")]));
        let mut expected = lead.clone();
        expected.extend([
            ChatMessage::tool_result("c1", FORK_PLACEHOLDER_RESULT),
            ChatMessage::user(note()),
            ChatMessage::user("write the regression test"),
        ]);
        assert_eq!(
            fork_messages(&lead, None, "write the regression test"),
            expected
        );
    }

    #[test]
    fn every_call_of_the_launching_message_is_answered_in_order() {
        // Every wire wants each call answered before the next user message,
        // and none of the round's calls ran for the fork.
        let lead = lead(calls(&[("c1", "agent"), ("c2", "bash"), ("c3", "agent")]));
        let forked = fork_messages(&lead, None, "task");
        let answers: Vec<(&str, &ChatMessage)> = forked[lead.len()..lead.len() + 3]
            .iter()
            .map(|message| (message.tool_call_id.as_deref().unwrap_or_default(), message))
            .collect();
        for ((id, message), expected) in answers.iter().zip(["c1", "c2", "c3"]) {
            assert_eq!(*id, expected);
            assert_eq!(
                **message,
                ChatMessage::tool_result(expected, FORK_PLACEHOLDER_RESULT)
            );
        }
        assert_eq!(forked.len(), lead.len() + 5);
    }

    #[test]
    fn a_call_already_answered_is_not_answered_twice() {
        let mut lead = lead(calls(&[("c1", "read"), ("c2", "agent")]));
        lead.push(ChatMessage::tool_result("c1", "the file"));
        let forked = fork_messages(&lead, None, "task");
        assert_eq!(
            forked[lead.len()],
            ChatMessage::tool_result("c2", FORK_PLACEHOLDER_RESULT)
        );
        assert_eq!(forked.len(), lead.len() + 3);
    }

    #[test]
    fn sibling_forks_differ_only_in_their_task() {
        // Two forks of one round share every byte up to the task: the
        // second reads the first's prefix from the cache too.
        let lead = lead(calls(&[("c1", "agent"), ("c2", "agent")]));
        let first = fork_messages(&lead, None, "check the docs");
        let second = fork_messages(&lead, None, "check the tests");
        assert_eq!(first.len(), second.len());
        assert_eq!(first[..first.len() - 1], second[..second.len() - 1]);
        assert_ne!(first.last(), second.last());
    }

    #[test]
    fn a_types_directive_follows_the_note() {
        let lead = lead(calls(&[("c1", "agent")]));
        let forked = fork_messages(&lead, Some("Review what changed."), "task");
        assert_eq!(
            forked[forked.len() - 2],
            ChatMessage::user(format!("{}\n\nReview what changed.", note()))
        );
    }

    #[test]
    fn a_conversation_without_open_calls_is_copied_as_it_is() {
        let lead = vec![ChatMessage::user("hello")];
        assert_eq!(
            fork_messages(&lead, None, "task"),
            vec![
                ChatMessage::user("hello"),
                ChatMessage::user(note()),
                ChatMessage::user("task"),
            ]
        );
    }

    #[test]
    fn the_note_says_what_a_fork_cannot_do_and_who_reads_its_answer() {
        // The executor refuses these (docs/agents/fork-agent.md); the note
        // says so first, so the fork does not find out by failing. Read as
        // the model reads it, the markdown's line wraps as spaces.
        let note = note().split_whitespace().collect::<Vec<_>>().join(" ");
        for phrase in [
            "cannot launch agents",
            "cannot ask the user",
            "final message",
        ] {
            assert!(note.contains(phrase), "{phrase:?} in {note}");
        }
    }
}
