//! `/cd` in the composer (`docs/sessions/cd.md`): what its palette row does,
//! the directories listed under its path, when it has to wait, and the path
//! it hands the loop. Whether the session can go there is the loop's to find
//! out ([`Action::ChangeDirectory`]), so the draft holds the command until
//! [`App::settle_cd`] takes it.

use super::*;
use crate::cd;

/// The toast `/cd` raises while a turn is active: a running turn would carry
/// on in the old directory.
pub const CD_BUSY_NOTICE: &str = "/cd is disabled while a task is in progress";

/// The toast `/cd` raises while a background shell or a subagent is running:
/// they run in this directory, and a move would have to kill them.
pub const CD_BACKGROUND_NOTICE: &str =
    "/cd is disabled while background shells or agents are running";

/// The directories listed under `/cd`'s path (`docs/sessions/cd.md` *The
/// directories under the path*).
#[derive(Debug, Clone, Default)]
pub(super) struct CdBand {
    /// The folder the path has reached, as it is typed.
    folder: String,
    /// Whether the loop has read `folder`. Until it has, the directories and
    /// the name begun are those of the folder before, so the band holds
    /// still for the moment a read takes.
    read: bool,
    names: Vec<String>,
    begun: String,
    /// The folder holds more directories than were read.
    truncated: bool,
    /// The row ↑/↓ moved to. Until they pick one, Enter goes where the path
    /// says.
    picked: Option<usize>,
    /// Esc put the band away, until the next edit.
    hidden: bool,
}

/// The band's rows: the directories the path can go on to, in order.
pub(crate) struct CdRows<'a> {
    pub(crate) names: Vec<&'a str>,
    pub(crate) picked: Option<usize>,
    pub(crate) truncated: bool,
}

impl App {
    /// The path typed so far, once a space after the command says that one
    /// follows.
    fn cd_path(&self) -> Option<&str> {
        let typed = cd::argument(self.input.text())?;
        (!typed.is_empty() && !self.shell_mode).then(|| typed.trim_start())
    }

    /// Keep the band in step with an edit, which brings back one that was put
    /// away and lets go of the row picked.
    pub(super) fn refresh_cd_band(&mut self) {
        let Some(path) = self.cd_path() else {
            self.cd_band = None;
            return;
        };
        let (folder, begun) = cd::split_name(path);
        let (folder, begun) = (folder.to_string(), begun.to_string());
        let band = self.cd_band.get_or_insert_default();
        if band.folder != folder {
            band.folder = folder;
            band.read = false;
        }
        if band.read {
            band.begun = begun;
        }
        band.picked = None;
        band.hidden = false;
    }

    /// The band while it has the keys: the caret is where the path goes on,
    /// and neither the history nor a mention's picker has a claim on them.
    fn open_cd_band(&self) -> Option<&CdBand> {
        let (folder, _) = cd::split_name(self.cd_path()?);
        let elsewhere = self.input.cursor() < self.input.text().len()
            || self.history_search.is_some()
            || self.should_browse_history()
            || self.file_search.is_some()
            || self.skill_band_active();
        let band = self.cd_band.as_ref()?;
        (band.folder == folder && !band.hidden && !elsewhere).then_some(band)
    }

    /// The folder whose directories the band waits for, as it is typed: empty
    /// for the session's own. The loop reads it and answers with
    /// [`set_cd_directories`](Self::set_cd_directories).
    #[must_use]
    pub fn cd_folder_to_read(&self) -> Option<&str> {
        let band = self.open_cd_band()?;
        (!band.read).then_some(&band.folder)
    }

    /// The directories in `folder`, in order, `truncated` when it holds more.
    /// An answer for a folder the path has left is dropped.
    pub fn set_cd_directories(&mut self, folder: &str, names: Vec<String>, truncated: bool) {
        let path = self.cd_path().unwrap_or_default();
        let begun = cd::split_name(path).1.to_string();
        if let Some(band) = self.cd_band.as_mut().filter(|band| band.folder == folder) {
            band.read = true;
            band.names = names;
            band.begun = begun;
            band.truncated = truncated;
            band.picked = None;
        }
    }

    /// What the band shows, `None` while it is closed.
    pub(crate) fn cd_rows(&self) -> Option<CdRows<'_>> {
        let band = self.open_cd_band()?;
        let names: Vec<&str> = band
            .names
            .iter()
            .map(String::as_str)
            .filter(|name| cd::goes_on(&band.begun, name))
            .collect();
        (!names.is_empty()).then_some(CdRows {
            names,
            picked: band.picked,
            truncated: band.truncated,
        })
    }

    /// ↑/↓ over the band: `false` while it is closed. From no row picked, ↓
    /// goes to the first and ↑ to the last.
    pub(super) fn move_cd_selection(&mut self, delta: isize) -> bool {
        let Some(rows) = self.cd_rows() else {
            return false;
        };
        let picked = match rows.picked {
            Some(row) => wrap_step(row, rows.names.len(), delta),
            None if delta < 0 => rows.names.len() - 1,
            None => 0,
        };
        // The rows of a folder the path has left are only holding still.
        if let Some(band) = self.cd_band.as_mut().filter(|band| band.read) {
            band.picked = Some(picked);
        }
        true
    }

    /// Esc on the band.
    pub(super) fn hide_cd_band(&mut self) {
        if let Some(band) = &mut self.cd_band {
            band.hidden = true;
        }
    }

    /// What Tab writes into the path, and over what: the row picked, else the
    /// first, in the place of the name begun, with a `/` for the path to go on
    /// from. `..` and `~` are a directory too, though no folder lists them.
    fn cd_completion(&self) -> Option<(std::ops::Range<usize>, String)> {
        let band = self.open_cd_band()?;
        let path = self.cd_path()?;
        let (_, begun) = cd::split_name(path);
        let name = match self.cd_rows() {
            Some(rows) if band.read => *rows.names.get(rows.picked.unwrap_or(0))?,
            None if begun == ".." || path == "~" => begun,
            _ => return None,
        };
        let end = self.input.text().len();
        Some((end - begun.len()..end, format!("{name}/")))
    }

    /// Go on with the path by [`cd_completion`](Self::cd_completion): `false`
    /// when there is none.
    fn complete_cd_path(&mut self) -> bool {
        let Some((begun, name)) = self.cd_completion() else {
            return false;
        };
        self.input.replace_range(begun, &name);
        self.refresh_command_menu(/*had_query*/ true);
        true
    }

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
        // The row ↑/↓ moved to is where it goes, and the box says so.
        if self.cd_rows().is_some_and(|rows| rows.picked.is_some()) {
            self.complete_cd_path();
        }
        let typed = cd::argument(self.input.text()).unwrap_or_default();
        let typed = crate::paste::expand_pastes(typed, &self.pasted);
        Action::ChangeDirectory(typed.trim().to_string())
    }

    /// Tab on the command: go on with the path, or with nothing to write in
    /// say why the command has to wait. Never queued behind a running turn:
    /// the queue holds messages, and its raw text would reach the model as
    /// one.
    pub(super) fn complete_cd(&mut self) -> Action {
        if self.complete_cd_path() {
            return Action::None;
        }
        self.cd_refusal().unwrap_or(Action::None)
    }

    /// The command did its work: it leaves the draft, for the input history
    /// when it named a path. A bare one is kept no more than the palette's
    /// other commands are.
    pub fn settle_cd(&mut self) {
        let (command, _) = self.take_draft();
        self.cd_band = None;
        let command = command.trim_end();
        if cd::argument(command).is_some_and(|typed| !typed.is_empty()) {
            self.input_history.record(command);
        }
    }
}
