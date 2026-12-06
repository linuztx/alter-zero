//! One writer per conversation (`docs/sessions/session-lock.md`): the advisory
//! lock a process holds on the conversation it records, so a second process
//! that opens the same conversation shows it read-only instead of writing it
//! too.
//!
//! One lock file per conversation id in the sessions root's [`LOCKS_DIR`],
//! locked with `File::try_lock` (`flock` on Unix, `LockFileEx` on Windows).
//! The kernel drops a lock when its holder exits, crashes or is killed, so
//! there is nothing to judge stale: a leftover file is merely swept. One rule
//! keeps deleting the files safe — **every open, lock and delete of a
//! conversation's lock file happens under the directory's coordination
//! lock** — because a file deleted just after a claim opened it would let
//! that claim and a later one both believe they own the conversation.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The directory under the sessions root that holds one lock file per
/// conversation being written.
pub const LOCKS_DIR: &str = "locks";

/// How long a claim waits for the coordination lock before going on without
/// a lock. Only a release or a sweep holds it, for microseconds, unless that
/// process was stopped in the middle — and a claim runs on the loop thread.
pub const COORDINATION_WAIT: Duration = Duration::from_millis(250);

/// How often a claim waiting for the coordination lock asks again.
const COORDINATION_POLL: Duration = Duration::from_millis(5);

/// The file in [`LOCKS_DIR`] whose lock every claim and every deletion of a
/// conversation's lock file is made under.
const COORDINATION_FILE: &str = ".coordination.lock";

/// The longest id a lock file is made for — a recorder's ids are about
/// twenty bytes.
const MAX_ID_BYTES: usize = 128;

/// What [`claim`] found.
#[derive(Debug)]
pub enum Claim {
    /// This process writes the conversation now, until the lock is dropped.
    Owned(SessionLock),
    /// Another process writes it.
    Busy,
    /// No lock could be taken — no directory for it, a filesystem without
    /// locks, an id that is not plain, a coordination lock held past
    /// [`COORDINATION_WAIT`]. The caller goes on without one, as before
    /// there were locks: a lock guards against a second writer, never
    /// against the first.
    Unavailable,
}

/// The lock on one conversation, held until dropped. Dropping it unlocks
/// the file and, when no claim is in flight, deletes it.
#[derive(Debug)]
pub struct SessionLock {
    /// The locked file — `None` only inside `drop`, which closes it before
    /// deleting it.
    file: Option<File>,
    path: PathBuf,
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        // Deleting the file is safe only while no claim is between opening it
        // and locking it: under the coordination lock, taken without waiting.
        // Without it, the file stays for the claim, or for a later sweep.
        let coordination = self
            .path
            .parent()
            .and_then(|dir| open_coordination(dir).ok())
            .filter(|coordination| coordination.try_lock().is_ok());
        if let Some(file) = self.file.take() {
            // A concurrent fork can hold a copy of the descriptor until its
            // exec: closing ours alone would leave the lock held until the
            // child closes its copy (`StoreLock`'s reason,
            // src/llm/keystore.rs). Closed before the delete, for Windows.
            let _ = file.unlock();
        }
        if let Some(coordination) = coordination {
            let _ = std::fs::remove_file(&self.path);
            let _ = coordination.unlock();
        }
    }
}

/// Claim the conversation `id` under the sessions root `root`: lock its file
/// in [`LOCKS_DIR`], sweeping the files crashes left there on the way.
#[must_use]
pub fn claim(root: &Path, id: &str) -> Claim {
    claim_within(root, id, COORDINATION_WAIT)
}

/// [`claim`], waiting at most `wait` for the coordination lock.
fn claim_within(root: &Path, id: &str, wait: Duration) -> Claim {
    if !is_plain_id(id) {
        return Claim::Unavailable;
    }
    let dir = root.join(LOCKS_DIR);
    if std::fs::create_dir_all(&dir).is_err() {
        return Claim::Unavailable;
    }
    let Ok(coordination) = open_coordination(&dir) else {
        return Claim::Unavailable;
    };
    if !lock_within(&coordination, wait) {
        return Claim::Unavailable;
    }
    sweep(&dir);
    let claimed = claim_file(dir.join(format!("{id}.lock")));
    let _ = coordination.unlock();
    claimed
}

/// Whether `id` can name a lock file: ASCII letters, digits, `_` and `-`,
/// at most [`MAX_ID_BYTES`] of them — never a separator, a dot or nothing,
/// so no id reaches outside [`LOCKS_DIR`] or names its coordination file.
fn is_plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_BYTES
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Open — making it if need be — the coordination file in the locks
/// directory `dir`.
fn open_coordination(dir: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(COORDINATION_FILE))
}

/// Lock `file`, asking every [`COORDINATION_POLL`] for at most `wait`.
/// `false` when the wait ran out, or the filesystem has no locks.
fn lock_within(file: &File, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return true,
            Err(TryLockError::WouldBlock) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return false;
                }
                std::thread::sleep(COORDINATION_POLL.min(left));
            }
            Err(TryLockError::Error(_)) => return false,
        }
    }
}

/// Remove every conversation's lock file in `dir` that nobody holds — what a
/// crash or a kill leaves behind, its lock released by the kernel. Only ever
/// under the coordination lock; a held file fails to lock and stays.
fn sweep(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(|name| name.strip_suffix(".lock")) else {
            continue;
        };
        // The coordination file is not a conversation's.
        if !is_plain_id(stem) {
            continue;
        }
        let path = entry.path();
        let Ok(file) = OpenOptions::new().write(true).open(&path) else {
            continue;
        };
        if file.try_lock().is_ok() {
            let _ = file.unlock();
            // Closed before the delete, for Windows.
            drop(file);
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Open and lock the lock file at `path` — only ever under the coordination
/// lock, so no release can delete it between the two.
fn claim_file(path: PathBuf) -> Claim {
    let Ok(file) = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
    else {
        return Claim::Unavailable;
    };
    match file.try_lock() {
        Ok(()) => Claim::Owned(SessionLock {
            file: Some(file),
            path,
        }),
        Err(TryLockError::WouldBlock) => Claim::Busy,
        Err(TryLockError::Error(_)) => Claim::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The id a recorder mints: nanos and pid in hex.
    const ID: &str = "18ed75c49fd574ee-28d6";

    #[test]
    fn a_claim_on_a_fresh_root_owns_the_conversation_and_makes_its_file() {
        let root = tempfile::tempdir().unwrap();
        let claim = claim(root.path(), ID);
        assert!(matches!(claim, Claim::Owned(_)), "{claim:?}");
        assert!(
            root.path()
                .join(LOCKS_DIR)
                .join(format!("{ID}.lock"))
                .is_file()
        );
    }

    #[test]
    fn a_second_claim_of_a_held_conversation_is_busy_and_another_is_not() {
        // Another process's claim is a second open file description, which
        // `flock` keeps apart even within one process — so one test process
        // can play both.
        let root = tempfile::tempdir().unwrap();
        let held = claim(root.path(), ID);
        assert!(matches!(held, Claim::Owned(_)), "{held:?}");
        assert!(matches!(claim(root.path(), ID), Claim::Busy));
        assert!(matches!(
            claim(root.path(), "18ed75c49fd574ef-28d7"),
            Claim::Owned(_)
        ));
        drop(held);
    }

    #[test]
    fn a_forked_copy_of_the_descriptor_does_not_keep_the_lock_past_the_drop() {
        // A child forked by another thread holds a copy of every descriptor
        // until it execs. Duplicate ours to keep that window open: closing
        // our copy alone would leave the lock held through the child's.
        let root = tempfile::tempdir().unwrap();
        let Claim::Owned(held) = claim(root.path(), ID) else {
            panic!("a fresh root is free");
        };
        let inherited = held.file.as_ref().unwrap().try_clone().unwrap();
        drop(held);
        assert!(
            matches!(claim(root.path(), ID), Claim::Owned(_)),
            "the lock outlived its owner while a copy of its descriptor was open"
        );
        drop(inherited);
    }

    #[test]
    fn dropping_the_lock_deletes_its_file() {
        // One file per conversation ever written would pile up beside the
        // sessions forever; a released lock leaves nothing behind.
        let root = tempfile::tempdir().unwrap();
        let held = claim(root.path(), ID);
        let file = root.path().join(LOCKS_DIR).join(format!("{ID}.lock"));
        assert!(file.is_file());
        drop(held);
        assert!(!file.exists(), "the released lock's file stayed");
        assert!(matches!(claim(root.path(), ID), Claim::Owned(_)));
    }

    #[test]
    fn a_release_while_a_claim_is_in_flight_leaves_the_file_but_frees_the_lock() {
        // A claim opens and locks a conversation's file while it holds the
        // coordination lock. Deleting the file under it would let it lock a
        // file no longer in the directory while a third process makes a new
        // one and locks that — two writers. So a release that cannot take
        // the coordination lock at once only unlocks.
        let root = tempfile::tempdir().unwrap();
        let held = claim(root.path(), ID);
        let dir = root.path().join(LOCKS_DIR);
        let in_flight = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(COORDINATION_FILE))
            .unwrap();
        in_flight.try_lock().unwrap();
        drop(held);
        assert!(
            dir.join(format!("{ID}.lock")).is_file(),
            "deleted under a claim in flight"
        );
        in_flight.unlock().unwrap();
        assert!(
            matches!(claim(root.path(), ID), Claim::Owned(_)),
            "the release left the lock held"
        );
    }

    #[test]
    fn a_claim_locks_nothing_without_the_coordination_lock_and_gives_up_after_its_wait() {
        // A release or a sweep holds the coordination lock for microseconds.
        // One held past the wait — that process stopped in the middle — must
        // not freeze the loop the claim runs on: Unavailable, so the session
        // records unguarded, as it did before there was a lock.
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(LOCKS_DIR);
        std::fs::create_dir_all(&dir).unwrap();
        let sweeping = open_coordination(&dir).unwrap();
        sweeping.try_lock().unwrap();
        assert!(matches!(
            claim_within(root.path(), ID, Duration::ZERO),
            Claim::Unavailable
        ));
        assert!(
            !dir.join(format!("{ID}.lock")).exists(),
            "opened a lock file without the coordination lock"
        );
        sweeping.unlock().unwrap();
        assert!(matches!(
            claim_within(root.path(), ID, Duration::ZERO),
            Claim::Owned(_)
        ));
    }

    #[test]
    fn a_claim_sweeps_the_files_crashes_left_and_spares_the_held_ones() {
        // A crash or a kill releases its lock in the kernel but leaves the
        // file: a later claim removes every lock file it can lock at once,
        // and skips the ones another process holds.
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(LOCKS_DIR);
        let other = "18ed75c49fd574bb-2222";
        let held = claim(root.path(), other);
        assert!(matches!(held, Claim::Owned(_)), "{held:?}");
        let crashed = dir.join("18ed75c49fd574aa-1111.lock");
        std::fs::write(&crashed, "").unwrap();
        // The conversation being claimed had crashed too: no obstacle.
        std::fs::write(dir.join(format!("{ID}.lock")), "").unwrap();
        let mine = claim(root.path(), ID);
        assert!(matches!(mine, Claim::Owned(_)), "{mine:?}");
        assert!(!crashed.exists(), "the crash's file stayed");
        assert!(
            dir.join(format!("{other}.lock")).is_file(),
            "swept a held lock"
        );
        assert!(dir.join(COORDINATION_FILE).is_file());
        assert!(
            matches!(claim(root.path(), other), Claim::Busy),
            "the held lock survives the sweep"
        );
        drop(held);
    }

    #[test]
    fn an_id_that_is_not_plain_is_unavailable_and_makes_nothing() {
        // The id is read from a rollout's meta line, which a hand edit can
        // make anything: only a plain one names a lock file, so none can
        // reach outside `locks/`.
        let root = tempfile::tempdir().unwrap();
        let long = "a".repeat(129);
        for id in [
            "",
            "../escape",
            "a/b",
            "a\\b",
            ".coordination",
            "with space",
            "dot.ted",
            "é",
            &long,
        ] {
            assert!(
                matches!(claim(root.path(), id), Claim::Unavailable),
                "{id:?}"
            );
        }
        assert!(!root.path().join("escape.lock").exists());
        assert!(
            !root.path().join(LOCKS_DIR).exists(),
            "made the locks directory for nothing"
        );
        // The longest plain id, underscores and all, is a conversation's.
        let longest = format!("{}_-Z9", "a".repeat(124));
        assert!(matches!(claim(root.path(), &longest), Claim::Owned(_)));
    }

    #[test]
    fn a_root_that_cannot_hold_the_locks_directory_is_unavailable() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("not-a-directory");
        std::fs::write(&file, "").unwrap();
        assert!(matches!(claim(&file, ID), Claim::Unavailable));
    }
}
