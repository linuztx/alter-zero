//! `/goal` in the conversation (`docs/slash-commands/goal.md`): the typed
//! command, the turn-end decision, and the [`GoalNote`]s that record what
//! happened to the goal. The goal's own model (its status, the parse, every
//! text the model reads) is [`crate::goal`].

use super::*;
use crate::goal::{self as model, Goal, GoalCommand, GoalEvent, GoalStatus, Next};

/// `/goal <objective>` or `/goal resume` while a turn runs: a goal's turn
/// would race the running one (`/init`'s rule).
pub const GOAL_BUSY_NOTICE: &str =
    "A goal can't start while a turn runs — wait for it to end, or press Esc";

/// `/goal pause` mid-turn: no goal turn starts after this one.
pub const GOAL_PAUSED_NOTICE: &str = "Goal paused — the running turn finishes first";

/// `/goal clear` mid-turn.
pub const GOAL_CLEARED_NOTICE: &str = "Goal cleared — the running turn finishes first";

/// `/goal pause`, `resume` or `clear` with no goal set.
const NO_GOAL_NOTICE: &str = "No goal set — /goal <objective> to set one";

/// `/goal pause` or `resume` on a goal the model reported complete.
const GOAL_ACHIEVED_NOTICE: &str =
    "The goal is already achieved — /goal <objective> sets a new one";

/// `/goal resume` on the goal being worked on.
const GOAL_RUNNING_NOTICE: &str = "The goal is already being worked on";

impl App {
    /// The goal set with `/goal`, if any — a cache of the newest
    /// [`HistoryItem::Goal`] note, ahead of it while a note waits for the
    /// turn end.
    #[must_use]
    pub const fn goal(&self) -> Option<&Goal> {
        self.goal.as_ref()
    }

    /// Run a typed `/goal …` line. Setting or resuming starts a turn and so
    /// waits for an idle loop; pausing and clearing work mid-turn, and their
    /// note waits for the turn end instead.
    pub(super) fn run_goal_command(&mut self, line: &str) -> Action {
        let Some(command) = model::parse_command(line) else {
            return Action::None;
        };
        let toast = |text: &str| Action::Toast(text.to_string());
        match command {
            GoalCommand::Status => Action::Toast(model::status_line(self.goal.as_ref())),
            GoalCommand::Set(objective) => {
                if self.turn_active() {
                    return toast(GOAL_BUSY_NOTICE);
                }
                let goal = Goal::new(objective, self.goal_turn_budget());
                self.start_goal(GoalEvent::Set, goal)
            }
            GoalCommand::Resume => {
                let Some(mut goal) = self.goal.clone() else {
                    return toast(NO_GOAL_NOTICE);
                };
                match goal.status {
                    GoalStatus::Complete => toast(GOAL_ACHIEVED_NOTICE),
                    GoalStatus::Active => toast(GOAL_RUNNING_NOTICE),
                    GoalStatus::Paused | GoalStatus::Blocked if self.turn_active() => {
                        toast(GOAL_BUSY_NOTICE)
                    }
                    GoalStatus::Paused | GoalStatus::Blocked => {
                        goal.resume(self.goal_turn_budget());
                        self.start_goal(GoalEvent::Resumed, goal)
                    }
                }
            }
            GoalCommand::Pause => match self.goal.as_ref().map(|goal| goal.status) {
                None => toast(NO_GOAL_NOTICE),
                Some(GoalStatus::Complete) => toast(GOAL_ACHIEVED_NOTICE),
                Some(status @ (GoalStatus::Paused | GoalStatus::Blocked)) => {
                    Action::Toast(format!(
                        "The goal is already {} — /goal resume to continue",
                        status.as_str()
                    ))
                }
                Some(GoalStatus::Active) => {
                    self.stop_goal(GoalStatus::Paused, GoalEvent::Paused);
                    self.goal_noted(GOAL_PAUSED_NOTICE)
                }
            },
            GoalCommand::Clear => {
                if self.goal.take().is_none() {
                    return toast(NO_GOAL_NOTICE);
                }
                self.queue_goal_note(GoalEvent::Cleared);
                self.goal_noted(GOAL_CLEARED_NOTICE)
            }
        }
    }

    /// Whether the composer holds a `/goal …` line that runs as the command:
    /// not in an agent's session view, whose drafts go to that agent, nor in
    /// `!` shell mode, where the line is a command for the shell.
    pub(super) fn holds_goal_command(&self) -> bool {
        self.agent_view.is_none() && !self.shell_mode && model::is_command(self.input.text())
    }

    /// Run the composer's `/goal …` line, taking it out of the composer and
    /// keeping it for ↑ recall like a sent message.
    pub(super) fn submit_goal_line(&mut self) -> Action {
        let line = self.take_input();
        self.file_search = None;
        self.skill_picker = None;
        self.input_history.record(&line);
        self.run_goal_command(&line)
    }

    /// The turn budget a goal set or resumed now gets: the `/settings`
    /// **Goal turns** row, read now, so a change reaches the next goal and
    /// never moves a running one's limit.
    const fn goal_turn_budget(&self) -> u32 {
        self.settings.goal_turns
    }

    /// Make `goal` the goal and note `event`, whose text is the prompt of
    /// the turn the loop starts for it.
    fn start_goal(&mut self, event: GoalEvent, goal: Goal) -> Action {
        self.goal = Some(goal);
        let prompt = self.queue_goal_note(event);
        Action::StartGoalTurn(prompt)
    }

    /// What a change that waits for its note says: mid-turn a toast (the
    /// note lands at the turn end), between turns nothing but the note.
    fn goal_noted(&self, busy: &str) -> Action {
        if self.turn_active() {
            Action::Toast(busy.to_string())
        } else {
            Action::CommitGoalNotes
        }
    }

    /// Queue the note of `event` over the goal as it now stands, returning
    /// what it tells the model.
    fn queue_goal_note(&mut self, event: GoalEvent) -> String {
        let text = model::note_text(event, self.goal.as_ref());
        self.goal_pending.push(GoalNote {
            event,
            goal: self.goal.clone(),
            text: text.clone(),
            timestamp: String::new(),
        });
        text
    }

    /// Stop the goal at `status` and note why (`event`).
    fn stop_goal(&mut self, status: GoalStatus, event: GoalEvent) {
        if let Some(goal) = self.goal.as_mut() {
            goal.status = status;
            self.queue_goal_note(event);
        }
    }

    /// Pause an active goal because its turn ended badly (`event`: an
    /// interrupt, a failure). Any other goal is left as it is.
    pub(super) fn pause_goal_for(&mut self, event: GoalEvent) {
        if self
            .goal
            .as_ref()
            .is_some_and(|goal| goal.status == GoalStatus::Active)
        {
            self.stop_goal(GoalStatus::Paused, event);
        }
    }

    /// Record the notes that waited for a turn end (or for the boundary),
    /// stamped now, and hand them back for their cells. Between turns only:
    /// a user-role note mid-turn would part the turn's tool calls from
    /// their results in the derived context.
    pub fn settle_goal(&mut self) -> Vec<GoalNote> {
        let mut notes = std::mem::take(&mut self.goal_pending);
        for note in &mut notes {
            note.timestamp = self.now_stamp();
            self.history.push(HistoryItem::Goal(note.clone()));
        }
        notes
    }

    /// The turn-end decision (`goal::next_step`): note and return the
    /// prompt of the goal's next turn, or stop the goal when its turns have
    /// stalled or its budget is spent. `None` when no turn is to start.
    pub fn continue_goal(&mut self) -> Option<String> {
        match model::next_step(self.goal.as_ref(), idle_streak(&self.history)) {
            Next::Idle => None,
            Next::Stalled => {
                self.stop_goal(GoalStatus::Blocked, GoalEvent::Stalled);
                None
            }
            Next::BudgetSpent => {
                self.stop_goal(GoalStatus::Paused, GoalEvent::BudgetSpent);
                None
            }
            Next::Continue => {
                self.goal.as_mut()?.turns += 1;
                Some(self.queue_goal_note(GoalEvent::Continued))
            }
        }
    }

    /// The model's `updategoal` report (`StreamEvent::GoalReported`). It
    /// lands mid-turn, so its note waits for the turn end; the goal changes
    /// at once, which is what stops the loop. Ignored with no goal set, on
    /// a goal already achieved, and when it changes nothing.
    pub fn report_goal(&mut self, status: GoalStatus) {
        let Some(goal) = self.goal.as_mut() else {
            return;
        };
        if goal.status == GoalStatus::Complete || goal.status == status {
            return;
        }
        goal.status = status;
        self.queue_goal_note(GoalEvent::Reported);
    }

    /// Re-derive the goal from the newest note in history, after a
    /// `/resume` load or a rewind. An active goal comes back paused: a
    /// session that was just opened, or wound back, never starts working
    /// on its own.
    pub(super) fn reset_goal_from_history(&mut self) {
        self.goal_pending.clear();
        self.goal = self
            .history
            .iter()
            .rev()
            .find_map(|item| match item {
                HistoryItem::Goal(note) => Some(note.goal.clone()),
                _ => None,
            })
            .flatten()
            .map(|mut goal| {
                if goal.status == GoalStatus::Active {
                    goal.status = GoalStatus::Paused;
                }
                goal
            });
    }
}

/// How many goal turns in a row, counting back from the last, ran no tool:
/// a turn is the items after the note that started it. The count stops at a
/// turn that worked, at one a typed message shares (the user's turn ran in
/// it), and after the turn the goal was set or resumed on.
fn idle_streak(history: &[HistoryItem]) -> u32 {
    let mut streak = 0;
    let mut end = history.len();
    for (index, item) in history.iter().enumerate().rev() {
        let HistoryItem::Goal(note) = item else {
            continue;
        };
        if !note.event.starts_turn() {
            continue;
        }
        let busy = history[index + 1..end].iter().any(|item| match item {
            HistoryItem::Tool(_) | HistoryItem::TaskCall(_) | HistoryItem::AgentGroup(_) => true,
            HistoryItem::Message(message) => message.role == Role::User,
            _ => false,
        });
        if busy {
            break;
        }
        streak += 1;
        if note.event != GoalEvent::Continued {
            break;
        }
        end = index;
    }
    streak
}
