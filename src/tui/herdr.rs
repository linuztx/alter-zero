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
//! herdr-core's escape is the one write the loop makes itself: a few dozen
//! bytes to the terminal, between frames, and only when the state changed.
//!
//! In a herdr-core terminal the session also gives the Herdr app its name
//! and icon, once, on a thread of its own ([`install_program`]): the entry
//! `herdr::program` builds, added to the app's `programs.json`.

use std::io;
use std::path::{Path, PathBuf};

use alter_zero::herdr::program::{self, Programs};
use alter_zero::herdr::{self, Escapes, Host, Reporter, Tracker};

use super::Session;

/// Where the session's reports go.
enum Line {
    /// A herdr pane's socket, through the worker.
    Socket(Reporter),
    /// A herdr-core terminal: escapes the loop writes to it.
    Terminal(Escapes),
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
            Host::Terminal => {
                install_program();
                (Tracker::new(None), Line::Terminal(Escapes::default()))
            }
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
        // Stopping a turn ends it at once, so this sync is the one that
        // reports the end, or a queued message's turn already under way.
        let interrupted = std::mem::take(&mut herdr.interrupted);
        let activity = herdr::activity(&self.app);
        let Some(report) = herdr.tracker.update(&activity, self.recorder.session_id()) else {
            return;
        };
        match &mut herdr.line {
            Line::Socket(reporter) => reporter.post(report),
            Line::Terminal(escapes) => {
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
            Line::Terminal(escapes) => {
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

/// Give the Herdr app alter-zero's name and icon (`docs/cli/herdr.md` *The
/// agent's name and icon in the Herdr app*): the Crest icon and the entry
/// `herdr::program` builds, written into the app's folder on a thread of
/// its own, so a slow disk never holds up the session. Herdr reads
/// `programs.json` live. A failure costs nothing but the icon, so it is
/// silent.
fn install_program() {
    let home = super::host::home_dir();
    let Some(dir) = program::app_dir(|key| std::env::var(key).ok(), home.as_deref()) else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("herdr-program".into())
        .spawn(move || {
            let _ = write_program(&dir);
        });
}

/// Write the icon when it is missing or not this build's, and add the entry
/// to `programs.json` when it has none — only into a folder the Herdr app
/// made: herdr-core alone has no use for one, so none is created. Only a
/// regular file is replaced, keeping its permissions: a symlink (a dotfiles
/// manager's) or anything else stays as it is.
fn write_program(dir: &Path) -> io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    let icon = dir.join(program::ICON);
    if let Ok(found) = regular_file(&icon)
        && program::icon_needs_write(found.and_then(|_| std::fs::read(&icon).ok()).as_deref())
    {
        if let Some(parent) = icon.parent() {
            std::fs::create_dir_all(parent)?;
        }
        replace(&icon, program::ICON_SVG, None)?;
    }
    let path = dir.join("programs.json");
    let Some(found) = regular_file(&path)? else {
        return write_new_programs(&path);
    };
    // Unreadable is not absent: never write over what could not be read.
    let existing = std::fs::read_to_string(&path)?;
    if let Programs::Write(text) = program::with_entry(Some(&existing)) {
        replace(&path, text.as_bytes(), Some(found.permissions()))?;
    }
    Ok(())
}

/// A `programs.json` where there was none: the entry alone.
fn write_new_programs(path: &Path) -> io::Result<()> {
    if let Programs::Write(text) = program::with_entry(None) {
        replace(path, text.as_bytes(), None)?;
    }
    Ok(())
}

/// `path`'s metadata when it is a regular file, `None` when nothing is
/// there, and an error for anything else: a symlink, a folder, a device.
fn regular_file(path: &Path) -> io::Result<Option<std::fs::Metadata>> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(Some(meta)),
        Ok(_) => Err(io::Error::other(format!(
            "{} is not a regular file",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Write `bytes` to `path` whole: through a temp file beside it, given the
/// file's `permissions` when it replaces one, renamed into place, so Herdr,
/// which reads the file live, never reads half of it.
fn replace(path: &Path, bytes: &[u8], permissions: Option<std::fs::Permissions>) -> io::Result<()> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let temp = path.with_file_name(format!(
        ".{}.{}.tmp",
        name.unwrap_or_default(),
        std::process::id()
    ));
    let written = std::fs::write(&temp, bytes)
        .and_then(|()| match permissions {
            Some(permissions) => std::fs::set_permissions(&temp, permissions),
            None => Ok(()),
        })
        .and_then(|()| std::fs::rename(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}
