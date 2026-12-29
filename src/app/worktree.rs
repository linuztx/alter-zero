//! The `/worktree` page: move the session into another checkout of the
//! repository — a new git worktree made at HEAD, or one that already exists —
//! with this conversation or a fresh one, and browse, copy or remove the
//! repository's checkouts. See `docs/sessions/worktree.md`.
//!
//! A composer-replacing page with no text entry, the `/export` page's family:
//! the `❯` rows, every key owned while open. Pure: the page decides which
//! screen shows and what each key asks of the loop ([`Action::ReadWorktrees`],
//! [`Action::CreateWorktree`], [`Action::RemoveWorktree`],
//! [`Action::SwitchWorktree`], …), and the loop's git runs answer through
//! [`App::worktree_read`], [`App::worktree_created`] and
//! [`App::worktree_removed`] under the round they were asked in — an answer
//! from an older round is dropped (a late creation discarded), never applied.

use std::path::{Path, PathBuf};

use super::*;

use crate::worktree::{Worktree, short_commit};

/// The toast `/worktree` raises while a turn is active: the session moves
/// directory, and a running turn would carry on in the old one.
pub const WORKTREE_BUSY_NOTICE: &str = "/worktree is disabled while a task is in progress";

/// The toast `/worktree` raises while a background shell or a subagent is
/// running: they run in this checkout, and a switch would have to kill them.
pub const WORKTREE_BACKGROUND_NOTICE: &str =
    "/worktree is disabled while background shells or agents are running";

/// …and while an MCP server runs a task (`docs/extensions/mcp-tasks.md`): the
/// switch builds the session anew, its servers with it, and the task's
/// result would have nobody to come to.
pub const WORKTREE_TASKS_NOTICE: &str = "/worktree is disabled while MCP tasks are running";

/// How long the repository is read before the page says so, and before the
/// next key is taken: git answers in milliseconds as a rule, outside a
/// repository above all, so a page opened for the wait would only flash, and
/// what is typed right behind the command is for the menu it leads to.
pub const WORKTREE_HEAD_START: Duration = PLUGINS_JOB_DELAY;

/// The repository as the loop's git runs read it when the page opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeRepo {
    /// The top of the checkout this session runs in.
    pub current: PathBuf,
    /// The session's directory below [`current`](Self::current),
    /// `/`-separated, empty at the top: where a switch lands in another
    /// checkout when that checkout has it.
    pub prefix: String,
    /// The commit HEAD names here, in full: what a new worktree checks out.
    pub head: String,
    /// How many paths have changes here that are not committed.
    pub changed: usize,
    /// What a new worktree is named ([`crate::worktree::checkout_name`]).
    pub name: String,
    /// Every checkout of the repository, in git's order: the main one first.
    pub checkouts: Vec<WorktreeCheckout>,
}

/// One checkout, as the browser lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeCheckout {
    /// What git says of it.
    pub worktree: Worktree,
    /// Its directory as the page shows it (`~`-shortened by the loop, which
    /// knows the home directory).
    pub display: String,
    /// How many paths have changes in it; `None` when it was not read (a
    /// bare or missing checkout).
    pub changed: Option<usize>,
    /// Commits on its detached HEAD that no branch, tag or remote branch
    /// reaches — lost if it is removed.
    pub unreachable: usize,
    /// The newest conversation recorded in it.
    pub conversation: Option<WorktreeConversation>,
}

/// A conversation recorded in a checkout — the browser's **Resume**.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeConversation {
    /// Its rollout file.
    pub path: PathBuf,
    /// The directory it was recorded in: where resuming it runs.
    pub cwd: PathBuf,
    /// What it is called: its thread title, or its first message when it
    /// has none or titles are off (`SessionSummary::name`,
    /// `docs/screen/thread-title.md`).
    pub name: String,
    /// How long ago it last changed (`session::relative_age`).
    pub age: String,
}

/// What [`Action::CreateWorktree`] makes a worktree from: what the page
/// showed, so the checkout is the one the user chose even if HEAD moved
/// since.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeSource {
    /// The checkout the session runs in, where git runs.
    pub repo: PathBuf,
    /// The commit to check out.
    pub head: String,
    /// The subdirectory to land in ([`WorktreeRepo::prefix`]).
    pub prefix: String,
    /// The new worktree's name ([`WorktreeRepo::name`]).
    pub name: String,
}

/// A worktree the loop made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeCreated {
    /// The checkout's top directory.
    pub checkout: PathBuf,
    /// Where the session lands: the subdirectory it was in, or the top when
    /// the commit has no such directory.
    pub dir: PathBuf,
}

/// Which conversation a switch takes into the next session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchConversation {
    /// This one, carried on in a copy recorded in the new directory.
    Carry,
    /// A fresh one.
    New,
    /// The one recorded in this rollout file.
    Resume(PathBuf),
}

/// A move of the session into another checkout: the loop ends this session
/// and starts the next one in [`dir`](Self::dir).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeSwitch {
    /// The directory the next session runs in.
    pub dir: PathBuf,
    /// Where it runs instead when [`dir`](Self::dir) is not a directory: the
    /// checkout's top.
    pub fallback: PathBuf,
    /// The conversation it opens with.
    pub conversation: SwitchConversation,
    /// What the directory is, for the [notice](Self::notice): `a new
    /// worktree of this repository at 3f2c1d9 (detached HEAD).` or `another
    /// checkout of this repository (main).`
    pub about: String,
    /// Whether the checkout is on no branch, so that commits made there are
    /// reachable from nothing once it moves on: the notice says to make one.
    pub detached: bool,
}

impl WorktreeSwitch {
    /// The notice a carried conversation records on arriving, naming
    /// `landed` — the directory the next session runs in, [`dir`](Self::dir)
    /// or the [`fallback`](Self::fallback) — and `from`, the one this
    /// session ran in: shown in cyan, and a `[system]` note the model reads
    /// too, so it stops using the paths the conversation used so far.
    #[must_use]
    pub fn notice(&self, from: &Path, landed: &Path) -> String {
        let mut notice = moved_notice(from, landed, &format!(": {}", self.about));
        if self.detached {
            notice.push_str(
                " Create a branch (git switch -c <name>) before committing work you want to keep.",
            );
        }
        notice
    }
}

/// What a [`moved_notice`] opens on.
const MOVED_TO: &str = "Working directory changed to ";

/// What it says of everything above it.
const MOVED_FROM: &str =
    " Paths and command output above refer to the previous working directory, ";

/// What a conversation is told when it is carried from `from` into `to`,
/// whose name `about` ends: a full stop, or a colon and what the directory
/// is. Its history is full of the old directory's paths, and without this the
/// model goes on using them.
#[must_use]
pub fn moved_notice(from: &Path, to: &Path, about: &str) -> String {
    format!(
        "{MOVED_TO}{}{about}{MOVED_FROM}{}.",
        to.display(),
        from.display()
    )
}

/// Whether `notice` is a [`moved_notice`], which auto mode's reviewer is told
/// too: what the user asked for above it, they asked for in the directory they
/// were in (`docs/tools/permissions.md` *The session so far*).
#[must_use]
pub(crate) fn is_moved_notice(notice: &str) -> bool {
    notice.starts_with(MOVED_TO) && notice.contains(MOVED_FROM)
}

/// The screen the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeScreen {
    /// `Reading the repository…`, until [`App::worktree_read`].
    Reading,
    /// The three choices, `selected` highlighted.
    Menu { selected: usize },
    /// `Creating a worktree at …`, until [`App::worktree_created`]; `carry`
    /// says which choice made it.
    Creating { carry: bool },
    /// The checkouts, `selected` highlighted.
    Browse { selected: usize },
    /// The actions on checkout `row`, `selected` highlighted.
    Actions { row: usize, selected: usize },
    /// `Remove …?` for checkout `row`, Cancel first.
    Confirm { row: usize, selected: usize },
    /// The removal of checkout `row` running, until
    /// [`App::worktree_removed`].
    Removing { row: usize },
}

/// The open `/worktree` page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreePage {
    /// What it shows.
    pub screen: WorktreeScreen,
    /// The repository, once read.
    pub repo: Option<WorktreeRepo>,
    /// The round its request in flight was asked under: an answer under any
    /// other is dropped.
    pub round: u64,
    /// Why the last creation or removal failed, in git's words: said under
    /// the rows until the next key.
    pub error: Option<String>,
    /// How long the repository has been read, as of the last draw.
    pub elapsed: Duration,
}

/// One of the menu's three choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeChoice {
    /// A new worktree, this conversation carried into it.
    Continue,
    /// A new worktree, a fresh conversation in it.
    New,
    /// The repository's checkouts.
    Browse,
}

impl WorktreeChoice {
    /// The menu's rows, in order.
    pub const ALL: [Self; 3] = [Self::Continue, Self::New, Self::Browse];

    /// The row's label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Continue => "Continue this conversation",
            Self::New => "Start a new conversation",
            Self::Browse => "Browse worktrees",
        }
    }
}

/// One of a checkout's actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeAction {
    /// Carry this conversation into it.
    Continue,
    /// Resume the newest conversation recorded in it.
    Resume,
    /// Start a fresh conversation in it.
    New,
    /// Copy its path.
    Copy,
    /// Remove it — or, missing, forget it.
    Remove,
}

impl WorktreeAction {
    /// The row's label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Continue => "Continue this conversation there",
            Self::Resume => "Resume its latest conversation",
            Self::New => "Start a new conversation there",
            Self::Copy => "Copy its path",
            Self::Remove => "Remove this worktree",
        }
    }
}

/// A row the page lists with what stops it, if anything: a disabled row is
/// dimmed with the reason, and Enter and its digit do nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorktreeRow<T> {
    /// What the row does.
    pub item: T,
    /// Why it can't be chosen.
    pub disabled: Option<&'static str>,
}

/// The menu's **Continue** before the user has said anything: there is no
/// conversation to carry (`/fork`'s rule).
const NOTHING_TO_CONTINUE: &str = "nothing to continue yet";
/// The checkout the session runs in: it is already there.
const THIS_CHECKOUT: &str = "this checkout";
/// The main checkout: removing it would remove the repository.
const HOLDS_THE_REPOSITORY: &str = "it holds the repository";
/// A `git worktree lock`ed checkout: git refuses to remove it.
const LOCKED: &str = "locked";
/// A checkout whose directory is gone.
const MISSING: &str = "missing";
/// A bare repository's entry: no files to work in.
const NO_FILES: &str = "no files checked out";

/// The confirmation's rows: **Cancel** first, the default answer.
const CONFIRM_ROWS: usize = 2;

impl App {
    /// Why `/worktree` can't run now, as its toast — `None` when it can. The
    /// whole process changes directory, so nothing that resolves a path may
    /// be running: no turn, no background shell, no subagent — nor a task an
    /// MCP server runs for this conversation.
    #[must_use]
    pub fn worktree_refusal(&self) -> Option<&'static str> {
        self.move_refusal(
            WORKTREE_BUSY_NOTICE,
            WORKTREE_BACKGROUND_NOTICE,
            WORKTREE_TASKS_NOTICE,
        )
    }

    /// What keeps the session in its directory, `/worktree`'s rule and
    /// `/cd`'s: `busy` under a turn, `background` under a background shell or
    /// a subagent, `tasks` under an MCP server's task.
    pub(super) fn move_refusal(
        &self,
        busy: &'static str,
        background: &'static str,
        tasks: &'static str,
    ) -> Option<&'static str> {
        if self.turn_active() {
            Some(busy)
        } else if self.running_count(BgKind::Shell) > 0
            || self.agents.iter().any(|agent| !agent.status.is_final())
        {
            Some(background)
        } else if self.running_count(BgKind::McpTask) > 0 {
            Some(tasks)
        } else {
            None
        }
    }

    /// Open the page on `Reading the repository…`, abandoning any `?` band,
    /// palette or file picker (every picker's open rule), and ask the loop
    /// to read the repository under a new round. It is on screen once the
    /// read is slow or has answered ([`App::worktree_page_shown`]).
    pub fn open_worktree_page(&mut self) -> Action {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        let round = self.next_worktree_round();
        self.worktree_page = Some(WorktreePage {
            screen: WorktreeScreen::Reading,
            repo: None,
            round,
            error: None,
            elapsed: Duration::ZERO,
        });
        Action::ReadWorktrees { round }
    }

    /// Inject how long the repository has been read, before a draw (the
    /// [`set_cd_elapsed`](Self::set_cd_elapsed) pattern).
    pub fn set_worktree_elapsed(&mut self, elapsed: Duration) {
        if let Some(page) = &mut self.worktree_page {
            page.elapsed = elapsed;
        }
    }

    /// Whether the page is on screen: open, and with something to say. While
    /// the repository has its head start ([`WORKTREE_HEAD_START`]) the
    /// composer stays, so a refusal is a toast over a box that never moved.
    #[must_use]
    pub fn worktree_page_shown(&self) -> bool {
        self.worktree_page.as_ref().is_some_and(|page| {
            page.screen != WorktreeScreen::Reading || page.elapsed >= WORKTREE_HEAD_START
        })
    }

    /// Whether the page waits for the repository, on screen or not yet.
    #[must_use]
    pub fn worktree_reading(&self) -> bool {
        self.worktree_page
            .as_ref()
            .is_some_and(|page| page.screen == WorktreeScreen::Reading)
    }

    /// How long until the page is shown, should the repository not answer
    /// first.
    pub(crate) fn worktree_page_in(&self) -> Option<Duration> {
        let page = self
            .worktree_page
            .as_ref()
            .filter(|page| page.screen == WorktreeScreen::Reading)?;
        WORKTREE_HEAD_START
            .checked_sub(page.elapsed)
            .filter(|wait| !wait.is_zero())
    }

    /// Close the page (Esc on the menu, Ctrl+C, a switch): the composer
    /// returns, and whatever the page was waiting on is dropped when it
    /// answers.
    pub fn close_worktree_page(&mut self) {
        self.worktree_page = None;
    }

    /// The menu's rows with what stops each: carrying a conversation needs
    /// one (`session::preview_of`, `/fork`'s rule).
    #[must_use]
    pub fn worktree_menu_rows(&self) -> [WorktreeRow<WorktreeChoice>; 3] {
        let nothing_said = crate::session::preview_of(&self.history).is_none();
        WorktreeChoice::ALL.map(|item| WorktreeRow {
            item,
            disabled: (item == WorktreeChoice::Continue && nothing_said)
                .then_some(NOTHING_TO_CONTINUE),
        })
    }

    /// The actions on checkout `row` of the page's repository, with what
    /// stops each: **Resume** only when a conversation was recorded there.
    /// Empty when the page has no such row.
    #[must_use]
    pub fn worktree_action_rows(&self, row: usize) -> Vec<WorktreeRow<WorktreeAction>> {
        let Some(repo) = self.worktree_repo() else {
            return Vec::new();
        };
        let Some(checkout) = repo.checkouts.get(row) else {
            return Vec::new();
        };
        let worktree = &checkout.worktree;
        let current = worktree.path == repo.current;
        let switch = if current {
            Some(THIS_CHECKOUT)
        } else if worktree.bare {
            Some(NO_FILES)
        } else if worktree.prunable.is_some() {
            Some(MISSING)
        } else {
            None
        };
        let nothing_said = crate::session::preview_of(&self.history).is_none();
        let carry = switch.or_else(|| nothing_said.then_some(NOTHING_TO_CONTINUE));
        let remove = if worktree.main {
            Some(HOLDS_THE_REPOSITORY)
        } else if current {
            Some(THIS_CHECKOUT)
        } else if worktree.locked.is_some() {
            Some(LOCKED)
        } else {
            None
        };
        let row = |item, disabled| WorktreeRow { item, disabled };
        let mut rows = vec![row(WorktreeAction::Continue, carry)];
        if checkout.conversation.is_some() {
            rows.push(row(WorktreeAction::Resume, switch));
        }
        rows.push(row(WorktreeAction::New, switch));
        rows.push(row(WorktreeAction::Copy, None));
        rows.push(row(WorktreeAction::Remove, remove));
        rows
    }

    /// Keys while the page is open. Owns every key (routed at the top of
    /// [`on_key`](App::on_key)): ↑/↓ move, wrapping, Home/End jump, a digit
    /// picks its numbered row, Enter picks the highlighted one, Esc steps
    /// back one screen (and out from the menu), Ctrl+C closes from anywhere.
    /// While git works only Esc (creating) or Ctrl+C (either) do anything.
    pub(super) fn on_key_worktree_page(&mut self, key: KeyEvent) -> Action {
        // Ctrl+C closes the page (never quits — the picker family's rule).
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_worktree_page();
            return Action::CloseWorktreePage;
        }
        let Some(page) = self.worktree_page.as_mut() else {
            return Action::None;
        };
        // A failure is said until the next key.
        page.error = None;
        match page.screen {
            WorktreeScreen::Reading if key.code == KeyCode::Esc => {
                self.close_worktree_page();
                Action::CloseWorktreePage
            }
            WorktreeScreen::Menu { selected } => self.on_key_worktree_menu(key, selected),
            WorktreeScreen::Creating { carry } if key.code == KeyCode::Esc => {
                // Back to the choice that made it; the creation's answer is
                // no longer awaited, and the loop stops git.
                let round = self.next_worktree_round();
                if let Some(page) = self.worktree_page.as_mut() {
                    page.round = round;
                    page.screen = WorktreeScreen::Menu {
                        selected: choice_index(carry),
                    };
                }
                Action::CancelWorktreeJob
            }
            WorktreeScreen::Browse { selected } => self.on_key_worktree_browse(key, selected),
            WorktreeScreen::Actions { row, selected } => {
                self.on_key_worktree_actions(key, row, selected)
            }
            WorktreeScreen::Confirm { row, selected } => {
                self.on_key_worktree_confirm(key, row, selected)
            }
            WorktreeScreen::Reading
            | WorktreeScreen::Creating { .. }
            | WorktreeScreen::Removing { .. } => Action::None,
        }
    }

    /// The loop read the repository for round `round`: the menu opens on it,
    /// the highlight on the first choice that can be made — or the page
    /// closes on why it couldn't be read (not a repository, no git, no
    /// commit yet). Dropped when the page has moved on.
    pub fn worktree_read(&mut self, round: u64, read: Result<WorktreeRepo, String>) -> Action {
        if !self.worktree_waiting(round, |screen| screen == WorktreeScreen::Reading) {
            return Action::None;
        }
        match read {
            Ok(repo) => {
                let selected = first_open(&self.worktree_menu_rows());
                if let Some(page) = self.worktree_page.as_mut() {
                    page.repo = Some(repo);
                    page.screen = WorktreeScreen::Menu { selected };
                }
                Action::None
            }
            Err(reason) => {
                self.close_worktree_page();
                Action::Toast(reason)
            }
        }
    }

    /// The loop made a worktree for round `round`: the session moves into it.
    /// Made for a page that has moved on (Esc while creating, or closed), it
    /// is [discarded](Action::DiscardWorktree); a failure goes back to the
    /// menu with git's words.
    pub fn worktree_created(
        &mut self,
        round: u64,
        created: Result<WorktreeCreated, String>,
    ) -> Action {
        let carry = self
            .worktree_page
            .as_ref()
            .and_then(|page| match page.screen {
                WorktreeScreen::Creating { carry } if page.round == round => Some(carry),
                _ => None,
            });
        let (Some(carry), Some(repo)) = (carry, self.worktree_repo()) else {
            return match created {
                Ok(made) => Action::DiscardWorktree(made.checkout),
                Err(_) => Action::None,
            };
        };
        match created {
            Ok(made) => {
                let mut about = format!(
                    "a new worktree of this repository at {} (detached HEAD).",
                    short_commit(&repo.head)
                );
                if repo.changed > 0 {
                    about.push_str(&format!(
                        " Changes not committed in {} were not copied.",
                        repo.current.display()
                    ));
                }
                self.close_worktree_page();
                Action::SwitchWorktree(WorktreeSwitch {
                    dir: made.dir,
                    fallback: made.checkout,
                    conversation: if carry {
                        SwitchConversation::Carry
                    } else {
                        SwitchConversation::New
                    },
                    about,
                    detached: true,
                })
            }
            Err(error) => {
                if let Some(page) = self.worktree_page.as_mut() {
                    page.screen = WorktreeScreen::Menu {
                        selected: choice_index(carry),
                    };
                    page.error = Some(error);
                }
                Action::None
            }
        }
    }

    /// The loop removed a checkout for round `round`: it leaves the list, the
    /// highlight staying where it was — or the actions come back with git's
    /// words. Dropped when the page has moved on.
    pub fn worktree_removed(&mut self, round: u64, removed: Result<(), String>) -> Action {
        let row = match self.worktree_page.as_ref() {
            Some(WorktreePage {
                screen: WorktreeScreen::Removing { row },
                round: asked,
                ..
            }) if *asked == round => *row,
            _ => return Action::None,
        };
        let remove_at = self.worktree_remove_index(row);
        let Some(page) = self.worktree_page.as_mut() else {
            return Action::None;
        };
        match removed {
            Ok(()) => {
                let left = page.repo.as_mut().map_or(0, |repo| {
                    if row < repo.checkouts.len() {
                        repo.checkouts.remove(row);
                    }
                    repo.checkouts.len()
                });
                page.screen = WorktreeScreen::Browse {
                    selected: row.min(left.saturating_sub(1)),
                };
            }
            Err(error) => {
                page.screen = WorktreeScreen::Actions {
                    row,
                    selected: remove_at,
                };
                page.error = Some(error);
            }
        }
        Action::None
    }

    /// The page's repository, once read.
    fn worktree_repo(&self) -> Option<&WorktreeRepo> {
        self.worktree_page.as_ref()?.repo.as_ref()
    }

    /// A fresh round, for a new request or for one no longer awaited.
    fn next_worktree_round(&mut self) -> u64 {
        self.worktree_round += 1;
        self.worktree_round
    }

    /// Is the page waiting on round `round`, on a screen `screen` accepts?
    fn worktree_waiting(&self, round: u64, screen: impl Fn(WorktreeScreen) -> bool) -> bool {
        self.worktree_page
            .as_ref()
            .is_some_and(|page| page.round == round && screen(page.screen))
    }

    /// Show `screen`, if the page is open.
    fn set_worktree_screen(&mut self, screen: WorktreeScreen) {
        if let Some(page) = self.worktree_page.as_mut() {
            page.screen = screen;
        }
    }

    /// Where **Remove** sits in checkout `row`'s actions.
    fn worktree_remove_index(&self, row: usize) -> usize {
        self.worktree_action_rows(row)
            .iter()
            .position(|listed| listed.item == WorktreeAction::Remove)
            .unwrap_or(0)
    }

    fn on_key_worktree_menu(&mut self, key: KeyEvent, selected: usize) -> Action {
        let rows = self.worktree_menu_rows();
        if let Some(next) = moved(key, selected, rows.len()) {
            self.set_worktree_screen(WorktreeScreen::Menu { selected: next });
            return Action::None;
        }
        let chosen = match key.code {
            KeyCode::Esc => {
                self.close_worktree_page();
                return Action::CloseWorktreePage;
            }
            KeyCode::Enter => Some(selected),
            _ => digit_row(key),
        };
        let Some(choice) = open_item(&rows, chosen) else {
            return Action::None;
        };
        match choice {
            WorktreeChoice::Continue => self.create_worktree(true),
            WorktreeChoice::New => self.create_worktree(false),
            WorktreeChoice::Browse => {
                // Past this checkout: the list is for going somewhere else.
                let selected = self.worktree_repo().map_or(0, |repo| {
                    repo.checkouts
                        .iter()
                        .position(|checkout| checkout.worktree.path != repo.current)
                        .unwrap_or(0)
                });
                self.set_worktree_screen(WorktreeScreen::Browse { selected });
                Action::None
            }
        }
    }

    /// Ask the loop for a new worktree at HEAD, to `carry` this conversation
    /// into or start a new one in.
    fn create_worktree(&mut self, carry: bool) -> Action {
        let round = self.next_worktree_round();
        let Some(page) = self.worktree_page.as_mut() else {
            return Action::None;
        };
        let Some(repo) = page.repo.as_ref() else {
            return Action::None;
        };
        let source = WorktreeSource {
            repo: repo.current.clone(),
            head: repo.head.clone(),
            prefix: repo.prefix.clone(),
            name: repo.name.clone(),
        };
        page.round = round;
        page.screen = WorktreeScreen::Creating { carry };
        Action::CreateWorktree { round, source }
    }

    fn on_key_worktree_browse(&mut self, key: KeyEvent, selected: usize) -> Action {
        let len = self.worktree_repo().map_or(0, |repo| repo.checkouts.len());
        if let Some(next) = moved(key, selected, len) {
            self.set_worktree_screen(WorktreeScreen::Browse { selected: next });
            return Action::None;
        }
        match key.code {
            KeyCode::Esc => self.set_worktree_screen(WorktreeScreen::Menu {
                selected: WorktreeChoice::ALL.len() - 1,
            }),
            KeyCode::Enter if selected < len => {
                let first = first_open(&self.worktree_action_rows(selected));
                self.set_worktree_screen(WorktreeScreen::Actions {
                    row: selected,
                    selected: first,
                });
            }
            _ => {}
        }
        Action::None
    }

    fn on_key_worktree_actions(&mut self, key: KeyEvent, row: usize, selected: usize) -> Action {
        let rows = self.worktree_action_rows(row);
        if let Some(next) = moved(key, selected, rows.len()) {
            self.set_worktree_screen(WorktreeScreen::Actions {
                row,
                selected: next,
            });
            return Action::None;
        }
        let chosen = match key.code {
            KeyCode::Esc => {
                self.set_worktree_screen(WorktreeScreen::Browse { selected: row });
                return Action::None;
            }
            KeyCode::Enter => Some(selected),
            _ => digit_row(key),
        };
        let Some(action) = open_item(&rows, chosen) else {
            return Action::None;
        };
        let Some(path) = self
            .worktree_repo()
            .and_then(|repo| repo.checkouts.get(row))
            .map(|checkout| checkout.worktree.path.clone())
        else {
            return Action::None;
        };
        match action {
            WorktreeAction::Copy => Action::CopyWorktreePath(path),
            WorktreeAction::Remove => {
                self.set_worktree_screen(WorktreeScreen::Confirm { row, selected: 0 });
                Action::None
            }
            WorktreeAction::Continue | WorktreeAction::Resume | WorktreeAction::New => {
                self.switch_to_checkout(row, action)
            }
        }
    }

    /// Move the session into checkout `row` the way `action` says.
    fn switch_to_checkout(&mut self, row: usize, action: WorktreeAction) -> Action {
        let Some(repo) = self.worktree_repo() else {
            return Action::None;
        };
        let Some(checkout) = repo.checkouts.get(row) else {
            return Action::None;
        };
        let top = checkout.worktree.path.clone();
        let (dir, conversation) = match (action, &checkout.conversation) {
            (WorktreeAction::Resume, Some(recorded)) => (
                recorded.cwd.clone(),
                SwitchConversation::Resume(recorded.path.clone()),
            ),
            (WorktreeAction::Continue, _) => {
                (landing(&top, &repo.prefix), SwitchConversation::Carry)
            }
            (WorktreeAction::New, _) => (landing(&top, &repo.prefix), SwitchConversation::New),
            _ => return Action::None,
        };
        let checked_out = checkout.worktree.checked_out();
        let about = if checked_out.is_empty() {
            "another checkout of this repository.".to_string()
        } else {
            format!("another checkout of this repository ({checked_out}).")
        };
        let detached = checkout.worktree.detached;
        self.close_worktree_page();
        Action::SwitchWorktree(WorktreeSwitch {
            dir,
            fallback: top,
            conversation,
            about,
            detached,
        })
    }

    fn on_key_worktree_confirm(&mut self, key: KeyEvent, row: usize, selected: usize) -> Action {
        if let Some(next) = moved(key, selected, CONFIRM_ROWS) {
            self.set_worktree_screen(WorktreeScreen::Confirm {
                row,
                selected: next,
            });
            return Action::None;
        }
        let chosen = match key.code {
            KeyCode::Esc => Some(0),
            KeyCode::Enter => Some(selected),
            _ => digit_row(key).filter(|&index| index < CONFIRM_ROWS),
        };
        match chosen {
            // Cancel: back to the actions, on Remove.
            Some(0) => {
                let selected = self.worktree_remove_index(row);
                self.set_worktree_screen(WorktreeScreen::Actions { row, selected });
                Action::None
            }
            Some(_) => {
                let Some(path) = self
                    .worktree_repo()
                    .and_then(|repo| repo.checkouts.get(row))
                    .map(|checkout| checkout.worktree.path.clone())
                else {
                    return Action::None;
                };
                let round = self.next_worktree_round();
                if let Some(page) = self.worktree_page.as_mut() {
                    page.round = round;
                    page.screen = WorktreeScreen::Removing { row };
                }
                Action::RemoveWorktree { round, path }
            }
            None => Action::None,
        }
    }
}

/// The menu row of the choice that made a worktree: **Continue** when it
/// carried the conversation, else **Start a new conversation**.
fn choice_index(carry: bool) -> usize {
    let choice = if carry {
        WorktreeChoice::Continue
    } else {
        WorktreeChoice::New
    };
    WorktreeChoice::ALL
        .iter()
        .position(|listed| *listed == choice)
        .unwrap_or(0)
}

/// The first row that can be chosen — the highlight's seat when a screen
/// opens — or the first row when none can.
fn first_open<T>(rows: &[WorktreeRow<T>]) -> usize {
    rows.iter()
        .position(|row| row.disabled.is_none())
        .unwrap_or(0)
}

/// The item of row `chosen`, when there is one and it can be chosen.
fn open_item<T: Copy>(rows: &[WorktreeRow<T>], chosen: Option<usize>) -> Option<T> {
    rows.get(chosen?)
        .filter(|row| row.disabled.is_none())
        .map(|row| row.item)
}

/// Where ↑/↓ (wrapping at the ends) and Home/End move a highlight on `len`
/// rows — `None` for any other key.
fn moved(key: KeyEvent, selected: usize, len: usize) -> Option<usize> {
    match key.code {
        KeyCode::Up => Some(wrap_step(selected, len, -1)),
        KeyCode::Down => Some(wrap_step(selected, len, 1)),
        KeyCode::Home => Some(0),
        KeyCode::End => Some(len.saturating_sub(1)),
        _ => None,
    }
}

/// The row a plain digit names, `1` the first — `None` for any other key.
fn digit_row(key: KeyEvent) -> Option<usize> {
    match key.code {
        KeyCode::Char(digit @ '1'..='9')
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            Some(digit as usize - '1' as usize)
        }
        _ => None,
    }
}

/// Where a switch lands in `checkout`: `prefix` (the subdirectory the
/// session was in, as `git rev-parse --show-prefix` prints it) below its
/// top, or the top for an empty prefix.
fn landing(checkout: &Path, prefix: &str) -> PathBuf {
    let prefix = prefix.trim_end_matches('/');
    if prefix.is_empty() {
        checkout.to_path_buf()
    } else {
        checkout.join(prefix)
    }
}
