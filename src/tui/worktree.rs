//! `/worktree` at the boundary (`docs/sessions/worktree.md`): the page's git
//! runs, and the switch that ends this session and starts the next one in
//! another checkout.
//!
//! The git runs go to worker threads and answer on the loop's `worktree_rx`
//! with the round they were asked under, which the page checks (AGENTS.md
//! *Slow work runs on workers*). Each starts detached from the terminal, as
//! every shell child does ([`run`], `docs/tools/tty-detach.md`). A creation
//! can be stopped: its git is signalled and what it made is removed. One the
//! page no longer waits for comes back as `Action::DiscardWorktree` and is
//! removed the same way — only ever a checkout under the worktrees root,
//! which this app made.
//!
//! A switch is checked here — the gates again, the directory still there, a
//! conversation to resume taken and read — and then ends the loop. The
//! session is taken apart by [`Session::hand_over`], and `event_loop::run`
//! builds the next one in the new directory with what crosses
//! ([`Carried`]): the one stdin reader (AGENTS.md invariant 1), the herdr
//! pane, and the conversation when it carries on.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::EventStream;

use alter_zero::app::{
    Action, BackgroundShell, HistoryItem, SwitchConversation, ToastKind, WorktreeCheckout,
    WorktreeConversation, WorktreeCreated, WorktreeRepo, WorktreeScreen, WorktreeSource,
    WorktreeSwitch,
};
use alter_zero::checkpoint;
use alter_zero::goal::Goal;
use alter_zero::llm::ModelSelection;
use alter_zero::recap::AwayTimer;
use alter_zero::session;
use alter_zero::stream::CancelToken;
use alter_zero::subprocess::ShellChild;
use alter_zero::ui;
use alter_zero::worktree;

use super::actions::Flow;
use super::git_diff_loader::{git, path_from_bytes};
use super::herdr::HerdrReporter;
use super::resume::{Titles, list_sessions, own_pictures, read_title};
use super::startup::{LoadedSession, Startup, StartupSession, SystemPromptFlags, take_session};
use super::{Session, config, host};

/// The page's answer when the directory is in no git checkout.
const NOT_A_REPOSITORY: &str = "/worktree needs a git repository, and this directory is not in one";

/// …when git can't be run at all.
const NO_GIT: &str = "/worktree needs git, which could not be run";

/// …when the repository has no commit for a worktree to check out.
const NO_COMMIT: &str = "/worktree needs a commit to check out, and this repository has none yet";

/// …when there is nowhere to keep the worktrees it makes.
const NO_HOME: &str =
    "/worktree needs a config home to keep worktrees in (set HOME or ALTER_ZERO_WORKTREES_DIR)";

/// What [`run`] says when it could not start git: [`refusal`] knows it by
/// this.
const SPAWN_FAILED: &str = "git could not be run";

/// What a stopped creation answers with — never shown: the page that
/// stopped it has moved on.
const CANCELLED: &str = "cancelled";

/// How long one of the reads may take before it is stopped.
const READ_TIMEOUT: Duration = Duration::from_secs(15);

/// How long a checkout may take: a large tree, a Git LFS download and a
/// `post-checkout` hook all run inside it.
const CREATE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// How long a removal may take: it deletes the checkout's files.
const REMOVE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How much of git's output a read keeps — `status` of a tree with many
/// changes is the largest; past this the count is a lower bound.
const OUTPUT_LIMIT: usize = 1024 * 1024;

/// How much of git's complaint is kept.
const ERROR_LIMIT: usize = 16 * 1024;

/// How often a running git is checked on.
const POLL: Duration = Duration::from_millis(10);

/// How long a stopped git gets to clean up after itself (a half-made
/// worktree, on SIGTERM) before its process group is killed.
#[cfg(unix)]
const STOP_GRACE: Duration = Duration::from_secs(2);

/// How long an answer waits for git's pipes to close once git has exited —
/// a hook that left a process running holds them open.
const DRAIN_WAIT: Duration = Duration::from_secs(1);

/// How long the end of a session waits for a stopped creation to stop its
/// git and remove what it made, and for a discard to finish: the stop's
/// grace and a small checkout's removal, bounded so a git that hangs can't
/// hold the quit.
const SETTLE_WAIT: Duration = Duration::from_secs(3);

/// How many buckets a creation tries before it gives up.
const BUCKET_TRIES: usize = 32;

/// A git run's answer for the page, under the round it was asked in.
pub(crate) enum WorktreeResult {
    /// The repository, read for the menu (`App::worktree_read`).
    Read {
        round: u64,
        outcome: Result<WorktreeRepo, String>,
    },
    /// A worktree made, or why not (`App::worktree_created`).
    Created {
        round: u64,
        outcome: Result<WorktreeCreated, String>,
    },
    /// A checkout removed, or git's refusal (`App::worktree_removed`).
    Removed {
        round: u64,
        path: PathBuf,
        outcome: Result<(), String>,
    },
}

/// A switch, checked and ready: where the next session runs and what it
/// opens with ([`Session::switch_worktree`]).
pub(crate) struct NextSession {
    /// The directory it runs in, canonical.
    dir: PathBuf,
    /// What the session says on arriving ([`WorktreeSwitch::notice`]).
    notice: String,
    /// The conversation it opens with.
    opening: Opening,
}

/// The conversation the next session opens with.
enum Opening {
    /// This one, carried on in a copy recorded in the new directory.
    Carry,
    /// A fresh one.
    New,
    /// The one recorded in the checkout, taken and read before the switch so
    /// a failure leaves this session as it was.
    Resume(Box<LoadedSession>),
}

/// What crosses from one session to the next at a switch.
pub(crate) struct Carried {
    /// The one stdin reader (AGENTS.md invariant 1): handed on, never made
    /// again.
    pub(crate) events: Option<EventStream>,
    /// The herdr pane, kept rather than released and claimed again
    /// (`docs/cli/herdr.md`).
    pub(crate) herdr: Option<HerdrReporter>,
    /// The terminal's title as last written, so the next session neither
    /// saves the session's own title as the terminal's nor writes it again
    /// (`docs/screen/terminal-title.md`).
    pub(crate) titles: Option<alter_zero::terminal_title::Titles>,
    /// The directory the run started in, which per-directory state stays
    /// keyed on (`Session::started_in`).
    pub(crate) started_in: PathBuf,
    /// What the next session opens with and says.
    pub(crate) landing: Landing,
}

/// The next session's side of a switch ([`Session::land`]).
pub(crate) struct Landing {
    /// The conversation carried on, when it is.
    conversation: Option<CarriedConversation>,
    /// Whether the conversation is one the checkout recorded, brought back
    /// by the startup directive.
    resumed: bool,
    /// The wait for a recap, with what the terminal has said of its focus: it
    /// says so once, and won't again (`docs/slash-commands/recap.md`).
    recap_timer: AwayTimer,
    /// The notice naming the new directory.
    notice: String,
    /// Why the process could not move into the directory, when it could not:
    /// the next session runs where this one did, and says so instead.
    failure: Option<String>,
}

/// The conversation a switch carries on.
struct CarriedConversation {
    items: Vec<HistoryItem>,
    /// The model its file names, which it carries on with.
    model: Option<ModelSelection>,
    /// Its title, which the copy goes by (`docs/screen/thread-title.md`).
    title: Option<String>,
    /// The objective and its progress (`docs/slash-commands/goal.md`).
    goal: Option<Goal>,
    /// The background shells that ended in it, oldest first
    /// (`docs/tools/background.md`).
    shells: Vec<BackgroundShell>,
    /// The id of the file it was recorded in, which the copy names
    /// (`SessionMeta::forked_from`).
    original: Option<String>,
}

impl Session<'_> {
    /// [`Action::ReadWorktrees`]: read the repository on a worker.
    pub(crate) fn read_worktrees(&mut self, round: u64) {
        let tx = self.worktree_tx.clone();
        let cwd = self.cwd.clone();
        let home = host::home_dir();
        let sessions = self.recorder.root().map(Path::to_path_buf);
        // The conversation on screen is not one to resume.
        let shown = self.recorder.active_path().map(Path::to_path_buf);
        let helper = self.registry.detach_helper();
        // Named as `/resume` names them (docs/screen/thread-title.md).
        let titles = self.app.settings().thread_title;
        thread::spawn(move || {
            let outcome = read_repository(
                helper.as_deref(),
                &cwd,
                home.as_deref(),
                sessions.as_deref(),
                shown.as_deref(),
                titles,
            );
            let _ = tx.send(WorktreeResult::Read { round, outcome });
        });
    }

    /// [`Action::CreateWorktree`]: make the worktree on a worker, under a
    /// token Esc or the page's close stops it with.
    pub(crate) fn create_worktree(&mut self, round: u64, source: WorktreeSource) {
        self.cancel_worktree_job();
        let cancel = CancelToken::new();
        self.worktree_cancel = Some(cancel.clone());
        let tx = self.worktree_tx.clone();
        let root = config::worktrees_root();
        let helper = self.registry.detach_helper();
        self.keep_worktree_worker(thread::spawn(move || {
            let outcome = create(helper.as_deref(), &source, root.as_deref(), &cancel);
            let _ = tx.send(WorktreeResult::Created { round, outcome });
        }));
    }

    /// Stop the creation running, if one is: its git is signalled, what it
    /// made is removed, and its answer — a page that moved on — is dropped.
    pub(crate) fn cancel_worktree_job(&mut self) {
        if let Some(cancel) = self.worktree_cancel.take() {
            cancel.cancel();
        }
    }

    /// Keep a worker that makes or discards a checkout, for the session's
    /// end to wait for ([`Session::settle_worktree_jobs`]); those that are
    /// done go.
    fn keep_worktree_worker(&mut self, worker: JoinHandle<()>) {
        self.worktree_workers.retain(|kept| !kept.is_finished());
        self.worktree_workers.push(worker);
    }

    /// At the end of a session, after [`Session::cancel_worktree_job`]: wait,
    /// for [`SETTLE_WAIT`] at most, until a stopped creation has stopped its
    /// git and removed what it made, and a discard has finished. git runs
    /// detached and outlives this process, but its worker does not: left
    /// behind by a quit, git would finish a checkout that nothing then
    /// removes.
    pub(crate) fn settle_worktree_jobs(&mut self) {
        let deadline = Instant::now() + SETTLE_WAIT;
        while self.worktree_workers.iter().any(|kept| !kept.is_finished())
            && Instant::now() < deadline
        {
            thread::sleep(POLL);
        }
        self.worktree_workers.clear();
    }

    /// [`Action::RemoveWorktree`]: `git worktree remove` on a worker. Never
    /// stopped part way: a removal cut short would leave half a checkout.
    pub(crate) fn remove_worktree(&mut self, round: u64, path: PathBuf) {
        let tx = self.worktree_tx.clone();
        let repo = self.cwd.clone();
        let root = config::worktrees_root();
        let helper = self.registry.detach_helper();
        thread::spawn(move || {
            let outcome = remove(helper.as_deref(), &repo, &path, root.as_deref());
            let _ = tx.send(WorktreeResult::Removed {
                round,
                path,
                outcome,
            });
        });
    }

    /// [`Action::DiscardWorktree`]: remove a worktree made for a page that
    /// moved on — on a worker, and only one under the worktrees root.
    pub(crate) fn discard_worktree(&mut self, checkout: PathBuf) {
        let Some(root) = config::worktrees_root() else {
            return;
        };
        let repo = self.cwd.clone();
        let helper = self.registry.detach_helper();
        self.keep_worktree_worker(thread::spawn(move || {
            discard(helper.as_deref(), &repo, &checkout, &root);
        }));
    }

    /// [`Action::CopyWorktreePath`]: the checkout's directory onto the
    /// clipboard.
    pub(crate) fn copy_worktree_path(&mut self, path: &Path) {
        let text = path.display().to_string();
        match self.copy_text(&text) {
            Ok(()) => self.toast(format!("Copied {text} to clipboard"), ToastKind::Info),
            Err(reason) => self.toast(format!("Copy failed: {reason}"), ToastKind::Error),
        }
    }

    /// A git run answered: hand it to the page, then do what the page asks
    /// next — a switch among it, which ends the loop. A removal whose page
    /// closed under it says what it did in a toast, the one place left to.
    pub(crate) fn on_worktree_result(&mut self, result: WorktreeResult) -> io::Result<Flow> {
        let action = match result {
            WorktreeResult::Read { round, outcome } => self.app.worktree_read(round, outcome),
            WorktreeResult::Created { round, outcome } => {
                // The job the page waits on has ended; a newer one keeps its
                // own token.
                if self
                    .app
                    .worktree_page
                    .as_ref()
                    .is_none_or(|page| page.round == round)
                {
                    self.worktree_cancel = None;
                }
                self.app.worktree_created(round, outcome)
            }
            WorktreeResult::Removed {
                round,
                path,
                outcome,
            } => {
                let waited = self.app.worktree_page.as_ref().is_some_and(|page| {
                    page.round == round && matches!(page.screen, WorktreeScreen::Removing { .. })
                });
                if waited {
                    self.app.worktree_removed(round, outcome)
                } else {
                    match outcome {
                        Ok(()) => {
                            self.toast(format!("Removed {}", path.display()), ToastKind::Info);
                        }
                        Err(error) => self.toast(error, ToastKind::Error),
                    }
                    Action::None
                }
            }
        };
        self.frame.schedule_frame();
        self.on_action(action)
    }

    /// [`Action::SwitchWorktree`]: check the switch, then end the loop for
    /// `event_loop::run` to start the next session. What can fail is tried
    /// first — the gates again, the directory, the conversation to resume —
    /// so a failure is a toast in this session, as it was.
    pub(crate) fn switch_worktree(&mut self, switch: WorktreeSwitch) -> Flow {
        if let Some(refusal) = self.app.worktree_refusal() {
            self.toast(refusal, ToastKind::Info);
            return Flow::Continue;
        }
        let Some(dir) = [&switch.dir, &switch.fallback]
            .into_iter()
            .find(|dir| dir.is_dir())
            .map(|dir| canonical(dir))
        else {
            self.toast(
                format!("{} is not there any more", switch.fallback.display()),
                ToastKind::Error,
            );
            return Flow::Continue;
        };
        let notice = switch.notice(&self.cwd, &dir);
        let opening = match switch.conversation {
            SwitchConversation::Carry => Opening::Carry,
            SwitchConversation::New => Opening::New,
            SwitchConversation::Resume(path) => match take_session(path, false) {
                Ok(loaded) => Opening::Resume(Box::new(loaded)),
                Err(error) => {
                    self.toast(error, ToastKind::Error);
                    return Flow::Continue;
                }
            },
        };
        self.next_session = Some(NextSession {
            dir,
            notice,
            opening,
        });
        Flow::Quit
    }

    /// The switch the loop ended for, if it ended for one.
    pub(crate) fn take_next_session(&mut self) -> Option<NextSession> {
        self.next_session.take()
    }

    /// Take the session apart for the next one (`docs/sessions/worktree.md`):
    /// what a quit does ([`Session::wind_down`]), except that the stdin
    /// reader and the herdr pane are kept, and the conversation too when it
    /// carries on; then move the process into the new directory. Hands back
    /// the next session's startup directive — the run's system prompt
    /// flags, the permission mode the user had — and what crosses.
    pub(crate) fn hand_over(
        mut self,
        next: NextSession,
        system_prompt: SystemPromptFlags,
    ) -> (Startup, Carried) {
        let NextSession {
            dir,
            notice,
            opening,
        } = next;
        // A `/login` device flow parks its worker for minutes; it belongs to
        // this session (docs/providers/copilot.md).
        self.cancel_device_login();
        // Carrying on or resuming ends this conversation as a `/resume`
        // switch does; a new one, as `/clear` does (docs/extensions/hooks.md).
        let reason = if matches!(opening, Opening::New) {
            "clear"
        } else {
            "resume"
        };
        self.wind_down(reason);
        let conversation = matches!(opening, Opening::Carry).then(|| CarriedConversation {
            original: self.recorder.session_id().map(str::to_string),
            model: self.recorder.conversation_model(),
            title: self.app.recorded_thread_title().map(str::to_string),
            goal: self.app.goal().cloned(),
            shells: self.app.finished_shells().iter().rev().cloned().collect(),
            items: std::mem::take(&mut self.app.history),
        });
        let resumed = matches!(opening, Opening::Resume(_));
        let startup = Startup {
            session: match opening {
                Opening::Resume(loaded) => Some(StartupSession::Load(loaded)),
                Opening::Carry | Opening::New => None,
            },
            prompt: None,
            // The mode the user had, which the next directory's saved one
            // does not outrank: it is the run's (docs/tools/permissions.md).
            permission_mode: self.permissions.mode(),
            print: None,
            system_prompt,
        };
        let failure = std::env::set_current_dir(&dir)
            .err()
            .map(|error| format!("Could not move into {}: {error}", dir.display()));
        let carried = Carried {
            events: self.events.take(),
            herdr: self.herdr.take(),
            titles: self.titles.take(),
            started_in: self.started_in.clone(),
            landing: Landing {
                conversation,
                resumed,
                recap_timer: self.recap_timer.handed_on(),
                notice,
                failure,
            },
        };
        (startup, carried)
    }

    /// The next session's side of a switch, once it is built and its
    /// startup directive applied: a carried conversation installed as a
    /// copy of the one left, recorded here at once. Returns the toast the
    /// first frame raises: why the move failed, or the new directory when
    /// nothing else says it.
    pub(crate) fn land(&mut self, landing: Landing) -> Option<(String, ToastKind)> {
        let Landing {
            conversation,
            resumed,
            recap_timer,
            notice,
            failure,
        } = landing;
        self.recap_timer = recap_timer;
        let moved = failure.is_none();
        let carried = conversation.is_some();
        if let Some(conversation) = conversation {
            self.carry_conversation(conversation, moved.then_some(notice.as_str()));
        }
        match failure {
            Some(failure) => Some((failure, ToastKind::Error)),
            // The notice is in the conversation, and a resume raises its
            // own toasts — a restored checkpoint is news worth keeping.
            None if carried || resumed => None,
            None => Some((
                format!("Working directory changed to {}", self.cwd_display),
                ToastKind::Info,
            )),
        }
    }

    /// Install `conversation` as a fork of the one left
    /// (`docs/sessions/fork.md`): pictures of its own, the model it ran
    /// on, its title, goal and finished shells, a new file recorded in this
    /// directory and naming the original —
    /// and, when the move happened, the `notice` for the model, whose
    /// history is full of the old checkout's paths. The checkpoint chain
    /// stays with the old directory's store; this session's start snapshot
    /// is where a rewind past the switch comes back to.
    fn carry_conversation(&mut self, conversation: CarriedConversation, notice: Option<&str>) {
        let CarriedConversation {
            mut items,
            model,
            title,
            goal,
            shells,
            original,
        } = conversation;
        let arrival = self
            .recorder
            .checkpoints()
            .first()
            .map(|checkpoint| checkpoint.commit.clone());
        own_pictures(&mut items, &self.paste_dir);
        self.app.load_session(items);
        // The copy goes by the conversation's title, which its file takes at
        // the sync below (docs/screen/thread-title.md).
        self.app.restore_thread_title(title);
        self.app.show_goal_snapshot(goal);
        self.app.restore_finished_shells(shells);
        self.sync_task_registry();
        let restored = self.restore_session_model(model.as_ref());
        self.recorder.start_fork(original);
        self.record_session_model(false);
        if let Some(notice) = notice {
            self.app.record_system_message(notice);
        }
        if let Some(commit) = arrival {
            self.recorder.record_checkpoint(checkpoint::Checkpoint {
                after: self.app.history.len(),
                commit,
            });
        }
        // Written now, so the SessionStart that announces the copy names its
        // transcript (docs/extensions/hooks.md).
        self.sync_rollout();
        self.models.set_session_source("resume");
        if let Some(failure) = restored.failure {
            self.toast(failure, ToastKind::Error);
        }
    }

    /// A switch's first frame: the screen the last session left rebuilt
    /// whole — the banner on top, naming the new directory — rather than a
    /// launch's rows added under it (AGENTS.md invariant 3). It opens a
    /// session as a launch does, so over an empty conversation its mascot
    /// makes its entrance (`docs/screen/mascot-animation.md`).
    pub(crate) fn paint_landing(&mut self, toast: Option<(String, ToastKind)>) -> io::Result<()> {
        self.enter_from_banner();
        self.repaint_conversation()?;
        self.frame.schedule_frame();
        if let Some((text, kind)) = toast {
            self.toast(text, kind);
        }
        Ok(())
    }
}

/// Read the repository `cwd` is in, for the menu: its checkouts with what
/// each has checked out and changed, the commits a detached one alone
/// holds, and the newest conversation recorded in each — by its title when
/// `titles` ([`conversation_of`]). `helper` is the detach helper every git
/// here starts through ([`run`]).
fn read_repository(
    helper: Option<&Path>,
    cwd: &Path,
    home: Option<&Path>,
    sessions: Option<&Path>,
    shown: Option<&Path>,
    titles: bool,
) -> Result<WorktreeRepo, String> {
    let located = read(
        helper,
        cwd,
        &["rev-parse", "--show-toplevel", "--show-prefix"],
    )
    .map_err(|error| refusal(&error))?;
    let mut lines = located.split(|&byte| byte == b'\n');
    let top = lines
        .next()
        .filter(|line| !line.is_empty())
        .map(path_from_bytes)
        .ok_or_else(|| NOT_A_REPOSITORY.to_string())?;
    let prefix = String::from_utf8_lossy(lines.next().unwrap_or_default()).into_owned();
    // Every path compared below is canonical, as the process's own
    // directory is: git prints them as they were given.
    let current = canonical(&top);
    let head = read(
        helper,
        &current,
        &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
    )
    .ok()
    .map(|out| String::from_utf8_lossy(&out).trim().to_string())
    .filter(|head| !head.is_empty())
    .ok_or_else(|| NO_COMMIT.to_string())?;
    // `-z` is git 2.36's; an older git lists the same records a line each.
    let listing = read(helper, &current, &["worktree", "list", "--porcelain", "-z"])
        .or_else(|_| read(helper, &current, &["worktree", "list", "--porcelain"]))?;
    let mut entries = worktree::parse_worktree_list(&listing);
    for entry in &mut entries {
        entry.path = canonical(&entry.path);
    }
    let name = entries.first().map_or_else(
        || worktree::checkout_name(&current, false),
        |main| worktree::checkout_name(&main.path, main.bare),
    );
    let changed = changed_in(helper, &current).unwrap_or(0);
    let paths: Vec<PathBuf> = entries.iter().map(|entry| entry.path.clone()).collect();
    // Heads alone: a checkout shows only its newest conversation, whose
    // title `conversation_of` reads once it is known.
    let recorded = list_sessions(sessions, shown, Titles::Skip);
    let newest = worktree::newest_conversations(&paths, &recorded);
    let checkouts = entries
        .into_iter()
        .zip(newest)
        .map(|(entry, conversation)| {
            let present = !entry.bare && entry.prunable.is_none() && entry.path.is_dir();
            let changed = if entry.path == current {
                Some(changed)
            } else if present {
                changed_in(helper, &entry.path)
            } else {
                None
            };
            let unreachable = match &entry.head {
                Some(head) if entry.detached => unreachable_from(helper, &current, head),
                _ => 0,
            };
            WorktreeCheckout {
                display: ui::display_cwd(&entry.path, home),
                changed,
                unreachable,
                conversation: conversation.map(|summary| conversation_of(summary, titles)),
                worktree: entry,
            }
        })
        .collect();
    Ok(WorktreeRepo {
        current,
        prefix,
        head,
        changed,
        name,
        checkouts,
    })
}

/// The browser's **Resume** of the listed `summary`: named by its thread
/// title when `titles` — the **Thread title** row is on — and its file's
/// tail holds one, as the `/resume` picker names it, else by its first
/// message (`docs/screen/thread-title.md`).
fn conversation_of(summary: &session::SessionSummary, titles: bool) -> WorktreeConversation {
    let title = titles.then(|| read_title(&summary.path)).flatten();
    WorktreeConversation {
        path: summary.path.clone(),
        cwd: PathBuf::from(&summary.cwd),
        name: title.unwrap_or_else(|| summary.preview.clone()),
        age: session::relative_age(summary.updated_secs),
    }
}

/// How many paths have changes in the checkout at `dir` — untracked files
/// too, which a new worktree does not get either.
fn changed_in(helper: Option<&Path>, dir: &Path) -> Option<usize> {
    read(
        helper,
        dir,
        &["status", "--porcelain", "-z", "--untracked-files=normal"],
    )
    .ok()
    .map(|status| worktree::changed_count(&status))
}

/// How many commits `head` has that no branch, tag or remote branch
/// reaches — what removing a checkout detached at it would lose.
fn unreachable_from(helper: Option<&Path>, repo: &Path, head: &str) -> usize {
    read(
        helper,
        repo,
        &[
            "rev-list",
            "--count",
            head,
            "--not",
            "--branches",
            "--tags",
            "--remotes",
        ],
    )
    .ok()
    .and_then(|count| String::from_utf8_lossy(&count).trim().parse().ok())
    .unwrap_or(0)
}

/// The menu's words for a repository that can't be read.
fn refusal(error: &str) -> String {
    if error.starts_with(SPAWN_FAILED) {
        NO_GIT.to_string()
    } else if error.contains("not a git repository") || error.contains("must be run in a work tree")
    {
        NOT_A_REPOSITORY.to_string()
    } else {
        error.to_string()
    }
}

/// Make the worktree `source` asks for: a bucket of its own claimed under
/// the worktrees root, then `git worktree add --detach` at the commit the
/// page showed. Whatever a failed or stopped creation made is removed.
fn create(
    helper: Option<&Path>,
    source: &WorktreeSource,
    root: Option<&Path>,
    cancel: &CancelToken,
) -> Result<WorktreeCreated, String> {
    let root = root.ok_or_else(|| NO_HOME.to_string())?;
    fs::create_dir_all(root)
        .map_err(|error| format!("Cannot create {}: {error}", root.display()))?;
    let root = canonical(root);
    let checkout = claim(&root, &source.name)?;
    let mut command = git(&source.repo);
    command
        .args(["worktree", "add", "--quiet", "--detach"])
        .arg(&checkout)
        .arg(&source.head);
    // The checkout runs the user's own filters and `post-checkout` hook:
    // in their locale, not the one the reads parse git's words in.
    match std::env::var_os("LC_ALL") {
        Some(locale) => command.env("LC_ALL", locale),
        None => command.env_remove("LC_ALL"),
    };
    if let Err(error) = run(command, helper, CREATE_TIMEOUT, Some(cancel)) {
        roll_back(helper, &source.repo, &checkout);
        return Err(error);
    }
    // The subdirectory the session was in, when the commit has it.
    let below = checkout.join(&source.prefix);
    let dir = if !source.prefix.is_empty() && below.is_dir() {
        below
    } else {
        checkout.clone()
    };
    Ok(WorktreeCreated { checkout, dir })
}

/// A bucket of its own under `root` for a checkout named `name`, claimed
/// with an atomic `mkdir` so two sessions never pick the same one; the
/// checkout's directory itself is git's to make.
fn claim(root: &Path, name: &str) -> Result<PathBuf, String> {
    for _ in 0..BUCKET_TRIES {
        let bucket = u16::from_le_bytes(host::random_bytes::<2>());
        let checkout = worktree::managed_checkout(root, bucket, name);
        let Some(dir) = checkout.parent() else {
            continue;
        };
        match fs::create_dir(dir) {
            Ok(()) => return Ok(checkout),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("Cannot create {}: {error}", dir.display())),
        }
    }
    Err(format!("No free directory left under {}", root.display()))
}

/// `git worktree remove` without `--force`, so git still refuses a
/// checkout with changes and says why. A checkout this app made leaves an
/// empty bucket behind, which goes too.
fn remove(
    helper: Option<&Path>,
    repo: &Path,
    path: &Path,
    root: Option<&Path>,
) -> Result<(), String> {
    let mut command = git(repo);
    command.args(["worktree", "remove"]).arg(path);
    run(command, helper, REMOVE_TIMEOUT, None)?;
    if let Some(root) = root.map(canonical)
        && worktree::managed_checkout_of(&root, path).as_deref() == Some(path)
        && let Some(bucket) = path.parent()
    {
        let _ = fs::remove_dir(bucket);
    }
    Ok(())
}

/// Remove a worktree this app made that nothing will use. Anything that is
/// not a checkout under `root` is left alone.
fn discard(helper: Option<&Path>, repo: &Path, checkout: &Path, root: &Path) {
    let root = canonical(root);
    if worktree::managed_checkout_of(&root, checkout).as_deref() == Some(checkout) {
        roll_back(helper, repo, checkout);
    }
}

/// Undo a creation: git forgets the checkout — forced twice, past the lock
/// a creation holds while it runs — and its bucket goes with whatever a
/// stopped checkout left in it.
fn roll_back(helper: Option<&Path>, repo: &Path, checkout: &Path) {
    let mut command = git(repo);
    command
        .args(["worktree", "remove", "--force", "--force"])
        .arg(checkout);
    let _ = run(command, helper, REMOVE_TIMEOUT, None);
    if let Some(bucket) = checkout.parent() {
        let _ = fs::remove_dir_all(bucket);
    }
}

/// `path` with its symlinks resolved, or as it is when it can't be (a
/// directory that is gone).
fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// One read: `git {args}` in `dir`.
fn read(helper: Option<&Path>, dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = git(dir);
    command.args(args);
    run(command, helper, READ_TIMEOUT, None)
}

/// Run `command` to its end, or until `timeout` or `cancel` stops it: its
/// stdout when it succeeds, else what it said on stderr. It starts detached
/// from the terminal ([`spawn_detached`]), `helper` being the detach
/// helper, and leads a process group of its own, so a stop reaches what it
/// started too — a hook, a filter.
fn run(
    command: Command,
    helper: Option<&Path>,
    timeout: Duration,
    cancel: Option<&CancelToken>,
) -> Result<Vec<u8>, String> {
    let mut child =
        spawn_detached(&command, helper).map_err(|error| format!("{SPAWN_FAILED}: {error}"))?;
    let stdout = Drain::start(child.stdout.take(), OUTPUT_LIMIT);
    let stderr = Drain::start(child.stderr.take(), ERROR_LIMIT);
    let started = Instant::now();
    let status = loop {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            stop(&mut child);
            return Err(CANCELLED.to_string());
        }
        if started.elapsed() >= timeout {
            stop(&mut child);
            return Err(format!(
                "git was stopped after {} seconds",
                timeout.as_secs()
            ));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(POLL),
            Err(error) => {
                stop(&mut child);
                return Err(format!("Cannot wait for git: {error}"));
            }
        }
    };
    // A process git started can outlive it and hold the pipes open: on
    // Windows its job is closed before they are read, as the plugin store's
    // git does, rather than waiting out DRAIN_WAIT.
    #[cfg(windows)]
    alter_zero::subprocess::kill_process_group(&mut child);
    let output = stdout.finish();
    let said = stderr.finish();
    if status.success() {
        Ok(output)
    } else {
        Err(git_words(&said).unwrap_or_else(|| format!("git failed ({status})")))
    }
}

/// Start `command` the way every shell child starts
/// (`docs/tools/tty-detach.md`): in a session of its own with no
/// controlling terminal, stdin empty and output piped. A hook, filter or
/// helper git runs that reaches for `/dev/tty` — a passphrase prompt, an
/// `exec < /dev/tty` — then fails at once, rather than drawing over the
/// screen and reading the user's keys, or stopping the creation until Esc.
///
/// The detach tiers start a shell line, so the program and its arguments
/// ride in the environment ([`exec_line`]): none needs quoting, and a path
/// may be any bytes. On Windows the program starts as itself, without a
/// console and in a Job Object of its own, as the plugin store's git does
/// (`docs/architecture/windows.md`).
fn spawn_detached(command: &Command, helper: Option<&Path>) -> io::Result<ShellChild> {
    let program = located(command)?;
    #[cfg(unix)]
    {
        let words: Vec<&OsStr> = std::iter::once(program.as_os_str())
            .chain(command.get_args())
            .collect();
        alter_zero::subprocess::spawn_shell_with(helper, &exec_line(words.len()), |shell| {
            if let Some(dir) = command.get_current_dir() {
                shell.current_dir(dir);
            }
            for (name, value) in command.get_envs() {
                match value {
                    Some(value) => shell.env(name, value),
                    None => shell.env_remove(name),
                };
            }
            for (index, word) in words.iter().enumerate() {
                shell.env(word_variable(index), word);
            }
        })
    }
    #[cfg(windows)]
    {
        let _ = helper;
        let args: Vec<&OsStr> = command.get_args().collect();
        alter_zero::subprocess::spawn_program_with(&program, &args, |child| {
            if let Some(dir) = command.get_current_dir() {
                child.current_dir(dir);
            }
            for (name, value) in command.get_envs() {
                match value {
                    Some(value) => child.env(name, value),
                    None => child.env_remove(name),
                };
            }
        })
    }
}

/// `command`'s program: a path as it is, a bare name looked up on `PATH`
/// (with `.exe` on Windows), its relative entries skipped as for every
/// program the app runs
/// ([`find_on_path`](alter_zero::subprocess::find_on_path)), so a missing
/// one is a spawn error, as a direct spawn's is.
fn located(command: &Command) -> io::Result<PathBuf> {
    let named = Path::new(command.get_program());
    if named.components().count() > 1 {
        return Ok(named.to_path_buf());
    }
    let name = named.to_string_lossy();
    #[cfg(windows)]
    let name = if named.extension().is_none() {
        format!("{name}.exe").into()
    } else {
        name
    };
    alter_zero::subprocess::find_on_path(
        &name,
        std::env::var_os("PATH").as_deref(),
        alter_zero::subprocess::is_executable_file,
    )
    .ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} is not on PATH", named.display()),
        )
    })
}

/// The shell line that runs the `count` words [`spawn_detached`] put in the
/// environment: read back into `"$@"`, unset so that git and its hooks
/// don't inherit them, then exec'd.
#[cfg(unix)]
fn exec_line(count: usize) -> String {
    let names: Vec<String> = (0..count).map(word_variable).collect();
    let words: String = names.iter().map(|name| format!(" \"${name}\"")).collect();
    format!("set --{words}; unset {}; exec \"$@\"", names.join(" "))
}

/// The variable that carries word `index` of a detached command.
#[cfg(unix)]
fn word_variable(index: usize) -> String {
    format!("ALTER_ZERO_WORKTREE_WORD_{index}")
}

/// What git said went wrong: its `fatal:` and `error:` lines without the
/// prefix, else everything it said, on one line.
fn git_words(stderr: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let flagged: Vec<&str> = lines
        .iter()
        .filter_map(|line| {
            line.strip_prefix("fatal: ")
                .or_else(|| line.strip_prefix("error: "))
        })
        .collect();
    let words = if flagged.is_empty() { lines } else { flagged }.join(" ");
    (!words.is_empty()).then(|| words.chars().take(500).collect())
}

/// Stop a running git: SIGTERM to its group, so git removes a half-made
/// worktree itself, then SIGKILL to whatever of the group is left. On
/// Windows its Job Object is closed, which stops all of it at once.
fn stop(child: &mut ShellChild) {
    #[cfg(unix)]
    {
        if let Some(group) = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        {
            use rustix::process::{Signal, kill_process_group};
            let _ = kill_process_group(group, Signal::TERM);
            let deadline = Instant::now() + STOP_GRACE;
            while Instant::now() < deadline && matches!(child.try_wait(), Ok(None)) {
                thread::sleep(POLL);
            }
            let _ = kill_process_group(group, Signal::KILL);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(windows)]
    alter_zero::subprocess::kill_process_group(child);
}

/// A pipe read to its end on a thread of its own, keeping the first
/// `limit` bytes — so a chatty git never blocks on a full pipe, and a
/// process a hook left running with the pipe open holds the answer up for
/// [`DRAIN_WAIT`] at most.
struct Drain {
    kept: Arc<Mutex<Vec<u8>>>,
    reader: Option<JoinHandle<()>>,
}

impl Drain {
    fn start(pipe: Option<impl Read + Send + 'static>, limit: usize) -> Self {
        let kept = Arc::new(Mutex::new(Vec::new()));
        let reader = pipe.map(|mut pipe| {
            let kept = Arc::clone(&kept);
            thread::spawn(move || {
                let mut buffer = [0_u8; 8192];
                while let Ok(count) = pipe.read(&mut buffer) {
                    if count == 0 {
                        break;
                    }
                    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                    let room = limit.saturating_sub(kept.len());
                    kept.extend_from_slice(&buffer[..count.min(room)]);
                }
            })
        });
        Self { kept, reader }
    }

    /// What was read, once the pipe closed or [`DRAIN_WAIT`] ran out.
    fn finish(self) -> Vec<u8> {
        if let Some(reader) = self.reader {
            let deadline = Instant::now() + DRAIN_WAIT;
            while !reader.is_finished() && Instant::now() < deadline {
                thread::sleep(POLL);
            }
            if reader.is_finished() {
                let _ = reader.join();
            }
        }
        std::mem::take(&mut *self.kept.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::{NO_GIT, READ_TIMEOUT, SPAWN_FAILED, conversation_of, refusal, run};
    use alter_zero::session::{self, SessionSummary};

    /// A checkout's newest conversation goes by the name `/resume` lists it
    /// under: its title while the row shows titles, else what was asked
    /// (docs/screen/thread-title.md).
    #[test]
    fn a_checkouts_conversation_goes_by_its_title_while_titles_show() {
        let dir = tempfile::tempdir().expect("tempdir");
        let titled = dir.path().join("titled.jsonl");
        let title = session::thread_title_line("Fix the login form", "t");
        std::fs::write(&titled, format!("{title}\n")).expect("write");
        let summary = SessionSummary {
            path: titled,
            cwd: "/repo".into(),
            preview: "the login form times out".into(),
            ..SessionSummary::default()
        };
        assert_eq!(conversation_of(&summary, true).name, "Fix the login form");
        assert_eq!(
            conversation_of(&summary, false).name,
            "the login form times out"
        );
        let untitled = SessionSummary {
            path: dir.path().join("gone.jsonl"),
            ..summary
        };
        assert_eq!(
            conversation_of(&untitled, true).name,
            "the login form times out"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_detached_command_keeps_its_words_environment_and_directory() {
        use std::ffi::OsStr;
        use std::fs;
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().expect("a directory");
        let mut command = Command::new("sh");
        command
            .current_dir(dir.path())
            .arg("-c")
            .arg(
                r#"printf '%s|' "$@" "$KEPT" "${HOME-removed}" "${ALTER_ZERO_WORKTREE_WORD_0-unset}"; pwd -P"#,
            )
            .arg("sh")
            .args(["two words", "it's", "$HOME", "a\nb"])
            .arg(OsStr::from_bytes(b"\xff"))
            .env("KEPT", "kept")
            .env_remove("HOME");
        let output = run(command, None, READ_TIMEOUT, None).expect("it runs");
        let mut expected = b"two words|it's|$HOME|a\nb|\xff|kept|removed|unset|".to_vec();
        let real = fs::canonicalize(dir.path()).expect("the directory resolves");
        expected.extend_from_slice(real.as_os_str().as_bytes());
        expected.push(b'\n');
        assert_eq!(
            String::from_utf8_lossy(&output),
            String::from_utf8_lossy(&expected)
        );
        assert_eq!(output, expected);
    }

    #[test]
    fn a_program_missing_from_path_could_not_be_run() {
        let command = Command::new("alter-zero-no-such-program");
        let error = run(command, None, READ_TIMEOUT, None).expect_err("nothing to run");
        assert!(error.starts_with(SPAWN_FAILED), "{error}");
        assert_eq!(refusal(&error), NO_GIT);
    }
}
