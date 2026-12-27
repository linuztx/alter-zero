//! `/cd` in the composer (`docs/sessions/cd.md`): what its palette row does,
//! when it has to wait, and the path it hands the loop. Whether the session
//! can go there is the loop's to find out ([`Action::ChangeDirectory`]), so
//! the draft holds the command until [`App::settle_cd`] takes it.

use super::*;
use crate::cd;

/// The toast `/cd` raises while a turn is active: a running turn would carry
/// on in the old directory.
pub const CD_BUSY_NOTICE: &str = "/cd is disabled while a task is in progress";

/// The toast `/cd` raises while a background shell or a subagent is running:
/// they run in this directory, and a move would have to kill them.
pub const CD_BACKGROUND_NOTICE: &str =
    "/cd is disabled while background shells or agents are running";

impl App {
    /// Is the draft the command, with or without a path? In shell mode it is
    /// a command line.
    pub(super) fn is_cd_command(&self) -> bool {
        !self.shell_mode && cd::argument(self.input.text()).is_some()
    }

    fn cd_refusal(&self) -> Option<Action> {
        self.move_refusal(CD_BUSY_NOTICE, CD_BACKGROUND_NOTICE)
            .map(|notice| Action::Toast(notice.to_string()))
    }

    /// Enter or Tab on the palette's row. Enter on the name typed in full
    /// runs it as it stands. One picked from the list is written in, for the
    /// path to be typed: going home at once would surprise whoever only
    /// meant to choose the command.
    pub(super) fn choose_cd(&mut self, key: KeyCode) -> Action {
        if key == KeyCode::Enter && self.is_cd_command() {
            self.command_menu = None;
            return self.run_cd_command();
        }
        self.input.set_text("/cd ");
        self.refresh_command_menu(/*had_query*/ true);
        Action::None
    }

    /// Enter on the command: the path as it was typed, a paste its own text.
    pub(super) fn run_cd_command(&mut self) -> Action {
        self.file_search = None;
        self.skill_picker = None;
        if let Some(refusal) = self.cd_refusal() {
            return refusal;
        }
        let typed = cd::argument(self.input.text()).unwrap_or_default();
        let typed = crate::paste::expand_pastes(typed, &self.pasted);
        Action::ChangeDirectory(typed.trim().to_string())
    }

    /// Tab on the command. Never queued behind a running turn: the queue
    /// holds messages, and its raw text would reach the model as one.
    pub(super) fn complete_cd(&self) -> Action {
        self.cd_refusal().unwrap_or(Action::None)
    }

    /// The command did its work: it leaves the draft, for the input history
    /// when it named a path. A bare one is kept no more than the palette's
    /// other commands are.
    pub fn settle_cd(&mut self) {
        let (command, _) = self.take_draft();
        let command = command.trim_end();
        if cd::argument(command).is_some_and(|typed| !typed.is_empty()) {
            self.input_history.record(command);
        }
    }
}
