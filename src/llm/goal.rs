//! The `updategoal` tool's executor half (`docs/slash-commands/goal.md` *The
//! tool*): read the status the model reports and hand it back on the outcome
//! ([`ToolOutcome::goal`]), which `run_agent` surfaces as
//! `StreamEvent::GoalReported` for the conversation to apply. Every word it
//! says lives in the pure [`crate::goal`] module.

use super::tools::{ToolCallRequest, ToolOutcome};

/// Run one `updategoal` call. It touches nothing: the status rides the
/// outcome for the conversation to apply, which ignores it with no goal
/// set (`App::report_goal`). Arguments naming no status it takes resolve as
/// a recoverable error the model reads.
#[must_use]
pub fn run_goal_tool(call: &ToolCallRequest) -> ToolOutcome {
    match crate::goal::parse_tool_status(&call.arguments) {
        Ok(status) => ToolOutcome::ok(crate::goal::tool_result(status)).with_goal(status),
        Err(message) => ToolOutcome::error(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "call_1".to_string(),
            name: crate::goal::GOAL_TOOL.to_string(),
            arguments: arguments.to_string(),
        }
    }

    #[test]
    fn a_status_rides_the_outcome_beside_what_the_model_reads() {
        let outcome = run_goal_tool(&call(r#"{"status":"complete"}"#));
        assert!(outcome.ok);
        assert_eq!(outcome.goal, Some(crate::goal::GoalStatus::Complete));
        assert_eq!(
            outcome.output,
            crate::goal::tool_result(crate::goal::GoalStatus::Complete)
        );
    }

    #[test]
    fn a_status_it_does_not_take_is_an_error_the_model_reads() {
        let outcome = run_goal_tool(&call(r#"{"status":"active"}"#));
        assert!(!outcome.ok);
        assert_eq!(outcome.goal, None);
        assert!(outcome.output.contains("complete"), "{}", outcome.output);
    }
}
