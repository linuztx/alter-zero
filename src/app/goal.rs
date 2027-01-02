//! The conversation's `/goal` command and editor (docs/slash-commands/goal.md).
//! Confirmations follow `/archive`. Editing reuses the permission amend field's
//! literal multiline input and the composer's paste and secret handling.

use super::commands::{GoalControl, goal_args};
use super::*;
use crate::goal::{
    GOAL_CONTINUATION_LABEL, GOAL_EDITED_LABEL, GOAL_SET_LABEL, GOAL_STATE_LABEL,
    GOAL_UPDATE_LABEL, Goal, GoalStatus, goal_update_context,
};
use crate::llm::GoalOp;

const TOOLS_OFF: &str = "Goals need tools. Turn on Tools in /settings";
pub(super) const IMAGES_BUSY: &str =
    "Wait for the turn to finish before setting a goal with images";
const NOTHING_TO_CLEAR: &str = "No goal to clear";
const NO_GOAL: &str = "No goal is set. Use /goal <objective> to create one";
const BUDGET_SPENT: &str = "Goal token budget spent. Use /goal <objective> to start a new goal";
const EMPTY_EDIT: &str = "Enter a goal objective";
const MISSING_EDIT: &str = "No goal is currently set";
const BUDGET_NOTE: &str = "The conversation goal has reached its token budget.\n  Stop goal work. Report progress and remaining tasks.";

/// A usage frame can arrive before its own round's tool calls. A budget
/// warning alone does not invalidate completed work. An unseen change does.
#[derive(Debug)]
enum GoalUpdate {
    Changed(String),
    BudgetWarning(String),
}

impl GoalUpdate {
    fn text(&self) -> &str {
        match self {
            Self::Changed(note) | Self::BudgetWarning(note) => note,
        }
    }
}

/// A goal page owns the composer until the user saves, chooses or cancels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalPage {
    Edit,
    Replace { objective: String, selected: usize },
    Resume { selected: usize },
}

#[derive(Debug, Default)]
pub(super) struct GoalState {
    current: Option<Goal>,
    // A prompt hook can refuse the initial submission, including a replacement.
    submission: Option<GoalSubmission>,
    run: GoalRun,
    // A user change takes effect immediately. An older tool call may not
    // act on it until the model has read the matching round-boundary note.
    pending: Option<GoalUpdate>,
    // A budget stop can displace an edit the model never read. Its note
    // carries no objective, so acknowledging it must not approve the edit.
    unseen_edit: bool,
    revision: u64,
    // Index the previous answer in history rather than retaining its text.
    last_answer: Option<usize>,
    repeats: u8,
}

/// Only explicit user actions and an active lead turn can arm another turn.
/// A snapshot loaded for display starts dormant, even if it says "active".
#[derive(Debug, Default, Clone, Copy)]
enum GoalRun {
    #[default]
    Dormant,
    Due {
        automatic: bool,
    },
    Starting,
    Working {
        since: Duration,
        first: usize,
    },
}

#[derive(Debug)]
struct GoalSubmission {
    previous: Option<Goal>,
}

impl App {
    /// Current snapshot for the recorder, tools and footer.
    #[must_use]
    pub fn goal(&self) -> Option<&Goal> {
        self.goals.current.as_ref()
    }

    /// Ctrl+C on an empty main composer interrupts goal work, including
    /// the wrap-up of a turn that spent the budget. An active goal whose
    /// continuation was declined does not own an unrelated turn.
    pub(crate) fn running_goal(&self) -> bool {
        self.view == View::Conversation
            && self.agent_view.is_none()
            && self.turn_active()
            && !matches!(self.goals.run, GoalRun::Dormant)
            && self
                .goal()
                .is_some_and(|g| matches!(g.status, GoalStatus::Active | GoalStatus::BudgetLimited))
    }

    /// Elapsed work on this objective across all its turns.
    #[must_use]
    pub fn goal_elapsed(&self) -> Duration {
        let saved = self
            .goal()
            .map_or(Duration::ZERO, |g| Duration::from_millis(g.time_used_ms));
        match self.goals.run {
            GoalRun::Working { since, .. } => {
                saved.saturating_add(self.turn_elapsed().saturating_sub(since))
            }
            _ => saved,
        }
    }

    /// Show a read-only or copied snapshot without changing the goal or
    /// appending to its history. Display alone never schedules a turn.
    pub fn show_goal_snapshot(&mut self, goal: Option<Goal>) {
        self.goals = GoalState {
            current: goal,
            ..Default::default()
        };
        self.goal_page = None;
        let Some(goal) = &mut self.goals.current else {
            return;
        };
        if goal.status != GoalStatus::Complete && goal.budget_exhausted() {
            goal.status = GoalStatus::BudgetLimited;
        }
    }

    /// A writable resume pauses unfinished work before any fresh input.
    /// A startup prompt skips the question but still gets the pause note.
    pub fn restore_goal(&mut self, goal: Option<Goal>, offer_resume: bool) {
        self.show_goal_snapshot(goal);
        let was_active = self.goal().is_some_and(|g| g.status == GoalStatus::Active);
        if let Some(goal) = &mut self.goals.current {
            if was_active {
                goal.status = GoalStatus::Paused;
                goal.mark_updated(self.unix_clock);
            }
            if offer_resume
                && matches!(
                    goal.status,
                    GoalStatus::Paused | GoalStatus::Blocked | GoalStatus::UsageLimited
                )
            {
                self.goal_page = Some(GoalPage::Resume { selected: 0 });
            }
        }
        // A quit or /clear can leave the latest snapshot on disk before a
        // running turn has acknowledged its pause or clear instruction.
        if !self.history.is_empty() && (was_active || self.last_goal_record().is_some()) {
            self.record_goal_stop_once();
        }
    }

    /// A rewind can cut the note that stopped or edited the goal while the
    /// snapshot keeps the change. Restate it so the replay matches.
    pub(super) fn repair_rewound_goal(&mut self, cut_goal_record: bool) {
        match self.goal() {
            Some(goal) if goal.status == GoalStatus::Active => {
                if cut_goal_record {
                    let prompt = goal.prompt(None);
                    self.record_hook_note(GOAL_STATE_LABEL, &prompt, None);
                }
            }
            _ if self.last_goal_record().is_some() => self.record_goal_stop_once(),
            _ => {}
        }
    }

    fn record_goal_stop_once(&mut self) {
        let stopped = self.goal_stop_note();
        let last = self.last_goal_record();
        if !matches!(last, Some(HistoryItem::HookNote(note)) if note.text == stopped) {
            self.record_hook_note(GOAL_STATE_LABEL, &stopped, None);
        }
    }

    /// A conversation without a goal can still have earlier instructions
    /// to pursue one. Older submissions had a separate `Goal` note.
    fn last_goal_record(&self) -> Option<&HistoryItem> {
        self.history.iter().rev().find(|item| is_goal_record(item))
    }
}

/// An opening, a follow-up note or a model's goal creation.
pub(super) fn is_goal_record(item: &HistoryItem) -> bool {
    match item {
        HistoryItem::Message(message) => message.role == Role::UserGoal,
        HistoryItem::HookNote(note) => matches!(
            note.label.as_str(),
            "Goal" | GOAL_UPDATE_LABEL | GOAL_CONTINUATION_LABEL | GOAL_STATE_LABEL
        ),
        HistoryItem::Tool(tool) => {
            tool.name == crate::llm::tools::CREATE_GOAL_DISPLAY && tool.status == ToolStatus::Ok
        }
        _ => false,
    }
}

impl App {
    /// A summary can be older than an edit, or still ask for a goal which
    /// was cleared. Reassert the authoritative state after the marker. A
    /// live agent still owes its own acknowledgement at a round boundary.
    pub(super) fn record_compacted_goal(&mut self, background: bool) {
        if !background && self.goals.pending.is_some() {
            self.flush_goal_update();
            return;
        }
        let note = match self.goal() {
            Some(goal) if goal.status == GoalStatus::Active => goal.prompt(None),
            None if self.last_goal_record().is_none() => return,
            _ => self.goal_stop_note(),
        };
        self.record_hook_note(GOAL_STATE_LABEL, &note, None);
    }

    /// A display-only message. It participates in repaint and session replay.
    pub fn record_local_message(&mut self, text: &str) {
        self.record_message(Role::Local, text);
    }

    pub(super) fn goal_summary(&self) -> Action {
        let Some(goal) = self.goal() else {
            return Action::LocalNotice(
                "Usage: /goal [<objective>|clear|edit|pause|resume]\nNo goal is currently set."
                    .into(),
            );
        };
        let commands = match goal.status {
            GoalStatus::Active => "/goal edit, /goal pause, /goal clear",
            GoalStatus::Paused | GoalStatus::Blocked | GoalStatus::UsageLimited => {
                "/goal edit, /goal resume, /goal clear"
            }
            GoalStatus::BudgetLimited | GoalStatus::Complete => "/goal edit, /goal clear",
        };
        let tokens = |n| format_token_count(usize::try_from(n).unwrap_or(usize::MAX));
        let budget = goal
            .token_budget
            .map_or_else(String::new, |n| format!("\nToken budget: {}", tokens(n)));
        Action::LocalNotice(format!(
            "Goal\nStatus: {}\nObjective: {}\nTime used: {}\nTokens used: {}{budget}\n\nCommands: {commands}",
            goal.status.label(),
            goal.objective,
            crate::goal::format_elapsed(self.goal_elapsed().as_secs()),
            tokens(goal.tokens_used),
        ))
    }

    /// Enter always reads the literal argument, independently of the
    /// highlighted Tab completion. Only a complete control word is special.
    pub(super) fn run_goal_command(&mut self) -> Action {
        let Some((command_len, args)) = goal_args(self.input.text()) else {
            return Action::None;
        };
        if args.is_empty() {
            self.take_draft();
            return self.goal_summary();
        }
        let Some(control) = GoalControl::parse(args) else {
            if !self.settings().tools {
                return Action::Toast(TOOLS_OFF.into());
            }
            if self.turn_active() && !self.images.is_empty() {
                return Action::Toast(IMAGES_BUSY.into());
            }
            self.input.replace_range(0..command_len, "");
            self.submission_images = std::mem::take(&mut self.images);
            let objective = self.take_input().trim().to_owned();
            if objective.is_empty() {
                return self.goal_summary();
            }
            if self
                .goal()
                .is_some_and(|g| g.status != GoalStatus::Complete)
            {
                self.goal_page = Some(GoalPage::Replace {
                    objective,
                    selected: 0,
                });
                return Action::None;
            }
            return self.set_goal(objective);
        };
        self.take_draft();
        if control == GoalControl::Clear {
            if self.goals.current.take().is_none() {
                return Action::Toast(NOTHING_TO_CLEAR.into());
            }
            // Keep the pending submission so a veto can still erase its
            // prompt, but never let that veto resurrect the cleared goal.
            if let Some(submission) = &mut self.goals.submission {
                submission.previous = None;
            }
            return self.goal_changed("Goal cleared");
        }
        let Some(goal) = &mut self.goals.current else {
            return Action::Toast(NO_GOAL.into());
        };
        if control == GoalControl::Edit {
            self.input.set_text(&goal.objective);
            self.goal_page = Some(GoalPage::Edit);
            return Action::None;
        }
        if goal.status == GoalStatus::BudgetLimited || goal.budget_exhausted() {
            return Action::Toast(BUDGET_SPENT.into());
        }
        if control == GoalControl::Pause {
            goal.status = GoalStatus::Paused;
            self.goal_changed("Goal paused")
        } else if !self.settings.tools {
            Action::Toast(TOOLS_OFF.into())
        } else {
            goal.status = GoalStatus::Active;
            self.goal_changed("Goal resumed")
        }
    }

    fn set_goal(&mut self, objective: String) -> Action {
        let mut goal = Goal::new(objective.clone());
        goal.mark_updated(self.unix_clock);
        let previous = self.goals.current.replace(goal);
        self.input_history.record(&format!("/goal {objective}"));
        self.goals.run = GoalRun::Starting;
        self.goals.last_answer = None;
        self.goals.repeats = 0;
        self.goals.pending = None;
        if self.turn_active() {
            self.goal_changed(format!("{GOAL_SET_LABEL}\n{objective}"))
        } else {
            self.dismiss_goal_refusal();
            self.goals.submission = Some(GoalSubmission { previous });
            Action::Submit(objective)
        }
    }

    pub(super) fn on_key_goal_page(&mut self, key: KeyEvent) -> Action {
        let cancel = key.code == KeyCode::Esc
            || (key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c'));
        let Some(page) = &mut self.goal_page else {
            return Action::None;
        };
        let selected = match page {
            GoalPage::Edit => {
                if cancel {
                    self.take_draft();
                    self.goal_page = None;
                    return Action::None;
                }
                if key.code != KeyCode::Enter
                    || key
                        .modifiers
                        .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT)
                {
                    self.edit_amend(key);
                    return Action::None;
                }
                if !self.settings.tools
                    && self.goal().is_some_and(|goal| {
                        matches!(goal.status, GoalStatus::Active | GoalStatus::Complete)
                    })
                {
                    return Action::Toast(TOOLS_OFF.into());
                }
                let objective = self.take_input().trim().to_owned();
                if objective.is_empty() {
                    return Action::Toast(EMPTY_EDIT.into());
                }
                self.goal_page = None;
                let Some(goal) = &mut self.goals.current else {
                    return Action::Toast(MISSING_EDIT.into());
                };
                goal.objective = objective;
                if goal.budget_exhausted() {
                    goal.status = GoalStatus::BudgetLimited;
                } else if goal.status == GoalStatus::Complete {
                    goal.status = GoalStatus::Active;
                }
                let cell = format!("{GOAL_EDITED_LABEL}\n{}", goal.objective);
                return self.goal_changed(cell);
            }
            GoalPage::Replace { selected, .. } | GoalPage::Resume { selected } => selected,
        };
        let confirm = match key.code {
            _ if cancel => false,
            KeyCode::Up | KeyCode::Down => {
                *selected = 1 - *selected;
                return Action::None;
            }
            KeyCode::Home | KeyCode::End => {
                *selected = usize::from(key.code == KeyCode::End);
                return Action::None;
            }
            KeyCode::Enter => *selected == 1,
            KeyCode::Char(c @ ('1' | '2'))
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                c == '2'
            }
            _ => return Action::None,
        };
        match self.goal_page.take() {
            Some(GoalPage::Replace {
                objective,
                selected,
            }) if confirm => {
                // A background follow-up can start a turn under the page,
                // and steering carries no pictures.
                if self.turn_active() && !self.submission_images.is_empty() {
                    self.goal_page = Some(GoalPage::Replace {
                        objective,
                        selected,
                    });
                    return Action::Toast(IMAGES_BUSY.into());
                }
                self.set_goal(objective)
            }
            Some(GoalPage::Replace { .. }) => {
                self.discarded_images
                    .extend(self.submission_images.drain(..).map(|(_, path)| path));
                Action::None
            }
            Some(GoalPage::Resume { .. }) if confirm => {
                if !self.settings.tools {
                    return Action::Toast(TOOLS_OFF.into());
                }
                if let Some(goal) = &mut self.goals.current {
                    goal.status = GoalStatus::Active;
                }
                self.goal_changed("Goal resumed")
            }
            _ => Action::None,
        }
    }

    fn turn_elapsed(&self) -> Duration {
        self.status.as_ref().map_or(Duration::ZERO, |s| s.elapsed)
    }

    /// Settle only the active part of this turn. The injected turn clock
    /// keeps running when the user pauses and resumes in the same turn.
    fn settle_goal_time(&mut self, elapsed: Duration) {
        if let GoalRun::Working { since, .. } = &mut self.goals.run
            && let Some(goal) = &mut self.goals.current
        {
            let delta = elapsed.saturating_sub(*since).as_millis();
            goal.time_used_ms = goal
                .time_used_ms
                .saturating_add(delta.try_into().unwrap_or(u64::MAX));
            if delta > 0 {
                goal.mark_updated(self.unix_clock);
            }
            *since = (*since).max(elapsed);
        }
    }

    /// A committed goal cell takes the place of the previous feedback.
    /// Keep a toast about unrelated work until its normal expiry.
    fn dismiss_goal_refusal(&mut self) {
        if self.toast().is_some_and(|toast| {
            toast.kind == ToastKind::Info
                && matches!(
                    toast.text.as_str(),
                    TOOLS_OFF
                        | IMAGES_BUSY
                        | NOTHING_TO_CLEAR
                        | NO_GOAL
                        | BUDGET_SPENT
                        | EMPTY_EDIT
                        | MISSING_EDIT
                )
        }) {
            self.clear_toast();
        }
    }

    fn goal_changed(&mut self, message: impl Into<String>) -> Action {
        self.dismiss_goal_refusal();
        let elapsed = self.turn_elapsed();
        self.settle_goal_time(elapsed);
        if let Some(goal) = &mut self.goals.current {
            goal.mark_updated(self.unix_clock);
        }
        self.goals.last_answer = None;
        self.goals.repeats = 0;
        self.goals.unseen_edit = false;
        let active = self.goal().is_some_and(|g| g.status == GoalStatus::Active);
        self.goals.run = if !active {
            GoalRun::Dormant
        } else if self.turn_steerable() {
            GoalRun::Working {
                since: elapsed,
                first: self.history.len(),
            }
        } else {
            GoalRun::Due { automatic: false }
        };
        if active {
            self.goals.revision = self.goals.revision.wrapping_add(1);
            self.goals.pending = self
                .goal()
                .map(|goal| GoalUpdate::Changed(goal.prompt(Some(self.goals.revision))));
        } else {
            self.note_goal_stopped();
            if !self.turn_active() && self.goals.submission.is_none() {
                self.flush_goal_update();
            }
        }
        Action::GoalChanged(message.into())
    }

    fn note_goal_stopped(&mut self) {
        self.goals.pending = Some(GoalUpdate::Changed(self.goal_stop_note()));
    }

    pub(super) fn goal_stop_note(&self) -> String {
        match self.goal().map(|goal| goal.status) {
            None => goal_update_context(
                "The user cleared the conversation goal.\n  Stop goal work. Do not resume the previous objective.",
            ),
            Some(GoalStatus::BudgetLimited) => goal_update_context(BUDGET_NOTE),
            Some(GoalStatus::Complete) => goal_update_context(
                "The conversation goal is complete.\n  Do not repeat completed work or start another goal turn.",
            ),
            Some(status) => goal_update_context(&format!(
                "The conversation goal is {}.\n  Stop goal work until the user explicitly resumes it. Continue responding to unrelated requests.",
                status.label()
            )),
        }
    }

    /// The latest change to deliver to the running agent.
    #[must_use]
    pub fn goal_update(&self) -> Option<&str> {
        self.goals.pending.as_ref().map(GoalUpdate::text)
    }

    pub(super) fn acknowledge_goal_update(&mut self, text: &str) {
        if self.goal_update() == Some(text) {
            self.goals.pending = None;
        }
    }

    /// A queued user message may be the first request to see a mid-turn
    /// change. An opening `UserGoal` already carries its own context.
    pub fn include_goal_guidance(&mut self) {
        if !self.submitting_goal() {
            self.flush_goal_update();
        }
    }

    /// If the worker finished before its next tool round, preserve the
    /// change at the end of the turn so a later request sees it on replay.
    pub(super) fn flush_goal_update(&mut self) {
        if let Some(note) = self.goals.pending.take() {
            self.record_hook_note(GOAL_UPDATE_LABEL, note.text(), None);
        }
    }

    /// Consume one due continuation once higher-priority work has drained.
    /// The demo can run an explicit resume and never auto-replies to itself.
    pub fn take_goal_continuation(&mut self, allow_automatic: bool) -> Option<String> {
        let GoalRun::Due { automatic } = self.goals.run else {
            return None;
        };
        if self.turn_active()
            || self.goal_page.is_some()
            || !self.queued.is_empty()
            || !self.steered.is_empty()
        {
            return None;
        }
        if !self.settings.tools {
            self.stop_goal(GoalStatus::Paused);
            self.note_goal_stopped();
            self.flush_goal_update();
            return None;
        }
        if automatic && !allow_automatic {
            self.goals.run = GoalRun::Dormant;
            return None;
        }
        let goal = self.goal().filter(|g| g.status == GoalStatus::Active)?;
        let prompt = goal.prompt(None);
        self.goals.run = GoalRun::Starting;
        self.goals.pending = None;
        Some(prompt)
    }

    pub(super) fn begin_goal_turn(&mut self) {
        if matches!(self.goals.run, GoalRun::Due { .. }) {
            // Queued input or a background completion got here before the
            // next automatic turn. It needs the latest objective as well.
            self.flush_goal_update();
        }
        if matches!(self.goals.run, GoalRun::Starting | GoalRun::Due { .. }) {
            self.goals.run = GoalRun::Working {
                since: Duration::ZERO,
                first: self.history.len(),
            };
        }
    }

    pub(super) fn account_goal_usage(&mut self, usage: &crate::stream::TokenUsage) {
        if !matches!(self.goals.run, GoalRun::Working { .. }) {
            return;
        }
        let Some(goal) = &mut self.goals.current else {
            return;
        };
        let billed = usage
            .input
            .saturating_sub(usage.cached)
            .saturating_add(usage.output);
        goal.tokens_used = goal.tokens_used.saturating_add(billed);
        if billed > 0 {
            goal.mark_updated(self.unix_clock);
        }
        if goal.status == GoalStatus::Active && goal.budget_exhausted() {
            // No new turn may start, but the current one still has to
            // report its final progress. Account for it until it ends.
            goal.status = GoalStatus::BudgetLimited;
            if self.goals.pending.is_some() {
                self.goals.unseen_edit = true;
                self.note_goal_stopped();
            } else {
                self.goals.pending =
                    Some(GoalUpdate::BudgetWarning(goal_update_context(BUDGET_NOTE)));
            }
        }
    }

    /// Answer a goal tool on the main conversation's event loop. An edit
    /// supersedes in-flight calls until its own note has reached the agent.
    pub fn handle_goal_request(&mut self, op: &GoalOp) -> Result<Option<Goal>, String> {
        if !self.turn_steerable() {
            return Err("No active agent turn".into());
        }
        if !matches!(op, GoalOp::Get)
            && (self.goals.unseen_edit
                || matches!(self.goals.pending, Some(GoalUpdate::Changed(_))))
        {
            return Err("The user changed the goal during this request. Read the latest goal before continuing.".into());
        }
        match op {
            GoalOp::Get => {}
            GoalOp::Create {
                objective,
                token_budget,
            } => {
                if self
                    .goal()
                    .is_some_and(|goal| goal.status != GoalStatus::Complete)
                {
                    return Err("This conversation already has an unfinished goal".into());
                }
                let mut goal = Goal::new(self.redact_typed(objective.trim().to_owned()));
                goal.token_budget = *token_budget;
                goal.mark_updated(self.unix_clock);
                if !goal.is_valid() {
                    return Err(
                        "A goal needs an objective and any token budget must be positive".into(),
                    );
                }
                self.goals = GoalState {
                    current: Some(goal),
                    run: GoalRun::Working {
                        since: self.turn_elapsed(),
                        first: self.history.len(),
                    },
                    ..Default::default()
                };
            }
            GoalOp::Update(status) => {
                if !matches!(
                    status,
                    GoalStatus::Complete | GoalStatus::Blocked | GoalStatus::Paused
                ) {
                    return Err("Only the user can resume a goal".into());
                }
                match self.goal().map(|g| g.status) {
                    Some(GoalStatus::Active) => self.stop_goal(*status),
                    Some(GoalStatus::BudgetLimited)
                        if matches!(self.goals.run, GoalRun::Working { .. }) =>
                    {
                        // A spent budget takes precedence over pause or block.
                        if *status == GoalStatus::Complete {
                            self.stop_goal(*status);
                        }
                    }
                    _ => return Err("There is no active goal to update".into()),
                }
            }
        }
        self.settle_goal_time(self.turn_elapsed());
        Ok(self.goal().cloned())
    }

    fn stop_goal(&mut self, status: GoalStatus) {
        self.settle_goal_time(self.turn_elapsed());
        if let Some(goal) = &mut self.goals.current
            && (goal.status == GoalStatus::Active || status == GoalStatus::Complete)
        {
            goal.status = status;
            goal.mark_updated(self.unix_clock);
        }
        self.goals.run = GoalRun::Dormant;
        self.goals.pending = None;
        self.goals.unseen_edit = false;
    }

    pub(super) fn finish_goal_turn(&mut self, elapsed: Duration) {
        self.goals.submission = None;
        let GoalRun::Working { first, .. } = self.goals.run else {
            self.flush_goal_update();
            return;
        };
        self.settle_goal_time(elapsed);
        if self
            .goal()
            .is_some_and(|g| g.status == GoalStatus::BudgetLimited)
        {
            self.goals.run = GoalRun::Dormant;
            self.flush_goal_update();
        } else if self.stalled_goal(first) {
            self.stop_goal(GoalStatus::Blocked);
            self.note_goal_stopped();
            self.flush_goal_update();
        } else {
            self.goals.run = GoalRun::Due { automatic: true };
        }
    }

    /// Three failed attempts, empty replies or repetitions without
    /// progress stall the goal. A successful work tool resets the count;
    /// reading the goal or the clock, waiting and telling the user something
    /// are no work.
    fn stalled_goal(&mut self, first: usize) -> bool {
        use crate::llm::{
            current_time::CURRENT_TIME_TOOL_DISPLAY, send_message::SEND_MESSAGE_TOOL_DISPLAY,
            sleep::SLEEP_TOOL_DISPLAY, tools::GET_GOAL_DISPLAY,
        };
        let mut answer = None;
        let mut failed = false;
        for (i, item) in self.history.iter().enumerate().skip(first) {
            match item {
                HistoryItem::Message(m) if m.role == Role::Assistant => answer = Some(i),
                HistoryItem::Tool(tool)
                    if matches!(
                        tool.name.as_str(),
                        GET_GOAL_DISPLAY
                            | SLEEP_TOOL_DISPLAY
                            | CURRENT_TIME_TOOL_DISPLAY
                            | SEND_MESSAGE_TOOL_DISPLAY
                    ) => {}
                HistoryItem::Tool(tool) if tool.status == ToolStatus::Failed => failed = true,
                HistoryItem::TaskCall(call) if !call.ok => failed = true,
                HistoryItem::AgentGroup(group)
                    if !group.background && !group.agents.iter().any(|a| a.status.ok()) =>
                {
                    failed = true;
                }
                HistoryItem::Tool(_) | HistoryItem::AgentGroup(_) | HistoryItem::TaskCall(_) => {
                    self.goals.repeats = 0;
                    self.goals.last_answer = None;
                    return false;
                }
                _ => {}
            }
        }
        if failed {
            answer = None;
        }
        let text = |index| match self.history.get(index) {
            Some(HistoryItem::Message(m)) => Some(m.text.as_str()),
            _ => None,
        };
        self.goals.repeats = if answer.and_then(text) == self.goals.last_answer.and_then(text) {
            self.goals.repeats.saturating_add(1)
        } else {
            1
        };
        self.goals.last_answer = answer;
        self.goals.repeats >= 3
    }

    /// An initial objective is being submitted, so its opening hooks can
    /// still veto the user message and the goal together.
    #[must_use]
    pub fn submitting_goal(&self) -> bool {
        self.goals.submission.is_some()
    }

    pub(super) fn reject_goal_submission(&mut self) -> bool {
        let Some(submission) = self.goals.submission.take() else {
            if matches!(self.goals.run, GoalRun::Working { .. }) {
                self.stop_goal(GoalStatus::Paused);
                self.note_goal_stopped();
            }
            return false;
        };
        let cleared = self.goals.current.is_none();
        self.goals = GoalState {
            current: submission.previous,
            ..Default::default()
        };
        if cleared {
            self.note_goal_stopped();
        }
        true
    }

    pub(super) fn fail_goal_turn(&mut self, error: &str) {
        self.goals.submission = None;
        if matches!(self.goals.run, GoalRun::Working { .. }) {
            let error = error.to_ascii_lowercase();
            let limited = [
                "usage limit",
                "usage_limit",
                "quota",
                "rate limit",
                "rate-limit",
                "http 429",
            ]
            .iter()
            .any(|term| error.contains(term));
            self.stop_goal(if limited {
                GoalStatus::UsageLimited
            } else {
                GoalStatus::Blocked
            });
            self.note_goal_stopped();
        }
    }

    pub(super) fn interrupt_goal(&mut self, elapsed_secs: u64) -> bool {
        if !matches!(self.goals.run, GoalRun::Dormant) {
            self.settle_goal_time(Duration::from_secs(elapsed_secs).max(self.turn_elapsed()));
            self.stop_goal(GoalStatus::Paused);
            self.note_goal_stopped();
        }
        self.goals.submission.take().is_some()
    }
}
