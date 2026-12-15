//! The goal tools' executor half (`docs/slash-commands/goal.md`): run one
//! `get_goal`/`create_goal`/`update_goal` call against the shared
//! [`GoalRegistry`] and hand back the split [`ToolOutcome`] — how the goal
//! stands in `output`, the cell's row, and the goal as JSON in `context`,
//! what the model reads. [`crate::llm::task`]'s sibling: a goal op is
//! instant, so there is nothing to wait on.
//!
//! The semantics — parsing, statuses, every result string — live in the
//! pure [`crate::goal`] module; this is the one-lock adapter. The loop
//! reads the changed goal back from the registry when the call resolves
//! (`App::adopt_goal`).

use super::tools::{ToolCallRequest, ToolOutcome};
use crate::goal::GoalRegistry;

/// Run one goal tool call. Never panics, never blocks beyond the registry
/// lock; a refusal resolves as a recoverable red outcome whose message the
/// model reads and the cell shows.
#[must_use]
pub fn run_goal_tool(registry: &GoalRegistry, call: &ToolCallRequest) -> ToolOutcome {
    let answer = registry.answer(&call.name, &call.arguments);
    match answer.result {
        Ok(json) => ToolOutcome::ok(answer.display).with_context(json),
        Err(refusal) => ToolOutcome::error(refusal),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal::{CREATE_GOAL_TOOL, GET_GOAL_TOOL, UPDATE_GOAL_TOOL};

    fn call(name: &str, args: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "c".to_string(),
            name: name.to_string(),
            arguments: args.to_string(),
        }
    }

    #[test]
    fn a_call_answers_the_model_in_json_and_shows_how_the_goal_stands() {
        let registry = GoalRegistry::new();
        let outcome = run_goal_tool(
            &registry,
            &call(CREATE_GOAL_TOOL, r#"{"objective":"ship it"}"#),
        );
        assert!(outcome.ok);
        assert_eq!(outcome.output, "Goal active");
        let context = outcome.context.expect("the model reads the goal as JSON");
        assert!(context.contains(r#""objective":"ship it""#), "{context}");
        assert!(context.contains(r#""status":"active""#), "{context}");

        let read = run_goal_tool(&registry, &call(GET_GOAL_TOOL, ""));
        assert_eq!(read.output, "Goal active: ship it");
    }

    #[test]
    fn a_refusal_is_red_and_reads_the_same_on_screen_and_to_the_model() {
        let registry = GoalRegistry::new();
        let outcome = run_goal_tool(
            &registry,
            &call(UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#),
        );
        assert!(!outcome.ok);
        assert_eq!(
            outcome.output,
            "cannot update goal because this session has no goal"
        );
        assert!(outcome.context.is_none(), "one text, the model's");
    }
}
