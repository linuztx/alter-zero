//! The goal tools' executor half (`docs/slash-commands/goal.md`): run one
//! `getgoal`/`creategoal`/`updategoal` call against the session's
//! [`GoalRegistry`] and hand back the split [`ToolOutcome`] — the cell's
//! words in `output`, codex's JSON for the model in `context`, and what the
//! call changed on `goal`, which `run_agent` sends ahead of the call's
//! resolution as `StreamEvent::GoalUpdated` so the app's own goal follows.
//! [`super::task`]'s sibling: a goal call is instant, so there is nothing
//! to wait on.
//!
//! The semantics — parsing, transitions, every result string — live in the
//! pure [`crate::goal`] module; this is the one-lock adapter.

use super::tools::{ToolCallRequest, ToolOutcome};
use crate::goal::GoalRegistry;

/// What a goal call's cell says when there is no goal.
pub const NO_GOAL_DISPLAY: &str = "No goal is set";

/// Run one goal tool call. Never panics, never blocks beyond the registry
/// lock; a refused call resolves red with codex's message, which the model
/// reads and can recover from.
#[must_use]
pub fn run_goal_tool(registry: &GoalRegistry, call: &ToolCallRequest) -> ToolOutcome {
    let goal_call = registry.run_tool(&call.name, &call.arguments);
    match goal_call.result {
        Ok(json) => {
            // The cell says where the goal stands in the app's words; the
            // model reads codex's JSON.
            let display = registry.snapshot().map_or_else(
                || NO_GOAL_DISPLAY.to_string(),
                |goal| crate::app::goal_headline(&goal),
            );
            let outcome = ToolOutcome::ok(display).with_context(json);
            match goal_call.change {
                Some(change) => outcome.with_goal(change),
                None => outcome,
            }
        }
        Err(error) => ToolOutcome::error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal::{
        CREATE_GOAL_TOOL, GET_GOAL_TOOL, GoalChange, GoalStatus, UNFINISHED_GOAL_ERROR,
        UPDATE_GOAL_TOOL,
    };

    fn call(name: &str, args: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "c".to_string(),
            name: name.to_string(),
            arguments: args.to_string(),
        }
    }

    #[test]
    fn a_create_shows_the_goal_answers_json_and_carries_the_change() {
        let registry = GoalRegistry::new();
        let outcome = run_goal_tool(
            &registry,
            &call(CREATE_GOAL_TOOL, r#"{"objective":"Ship it"}"#),
        );
        assert!(outcome.ok);
        assert_eq!(outcome.output, "Goal active · \"Ship it\"");
        let json = outcome.context.as_deref().expect("the model reads JSON");
        assert!(
            json.starts_with(r#"{"goal":{"objective":"Ship it""#),
            "{json}"
        );
        let Some(GoalChange::Created(goal)) = outcome.goal else {
            panic!("the new goal rides the outcome");
        };
        assert_eq!(goal.objective, "Ship it");
    }

    #[test]
    fn an_update_carries_the_status_it_set() {
        let registry = GoalRegistry::new();
        let _ = run_goal_tool(&registry, &call(CREATE_GOAL_TOOL, r#"{"objective":"x"}"#));
        let outcome = run_goal_tool(
            &registry,
            &call(UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#),
        );
        assert!(outcome.ok);
        assert_eq!(outcome.output, "Goal complete · \"x\"");
        assert_eq!(outcome.goal, Some(GoalChange::Status(GoalStatus::Complete)));
    }

    #[test]
    fn a_get_changes_nothing_and_says_when_there_is_no_goal() {
        let registry = GoalRegistry::new();
        let outcome = run_goal_tool(&registry, &call(GET_GOAL_TOOL, ""));
        assert!(outcome.ok);
        assert_eq!(outcome.output, NO_GOAL_DISPLAY);
        assert!(outcome.goal.is_none());
        assert!(
            outcome
                .context
                .as_deref()
                .unwrap()
                .contains(r#""goal":null"#)
        );
    }

    #[test]
    fn a_refused_call_resolves_red_with_codexs_words() {
        let registry = GoalRegistry::new();
        let _ = run_goal_tool(&registry, &call(CREATE_GOAL_TOOL, r#"{"objective":"x"}"#));
        let outcome = run_goal_tool(&registry, &call(CREATE_GOAL_TOOL, r#"{"objective":"y"}"#));
        assert!(!outcome.ok);
        assert_eq!(outcome.output, UNFINISHED_GOAL_ERROR);
        assert!(outcome.goal.is_none());
        assert!(
            outcome.context.is_none(),
            "the error is what the model reads"
        );
    }

    #[test]
    fn the_specs_offer_the_three_tools_with_codexs_parameters() {
        let specs = crate::llm::tools::goal_specs();
        let names: Vec<&str> = specs
            .iter()
            .filter_map(|spec| spec["function"]["name"].as_str())
            .collect();
        assert_eq!(names, [GET_GOAL_TOOL, CREATE_GOAL_TOOL, UPDATE_GOAL_TOOL]);
        let create = &specs[1]["function"]["parameters"];
        assert_eq!(create["required"], serde_json::json!(["objective"]));
        assert_eq!(create["properties"]["token_budget"]["type"], "integer");
        let update = &specs[2]["function"]["parameters"];
        assert_eq!(
            update["properties"]["status"]["enum"],
            serde_json::json!(["complete", "blocked", "paused"])
        );
    }

    #[test]
    fn the_cells_name_the_tools_and_their_arguments() {
        use crate::llm::tools::{display_name, summarize_call};
        assert_eq!(display_name(GET_GOAL_TOOL), "GetGoal");
        assert_eq!(display_name(UPDATE_GOAL_TOOL), "UpdateGoal");
        assert_eq!(
            summarize_call(CREATE_GOAL_TOOL, r#"{"objective":"Ship it"}"#),
            "Ship it"
        );
        assert_eq!(
            summarize_call(UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#),
            "complete"
        );
        assert_eq!(summarize_call(GET_GOAL_TOOL, "{}"), "");
    }
}
