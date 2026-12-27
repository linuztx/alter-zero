//! `/cd` at the boundary (`docs/sessions/cd.md`): the typed path resolved and
//! checked, then the move, which ends this session and starts the next one
//! there as a `/worktree` switch does ([`switch`](super::switch)).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use alter_zero::app::{ToastKind, moved_notice};
use alter_zero::cd::{self, Origins};
use alter_zero::{session, ui};

use super::actions::Flow;
use super::resume::same_dir;
use super::switch::{NextSession, Opening, Place};
use super::{Session, host};

impl Session<'_> {
    /// [`Action::ChangeDirectory`](alter_zero::app::Action::ChangeDirectory):
    /// move to the directory `typed` names, with the conversation once
    /// something was said in it. One the session can't run in is a toast,
    /// and the command stays in the box.
    pub(crate) fn change_directory(&mut self, typed: &str) -> Flow {
        let home = host::home_dir();
        let from = Origins {
            cwd: &self.cwd,
            home: home.as_deref(),
            previous: self.previous.as_ref().map(|place| place.dir.as_path()),
        };
        let named = cd::targets(typed, from)
            .map_err(str::to_string)
            .and_then(|paths| enter(&paths, home.as_deref()));
        let dir = match named {
            Ok(dir) => dir,
            Err(why) => {
                self.toast(format!("Can't change directory: {why}"), ToastKind::Error);
                return Flow::Continue;
            }
        };
        self.app.settle_cd();
        if same_dir(&dir, &self.cwd) {
            self.toast(format!("Already in {}", self.cwd_display), ToastKind::Info);
            return Flow::Continue;
        }
        self.next_session = Some(NextSession {
            notice: moved_notice(&self.cwd, &dir, "."),
            opening: if session::preview_of(&self.app.history).is_some() {
                Opening::Carry
            } else {
                Opening::New
            },
            place: Place::reached(dir, &self.place(), self.previous.as_ref()),
        });
        Flow::Quit
    }
}

/// The first of `paths` a session can run in, resolved, or why the last one
/// tried is not one.
fn enter(paths: &[PathBuf], home: Option<&Path>) -> Result<PathBuf, String> {
    let mut why = String::new();
    for path in paths {
        // Its `.` needs what moving there does: a directory, and leave to
        // search it.
        let error = match fs::metadata(path.join(".")) {
            Ok(found) if found.is_dir() => return Ok(resolved(path)),
            Ok(_) => io::ErrorKind::NotADirectory.into(),
            Err(error) => error,
        };
        why = refusal(&error, &ui::display_cwd(path, home));
    }
    Err(why)
}

/// Why no session can run in `path`, as the user knows it.
fn refusal(error: &io::Error, path: &str) -> String {
    let path = path.replace(char::is_control, " ");
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
            format!("no directory at {path}")
        }
        io::ErrorKind::PermissionDenied => format!("no permission to enter {path}"),
        _ => format!("{error}: {path}"),
    }
}

/// `path` as the system names it to a program running there, its links and
/// its `..` steps followed. Windows spells that `\\?\C:\…`, which many
/// programs refuse, so there it is only made absolute.
fn resolved(path: &Path) -> PathBuf {
    let resolved = if cfg!(windows) {
        std::path::absolute(path)
    } else {
        fs::canonicalize(path)
    };
    resolved.unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_is_reached_by_its_resolved_path() {
        let root = tempfile::tempdir().expect("a directory");
        // As the system reports it: macOS keeps its temp folder behind a link.
        let top = fs::canonicalize(root.path()).expect("resolved");
        let site = top.join("My Site");
        fs::create_dir_all(site.join("src")).expect("folders");
        let paths = [top.join("'My Site'"), site.join("src").join("..")];
        assert_eq!(
            enter(&paths, None).map(|dir| same_dir(&dir, &site)),
            Ok(true),
            "the first that is there"
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&site, top.join("link")).expect("a link");
            assert_eq!(enter(&[top.join("link/src/..")], None), Ok(site));
        }
    }

    #[test]
    fn what_is_no_directory_is_named() {
        let root = tempfile::tempdir().expect("a directory");
        let home = root.path();
        fs::write(home.join("notes.md"), "").expect("a file");
        let slash = std::path::MAIN_SEPARATOR;
        for name in ["nope", "notes.md", "notes.md/src"] {
            assert_eq!(
                enter(&[home.join("'quoted'"), home.join(name)], Some(home)),
                Err(format!("no directory at ~{slash}{name}")),
                "the last one tried is what a shell would read"
            );
        }
    }

    #[test]
    fn a_refusal_says_what_stopped_it_first() {
        let why = |kind: io::ErrorKind| refusal(&kind.into(), "~/private");
        assert_eq!(
            why(io::ErrorKind::PermissionDenied),
            "no permission to enter ~/private"
        );
        assert_eq!(
            refusal(&io::Error::other("too many links"), "~/private"),
            "too many links: ~/private"
        );
        assert_eq!(
            refusal(&io::ErrorKind::NotFound.into(), "~/a\nb"),
            "no directory at ~/a b",
            "a toast is one row"
        );
    }
}
