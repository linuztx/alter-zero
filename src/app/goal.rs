//! `/goal`: the session's goal on the [`App`] side — the command and its
//! `/goal ` list, the *Replace goal?* and *Edit goal* pages, and the turn
//! bookkeeping that keeps an active goal going. See
//! `docs/slash-commands/goal.md`; the statuses, the grammar and the tools'
//! operations are [`crate::goal`]'s.
//!
//! *Replace goal?* is the `/archive` confirmation's sibling ([`super::archive`]):
//! no text entry, two answers, the safe one first. *Edit goal* is the
//! `/secrets` form's ([`super::secrets`]): one field, edited in place. The
//! `/goal ` list rides the palette's band ([`super::commands`]).

use super::*;
use crate::goal::{
    GOAL_COMMAND, Goal, GoalCommand, GoalControl, GoalSlot, GoalStatus, IDLE_GOAL_TURNS_LIMIT,
    MAX_OBJECTIVE_CHARS, continuation_note, goal_argument, is_goal_cell, matching_controls,
    parse_goal_command,
};

/// The transcript label of a goal turn's continuation note — the cell-less
/// [`HookNote`] Ctrl+O shows it under.
pub const GOAL_NOTE_LABEL: &str = "Goal";

/// The toast for a `/goal` that needs a goal when none is set — codex's
/// *No goal is set*, with the fix.
pub const GOAL_UNSET_NOTICE: &str = "No goal is set — /goal <objective> to set one";

/// The toast for `/goal` in an agent's view: the goal is the main
/// conversation's.
pub const GOAL_AGENT_VIEW_NOTICE: &str = "/goal is unavailable in an agent's view";

/// The notice for `/goal pause`, and for Esc on a turn while the goal is
/// active.
pub const GOAL_PAUSED_NOTICE: &str = "Goal paused";

/// The notice for `/goal resume`.
pub const GOAL_RESUMED_NOTICE: &str = "Goal resumed";

/// The notice for `/goal clear`.
pub const GOAL_CLEARED_NOTICE: &str = "Goal cleared";

/// The toast for `/goal clear` with no goal — codex's words.
const GOAL_CLEAR_NONE_NOTICE: &str = "No goal to clear";

/// The open goal page (`None` on [`App`] when closed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalPage {
    /// *Replace goal?* — a new objective over an unfinished goal.
    Replace(GoalReplace),
    /// *Edit goal* — the objective in a field.
    Edit(GoalEditor),
}

/// *Replace goal?*: the objective that would replace the goal, and which
/// answer the `❯` sits on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalReplace {
    /// The new objective, trimmed.
    pub objective: String,
    /// Index of the highlighted answer within [`ReplaceChoice::ALL`].
    pub selected: usize,
}

/// *Edit goal*: the objective being edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalEditor {
    /// The objective, prefilled and capped at [`MAX_OBJECTIVE_CHARS`].
    pub field: TextArea,
}

/// *Replace goal?*'s answers, in the order they list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReplaceChoice {
    /// *Cancel*: the current goal stays; the page closes and nothing changes.
    Keep,
    /// *Replace current goal*: the new objective becomes the goal, afresh.
    Replace,
}

impl ReplaceChoice {
    /// The rows, in order: Keep first, so an Enter straight away changes
    /// nothing (the confirmation family's rule).
    pub const ALL: [Self; 2] = [Self::Keep, Self::Replace];

    /// The row's label — codex's words.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Keep => "Cancel",
            Self::Replace => "Replace current goal",
        }
    }
}

/// The `/goal ` list as the band shows it: the controls the typed word
/// matches, in list order, and the highlighted one — `None` until the user
/// picks a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalList {
    pub controls: Vec<GoalControl>,
    pub highlighted: Option<usize>,
}

/// What the turns owe the goal (`docs/slash-commands/goal.md` *Goal
/// turns*): a goal turn due at the next idle point, the running turn's
/// accounting, and the count of goal turns that did no work.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct GoalTurns {
    /// A goal turn is owed the next time the session is idle: a turn
    /// finished normally, or the user set or resumed the goal, while it was
    /// active. [`App::take_goal_continuation`] hands it out once.
    due: bool,
    /// The next turn to begin is the goal turn just handed out.
    pending: bool,
    /// The running turn is a goal turn the loop started.
    automatic: bool,
    /// The goal the running turn's time counts toward: the one it began
    /// with, if that was active or budget-limited.
    accounting: Option<u64>,
    /// Where the running turn's items begin in the history.
    start: usize,
    /// Goal turns in a row that called no tool.
    idle: u32,
}

/// Whether a history item is work toward the goal: a tool call other than
/// the goal tools, or a subagent group.
fn is_goal_work(item: &HistoryItem) -> bool {
    match item {
        HistoryItem::Tool(call) => !is_goal_cell(&call.name),
        HistoryItem::AgentGroup(_) => true,
        _ => false,
    }
}

/// A token count as the notices word it.
fn tokens(count: u64) -> String {
    format_token_count(usize::try_from(count).unwrap_or(usize::MAX))
}

/// The commands a goal at `status` takes, as the summary lists them —
/// codex's hint lines.
const fn summary_commands(status: GoalStatus) -> &'static str {
    match status {
        GoalStatus::Active => "/goal edit, /goal pause, /goal clear",
        GoalStatus::Paused | GoalStatus::Blocked => "/goal edit, /goal resume, /goal clear",
        GoalStatus::BudgetLimited | GoalStatus::Complete => "/goal edit, /goal clear",
    }
}

/// The toast refusing `verb` on a goal at `status`, which is `target`
/// already when they agree.
fn control_refusal(verb: &str, status: GoalStatus, target: GoalStatus) -> String {
    let already = if status == target { "already " } else { "" };
    format!("Can't {verb} the goal: it is {already}{}", status.label())
}

impl App {
    // ===== the `/goal ` list =====

    /// The `/goal ` list, while it shows: the draft is `/goal`, a space and
    /// at most one word some control starts with, and the list was not
    /// dismissed over it.
    #[must_use]
    pub fn goal_list(&self) -> Option<GoalList> {
        let menu = self.command_menu.as_ref()?;
        let controls = matching_controls(goal_argument(self.input.text())?);
        if controls.is_empty() {
            return None;
        }
        let highlighted = menu
            .highlighted
            .then(|| menu.selected.min(controls.len() - 1));
        Some(GoalList {
            controls,
            highlighted,
        })
    }

    /// Re-derive the `/goal ` list after an edit — the palette's refresh
    /// for a draft [`goal_argument`] reads; `false` for any other draft.
    /// The list shows while the word matches a control, unless Esc hid it
    /// over this very draft; a typed letter highlights its first match, an
    /// empty word nothing.
    pub(super) fn refresh_goal_list(&mut self) -> bool {
        let text = self.input.text();
        let Some(word) = goal_argument(text) else {
            self.goal_list_dismissed = None;
            return false;
        };
        let matches = matching_controls(word).len();
        let highlighted = !word.is_empty();
        if self.goal_list_dismissed.as_deref() == Some(text) {
            self.command_menu = None;
            return true;
        }
        self.goal_list_dismissed = None;
        self.command_menu = (matches > 0).then_some(CommandMenu {
            selected: 0,
            highlighted,
        });
        true
    }

    /// ↑/↓ on the `/goal ` list: from no highlight onto the first row (↓)
    /// or the last (↑), then wrapping. `false` when the draft is no
    /// `/goal ` draft (the palette moves instead).
    pub(super) fn move_goal_selection(&mut self, delta: isize) -> bool {
        let Some(word) = goal_argument(self.input.text()) else {
            return false;
        };
        let len = matching_controls(word).len();
        if let Some(menu) = self.command_menu.as_mut() {
            if menu.highlighted {
                menu.selected = wrap_step(menu.selected, len, delta);
            } else {
                menu.highlighted = true;
                menu.selected = if delta < 0 { len.saturating_sub(1) } else { 0 };
            }
        }
        true
    }

    /// Esc on the open band: the `/goal ` list stays hidden over the draft
    /// as it stands (the next edit shows it again); the palette closes as
    /// it always has.
    pub(super) fn dismiss_command_menu(&mut self) {
        if goal_argument(self.input.text()).is_some() {
            self.goal_list_dismissed = Some(self.input.text().to_string());
        }
        self.command_menu = None;
    }

    /// Tab on the open band: the `/goal ` list completes the highlighted
    /// word, or the first, and runs nothing; the palette's `/goal` row
    /// completes `/goal ` and opens the list (codex's completion for a
    /// command that takes arguments); every other row runs.
    pub(super) fn tab_command_menu(&mut self) -> Action {
        if let Some(list) = self.goal_list() {
            let control = list.controls[list.highlighted.unwrap_or(0)];
            self.complete_goal_control(control);
            return Action::None;
        }
        if self
            .highlighted_command()
            .is_some_and(|command| command.effect == CommandEffect::Goal)
        {
            self.input.set_text(&format!("/{GOAL_COMMAND} "));
            self.refresh_command_menu(true);
            return Action::None;
        }
        self.run_selected_command()
    }

    /// Enter on the open band: on the `/goal ` list, the highlighted
    /// control runs — or, with none, the draft as typed (`/goal ` shows the
    /// goal); on the palette, the highlighted command.
    pub(super) fn enter_command_menu(&mut self) -> Action {
        if let Some(list) = self.goal_list() {
            if let Some(index) = list.highlighted {
                self.complete_goal_control(list.controls[index]);
            }
            return self.submit_goal_draft();
        }
        if self.highlighted_command().is_some() {
            self.run_selected_command()
        } else {
            // A query that matches nothing isn't a message — swallow Enter
            // rather than submitting the literal "/typo".
            Action::None
        }
    }

    /// Whether the `/goal ` list is what the open band shows.
    pub(super) fn goal_list_open(&self) -> bool {
        self.goal_list().is_some()
    }

    /// Put `control`'s word in place of the draft's argument, keeping
    /// `/goal` as typed, and re-derive the list over it.
    fn complete_goal_control(&mut self, control: GoalControl) {
        let text = self.input.text();
        let Some(word) = goal_argument(text) else {
            return;
        };
        let head = text[..text.len() - word.len()].to_string();
        self.input.set_text(&format!("{head}{}", control.word()));
        self.refresh_command_menu(false);
    }

    // ===== the command =====

    /// Whether the draft is a `/goal` command — never in shell mode, where
    /// the draft is a literal command line.
    pub(super) fn is_goal_draft(&self) -> bool {
        !self.shell_mode && parse_goal_command(self.input.text()).is_some()
    }

    /// Enter on a `/goal` draft: run it, mid-turn too — it is a command,
    /// never a message. A draft refused for what it says (an objective too
    /// long, an agent's view) stays in the composer; any other is consumed
    /// and recorded for ↑ like a sent message.
    pub(super) fn submit_goal_draft(&mut self) -> Action {
        if self.agent_view.is_some() {
            return Action::Toast(GOAL_AGENT_VIEW_NOTICE.to_string());
        }
        // What the draft says, a large paste spliced in, before it is taken.
        let draft = crate::paste::expand_pastes(self.input.text(), &self.pasted);
        if let Some(GoalCommand::Set(objective)) = parse_goal_command(&draft)
            && objective.chars().count() > MAX_OBJECTIVE_CHARS
        {
            return Action::Toast(format!(
                "Can't set the goal: the objective is over {MAX_OBJECTIVE_CHARS} characters"
            ));
        }
        let text = self.take_input();
        self.input_history.record(&text);
        self.command_menu = None;
        self.goal_list_dismissed = None;
        self.file_search = None;
        self.skill_picker = None;
        match parse_goal_command(&text) {
            Some(command) => self.goal_command(command),
            None => Action::None,
        }
    }

    /// Run a `/goal` command. See `docs/slash-commands/goal.md` *The
    /// command*.
    pub(super) fn goal_command(&mut self, command: GoalCommand) -> Action {
        if self.agent_view.is_some() {
            return Action::Toast(GOAL_AGENT_VIEW_NOTICE.to_string());
        }
        match command {
            GoalCommand::Show => match &self.goal {
                Some(goal) => Action::Notice(self.goal_summary(goal)),
                None => Action::Toast(GOAL_UNSET_NOTICE.to_string()),
            },
            GoalCommand::Set(objective) => self.set_goal(objective),
            GoalCommand::Control(GoalControl::Clear) => self.clear_goal(),
            GoalCommand::Control(GoalControl::Edit) => self.open_goal_editor(),
            GoalCommand::Control(GoalControl::Pause) => self.pause_goal(),
            GoalCommand::Control(GoalControl::Resume) => self.resume_goal(),
        }
    }

    /// The goal's summary — codex's lines, as a notice: the objective, the
    /// status, what it has spent, and the commands it takes.
    fn goal_summary(&self, goal: &Goal) -> String {
        let mut lines = vec![
            "Goal".to_string(),
            format!("Status: {}", goal.status.label()),
            format!("Objective: {}", goal.objective),
            format!("Time used: {}", format_elapsed(self.goal_seconds(goal))),
            format!("Tokens used: {}", tokens(goal.tokens_used)),
        ];
        if let Some(budget) = goal.token_budget {
            lines.push(format!("Token budget: {}", tokens(budget)));
        }
        lines.push(String::new());
        lines.push(format!("Commands: {}", summary_commands(goal.status)));
        lines.join("\n")
    }

    /// The time `goal` has used, the running turn's included while it
    /// counts toward it — what the summary and the footer show.
    #[must_use]
    pub fn goal_seconds(&self, goal: &Goal) -> u64 {
        let live = self
            .status
            .as_ref()
            .filter(|_| self.goal_turns.accounting == Some(goal.id))
            .map_or(0, |status| status.elapsed.as_secs());
        goal.seconds_used.saturating_add(live)
    }

    /// `/goal <objective>`: a new goal — asked first over an unfinished one.
    fn set_goal(&mut self, objective: String) -> Action {
        if self
            .goal
            .as_ref()
            .is_some_and(|goal| goal.status.is_unfinished())
        {
            self.open_goal_page(GoalPage::Replace(GoalReplace {
                objective,
                selected: 0,
            }));
            return Action::OpenGoalPage;
        }
        self.start_goal(objective)
    }

    /// Make `objective` the goal, afresh: a new id, nothing spent, active.
    fn start_goal(&mut self, objective: String) -> Action {
        let id = self.goal_next_id;
        self.goal_next_id = id.saturating_add(1);
        let notice = format!("Goal set: {objective}");
        self.goal = Some(Goal::new(id, objective, None));
        self.goal_turns.idle = 0;
        self.goal_changed(notice)
    }

    /// `/goal pause`: an active goal stops being worked on.
    fn pause_goal(&mut self) -> Action {
        let Some(goal) = self.goal.as_mut() else {
            return Action::Toast(GOAL_UNSET_NOTICE.to_string());
        };
        if goal.status != GoalStatus::Active {
            return Action::Toast(control_refusal("pause", goal.status, GoalStatus::Paused));
        }
        goal.status = GoalStatus::Paused;
        self.goal_changed(GOAL_PAUSED_NOTICE.to_string())
    }

    /// `/goal resume`: a paused, stalled or achieved goal is active again —
    /// unless its budget is spent — with a fresh count of idle turns.
    fn resume_goal(&mut self) -> Action {
        let Some(goal) = self.goal.as_mut() else {
            return Action::Toast(GOAL_UNSET_NOTICE.to_string());
        };
        if goal.status == GoalStatus::Active {
            return Action::Toast(control_refusal("resume", goal.status, GoalStatus::Active));
        }
        if goal.budget_spent() {
            return Action::Toast("Can't resume the goal: it used its token budget".to_string());
        }
        goal.resume();
        self.goal_turns.idle = 0;
        self.goal_changed(GOAL_RESUMED_NOTICE.to_string())
    }

    /// `/goal clear`.
    fn clear_goal(&mut self) -> Action {
        if self.goal.take().is_none() {
            return Action::Toast(GOAL_CLEAR_NONE_NOTICE.to_string());
        }
        self.goal_turns.idle = 0;
        self.goal_changed(GOAL_CLEARED_NOTICE.to_string())
    }

    /// The user changed the goal: a goal turn is due if it is active now,
    /// and the loop commits `notice`.
    fn goal_changed(&mut self, notice: String) -> Action {
        self.goal_turns.due = self
            .goal
            .as_ref()
            .is_some_and(|goal| goal.status == GoalStatus::Active);
        Action::GoalChanged(notice)
    }

    // ===== the pages =====

    /// Open a goal page. Abandons the bands that share the composer and a
    /// primed backtrack — every page's open rule.
    fn open_goal_page(&mut self, page: GoalPage) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.goal_page = Some(page);
    }

    /// `/goal edit`: the editor over the objective, the caret at its end.
    pub(super) fn open_goal_editor(&mut self) -> Action {
        let Some(goal) = &self.goal else {
            return Action::Toast(GOAL_UNSET_NOTICE.to_string());
        };
        let field = TextArea::from_text(&goal.objective);
        self.open_goal_page(GoalPage::Edit(GoalEditor { field }));
        Action::OpenGoalPage
    }

    /// Close the goal page; the composer returns.
    pub fn close_goal_page(&mut self) {
        self.goal_page = None;
    }

    /// The highlighted answer of *Replace goal?*, if it is open.
    #[must_use]
    pub fn highlighted_replace_choice(&self) -> Option<ReplaceChoice> {
        match &self.goal_page {
            Some(GoalPage::Replace(page)) => ReplaceChoice::ALL.get(page.selected).copied(),
            _ => None,
        }
    }

    /// Keys while a goal page is open — it owns every key (routed at the
    /// top of [`on_key`](App::on_key)). Ctrl+C closes either page without a
    /// change.
    pub(super) fn on_key_goal_page(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_goal_page();
            return Action::CloseGoalPage;
        }
        match self.goal_page {
            Some(GoalPage::Replace(_)) => self.on_key_goal_replace(key),
            Some(GoalPage::Edit(_)) => self.on_key_goal_editor(key),
            None => Action::None,
        }
    }

    /// *Replace goal?*'s keys — the `/archive` confirmation's grammar: ↑/↓
    /// wrap, Home/End jump, a digit picks its row, Enter the highlighted
    /// one, Esc keeps.
    fn on_key_goal_replace(&mut self, key: KeyEvent) -> Action {
        let len = ReplaceChoice::ALL.len();
        let Some(GoalPage::Replace(page)) = self.goal_page.as_mut() else {
            return Action::None;
        };
        let picked = match key.code {
            KeyCode::Up => {
                page.selected = wrap_step(page.selected, len, -1);
                None
            }
            KeyCode::Down => {
                page.selected = wrap_step(page.selected, len, 1);
                None
            }
            KeyCode::Home => {
                page.selected = 0;
                None
            }
            KeyCode::End => {
                page.selected = len - 1;
                None
            }
            KeyCode::Enter => ReplaceChoice::ALL.get(page.selected).copied(),
            KeyCode::Char(c @ '1'..='9')
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                ReplaceChoice::ALL
                    .get((c as usize) - ('1' as usize))
                    .copied()
            }
            KeyCode::Esc => Some(ReplaceChoice::Keep),
            _ => None,
        };
        match picked {
            Some(ReplaceChoice::Keep) => {
                self.close_goal_page();
                Action::CloseGoalPage
            }
            Some(ReplaceChoice::Replace) => {
                let objective = std::mem::take(&mut page.objective);
                self.close_goal_page();
                self.start_goal(objective)
            }
            None => Action::None,
        }
    }

    /// *Edit goal*'s keys — the `/secrets` form's field grammar: typing and
    /// the editing keys change the field (up to [`MAX_OBJECTIVE_CHARS`]),
    /// Shift+Enter, Alt+Enter or Ctrl+J breaks a line, Ctrl+U empties it,
    /// Enter saves, Esc goes back.
    fn on_key_goal_editor(&mut self, key: KeyEvent) -> Action {
        let Some(GoalPage::Edit(editor)) = self.goal_page.as_mut() else {
            return Action::None;
        };
        let field = &mut editor.field;
        let room = field.text().chars().count() < MAX_OBJECTIVE_CHARS;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let text = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
        match key.code {
            KeyCode::Esc => {
                self.close_goal_page();
                return Action::CloseGoalPage;
            }
            KeyCode::Enter
                if key
                    .modifiers
                    .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT) =>
            {
                if room {
                    field.insert_newline();
                }
            }
            KeyCode::Char('j') if ctrl => {
                if room {
                    field.insert_newline();
                }
            }
            KeyCode::Enter => return self.save_goal_edit(),
            KeyCode::Char('u') if ctrl => field.clear(),
            KeyCode::Char(c) if text => {
                if room {
                    field.insert_char(c);
                }
            }
            KeyCode::Backspace => field.delete_backward(),
            KeyCode::Delete => field.delete_forward(),
            KeyCode::Left => field.move_left(),
            KeyCode::Right => field.move_right(),
            KeyCode::Up => field.move_up(),
            KeyCode::Down => field.move_down(),
            KeyCode::Home => field.move_home(),
            KeyCode::End => field.move_end(),
            _ => {}
        }
        Action::None
    }

    /// Enter on *Edit goal*: a non-empty objective replaces the goal's; the
    /// status and what it has spent stay, except that a budget-limited or
    /// achieved goal is active again (codex's `edited_goal_status`).
    fn save_goal_edit(&mut self) -> Action {
        let Some(GoalPage::Edit(editor)) = &self.goal_page else {
            return Action::None;
        };
        let objective = editor.field.text().trim().to_string();
        if objective.is_empty() {
            return Action::None;
        }
        let objective = self.redact_typed(objective);
        self.close_goal_page();
        let Some(goal) = self.goal.as_mut() else {
            return Action::CloseGoalPage;
        };
        goal.objective.clone_from(&objective);
        if matches!(
            goal.status,
            GoalStatus::BudgetLimited | GoalStatus::Complete
        ) {
            goal.status = GoalStatus::Active;
        }
        self.goal_changed(format!("Goal updated: {objective}"))
    }

    /// A bracketed paste while a goal page is open: into the editor's field
    /// up to the limit, its line breaks normalized; *Replace goal?* has no
    /// field, so it takes nothing — never the composer underneath.
    pub(super) fn paste_into_goal_page(&mut self, pasted: &str) {
        let Some(GoalPage::Edit(editor)) = self.goal_page.as_mut() else {
            return;
        };
        let room = MAX_OBJECTIVE_CHARS.saturating_sub(editor.field.text().chars().count());
        let text: String = pasted
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .chars()
            .take(room)
            .collect();
        editor.field.insert_str(&text);
    }

    // ===== goal turns =====

    /// A turn begins (`begin_stream`): it is the goal turn just handed out
    /// or the user's, and its time counts toward the goal it begins with
    /// while that is active or budget-limited.
    pub(super) fn goal_turn_began(&mut self) {
        let turns = &mut self.goal_turns;
        turns.automatic = std::mem::take(&mut turns.pending);
        turns.accounting = self
            .goal
            .as_ref()
            .filter(|goal| goal.status.is_accounted())
            .map(|goal| goal.id);
        turns.start = self.history.len();
    }

    /// A usage frame: the uncached input and the output count toward the
    /// goal while it is worked on (codex's metric).
    pub(super) fn goal_spent(&mut self, usage: &crate::stream::TokenUsage) {
        if let Some(goal) = self.goal.as_mut() {
            let uncached = usage.input.saturating_sub(usage.cached);
            goal.spend(uncached.saturating_add(usage.output));
        }
    }

    /// A model turn finished normally, `elapsed_secs` long: its time counts,
    /// and an active goal is due its next turn — unless this was the
    /// [`IDLE_GOAL_TURNS_LIMIT`]th goal turn in a row to call no tool,
    /// which stalls it.
    pub(super) fn goal_turn_finished(&mut self, elapsed_secs: u64) {
        let start = self.goal_turns.start.min(self.history.len());
        let worked = self.history[start..].iter().any(is_goal_work);
        let turns = &mut self.goal_turns;
        let automatic = std::mem::take(&mut turns.automatic);
        let accounting = turns.accounting.take();
        turns.idle = if automatic && !worked {
            turns.idle.saturating_add(1)
        } else {
            0
        };
        turns.due = false;
        let Some(goal) = self.goal.as_mut() else {
            return;
        };
        if accounting == Some(goal.id) {
            goal.seconds_used = goal.seconds_used.saturating_add(elapsed_secs);
        }
        if goal.status != GoalStatus::Active {
            return;
        }
        if turns.idle >= IDLE_GOAL_TURNS_LIMIT {
            goal.status = GoalStatus::Blocked;
            turns.idle = 0;
        } else {
            turns.due = true;
        }
    }

    /// A turn ended early — `failed` (the backend's error) or interrupted —
    /// `elapsed_secs` into it: its time counts, nothing is due, and a
    /// failure stalls an active goal.
    pub(super) fn goal_turn_cut(&mut self, elapsed_secs: u64, failed: bool) {
        let turns = &mut self.goal_turns;
        turns.automatic = false;
        turns.due = false;
        turns.idle = 0;
        let accounting = turns.accounting.take();
        let Some(goal) = self.goal.as_mut() else {
            return;
        };
        if accounting == Some(goal.id) {
            goal.seconds_used = goal.seconds_used.saturating_add(elapsed_secs);
        }
        if failed && goal.status == GoalStatus::Active {
            goal.status = GoalStatus::Blocked;
        }
    }

    /// The goal turn due now, if one is: its continuation note, which the
    /// loop records (as a cell-less [`HookNote`] labelled
    /// [`GOAL_NOTE_LABEL`]) and starts a turn on. Handed out once; `None`
    /// unless a turn is due and the goal is active.
    pub fn take_goal_continuation(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.goal_turns.due) {
            return None;
        }
        let goal = self
            .goal
            .as_ref()
            .filter(|goal| goal.status == GoalStatus::Active)?;
        self.goal_turns.pending = true;
        Some(continuation_note(goal))
    }

    /// Esc stopped a turn: an active goal pauses, so the next message the
    /// user sends is not followed by goal work they did not ask for (codex's
    /// TUI). `true` when it did — the loop commits [`GOAL_PAUSED_NOTICE`].
    pub fn pause_goal_for_interrupt(&mut self) -> bool {
        let Some(goal) = self
            .goal
            .as_mut()
            .filter(|goal| goal.status == GoalStatus::Active)
        else {
            return false;
        };
        goal.status = GoalStatus::Paused;
        self.goal_turns.due = false;
        true
    }

    // ===== the tools' copy =====

    /// The goal as the model's goal tools work on it — the loop hands it to
    /// the shared [`crate::goal::GoalRegistry`] whenever it changes here.
    #[must_use]
    pub fn goal_slot(&self) -> GoalSlot {
        GoalSlot {
            goal: self.goal.clone(),
            next_id: self.goal_next_id,
        }
    }

    /// Take back what a goal tool call left in `slot`: the status the model
    /// set on this goal (what the app counted stands), or a goal the model
    /// created — one with an id this app never handed out. A slot older
    /// than the user's latest change never undoes it.
    pub fn adopt_goal(&mut self, slot: GoalSlot) {
        let fresh = slot
            .goal
            .as_ref()
            .is_some_and(|theirs| theirs.id >= self.goal_next_id);
        self.goal_next_id = self.goal_next_id.max(slot.next_id);
        let Some(theirs) = slot.goal else {
            return;
        };
        match self.goal.as_mut() {
            Some(ours) if ours.id == theirs.id => ours.status = theirs.status,
            _ if fresh => {
                self.goal_turns.idle = 0;
                self.goal = Some(theirs);
            }
            _ => {}
        }
    }

    /// Bring back the goal a reopened session recorded: an active goal
    /// comes back paused — reopening a session never spends tokens on its
    /// own — and ids move past it.
    pub fn restore_goal(&mut self, goal: Option<Goal>) {
        self.goal_turns = GoalTurns::default();
        self.goal_page = None;
        self.goal = goal.map(|mut goal| {
            if goal.status == GoalStatus::Active {
                goal.status = GoalStatus::Paused;
            }
            goal
        });
        if let Some(goal) = &self.goal {
            self.goal_next_id = self.goal_next_id.max(goal.id.saturating_add(1));
        }
    }

    /// `/clear` (and `/archive`): the goal goes with the conversation.
    pub(super) fn drop_goal(&mut self) {
        self.goal = None;
        self.goal_page = None;
        self.goal_list_dismissed = None;
        self.goal_turns = GoalTurns::default();
    }
}
