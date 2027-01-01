//! `/cd` at the boundary (`docs/sessions/cd.md`): the directories listed under
//! the path while it is typed, the path resolved and checked, then the move,
//! which ends this session and starts the next one there as a `/worktree`
//! switch does ([`switch`](super::switch)). Both ask the disk on a thread of
//! their own ([`ask`]): one that is slow to answer holds up neither a key nor
//! a frame.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedReceiver;

use alter_zero::app::{CD_HEAD_START, ToastKind, WORKTREE_HEAD_START, moved_notice};
use alter_zero::cd::{self, Origins};
use alter_zero::file_search::sibling_order;
use alter_zero::{session, ui};

use super::actions::Flow;
use super::resume::same_dir;
use super::switch::{NextSession, Opening, Place};
use super::{Session, host};

/// The most directories listed from one folder, which bounds what the band
/// holds as the `@` picker's cap does its own. Its count says when the folder
/// has more.
const FOLDER_CAP: usize = 10_000;

/// Have `work` answered by a thread of its own. The channel goes with whoever
/// asked, so an answer nobody waits for any more has nowhere to go.
fn ask<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> UnboundedReceiver<T> {
    let (tx, answer) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    answer
}

/// A folder being read for the band under `/cd` ([`ask`]).
pub(crate) struct FolderRead {
    /// The folder as it is typed.
    folder: String,
    pub(super) answer: UnboundedReceiver<Directories>,
}

/// What a folder's read answers: the directories in it, in order.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Directories {
    names: Vec<String>,
    /// The folder holds more.
    truncated: bool,
}

/// The directory a `/cd` names being looked at ([`ask`]).
pub(crate) struct DirectoryCheck {
    since: Instant,
    pub(super) answer: UnboundedReceiver<Reached>,
}

/// What a look at the directory answers: where the session goes, `None` when
/// it is there already, or why it can't.
pub(crate) type Reached = Result<Option<Place>, String>;

/// When the next key is taken, while a look begun at `since` still has its
/// `head_start` over it.
fn keys_from(since: Instant, head_start: Duration, now: Instant) -> Option<Instant> {
    let from = since + head_start;
    (now < from).then_some(from)
}

impl Session<'_> {
    /// Read the folder the band under `/cd` waits for, unless its read is
    /// under way.
    pub(crate) fn read_cd_folder(&mut self) {
        let wanted = self.app.cd_folder_to_read();
        if wanted == self.folder_read.as_ref().map(|read| read.folder.as_str()) {
            return;
        }
        self.folder_read = wanted.map(str::to_string).map(|folder| {
            let home = host::home_dir();
            let paths = if folder.is_empty() {
                vec![self.cwd.clone()]
            } else {
                cd::targets(&folder, self.origins(home.as_deref())).unwrap_or_default()
            };
            FolderRead {
                folder,
                answer: ask(move || directories_in(&paths, FOLDER_CAP)),
            }
        });
    }

    /// The folder's read answered: list what it found under the path.
    pub(crate) fn on_cd_directories(&mut self, found: Directories) {
        if let Some(read) = self.folder_read.take() {
            self.app
                .set_cd_directories(&read.folder, found.names, found.truncated);
            self.frame.schedule_frame();
        }
    }

    /// What a typed path is read against, `home` the user's home directory.
    fn origins<'a>(&'a self, home: Option<&'a Path>) -> Origins<'a> {
        Origins {
            cwd: &self.cwd,
            home,
            previous: self.previous.as_ref().map(|place| place.dir.as_path()),
        }
    }

    /// [`Action::ChangeDirectory`](alter_zero::app::Action::ChangeDirectory):
    /// look whether the session can run in the directory `typed` names, in
    /// the place of any look still under way. The command stays in the box
    /// until it can.
    pub(crate) fn change_directory(&mut self, typed: &str) {
        // A rewind's reset may be about to take the directory away
        // (docs/sessions/checkpoint.md).
        self.settle_tree();
        let home = host::home_dir();
        let paths = match cd::targets(typed, self.origins(home.as_deref())) {
            Ok(paths) => paths,
            Err(why) => return self.refuse_cd(why),
        };
        let (here, previous) = (self.place(), self.previous.clone());
        self.cd_check = Some(DirectoryCheck {
            since: Instant::now(),
            answer: ask(move || reach(&paths, home.as_deref(), &here, previous.as_ref())),
        });
        self.app.begin_cd();
    }

    /// When the next key is taken: at once, but for one typed right behind a
    /// `/cd` or a `/worktree`. It is for wherever that leads, so it waits for
    /// the directory or the repository to answer, as long as the look has its
    /// head start ([`CD_HEAD_START`], [`WORKTREE_HEAD_START`]).
    pub(crate) fn keys_from(&self) -> Option<Instant> {
        let now = Instant::now();
        let directory = self.cd_check.as_ref().map(|check| check.since);
        let directory = directory.and_then(|since| keys_from(since, CD_HEAD_START, now));
        let repository = self.worktree_read_since();
        let repository = repository.and_then(|since| keys_from(since, WORKTREE_HEAD_START, now));
        directory.max(repository)
    }

    /// How long the directory has been looked at, for the strip.
    pub(crate) fn cd_elapsed(&self) -> Option<Duration> {
        self.cd_check.as_ref().map(|check| check.since.elapsed())
    }

    /// The directory answered: move there, with the conversation once
    /// something was said in it, unless the command has been let go of
    /// ([`App::cd_stands`](alter_zero::app::App::cd_stands)) or something has
    /// started since that a move would cut short.
    pub(crate) fn on_cd_reached(&mut self, reached: Reached) -> Flow {
        self.cd_check = None;
        if !self.app.cd_stands() {
            return Flow::Continue;
        }
        self.frame.schedule_frame();
        if let Some(refusal) = self.app.cd_refusal() {
            self.app.drop_cd();
            self.toast(refusal, ToastKind::Info);
            return Flow::Continue;
        }
        let place = match reached {
            Ok(place) => place,
            Err(why) => {
                self.refuse_cd(&why);
                return Flow::Continue;
            }
        };
        self.app.settle_cd();
        let Some(place) = place else {
            self.toast(format!("Already in {}", self.cwd_display), ToastKind::Info);
            return Flow::Continue;
        };
        self.next_session = Some(NextSession {
            notice: moved_notice(&self.cwd, &place.dir, "."),
            opening: if session::preview_of(&self.app.history).is_some() {
                Opening::Carry
            } else {
                Opening::New
            },
            place,
        });
        Flow::Quit
    }

    /// Say why the session stays where it is. The command is in the box still,
    /// to be corrected.
    fn refuse_cd(&mut self, why: &str) {
        self.app.drop_cd();
        self.toast(format!("Can't change directory: {why}"), ToastKind::Error);
    }
}

/// Where the first of `paths` a session can run in takes one that works in
/// `here` and was in `previous` before.
fn reach(
    paths: &[PathBuf],
    home: Option<&Path>,
    here: &Place,
    previous: Option<&Place>,
) -> Reached {
    let dir = enter(paths, home)?;
    Ok((!same_dir(&dir, &here.dir)).then(|| Place::reached(dir, here, previous)))
}

/// The directories in the first of `paths` that can be read, links to one
/// included, in the order `@` lists them. A name that can't be written into
/// the path is left out.
fn directories_in(paths: &[PathBuf], cap: usize) -> Directories {
    let mut found = Directories::default();
    let Some(entries) = paths.iter().find_map(|path| fs::read_dir(path).ok()) else {
        return found;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let directory = entry.file_type().is_ok_and(|kind| {
            kind.is_dir()
                || kind.is_symlink() && fs::metadata(entry.path()).is_ok_and(|to| to.is_dir())
        });
        if !directory || !cd::can_be_written(&name) {
            continue;
        }
        if found.names.len() == cap {
            found.truncated = true;
            break;
        }
        found.names.push(name);
    }
    found.names.sort_by(|a, b| sibling_order(a, true, b, true));
    found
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
    fn a_path_leads_somewhere_else_or_to_where_the_session_is() {
        let root = tempfile::tempdir().expect("a directory");
        let top = fs::canonicalize(root.path()).expect("resolved");
        let src = top.join("src");
        fs::create_dir(&src).expect("a directory");
        let own = |dir: &Path| Place {
            dir: dir.to_path_buf(),
            started_in: dir.to_path_buf(),
        };
        let here = own(&top);
        let to = |path: PathBuf| reach(&[path], None, &here, None);
        assert_eq!(to(src.clone()), Ok(Some(own(&src))));
        assert_eq!(to(src.join("..")), Ok(None));
        assert!(to(top.join("nope")).is_err());
    }

    #[test]
    fn a_disk_slow_to_answer_is_asked_off_the_loop() {
        let (disk, slow) = std::sync::mpsc::channel();
        let mut answer = ask(move || slow.recv());
        assert!(answer.try_recv().is_err(), "whoever asked goes on");
        disk.send("there").expect("it is still being asked");
        assert_eq!(answer.blocking_recv(), Some(Ok("there")));
    }

    #[test]
    fn a_key_waits_for_a_directorys_answer_only_so_long() {
        let since = Instant::now();
        let from = since + CD_HEAD_START;
        assert_eq!(keys_from(since, CD_HEAD_START, since), Some(from));
        assert_eq!(
            keys_from(since, CD_HEAD_START, from),
            None,
            "then it goes first again"
        );
    }

    #[test]
    fn the_band_lists_directories_and_links_to_them() {
        let root = tempfile::tempdir().expect("a directory");
        let top = root.path();
        for name in ["src", "Docs", ".git", "~"] {
            fs::create_dir(top.join(name)).expect("a directory");
        }
        fs::write(top.join("notes.md"), "").expect("a file");
        let listed = || directories_in(&[top.to_path_buf()], 9);
        assert_eq!(
            listed().names,
            [".git", "Docs", "src"],
            "and not `~`, which is home"
        );
        assert!(!listed().truncated);
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(top.join("src"), top.join("link")).expect("a link");
            symlink(top.join("notes.md"), top.join("file")).expect("a link");
            symlink(top.join("nope"), top.join("broken")).expect("a link");
            assert_eq!(listed().names, [".git", "Docs", "link", "src"]);
        }
    }

    #[test]
    fn the_first_folder_that_is_there_is_the_one_listed() {
        let root = tempfile::tempdir().expect("a directory");
        let top = root.path();
        fs::create_dir_all(top.join("My Site/src")).expect("folders");
        let found = directories_in(&[top.join("'My Site'/"), top.join("My Site/")], 9);
        assert_eq!(found.names, ["src"], "a quoted path's too");
        assert_eq!(
            directories_in(&[top.join("nope")], 9),
            Directories::default()
        );
    }

    #[test]
    fn a_folder_that_holds_more_than_the_cap_says_so() {
        let root = tempfile::tempdir().expect("a directory");
        for name in ["a", "b", "c"] {
            fs::create_dir(root.path().join(name)).expect("a directory");
        }
        let read = |cap| {
            let found = directories_in(&[root.path().to_path_buf()], cap);
            (found.names.len(), found.truncated)
        };
        assert_eq!(read(2), (2, true));
        assert_eq!(read(3), (3, false));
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

    #[cfg(unix)]
    #[test]
    fn a_directory_that_cant_be_searched_is_refused() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().expect("a directory");
        let home = fs::canonicalize(root.path()).expect("resolved");
        let locked = home.join("locked");
        fs::create_dir(&locked).expect("a directory");
        let allow = |mode| {
            fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).expect("its mode");
        };
        // Its owner may list it, and run nothing in it.
        allow(0o600);
        let entered = enter(std::slice::from_ref(&locked), Some(&home));
        allow(0o700);
        let expected = if rustix::process::geteuid().is_root() {
            Ok(locked) // no mode keeps root out
        } else {
            Err("no permission to enter ~/locked".to_string())
        };
        assert_eq!(entered, expected);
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
