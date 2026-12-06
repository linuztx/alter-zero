//! One alter-zero per conversation (`docs/sessions/session-lock.md`).
//!
//! A conversation's rollout file has one writer: the process that holds an
//! exclusive OS lock on the hidden `.{rollout}.lock` file beside it, taken
//! when the conversation becomes this process's — created, resumed — and
//! let go when it stops being — `/clear`, `/resume` elsewhere, the exit.
//! Another alter-zero that tries to open it meanwhile finds the lock taken
//! and shows the conversation read-only instead of interleaving its appends
//! with the holder's, or restoring checkpoints into the working tree the
//! holder is editing.
//!
//! Three choices here are load-bearing:
//!
//! - **Beside the rollout, never on it.** A rewrite renames a new file over
//!   the rollout (`docs/sessions/resume.md`), and a lock on the rollout itself
//!   would not outlive the first one — the keystore's reason for its locks
//!   beside the store (`src/llm/keystore.rs`).
//! - **The OS holds it, and the OS lets go.** `File::try_lock` is `flock` on
//!   Unix and `LockFileEx` on Windows: released when the file closes, so a
//!   crash, a kill or a closed terminal never strands it, and there is no
//!   PID to check or lease to renew.
//! - **Never deleted.** Deleting a lock file races a second process that has
//!   just opened it — both end up holding locks on different files, codex's
//!   reason for its two-level coordination lock. The empty file stays beside
//!   the rollout it guards, hidden from every listing.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

/// Another process holds the conversation's lock: it is open there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OpenElsewhere;

/// This process's hold on one conversation's rollout file — an exclusive
/// lock on its lock file, released when this is dropped, and by the OS when
/// the process ends however it ends.
#[derive(Debug)]
pub(crate) struct SessionLock(File);

impl Drop for SessionLock {
    fn drop(&mut self) {
        // A concurrent fork can duplicate the descriptor until exec: closing
        // our copy alone would leave the lock held until the child closes
        // its (the keystore's `StoreLock` rule).
        let _ = self.0.unlock();
    }
}

/// The most links [`rollout_file`] follows: Linux's own limit. A loop of
/// links stops there, and the open that follows fails on it as it would on
/// any path it cannot read.
const MAX_LINKS: usize = 40;

/// The file the conversation at `rollout` is recorded in: `rollout` itself,
/// or the file a symlink there leads to. `--resume` takes any path to a
/// rollout, a symlink's included, and the lock and the recorder must both
/// mean the file: a rewrite renames a new file over the path it writes, and
/// over a link that would put a file no lock guards in the link's place and
/// leave the conversation's own file behind. Only the last component is
/// followed. A symlinked directory on the way leads the lock and the rename
/// to the same file as any other spelling does, so the path keeps the one
/// the `/resume` listing compares it by.
pub(crate) fn rollout_file(rollout: &Path) -> PathBuf {
    let mut path = rollout.to_path_buf();
    for _ in 0..MAX_LINKS {
        let Ok(target) = std::fs::read_link(&path) else {
            break;
        };
        // A relative target starts at the link's directory; an absolute one
        // replaces the path whole.
        path = match path.parent() {
            Some(dir) => dir.join(target),
            None => target,
        };
    }
    path
}

/// The lock file of the conversation recorded at `rollout`: hidden, beside
/// [`rollout_file`], so every path to the conversation finds the same lock,
/// and never named `rollout-*`, so no listing takes it for one.
pub(crate) fn lock_path(rollout: &Path) -> PathBuf {
    let rollout = rollout_file(rollout);
    let name = rollout
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    rollout.with_file_name(format!(".{name}.lock"))
}

/// Take the conversation recorded at `rollout` for this process — whether
/// or not its file exists yet, so a new conversation is held before its
/// deferred create. `Err` when another process holds it. `Ok(None)` when no
/// lock can be taken here — a directory that cannot hold the lock file, a
/// filesystem without locks — which goes on unguarded, as before the lock
/// existed, rather than shutting the conversation out.
pub(crate) fn acquire(rollout: &Path) -> Result<Option<SessionLock>, OpenElsewhere> {
    let Ok(file) = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock_path(rollout))
    else {
        return Ok(None);
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(SessionLock(file))),
        Err(TryLockError::WouldBlock) => Err(OpenElsewhere),
        Err(TryLockError::Error(_)) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROLLOUT: &str = "rollout-2026-12-06T10-00-00-18a9f2c3-1a2b.jsonl";

    /// Whether `rollout` is held right now, as a second process would find it.
    fn held(rollout: &Path) -> bool {
        matches!(acquire(rollout), Err(OpenElsewhere))
    }

    #[test]
    fn a_second_hold_on_a_conversation_is_refused_until_the_first_lets_go() {
        // flock and LockFileEx keep two opens of one file apart even inside
        // one process, so one test plays both sessions.
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout = dir.path().join(ROLLOUT);
        std::fs::write(&rollout, "{}\n").expect("rollout");
        let first = acquire(&rollout)
            .expect("nobody holds it yet")
            .expect("this filesystem has locks");
        assert!(held(&rollout), "a second process must find it held");
        drop(first);
        let again = acquire(&rollout).expect("free once the first let go");
        assert!(again.is_some(), "and taken again");
    }

    #[test]
    fn a_forked_copy_of_the_descriptor_does_not_keep_the_lock_past_the_drop() {
        // A child another thread forks holds a copy of every descriptor until
        // it execs — a tool's command, a hook, an MCP server. A duplicate of
        // ours keeps that window open: closing our copy alone would leave the
        // conversation held through the child's.
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout = dir.path().join(ROLLOUT);
        let lock = acquire(&rollout).expect("free").expect("lockable");
        let inherited = lock.0.try_clone().expect("a copy of the descriptor");
        drop(lock);
        assert!(
            !held(&rollout),
            "the lock outlived its holder while a copy of its descriptor was open"
        );
        drop(inherited);
    }

    #[test]
    fn the_lock_file_is_hidden_beside_the_rollout_where_no_listing_takes_it_for_one() {
        // Beside the rollout, not on it: a rewrite renames a new file over
        // the rollout, which a lock on the rollout itself would not outlive
        // (docs/sessions/resume.md). Hidden, and never named `rollout-*`, so
        // neither the picker nor `--resume {id}` lists it.
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout = dir.path().join(ROLLOUT);
        std::fs::write(&rollout, "{}\n").expect("rollout");
        let lock = lock_path(&rollout);
        assert_eq!(lock.parent(), Some(dir.path()));
        let name = lock
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        assert_eq!(name, format!(".{ROLLOUT}.lock"));
        assert!(!name.starts_with("rollout-"));
    }

    #[test]
    fn a_rewrite_renamed_over_the_rollout_keeps_it_held() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout = dir.path().join(ROLLOUT);
        std::fs::write(&rollout, "{}\n").expect("rollout");
        let _lock = acquire(&rollout).expect("free").expect("lockable");
        let beside = dir.path().join(format!(".{ROLLOUT}.rewrite"));
        std::fs::write(&beside, "{}\n{}\n").expect("rewrite");
        std::fs::rename(&beside, &rollout).expect("renamed over");
        assert!(held(&rollout));
    }

    #[test]
    fn a_new_conversation_is_held_before_its_file_exists_and_nothing_creates_it() {
        // The recorder takes the lock ahead of its deferred create, so no
        // picker can take the file in between.
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout = dir.path().join(ROLLOUT);
        let _lock = acquire(&rollout).expect("free").expect("lockable");
        assert!(held(&rollout));
        assert!(!rollout.exists(), "the lock must not create the rollout");
    }

    #[test]
    fn two_conversations_are_held_apart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let one = dir.path().join(ROLLOUT);
        let other = dir
            .path()
            .join("rollout-2026-12-06T10-00-01-18a9f2c4-1a2c.jsonl");
        let _one = acquire(&one).expect("free").expect("lockable");
        assert!(matches!(acquire(&other), Ok(Some(_))));
    }

    #[cfg(unix)]
    #[test]
    fn a_conversation_reached_through_a_symlink_is_the_same_conversation() {
        // `--resume` takes any path to a rollout file.
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout = dir.path().join(ROLLOUT);
        std::fs::write(&rollout, "{}\n").expect("rollout");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).expect("dir");
        let link = elsewhere.join("link.jsonl");
        std::os::unix::fs::symlink(&rollout, &link).expect("symlink");
        let _lock = acquire(&rollout).expect("free").expect("lockable");
        assert!(held(&link), "the same file through another path");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_followed_from_its_own_directory_to_the_file_at_its_end() {
        // A relative target starts at the link's directory, never at the
        // working directory, and a link to a link is followed to the file.
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout = dir.path().join(ROLLOUT);
        std::fs::write(&rollout, "{}\n").expect("rollout");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).expect("dir");
        let link = elsewhere.join("link.jsonl");
        std::os::unix::fs::symlink(Path::new("..").join(ROLLOUT), &link).expect("symlink");
        let hop = elsewhere.join("hop.jsonl");
        std::os::unix::fs::symlink("link.jsonl", &hop).expect("symlink");
        let file = rollout_file(&hop);
        assert!(!file.is_symlink(), "followed to the end: {file:?}");
        assert_eq!(
            std::fs::canonicalize(&file).ok(),
            std::fs::canonicalize(&rollout).ok()
        );
        let _lock = acquire(&rollout).expect("free").expect("lockable");
        assert!(held(&hop), "the same conversation through both links");
    }

    #[test]
    fn a_path_that_is_no_link_is_its_own_file() {
        // The common case, and a new conversation's file before it exists:
        // the path is kept as it is spelled, which the `/resume` listing
        // compares the active file by.
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout = dir.path().join(ROLLOUT);
        assert_eq!(rollout_file(&rollout), rollout, "not there yet");
        std::fs::write(&rollout, "{}\n").expect("rollout");
        assert_eq!(rollout_file(&rollout), rollout);
    }

    #[test]
    fn a_directory_with_no_room_for_a_lock_file_goes_on_unguarded() {
        // Recording into a directory that cannot hold the lock file fails
        // anyway, and a filesystem without locks must not shut a
        // conversation out: go on without the lock, as before it existed.
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout = dir.path().join("missing").join(ROLLOUT);
        assert!(matches!(acquire(&rollout), Ok(None)));
    }
}
