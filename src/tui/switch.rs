//! Ending the session and starting it again in another directory
//! (`docs/sessions/worktree.md` *The session restarts in the new directory*).
//!
//! Whoever switches checks everything that can fail first, then leaves a
//! [`NextSession`] on the session and ends the loop. The session is taken
//! apart by [`Session::hand_over`], and `event_loop::run` builds the next one
//! in the new directory with what crosses ([`Carried`]): the one stdin reader
//! (AGENTS.md invariant 1), the herdr pane, and the conversation when it
//! carries on, which [`Session::land`] installs there.

use std::io;
use std::path::PathBuf;

use ratatui::crossterm::event::EventStream;

use alter_zero::app::{BackgroundShell, HistoryItem, ToastKind};
use alter_zero::checkpoint;
use alter_zero::goal::Goal;
use alter_zero::llm::ModelSelection;
use alter_zero::recap::AwayTimer;

use super::Session;
use super::herdr::HerdrReporter;
use super::resume::own_pictures;
use super::startup::{LoadedSession, Startup, StartupSession, SystemPromptFlags};

/// A switch, checked and ready: where the next session runs and what it
/// opens with ([`Session::switch_worktree`]).
pub(crate) struct NextSession {
    /// The directory it runs in, canonical.
    pub(super) dir: PathBuf,
    /// What the session says on arriving
    /// ([`WorktreeSwitch::notice`](alter_zero::app::WorktreeSwitch::notice)).
    pub(super) notice: String,
    /// The conversation it opens with.
    pub(super) opening: Opening,
}

/// The conversation the next session opens with.
pub(super) enum Opening {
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
