//! The `/goal` command's pure model: the goal and its status, the typed
//! command's parse, the decision the loop makes at each turn end, every text
//! the model reads about the goal, and the `updategoal` tool's argument and
//! result strings. See `docs/slash-commands/goal.md`.
//!
//! Hermes' command surface (`/goal <text>`, `status`/`pause`/`resume`/
//! `clear`, the `--` escape, the turn budget) over codex's way of knowing
//! the goal is done: the working model reports it with a tool, under audit
//! rules, and a run of turns that does nothing stops the loop.

use crate::reminder::{REMINDER_CLOSE, REMINDER_OPEN};

/// The wire name of the tool the model reports on the goal with (lowercase
/// like every wire name; `UpdateGoal` on screen).
pub const GOAL_TOOL: &str = "updategoal";

/// The command as typed — what [`parse_command`] reads, and what a session
/// that set a goal previews as in `/resume`.
pub const COMMAND: &str = "/goal";

/// The turn budget a goal gets when `/settings` says nothing else: Hermes'
/// `goals.max_turns`, the first turn counted.
pub const DEFAULT_TURN_LIMIT: u32 = 20;

/// How many goal turns in a row may run no tool before the goal is blocked
/// (codex's breaker for a loop that only talks).
pub const STALL_TURNS: u32 = 3;

/// Where a goal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalStatus {
    /// Being worked on: each turn end starts the next turn.
    Active,
    /// Stopped until `/goal resume`: by the user, an interrupt, a failed
    /// turn or a spent budget.
    Paused,
    /// Stopped because the work can't go on without the user: the model
    /// said so, or its turns stopped doing anything.
    Blocked,
    /// The model reported every requirement met.
    Complete,
}

impl GoalStatus {
    /// The status's name in the rollout and the tool's schema.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Blocked => "blocked",
            Self::Complete => "complete",
        }
    }

    /// The status named `name`, as [`GoalStatus::as_str`] spells it.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Active, Self::Paused, Self::Blocked, Self::Complete]
            .into_iter()
            .find(|status| status.as_str() == name)
    }
}

/// The goal the user set: what it is, where it stands, and how many turns it
/// has run against how many it may.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Goal {
    /// The objective, as typed after `/goal`.
    pub objective: String,
    pub status: GoalStatus,
    /// Goal turns started since the goal was set, the running one included.
    pub turns: u32,
    /// The turn count the budget runs to; `0` for no limit.
    pub limit: u32,
}

impl Goal {
    /// A goal just set, active on its first turn, with `budget` turns
    /// (`0` for no limit).
    #[must_use]
    pub fn new(objective: &str, budget: u32) -> Self {
        Self {
            objective: objective.to_string(),
            status: GoalStatus::Active,
            turns: 1,
            limit: budget,
        }
    }

    /// Pick the goal up again on a new turn with `budget` more turns, that
    /// turn the first of them (Hermes' resume, which resets the count).
    pub fn resume(&mut self, budget: u32) {
        self.status = GoalStatus::Active;
        self.limit = if budget == 0 { 0 } else { self.turns + budget };
        self.turns += 1;
    }

    /// Whether the turns run have reached the limit.
    #[must_use]
    pub const fn budget_spent(&self) -> bool {
        self.limit > 0 && self.turns >= self.limit
    }

    /// The objective on one line, its runs of whitespace one space each —
    /// how the toast and the cells quote it.
    #[must_use]
    pub fn objective_line(&self) -> String {
        self.objective
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// `3/20`, or `3` with no limit — the footer's and the cells' count.
    #[must_use]
    pub fn turn_label(&self) -> String {
        if self.limit == 0 {
            self.turns.to_string()
        } else {
            format!("{}/{}", self.turns, self.limit)
        }
    }
}

/// What a goal note records happening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalEvent {
    /// The user set the goal; its first turn starts.
    Set,
    /// `/goal resume`; a turn starts.
    Resumed,
    /// A turn ended with the goal active; the next one starts.
    Continued,
    /// `/goal pause`.
    Paused,
    /// Esc stopped a turn while the goal was active.
    Interrupted,
    /// The turn budget ran out.
    BudgetSpent,
    /// A turn failed while the goal was active.
    Failed,
    /// [`STALL_TURNS`] goal turns in a row ran no tool.
    Stalled,
    /// The model called [`GOAL_TOOL`]; the goal's status says what it chose.
    Reported,
    /// `/goal clear`.
    Cleared,
}

impl GoalEvent {
    /// Every event, for the round-trip tests.
    pub const ALL: [Self; 10] = [
        Self::Set,
        Self::Resumed,
        Self::Continued,
        Self::Paused,
        Self::Interrupted,
        Self::BudgetSpent,
        Self::Failed,
        Self::Stalled,
        Self::Reported,
        Self::Cleared,
    ];

    /// The event's name in the rollout.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::Resumed => "resumed",
            Self::Continued => "continued",
            Self::Paused => "paused",
            Self::Interrupted => "interrupted",
            Self::BudgetSpent => "budget_spent",
            Self::Failed => "failed",
            Self::Stalled => "stalled",
            Self::Reported => "reported",
            Self::Cleared => "cleared",
        }
    }

    /// The event named `name`, as [`GoalEvent::as_str`] spells it.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.as_str() == name)
    }

    /// Whether a note of this event is the prompt of a goal turn.
    #[must_use]
    pub const fn starts_turn(self) -> bool {
        matches!(self, Self::Set | Self::Resumed | Self::Continued)
    }
}

/// A typed `/goal` line, parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalCommand<'a> {
    /// `/goal` or `/goal status`.
    Status,
    Pause,
    Resume,
    Clear,
    /// `/goal <objective>`, or `/goal -- <objective>`.
    Set(&'a str),
}

/// The command `line` types, or `None` when the line is not `/goal`
/// (`/goals`, a message that mentions it). The control words match whole
/// and in any case; anything else is the objective, and `--` before it
/// keeps an objective that is a control word from being read as one.
#[must_use]
pub fn parse_command(line: &str) -> Option<GoalCommand<'_>> {
    let rest = line.strip_prefix(COMMAND)?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    let rest = rest.trim();
    if let Some(after) = rest.strip_prefix("--")
        && (after.is_empty() || after.starts_with(char::is_whitespace))
    {
        let objective = after.trim();
        return Some(if objective.is_empty() {
            GoalCommand::Status
        } else {
            GoalCommand::Set(objective)
        });
    }
    Some(match rest.to_ascii_lowercase().as_str() {
        "" | "status" => GoalCommand::Status,
        "pause" => GoalCommand::Pause,
        "resume" => GoalCommand::Resume,
        "clear" => GoalCommand::Clear,
        _ => GoalCommand::Set(rest),
    })
}

/// Whether `line` is the `/goal` command, with or without arguments.
#[must_use]
pub fn is_command(line: &str) -> bool {
    parse_command(line).is_some()
}

/// What a turn end does about the goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Start the goal's next turn.
    Continue,
    /// The budget is spent: pause the goal.
    BudgetSpent,
    /// Its last turns did nothing: block the goal.
    Stalled,
    /// No goal is being worked on.
    Idle,
}

/// The turn-end decision for `goal`, whose last `idle_streak` turns ran no
/// tool. A goal that is not active is left alone.
#[must_use]
pub fn next_step(goal: Option<&Goal>, idle_streak: u32) -> Next {
    match goal {
        Some(goal) if goal.status == GoalStatus::Active => {
            if idle_streak >= STALL_TURNS {
                Next::Stalled
            } else if goal.budget_spent() {
                Next::BudgetSpent
            } else {
                Next::Continue
            }
        }
        _ => Next::Idle,
    }
}

/// How the set note opens: what the offline demo knows a goal's first turn
/// by (`docs/testing/dummy-backend.md`).
pub const SET_OPENING: &str = "The user set a goal with /goal.";

/// How the resumed note opens.
pub const RESUME_OPENING: &str = "The user resumed the goal with /goal resume";

/// How a continuation note opens: what the offline demo knows a goal's
/// later turns by.
pub const CONTINUE_OPENING: &str = "Continue working toward the goal";

/// How the model is to judge and report the goal — codex's audit rules,
/// condensed. Rides every note that starts a turn after a gap (set, resume).
const RULES: &str = "\
- Keep the whole goal in view: don't trade it for an easier task, and don't stop at a plan.
- Judge progress by evidence in this session (files, command output, test results), not by intent.
- When every requirement is met and verified, call updategoal with status \"complete\".
- If you can't go on without the user (a decision, credentials, access), say what you need and call updategoal with status \"blocked\". Use \"paused\" only when the user asks you to stop.";

/// `text` as one `<system-reminder>` block.
fn reminder(text: &str) -> String {
    format!("{REMINDER_OPEN}\n{text}\n{REMINDER_CLOSE}")
}

/// `turn 3 of 20`, or `turn 3` with no limit.
fn turn_phrase(goal: &Goal) -> String {
    if goal.limit == 0 {
        format!("turn {}", goal.turns)
    } else {
        format!("turn {} of {}", goal.turns, goal.limit)
    }
}

/// What the model reads for `event`, given the goal after it: the prompt
/// of a turn the event starts, a line about why the goal stopped, or
/// nothing when the turn's own output already said it (the tool's result,
/// the error). Always one `<system-reminder>`, or empty.
#[must_use]
pub fn note_text(event: GoalEvent, goal: Option<&Goal>) -> String {
    let Some(goal) = goal else {
        return match event {
            GoalEvent::Cleared => reminder("The user cleared the goal. Stop working toward it."),
            _ => String::new(),
        };
    };
    let objective = goal.objective.trim();
    match event {
        GoalEvent::Set => {
            let budget = if goal.limit == 0 {
                String::new()
            } else {
                format!(", for up to {} turns", goal.limit)
            };
            reminder(&format!(
                "{SET_OPENING} Work toward it across turns: \
                 whenever you end a turn, a new one continues the work{budget}.\n\n\
                 Goal: {objective}\n\n{RULES}"
            ))
        }
        GoalEvent::Resumed => reminder(&format!(
            "{RESUME_OPENING} ({}).\n\n\
             Goal: {objective}\n\n{RULES}",
            turn_phrase(goal)
        )),
        GoalEvent::Continued => {
            let last = if goal.budget_spent() {
                " This is the goal's last turn: finish what you can and say where things stand."
            } else {
                ""
            };
            reminder(&format!(
                "{CONTINUE_OPENING} ({}). Take the next concrete step; \
                 when every requirement is met and verified, call {GOAL_TOOL} with \
                 status \"complete\".{last}\n\nGoal: {objective}",
                turn_phrase(goal)
            ))
        }
        GoalEvent::Paused => {
            reminder("The user paused the goal. Don't keep working toward it unless they ask.")
        }
        GoalEvent::Interrupted => reminder(
            "The user interrupted the goal's turn, so the goal is paused. \
             Don't keep working toward it unless they ask.",
        ),
        GoalEvent::BudgetSpent => reminder(&format!(
            "The goal's {}-turn budget is spent, so it is paused until the user resumes it.",
            goal.limit
        )),
        GoalEvent::Stalled => reminder(&format!(
            "The goal is blocked: {STALL_TURNS} turns in a row ran no tool. \
             It waits for the user."
        )),
        GoalEvent::Cleared => reminder("The user cleared the goal. Stop working toward it."),
        GoalEvent::Failed | GoalEvent::Reported => String::new(),
    }
}

/// What `/goal` alone shows: where the goal stands, and what to type next.
#[must_use]
pub fn status_line(goal: Option<&Goal>) -> String {
    let Some(goal) = goal else {
        return "No goal set — /goal <objective> to set one".to_string();
    };
    let objective = goal.objective_line();
    let turns = goal.turn_label();
    match goal.status {
        GoalStatus::Active => format!("Goal · turn {turns}: {objective}"),
        GoalStatus::Paused => {
            format!("Goal paused at turn {turns}: {objective} — /goal resume to continue")
        }
        GoalStatus::Blocked => {
            format!("Goal blocked at turn {turns}: {objective} — /goal resume to continue")
        }
        GoalStatus::Complete => {
            let plural = if goal.turns == 1 { "" } else { "s" };
            format!("Goal achieved in {} turn{plural}: {objective}", goal.turns)
        }
    }
}

/// What the `updategoal` call's arguments ask for: `complete`, `blocked` or
/// `paused` — never `active`, which is the user's to give.
///
/// # Errors
///
/// The message the model reads when the arguments name no such status.
pub fn parse_tool_status(arguments: &str) -> Result<GoalStatus, String> {
    #[derive(serde::Deserialize)]
    struct Args {
        status: String,
    }
    let status = serde_json::from_str::<Args>(arguments)
        .ok()
        .and_then(|args| GoalStatus::parse(args.status.trim()));
    match status {
        Some(status @ (GoalStatus::Complete | GoalStatus::Blocked | GoalStatus::Paused)) => {
            Ok(status)
        }
        _ => Err("status must be one of \"complete\", \"blocked\" or \"paused\".".to_string()),
    }
}

/// What the model reads back from an `updategoal` call that set `status`.
#[must_use]
pub const fn tool_result(status: GoalStatus) -> &'static str {
    match status {
        GoalStatus::Complete => "The goal is marked complete. No more goal turns will start.",
        GoalStatus::Blocked => "The goal is marked blocked. It waits for the user.",
        GoalStatus::Paused | GoalStatus::Active => {
            "The goal is paused. It waits for the user to resume it."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal(turns: u32, limit: u32) -> Goal {
        Goal {
            objective: "make the tests pass".to_string(),
            status: GoalStatus::Active,
            turns,
            limit,
        }
    }

    #[test]
    fn parse_reads_the_control_words_whole_and_in_any_case() {
        assert_eq!(parse_command("/goal"), Some(GoalCommand::Status));
        assert_eq!(parse_command("/goal   "), Some(GoalCommand::Status));
        assert_eq!(parse_command("/goal status"), Some(GoalCommand::Status));
        assert_eq!(parse_command("/goal Pause"), Some(GoalCommand::Pause));
        assert_eq!(parse_command("/goal  RESUME "), Some(GoalCommand::Resume));
        assert_eq!(parse_command("/goal clear"), Some(GoalCommand::Clear));
    }

    #[test]
    fn parse_takes_anything_else_as_the_objective() {
        assert_eq!(
            parse_command("/goal  make the tests pass "),
            Some(GoalCommand::Set("make the tests pass"))
        );
        // A control word followed by more words is an objective, not the verb.
        assert_eq!(
            parse_command("/goal pause the build when tests fail"),
            Some(GoalCommand::Set("pause the build when tests fail"))
        );
        assert_eq!(
            parse_command("/goal fix it\nthen ship it"),
            Some(GoalCommand::Set("fix it\nthen ship it"))
        );
    }

    #[test]
    fn parse_escapes_an_objective_that_is_a_control_word() {
        assert_eq!(
            parse_command("/goal -- pause"),
            Some(GoalCommand::Set("pause"))
        );
        assert_eq!(parse_command("/goal --"), Some(GoalCommand::Status));
        // `--` glued to a word is part of the objective.
        assert_eq!(
            parse_command("/goal --verbose output"),
            Some(GoalCommand::Set("--verbose output"))
        );
    }

    #[test]
    fn parse_rejects_lines_that_are_not_the_command() {
        assert_eq!(parse_command("/goals"), None);
        assert_eq!(parse_command("goal pause"), None);
        assert_eq!(parse_command(" /goal pause"), None);
        assert_eq!(parse_command("/init"), None);
        assert!(is_command("/goal pause"));
        assert!(!is_command("/goalkeeper"));
    }

    #[test]
    fn a_new_goal_is_active_on_its_first_turn() {
        let goal = Goal::new("ship it", 20);
        assert_eq!(goal.status, GoalStatus::Active);
        assert_eq!(goal.turns, 1);
        assert_eq!(goal.limit, 20);
        assert_eq!(goal.turn_label(), "1/20");
        assert_eq!(Goal::new("ship it", 0).turn_label(), "1");
    }

    #[test]
    fn resume_grants_a_fresh_budget_from_the_turn_it_starts() {
        let mut spent = goal(20, 20);
        spent.status = GoalStatus::Paused;
        spent.resume(20);
        assert_eq!(spent.status, GoalStatus::Active);
        assert_eq!(spent.turns, 21);
        assert_eq!(spent.limit, 40);
        let mut unlimited = goal(7, 20);
        unlimited.status = GoalStatus::Blocked;
        unlimited.resume(0);
        assert_eq!((unlimited.turns, unlimited.limit), (8, 0));
    }

    #[test]
    fn next_step_continues_an_active_goal_with_budget_left() {
        assert_eq!(next_step(Some(&goal(3, 20)), 0), Next::Continue);
        assert_eq!(next_step(Some(&goal(300, 0)), 0), Next::Continue);
        assert_eq!(next_step(Some(&goal(20, 20)), 0), Next::BudgetSpent);
        assert_eq!(
            next_step(Some(&goal(3, 20)), STALL_TURNS - 1),
            Next::Continue
        );
        assert_eq!(next_step(Some(&goal(3, 20)), STALL_TURNS), Next::Stalled);
    }

    #[test]
    fn next_step_leaves_a_goal_that_is_not_active_alone() {
        assert_eq!(next_step(None, 0), Next::Idle);
        for status in [
            GoalStatus::Paused,
            GoalStatus::Blocked,
            GoalStatus::Complete,
        ] {
            let mut stopped = goal(3, 20);
            stopped.status = status;
            assert_eq!(next_step(Some(&stopped), STALL_TURNS), Next::Idle);
        }
    }

    #[test]
    fn the_turn_starting_notes_are_reminders_that_carry_the_objective() {
        let first = goal(1, 20);
        for (event, text) in [
            (GoalEvent::Set, note_text(GoalEvent::Set, Some(&first))),
            (
                GoalEvent::Resumed,
                note_text(GoalEvent::Resumed, Some(&goal(4, 23))),
            ),
            (
                GoalEvent::Continued,
                note_text(GoalEvent::Continued, Some(&goal(3, 20))),
            ),
        ] {
            assert!(event.starts_turn(), "{event:?}");
            assert!(crate::reminder::is_reminder(&text), "{text}");
            assert!(text.contains("make the tests pass"), "{text}");
            assert!(text.contains(GOAL_TOOL), "{text}");
        }
        let set = note_text(GoalEvent::Set, Some(&first));
        assert!(set.contains("up to 20 turns"), "{set}");
        assert!(
            set.contains("\"complete\"") && set.contains("\"blocked\""),
            "{set}"
        );
        let next = note_text(GoalEvent::Continued, Some(&goal(3, 20)));
        assert!(next.contains("turn 3 of 20"), "{next}");
        assert!(!next.contains("last turn"), "{next}");
    }

    #[test]
    fn the_last_turn_of_the_budget_says_so() {
        let last = note_text(GoalEvent::Continued, Some(&goal(20, 20)));
        assert!(last.contains("last turn"), "{last}");
        let unlimited = note_text(GoalEvent::Continued, Some(&goal(20, 0)));
        assert!(unlimited.contains("turn 20"), "{unlimited}");
        assert!(!unlimited.contains("last turn"), "{unlimited}");
    }

    #[test]
    fn stop_notes_tell_the_model_and_tool_reports_tell_it_nothing_more() {
        for event in [
            GoalEvent::Paused,
            GoalEvent::Interrupted,
            GoalEvent::BudgetSpent,
            GoalEvent::Stalled,
            GoalEvent::Cleared,
        ] {
            let text = note_text(event, Some(&goal(3, 20)));
            assert!(!event.starts_turn(), "{event:?}");
            assert!(crate::reminder::is_reminder(&text), "{event:?}: {text}");
        }
        // The tool's own result already told the model; the turn's error
        // ended it on screen.
        assert_eq!(note_text(GoalEvent::Reported, Some(&goal(3, 20))), "");
        assert_eq!(note_text(GoalEvent::Failed, Some(&goal(3, 20))), "");
    }

    #[test]
    fn status_and_event_names_round_trip() {
        for status in [
            GoalStatus::Active,
            GoalStatus::Paused,
            GoalStatus::Blocked,
            GoalStatus::Complete,
        ] {
            assert_eq!(GoalStatus::parse(status.as_str()), Some(status));
        }
        for event in GoalEvent::ALL {
            assert_eq!(GoalEvent::parse(event.as_str()), Some(event));
        }
        assert_eq!(GoalStatus::parse("done"), None);
        assert_eq!(GoalEvent::parse("finished"), None);
    }

    #[test]
    fn status_line_names_the_state_and_what_to_type_next() {
        assert!(status_line(None).contains("/goal <objective>"));
        let active = status_line(Some(&goal(3, 20)));
        assert!(
            active.contains("3/20") && active.contains("make the tests pass"),
            "{active}"
        );
        let mut paused = goal(3, 20);
        paused.status = GoalStatus::Paused;
        assert!(status_line(Some(&paused)).contains("/goal resume"));
        let mut done = goal(3, 20);
        done.status = GoalStatus::Complete;
        assert!(status_line(Some(&done)).contains("achieved"));
        let mut long = goal(1, 20);
        long.objective = "first line\n\n   second   line".to_string();
        assert!(status_line(Some(&long)).contains("first line second line"));
    }

    #[test]
    fn the_tool_takes_complete_blocked_or_paused() {
        assert_eq!(
            parse_tool_status(r#"{"status":"complete"}"#),
            Ok(GoalStatus::Complete)
        );
        assert_eq!(
            parse_tool_status(r#"{"status":"blocked"}"#),
            Ok(GoalStatus::Blocked)
        );
        assert_eq!(
            parse_tool_status(r#"{"status":"paused"}"#),
            Ok(GoalStatus::Paused)
        );
        for bad in [
            r#"{"status":"active"}"#,
            r#"{"status":"done"}"#,
            "{}",
            "not json",
        ] {
            let err = parse_tool_status(bad).unwrap_err();
            assert!(err.contains("complete"), "{bad}: {err}");
        }
        assert!(tool_result(GoalStatus::Complete).contains("complete"));
        assert!(tool_result(GoalStatus::Blocked).contains("blocked"));
        assert!(tool_result(GoalStatus::Paused).contains("paused"));
    }
}
