//! Path-valued environment variables, read against the directory the run
//! started in (`docs/sessions/worktree.md` *Path variables stay where the run
//! started*, `docs/guides/configuration.md` *Environment variables*).
//!
//! `ALTER_ZERO_CONFIG_DIR`, `ALTER_ZERO_SESSIONS_DIR` and the other path
//! variables are read each time they are needed, and a relative value is a
//! path from the working directory. That was the directory the run started
//! in for the whole run, until `/worktree` and `/cd` could move it part way:
//! read again in the new one, a relative config home would be a different,
//! empty one there, with the conversations, the settings and the rules left
//! behind. So the run pins the directory it starts in ([`anchor`]), and
//! every path variable is read through [`var`], against that directory.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The directory a relative path variable is read against, once the run has
/// pinned one.
static ANCHOR: OnceLock<PathBuf> = OnceLock::new();

/// Pin `dir`, the directory the run started in (after `-C`), as the one a
/// relative path variable is read against from now on. Only the first call
/// counts: `/worktree` and `/cd` move the working directory, never this.
pub fn anchor(dir: PathBuf) {
    let _ = ANCHOR.set(dir);
}

/// The path the environment variable `name` holds, `None` when it is not
/// set: a relative one read against the pinned directory ([`anchor`]).
/// An empty value stays empty, for each caller to read as it always has.
#[must_use]
pub fn var(name: &str) -> Option<PathBuf> {
    let value = PathBuf::from(std::env::var_os(name)?);
    Some(anchored(value, ANCHOR.get().map(PathBuf::as_path)))
}

/// `path` read against `anchor`: a relative path joined to it, its `.`
/// steps dropped. An absolute or empty path, or no anchor, leaves it as it
/// is, for the working directory to resolve. A `..` step is kept: read
/// lexically it would be wrong where the directory it leaves is a link.
fn anchored(path: PathBuf, anchor: Option<&Path>) -> PathBuf {
    match anchor {
        Some(dir) if path.is_relative() && !path.as_os_str().is_empty() => {
            dir.join(path).components().collect()
        }
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STARTED_IN: &str = "/home/me/dev/app/src";

    fn read(value: &str, anchor: Option<&str>) -> PathBuf {
        anchored(PathBuf::from(value), anchor.map(Path::new))
    }

    #[test]
    fn a_relative_value_is_read_against_the_directory_the_run_started_in() {
        assert_eq!(
            read("../../state", Some(STARTED_IN)),
            Path::new("/home/me/dev/app/src/../../state")
        );
        assert_eq!(
            read("state/sessions", Some(STARTED_IN)),
            Path::new("/home/me/dev/app/src/state/sessions")
        );
    }

    #[test]
    fn a_leading_dot_is_dropped_but_a_parent_step_is_kept() {
        // `..` is left for the filesystem: read lexically it would be wrong
        // when the directory it leaves is a symbolic link.
        assert_eq!(
            read("./state/./sessions", Some(STARTED_IN)),
            Path::new("/home/me/dev/app/src/state/sessions")
        );
        assert_eq!(
            read("./../state", Some(STARTED_IN)),
            Path::new("/home/me/dev/app/src/../state")
        );
    }

    #[test]
    fn an_absolute_value_is_left_as_it_is() {
        assert_eq!(
            read("/srv/alter-zero", Some(STARTED_IN)),
            Path::new("/srv/alter-zero")
        );
    }

    #[test]
    fn an_empty_value_stays_empty_for_its_reader_to_judge() {
        assert_eq!(read("", Some(STARTED_IN)), Path::new(""));
    }

    #[test]
    fn with_nothing_pinned_a_relative_value_is_left_for_the_working_directory() {
        assert_eq!(read("./state", None), Path::new("./state"));
    }
}
