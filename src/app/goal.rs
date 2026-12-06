//! `/goal`'s app side (`docs/slash-commands/goal.md`): the live goal and the
//! command that sets, pauses, resumes and clears it; the goal notes history
//! keeps — what the user sees of a goal's life, what the agent read, and the
//! snapshot every rewind restores the goal from — recorded at once between
//! turns and owed to the turn's end during one; and the goal turns the
//! boundary starts while the goal is active, the prompt each opens on and
//! what each adds up.

use super::*;
use crate::goal::{
    GOAL_TOOL_DISPLAY, Goal, GoalCommand, GoalEvent, GoalStatus, GoalUpdate, MAX_OBJECTIVE_CHARS,
    Opening, PauseReason, TurnPrompt, apply_update, turn_prompt,
};

/// The toast a bare `/goal` raises with no goal set — the composer now holds
/// `/goal `, ready for the objective.
pub const GOAL_EMPTY_NOTICE: &str = "No goal is set. Type an objective after /goal to set one.";

/// The toast `/goal pause`, `resume` or `clear` raises with no goal set.
pub const GOAL_NONE_NOTICE: &str = "No goal is set — /goal <objective> sets one.";

/// The toast an objective over [`MAX_OBJECTIVE_CHARS`] raises — every goal
/// turn's prompt repeats it; the draft stays to be cut down.
pub const GOAL_TOO_LONG_NOTICE: &str = "An objective is at most 4,000 characters — put the \
                                        details in a file and point the goal at it.";

/// The toast a `/goal` draft with an attached picture raises — an objective
/// is text, and the goal turns could never carry the picture; the draft stays.
pub const GOAL_PICTURE_NOTICE: &str = "A goal is text — remove the attached picture first.";

/// The toast `/goal <objective>` or `/goal resume` raises while the tools
/// are off — the agent could never report the goal done, and every turn
/// would run to the budget for nothing; the draft stays.
pub const GOAL_NO_TOOLS_NOTICE: &str =
    "A goal needs the agent's tools — turn Tools on in /settings first.";

/// What `/goal <objective>` run mid-turn toasts: the goal is set at once,
/// its note and first turn wait for this turn's end.
pub const GOAL_SET_MID_TURN_NOTICE: &str = "Goal set — its first turn starts when this one ends.";

/// [`GOAL_SET_MID_TURN_NOTICE`] for a goal that took an unfinished one's place.
pub const GOAL_REPLACED_MID_TURN_NOTICE: &str =
    "Goal replaced — its first turn starts when this one ends.";

/// What `/goal pause` run mid-turn toasts.
pub const GOAL_PAUSED_MID_TURN_NOTICE: &str =
    "Goal paused — this turn finishes, and no other starts.";

/// What `/goal resume` run mid-turn toasts.
pub const GOAL_RESUMED_MID_TURN_NOTICE: &str = "Goal resumed — it continues when this turn ends.";

/// What `/goal clear` run mid-turn toasts.
pub const GOAL_CLEARED_MID_TURN_NOTICE: &str =
    "Goal cleared — this turn finishes, and no other starts.";

/// What `/resume` toasts when the conversation it loads had a goal that was
/// running — restored paused, since nothing starts on its own after a resume.
pub const GOAL_RESTORED_NOTICE: &str = "Paused goal restored — /goal resume continues it";

/// A goal event in the conversation (`docs/slash-commands/goal.md` *Notes*):
/// its one `◎` line (`ui::goal_note_lines`), the goal **after** it — what
/// `/resume` and the rewinds restore the goal from — and the text the agent
/// read, if any. Recorded only between turns, so it never splits a round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalNote {
    pub event: GoalEvent,
    /// The goal after the event; `None` once cleared.
    pub goal: Option<Goal>,
    /// What the agent reads — a goal turn's prompt, a stop's notice —
    /// replayed by [`crate::context::context_messages`] as a user-role
    /// message where the note sits; empty when it tells the agent nothing.
    pub text: String,
    /// Wall-clock stamp (recorded like every item's; never displayed).
    pub timestamp: String,
}

impl App {
    /// The goal `/goal` set, if any — what the footer shows and the boundary
    /// keeps the tool's registry in step with (`Session::sync_goal_registry`).
    #[must_use]
    pub const fn goal(&self) -> Option<&Goal> {
        self.goal.as_ref()
    }

    /// What a `/resume` toasts about the goal it brought back:
    /// [`GOAL_RESTORED_NOTICE`] for a paused one — waiting on `/goal resume`,
    /// running or not before — and `None` otherwise (no goal; a stop the
    /// footer names). The boundary raises it, which arms its expiry.
    #[must_use]
    pub fn goal_restored_notice(&self) -> Option<&'static str> {
        self.goal
            .as_ref()
            .filter(|goal| goal.status == GoalStatus::Paused)
            .map(|_| GOAL_RESTORED_NOTICE)
    }

    /// Should a goal turn start now? The goal is active and nothing else
    /// runs or waits its turn: a turn in flight, or a follow-up the user
    /// queued — which goes first.
    #[must_use]
    pub fn goal_turn_due(&self) -> bool {
        self.goal
            .as_ref()
            .is_some_and(|goal| goal.status == GoalStatus::Active)
            && !self.is_streaming()
            && !self.turn_active()
            && self.queued.is_empty()
    }

    /// Was a goal set while the running turn runs — its Set note owed to the
    /// turn's end? That turn was started for the goal before it, or none, so
    /// what it reports with `updategoal` is about that one: the app does not
    /// mirror the call (`App::mirror_goal_call`), and the
    /// boundary leaves the tool answering from the turn's goal until the turn
    /// ends (`Session::sync_goal_registry`).
    #[must_use]
    pub fn goal_set_mid_turn(&self) -> bool {
        self.goal_owed
            .iter()
            .any(|note| matches!(note.event, GoalEvent::Set { .. }))
    }

    /// Is the composer's draft a `/goal …` command — what Enter and Tab run
    /// as one ([`goal_from_composer`](App::goal_from_composer))? Never in
    /// shell mode, where it is a command line.
    pub(super) fn goal_draft(&self) -> bool {
        !self.shell_mode && crate::goal::command_args(self.input.text()).is_some()
    }

    /// Enter or Tab on a `/goal …` draft: run it as the command — never sent,
    /// steered or queued as a message. The draft is taken the way a send
    /// takes it (pastes spliced, secrets masked) and recorded for ↑ recall;
    /// one the goal cannot take — a picture attached, an objective over
    /// [`MAX_OBJECTIVE_CHARS`], a goal to set or resume with the tools off —
    /// stays in the composer, with a toast saying why.
    pub(super) fn goal_from_composer(&mut self) -> Action {
        if !self.images.is_empty() {
            return Action::Toast(GOAL_PICTURE_NOTICE.to_string());
        }
        let draft = crate::paste::expand_pastes(self.input.text(), &self.pasted);
        let (draft, _) = self.mask_typed(draft);
        match crate::goal::command_args(&draft).map(GoalCommand::parse) {
            Some(GoalCommand::Set(objective))
                if objective.chars().count() > MAX_OBJECTIVE_CHARS =>
            {
                return Action::Toast(GOAL_TOO_LONG_NOTICE.to_string());
            }
            Some(GoalCommand::Set(_) | GoalCommand::Resume) if !self.settings.tools => {
                return Action::Toast(GOAL_NO_TOOLS_NOTICE.to_string());
            }
            _ => {}
        }
        let text = self.take_input();
        self.file_search = None;
        self.skill_picker = None;
        self.input_history.record(&text);
        let command =
            crate::goal::command_args(&text).map_or(GoalCommand::Show, GoalCommand::parse);
        self.goal_command(command)
    }

    /// Run `/goal`'s `command` (`docs/slash-commands/goal.md` *Commands*). A
    /// change applies at once; its note is recorded now between turns, or
    /// owed to the running turn's end ([`settle_goal`](App::settle_goal)),
    /// with a toast saying when it takes effect. A command the goal cannot
    /// take toasts why and changes nothing.
    pub(super) fn goal_command(&mut self, command: GoalCommand) -> Action {
        let (event, mid_turn) = match command {
            GoalCommand::Show => return self.show_goal(),
            GoalCommand::Set(objective) => {
                let replaced = self
                    .goal
                    .as_ref()
                    .is_some_and(|goal| goal.status != GoalStatus::Complete);
                // The budget is the /settings row as it reads now, kept in
                // the goal: a later change reaches the next goal only.
                self.goal = Some(Goal::new(objective, self.settings.goal_turns));
                // The turn running, if any, is not the new goal's: its end
                // charges nothing to it.
                self.goal_turn = None;
                let notice = if replaced {
                    GOAL_REPLACED_MID_TURN_NOTICE
                } else {
                    GOAL_SET_MID_TURN_NOTICE
                };
                (GoalEvent::Set { replaced }, notice)
            }
            GoalCommand::Pause => {
                let Some(goal) = self.goal.as_mut() else {
                    return Action::Toast(GOAL_NONE_NOTICE.to_string());
                };
                match goal.pause(PauseReason::User) {
                    Ok(event) => (event, GOAL_PAUSED_MID_TURN_NOTICE),
                    Err(why) => return Action::Toast(why),
                }
            }
            GoalCommand::Resume => {
                let Some(goal) = self.goal.as_mut() else {
                    return Action::Toast(GOAL_NONE_NOTICE.to_string());
                };
                match goal.resume(self.settings.goal_turns) {
                    Ok(event) => (event, GOAL_RESUMED_MID_TURN_NOTICE),
                    Err(why) => return Action::Toast(why),
                }
            }
            GoalCommand::Clear => {
                if self.goal.take().is_none() {
                    return Action::Toast(GOAL_NONE_NOTICE.to_string());
                }
                self.goal_turn = None;
                (GoalEvent::Cleared, GOAL_CLEARED_MID_TURN_NOTICE)
            }
        };
        let note = self.goal_note(event);
        if self.is_streaming() || self.turn_active() {
            self.goal_owed.push(note);
            return Action::Goal {
                notes: Vec::new(),
                toast: Some(mid_turn.to_string()),
            };
        }
        self.history.push(HistoryItem::Goal(note.clone()));
        Action::Goal {
            notes: vec![note],
            toast: None,
        }
    }

    /// `/goal` or `/goal status`: a toast saying where the goal stands — or,
    /// with none, the composer seeded with `/goal ` to type one.
    fn show_goal(&mut self) -> Action {
        match self.goal.as_ref() {
            Some(goal) => Action::Toast(goal_status_text(goal)),
            None => {
                self.input.set_text("/goal ");
                Action::Toast(GOAL_EMPTY_NOTICE.to_string())
            }
        }
    }

    /// Begin a goal turn — the boundary calls it while
    /// [`goal_turn_due`](App::goal_turn_due), before it starts the reply:
    /// count the turn, choose its prompt, and record its Turn note, whose
    /// text the context replays as the turn's user-role message. Returns the
    /// note, `None` with no active goal.
    pub fn begin_goal_turn(&mut self) -> Option<GoalNote> {
        if self.goal.as_ref()?.status != GoalStatus::Active {
            return None;
        }
        let prompt = self.goal_prompt_due();
        let goal = self.goal.as_mut()?;
        goal.begin_turn();
        let note = GoalNote {
            event: GoalEvent::Turn {
                full: matches!(prompt, TurnPrompt::Full(_)),
            },
            text: turn_prompt(goal, prompt),
            goal: Some(goal.clone()),
            timestamp: self.now_stamp(),
        };
        self.goal_turn = Some(self.history.len());
        self.history.push(HistoryItem::Goal(note.clone()));
        Some(note)
    }

    /// Which prompt the next goal turn opens with (`docs/slash-commands/goal.md`
    /// *The prompts*): the short one while the context still holds a full
    /// one, the full one when it holds none since the goal was set, replaced
    /// or resumed — each with its own first line — or since a compaction
    /// summarized it away.
    fn goal_prompt_due(&self) -> TurnPrompt {
        for item in self.history.iter().rev() {
            match item {
                HistoryItem::Goal(note) => match note.event {
                    GoalEvent::Turn { full: true } => return TurnPrompt::Short,
                    GoalEvent::Set { replaced: false } => return TurnPrompt::Full(Opening::Set),
                    GoalEvent::Set { replaced: true } => {
                        return TurnPrompt::Full(Opening::Replaced);
                    }
                    GoalEvent::Resumed { .. } => return TurnPrompt::Full(Opening::Resumed),
                    _ => {}
                },
                HistoryItem::Compaction(_) => return TurnPrompt::Full(Opening::Continue),
                _ => {}
            }
        }
        TurnPrompt::Full(Opening::Continue)
    }

    /// Settle the goal at a turn's end — the boundary calls it once the
    /// turn's own rows are recorded, its summary last: close the goal turn
    /// that ran, adding up the time and tokens its summary shows and counting
    /// it idle when it did nothing, which may stop the goal (out of turns,
    /// or blocked after [`STALL_TURNS`](crate::goal::STALL_TURNS) idle turns
    /// in a row); then record every note owed to the turn's end, in order,
    /// each carrying the totals as they now stand. Returns the notes
    /// recorded, for the boundary to commit.
    pub fn settle_goal(&mut self) -> Vec<GoalNote> {
        if let Some(start) = self.goal_turn.take() {
            let (active, secs, tokens) =
                goal_turn_record(self.history.get(start + 1..).unwrap_or_default());
            if let Some(goal) = self.goal.as_mut() {
                let stop = goal.end_turn(active, secs, tokens);
                // Every note owed is this goal's: a set or a clear mid-turn
                // drops the goal turn before its end.
                for snapshot in self
                    .goal_owed
                    .iter_mut()
                    .filter_map(|note| note.goal.as_mut())
                {
                    snapshot.idle_turns = goal.idle_turns;
                    snapshot.secs = goal.secs;
                    snapshot.tokens = goal.tokens;
                }
                if let Some(event) = stop {
                    let note = self.goal_note(event);
                    self.goal_owed.push(note);
                }
            }
        }
        // The tools went off while the goal ran: the agent could never report
        // it done, so it waits for them rather than running out its budget.
        if !self.settings.tools {
            self.pause_goal_for(PauseReason::ToolsOff);
        }
        let notes = std::mem::take(&mut self.goal_owed);
        self.history
            .extend(notes.iter().cloned().map(HistoryItem::Goal));
        notes
    }

    /// Pause an active goal because a turn stopped short — an Esc
    /// ([`PauseReason::Interrupted`]) or a failed request
    /// ([`PauseReason::Failed`]) — owing the note that tells the agent to
    /// the turn's end. Any other goal stays as it is.
    pub(super) fn pause_goal_for(&mut self, reason: PauseReason) {
        if let Some(goal) = self.goal.as_mut()
            && let Ok(event) = goal.pause(reason)
        {
            let note = self.goal_note(event);
            self.goal_owed.push(note);
        }
    }

    /// Mirror the agent's `updategoal` call once it resolves green: the tool
    /// thread applied it to the shared registry already, and the app applies
    /// the same transition ([`apply_update`]) so the footer sees it at once —
    /// its note owed to the turn's end, after the turn's own rows. Not after
    /// a goal was set mid-turn: the turn was started for the goal before it,
    /// or none, and what it reports is about that one.
    pub(super) fn mirror_goal_call(&mut self, tool: &ToolCall) {
        if self.goal_set_mid_turn() {
            return;
        }
        if let Some(update) = green_goal_update(tool)
            && let Ok(event) = apply_update(&mut self.goal, update)
        {
            let note = self.goal_note(event);
            self.goal_owed.push(note);
        }
    }

    /// Restore the goal from history after a rewind or a resume
    /// (`docs/slash-commands/goal.md` *State, rewinds and `/resume`*): the
    /// last goal note's snapshot, then what came after it as the turn's end
    /// would have settled it — the agent's green calls, and the close of the
    /// goal turn the note opened. A goal that was running comes back paused —
    /// nothing starts on its own after a rewind — with a note of `why`, so
    /// the agent reads that it no longer runs and a later restore starts
    /// from here.
    pub(super) fn reset_goal_from_history(&mut self, why: PauseReason) {
        self.goal_owed.clear();
        self.goal_turn = None;
        let last = self
            .history
            .iter()
            .enumerate()
            .rev()
            .find_map(|(at, item)| match item {
                HistoryItem::Goal(note) => Some((at, note)),
                _ => None,
            });
        let Some((at, note)) = last else {
            self.goal = None;
            return;
        };
        let mut goal = note.goal.clone();
        let rows = &self.history[at + 1..];
        for tool in rows.iter().filter_map(|item| match item {
            HistoryItem::Tool(tool) => Some(tool),
            _ => None,
        }) {
            if let Some(update) = green_goal_update(tool) {
                apply_update(&mut goal, update).ok();
            }
        }
        if matches!(note.event, GoalEvent::Turn { .. })
            && let Some(goal) = goal.as_mut()
        {
            let (active, secs, tokens) = goal_turn_record(rows);
            goal.end_turn(active, secs, tokens);
        }
        self.goal = goal;
        if let Some(goal) = self.goal.as_mut()
            && let Ok(event) = goal.pause(why)
        {
            let note = self.goal_note(event);
            self.history.push(HistoryItem::Goal(note));
        }
    }

    /// A note of `event`, snapshotting the goal as it now stands.
    fn goal_note(&self, event: GoalEvent) -> GoalNote {
        GoalNote {
            event,
            goal: self.goal.clone(),
            text: event.agent_text(),
            timestamp: self.now_stamp(),
        }
    }
}

/// The status toast: `Goal active · 3 of 20 turns · 4m 12s: Fix the
/// importer`, the time once a goal turn has run, the objective on one line.
fn goal_status_text(goal: &Goal) -> String {
    let mut text = format!("Goal {} · ", goal.status.label());
    if goal.max_turns == 0 {
        let plural = if goal.turns == 1 { "" } else { "s" };
        text.push_str(&format!("{} turn{plural}", goal.turns));
    } else {
        text.push_str(&format!("{} of {} turns", goal.turns, goal.max_turns));
    }
    if goal.secs > 0 {
        text.push_str(" · ");
        text.push_str(&format_elapsed(goal.secs));
    }
    text.push_str(": ");
    text.push_str(
        &goal
            .objective
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    );
    text
}

/// What the goal turn whose rows are `rows` did: whether it did anything at
/// all — a tool call, a task, an agent, any text, a message the user steered
/// in — and the time and tokens its summary shows (none for a turn that ended
/// without one, a failed request).
fn goal_turn_record(rows: &[HistoryItem]) -> (bool, u64, u64) {
    let active = rows.iter().any(|item| match item {
        HistoryItem::Tool(_) | HistoryItem::TaskCall(_) | HistoryItem::AgentGroup(_) => true,
        HistoryItem::Message(message) => {
            matches!(message.role, Role::Assistant | Role::User) && !message.text.trim().is_empty()
        }
        _ => false,
    });
    let (secs, tokens) = rows
        .iter()
        .rev()
        .find_map(|item| match item {
            HistoryItem::Summary(summary) => Some((
                summary.secs,
                u64::try_from(summary.tokens.saturating_add(summary.estimated)).unwrap_or(u64::MAX),
            )),
            _ => None,
        })
        .unwrap_or_default();
    (active, secs, tokens)
}

/// The update a resolved `UpdateGoal` call made, if it resolved green — read
/// from the verbatim arguments the call was made with, which every backend
/// records.
fn green_goal_update(tool: &ToolCall) -> Option<GoalUpdate> {
    if tool.name != GOAL_TOOL_DISPLAY || tool.status != ToolStatus::Ok {
        return None;
    }
    GoalUpdate::parse(tool.arguments.as_deref()?).ok()
}
