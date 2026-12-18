//! herdr support at the boundary (`docs/cli/herdr.md`): finding the herdr
//! pane or the herdr-core terminal and the name herdr can resume this binary
//! by, and feeding the library's [`Tracker`] what the session is doing at
//! every loop bottom: its reports into the [`Reporter`]'s worker in a herdr
//! pane, or to the terminal as [`Escapes`] in herdr-core.
//!
//! The loop never touches the socket: [`Session::sync_herdr`] derives the
//! session's activity (`herdr::activity`, pure) and posts a report only when
//! the tracker says something changed — a compare on the common path, no
//! I/O — and the worker writes it, retries a failed one, keeps a delivered
//! one alive and releases the pane last, under bounded waits throughout.
//! The loop writes herdr-core's status and Herdr Desktop's window title
//! between frames, each only when it changes.

use std::path::{Path, PathBuf};

use alter_zero::herdr::{self, Escapes, Host, Reporter, Tracker};

use super::Session;

/// The desktop app's own lookup order, including its overrides on Windows.
fn desktop_home() -> Option<PathBuf> {
    let path = |key: &str| {
        std::env::var_os(key)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    };
    path("HERDR_APP_HOME").or_else(|| {
        path("XDG_CONFIG_HOME")
            .or_else(|| super::host::home_dir().map(|home| home.join(".config")))
            .map(|config| config.join("herdr-app"))
    })
}

/// The explicit `herdr install` command. The desktop may be on a different
/// machine, so the running session never tries to install there itself.
pub(crate) fn install_profile() -> i32 {
    let bin = super::startup::bin_name();
    let Some(home) = desktop_home() else {
        eprintln!("{bin} herdr install: cannot find the home directory. Set HERDR_APP_HOME");
        return 1;
    };
    let path = home.join("programs.json");
    match herdr::profile::install(&home) {
        Ok(()) => {
            println!(
                "{} profile ready in {}",
                alter_zero::APP_NAME,
                path.display()
            );
            0
        }
        Err(error) => {
            eprintln!(
                "{bin} herdr install: cannot install the profile in {}: {error}",
                path.display()
            );
            1
        }
    }
}

/// Where the session's reports go.
enum Line {
    /// A herdr pane's socket, through the worker.
    Socket(Reporter),
    /// A herdr-core terminal: escapes the loop writes to it.
    Terminal { escapes: Escapes, titles: bool },
}

/// The session's line to herdr: what to tell it, and where that goes.
pub(crate) struct HerdrReporter {
    tracker: Tracker,
    line: Line,
    /// A turn was stopped since the last sync — Esc, `/clear`, `/archive` —
    /// so its end is idle rather than herdr-core's done.
    interrupted: bool,
}

impl HerdrReporter {
    /// The reporter for the herdr pane or the herdr-core terminal this
    /// process runs in — `None` outside both and with `ALTER_ZERO_HERDR` off,
    /// and for a herdr pane off Unix or when its worker cannot be started.
    pub(crate) fn start() -> Option<Self> {
        let (tracker, line) = match herdr::host(|key| std::env::var(key).ok())? {
            Host::Pane(pane) => {
                if !cfg!(unix) {
                    return None;
                }
                let reporter = Reporter::spawn(pane)?;
                (Tracker::new(resume_bin()), Line::Socket(reporter))
            }
            // The escape carries no resume command, so there is no name to
            // look up on `PATH`.
            Host::Terminal => (
                Tracker::new(None),
                Line::Terminal {
                    escapes: Escapes::default(),
                    // GNU Screen truncates Unicode titles to bytes, which
                    // can turn ordinary text into terminal controls. TERM
                    // alone is ambiguous because tmux also uses "screen".
                    titles: std::env::var_os("STY").is_none(),
                },
            ),
        };
        Some(Self {
            tracker,
            line,
            interrupted: false,
        })
    }

    /// The session works in `dir` when the pane's shell is not in it, after
    /// `-C` or a `/worktree` switch, and `None` when it is: the resume
    /// command starts there. A path that is not UTF-8 goes as near as it
    /// can, so a restore fails to find it rather than resuming elsewhere.
    pub(crate) fn set_dir(&mut self, dir: Option<&Path>) {
        let dir = dir.map(Path::to_string_lossy);
        self.tracker.set_dir(dir.as_deref());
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
        // A title can arrive without a change of activity or session id.
        if let Line::Terminal {
            escapes,
            titles: true,
        } = &mut herdr.line
            && let Some(title) = escapes.title(self.app.thread_title())
        {
            let _ = self.term.write_escape(&title);
        }
        // Stopping a turn ends it at once, so this sync is the one that
        // reports the end, or a queued message's turn already under way.
        let interrupted = std::mem::take(&mut herdr.interrupted);
        let activity = herdr::activity(&self.app);
        let Some(report) = herdr.tracker.update(&activity, self.recorder.session_id()) else {
            return;
        };
        match &mut herdr.line {
            Line::Socket(reporter) => reporter.post(report),
            Line::Terminal { escapes, .. } => {
                if let Some(escape) = escapes.update(&report.status, interrupted) {
                    // A write that fails is the terminal gone, which the
                    // next paint reports.
                    let _ = self.term.write_escape(&escape);
                }
            }
        }
    }

    /// The turn ended on a backend `error`: hold the pane blocked on it —
    /// what herdr flags as needing attention, where idle would announce the
    /// work done — until a turn starts again or the conversation is replaced
    /// or rewound.
    pub(crate) fn herdr_turn_failed(&mut self, error: &str) {
        if let Some(herdr) = self.herdr.as_mut() {
            herdr.tracker.fail(error, self.app.history_generation());
        }
    }

    /// The turn was stopped before it finished (`Session::abandon_inflight`):
    /// the protocol herdr-core speaks asks for idle on a cancel, not done.
    pub(crate) fn herdr_interrupted(&mut self) {
        if let Some(herdr) = self.herdr.as_mut() {
            herdr.interrupted = true;
        }
    }

    /// Hand the pane back to herdr on the way out, waiting at most
    /// `herdr::RELEASE_WAIT` for it to land (dropping the reporter releases
    /// it too, which is what covers a loop that bails out on an error), or
    /// clear what the herdr-core terminal was told, so it keeps no done or
    /// error for a process that has gone.
    pub(crate) fn release_herdr(&mut self) {
        let Some(herdr) = self.herdr.as_mut() else {
            return;
        };
        match &mut herdr.line {
            Line::Socket(reporter) => reporter.release(herdr::RELEASE_WAIT),
            Line::Terminal { escapes, .. } => {
                if let Some(title) = escapes.title(None) {
                    let _ = self.term.write_escape(&title);
                }
                if let Some(clear) = escapes.clear() {
                    let _ = self.term.write_escape(clear);
                }
            }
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
