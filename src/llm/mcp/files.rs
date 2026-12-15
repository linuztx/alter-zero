//! The MCP boundary's own files (`docs/extensions/mcp.md`): how the token store and the
//! user's `mcp.json` are written — atomically, never readable by anyone the
//! file wasn't already readable by, and through a symlink to the file it
//! names — and the cross-process lock the token store is renewed under.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The file-lock retry cadence.
const LOCK_POLL: Duration = Duration::from_millis(20);

/// An exclusive file lock. The in-process mutexes
/// serialize this process's threads; this serializes **processes** — two
/// sessions in different terminals share one token store, and the
/// refresh-token replay the per-server lock exists to prevent is just as
/// fatal when the second presenter is another process. Released on drop,
/// and by the kernel when the process dies, so a crash never strands it.
pub(super) struct FileLock {
    file: File,
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// Why no file lock was taken.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum LockMiss {
    /// Another holder kept it past the deadline.
    TimedOut,
    /// The file couldn't be opened, or the filesystem has no locks: the
    /// caller goes on with only the in-process mutex, as before this lock.
    Unavailable,
}

impl FileLock {
    pub(super) fn acquire(path: &Path, deadline: Instant) -> Result<FileLock, LockMiss> {
        if let Some(parent) = path.parent() {
            create_private_dir(parent).map_err(|_| LockMiss::Unavailable)?;
        }
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path).map_err(|_| LockMiss::Unavailable)?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(FileLock { file }),
                Err(TryLockError::WouldBlock) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(LockMiss::TimedOut);
                    }
                    std::thread::sleep(LOCK_POLL.min(left));
                }
                Err(_) => return Err(LockMiss::Unavailable),
            }
        }
    }
}

/// A replacement written and synced beside its target. A cancelled
/// sign-in drops this without publishing it.
pub(super) struct PreparedWrite {
    temp: PathBuf,
    target: PathBuf,
    published: bool,
}

impl PreparedWrite {
    /// Only this rename needs the manager's sign-in guard. Cleanup on
    /// failure runs when the caller drops the preparation after the guard.
    pub(super) fn publish(&mut self) -> std::io::Result<()> {
        std::fs::rename(&self.temp, &self.target)?;
        self.published = true;
        Ok(())
    }
}

impl Drop for PreparedWrite {
    fn drop(&mut self) {
        if !self.published {
            let _ = std::fs::remove_file(&self.temp);
        }
    }
}

/// Prepare the token store owner-only whatever the file was before — it
/// holds refresh tokens, which the spec requires be kept confidential.
pub(super) fn prepare_private(path: &Path, contents: &str) -> std::io::Result<PreparedWrite> {
    prepare_write(path, contents, Some(0o600))
}

/// Write a user's MCP config file — the `/mcp` toggle's and the `mcp` CLI's
/// writes alike: an atomic replacement, the file keeping the permissions it
/// had, and a new one owner-only (its headers and `env` can hold tokens). A
/// plain write truncates first, so a crash or a full disk mid-write left an
/// empty file — every declared server gone.
///
/// # Errors
/// The I/O error of the step that failed; the file is then as it was.
pub fn write_config_file(path: &Path, contents: &str) -> std::io::Result<()> {
    prepare_write(path, contents, None)?.publish()
}

/// Write `contents` to a fresh temp file beside `path` — created
/// owner-only rather than written first and narrowed after (the window
/// between would leave the file readable), given `mode` (or the mode the
/// file already has) and synced before publication, so a crash mid-write
/// can't leave a truncated file. The temp name is unique per write, so two
/// processes saving at once never write into each other's file. A symlink
/// is followed to the file it names, which is what is replaced — a
/// dotfiles manager's link stays a link.
fn prepare_write(path: &Path, contents: &str, mode: Option<u32>) -> std::io::Result<PreparedWrite> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(parent) = target.parent() {
        create_private_dir(parent)?;
    }
    #[cfg(unix)]
    let mode = mode.or_else(|| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(&target)
            .ok()
            .map(|meta| meta.permissions().mode() & 0o7777)
    });
    let (temp, file) = create_temp_beside(&target)?;
    let prepared = PreparedWrite {
        temp,
        target,
        published: false,
    };
    // Close the handle before cleanup on every error path, too.
    let mut file = file;
    file.write_all(contents.as_bytes())?;
    #[cfg(unix)]
    if let Some(mode) = mode.filter(|mode| *mode != 0o600) {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    file.sync_all()?;
    Ok(prepared)
}

/// A new owner-only temp file beside `path`: `.{name}.{pid}.{n}.tmp`.
fn create_temp_beside(path: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let name = path
        .file_name()
        .map_or_else(|| "file".into(), |n| n.to_string_lossy());
    let mut collision = None;
    for _ in 0..16 {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let temp = path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&temp) {
            Ok(file) => return Ok((temp, file)),
            // A crashed process's leftover under a reused pid.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => collision = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(collision.unwrap_or_else(|| std::io::Error::other("no free temp name")))
}

/// Create `dir` (and any missing parents) owner-only. One that already
/// exists is left as it is — it holds other files the user owns.
pub(super) fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    if dir.as_os_str().is_empty() || dir.is_dir() {
        return Ok(());
    }
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lock excludes another *open* of the file — the shape another
    /// process takes — not only another thread: two sessions in different
    /// terminals share one store.
    #[test]
    fn the_file_lock_excludes_another_open_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("locks").join("x.lock");
        let soon = || Instant::now() + Duration::from_millis(150);
        let held = FileLock::acquire(&path, soon()).expect("the first open takes it");
        assert_eq!(
            FileLock::acquire(&path, soon()).err(),
            Some(LockMiss::TimedOut)
        );
        drop(held);
        assert!(FileLock::acquire(&path, soon()).is_ok());
    }

    /// A config write replaces the file whole, keeps the permissions it
    /// had, makes a new one owner-only, and writes through a symlink to the
    /// file it names — a dotfiles manager's link stays a link.
    #[cfg(unix)]
    #[test]
    fn a_config_write_keeps_the_files_mode_and_its_symlink() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let fresh = dir.path().join("new").join("mcp.json");
        write_config_file(&fresh, "{}").unwrap();
        assert_eq!(mode(&fresh), 0o600);
        let shared = dir.path().join("mcp.json");
        std::fs::write(&shared, "old").unwrap();
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_config_file(&shared, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&shared).unwrap(), "new");
        assert_eq!(mode(&shared), 0o644);
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink(&shared, &link).unwrap();
        write_config_file(&link, "through the link").unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "the link was replaced by a file"
        );
        assert_eq!(
            std::fs::read_to_string(&shared).unwrap(),
            "through the link"
        );
        let leftovers: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }
}
