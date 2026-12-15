//! The session's goal (`/goal`): one objective the agent keeps working
//! toward across turns until it is achieved, paused, cleared, or stuck —
//! openai/codex's thread goal. See `docs/slash-commands/goal.md`.
//!
//! Pure: the statuses and what moves a goal between them, the `/goal`
//! command's grammar and its list's controls, the continuation note a goal
//! turn opens on, and the goal tools' operations and results.
//! [`crate::app::App`] holds the goal; the backend's goal tools work on a
//! shared copy ([`GoalRegistry`]) the loop keeps equal to it.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

/// The command's name, without its slash.
pub const GOAL_COMMAND: &str = "goal";

/// The longest objective a goal takes, in characters — codex's
/// `MAX_THREAD_GOAL_OBJECTIVE_CHARS`.
pub const MAX_OBJECTIVE_CHARS: usize = 4_000;

/// How many goal turns in a row may end without a tool call before the goal
/// stalls — codex's no-activity breaker, counted on tool calls.
pub const IDLE_GOAL_TURNS_LIMIT: u32 = 3;

/// The model's tool that reads the goal (codex's name).
pub const GET_GOAL_TOOL: &str = "get_goal";
/// The model's tool that sets a goal when asked to (codex's name).
pub const CREATE_GOAL_TOOL: &str = "create_goal";
/// The model's tool that marks the goal complete, blocked or paused
/// (codex's name).
pub const UPDATE_GOAL_TOOL: &str = "update_goal";
/// Every goal tool's wire name.
pub const GOAL_TOOL_NAMES: [&str; 3] = [GET_GOAL_TOOL, CREATE_GOAL_TOOL, UPDATE_GOAL_TOOL];

/// Whether `name` is one of the goal tools.
#[must_use]
pub fn is_goal_tool(name: &str) -> bool {
    GOAL_TOOL_NAMES.contains(&name)
}

/// A goal tool's cell name (`UpdateGoal`), or `None` for any other tool.
#[must_use]
pub fn goal_display_name(name: &str) -> Option<&'static str> {
    match name {
        GET_GOAL_TOOL => Some("GetGoal"),
        CREATE_GOAL_TOOL => Some("CreateGoal"),
        UPDATE_GOAL_TOOL => Some("UpdateGoal"),
        _ => None,
    }
}

/// A goal tool's wire name (`update_goal`) from its cell name
/// (`UpdateGoal`) — the inverse of [`goal_display_name`], for the context
/// replay, which names each call as the model made it.
#[must_use]
pub fn goal_wire_name(display: &str) -> Option<&'static str> {
    GOAL_TOOL_NAMES
        .into_iter()
        .find(|tool| goal_display_name(tool) == Some(display))
}

/// Whether `name` is a goal tool's cell name (`UpdateGoal`) — what a
/// [`crate::app::ToolCall`] records. A turn that called only these did no
/// work toward the goal.
#[must_use]
pub fn is_goal_cell(name: &str) -> bool {
    goal_wire_name(name).is_some()
}

/// Where a goal stands. Only an active goal is worked on by goal turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    /// Being worked on: a turn that finishes normally is followed by a goal
    /// turn.
    Active,
    /// Stopped by the user (`/goal pause`, Esc) or, at the user's request,
    /// by the model.
    Paused,
    /// The agent is stuck: the model said so, a turn failed, or goal turns
    /// stopped calling tools. Shown as *stalled*.
    Blocked,
    /// The goal spent its token budget.
    BudgetLimited,
    /// Achieved, by the model's word.
    Complete,
}

impl GoalStatus {
    /// The word the screen uses for the status — codex's
    /// `goal_status_label`.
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

    /// The status as the goal tools report it — codex's protocol
    /// spelling.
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

    /// Whether the goal still wants work: every status but complete. An
    /// unfinished goal is asked about before a new objective replaces it,
    /// and refuses the model's `create_goal`.
    #[must_use]
    pub const fn is_unfinished(self) -> bool {
        !matches!(self, Self::Complete)
    }

    /// Whether what the session spends now counts toward the goal: while
    /// it is active, and while a budget-limited goal's last turn runs out.
    #[must_use]
    pub const fn is_accounted(self) -> bool {
        matches!(self, Self::Active | Self::BudgetLimited)
    }
}

/// The session's goal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    /// Which goal this is: a new objective (set, replaced, or created by
    /// the model) takes a new id, an edit keeps it. How the loop tells the
    /// model's new goal from an update to the one it had
    /// ([`crate::app::App::adopt_goal`]).
    pub id: u64,
    /// What to achieve, as the user (or the model's `create_goal`) put it.
    pub objective: String,
    pub status: GoalStatus,
    /// The tokens the goal may spend, when one was asked for
    /// (`create_goal`'s `token_budget`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_budget: Option<u64>,
    /// The tokens spent toward it: each usage frame's uncached input and
    /// output while it was active or budget-limited.
    #[serde(default)]
    pub tokens_used: u64,
    /// The time spent toward it: each goal-accounted turn's length.
    #[serde(default)]
    pub seconds_used: u64,
}

impl Goal {
    /// A new active goal with nothing spent.
    #[must_use]
    pub fn new(id: u64, objective: impl Into<String>, token_budget: Option<u64>) -> Self {
        Self {
            id,
            objective: objective.into(),
            status: GoalStatus::Active,
            token_budget,
            tokens_used: 0,
            seconds_used: 0,
        }
    }

    /// The tokens left in the budget, `None` without one.
    #[must_use]
    pub fn remaining_tokens(&self) -> Option<u64> {
        self.token_budget
            .map(|budget| budget.saturating_sub(self.tokens_used))
    }

    /// Whether the goal has spent its whole budget.
    #[must_use]
    pub fn budget_spent(&self) -> bool {
        self.token_budget
            .is_some_and(|budget| self.tokens_used >= budget)
    }

    /// Count `tokens` toward the goal while it is worked on (active or
    /// budget-limited), and limit an active goal whose budget they reach.
    pub fn spend(&mut self, tokens: u64) {
        if !self.status.is_accounted() {
            return;
        }
        self.tokens_used = self.tokens_used.saturating_add(tokens);
        if self.status == GoalStatus::Active && self.budget_spent() {
            self.status = GoalStatus::BudgetLimited;
        }
    }

    /// Resume the goal: active again, unless its budget is already spent
    /// (codex's clamp, which keeps such a goal budget-limited).
    pub fn resume(&mut self) {
        self.status = if self.budget_spent() {
            GoalStatus::BudgetLimited
        } else {
            GoalStatus::Active
        };
    }
}

/// The `/goal` controls, in the order the `/goal ` list shows them
/// (codex's `GOAL_CONTROLS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GoalControl {
    Clear,
    Edit,
    Pause,
    Resume,
}

impl GoalControl {
    /// Every control, in list order.
    pub const ALL: [Self; 4] = [Self::Clear, Self::Edit, Self::Pause, Self::Resume];

    /// The word that names the control after `/goal `.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Edit => "edit",
            Self::Pause => "pause",
            Self::Resume => "resume",
        }
    }

    /// The control `word` names, case-insensitive; `None` for any other
    /// word.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|control| control.word().eq_ignore_ascii_case(word))
    }
}

/// What follows `/goal` in `text` — everything after the command's name —
/// when the draft starts with `/goal` in any case followed by the end or
/// whitespace; `None` when it is not a `/goal` draft.
fn goal_rest(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('/')?;
    let name = rest.get(..GOAL_COMMAND.len())?;
    if !name.eq_ignore_ascii_case(GOAL_COMMAND) {
        return None;
    }
    let after = &rest[GOAL_COMMAND.len()..];
    (after.is_empty() || after.starts_with(char::is_whitespace)).then_some(after)
}

/// What a `/goal` draft asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalCommand {
    /// `/goal` alone: show the goal.
    Show,
    /// `/goal <objective>`: set a goal (trimmed, never empty).
    Set(String),
    /// `/goal clear|edit|pause|resume`: run a control.
    Control(GoalControl),
}

/// The draft as a `/goal` command, or `None` when it is not one: `/goal`
/// in any case, then the end or whitespace. A control is recognised only
/// as the **whole** argument, case-insensitive (codex's rule), so
/// `/goal pause the build first` is an objective.
#[must_use]
pub fn parse_goal_command(text: &str) -> Option<GoalCommand> {
    let argument = goal_rest(text)?.trim();
    if argument.is_empty() {
        return Some(GoalCommand::Show);
    }
    Some(match GoalControl::parse(argument) {
        Some(control) => GoalCommand::Control(control),
        None => GoalCommand::Set(argument.to_string()),
    })
}

/// The word the `/goal ` list filters on: `Some` while the draft is
/// `/goal`, spaces, and at most one word with nothing after it, all on
/// the first line — `Some("")` for `/goal ` itself. `None` otherwise,
/// which hides the list (a line break means an objective is being typed).
#[must_use]
pub fn goal_argument(text: &str) -> Option<&str> {
    let rest = goal_rest(text)?;
    let word = rest.trim_start();
    let gap = &rest[..rest.len() - word.len()];
    let spaced = !gap.is_empty() && !gap.contains('\n');
    (spaced && !word.contains(char::is_whitespace)).then_some(word)
}

/// The controls whose word starts with `word`, case-insensitive, in list
/// order — every control for an empty word.
#[must_use]
pub fn matching_controls(word: &str) -> Vec<GoalControl> {
    let word = word.to_ascii_lowercase();
    GoalControl::ALL
        .into_iter()
        .filter(|control| control.word().starts_with(&word))
        .collect()
}

/// The continuation note's template — codex's `continuation.md`
/// (Apache-2.0), adapted (`docs/slash-commands/goal.md` *Goal turns*).
const CONTINUATION_TEMPLATE: &str = include_str!("../prompts/goal_continuation.md");

/// How a continuation note opens: the tag the offline demo knows a goal
/// turn by, and [`note_objective`] a goal turn's note.
pub const GOAL_NOTE_OPEN: &str = "<goal_context>";

/// The note a goal turn opens on — what the model reads in place of a user
/// message: keep at the objective (inline, as data), the budget, and
/// codex's continuation rules (work from evidence, the no-progress check,
/// the completion and blocked audits).
#[must_use]
pub fn continuation_note(goal: &Goal) -> String {
    let objective = goal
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
        // Last, so nothing in the objective is read as a placeholder.
        .replace("{{ objective }}", &objective)
}

/// The objective a continuation note carries, as the user typed it — what
/// names a conversation a goal started (`session::preview_of`). `None` for
/// any other text.
#[must_use]
pub fn note_objective(note: &str) -> Option<String> {
    let rest = note.strip_prefix(GOAL_NOTE_OPEN)?;
    let start = rest.find(OBJECTIVE_OPEN)? + OBJECTIVE_OPEN.len();
    let len = rest[start..].find(OBJECTIVE_CLOSE)?;
    // `continuation_note`'s escaping undone: `&` was escaped first, so it
    // is restored last.
    Some(
        rest[start..start + len]
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

/// What the objective sits between in a continuation note
/// (`prompts/goal_continuation.md`).
const OBJECTIVE_OPEN: &str = "<objective>\n";
const OBJECTIVE_CLOSE: &str = "\n</objective>";

/// What the goal tools share with the loop: the goal, and the id the next
/// new one takes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoalSlot {
    pub goal: Option<Goal>,
    pub next_id: u64,
}

/// The shared [`GoalSlot`]: the goal tools change it on the tool thread
/// while the loop replaces it from [`crate::app::App::goal`] — the
/// [`crate::tasks::TaskRegistry`] pattern. Cloneable; every clone shares
/// one slot.
#[derive(Debug, Clone, Default)]
pub struct GoalRegistry {
    inner: Arc<Mutex<GoalSlot>>,
}

impl GoalRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The slot as it stands, cloned.
    #[must_use]
    pub fn snapshot(&self) -> GoalSlot {
        self.lock().clone()
    }

    /// Replace the slot — the loop, after the goal changed outside a tool.
    pub fn replace(&self, slot: GoalSlot) {
        *self.lock() = slot;
    }

    /// Run one goal tool call against the slot: the model-facing JSON, or
    /// the refusal the model reads.
    ///
    /// # Errors
    ///
    /// The call's refusal: bad arguments, a goal that is still unfinished
    /// (`create_goal`), no goal or a status the model may not set
    /// (`update_goal`), or an unknown tool.
    pub fn run_tool(&self, name: &str, arguments: &str) -> Result<String, String> {
        self.lock().run_tool(name, arguments)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, GoalSlot> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A goal tool call's result paired with the row its cell shows: the
/// model reads the JSON, a person reads how the goal stands
/// (`Goal active`). A refusal reads the same to both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalToolAnswer {
    /// What the model reads: the goal as JSON, or the refusal.
    pub result: Result<String, String>,
    /// What the cell shows under its header.
    pub display: String,
}

impl GoalRegistry {
    /// Run one goal tool call, as [`GoalRegistry::run_tool`] does, and say
    /// how the goal stands after it — under the one lock, so the row
    /// describes the goal the call left.
    #[must_use]
    pub fn answer(&self, name: &str, arguments: &str) -> GoalToolAnswer {
        let mut slot = self.lock();
        let result = slot.run_tool(name, arguments);
        let display = match &result {
            Ok(_) => slot.status_row(name == GET_GOAL_TOOL),
            Err(refusal) => refusal.clone(),
        };
        GoalToolAnswer { result, display }
    }
}

impl GoalSlot {
    /// Run one goal tool call (see [`GoalRegistry::run_tool`]).
    ///
    /// # Errors
    ///
    /// As [`GoalRegistry::run_tool`].
    pub fn run_tool(&mut self, name: &str, arguments: &str) -> Result<String, String> {
        match name {
            GET_GOAL_TOOL => Ok(self.answer(false)),
            CREATE_GOAL_TOOL => self.create(arguments),
            UPDATE_GOAL_TOOL => self.update(arguments),
            other => Err(format!("unknown goal tool: {other}")),
        }
    }

    /// `create_goal`: a new active goal, when there is none or it is
    /// complete.
    fn create(&mut self, arguments: &str) -> Result<String, String> {
        let args: CreateGoalArgs = parse_args(arguments)?;
        let objective = validate_objective(&args.objective)?;
        let token_budget = match args.token_budget {
            Some(budget) if budget <= 0 => {
                return Err("goal budgets must be positive when provided".to_string());
            }
            budget => budget.and_then(|budget| u64::try_from(budget).ok()),
        };
        if self
            .goal
            .as_ref()
            .is_some_and(|goal| goal.status.is_unfinished())
        {
            return Err(
                "cannot create a new goal because this session has an unfinished \
                 goal; complete the existing goal first"
                    .to_string(),
            );
        }
        self.goal = Some(Goal::new(self.next_id, objective, token_budget));
        self.next_id = self.next_id.saturating_add(1);
        Ok(self.answer(false))
    }

    /// `update_goal`: mark the goal complete, blocked or paused — a
    /// budget-limited goal stays so unless it is complete.
    fn update(&mut self, arguments: &str) -> Result<String, String> {
        let args: UpdateGoalArgs = parse_args(arguments)?;
        let status = match args.status.as_str() {
            "complete" => GoalStatus::Complete,
            "blocked" => GoalStatus::Blocked,
            "paused" => GoalStatus::Paused,
            _ => return Err(UPDATE_REFUSAL.to_string()),
        };
        let Some(goal) = self.goal.as_mut() else {
            return Err("cannot update goal because this session has no goal".to_string());
        };
        if status == GoalStatus::Complete || goal.status != GoalStatus::BudgetLimited {
            goal.status = status;
        }
        Ok(self.answer(status == GoalStatus::Complete))
    }

    /// How the goal stands, as a cell's row: `Goal active`, the objective
    /// after it when `with_objective` (`get_goal`, whose header names
    /// none), or `No goal is set`.
    fn status_row(&self, with_objective: bool) -> String {
        match &self.goal {
            None => NO_GOAL_ROW.to_string(),
            Some(goal) if with_objective => {
                format!("Goal {}: {}", goal.status.label(), goal.objective)
            }
            Some(goal) => format!("Goal {}", goal.status.label()),
        }
    }

    /// The tools' answer: the goal in codex's shape, what is left of its
    /// budget, and — for a completion that spent a budget or time — the
    /// instruction to report the final usage.
    fn answer(&self, completed: bool) -> String {
        let goal = self.goal.as_ref();
        let mut answer = serde_json::json!({
            "goal": goal.map(|goal| serde_json::json!({
                "objective": goal.objective,
                "status": goal.status.wire(),
                "tokenBudget": goal.token_budget,
                "tokensUsed": goal.tokens_used,
                "timeUsedSeconds": goal.seconds_used,
            })),
            "remainingTokens": goal.and_then(Goal::remaining_tokens),
        });
        let reports = goal.is_some_and(|goal| goal.token_budget.is_some() || goal.seconds_used > 0);
        if completed && reports {
            answer["completionBudgetReport"] = COMPLETION_REPORT.into();
        }
        answer.to_string()
    }
}

/// The row a goal tool's cell shows when the session has no goal.
const NO_GOAL_ROW: &str = "No goal is set";

/// What `update_goal` answers a status the model may not set — codex's
/// words.
const UPDATE_REFUSAL: &str = "update_goal can only mark the existing goal complete, blocked, \
     or paused at the user's explicit request; resume, budget-limited, and usage-limited \
     status changes are controlled by the user or system";

/// What a completion that spent a budget or time asks the model to say —
/// codex's `completionBudgetReport`.
const COMPLETION_REPORT: &str = "Goal achieved. Report final usage from this tool result's \
     structured goal fields. If `goal.tokenBudget` is present, include token usage from \
     `goal.tokensUsed` and `goal.tokenBudget`. If `goal.timeUsedSeconds` is greater than 0, \
     summarize elapsed time in a concise, human-friendly form appropriate to the response \
     language.";

/// `create_goal`'s arguments.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateGoalArgs {
    objective: String,
    #[serde(default)]
    token_budget: Option<i64>,
}

/// `update_goal`'s arguments.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateGoalArgs {
    status: String,
}

/// A tool call's arguments: an empty text reads as `{}`.
fn parse_args<T: for<'de> Deserialize<'de>>(arguments: &str) -> Result<T, String> {
    let trimmed = arguments.trim();
    let text = if trimmed.is_empty() { "{}" } else { trimmed };
    serde_json::from_str(text).map_err(|e| format!("invalid tool arguments: {e}"))
}

/// The objective as a goal keeps it: trimmed, never empty, at most
/// [`MAX_OBJECTIVE_CHARS`] characters.
///
/// # Errors
///
/// Codex's validation messages, for an empty or an overlong objective.
pub fn validate_objective(objective: &str) -> Result<&str, String> {
    let objective = objective.trim();
    if objective.is_empty() {
        return Err("goal objective must not be empty".to_string());
    }
    if objective.chars().count() > MAX_OBJECTIVE_CHARS {
        return Err(format!(
            "goal objective must be at most {MAX_OBJECTIVE_CHARS} characters"
        ));
    }
    Ok(objective)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn goal(status: GoalStatus) -> Goal {
        Goal {
            status,
            ..Goal::new(1, "ship it", None)
        }
    }

    fn parse(text: &str) -> Value {
        serde_json::from_str(text).expect("a goal tool answers in JSON")
    }

    #[test]
    fn the_goal_tools_are_known_by_name_and_wear_codexs_names() {
        for name in GOAL_TOOL_NAMES {
            assert!(is_goal_tool(name), "{name}");
        }
        assert!(!is_goal_tool("taskcreate"));
        assert_eq!(goal_display_name(GET_GOAL_TOOL), Some("GetGoal"));
        assert_eq!(goal_display_name(CREATE_GOAL_TOOL), Some("CreateGoal"));
        assert_eq!(goal_display_name(UPDATE_GOAL_TOOL), Some("UpdateGoal"));
        assert_eq!(goal_display_name("bash"), None);
        assert!(is_goal_cell("UpdateGoal"));
        assert!(is_goal_cell("GetGoal"));
        assert!(
            !is_goal_cell("update_goal"),
            "a cell wears the display name"
        );
        assert!(!is_goal_cell("Bash"));
    }

    #[test]
    fn statuses_read_as_codex_labels_them() {
        let labels: Vec<&str> = [
            GoalStatus::Active,
            GoalStatus::Paused,
            GoalStatus::Blocked,
            GoalStatus::BudgetLimited,
            GoalStatus::Complete,
        ]
        .iter()
        .map(|status| status.label())
        .collect();
        assert_eq!(
            labels,
            [
                "active",
                "paused",
                "stalled",
                "limited by budget",
                "complete"
            ]
        );
        assert_eq!(GoalStatus::BudgetLimited.wire(), "budgetLimited");
        assert_eq!(GoalStatus::Blocked.wire(), "blocked");
        assert!(GoalStatus::Paused.is_unfinished());
        assert!(!GoalStatus::Complete.is_unfinished());
    }

    #[test]
    fn a_new_goal_is_active_with_nothing_spent() {
        let goal = Goal::new(7, "fix the build", Some(1_000));
        assert_eq!(goal.status, GoalStatus::Active);
        assert_eq!(goal.id, 7);
        assert_eq!((goal.tokens_used, goal.seconds_used), (0, 0));
        assert_eq!(goal.remaining_tokens(), Some(1_000));
        assert_eq!(Goal::new(1, "x", None).remaining_tokens(), None);
    }

    #[test]
    fn spending_counts_only_while_worked_on_and_the_budget_limits_it() {
        let mut goal = Goal::new(1, "x", Some(100));
        goal.spend(60);
        assert_eq!((goal.tokens_used, goal.status), (60, GoalStatus::Active));
        goal.spend(50);
        assert_eq!(goal.tokens_used, 110);
        assert_eq!(goal.status, GoalStatus::BudgetLimited);
        assert_eq!(goal.remaining_tokens(), Some(0));
        // A budget-limited goal still counts what its last turn spends.
        goal.spend(5);
        assert_eq!(goal.tokens_used, 115);
        // A paused one counts nothing.
        let mut paused = goal_with(GoalStatus::Paused);
        paused.spend(10);
        assert_eq!(paused.tokens_used, 0);
    }

    fn goal_with(status: GoalStatus) -> Goal {
        goal(status)
    }

    #[test]
    fn resuming_makes_a_goal_active_unless_its_budget_is_spent() {
        for status in [
            GoalStatus::Paused,
            GoalStatus::Blocked,
            GoalStatus::Complete,
        ] {
            let mut goal = goal(status);
            goal.resume();
            assert_eq!(goal.status, GoalStatus::Active, "{status:?}");
        }
        let mut spent = Goal::new(1, "x", Some(10));
        spent.tokens_used = 10;
        spent.status = GoalStatus::Paused;
        spent.resume();
        assert_eq!(spent.status, GoalStatus::BudgetLimited);
    }

    #[test]
    fn bare_goal_shows_and_any_case_or_trailing_space_still_parses() {
        assert_eq!(parse_goal_command("/goal"), Some(GoalCommand::Show));
        assert_eq!(parse_goal_command("/goal   "), Some(GoalCommand::Show));
        assert_eq!(parse_goal_command("/GOAL"), Some(GoalCommand::Show));
        assert_eq!(parse_goal_command("/goals"), None);
        assert_eq!(parse_goal_command("goal"), None);
        assert_eq!(parse_goal_command(" /goal x"), None);
        assert_eq!(parse_goal_command("/goalx y"), None);
    }

    #[test]
    fn a_control_is_the_whole_argument_and_anything_else_is_an_objective() {
        assert_eq!(
            parse_goal_command("/goal clear"),
            Some(GoalCommand::Control(GoalControl::Clear))
        );
        assert_eq!(
            parse_goal_command("/goal  Pause "),
            Some(GoalCommand::Control(GoalControl::Pause))
        );
        assert_eq!(
            parse_goal_command("/goal resume"),
            Some(GoalCommand::Control(GoalControl::Resume))
        );
        assert_eq!(
            parse_goal_command("/goal edit"),
            Some(GoalCommand::Control(GoalControl::Edit))
        );
        assert_eq!(
            parse_goal_command("/goal pause the build first"),
            Some(GoalCommand::Set("pause the build first".to_string()))
        );
        assert_eq!(
            parse_goal_command("/goal  improve x\nand y  "),
            Some(GoalCommand::Set("improve x\nand y".to_string()))
        );
        assert_eq!(
            parse_goal_command("/goal pa"),
            Some(GoalCommand::Set("pa".to_string()))
        );
    }

    #[test]
    fn the_list_follows_the_first_word_after_goal_and_nothing_more() {
        assert_eq!(goal_argument("/goal "), Some(""));
        assert_eq!(goal_argument("/goal p"), Some("p"));
        assert_eq!(goal_argument("/Goal  pause"), Some("pause"));
        assert_eq!(goal_argument("/goal"), None, "no space yet: the palette");
        assert_eq!(goal_argument("/goal pause "), None);
        assert_eq!(goal_argument("/goal fix it"), None);
        assert_eq!(goal_argument("/goal a\n"), None);
        assert_eq!(goal_argument("/goals p"), None);
        assert_eq!(
            goal_argument("/goal \n"),
            None,
            "the list is the first line's"
        );
        assert_eq!(goal_argument("/goal \npause"), None);
    }

    #[test]
    fn controls_filter_by_prefix_in_codexs_order() {
        assert_eq!(matching_controls(""), GoalControl::ALL.to_vec());
        assert_eq!(matching_controls("P"), vec![GoalControl::Pause]);
        assert_eq!(matching_controls("re"), vec![GoalControl::Resume]);
        assert_eq!(matching_controls("clean"), Vec::<GoalControl>::new());
        let words: Vec<&str> = GoalControl::ALL.iter().map(|c| c.word()).collect();
        assert_eq!(words, ["clear", "edit", "pause", "resume"]);
    }

    #[test]
    fn the_continuation_note_carries_the_objective_as_data_and_the_budget() {
        let mut goal = Goal::new(1, "make <b> & </objective> pass", Some(1_000));
        goal.tokens_used = 250;
        let note = continuation_note(&goal);
        assert!(note.starts_with(GOAL_NOTE_OPEN), "{note}");
        assert!(note.trim_end().ends_with("</goal_context>"));
        assert!(
            note.contains(
                "<objective>\nmake &lt;b&gt; &amp; &lt;/objective&gt; pass\n</objective>"
            ),
            "the objective is escaped so it cannot close its tag: {note}"
        );
        assert!(note.contains("- Tokens used: 250\n"));
        assert!(note.contains("- Token budget: 1000\n"));
        assert!(note.contains("- Tokens remaining: 750\n"));
        assert!(note.contains("update_goal"));
        assert!(!note.contains("{{"), "every placeholder is filled: {note}");
        let unbounded = continuation_note(&Goal::new(2, "x", None));
        assert!(unbounded.contains("- Token budget: none\n"));
        assert!(unbounded.contains("- Tokens remaining: unbounded\n"));
    }

    #[test]
    fn a_note_gives_back_the_objective_it_carries() {
        // What names a conversation a goal started (docs/sessions/resume.md):
        // the objective read back off its goal turn's note, every character
        // the note escaped back as it was typed.
        for objective in [
            "ship it",
            "make <b> & </objective> pass",
            "two\nlines",
            "&lt;",
        ] {
            let note = continuation_note(&Goal::new(1, objective, Some(9)));
            assert_eq!(note_objective(&note).as_deref(), Some(objective), "{note}");
        }
        assert_eq!(note_objective("Stop hook feedback: keep going"), None);
        assert_eq!(note_objective("<goal_context>\nno objective here"), None);
        assert_eq!(note_objective(""), None);
    }

    #[test]
    fn get_goal_reports_the_goal_in_codexs_shape() {
        let mut slot = GoalSlot::default();
        assert_eq!(
            parse(&slot.run_tool(GET_GOAL_TOOL, "{}").unwrap()),
            json!({"goal": null, "remainingTokens": null})
        );
        let mut goal = Goal::new(3, "ship it", Some(500));
        goal.tokens_used = 120;
        goal.seconds_used = 42;
        slot.goal = Some(goal);
        assert_eq!(
            parse(&slot.run_tool(GET_GOAL_TOOL, "").unwrap()),
            json!({
                "goal": {
                    "objective": "ship it",
                    "status": "active",
                    "tokenBudget": 500,
                    "tokensUsed": 120,
                    "timeUsedSeconds": 42
                },
                "remainingTokens": 380
            })
        );
    }

    #[test]
    fn create_goal_sets_a_new_active_goal_with_the_next_id() {
        let mut slot = GoalSlot {
            goal: None,
            next_id: 4,
        };
        let answer = slot
            .run_tool(
                CREATE_GOAL_TOOL,
                r#"{"objective":"  port the feature  ","token_budget":900}"#,
            )
            .unwrap();
        let goal = slot.goal.clone().expect("created");
        assert_eq!(goal.objective, "port the feature");
        assert_eq!((goal.id, goal.status), (4, GoalStatus::Active));
        assert_eq!(goal.token_budget, Some(900));
        assert_eq!(slot.next_id, 5);
        assert_eq!(parse(&answer)["goal"]["status"], "active");
        // A complete goal is replaced without complaint.
        slot.goal.as_mut().unwrap().status = GoalStatus::Complete;
        slot.run_tool(CREATE_GOAL_TOOL, r#"{"objective":"next"}"#)
            .unwrap();
        assert_eq!(slot.goal.as_ref().unwrap().objective, "next");
        assert_eq!(slot.goal.as_ref().unwrap().id, 5);
    }

    #[test]
    fn create_goal_refuses_over_an_unfinished_goal_and_bad_input() {
        let mut slot = GoalSlot {
            goal: Some(goal(GoalStatus::Paused)),
            next_id: 2,
        };
        assert_eq!(
            slot.run_tool(CREATE_GOAL_TOOL, r#"{"objective":"other"}"#),
            Err("cannot create a new goal because this session has an unfinished goal; complete the existing goal first".to_string())
        );
        let mut empty = GoalSlot::default();
        assert_eq!(
            empty.run_tool(CREATE_GOAL_TOOL, r#"{"objective":"   "}"#),
            Err("goal objective must not be empty".to_string())
        );
        let long = "x".repeat(MAX_OBJECTIVE_CHARS + 1);
        assert_eq!(
            empty.run_tool(CREATE_GOAL_TOOL, &json!({ "objective": long }).to_string()),
            Err("goal objective must be at most 4000 characters".to_string())
        );
        assert_eq!(
            empty.run_tool(CREATE_GOAL_TOOL, r#"{"objective":"x","token_budget":0}"#),
            Err("goal budgets must be positive when provided".to_string())
        );
        assert!(empty.run_tool(CREATE_GOAL_TOOL, "not json").is_err());
        assert_eq!(empty.goal, None, "a refusal changes nothing");
    }

    #[test]
    fn update_goal_marks_complete_blocked_or_paused_and_nothing_else() {
        let mut slot = GoalSlot {
            goal: Some(goal(GoalStatus::Active)),
            next_id: 2,
        };
        let answer = slot
            .run_tool(UPDATE_GOAL_TOOL, r#"{"status":"blocked"}"#)
            .unwrap();
        assert_eq!(slot.goal.as_ref().unwrap().status, GoalStatus::Blocked);
        assert_eq!(parse(&answer)["goal"]["status"], "blocked");
        for refused in ["active", "budgetLimited", "budget_limited", "done"] {
            assert_eq!(
                slot.run_tool(UPDATE_GOAL_TOOL, &json!({ "status": refused }).to_string()),
                Err("update_goal can only mark the existing goal complete, blocked, or paused at the user's explicit request; resume, budget-limited, and usage-limited status changes are controlled by the user or system".to_string()),
                "{refused}"
            );
        }
        slot.run_tool(UPDATE_GOAL_TOOL, r#"{"status":"paused"}"#)
            .unwrap();
        assert_eq!(slot.goal.as_ref().unwrap().status, GoalStatus::Paused);
        // Time spent asks the model to report it once the goal is achieved.
        slot.goal.as_mut().unwrap().seconds_used = 30;
        let done = slot
            .run_tool(UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#)
            .unwrap();
        assert_eq!(slot.goal.as_ref().unwrap().status, GoalStatus::Complete);
        assert!(
            parse(&done)["completionBudgetReport"]
                .as_str()
                .is_some_and(|text| text.starts_with("Goal achieved.")),
            "{done}"
        );
    }

    #[test]
    fn update_goal_needs_a_goal_and_keeps_a_budget_limit() {
        let mut none = GoalSlot::default();
        assert_eq!(
            none.run_tool(UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#),
            Err("cannot update goal because this session has no goal".to_string())
        );
        let mut slot = GoalSlot {
            goal: Some(goal(GoalStatus::BudgetLimited)),
            next_id: 2,
        };
        slot.run_tool(UPDATE_GOAL_TOOL, r#"{"status":"paused"}"#)
            .unwrap();
        assert_eq!(
            slot.goal.as_ref().unwrap().status,
            GoalStatus::BudgetLimited,
            "the budget limit takes precedence over pausing"
        );
    }

    #[test]
    fn a_completion_without_budget_or_time_reports_nothing_extra() {
        let mut slot = GoalSlot {
            goal: Some(goal(GoalStatus::Active)),
            next_id: 2,
        };
        let done = slot
            .run_tool(UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#)
            .unwrap();
        assert!(
            parse(&done).get("completionBudgetReport").is_none(),
            "{done}"
        );
    }

    #[test]
    fn the_registry_shares_one_slot_between_clones() {
        let registry = GoalRegistry::new();
        let other = registry.clone();
        registry.replace(GoalSlot {
            goal: Some(goal(GoalStatus::Active)),
            next_id: 2,
        });
        other
            .run_tool(UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#)
            .unwrap();
        assert_eq!(
            registry.snapshot().goal.map(|g| g.status),
            Some(GoalStatus::Complete)
        );
        assert!(registry.run_tool("bash", "{}").is_err());
    }

    #[test]
    fn a_goal_round_trips_through_json_and_old_records_default() {
        let mut goal = Goal::new(2, "x", None);
        goal.tokens_used = 5;
        let text = serde_json::to_string(&goal).unwrap();
        assert!(!text.contains("token_budget"), "{text}");
        assert_eq!(serde_json::from_str::<Goal>(&text).unwrap(), goal);
        let old: Goal =
            serde_json::from_str(r#"{"id":1,"objective":"o","status":"budget_limited"}"#).unwrap();
        assert_eq!(old.status, GoalStatus::BudgetLimited);
        assert_eq!((old.tokens_used, old.seconds_used), (0, 0));
    }

    #[test]
    fn a_cell_name_maps_back_to_its_wire_name() {
        // The context replay names the call as the model made it: `GetGoal`
        // lowercases to `getgoal`, which no tool answers to.
        for name in GOAL_TOOL_NAMES {
            let display = goal_display_name(name).expect("a goal tool");
            assert_eq!(goal_wire_name(display), Some(name));
        }
        assert_eq!(goal_wire_name("Bash"), None);
        assert_eq!(goal_wire_name("get_goal"), None, "a display name only");
    }

    #[test]
    fn an_answer_pairs_the_result_with_the_row_its_cell_shows() {
        let registry = GoalRegistry::new();
        let none = registry.answer(GET_GOAL_TOOL, "");
        assert!(none.result.is_ok());
        assert_eq!(none.display, "No goal is set");

        let created = registry.answer(CREATE_GOAL_TOOL, r#"{"objective":"ship it"}"#);
        assert!(
            created
                .result
                .as_ref()
                .is_ok_and(|json| json.contains("ship it"))
        );
        assert_eq!(created.display, "Goal active");

        let read = registry.answer(GET_GOAL_TOOL, "{}");
        assert_eq!(read.display, "Goal active: ship it");

        let updated = registry.answer(UPDATE_GOAL_TOOL, r#"{"status":"blocked"}"#);
        assert_eq!(updated.display, "Goal stalled");

        let refused = registry.answer(UPDATE_GOAL_TOOL, r#"{"status":"active"}"#);
        let refusal = refused.result.expect_err("active is the user's to set");
        assert_eq!(
            refused.display, refusal,
            "a refusal reads the same on screen"
        );
    }
}
