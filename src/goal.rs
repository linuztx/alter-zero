//! The goal's pure model (`docs/slash-commands/goal.md`): the one objective a
//! conversation can hold, its status and usage, the transitions codex's
//! goal store allows, the three model tools (`getgoal`, `creategoal`,
//! `updategoal`) with codex's JSON answers and error strings, the shared
//! registry the executor and the event loop hold together, and the
//! continuation prompt a goal turn carries.
//!
//! Codex CLI's `/goal`, ported. Everything here is pure and unit-tested: the
//! boundary I/O is one `Arc<Mutex<…>>` away ([`GoalRegistry`], the
//! [`crate::tasks::TaskRegistry`] pattern). `App` holds the goal the user
//! sees and changes; a tool call changes the registry's mirror and reports
//! what it changed as a [`GoalChange`], which `App` applies to its own copy.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::json;

/// The wire names of the three goal tools, as offered to the model: codex's
/// `get_goal`, `create_goal` and `update_goal`, spelled the way every other
/// tool here is (lowercase, one word).
pub const GET_GOAL_TOOL: &str = "getgoal";
pub const CREATE_GOAL_TOOL: &str = "creategoal";
pub const UPDATE_GOAL_TOOL: &str = "updategoal";

/// Every goal tool's wire name, in definition order.
pub const GOAL_TOOL_NAMES: [&str; 3] = [GET_GOAL_TOOL, CREATE_GOAL_TOOL, UPDATE_GOAL_TOOL];

/// The longest objective, in characters (codex's
/// `MAX_THREAD_GOAL_OBJECTIVE_CHARS`).
pub const MAX_OBJECTIVE_CHARS: usize = 4_000;

/// Codex's answer to an objective that is empty once trimmed.
pub const EMPTY_OBJECTIVE_ERROR: &str = "goal objective must not be empty";

/// Codex's answer to a budget of zero or less.
pub const BUDGET_NOT_POSITIVE_ERROR: &str = "goal budgets must be positive when provided";

/// Codex's answer to a `creategoal` over a goal that isn't complete.
pub const UNFINISHED_GOAL_ERROR: &str = "cannot create a new goal because this thread has an \
                                         unfinished goal; complete the existing goal first";

/// Codex's answer to an `updategoal` with no goal to update.
pub const NO_GOAL_ERROR: &str = "cannot update goal because this thread has no goal";

/// Codex's answer to an `updategoal` asking for a status only the user or
/// the system sets.
pub const STATUS_NOT_ALLOWED_ERROR: &str = "updategoal can only mark the existing goal complete, \
                                            blocked, or paused at the user's explicit request; \
                                            resume and budget-limited status changes are \
                                            controlled by the user or system";

/// What a completing call tells the model to report (codex's
/// `completion_budget_report`), when the goal has a budget or spent time.
pub const COMPLETION_BUDGET_REPORT: &str = "Goal achieved. Report final usage from this tool \
     result's structured goal fields. If `goal.tokenBudget` is present, include token usage \
     from `goal.tokensUsed` and `goal.tokenBudget`. If `goal.timeUsedSeconds` is greater than \
     0, summarize elapsed time in a concise, human-friendly form appropriate to the response \
     language.";

/// The continuation prompt, codex's `continuation.md` with the objective
/// inline and the task tools in place of `update_plan`.
pub const CONTINUATION_TEMPLATE: &str = include_str!("../prompts/goal_continuation.md");

/// The continuation prompt's first line: what the offline demo knows a goal
/// turn by, and what Ctrl+O shows first.
pub const CONTINUATION_LEAD: &str = "[system] Continue working toward the active goal.";

/// Is `name` one of the goal tools' wire names?
#[must_use]
pub fn is_goal_tool(name: &str) -> bool {
    GOAL_TOOL_NAMES.contains(&name)
}

/// The CamelCase display name for a goal tool's wire name (`updategoal` →
/// `UpdateGoal`), or `None` for anything else — consumed by
/// `llm::tools::display_name`.
#[must_use]
pub fn goal_display_name(wire: &str) -> Option<&'static str> {
    match wire {
        GET_GOAL_TOOL => Some("GetGoal"),
        CREATE_GOAL_TOOL => Some("CreateGoal"),
        UPDATE_GOAL_TOOL => Some("UpdateGoal"),
        _ => None,
    }
}

/// Where a goal stands. Only `Active` starts continuation turns; a turn is
/// charged to an `Active` or `BudgetLimited` goal. Codex's `usage_limited`
/// folds into `Blocked` here: any failed turn stops the goal the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GoalStatus {
    Active,
    Paused,
    Blocked,
    BudgetLimited,
    Complete,
}

impl GoalStatus {
    /// The wire string, codex's camelCase (`budgetLimited`).
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Blocked => "blocked",
            Self::BudgetLimited => "budgetLimited",
            Self::Complete => "complete",
        }
    }

    /// How the status reads to the user: codex's `goal_status_label`
    /// (`blocked` reads `stalled`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Blocked => "stalled",
            Self::BudgetLimited => "limited by budget",
            Self::Complete => "complete",
        }
    }

    /// Whether a turn spends on this goal: active, or past its budget and
    /// still being worked in the turn that crossed it.
    #[must_use]
    pub const fn charges(self) -> bool {
        matches!(self, Self::Active | Self::BudgetLimited)
    }
}

/// The conversation's goal: what to achieve, where it stands, and what it
/// has cost. Serialized camelCase, which is both the model's JSON (codex's
/// `ThreadGoal`, less the thread id and timestamps) and the rollout's
/// `goal` record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub objective: String,
    pub status: GoalStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_budget: Option<u64>,
    #[serde(default)]
    pub tokens_used: u64,
    #[serde(default)]
    pub time_used_seconds: u64,
}

/// The objective as stored: trimmed, not empty, at most
/// [`MAX_OBJECTIVE_CHARS`] characters.
///
/// # Errors
/// Codex's text for an empty or an overlong objective.
pub fn validate_objective(objective: &str) -> Result<String, String> {
    let objective = objective.trim();
    if objective.is_empty() {
        return Err(EMPTY_OBJECTIVE_ERROR.to_string());
    }
    if objective.chars().count() > MAX_OBJECTIVE_CHARS {
        return Err(objective_too_long_error());
    }
    Ok(objective.to_string())
}

/// Codex's answer to an objective over the limit.
#[must_use]
pub fn objective_too_long_error() -> String {
    format!("goal objective must be at most {MAX_OBJECTIVE_CHARS} characters")
}

impl Goal {
    /// A new active goal with no budget and nothing spent.
    ///
    /// # Errors
    /// The objective's validation error ([`validate_objective`]).
    pub fn new(objective: &str) -> Result<Self, String> {
        Self::with_budget(objective, None)
    }

    /// A new active goal with an optional token budget, the shape
    /// `creategoal` takes.
    ///
    /// # Errors
    /// The objective's validation error, or [`BUDGET_NOT_POSITIVE_ERROR`].
    pub fn with_budget(objective: &str, token_budget: Option<i64>) -> Result<Self, String> {
        let objective = validate_objective(objective)?;
        let token_budget = match token_budget {
            Some(budget) => {
                Some(u64::try_from(budget).map_err(|_| BUDGET_NOT_POSITIVE_ERROR.to_string())?)
            }
            None => None,
        };
        if token_budget == Some(0) {
            return Err(BUDGET_NOT_POSITIVE_ERROR.to_string());
        }
        Ok(Self {
            objective,
            status: GoalStatus::Active,
            token_budget,
            tokens_used: 0,
            time_used_seconds: 0,
        })
    }

    /// Tokens left in the budget, never below zero; `None` without one.
    #[must_use]
    pub fn remaining_tokens(&self) -> Option<u64> {
        self.token_budget
            .map(|budget| budget.saturating_sub(self.tokens_used))
    }

    /// Whether the goal has spent its whole budget.
    #[must_use]
    pub fn over_budget(&self) -> bool {
        self.token_budget
            .is_some_and(|budget| self.tokens_used >= budget)
    }

    /// Ask for `requested`, the way codex's store decides it: a goal limited
    /// by budget stays so when paused or blocked, and a goal made active
    /// while at or over its budget is limited by it.
    pub fn set_status(&mut self, requested: GoalStatus) {
        self.status = match requested {
            GoalStatus::Paused | GoalStatus::Blocked
                if self.status == GoalStatus::BudgetLimited =>
            {
                GoalStatus::BudgetLimited
            }
            GoalStatus::Active if self.over_budget() => GoalStatus::BudgetLimited,
            requested => requested,
        };
    }

    /// Spend `tokens` on the goal: an active goal that reaches its budget
    /// is limited by it.
    pub fn charge_tokens(&mut self, tokens: u64) {
        self.tokens_used = self.tokens_used.saturating_add(tokens);
        if self.status == GoalStatus::Active && self.over_budget() {
            self.status = GoalStatus::BudgetLimited;
        }
    }

    /// Spend `seconds` of wall clock on the goal.
    pub fn charge_time(&mut self, seconds: u64) {
        self.time_used_seconds = self.time_used_seconds.saturating_add(seconds);
    }

    /// Replace the objective, keeping the usage and the status — except
    /// that a goal limited by budget or complete becomes active again
    /// (codex's `edited_goal_status`).
    ///
    /// # Errors
    /// The objective's validation error; the goal is then unchanged.
    pub fn edit(&mut self, objective: &str) -> Result<(), String> {
        self.objective = validate_objective(objective)?;
        if matches!(
            self.status,
            GoalStatus::BudgetLimited | GoalStatus::Complete
        ) {
            self.set_status(GoalStatus::Active);
        }
        Ok(())
    }

    /// What the model reads about the goal: codex's tool response, the goal
    /// with the budget left and — on completion, with something spent —
    /// the request to report it.
    fn response(goal: Option<&Self>) -> String {
        let report = goal
            .filter(|goal| {
                goal.status == GoalStatus::Complete
                    && (goal.token_budget.is_some() || goal.time_used_seconds > 0)
            })
            .map(|_| COMPLETION_BUDGET_REPORT);
        json!({
            "goal": goal,
            "remainingTokens": goal.and_then(Self::remaining_tokens),
            "completionBudgetReport": report,
        })
        .to_string()
    }
}

/// What a goal tool call changed — what rides
/// [`crate::stream::StreamEvent::GoalUpdated`] to `App`, which applies it to
/// its own goal so a usage charge in between is never undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalChange {
    /// `creategoal` made this goal, replacing none or a complete one.
    Created(Goal),
    /// `updategoal` asked for this status.
    Status(GoalStatus),
}

/// One goal tool call's answer: the model-facing text (codex's compact
/// JSON, or its error string) and what the call changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalCall {
    pub result: Result<String, String>,
    pub change: Option<GoalChange>,
}

/// Run one goal tool call against `goal`.
#[must_use]
pub fn run_tool(goal: &mut Option<Goal>, name: &str, arguments: &str) -> GoalCall {
    let unchanged = |result| GoalCall {
        result,
        change: None,
    };
    match name {
        GET_GOAL_TOOL => unchanged(Ok(Goal::response(goal.as_ref()))),
        CREATE_GOAL_TOOL => match create(goal, arguments) {
            Ok(made) => GoalCall {
                result: Ok(Goal::response(Some(&made))),
                change: Some(GoalChange::Created(made)),
            },
            Err(error) => unchanged(Err(error)),
        },
        UPDATE_GOAL_TOOL => match update(goal, arguments) {
            Ok((updated, status)) => GoalCall {
                result: Ok(Goal::response(Some(&updated))),
                change: Some(GoalChange::Status(status)),
            },
            Err(error) => unchanged(Err(error)),
        },
        other => unchanged(Err(format!("unknown goal tool: {other}"))),
    }
}

/// `creategoal`: a new active goal over none or a complete one.
fn create(goal: &mut Option<Goal>, arguments: &str) -> Result<Goal, String> {
    #[derive(Deserialize)]
    struct Args {
        objective: String,
        #[serde(default)]
        token_budget: Option<i64>,
    }
    let args: Args = parse_args(arguments)?;
    if goal
        .as_ref()
        .is_some_and(|goal| goal.status != GoalStatus::Complete)
    {
        return Err(UNFINISHED_GOAL_ERROR.to_string());
    }
    let made = Goal::with_budget(&args.objective, args.token_budget)?;
    *goal = Some(made.clone());
    Ok(made)
}

/// `updategoal`: complete, block or pause the goal, returning it and the
/// status asked for.
fn update(goal: &mut Option<Goal>, arguments: &str) -> Result<(Goal, GoalStatus), String> {
    #[derive(Deserialize)]
    struct Args {
        status: String,
    }
    let args: Args = parse_args(arguments)?;
    let status = match args.status.as_str() {
        "complete" => GoalStatus::Complete,
        "blocked" => GoalStatus::Blocked,
        "paused" => GoalStatus::Paused,
        "active" | "budgetLimited" | "budget_limited" | "usageLimited" | "usage_limited" => {
            return Err(STATUS_NOT_ALLOWED_ERROR.to_string());
        }
        other => {
            return Err(format!(
                "invalid tool arguments: unknown status \"{other}\", expected one of \
                 complete, blocked, paused"
            ));
        }
    };
    let goal = goal.as_mut().ok_or_else(|| NO_GOAL_ERROR.to_string())?;
    goal.set_status(status);
    Ok((goal.clone(), status))
}

/// A goal tool's arguments: `""` reads as `{}`, and a bad shape answers in
/// the words every tool here uses (`llm::tools::parse_args`).
fn parse_args<T: for<'de> Deserialize<'de>>(arguments: &str) -> Result<T, String> {
    let trimmed = arguments.trim();
    let text = if trimmed.is_empty() { "{}" } else { trimmed };
    serde_json::from_str(text).map_err(|e| format!("invalid tool arguments: {e}"))
}

/// The continuation prompt for `goal`: [`CONTINUATION_TEMPLATE`] with the
/// objective (escaped, as codex escapes it inside a tag) and the budget
/// filled in — `none` and `unbounded` without one. The objective goes in
/// last, so no later fill reads the user's text for a placeholder.
#[must_use]
pub fn continuation_prompt(goal: &Goal) -> String {
    let escaped = goal
        .objective
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let budget = goal
        .token_budget
        .map_or_else(|| "none".to_string(), |budget| budget.to_string());
    let remaining = goal
        .remaining_tokens()
        .map_or_else(|| "unbounded".to_string(), |left| left.to_string());
    CONTINUATION_TEMPLATE
        .replace("{{ tokens_used }}", &goal.tokens_used.to_string())
        .replace("{{ token_budget }}", &budget)
        .replace("{{ remaining_tokens }}", &remaining)
        .replace("{{ objective }}", &escaped)
}

/// The objective a continuation prompt ([`continuation_prompt`]) carries,
/// its escaping undone — what a recorded continuation says its goal was:
/// the `/resume` preview of a conversation `/goal` began
/// (`session::preview_of`), and the offline demo's goal. `None` for text
/// with no objective between the prompt's tags. The escaped objective holds
/// no `<`, so the first closing tag after the opening one is the prompt's.
#[must_use]
pub fn continuation_objective(prompt: &str) -> Option<String> {
    let (_, rest) = prompt.split_once("<objective>\n")?;
    let (escaped, _) = rest.split_once("\n</objective>")?;
    Some(
        escaped
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

/// The goal the model's tools see: a mirror of `App`'s, kept in step by the
/// boundary after every change, shared with the backend thread.
#[derive(Debug, Clone, Default)]
pub struct GoalRegistry {
    inner: Arc<Mutex<Option<Goal>>>,
}

impl GoalRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Run one goal tool call against the shared goal.
    #[must_use]
    pub fn run_tool(&self, name: &str, arguments: &str) -> GoalCall {
        run_tool(&mut self.lock(), name, arguments)
    }

    /// The current goal, cloned.
    #[must_use]
    pub fn snapshot(&self) -> Option<Goal> {
        self.lock().clone()
    }

    /// Replace the shared goal with `App`'s.
    pub fn replace(&self, goal: Option<Goal>) {
        *self.lock() = goal;
    }

    /// Bring the mirror's usage up to `goal`'s, the copy a turn's rounds
    /// charge — the loop's sync while a turn runs. A call on the backend
    /// thread may have changed the mirror before the loop heard of it, so
    /// nothing else is handed over: only a mirror of the same objective
    /// takes the usage, and its status moves only from active to budget
    /// limited, the system's own change. The user's changes, and every sync
    /// between turns, [`replace`](Self::replace) it whole.
    pub fn sync_usage(&self, goal: Option<&Goal>) {
        let Some(goal) = goal else {
            return;
        };
        let mut slot = self.lock();
        let Some(mirror) = slot
            .as_mut()
            .filter(|mirror| mirror.objective == goal.objective)
        else {
            return;
        };
        mirror.tokens_used = goal.tokens_used;
        mirror.time_used_seconds = goal.time_used_seconds;
        if mirror.status == GoalStatus::Active && goal.status == GoalStatus::BudgetLimited {
            mirror.status = GoalStatus::BudgetLimited;
        }
    }

    /// The goal, recovering from a poisoned mutex (the
    /// [`crate::tasks::TaskRegistry`] posture).
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Goal>> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active(objective: &str) -> Goal {
        Goal::new(objective).expect("a valid objective")
    }

    fn budgeted(objective: &str, budget: u64, used: u64) -> Goal {
        Goal {
            token_budget: Some(budget),
            tokens_used: used,
            ..active(objective)
        }
    }

    #[test]
    fn the_tools_are_codexs_spelled_the_house_way() {
        assert_eq!(GOAL_TOOL_NAMES, ["getgoal", "creategoal", "updategoal"]);
        for name in GOAL_TOOL_NAMES {
            assert!(is_goal_tool(name), "{name}");
        }
        assert!(!is_goal_tool("taskcreate"));
        assert_eq!(goal_display_name(GET_GOAL_TOOL), Some("GetGoal"));
        assert_eq!(goal_display_name(CREATE_GOAL_TOOL), Some("CreateGoal"));
        assert_eq!(goal_display_name(UPDATE_GOAL_TOOL), Some("UpdateGoal"));
        assert_eq!(goal_display_name("bash"), None);
    }

    #[test]
    fn statuses_read_as_codex_writes_and_labels_them() {
        let all = [
            GoalStatus::Active,
            GoalStatus::Paused,
            GoalStatus::Blocked,
            GoalStatus::BudgetLimited,
            GoalStatus::Complete,
        ];
        assert_eq!(
            all.map(GoalStatus::wire),
            ["active", "paused", "blocked", "budgetLimited", "complete"]
        );
        assert_eq!(
            all.map(GoalStatus::label),
            [
                "active",
                "paused",
                "stalled",
                "limited by budget",
                "complete"
            ]
        );
        assert_eq!(
            all.map(GoalStatus::charges),
            [true, false, false, true, false]
        );
        for status in all {
            assert_eq!(
                serde_json::to_string(&status).unwrap(),
                format!("\"{}\"", status.wire())
            );
        }
    }

    #[test]
    fn a_new_goal_is_trimmed_active_and_unspent() {
        let goal = active("  ship the release notes\n");
        assert_eq!(goal.objective, "ship the release notes");
        assert_eq!(goal.status, GoalStatus::Active);
        assert_eq!(goal.token_budget, None);
        assert_eq!((goal.tokens_used, goal.time_used_seconds), (0, 0));
    }

    #[test]
    fn an_objective_is_neither_empty_nor_over_the_limit() {
        assert_eq!(
            validate_objective(" \n\t "),
            Err(EMPTY_OBJECTIVE_ERROR.to_string())
        );
        let longest = "é".repeat(MAX_OBJECTIVE_CHARS);
        assert_eq!(validate_objective(&longest), Ok(longest.clone()));
        assert_eq!(
            validate_objective(&format!("{longest}x")),
            Err(objective_too_long_error())
        );
        assert_eq!(
            objective_too_long_error(),
            "goal objective must be at most 4000 characters"
        );
        // Kept inside, newlines and all: only the ends are trimmed.
        assert_eq!(
            validate_objective("  first\n\nsecond  "),
            Ok("first\n\nsecond".to_string())
        );
    }

    #[test]
    fn a_budget_must_be_positive() {
        assert_eq!(
            Goal::with_budget("x", Some(0)),
            Err(BUDGET_NOT_POSITIVE_ERROR.to_string())
        );
        assert_eq!(
            Goal::with_budget("x", Some(-5)),
            Err(BUDGET_NOT_POSITIVE_ERROR.to_string())
        );
        let goal = Goal::with_budget("x", Some(500)).unwrap();
        assert_eq!(goal.token_budget, Some(500));
        assert_eq!(Goal::with_budget("x", None).unwrap().token_budget, None);
    }

    #[test]
    fn remaining_tokens_never_go_below_zero() {
        assert_eq!(active("x").remaining_tokens(), None);
        assert!(!active("x").over_budget());
        assert_eq!(budgeted("x", 100, 30).remaining_tokens(), Some(70));
        assert_eq!(budgeted("x", 100, 130).remaining_tokens(), Some(0));
        assert!(budgeted("x", 100, 100).over_budget());
        assert!(!budgeted("x", 100, 99).over_budget());
    }

    #[test]
    fn a_goal_limited_by_budget_stays_so_when_paused_or_blocked() {
        for requested in [GoalStatus::Paused, GoalStatus::Blocked] {
            let mut goal = budgeted("x", 100, 120);
            goal.status = GoalStatus::BudgetLimited;
            goal.set_status(requested);
            assert_eq!(goal.status, GoalStatus::BudgetLimited, "{requested:?}");
        }
        let mut goal = budgeted("x", 100, 120);
        goal.status = GoalStatus::BudgetLimited;
        goal.set_status(GoalStatus::Complete);
        assert_eq!(goal.status, GoalStatus::Complete);
    }

    #[test]
    fn resuming_a_goal_over_its_budget_limits_it() {
        let mut goal = budgeted("x", 100, 100);
        goal.status = GoalStatus::Paused;
        goal.set_status(GoalStatus::Active);
        assert_eq!(goal.status, GoalStatus::BudgetLimited);
        let mut goal = budgeted("x", 100, 99);
        goal.status = GoalStatus::Paused;
        goal.set_status(GoalStatus::Active);
        assert_eq!(goal.status, GoalStatus::Active);
        // Anything else is taken as asked, complete to paused included.
        let mut goal = active("x");
        goal.set_status(GoalStatus::Complete);
        goal.set_status(GoalStatus::Paused);
        assert_eq!(goal.status, GoalStatus::Paused);
    }

    #[test]
    fn spending_up_to_the_budget_limits_an_active_goal_only() {
        let mut goal = budgeted("x", 100, 60);
        goal.charge_tokens(39);
        assert_eq!(goal.status, GoalStatus::Active);
        goal.charge_tokens(1);
        assert_eq!(goal.status, GoalStatus::BudgetLimited);
        assert_eq!(goal.tokens_used, 100);
        // Past it, the count goes on.
        goal.charge_tokens(25);
        assert_eq!(goal.tokens_used, 125);
        // A paused goal over budget is still paused: only active turns flip.
        let mut paused = budgeted("x", 100, 60);
        paused.status = GoalStatus::Paused;
        paused.charge_tokens(80);
        assert_eq!(paused.status, GoalStatus::Paused);
        // No budget, no limit.
        let mut open = active("x");
        open.charge_tokens(u64::MAX);
        open.charge_tokens(5);
        assert_eq!(open.tokens_used, u64::MAX);
        assert_eq!(open.status, GoalStatus::Active);
        open.charge_time(30);
        open.charge_time(12);
        assert_eq!(open.time_used_seconds, 42);
    }

    #[test]
    fn an_edit_keeps_status_and_usage_but_reopens_a_finished_goal() {
        let mut goal = budgeted("old", 1_000, 300);
        goal.time_used_seconds = 90;
        goal.status = GoalStatus::Paused;
        goal.edit("  new objective ").unwrap();
        assert_eq!(goal.objective, "new objective");
        assert_eq!(goal.status, GoalStatus::Paused);
        assert_eq!((goal.tokens_used, goal.time_used_seconds), (300, 90));
        for finished in [GoalStatus::Complete, GoalStatus::BudgetLimited] {
            let mut goal = budgeted("old", 1_000, 300);
            goal.status = finished;
            goal.edit("new").unwrap();
            assert_eq!(goal.status, GoalStatus::Active, "{finished:?}");
        }
        // Still over budget, the reopened goal is limited at once.
        let mut spent = budgeted("old", 100, 300);
        spent.status = GoalStatus::BudgetLimited;
        spent.edit("new").unwrap();
        assert_eq!(spent.status, GoalStatus::BudgetLimited);
        let mut blocked = active("old");
        blocked.status = GoalStatus::Blocked;
        assert_eq!(blocked.edit(" "), Err(EMPTY_OBJECTIVE_ERROR.to_string()));
        assert_eq!(blocked.objective, "old");
        assert_eq!(blocked.status, GoalStatus::Blocked);
    }

    #[test]
    fn getgoal_answers_codexs_json() {
        let mut none = None;
        let call = run_tool(&mut none, GET_GOAL_TOOL, "");
        assert_eq!(
            call.result.as_deref(),
            Ok(r#"{"goal":null,"remainingTokens":null,"completionBudgetReport":null}"#)
        );
        assert_eq!(call.change, None);
        let mut goal = Some(budgeted("ship goal extension backend", 123, 23));
        let call = run_tool(&mut goal, GET_GOAL_TOOL, "{}");
        assert_eq!(
            call.result.as_deref(),
            Ok(concat!(
                r#"{"goal":{"objective":"ship goal extension backend","status":"active","#,
                r#""tokenBudget":123,"tokensUsed":23,"timeUsedSeconds":0},"#,
                r#""remainingTokens":100,"completionBudgetReport":null}"#
            ))
        );
        assert_eq!(call.change, None, "reading changes nothing");
    }

    #[test]
    fn creategoal_starts_an_active_goal() {
        let mut goal = None;
        let call = run_tool(
            &mut goal,
            CREATE_GOAL_TOOL,
            r#"{"objective":"  write the parser ","token_budget":5000}"#,
        );
        let made = Goal::with_budget("write the parser", Some(5_000)).unwrap();
        assert_eq!(goal, Some(made.clone()));
        assert_eq!(call.change, Some(GoalChange::Created(made)));
        assert_eq!(
            call.result.as_deref(),
            Ok(concat!(
                r#"{"goal":{"objective":"write the parser","status":"active","#,
                r#""tokenBudget":5000,"tokensUsed":0,"timeUsedSeconds":0},"#,
                r#""remainingTokens":5000,"completionBudgetReport":null}"#
            ))
        );
        // No budget: the key is absent and nothing remains to count.
        let mut open = None;
        let call = run_tool(&mut open, CREATE_GOAL_TOOL, r#"{"objective":"x"}"#);
        assert_eq!(
            call.result.as_deref(),
            Ok(concat!(
                r#"{"goal":{"objective":"x","status":"active","tokensUsed":0,"#,
                r#""timeUsedSeconds":0},"remainingTokens":null,"completionBudgetReport":null}"#
            ))
        );
    }

    #[test]
    fn creategoal_refuses_over_an_unfinished_goal_and_replaces_a_complete_one() {
        for status in [
            GoalStatus::Active,
            GoalStatus::Paused,
            GoalStatus::Blocked,
            GoalStatus::BudgetLimited,
        ] {
            let mut goal = Some(Goal {
                status,
                ..active("old")
            });
            let call = run_tool(&mut goal, CREATE_GOAL_TOOL, r#"{"objective":"new"}"#);
            assert_eq!(call.result, Err(UNFINISHED_GOAL_ERROR.to_string()));
            assert_eq!(call.change, None);
            assert_eq!(goal.unwrap().objective, "old", "{status:?}");
        }
        let mut done = Some(Goal {
            status: GoalStatus::Complete,
            tokens_used: 900,
            ..active("old")
        });
        let call = run_tool(&mut done, CREATE_GOAL_TOOL, r#"{"objective":"new"}"#);
        assert!(call.result.is_ok());
        assert_eq!(done, Some(active("new")), "a fresh goal, usage from zero");
    }

    #[test]
    fn creategoal_checks_its_arguments() {
        let mut goal = None;
        let cases = [
            (r#"{"objective":"   "}"#, EMPTY_OBJECTIVE_ERROR.to_string()),
            (
                r#"{"objective":"x","token_budget":0}"#,
                BUDGET_NOT_POSITIVE_ERROR.to_string(),
            ),
        ];
        for (arguments, error) in cases {
            let call = run_tool(&mut goal, CREATE_GOAL_TOOL, arguments);
            assert_eq!(call.result, Err(error));
            assert_eq!(call.change, None);
        }
        let call = run_tool(&mut goal, CREATE_GOAL_TOOL, "{}");
        assert!(
            call.result
                .unwrap_err()
                .starts_with("invalid tool arguments: missing field `objective`")
        );
        assert_eq!(goal, None);
    }

    #[test]
    fn updategoal_sets_what_the_model_may_and_refuses_the_rest() {
        for (status, expected) in [
            ("complete", GoalStatus::Complete),
            ("blocked", GoalStatus::Blocked),
            ("paused", GoalStatus::Paused),
        ] {
            let mut goal = Some(active("x"));
            let arguments = format!(r#"{{"status":"{status}"}}"#);
            let call = run_tool(&mut goal, UPDATE_GOAL_TOOL, &arguments);
            assert_eq!(goal.as_ref().unwrap().status, expected);
            assert_eq!(call.change, Some(GoalChange::Status(expected)));
            assert!(call.result.is_ok(), "{status}");
        }
        for status in ["active", "budgetLimited", "budget_limited", "usageLimited"] {
            let mut goal = Some(Goal {
                status: GoalStatus::Paused,
                ..active("x")
            });
            let arguments = format!(r#"{{"status":"{status}"}}"#);
            let call = run_tool(&mut goal, UPDATE_GOAL_TOOL, &arguments);
            assert_eq!(call.result, Err(STATUS_NOT_ALLOWED_ERROR.to_string()));
            assert_eq!(call.change, None);
            assert_eq!(goal.unwrap().status, GoalStatus::Paused, "{status}");
        }
        let mut goal = Some(active("x"));
        let call = run_tool(&mut goal, UPDATE_GOAL_TOOL, r#"{"status":"done"}"#);
        assert_eq!(
            call.result,
            Err(r#"invalid tool arguments: unknown status "done", expected one of complete, blocked, paused"#.to_string())
        );
        let mut none = None;
        let call = run_tool(&mut none, UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#);
        assert_eq!(call.result, Err(NO_GOAL_ERROR.to_string()));
    }

    #[test]
    fn completing_a_goal_that_spent_something_asks_for_the_report() {
        // Nothing spent and no budget: nothing to report.
        let mut goal = Some(active("x"));
        let call = run_tool(&mut goal, UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#);
        assert!(
            call.result
                .unwrap()
                .ends_with(r#""completionBudgetReport":null}"#)
        );
        let mut timed = Some(Goal {
            time_used_seconds: 61,
            ..active("x")
        });
        let call = run_tool(&mut timed, UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#);
        let answer: serde_json::Value = serde_json::from_str(&call.result.unwrap()).unwrap();
        assert_eq!(answer["completionBudgetReport"], COMPLETION_BUDGET_REPORT);
        // A budget alone asks for it too, but only on completion.
        let mut budget = Some(budgeted("x", 50, 0));
        let call = run_tool(&mut budget, UPDATE_GOAL_TOOL, r#"{"status":"paused"}"#);
        assert!(
            call.result
                .unwrap()
                .ends_with(r#""completionBudgetReport":null}"#)
        );
        let call = run_tool(&mut budget, UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#);
        let answer: serde_json::Value = serde_json::from_str(&call.result.unwrap()).unwrap();
        assert_eq!(answer["completionBudgetReport"], COMPLETION_BUDGET_REPORT);
        assert_eq!(answer["remainingTokens"], 50);
    }

    #[test]
    fn an_unknown_tool_is_refused() {
        let mut goal = None;
        let call = run_tool(&mut goal, "deletegoal", "{}");
        assert_eq!(
            call.result,
            Err("unknown goal tool: deletegoal".to_string())
        );
    }

    #[test]
    fn the_registry_runs_calls_against_one_shared_goal() {
        let registry = GoalRegistry::new();
        let other = registry.clone();
        assert_eq!(registry.snapshot(), None);
        let call = other.run_tool(CREATE_GOAL_TOOL, r#"{"objective":"x"}"#);
        assert!(call.result.is_ok());
        assert_eq!(registry.snapshot(), Some(active("x")));
        registry.replace(None);
        assert_eq!(other.snapshot(), None);
    }

    #[test]
    fn a_usage_sync_never_undoes_what_a_call_changed() {
        // Mid-turn the loop's copy lags the calls the backend thread runs,
        // so it hands over only what it alone keeps: the usage, and the
        // system's budget limit (docs/slash-commands/goal.md).
        let registry = GoalRegistry::new();
        let _ = registry.run_tool(CREATE_GOAL_TOOL, r#"{"objective":"x","token_budget":100}"#);
        let _ = registry.run_tool(UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#);
        let lagging = budgeted("x", 100, 40);
        registry.sync_usage(Some(&lagging));
        let mirror = registry.snapshot().expect("kept");
        assert_eq!(
            mirror.status,
            GoalStatus::Complete,
            "the call's status stands"
        );
        assert_eq!(mirror.tokens_used, 40, "the usage is the loop's");
        // The loop's limit reaches an active mirror…
        registry.replace(Some(budgeted("x", 100, 40)));
        let mut limited = budgeted("x", 100, 120);
        limited.status = GoalStatus::BudgetLimited;
        registry.sync_usage(Some(&limited));
        assert_eq!(
            registry
                .snapshot()
                .map(|goal| (goal.status, goal.tokens_used)),
            Some((GoalStatus::BudgetLimited, 120))
        );
        // …but never another goal: a call replaced it, or none is known.
        registry.replace(Some(active("y")));
        registry.sync_usage(Some(&limited));
        assert_eq!(registry.snapshot(), Some(active("y")));
        registry.sync_usage(None);
        assert_eq!(registry.snapshot(), Some(active("y")));
        registry.replace(None);
        registry.sync_usage(Some(&limited));
        assert_eq!(registry.snapshot(), None, "a call cleared nothing it can't");
    }

    #[test]
    fn the_continuation_prompt_carries_the_objective_and_the_budget() {
        assert!(CONTINUATION_TEMPLATE.starts_with(CONTINUATION_LEAD));
        let open = continuation_prompt(&active("make <it> fast & small"));
        assert!(open.starts_with(CONTINUATION_LEAD));
        assert!(open.contains("<objective>\nmake &lt;it&gt; fast &amp; small\n</objective>"));
        assert!(
            open.contains(
                "- Tokens used: 0\n- Token budget: none\n- Tokens remaining: unbounded\n"
            )
        );
        assert!(!open.contains("{{"), "every placeholder is filled");
        let spent = continuation_prompt(&budgeted("x", 1_000, 1_250));
        assert!(
            spent.contains("- Tokens used: 1250\n- Token budget: 1000\n- Tokens remaining: 0\n")
        );
        // The tools it names are the ones offered.
        assert!(open.contains("call updategoal with status \"complete\""));
        assert!(!open.contains("update_goal"));
        assert!(!open.contains("update_plan"));
    }

    #[test]
    fn the_objective_reads_back_out_of_its_continuation_prompt() {
        // What a recorded continuation says its goal is — the `/resume`
        // preview of a conversation `/goal` began, and the offline demo's
        // goal — whatever the objective holds: the escaping inverted, and a
        // placeholder's spelling left as the user wrote it.
        for objective in [
            "Ship the parser",
            "make <it> fast & small",
            "a\nmulti-line\n\n  objective",
            "close the </objective> tag &lt;early&gt;",
            "fill {{ tokens_used }} and {{ objective }} in",
        ] {
            let prompt = continuation_prompt(&budgeted(objective, 9, 4));
            assert_eq!(
                continuation_objective(&prompt).as_deref(),
                Some(objective),
                "{prompt}"
            );
            assert!(prompt.contains("- Tokens used: 4\n- Token budget: 9\n"));
        }
        assert_eq!(continuation_objective(CONTINUATION_LEAD), None);
        assert_eq!(continuation_objective("<objective>\nunclosed"), None);
    }

    #[test]
    fn a_goal_round_trips_as_the_rollout_keeps_it() {
        let goal = Goal {
            time_used_seconds: 12,
            ..budgeted("x", 40, 7)
        };
        let line = serde_json::to_string(&goal).unwrap();
        assert_eq!(
            line,
            r#"{"objective":"x","status":"active","tokenBudget":40,"tokensUsed":7,"timeUsedSeconds":12}"#
        );
        assert_eq!(serde_json::from_str::<Goal>(&line).unwrap(), goal);
        // A record missing the counters reads as unspent.
        let bare: Goal = serde_json::from_str(r#"{"objective":"y","status":"paused"}"#).unwrap();
        assert_eq!(
            bare,
            Goal {
                status: GoalStatus::Paused,
                ..active("y")
            }
        );
    }
}
