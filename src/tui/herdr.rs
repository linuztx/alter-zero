//! herdr reporting at the terminal boundary (`docs/cli/herdr.md`).
//!
//! The loop owns the terminal. It writes herdr-core's OSC 7501 sequences
//! between frames, never from a worker. Original herdr's socket has a
//! dedicated [`Reporter`] for retries, keepalive and release on quit.

use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use alter_zero::herdr::{self, Reporter, Tracker, Transport};

use super::Session;

/// One active transport. Only the original socket needs a worker.
pub(crate) struct HerdrReporter {
    pub(super) tracker: Tracker,
    socket: Option<Reporter>,
}

impl HerdrReporter {
    /// Called only for interactive sessions, after the first frame.
    pub(crate) fn start() -> Option<Self> {
        let transport =
            herdr::transport(|key| std::env::var(key).ok(), || io::stdout().is_terminal())?;
        match transport {
            Transport::Socket(pane) => {
                if !cfg!(unix) {
                    return None;
                }
                Some(Self {
                    tracker: Tracker::new(resume_bin()),
                    socket: Some(Reporter::spawn(pane)?),
                })
            }
            Transport::Osc7501 => Some(Self {
                tracker: Tracker::default(),
                socket: None,
            }),
        }
    }

    /// The session works in `dir` when the pane's shell is not in it, after
    /// `-C` or a `/worktree` switch, and `None` when it is: the resume
    /// command starts there. A path that is not UTF-8 goes as near as it
    /// can, so a restore fails to find it rather than resuming elsewhere.
    pub(crate) fn set_dir(&mut self, dir: Option<&Path>) {
        if self.socket.is_some() {
            let dir = dir.map(Path::to_string_lossy);
            self.tracker.set_dir(dir.as_deref());
        }
    }

    /// Hand the pane back to herdr on the way out, waiting at most
    /// `herdr::RELEASE_WAIT` for it to land. (Dropping the reporter releases
    /// it too, which is what covers a loop that bails out on an error.)
    pub(crate) fn release(&mut self) {
        if let Some(socket) = &mut self.socket {
            socket.release(herdr::RELEASE_WAIT);
        }
    }
}

impl Session<'_> {
    /// Tell herdr what the session is doing now, when that changed — run at
    /// every loop bottom (after the recorder's sync, so a conversation's
    /// first message names the session its file was just created under) and
    /// once at the end of bootstrap. A no-op outside herdr.
    pub(crate) fn sync_herdr(&mut self) {
        let Some(herdr) = self.herdr.as_mut() else {
            return;
        };
        if let Some(socket) = &herdr.socket {
            let activity = herdr::activity(&self.app);
            if let Some(report) = herdr.tracker.update(&activity, self.recorder.session_id()) {
                socket.post(report);
            }
        } else if let Some(sequence) = herdr.tracker.update_osc7501(&self.app) {
            // No newline in an OSC. Flush stdout's line buffer now, even
            // if the session has just settled and may draw nothing more.
            let mut out = io::stdout().lock();
            let _ = out
                .write_all(sequence.as_bytes())
                .and_then(|()| out.flush());
        }
    }

    /// Hold a backend failure as error (blocked on the original socket)
    /// until a new turn starts or the conversation is replaced or rewound.
    pub(crate) fn herdr_turn_failed(&mut self, error: &str) {
        if let Some(herdr) = self.herdr.as_mut() {
            herdr.tracker.fail(error, self.app.history_generation());
        }
    }
}

/// The resume command's first word: the name this binary was invoked by, when
/// an executable of that name is on `PATH` — herdr types the resume command
/// into the pane's shell, so a name it cannot find there would fail exactly
/// when it is needed (and herdr replays no history for a pane that has one).
/// The name is the command (`az`); the file on `PATH` carries the platform's
/// executable suffix (`az.exe` on Windows).
fn resume_bin() -> Option<String> {
    let bin = super::startup::bin_name();
    alter_zero::subprocess::find_on_path(
        &format!("{bin}{}", std::env::consts::EXE_SUFFIX),
        std::env::var_os("PATH").as_deref(),
        alter_zero::subprocess::is_executable_file,
    )
    .map(|_: PathBuf| bin)
}
