//! The main agent's conversation goal tools (`docs/slash-commands/goal.md`,
//! `docs/tools/tools.md`). Like `llm::ask`, only the tool thread waits on
//! the event loop. Each request has its own reply, so abandoning a turn
//! leaves no answer for the next one to pick up.

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use super::tools::{
    CREATE_GOAL_TOOL, GET_GOAL_TOOL, ToolCallRequest, ToolOutcome, UPDATE_GOAL_TOOL, function_spec,
    parse_args,
};
use crate::goal::{Goal, GoalStatus, MAX_GOAL_CHARS};
use crate::stream::{CancelToken, StreamEvent, ToolErrorKind};
use crate::wake::Bell;

/// A validated model request. Only the user can edit, clear or resume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalOp {
    Get,
    Create {
        objective: String,
        token_budget: Option<u64>,
    },
    Update(GoalStatus),
}

type Answer = Result<(String, Option<Goal>), String>;

/// A goal tool waiting for the main session to read or change its own
/// goal. Clones answer the same request, and only the first reply wins.
#[derive(Debug, Clone)]
pub struct GoalRequest {
    pub op: GoalOp,
    reply: Arc<Mutex<Option<oneshot::Sender<Answer>>>>,
}

impl PartialEq for GoalRequest {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.reply, &other.reply) && self.op == other.op
    }
}

impl Eq for GoalRequest {}

impl GoalRequest {
    /// Reply with the session id and goal, or a refusal for the model. A reply
    /// arriving after cancellation is harmless.
    pub fn respond(&self, answer: Result<(&str, Option<Goal>), String>) {
        if let Ok(mut reply) = self.reply.lock()
            && let Some(sender) = reply.take()
        {
            let _ = sender.send(answer.map(|(id, goal)| (id.to_owned(), goal)));
        }
    }
}

pub(super) fn specs() -> [Value; 3] {
    [
        function_spec(
            GET_GOAL_TOOL,
            "Get the current goal, status, elapsed time, token usage and remaining budget.",
            json!({
                "type": "object", "properties": {}, "required": [], "additionalProperties": false
            }),
        ),
        function_spec(
            CREATE_GOAL_TOOL,
            "Create a new goal only on explicit user, system or developer request when no unfinished \
             goal exists. Never infer a goal from an ordinary task. The /goal command already \
             creates the goal. Use get_goal to inspect it.",
            json!({
                "type": "object",
                "properties": {
                    "objective": {
                        "type": "string",
                        "description": format!("The concrete objective to pursue (up to {MAX_GOAL_CHARS} characters).")
                    },
                    "token_budget": {
                        "type": "integer",
                        "description": "Set a positive token budget only when explicitly requested."
                    }
                },
                "required": ["objective"],
                "additionalProperties": false
            }),
        ),
        function_spec(
            UPDATE_GOAL_TOOL,
            "Update the existing goal. Mark complete only once the objective is verified and no \
             required work remains, never because the budget is low. Report final usage when \
             requested by the result. Pause only at the user's explicit request, then report the \
             returned status and stop goal work. A resume revokes the pause request. Mark blocked \
             when the same obstacle has prevented further progress for at least three consecutive \
             goal turns, including the initial turn, and progress requires user input or an external \
             change. Start counting again after a resume. Difficulty or slow progress alone does \
             not justify blocked.",
            json!({
                "type": "object",
                "properties": {
                    "status": {
                        "type": "string",
                        "enum": ["complete", "blocked", "paused"],
                        "description": "The new goal status."
                    }
                },
                "required": ["status"],
                "additionalProperties": false
            }),
        ),
    ]
}

fn parse(call: &ToolCallRequest) -> Result<GoalOp, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Get {}

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Create {
        objective: String,
        token_budget: Option<i64>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Update {
        status: GoalStatus,
    }

    match call.name.as_str() {
        GET_GOAL_TOOL => {
            parse_args::<Get>(&call.arguments)?;
            Ok(GoalOp::Get)
        }
        CREATE_GOAL_TOOL => {
            let args: Create = parse_args(&call.arguments)?;
            let objective = args.objective.trim();
            if objective.is_empty() {
                return Err("goal objective must not be empty".into());
            }
            if objective.chars().count() > MAX_GOAL_CHARS {
                return Err(format!(
                    "goal objective must be at most {MAX_GOAL_CHARS} characters"
                ));
            }
            let token_budget = args
                .token_budget
                .map(|budget| {
                    u64::try_from(budget)
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("goal budgets must be positive when provided")
                })
                .transpose()?;
            Ok(GoalOp::Create {
                objective: objective.to_string(),
                token_budget,
            })
        }
        UPDATE_GOAL_TOOL => {
            let Update { status } = parse_args(&call.arguments)?;
            match status {
                GoalStatus::Complete | GoalStatus::Blocked | GoalStatus::Paused => {
                    Ok(GoalOp::Update(status))
                }
                _ => Err(
                    "update_goal accepts complete, blocked, or paused. Pause only at the \
                          user's explicit request. Only the user can resume a goal."
                        .into(),
                ),
            }
        }
        _ => Err("unknown goal tool".into()),
    }
}

pub(super) fn run_goal_tool(
    tx: &UnboundedSender<StreamEvent>,
    cancel: &CancelToken,
    call: &ToolCallRequest,
) -> ToolOutcome {
    let op = match parse(call) {
        Ok(op) => op,
        Err(reason) => return ToolOutcome::error(reason),
    };
    let completing = op == GoalOp::Update(GoalStatus::Complete);
    let (reply, mut receiver) = oneshot::channel();
    let request = GoalRequest {
        op,
        reply: Arc::new(Mutex::new(Some(reply))),
    };
    let interrupted = || {
        ToolOutcome::error(crate::app::INTERRUPT_TOOL_OUTPUT)
            .with_error_kind(ToolErrorKind::Interrupted)
    };
    if cancel.is_cancelled() || tx.send(StreamEvent::GoalRequest(request)).is_err() {
        return interrupted();
    }

    // Both a cancellation and a reply (including dropping the sender) ring
    // this one bell. The synchronous tool thread needs no runtime or timer.
    let bell = Bell::new();
    let waker = bell.waker();
    let _cancel = cancel.wake_on_cancel(&waker);
    let mut context = Context::from_waker(&waker);
    loop {
        if cancel.is_cancelled() {
            return interrupted();
        }
        match Pin::new(&mut receiver).poll(&mut context) {
            Poll::Ready(Ok(Ok((thread_id, goal)))) => {
                return outcome(call, &thread_id, goal.as_ref(), completing);
            }
            Poll::Ready(Ok(Err(reason))) => return ToolOutcome::error(reason),
            Poll::Ready(Err(_)) => return interrupted(),
            Poll::Pending => {
                bell.wait(None);
            }
        }
    }
}

// The model reads Codex's camelCase fields and whole seconds. The rollout
// keeps the original millisecond precision and its own stable field names.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelGoal<'a> {
    thread_id: &'a str,
    objective: &'a str,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    token_budget: Option<u64>,
    tokens_used: u64,
    time_used_seconds: u64,
    created_at: Option<i64>,
    updated_at: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Response<'a> {
    goal: Option<ModelGoal<'a>>,
    remaining_tokens: Option<u64>,
    completion_budget_report: Option<&'static str>,
}

fn outcome(
    call: &ToolCallRequest,
    thread_id: &str,
    goal: Option<&Goal>,
    completing: bool,
) -> ToolOutcome {
    let display = match goal {
        None => "No goal set".to_string(),
        Some(_) if call.name == CREATE_GOAL_TOOL => "Goal created".to_string(),
        Some(goal) => format!("Goal {}", goal.status.label()),
    };
    let response = Response {
        goal: goal.map(|g| ModelGoal {
            thread_id,
            objective: &g.objective,
            status: match g.status {
                GoalStatus::Active => "active",
                GoalStatus::Paused => "paused",
                GoalStatus::Blocked => "blocked",
                GoalStatus::UsageLimited => "usageLimited",
                GoalStatus::BudgetLimited => "budgetLimited",
                GoalStatus::Complete => "complete",
            },
            token_budget: g.token_budget,
            tokens_used: g.tokens_used,
            time_used_seconds: g.time_used_ms / 1_000,
            created_at: g.created_at,
            updated_at: g.updated_at,
        }),
        remaining_tokens: goal.and_then(|g| {
            g.token_budget
                .map(|budget| budget.saturating_sub(g.tokens_used))
        }),
        completion_budget_report: goal
            .filter(|g| {
                completing
                    && g.status == GoalStatus::Complete
                    && (g.token_budget.is_some() || g.time_used_ms >= 1_000)
            })
            .map(|_| {
                "Goal achieved. Report goal.tokensUsed and goal.tokenBudget if budgeted. \
                 Summarize positive goal.timeUsedSeconds in a concise, human-friendly form."
            }),
    };
    ToolOutcome::ok(display)
        .with_context(serde_json::to_string(&response).expect("goal tool response"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, arguments: impl Into<String>) -> ToolCallRequest {
        ToolCallRequest {
            id: "g".into(),
            name: name.into(),
            arguments: arguments.into(),
        }
    }

    #[test]
    fn model_created_objectives_count_characters_after_trimming() {
        let objective = "猫".repeat(MAX_GOAL_CHARS);
        let create = |text: &str| call("create_goal", json!({"objective": text}).to_string());
        assert_eq!(
            parse(&create(&format!(" {objective} "))).unwrap(),
            GoalOp::Create {
                objective: objective.clone(),
                token_budget: None
            }
        );
        assert!(parse(&create(&format!("{objective}a"))).is_err());
        for budget in ["-1", "0", "1.5", "9223372036854775808"] {
            let args = format!(r#"{{"objective":"run tests","token_budget":{budget}}}"#);
            assert!(parse(&call("create_goal", args)).is_err(), "{budget}");
        }
    }

    #[test]
    fn the_model_can_only_mark_a_goal_complete_blocked_or_paused() {
        let update = |status: &str| call("update_goal", json!({"status": status}).to_string());
        for status in [
            "active",
            "usage_limited",
            "budget_limited",
            "resume",
            "unknown",
        ] {
            assert!(parse(&update(status)).is_err(), "{status}");
        }
        for (status, expected) in [
            ("complete", GoalStatus::Complete),
            ("blocked", GoalStatus::Blocked),
            ("paused", GoalStatus::Paused),
        ] {
            assert_eq!(parse(&update(status)), Ok(GoalOp::Update(expected)));
        }
        assert!(parse(&call("get_goal", r#"{"objective":"new"}"#)).is_err());
    }

    #[test]
    fn goal_usage_is_clamped_and_reported_only_on_an_actual_completion() {
        let result = |goal: &Goal, completing| -> Value {
            let response = outcome(&call("update_goal", "{}"), "test", Some(goal), completing);
            serde_json::from_str(response.context.as_deref().unwrap()).unwrap()
        };
        let mut goal = Goal::new("Test".into());
        goal.status = GoalStatus::Complete;
        let bare = result(&goal, true);
        assert_eq!(bare["goal"]["threadId"], "test");
        assert!(bare["goal"].get("tokenBudget").is_none());
        assert!(bare["remainingTokens"].is_null());
        assert!(bare["completionBudgetReport"].is_null());
        goal.time_used_ms = 1_050;
        assert!(result(&goal, true)["completionBudgetReport"].is_string());
        assert!(result(&goal, false)["completionBudgetReport"].is_null());
        goal.token_budget = Some(10);
        goal.tokens_used = 15;
        for (status, wire) in [
            (GoalStatus::Blocked, "blocked"),
            (GoalStatus::BudgetLimited, "budgetLimited"),
            (GoalStatus::UsageLimited, "usageLimited"),
        ] {
            goal.status = status;
            let response = result(&goal, true);
            assert_eq!(response["goal"]["status"], wire);
            assert_eq!(response["remainingTokens"], 0);
            assert!(response["completionBudgetReport"].is_null());
        }
    }

    #[test]
    fn a_cancellation_or_dropped_request_releases_the_tool_thread() {
        for interrupt in [true, false] {
            let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
            let cancel = CancelToken::new();
            let token = cancel.clone();
            let (done, outcome) = std::sync::mpsc::channel();
            let worker = std::thread::spawn(move || {
                done.send(run_goal_tool(&tx, &token, &call("get_goal", "{}")))
                    .unwrap();
            });
            let Some(StreamEvent::GoalRequest(request)) = events.blocking_recv() else {
                panic!("no goal request");
            };
            // Keep the sender alive through cancellation, so a dropped
            // reply cannot mask a broken wake-on-cancel.
            let held = interrupt.then_some(request);
            if interrupt {
                cancel.cancel();
            }
            let result = outcome
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the tool thread did not wake");
            assert_eq!(result.error_kind, Some(ToolErrorKind::Interrupted));
            if let Some(late) = held {
                late.respond(Ok(("test", None)));
            }
            worker.join().unwrap();
        }
    }
}
