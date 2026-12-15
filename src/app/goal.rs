//! `/goal`'s [`App`](super::App) state: the conversation's goal, the
//! argument band that offers `clear`, `edit`, `pause` and `resume` while the
//! caret sits in `/goal`'s first word, the command's forms with their
//! notices and toasts, and the two pages — the replace confirmation
//! (`/archive`'s shape) and the edit form. See `docs/slash-commands/goal.md`.
//!
//! The band is the `$` skill band's sibling ([`super::skill_picker`]), but
//! codex's argument popup in behaviour: whether it shows is **derived** from
//! the draft and the caret on every call, so no edit site has to refresh
//! it; only the highlight and an Esc's dismissal are state.

use std::fmt::Write as _;

use super::*;

use crate::goal::{Goal, GoalChange, GoalStatus, MAX_OBJECTIVE_CHARS};

/// The command the band and the composer's Enter read.
const GOAL_COMMAND: &str = "/goal";

/// The toast a bare `/goal` answers with when there is no goal.
pub const GOAL_NONE_NOTICE: &str = "No goal is set — /goal <objective> starts one";
/// The toast `/goal clear` answers with when there is no goal.
pub const GOAL_CLEAR_NONE_NOTICE: &str = "No goal to clear";
/// The toast an objective past [`MAX_OBJECTIVE_CHARS`] is refused with.
pub const GOAL_TOO_LONG_NOTICE: &str = "Can't set goal: the objective is over 4000 characters";
/// The toast the edit page refuses a blank objective with.
pub const GOAL_EDIT_EMPTY_NOTICE: &str = "Can't save: the objective is empty";
/// The notice `/goal clear` commits.
pub const GOAL_CLEARED_NOTICE: &str = "Goal cleared";
/// The label of a continuation turn's note — what Ctrl+O shows it under.
pub const GOAL_NOTE_LABEL: &str = "Goal";

/// Continuation turns in a row that may do nothing before the goal is
/// left blocked: a loop that only spins spends tokens and gets nowhere.
const MAX_EMPTY_CONTINUATIONS: u8 = 3;

/// How much of the objective a notice quotes before it cuts on `…`: the
/// whole objective is the model's in every continuation prompt, and the
/// user typed it.
const NOTICE_OBJECTIVE_CHARS: usize = 200;

/// One word the band offers: codex's `GOAL_CONTROLS`, each with what it
/// does — the `$` band's description column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoalControl {
    /// The word, as typed after `/goal `.
    pub name: &'static str,
    /// What it does, dim beside it.
    pub description: &'static str,
}

/// The four control words, in codex's order — static and blind to the
/// goal's state, as codex's are: the summary's `Commands:` line and the
/// strip are where the state shows.
pub const GOAL_CONTROLS: &[GoalControl] = &[
    GoalControl {
        name: "clear",
        description: "Remove the goal",
    },
    GoalControl {
        name: "edit",
        description: "Change the objective",
    },
    GoalControl {
        name: "pause",
        description: "Stop starting turns for the goal",
    },
    GoalControl {
        name: "resume",
        description: "Start working on the goal again",
    },
];

/// What a `/goal` draft asks for ([`parse_goal_command`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalCommand {
    /// Bare `/goal`: commit the goal's summary.
    Summary,
    /// `/goal <objective>`: set the goal, asking first over an unfinished one.
    Set(String),
    /// `/goal clear`: remove the goal.
    Clear,
    /// `/goal edit`: open the objective in the edit form.
    Edit,
    /// `/goal pause`: stop continuation turns.
    Pause,
    /// `/goal resume`: make the goal active again.
    Resume,
}

/// The `/goal` command `text` holds, if it is one: `/goal` at the very
/// start, then the end of the text or whitespace. The argument is trimmed;
/// a control word counts only when it is the **whole** argument, case
/// ignored (codex's rule), so `/goal pause the build` is an objective.
#[must_use]
pub fn parse_goal_command(text: &str) -> Option<GoalCommand> {
    let rest = text.strip_prefix(GOAL_COMMAND)?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    let argument = rest.trim();
    Some(match argument.to_lowercase().as_str() {
        "" => GoalCommand::Summary,
        "clear" => GoalCommand::Clear,
        "edit" => GoalCommand::Edit,
        "pause" => GoalCommand::Pause,
        "resume" => GoalCommand::Resume,
        _ => GoalCommand::Set(argument.to_string()),
    })
}

/// The byte range of a `/goal ` draft's first argument word when the caret
/// is in it, its end included: `/goal`, then at least one space or tab,
/// then the word up to the next whitespace. `None` anywhere else, so the
/// band never covers an objective's later words.
fn goal_token(text: &str, cursor: usize) -> Option<Range<usize>> {
    let rest = text.strip_prefix(GOAL_COMMAND)?;
    let argument = rest.trim_start_matches([' ', '\t']);
    if argument.len() == rest.len() {
        return None;
    }
    let start = text.len() - argument.len();
    let end = start + argument.find(char::is_whitespace).unwrap_or(argument.len());
    (start..=end).contains(&cursor).then_some(start..end)
}

/// The `/goal ` band's state. Whether it shows is derived
/// ([`App::goal_band_active`]); this keeps only what the user did to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoalBand {
    /// The highlighted control, an index into the matches for `query`.
    selected: usize,
    /// The typed prefix the highlight was moved under: a different prefix
    /// starts the highlight over at the top.
    query: String,
    /// The whole draft as it stood when Esc closed the band or Tab
    /// completed a word: the band stays shut until the draft changes
    /// (codex's dismissed token).
    dismissed: Option<String>,
}

/// The running turn's bill to the goal (`App::goal_turn`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GoalTurn {
    /// A continuation turn the app started, not one the user did: only
    /// these count toward the empty-turn guard.
    automatic: bool,
    /// `history.len()` when the turn began: what follows is the turn's.
    history_start: usize,
    /// How much of the turn's time is settled — charged to the goal, or
    /// skipped while it was paused. Never moves back.
    billed: Duration,
}

/// How a turn charged to the goal ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GoalTurnEnd {
    /// It ran to its end.
    Finished,
    /// Esc or Ctrl+C stopped it.
    Interrupted,
    /// The backend failed it.
    Failed,
}

/// The replace page's two answers, the safe one first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalReplaceChoice {
    /// Keep the current goal: the page closes and nothing changes.
    Keep,
    /// Replace it with the new objective, its usage starting over.
    Replace,
}

impl GoalReplaceChoice {
    /// The rows, in order: Keep first, so an Enter straight away keeps the
    /// goal (the confirmation family's rule).
    pub const ALL: [Self; 2] = [Self::Keep, Self::Replace];

    /// The row's label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Keep => "Keep current goal",
            Self::Replace => "Replace goal",
        }
    }
}

/// An open `/goal` page; `None` on [`App::goal_page`] when closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalPage {
    /// `Replace goal?`: `/goal <objective>` over an unfinished goal.
    Replace {
        /// The objective waiting on the answer.
        objective: String,
        /// Index of the highlighted answer in [`GoalReplaceChoice::ALL`].
        selected: usize,
    },
    /// `Edit goal`: the objective in a field of its own.
    Edit {
        /// The objective being edited.
        field: TextArea,
    },
}

impl GoalPage {
    /// The objective a replace page asks about.
    #[must_use]
    pub fn replacement(&self) -> Option<&str> {
        match self {
            Self::Replace { objective, .. } => Some(objective),
            Self::Edit { .. } => None,
        }
    }

    /// The edit page's field.
    #[must_use]
    pub const fn field(&self) -> Option<&TextArea> {
        match self {
            Self::Edit { field } => Some(field),
            Self::Replace { .. } => None,
        }
    }
}

/// The objective as a notice or a page quotes it: its whitespace runs
/// (newlines included) made single spaces, cut on `…` against its word
/// past 200 characters.
#[must_use]
pub fn goal_objective_excerpt(objective: &str) -> String {
    let flat = objective.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= NOTICE_OBJECTIVE_CHARS {
        return flat;
    }
    let cut: String = flat.chars().take(NOTICE_OBJECTIVE_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// A token count as the app writes it (`38.2k`).
fn tokens(count: u64) -> String {
    format_token_count(usize::try_from(count).unwrap_or(usize::MAX))
}

/// The goal named: `Goal active · "Ship it"`.
fn goal_title(goal: &Goal) -> String {
    format!(
        "Goal {} · \"{}\"",
        goal.status.label(),
        goal_objective_excerpt(&goal.objective)
    )
}

/// The notice a change of the goal commits: `goal_title`, then the time
/// spent once there is some, then the tokens against the budget when it
/// has one — `Goal paused · "Ship it" · 4m 10s · 1.5k/80k tokens`.
#[must_use]
pub fn goal_headline(goal: &Goal) -> String {
    let mut line = goal_title(goal);
    if goal.time_used_seconds > 0 {
        let _ = write!(line, " · {}", format_elapsed(goal.time_used_seconds));
    }
    if let Some(budget) = goal.token_budget {
        let _ = write!(
            line,
            " · {}/{} tokens",
            tokens(goal.tokens_used),
            tokens(budget)
        );
    }
    line
}

/// What bare `/goal` commits: the goal, what it has spent, and the forms
/// of the command that apply to its status (codex's summary).
#[must_use]
pub fn goal_summary(goal: &Goal) -> String {
    let mut usage = format!(
        "Time used: {} · Tokens used: {}",
        format_elapsed(goal.time_used_seconds),
        tokens(goal.tokens_used)
    );
    if let Some(budget) = goal.token_budget {
        let _ = write!(usage, " · Token budget: {}", tokens(budget));
    }
    let commands: &[&str] = match goal.status {
        GoalStatus::Active => &["edit", "pause", "clear"],
        GoalStatus::Paused | GoalStatus::Blocked => &["edit", "resume", "clear"],
        GoalStatus::BudgetLimited | GoalStatus::Complete => &["edit", "clear"],
    };
    let commands = commands
        .iter()
        .map(|word| format!("{GOAL_COMMAND} {word}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{}\n{usage}\nCommands: {commands}", goal_title(goal))
}

impl App {
    /// The conversation's goal, if one is set.
    #[must_use]
    pub const fn goal(&self) -> Option<&Goal> {
        self.goal.as_ref()
    }

    // ----- the argument band -----

    /// The band's token and the typed prefix: the draft's `/goal` first
    /// word under the caret and the part of it before the caret. `None` in
    /// `!` shell mode, where the draft is a shell command, and while an Esc
    /// or a completion keeps the band shut over this very draft.
    fn goal_band_query(&self) -> Option<&str> {
        if self.shell_mode {
            return None;
        }
        let text = self.input.text();
        if self.goal_band.dismissed.as_deref() == Some(text) {
            return None;
        }
        let token = goal_token(text, self.input.cursor())?;
        text.get(token.start..self.input.cursor())
    }

    /// The controls the band offers for the draft as it stands: every word
    /// the typed prefix starts, case ignored. Empty when the band is shut.
    #[must_use]
    pub fn goal_band_matches(&self) -> Vec<&'static GoalControl> {
        let Some(query) = self.goal_band_query() else {
            return Vec::new();
        };
        let query = query.to_lowercase();
        GOAL_CONTROLS
            .iter()
            .filter(|control| control.name.starts_with(&query))
            .collect()
    }

    /// Is the band showing? Only while the caret is in `/goal`'s first
    /// word and the word so far starts a control: with no match the band
    /// closes, so typing an objective is never covered (codex's rule).
    #[must_use]
    pub fn goal_band_active(&self) -> bool {
        !self.goal_band_matches().is_empty()
    }

    /// How many characters of each offered name the user has typed: the
    /// band bolds them, the palette's matched-prefix dress.
    #[must_use]
    pub fn goal_band_typed(&self) -> usize {
        self.goal_band_query()
            .map_or(0, |query| query.chars().count())
    }

    /// The highlighted control's index into [`App::goal_band_matches`]:
    /// where ↑/↓ left it while the prefix is the one it was moved under,
    /// else the top.
    #[must_use]
    pub fn goal_band_selected(&self) -> usize {
        let len = self.goal_band_matches().len();
        match self.goal_band_query() {
            Some(query) if len > 0 && query == self.goal_band.query => {
                self.goal_band.selected.min(len - 1)
            }
            _ => 0,
        }
    }

    /// Forget an Esc's dismissal once the draft has moved on from it, so a
    /// later draft that happens to read the same opens the band again.
    /// Run at the start of each composer key, before the key edits.
    pub(super) fn forget_stale_goal_dismissal(&mut self) {
        if self
            .goal_band
            .dismissed
            .as_deref()
            .is_some_and(|text| text != self.input.text())
        {
            self.goal_band.dismissed = None;
        }
    }

    /// ↑/↓ over the offered words, wrapping at the ends (`wrap_step`).
    pub(super) fn move_goal_selection(&mut self, delta: isize) {
        let len = self.goal_band_matches().len();
        let selected = wrap_step(self.goal_band_selected(), len, delta);
        let query = self.goal_band_query().unwrap_or_default().to_string();
        self.goal_band.selected = selected;
        self.goal_band.query = query;
    }

    /// Esc: shut the band over this draft.
    pub(super) fn dismiss_goal_band(&mut self) {
        self.goal_band.dismissed = Some(self.input.text().to_string());
    }

    /// Tab: replace the whole first word with the highlighted control, the
    /// caret after it and no space added (codex's completion), and keep the
    /// band shut over the completed word.
    pub(super) fn accept_goal_control(&mut self) -> Action {
        let Some(control) = self
            .goal_band_matches()
            .get(self.goal_band_selected())
            .copied()
        else {
            return Action::None;
        };
        if let Some(token) = goal_token(self.input.text(), self.input.cursor()) {
            self.input.replace_range(token, control.name);
        }
        self.dismiss_goal_band();
        Action::None
    }

    /// The palette's Tab on the `/goal` row: complete the draft to
    /// `/goal `, which opens the band (codex completes rather than runs a
    /// command that takes arguments).
    pub(super) fn complete_goal_command(&mut self) -> Action {
        self.command_menu = None;
        self.input.set_text(&format!("{GOAL_COMMAND} "));
        Action::None
    }

    // ----- the command -----

    /// Is the draft a `/goal` command the composer should run rather than
    /// send? Never in `!` shell mode, where it is a shell command.
    pub(super) fn draft_is_goal_command(&self) -> bool {
        !self.shell_mode && parse_goal_command(self.input.text()).is_some()
    }

    /// Run the draft as `/goal`: take it (the large pastes spliced back,
    /// as a submit does), record it for ↑ recall, and act on it.
    pub(super) fn submit_goal_draft(&mut self) -> Action {
        let text = self.take_input();
        self.file_search = None;
        self.skill_picker = None;
        self.input_history.record(&text);
        match parse_goal_command(&text) {
            Some(command) => self.run_goal_command(command),
            None => Action::None,
        }
    }

    /// Act on one form of `/goal`. Works mid-turn: none of the forms
    /// interrupts a running turn.
    pub(super) fn run_goal_command(&mut self, command: GoalCommand) -> Action {
        match command {
            GoalCommand::Summary => match &self.goal {
                Some(goal) => Action::Notice(goal_summary(goal)),
                None => Action::Toast(GOAL_NONE_NOTICE.to_string()),
            },
            GoalCommand::Set(objective) => self.request_goal(objective),
            GoalCommand::Clear => {
                if self.goal.is_none() {
                    return Action::Toast(GOAL_CLEAR_NONE_NOTICE.to_string());
                }
                self.before_goal_change();
                self.goal = None;
                self.after_user_goal_change();
                Action::GoalChanged(GOAL_CLEARED_NOTICE.to_string())
            }
            GoalCommand::Edit => match &self.goal {
                Some(goal) => {
                    let field = TextArea::from_text(&goal.objective);
                    self.open_goal_page(GoalPage::Edit { field });
                    Action::None
                }
                None => Action::Toast("Can't edit: no goal is set".to_string()),
            },
            GoalCommand::Pause => match self.goal.as_ref().map(|goal| goal.status) {
                None => Action::Toast("Can't pause: no goal is set".to_string()),
                Some(GoalStatus::Active) => self.change_goal_status(GoalStatus::Paused),
                Some(GoalStatus::Paused) => {
                    Action::Toast("Can't pause: the goal is already paused".to_string())
                }
                Some(status) => {
                    Action::Toast(format!("Can't pause: the goal is {}", status.label()))
                }
            },
            GoalCommand::Resume => match self.goal.as_ref().map(|goal| goal.status) {
                None => Action::Toast("Can't resume: no goal is set".to_string()),
                Some(GoalStatus::Active) => {
                    Action::Toast("Can't resume: the goal is already active".to_string())
                }
                Some(_) => self.change_goal_status(GoalStatus::Active),
            },
        }
    }

    /// `/goal <objective>`: refused past the limit, asked first over a goal
    /// that is not complete, else set at once.
    fn request_goal(&mut self, objective: String) -> Action {
        if objective.chars().count() > MAX_OBJECTIVE_CHARS {
            return Action::Toast(GOAL_TOO_LONG_NOTICE.to_string());
        }
        if self
            .goal
            .as_ref()
            .is_some_and(|goal| goal.status != GoalStatus::Complete)
        {
            self.open_goal_page(GoalPage::Replace {
                objective,
                selected: 0,
            });
            return Action::None;
        }
        self.set_new_goal(&objective)
    }

    /// Make `objective` the goal, active and with nothing spent.
    fn set_new_goal(&mut self, objective: &str) -> Action {
        match Goal::new(objective) {
            Ok(goal) => {
                let notice = goal_headline(&goal);
                self.before_goal_change();
                self.goal = Some(goal);
                self.after_user_goal_change();
                Action::GoalChanged(notice)
            }
            Err(_) => Action::Toast(GOAL_TOO_LONG_NOTICE.to_string()),
        }
    }

    /// The user's pause or resume.
    fn change_goal_status(&mut self, status: GoalStatus) -> Action {
        if self.goal.is_none() {
            return Action::None;
        }
        self.before_goal_change();
        let Some(goal) = self.goal.as_mut() else {
            return Action::None;
        };
        goal.set_status(status);
        let notice = goal_headline(goal);
        self.after_user_goal_change();
        Action::GoalChanged(notice)
    }

    // ----- the pages -----

    /// Open a goal page over the composer, abandoning the bands it shares
    /// the composer with — every page's open rule.
    fn open_goal_page(&mut self, page: GoalPage) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.goal_page = Some(page);
    }

    /// The replace page's highlighted answer, if that page is open.
    #[must_use]
    pub fn highlighted_goal_choice(&self) -> Option<GoalReplaceChoice> {
        match self.goal_page.as_ref()? {
            GoalPage::Replace { selected, .. } => GoalReplaceChoice::ALL.get(*selected).copied(),
            GoalPage::Edit { .. } => None,
        }
    }

    /// Keys while a goal page is open: it owns every one (routed at the
    /// top of [`on_key`](App::on_key)). Ctrl+C closes either page.
    pub(super) fn on_key_goal_page(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.goal_page = None;
            return Action::None;
        }
        match self.goal_page {
            Some(GoalPage::Replace { .. }) => self.on_key_goal_replace(key),
            Some(GoalPage::Edit { .. }) => self.on_key_goal_edit(key),
            None => Action::None,
        }
    }

    /// The replace page — the `/archive` confirmation's grammar: ↑/↓ wrap,
    /// Home/End jump, a digit picks its row, Enter picks the highlighted
    /// one, Esc keeps the goal.
    fn on_key_goal_replace(&mut self, key: KeyEvent) -> Action {
        let len = GoalReplaceChoice::ALL.len();
        let Some(GoalPage::Replace { selected, .. }) = self.goal_page.as_mut() else {
            return Action::None;
        };
        let picked = match key.code {
            KeyCode::Up => {
                *selected = wrap_step(*selected, len, -1);
                None
            }
            KeyCode::Down => {
                *selected = wrap_step(*selected, len, 1);
                None
            }
            KeyCode::Home => {
                *selected = 0;
                None
            }
            KeyCode::End => {
                *selected = len - 1;
                None
            }
            KeyCode::Enter => GoalReplaceChoice::ALL.get(*selected).copied(),
            KeyCode::Char(c @ '1'..='9')
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                GoalReplaceChoice::ALL
                    .get((c as usize) - ('1' as usize))
                    .copied()
            }
            KeyCode::Esc => Some(GoalReplaceChoice::Keep),
            _ => None,
        };
        let Some(choice) = picked else {
            return Action::None;
        };
        let Some(GoalPage::Replace { objective, .. }) = self.goal_page.take() else {
            return Action::None;
        };
        match choice {
            GoalReplaceChoice::Keep => Action::None,
            GoalReplaceChoice::Replace => self.set_new_goal(&objective),
        }
    }

    /// The edit form: its field takes the typing; Enter saves, Alt+Enter,
    /// Shift+Enter or Ctrl+J break a line, Esc closes without saving.
    fn on_key_goal_edit(&mut self, key: KeyEvent) -> Action {
        let Some(GoalPage::Edit { field }) = self.goal_page.as_mut() else {
            return Action::None;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
        match key.code {
            KeyCode::Esc => {
                self.goal_page = None;
                return Action::None;
            }
            KeyCode::Enter
                if key
                    .modifiers
                    .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT) =>
            {
                field.insert_newline();
            }
            KeyCode::Char('j') if ctrl => field.insert_newline(),
            KeyCode::Enter => {
                let objective = field.text().trim().to_string();
                if objective.is_empty() {
                    return Action::Toast(GOAL_EDIT_EMPTY_NOTICE.to_string());
                }
                return self.save_goal_edit(&objective);
            }
            KeyCode::Char(c) if plain => field.insert_char(c),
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

    /// Save the edit form: the objective changes, the status and usage stay
    /// (a goal limited by budget or complete becomes active again, codex's
    /// rule — [`Goal::edit`]).
    fn save_goal_edit(&mut self, objective: &str) -> Action {
        if crate::goal::validate_objective(objective).is_err() {
            return Action::Toast(GOAL_TOO_LONG_NOTICE.to_string());
        }
        self.goal_page = None;
        if self.goal.is_none() {
            return Action::None;
        }
        self.before_goal_change();
        let Some(goal) = self.goal.as_mut() else {
            return Action::None;
        };
        if goal.edit(objective).is_err() {
            return Action::None;
        }
        let notice = goal_headline(goal);
        self.after_user_goal_change();
        Action::GoalChanged(notice)
    }

    /// A bracketed paste while the edit form is open: into its field, never
    /// the draft hidden under the page. The replace page has no field and
    /// swallows it.
    pub fn paste_into_goal_edit(&mut self, text: &str) {
        if let Some(GoalPage::Edit { field }) = self.goal_page.as_mut() {
            field.insert_str(text);
        }
    }

    // ----- accounting and the loop -----

    /// Bumped by every change to the goal, its usage included: the loop
    /// keeps the backend's copy ([`crate::goal::GoalRegistry`]) in step
    /// whenever it moves.
    #[must_use]
    pub const fn goal_revision(&self) -> u64 {
        self.goal_revision
    }

    /// The goal's time so far in whole seconds, the running turn's unbilled
    /// stretch included while the goal charges: what the strip's `Pursuing
    /// goal (…)` reads. Zero with no goal.
    #[must_use]
    pub fn goal_time_used(&self) -> u64 {
        let Some(goal) = self.goal.as_ref() else {
            return 0;
        };
        let running = match self.goal_turn.as_ref() {
            Some(turn) if goal.status.charges() => self
                .turn_elapsed()
                .as_secs()
                .saturating_sub(turn.billed.as_secs()),
            _ => 0,
        };
        goal.time_used_seconds.saturating_add(running)
    }

    /// How long the running turn has gone, by the status line's clock; zero
    /// between turns.
    pub(super) fn turn_elapsed(&self) -> Duration {
        self.status
            .as_ref()
            .map_or(Duration::ZERO, |status| status.elapsed)
    }

    /// Is a model turn running — one a goal can be charged for? A `!`
    /// shell turn is the user's own command, never the agent's work.
    fn model_turn_running(&self) -> bool {
        self.status.as_ref().is_some_and(|status| !status.shell)
    }

    /// Settle the running turn's time up to `elapsed`: what the bill hasn't
    /// covered is charged to a goal that charges and skipped by one that
    /// doesn't, and the bill moves to `elapsed` either way.
    fn bill_goal_time(&mut self, elapsed: Duration) {
        let (Some(turn), Some(goal)) = (self.goal_turn.as_mut(), self.goal.as_mut()) else {
            return;
        };
        let seconds = elapsed.as_secs().saturating_sub(turn.billed.as_secs());
        turn.billed = turn.billed.max(elapsed);
        if seconds > 0 && goal.status.charges() {
            goal.charge_time(seconds);
            self.goal_revision += 1;
        }
    }

    /// Before the goal or its status changes mid-turn: what the turn has
    /// spent so far is the goal's as it stood.
    fn before_goal_change(&mut self) {
        let elapsed = self.turn_elapsed();
        self.bill_goal_time(elapsed);
    }

    /// After the goal or its status changed: a goal that now charges adopts
    /// the running turn from this moment — never the stretch before it.
    fn after_goal_change(&mut self) {
        self.goal_revision += 1;
        let charges = self.goal.as_ref().is_some_and(|goal| goal.status.charges());
        if !(charges && self.model_turn_running()) {
            return;
        }
        let elapsed = self.turn_elapsed();
        let history_start = self.history.len();
        let turn = self.goal_turn.get_or_insert(GoalTurn {
            automatic: false,
            history_start,
            billed: elapsed,
        });
        turn.billed = turn.billed.max(elapsed);
    }

    /// [`after_goal_change`](App::after_goal_change) for a change the user
    /// made, which also starts the empty-turn count over.
    fn after_user_goal_change(&mut self) {
        self.goal_empty_turns = 0;
        self.after_goal_change();
    }

    /// A turn begins ([`App::begin_stream`]): charge it to the goal while
    /// the goal charges. A turn the user started starts the empty-turn
    /// count over.
    pub(super) fn open_goal_turn(&mut self) {
        let automatic = std::mem::take(&mut self.goal_continuation_pending);
        if !automatic {
            self.goal_empty_turns = 0;
        }
        let charges = self.goal.as_ref().is_some_and(|goal| goal.status.charges());
        self.goal_turn = charges.then_some(GoalTurn {
            automatic,
            history_start: self.history.len(),
            billed: Duration::ZERO,
        });
    }

    /// One round's usage ([`App::apply_usage`]): the input the provider
    /// didn't serve from cache, plus the output (codex's
    /// `input − cached + output`), charged to a goal that charges — which
    /// moves to budget limited once it reaches its budget.
    pub(super) fn charge_goal_tokens(&mut self, usage: &crate::stream::TokenUsage) {
        if self.goal_turn.is_none() {
            return;
        }
        let Some(goal) = self.goal.as_mut().filter(|goal| goal.status.charges()) else {
            return;
        };
        let tokens = usage
            .input
            .saturating_sub(usage.cached)
            .saturating_add(usage.output);
        if tokens > 0 {
            goal.charge_tokens(tokens);
            self.goal_revision += 1;
        }
    }

    /// Did the turn that began at `history_start` do anything — reply,
    /// think, call a tool or start an agent?
    fn goal_turn_did_something(&self, history_start: usize) -> bool {
        self.history
            .get(history_start..)
            .unwrap_or_default()
            .iter()
            .any(|item| match item {
                HistoryItem::Message(message) => message.role == Role::Assistant,
                HistoryItem::Tool(_)
                | HistoryItem::TaskCall(_)
                | HistoryItem::Reasoning(_)
                | HistoryItem::AgentGroup(_) => true,
                _ => false,
            })
    }

    /// A turn charged to the goal ended after `elapsed`: settle its time,
    /// then let the end move an active goal — a failure leaves it blocked,
    /// an interrupt pauses it (with a notice for the loop to commit,
    /// codex's TUI), and the third continuation in a row that did nothing
    /// leaves it blocked.
    pub(super) fn settle_goal_turn(&mut self, elapsed: Duration, end: GoalTurnEnd) {
        self.bill_goal_time(elapsed);
        let Some(turn) = self.goal_turn.take() else {
            return;
        };
        if self.goal.as_ref().map(|goal| goal.status) != Some(GoalStatus::Active) {
            return;
        }
        let next = match end {
            GoalTurnEnd::Failed => Some(GoalStatus::Blocked),
            GoalTurnEnd::Interrupted => Some(GoalStatus::Paused),
            GoalTurnEnd::Finished if turn.automatic => {
                if self.goal_turn_did_something(turn.history_start) {
                    self.goal_empty_turns = 0;
                    None
                } else {
                    self.goal_empty_turns = self.goal_empty_turns.saturating_add(1);
                    (self.goal_empty_turns >= MAX_EMPTY_CONTINUATIONS)
                        .then_some(GoalStatus::Blocked)
                }
            }
            GoalTurnEnd::Finished => None,
        };
        let (Some(status), Some(goal)) = (next, self.goal.as_mut()) else {
            return;
        };
        goal.set_status(status);
        if end == GoalTurnEnd::Interrupted {
            self.goal_notice = Some(goal_headline(goal));
        }
        self.goal_revision += 1;
    }

    /// The notice an interrupt that paused the goal left, once.
    pub fn take_goal_notice(&mut self) -> Option<String> {
        self.goal_notice.take()
    }

    /// A change the model made with a goal tool
    /// ([`crate::stream::StreamEvent::GoalUpdated`]), applied to the goal
    /// the user's commands change too. A goal it created lands only where
    /// there is none unfinished (the tool refused otherwise, against a copy
    /// that may lag); a status change settles the turn's time first.
    pub fn apply_goal_change(&mut self, change: GoalChange) {
        match change {
            GoalChange::Created(goal) => {
                if self
                    .goal
                    .as_ref()
                    .is_some_and(|goal| goal.status != GoalStatus::Complete)
                {
                    return;
                }
                self.before_goal_change();
                self.goal = Some(goal);
                self.goal_empty_turns = 0;
            }
            GoalChange::Status(status) => {
                if self.goal.is_none() {
                    return;
                }
                self.before_goal_change();
                if let Some(goal) = self.goal.as_mut() {
                    goal.set_status(status);
                }
            }
        }
        self.after_goal_change();
    }

    /// Should the loop start a continuation turn now? Only for an active
    /// goal, with nothing running, in a conversation this process owns.
    #[must_use]
    pub fn goal_wants_continuation(&self) -> bool {
        self.goal
            .as_ref()
            .is_some_and(|goal| goal.status == GoalStatus::Active)
            && !self.turn_active()
            && self.open_elsewhere.is_none()
    }

    /// Record a continuation turn's cause: the continuation prompt as a
    /// cell-less note the model reads verbatim ([`GOAL_NOTE_LABEL`] under
    /// Ctrl+O), marking the turn the loop starts next as the app's own.
    pub fn record_goal_continuation(&mut self) {
        let Some(goal) = self.goal.as_ref() else {
            return;
        };
        let prompt = crate::goal::continuation_prompt(goal);
        self.record_hook_note(GOAL_NOTE_LABEL, &prompt, None);
        self.goal_continuation_pending = true;
    }

    /// Put back the goal a resumed conversation recorded — an active one as
    /// **paused**, so that resuming never spends tokens the user didn't ask
    /// for — or none. Nothing of the turn bookkeeping survives.
    pub fn restore_goal(&mut self, goal: Option<Goal>) {
        self.goal = goal.map(|mut goal| {
            if goal.status == GoalStatus::Active {
                goal.set_status(GoalStatus::Paused);
            }
            goal
        });
        self.goal_turn = None;
        self.goal_empty_turns = 0;
        self.goal_continuation_pending = false;
        self.goal_notice = None;
        self.goal_revision += 1;
    }
}
