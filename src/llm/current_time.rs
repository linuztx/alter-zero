//! The `current_time` tool (`docs/llm/persistent-mode.md` *The time*): how a
//! turn in persistent mode reads the clock, which its task deadline is told by,
//! after working for long without a wait.
//!
//! Built from [`super::sleep`], and offered as that is: to the main
//! conversation alone, and only while the mode is on.

use serde_json::{Value, json};

use super::tools::{ToolOutcome, function_spec};

/// The tool's wire name.
pub const CURRENT_TIME_TOOL_NAME: &str = "current_time";

/// The name its cell shows.
pub const CURRENT_TIME_TOOL_DISPLAY: &str = "CurrentTime";

/// The tool as the model is offered it.
#[must_use]
pub fn current_time_spec() -> Value {
    function_spec(
        CURRENT_TIME_TOOL_NAME,
        "The day and time now, in the user's time zone.",
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
    )
}

/// Run one call, at the time `now`.
#[must_use]
pub fn run_current_time(now: &str) -> ToolOutcome {
    ToolOutcome::ok(format!("It is now {now}."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::tools::{display_name, summarize_call};

    #[test]
    fn a_call_answers_with_the_time_where_the_user_is() {
        // In the words and the format of every other time the mode tells
        // (docs/llm/persistent-mode.md *The time*).
        let outcome = run_current_time("Thursday 2026-12-31 14:05:12 +08:00");
        assert!(outcome.ok);
        assert_eq!(
            outcome.output,
            "It is now Thursday 2026-12-31 14:05:12 +08:00."
        );
        assert_eq!(outcome.context, None, "its cell shows what the model reads");
    }

    #[test]
    fn a_call_takes_nothing_and_its_cell_says_so() {
        let spec = current_time_spec().to_string();
        assert!(spec.contains(r#""properties":{}"#), "{spec}");
        assert!(spec.contains("time zone"), "{spec}");
        assert_eq!(display_name(CURRENT_TIME_TOOL_NAME), "CurrentTime");
        assert_eq!(summarize_call(CURRENT_TIME_TOOL_NAME, "{}"), "");
        // And the next request repeats the call as the model made it.
        assert_eq!(
            crate::context::wire_tool_name(CURRENT_TIME_TOOL_DISPLAY),
            CURRENT_TIME_TOOL_NAME
        );
    }
}
