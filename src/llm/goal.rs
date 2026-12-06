//! The `updategoal` tool (`docs/slash-commands/goal.md` *The agent's tool*):
//! its definition, offered to the main agent whenever tools are on, and its
//! executor half — one call run against the shared [`GoalRegistry`] and
//! handed back as a [`ToolOutcome`]. [`super::task`]'s sibling: parsing,
//! every transition and every answer live in the pure [`crate::goal`]
//! module; this is the one-lock adapter.

use serde_json::{Value, json};

use super::tools::{ToolCallRequest, ToolOutcome, function_spec};
use crate::goal::{GOAL_TOOL, GoalRegistry};

/// The `updategoal` tool definition — offered whenever a [`GoalRegistry`]
/// is attached (`LlmBackend::with_goal`), goal or no goal, so setting one
/// never changes the tool list. The prose is short because the goal turn's
/// prompt carries the rules for each status.
#[must_use]
pub fn goal_spec() -> Value {
    function_spec(
        GOAL_TOOL,
        "Report on the goal the user set with /goal, as a goal turn's instructions say: \
         complete once the audit proves it achieved, blocked when only the user can unblock \
         it, paused only when the user asks.",
        json!({
            "type": "object",
            "properties": {
                "status": {
                    "type": "string",
                    "enum": ["complete", "blocked", "paused"],
                    "description": "The goal's new status."
                }
            },
            "required": ["status"],
            "additionalProperties": false
        }),
    )
}

/// Run one `updategoal` call against the shared goal. Never panics, never
/// blocks beyond the registry lock; a refused update resolves red with the
/// reason the model reads, and changes nothing.
#[must_use]
pub fn run_goal_tool(registry: &GoalRegistry, call: &ToolCallRequest) -> ToolOutcome {
    match registry.run_update(&call.arguments) {
        Ok(answer) => ToolOutcome::ok(answer),
        Err(why) => ToolOutcome::error(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal::{GOAL_TOOL, Goal, GoalStatus, GoalUpdate, NO_GOAL, update_answer};

    fn call(args: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "c".to_string(),
            name: GOAL_TOOL.to_string(),
            arguments: args.to_string(),
        }
    }

    fn registry_with(status: GoalStatus) -> GoalRegistry {
        let registry = GoalRegistry::new();
        let mut goal = Goal::new("Fix the importer", 20);
        goal.status = status;
        registry.replace(Some(goal));
        registry
    }

    #[test]
    fn a_complete_resolves_ok_and_finishes_the_shared_goal() {
        let registry = registry_with(GoalStatus::Active);
        let outcome = run_goal_tool(&registry, &call(r#"{"status":"complete"}"#));
        assert!(outcome.ok);
        assert_eq!(outcome.output, update_answer(GoalUpdate::Complete));
        assert!(outcome.context.is_none(), "display and result are one text");
        assert_eq!(
            registry.snapshot().map(|goal| goal.status),
            Some(GoalStatus::Complete)
        );
    }

    #[test]
    fn with_no_goal_the_call_resolves_red_saying_who_sets_one() {
        let outcome = run_goal_tool(&GoalRegistry::new(), &call(r#"{"status":"complete"}"#));
        assert!(!outcome.ok);
        assert_eq!(outcome.output, NO_GOAL);
    }

    #[test]
    fn a_refused_update_resolves_red_and_changes_nothing() {
        let registry = registry_with(GoalStatus::Paused);
        let outcome = run_goal_tool(&registry, &call(r#"{"status":"blocked"}"#));
        assert!(!outcome.ok);
        assert!(outcome.output.contains("not active"), "{}", outcome.output);
        let bad = run_goal_tool(&registry, &call(r#"{"status":"active"}"#));
        assert!(!bad.ok);
        assert_eq!(
            registry.snapshot().map(|goal| goal.status),
            Some(GoalStatus::Paused)
        );
    }

    #[test]
    fn the_spec_offers_only_the_three_statuses() {
        let spec = goal_spec();
        assert_eq!(spec["function"]["name"], GOAL_TOOL);
        let params = &spec["function"]["parameters"];
        assert_eq!(params["required"], serde_json::json!(["status"]));
        assert_eq!(
            params["properties"]["status"]["enum"],
            serde_json::json!(["complete", "blocked", "paused"])
        );
        assert_eq!(params["additionalProperties"], false);
    }

    #[test]
    fn the_spec_prose_is_short() {
        // It rides every request that offers the tool (AGENTS.md *Tool schema
        // prose*): the goal turn's prompt carries the rules for each status.
        let spec = goal_spec();
        let description = spec["function"]["description"].as_str().expect("text");
        assert!(description.len() <= 300, "{} bytes", description.len());
        let status = spec["function"]["parameters"]["properties"]["status"]["description"]
            .as_str()
            .expect("text");
        assert!(status.len() <= 120, "{status}");
    }
}
