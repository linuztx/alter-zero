//! The plugin store (`docs/extensions/plugins.md` *On disk*, *Installing*): adding,
//! updating and removing marketplaces, installing and uninstalling plugins,
//! and turning one on or off for a directory — every operation the page and
//! the CLI run, with its file I/O and its git.
//!
//! Workers prepare copies under `staging/` before taking the writer lock.
//! Placement or removal and the read-modify-write of `plugins.json` share
//! that lock so a worker cannot publish a copy another one just removed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::stream::CancelToken;

use super::components::{
    PackageError, PluginPackage, find_manifest, load_package, read_manifest, read_plugin,
};
use super::found::FoundMarketplace;
use super::git::{GIT_TIMEOUT, Git};
use super::id::{PluginId, validate_name};
use super::layout::{COPY_PREFIX, PluginLayout, copy_id_from_root, is_copy_id};
use super::manifest::CLAUDE_MANIFEST;
use super::marketplace::{
    MARKETPLACE_MANIFESTS, MARKETPLACE_MAX_BYTES, Marketplace, MarketplaceEntry, PluginSource,
    check_reserved, parse_marketplace, single_plugin_marketplace,
};
use super::registry::{InstalledRecord, MarketplaceRecord, MarketplaceSource, Registry};

/// The most entries a plugin copy may hold.
pub const COPY_MAX_ENTRIES: usize = 20_000;

/// The most bytes a plugin copy may hold.
pub const COPY_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// How deep a plugin copy walks.
const COPY_MAX_DEPTH: usize = 32;

/// What [`copy_tree`] copied, and what it left out.
#[derive(Debug, Default)]
struct CopyStats {
    entries: usize,
    bytes: u64,
    notes: Vec<String>,
}

/// Copy the plugin directory `src` to the new directory `dest`: regular
/// files and directories, with their permissions; a symlink that resolves
/// inside `src` as what it points at, and one that leaves it skipped and
/// said; `.git` never. Refused past [`COPY_MAX_ENTRIES`] or
/// [`COPY_MAX_BYTES`].
///
/// # Errors
/// An I/O failure, or a tree past the bounds.
fn copy_tree(src: &Path, dest: &Path) -> Result<Vec<String>, String> {
    let root = src
        .canonicalize()
        .map_err(|err| format!("{}: {err}", src.display()))?;
    let mut stats = CopyStats::default();
    copy_dir(&root, &root, dest, 0, &mut stats)?;
    Ok(stats.notes)
}

fn copy_dir(
    root: &Path,
    from: &Path,
    to: &Path,
    depth: usize,
    stats: &mut CopyStats,
) -> Result<(), String> {
    if depth > COPY_MAX_DEPTH {
        return Err(format!("{} nests too deep to copy", from.display()));
    }
    std::fs::create_dir_all(to).map_err(|err| format!("{}: {err}", to.display()))?;
    let mut entries: Vec<PathBuf> = std::fs::read_dir(from)
        .map_err(|err| format!("{}: {err}", from.display()))?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for path in entries {
        let Some(name) = path.file_name() else {
            continue;
        };
        if name == ".git" {
            continue;
        }
        stats.entries += 1;
        if stats.entries > COPY_MAX_ENTRIES {
            return Err(format!(
                "the plugin holds more than {COPY_MAX_ENTRIES} files"
            ));
        }
        let meta = std::fs::symlink_metadata(&path).map_err(|err| err.to_string())?;
        // A link is copied as what it points at, while that is inside the
        // plugin; one that leaves it is the package reaching past itself.
        let (source, meta) = if meta.file_type().is_symlink() {
            match path.canonicalize() {
                Ok(target) if target.starts_with(root) => {
                    let meta = std::fs::metadata(&target).map_err(|err| err.to_string())?;
                    (target, meta)
                }
                _ => {
                    let shown = path.strip_prefix(root).unwrap_or(&path);
                    stats.notes.push(format!(
                        "`{}` links outside the plugin — not copied",
                        shown.display()
                    ));
                    continue;
                }
            }
        } else {
            (path.clone(), meta)
        };
        let target = to.join(name);
        if meta.is_dir() {
            copy_dir(root, &source, &target, depth + 1, stats)?;
        } else if meta.is_file() {
            stats.bytes += meta.len();
            if stats.bytes > COPY_MAX_BYTES {
                return Err(format!(
                    "the plugin is larger than {} MiB",
                    COPY_MAX_BYTES / (1024 * 1024)
                ));
            }
            std::fs::copy(&source, &target)
                .map_err(|err| format!("{}: {err}", source.display()))?;
        }
    }
    Ok(())
}

/// The fingerprint of a plugin directory's contents — every file's path and
/// bytes, in order, `.git` left out — what tells an installed copy of a
/// plugin kept in its marketplace from the marketplace's newer one.
///
/// # Errors
/// A directory that cannot be read, or one past the copy bounds.
pub fn tree_digest(dir: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    fn walk(
        root: &Path,
        dir: &Path,
        depth: usize,
        hasher: &mut Sha256,
        counted: &mut (usize, u64),
    ) -> Result<(), String> {
        if depth > COPY_MAX_DEPTH {
            return Err("nests too deep".to_string());
        }
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|err| format!("{}: {err}", dir.display()))?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        entries.sort();
        for path in entries {
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            counted.0 += 1;
            if counted.0 > COPY_MAX_ENTRIES {
                return Err("too many files".to_string());
            }
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let meta = std::fs::metadata(&path);
            match meta {
                Ok(meta) if meta.is_dir() => {
                    hasher.update(b"d\0");
                    hasher.update(relative.to_string_lossy().as_bytes());
                    hasher.update(b"\0");
                    walk(root, &path, depth + 1, hasher, counted)?;
                }
                Ok(meta) if meta.is_file() => {
                    counted.1 += meta.len();
                    if counted.1 > COPY_MAX_BYTES {
                        return Err("too large".to_string());
                    }
                    hasher.update(b"f\0");
                    hasher.update(relative.to_string_lossy().as_bytes());
                    hasher.update(b"\0");
                    hasher.update(std::fs::read(&path).map_err(|err| err.to_string())?);
                    hasher.update(b"\0");
                }
                _ => {}
            }
        }
        Ok(())
    }
    let mut hasher = Sha256::new();
    walk(dir, dir, 0, &mut hasher, &mut (0, 0))?;
    Ok(crate::trust::fingerprint(&hasher.finalize()))
}

/// Read the catalog of the marketplace whose root is `root`: its
/// `marketplace.json` — codex's location, then Claude Code's — or, for a
/// directory with none that is itself a plugin, the marketplace of that one
/// plugin.
///
/// # Errors
/// A catalog that will not parse, or a directory that is neither a
/// marketplace nor a plugin.
pub fn read_catalog(root: &Path) -> Result<Marketplace, String> {
    if let Some((_, catalog)) = read_marketplace_manifest(root) {
        return catalog;
    }
    match find_manifest(root)? {
        Some(_) => {
            let (manifest, _) = read_manifest(root, None)?;
            single_plugin_marketplace(&manifest)
        }
        None => Err(
            "no `.claude-plugin/marketplace.json` or `.agents/plugins/marketplace.json`, and \
             no plugin manifest — this is not a marketplace"
                .to_string(),
        ),
    }
}

/// The catalog file of the marketplace whose root is `root` — codex's
/// location, then Claude Code's — and what it reads as; `None` when `root`
/// has neither. Unlike [`read_catalog`] a directory that is itself a plugin is
/// no marketplace here: this is what a marketplace nobody added is found by
/// (`docs/config/agents-dir.md`).
pub(crate) fn read_marketplace_manifest(
    root: &Path,
) -> Option<(PathBuf, Result<Marketplace, String>)> {
    marketplace_manifest(root).map(|(path, catalog)| (path, catalog.map_err(PackageError::message)))
}

/// [`read_marketplace_manifest`], with why its catalog could not be read.
fn marketplace_manifest(root: &Path) -> Option<(PathBuf, Result<Marketplace, PackageError>)> {
    let relative = MARKETPLACE_MANIFESTS
        .iter()
        .find(|relative| root.join(relative).is_file())?;
    let path = root.join(relative);
    let catalog = read_manifest_file(&path, relative);
    Some((path, catalog))
}

/// The catalog a plugin loaded in place takes its entry from, as
/// [`read_catalog`] reads it: a catalog file that will not parse is a
/// definition to correct, one that is missing or can't be read now is
/// retried.
fn entry_catalog(root: &Path) -> Result<Marketplace, PackageError> {
    match marketplace_manifest(root) {
        Some((_, catalog)) => catalog,
        None => read_catalog(root).map_err(PackageError::Unavailable),
    }
}

/// The catalog file at `path` — `relative`, as its errors name it — read
/// under [`MARKETPLACE_MAX_BYTES`] and parsed.
fn read_manifest_file(path: &Path, relative: &str) -> Result<Marketplace, PackageError> {
    let io = |err: std::io::Error| PackageError::from_io(&err, format!("`{relative}`: {err}"));
    let size = std::fs::metadata(path).map_err(io)?.len();
    if size > MARKETPLACE_MAX_BYTES {
        return Err(format!(
            "`{relative}` is larger than {} MiB",
            MARKETPLACE_MAX_BYTES >> 20
        )
        .into());
    }
    let text = std::fs::read_to_string(path).map_err(io)?;
    parse_marketplace(&text).map_err(|err| format!("`{relative}`: {err}").into())
}

/// What adding a marketplace did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedMarketplace {
    pub name: String,
    /// It was added from this source already; nothing changed but its
    /// timestamp.
    pub already: bool,
    /// How many plugins it lists.
    pub plugins: usize,
    /// Incomplete cleanup of a previous copy after a successful commit.
    pub cleanup_warning: Option<String>,
}

/// What updating a marketplace did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatedMarketplace {
    pub name: String,
    /// The commit moved — or, for a directory read in place, `false`.
    pub changed: bool,
    /// The installed plugins of it that its catalog now has a newer copy of.
    pub updates: Vec<String>,
    /// Incomplete cleanup of a previous copy after a successful commit.
    pub cleanup_warning: Option<String>,
}

/// A committed uninstall or marketplace removal, even when some of the
/// retired files could not be deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedPlugins {
    /// The plugin ids removed from the registry.
    pub plugins: Vec<String>,
    /// Which paths still need cleaning up, if any.
    pub cleanup_warning: Option<String>,
}

/// What installing (or updating) a plugin did.
#[derive(Debug, Clone, PartialEq)]
pub struct InstalledPlugin {
    pub package: PluginPackage,
    /// It was installed before: this was an update.
    pub replaced: bool,
    /// What the copy left out.
    pub notes: Vec<String>,
    /// Incomplete cleanup of a previous copy after a successful commit.
    pub cleanup_warning: Option<String>,
}

/// The catalogs a load has read so far, by marketplace name — or why one
/// could not be read.
#[derive(Debug, Default)]
pub(crate) struct CatalogCache {
    read: std::collections::BTreeMap<String, Result<Marketplace, PackageError>>,
}

impl CatalogCache {
    /// The catalog of `name`, read by `read` the first time it is asked for.
    fn catalog(
        &mut self,
        name: &str,
        read: impl FnOnce() -> Result<Marketplace, PackageError>,
    ) -> &Result<Marketplace, PackageError> {
        self.read.entry(name.to_string()).or_insert_with(read)
    }
}

/// One marketplace's catalog as read: where its files are and what it
/// lists — or why it could not be read.
pub type CatalogRead = Result<(PathBuf, Marketplace), String>;

/// What a staged copy depends on. Adding the same source again refreshes
/// `updated_at` without changing the checkout or the work based on it.
fn marketplace_input(
    record: &MarketplaceRecord,
) -> (&MarketplaceSource, Option<&str>, Option<&str>) {
    (
        &record.source,
        record.revision.as_deref(),
        record.addition_id.as_deref(),
    )
}

/// Home precedes project: both the displayed choice and the later install
/// must refer to the same winning directory, not just the same name.
fn found_source(found: &[FoundMarketplace], name: &str) -> Option<MarketplaceSource> {
    found
        .iter()
        .find(|market| {
            market
                .catalog
                .as_ref()
                .is_ok_and(|catalog| catalog.name == name)
        })
        .map(|market| MarketplaceSource::Local {
            path: market.root.display().to_string(),
        })
}

/// A timestamp is not an identity: a local copy can be reinstalled with
/// the same path, version and clock reading and still be a new target.
fn fresh_id() -> Result<String, String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)
        .map_err(|err| format!("could not identify the new plugin record: {err}"))?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

// One-shot interleavings on the test's thread, without racing a worker.
#[cfg(test)]
thread_local! {
    pub(super) static ON_WRITE_LOCK_ATTEMPT: std::cell::Cell<Option<CancelToken>> =
        const { std::cell::Cell::new(None) };
    pub(super) static BEFORE_REGISTRY_PUBLISH: std::cell::Cell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::Cell::new(None) };
    pub(super) static BEFORE_RETIRED_DELETE: std::cell::Cell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::Cell::new(None) };
}

/// File changes under the writer lock. Take a retired copy aside; put
/// the next package in a fresh directory, never at the retired path.
/// Undo them in reverse order while the caller still owns the staging area.
#[derive(Default)]
struct FileChanges {
    reversible: Vec<FileChange>,
    // A managed update has its own destination. The currently published
    // copy must remain usable until the registry points to that destination.
    superseded: Option<PathBuf>,
}

enum FileChange {
    Removed {
        path: PathBuf,
        aside: tempfile::TempDir,
    },
    Placed {
        path: PathBuf,
        from: PathBuf,
    },
    CreatedDir(PathBuf),
}

impl FileChanges {
    fn remove(&mut self, store: &PluginStore, path: &Path) -> Result<(), String> {
        match std::fs::symlink_metadata(path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(format!("{}: {err}", path.display())),
            Ok(_) => {}
        }
        let mut aside = store.stage("replaced-")?;
        std::fs::rename(path, aside.path().join("old"))
            .map_err(|err| format!("{}: {err}", path.display()))?;
        // Don't let unwinding drop the only copy either.
        aside.disable_cleanup(true);
        self.reversible.push(FileChange::Removed {
            path: path.to_owned(),
            aside,
        });
        Ok(())
    }

    fn place(&mut self, store: &PluginStore, from: &Path, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("{}: {err}", parent.display()))?;
        }
        self.remove(store, path)?;
        std::fs::rename(from, path).map_err(|err| format!("{}: {err}", path.display()))?;
        self.reversible.push(FileChange::Placed {
            path: path.to_owned(),
            from: from.to_owned(),
        });
        Ok(())
    }

    fn create_dir(&mut self, path: &Path, existing_ok: bool) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("{}: {err}", parent.display()))?;
        }
        match std::fs::create_dir(path) {
            Ok(()) => self
                .reversible
                .push(FileChange::CreatedDir(path.to_owned())),
            Err(err)
                if existing_ok
                    && err.kind() == std::io::ErrorKind::AlreadyExists
                    && path.is_dir() => {}
            Err(err) => return Err(format!("{}: {err}", path.display())),
        }
        Ok(())
    }

    fn rollback(self, mut error: String) -> String {
        for change in self.reversible.into_iter().rev() {
            match change {
                FileChange::Removed { path, aside } => {
                    let old = aside.path().join("old");
                    if let Err(err) = std::fs::rename(&old, &path) {
                        error.push_str(&format!(
                            " — couldn't restore {}: {err}; the previous copy is kept at {}",
                            path.display(),
                            old.display()
                        ));
                    } else {
                        let _ = aside.close();
                    }
                }
                FileChange::Placed { path, from } => {
                    if let Err(err) = std::fs::rename(&path, from) {
                        error.push_str(&format!(
                            " — couldn't undo placement of {}: {err}",
                            path.display()
                        ));
                    }
                }
                FileChange::CreatedDir(path) => {
                    // Never discard data written to it in the meantime.
                    if let Err(err) = std::fs::remove_dir(&path) {
                        error.push_str(&format!(" — couldn't remove {}: {err}", path.display()));
                    }
                }
            }
        }
        error
    }

    /// These directories are still in the live tree. Only prune them while
    /// holding the writer lock, before another placement can start.
    fn prune_parents(&self) {
        for change in &self.reversible {
            if let FileChange::Removed { path, .. } = change
                && let Some(parent) = path.parent()
            {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }

    /// Publication succeeded. Isolate the old copy under the writer lock,
    /// but don't let cleanup turn a committed update into a failed job.
    fn finish(mut self, store: &PluginStore, lock: StoreLock) -> Option<String> {
        let mut retained = Vec::new();
        if let Some(path) = self.superseded.take()
            && let Err(error) = self.remove(store, &path)
        {
            retained.push(format!("{} ({error})", path.display()));
        }
        self.prune_parents();
        drop(lock);
        // Only isolated staging paths are deleted without the lock.
        for change in self.reversible {
            if let FileChange::Removed { aside, .. } = change {
                let dir = aside.keep();
                #[cfg(test)]
                if let Some(before) = BEFORE_RETIRED_DELETE.take() {
                    before();
                }
                if let Err(error) = std::fs::remove_dir_all(&dir) {
                    let old = dir.join("old");
                    let left = if matches!(old.try_exists(), Ok(false)) {
                        dir
                    } else {
                        old
                    };
                    retained.push(format!("{} ({error})", left.display()));
                }
            }
        }
        (!retained.is_empty())
            .then(|| format!("Cleanup incomplete — check {}", retained.join(", ")))
    }
}

fn check_cancel(cancel: Option<&CancelToken>) -> Result<(), String> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err("cancelled".into());
    }
    Ok(())
}

/// Open a separate handle per operation: both flock and LockFileEx keep
/// these apart even within one process. The registry itself is replaced
/// by rename, so its inode cannot be the lock.
struct StoreLock(std::fs::File);

impl Drop for StoreLock {
    fn drop(&mut self) {
        // A concurrent fork can still have the descriptor until exec.
        let _ = self.0.unlock();
    }
}

impl StoreLock {
    fn open(layout: &PluginLayout) -> Result<std::fs::File, String> {
        let registry = layout.registry_file();
        let path = registry
            .canonicalize()
            .unwrap_or(registry)
            .with_file_name(".plugins.lock");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("{}: {err}", parent.display()))?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .open(&path)
            .map_err(|err| format!("{}: {err}", path.display()))
    }

    /// Only workers and the synchronous CLI may wait. Never proceed
    /// unlocked if another process is suspended or locking is unsupported.
    fn acquire(
        layout: &PluginLayout,
        exclusive: bool,
        cancel: Option<&CancelToken>,
    ) -> Result<Self, String> {
        use std::time::{Duration, Instant};
        let file = Self::open(layout)?;
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            check_cancel(cancel)?;
            let result = if exclusive {
                file.try_lock()
            } else {
                file.try_lock_shared()
            };
            #[cfg(test)]
            if exclusive && let Some(cancel) = ON_WRITE_LOCK_ATTEMPT.take() {
                cancel.cancel();
            }
            match result {
                Ok(()) => {
                    let guard = Self(file);
                    check_cancel(cancel)?;
                    return Ok(guard);
                }
                Err(std::fs::TryLockError::WouldBlock) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(std::fs::TryLockError::WouldBlock) => {
                    return Err("Plugin store busy — try again".into());
                }
                Err(error) => return Err(format!("Could not lock plugin store: {error}")),
            }
        }
    }
}

/// The plugins root, operated on.
#[derive(Debug, Clone)]
pub struct PluginStore {
    pub layout: PluginLayout,
    /// This binary, for git's detach tier (`docs/tools/tty-detach.md`).
    pub detach_helper: Option<PathBuf>,
}

impl PluginStore {
    #[must_use]
    pub fn new(layout: PluginLayout, detach_helper: Option<PathBuf>) -> Self {
        Self {
            layout,
            detach_helper,
        }
    }

    fn git<'a>(&'a self, cancel: &'a CancelToken) -> Git<'a> {
        Git {
            detach_helper: self.detach_helper.as_deref(),
            cancel,
            timeout: GIT_TIMEOUT,
        }
    }

    /// `plugins.json` as it is on disk now — an empty registry for a file
    /// that is not there.
    ///
    /// # Errors
    /// A file that cannot be read or will not parse.
    pub fn registry(&self) -> Result<Registry, String> {
        self.read_registry(true)
    }

    /// Like [`Self::registry`], but for reloading a committed change: a
    /// missing file is not evidence that the writer published an empty one.
    ///
    /// # Errors
    /// The file is absent, unreadable or will not parse.
    pub fn published_registry(&self) -> Result<Registry, String> {
        self.read_registry(false)
    }

    fn read_registry(&self, allow_missing: bool) -> Result<Registry, String> {
        let text = match std::fs::read_to_string(self.layout.registry_file()) {
            Ok(text) => text,
            Err(err) if allow_missing && err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Registry::default());
            }
            Err(err) => return Err(format!("plugins.json: {err}")),
        };
        let mut registry = Registry::parse(&text)
            .map_err(|err| format!("plugins.json will not parse ({err}) — fix or remove it"))?;
        for (key, record) in &mut registry.plugins {
            // An older writer drops install_id. Never claim a user's folder
            // merely because its last components resemble one of our copies.
            if record.install_id.is_none()
                && let Some(root) = record.root.as_deref()
                && let Some(copy) = copy_id_from_root(key, root)
                && self.absolute_copy_root(key, copy).as_deref() == Some(root)
            {
                record.install_id = Some(copy.to_owned());
            }
            // With a validated ID, derive the path from the current layout
            // even if the store has moved since the last write.
            if record.install_id.as_deref().is_some_and(is_copy_id) {
                record.root = None;
            }
        }
        Ok(registry)
    }

    /// A legacy hint, never a prerequisite for reading or writing the
    /// native ID. Do not turn unknown keys or lossy paths into locations.
    pub(super) fn absolute_copy_root(&self, key: &str, copy: &str) -> Option<String> {
        let id = PluginId::parse(key).ok()?;
        let path = self.layout.managed_dir(&id, Some(copy));
        std::path::absolute(path)
            .ok()?
            .into_os_string()
            .into_string()
            .ok()
    }

    /// Apply `change` to `plugins.json` as it is on disk at this moment and
    /// write it back — never over a file that will not parse. `change` runs
    /// under the store lock and must not start another write.
    ///
    /// # Errors
    /// The file cannot be read, will not parse, or cannot be written.
    pub fn record(&self, change: impl FnOnce(&mut Registry)) -> Result<Registry, String> {
        self.commit(|registry| {
            change(registry);
            Ok(registry.clone())
        })
    }

    /// A registry-only change (for instance, a project toggle).
    fn commit<T>(
        &self,
        change: impl FnOnce(&mut Registry) -> Result<T, String>,
    ) -> Result<T, String> {
        self.commit_files(None, |registry, _| change(registry))
            .map(|(result, _)| result)
    }

    /// Read a coherent registry and package tree without waiting on the
    /// event loop. `None` means a worker must wait or report the lock error.
    /// The reader must not start another write.
    pub fn try_read_committed<T>(&self, read: impl FnOnce(&Self) -> T) -> Option<T> {
        let file = StoreLock::open(&self.layout).ok()?;
        file.try_lock_shared().ok()?;
        let _guard = StoreLock(file);
        Some(read(self))
    }

    /// Wait on a worker, never on the event loop. Unlike a new edit, a
    /// committed change cannot be abandoned on a timeout. Sleep in the OS
    /// until the writer releases the lock. Another writer could then win,
    /// so the loop still has to use `try_read_committed`.
    ///
    /// # Errors
    /// The store lock could not be opened or acquired.
    pub fn wait_for_commit(&self) -> Result<(), String> {
        let file = StoreLock::open(&self.layout)?;
        file.lock_shared()
            .map_err(|error| format!("Could not lock plugin store: {error}"))?;
        drop(StoreLock(file));
        Ok(())
    }

    /// The only writer. Read and validate before touching live files; a
    /// staged job may find its target has changed or gone in the meantime.
    /// Once `change` starts, always finish the commit or rollback, even on Esc.
    fn commit_files<T>(
        &self,
        cancel: Option<&CancelToken>,
        change: impl FnOnce(&mut Registry, &mut FileChanges) -> Result<T, String>,
    ) -> Result<(T, Option<String>), String> {
        let update = StoreLock::acquire(&self.layout, true, cancel)?;
        let mut registry = self.registry()?;
        let path = self.layout.registry_file();
        let mut files = FileChanges::default();
        check_cancel(cancel)?;
        let result = change(&mut registry, &mut files).and_then(|result| {
            // The previous release loads and preserves `root` but ignores
            // install_id. Only this disposable disk snapshot needs both.
            for (key, record) in &mut registry.plugins {
                if let Some(copy) = record.install_id.as_deref().filter(|id| is_copy_id(id)) {
                    record.root = self.absolute_copy_root(key, copy);
                }
            }
            #[cfg(test)]
            if let Some(before) = BEFORE_REGISTRY_PUBLISH.take() {
                before();
            }
            crate::llm::mcp::write_config_file(&path, &registry.serialize())
                .map_err(|err| format!("could not save plugins.json: {err}"))?;
            Ok(result)
        });
        match result {
            Ok(result) => Ok((result, files.finish(self, update))),
            Err(error) => Err(files.rollback(error)),
        }
    }

    /// Where the marketplace `name`'s files are: a git source's checkout, or
    /// the directory a local source names.
    #[must_use]
    pub fn marketplace_root(&self, name: &str, record: &MarketplaceRecord) -> PathBuf {
        match &record.source {
            MarketplaceSource::Git { .. } => self.layout.marketplace_dir(name),
            MarketplaceSource::Local { path } => PathBuf::from(path),
        }
    }

    /// Where the installed plugin `id` loads from: the directory it is kept
    /// in, for one loaded in place; else its copy under `installed/`.
    #[must_use]
    pub fn plugin_root(&self, id: &PluginId, record: &InstalledRecord) -> PathBuf {
        record.root.as_ref().map_or_else(
            || self.layout.managed_dir(id, record.install_id.as_deref()),
            PathBuf::from,
        )
    }

    /// Read the installed plugin `id` as a session loads it.
    ///
    /// # Errors
    /// A plugin that is not installed, or one whose files cannot be read.
    pub fn installed_package(&self, id: &PluginId) -> Result<PluginPackage, String> {
        let registry = self.registry()?;
        self.read_installed(&registry, id, &mut CatalogCache::default())
            .map_err(PackageError::message)
    }

    /// Read the installed plugin `id` of `registry`. One loaded in place
    /// reads its marketplace entry too — the manifest of a directory that
    /// has none, Claude Code's rule — through `cache`, so a marketplace's
    /// catalog is read once however many of its plugins load.
    pub(super) fn read_installed(
        &self,
        registry: &Registry,
        id: &PluginId,
        cache: &mut CatalogCache,
    ) -> Result<PluginPackage, PackageError> {
        let record = registry
            .plugins
            .get(&id.key())
            .ok_or_else(|| format!("`{id}` is not installed"))?;
        let root = self.plugin_root(id, record);
        let data = self.layout.data_dir(id);
        if record.root.is_none() {
            return load_package(id, &root, &data, None);
        }
        let catalog = registry.marketplaces.get(&id.marketplace).map(|market| {
            cache.catalog(&id.marketplace, || {
                entry_catalog(&self.marketplace_root(&id.marketplace, market))
            })
        });
        let entry = match catalog {
            Some(Ok(catalog)) => catalog.plugins.iter().find(|e| e.name == id.name).cloned(),
            // The entry is the manifest of a plugin folder with none, so for
            // one the catalog's error is its own: no missing manifest to
            // retry when the catalog is what needs correcting.
            Some(Err(error)) if root.is_dir() && matches!(find_manifest(&root), Ok(None)) => {
                return Err(error.clone());
            }
            Some(Err(_)) | None => None,
        };
        load_package(id, &root, &data, entry.as_ref())
    }

    /// Every added marketplace's catalog, by name, in name order — or why
    /// it could not be read.
    #[must_use]
    pub fn catalogs(&self, registry: &Registry) -> Vec<(String, CatalogRead)> {
        registry
            .marketplaces
            .iter()
            .map(|(name, record)| {
                let root = self.marketplace_root(name, record);
                let catalog = read_catalog(&root).and_then(|market| {
                    if market.name == *name {
                        Ok((root, market))
                    } else {
                        Err(format!(
                            "its catalog is now named `{}`, not `{name}` — remove it and add it again",
                            market.name
                        ))
                    }
                });
                (name.clone(), catalog)
            })
            .collect()
    }

    /// A fresh directory under the tree's staging area, removed when the
    /// handle drops — what everything is assembled in before it is renamed
    /// into place.
    fn stage(&self, prefix: &str) -> Result<tempfile::TempDir, String> {
        let staging = self.layout.staging_dir();
        std::fs::create_dir_all(&staging).map_err(|err| format!("{}: {err}", staging.display()))?;
        tempfile::Builder::new()
            .prefix(prefix)
            .tempdir_in(&staging)
            .map_err(|err| format!("{}: {err}", staging.display()))
    }

    // ===== marketplaces =====

    /// Add the marketplace `source` names: a git repository is fetched into
    /// the tree, a directory is read where it is. Its name is the one its
    /// catalog gives.
    ///
    /// # Errors
    /// The source cannot be fetched or read, is not a marketplace, or names
    /// a marketplace already added from another source.
    pub fn add_marketplace(
        &self,
        source: &MarketplaceSource,
        cancel: &CancelToken,
        now: i64,
    ) -> Result<AddedMarketplace, String> {
        let (catalog, revision, staged) = match source {
            MarketplaceSource::Local { path } => {
                let root = PathBuf::from(path);
                if !root.is_dir() {
                    return Err(format!("{path} is not a directory"));
                }
                (read_catalog(&root)?, None, None)
            }
            MarketplaceSource::Git { url, ref_name } => {
                let stage = self.stage("marketplace-")?;
                // Checked out under the repository's own name: a plugin
                // repository whose manifest names nothing is named after
                // its directory, as Claude Code names it.
                let checkout = stage.path().join(repository_name(url));
                let revision = self.git(cancel).fetch_commit(
                    url,
                    ref_name.as_deref(),
                    None,
                    None,
                    &checkout,
                )?;
                let catalog = read_catalog(&checkout)?;
                (catalog, Some(revision), Some((stage, checkout)))
            }
        };
        let name = catalog.name.clone();
        // The name is about to become a directory under the tree.
        validate_name(&name)
            .map_err(|reason| format!("invalid marketplace name `{name}`: {reason}"))?;
        check_reserved(&name, source)?;
        let (already, cleanup_warning) = self.commit_files(Some(cancel), |registry, files| {
            if let Some(existing) = registry.marketplaces.get_mut(&name) {
                if existing.source != *source {
                    return Err(format!(
                        "a marketplace named `{name}` is already added from {} — remove it first",
                        existing.source.label()
                    ));
                }
                existing.updated_at = Some(now);
                return Ok(true);
            }
            if let Some((_stage, checkout)) = &staged {
                files.place(self, checkout, &self.layout.marketplace_dir(&name))?;
            }
            registry.marketplaces.insert(
                name.clone(),
                MarketplaceRecord {
                    addition_id: Some(fresh_id()?),
                    source: source.clone(),
                    revision,
                    updated_at: Some(now),
                },
            );
            Ok(false)
        })?;
        Ok(AddedMarketplace {
            plugins: catalog.plugins.len(),
            name,
            already,
            cleanup_warning,
        })
    }

    /// Fetch the marketplace `name` again — a git source's newest commit of
    /// its ref; a directory is read in place and has nothing to fetch — and
    /// say which of its installed plugins its catalog now has a newer copy
    /// of.
    ///
    /// # Errors
    /// An unknown marketplace, a fetch that fails, or a catalog that is no
    /// longer one, or no longer this marketplace's.
    pub fn update_marketplace(
        &self,
        name: &str,
        cancel: &CancelToken,
        now: i64,
    ) -> Result<UpdatedMarketplace, String> {
        self.update_marketplace_from(&self.registry()?, name, cancel, now)
    }

    /// Update only the marketplace whose tab was displayed. Check before
    /// fetching; the commit also rechecks after the fetch.
    ///
    /// # Errors
    /// A stale tab, or any error from [`Self::update_marketplace`].
    pub fn update_marketplace_for_record(
        &self,
        name: &str,
        expected: &MarketplaceRecord,
        cancel: &CancelToken,
        now: i64,
    ) -> Result<UpdatedMarketplace, String> {
        let registry = self.registry()?;
        if registry.marketplaces.get(name).map(marketplace_input)
            != Some(marketplace_input(expected))
        {
            return Err(format!(
                "marketplace `{name}` changed — check it and try again"
            ));
        }
        self.update_marketplace_from(&registry, name, cancel, now)
    }

    pub(super) fn update_marketplace_from(
        &self,
        registry: &Registry,
        name: &str,
        cancel: &CancelToken,
        now: i64,
    ) -> Result<UpdatedMarketplace, String> {
        let record = registry
            .marketplaces
            .get(name)
            .ok_or_else(|| format!("no marketplace named `{name}` is added"))?;
        let root = self.marketplace_root(name, record);
        let mut changed = false;
        let mut cleanup_warning = None;
        let updates;
        if let MarketplaceSource::Git { url, ref_name } = &record.source {
            let stage = self.stage("marketplace-")?;
            // Under its own name, so a repository that names nothing reads
            // as the marketplace it was added as.
            let checkout = stage.path().join(name);
            let revision =
                self.git(cancel)
                    .fetch_commit(url, ref_name.as_deref(), None, None, &checkout)?;
            let catalog = read_catalog(&checkout)?;
            if catalog.name != name {
                return Err(format!(
                    "the repository's catalog is now named `{}`, not `{name}`",
                    catalog.name
                ));
            }
            changed = record.revision.as_deref() != Some(revision.as_str());
            (updates, cleanup_warning) = self.commit_files(Some(cancel), |registry, files| {
                let current = registry
                    .marketplaces
                    .get_mut(name)
                    .filter(|current| marketplace_input(current) == marketplace_input(record))
                    .ok_or_else(|| {
                        format!("marketplace `{name}` changed during the update — try again")
                    })?;
                files.place(self, &checkout, &root)?;
                current.revision = Some(revision);
                current.updated_at = Some(now);
                // The checkout can be replaced again as soon as we unlock.
                Ok(marketplace_updates(registry, name, &catalog, &root))
            })?;
        } else {
            updates = marketplace_updates(registry, name, &read_catalog(&root)?, &root);
        }
        Ok(UpdatedMarketplace {
            name: name.to_string(),
            changed,
            updates,
            cleanup_warning,
        })
    }

    /// Remove the marketplace `name` and uninstall every plugin installed
    /// from it. A git source's checkout goes; a directory read in place is
    /// the user's and is left alone. Returns the plugins uninstalled.
    ///
    /// # Errors
    /// An unknown marketplace, or a registry that cannot be written.
    pub fn remove_marketplace(&self, name: &str) -> Result<RemovedPlugins, String> {
        self.remove_marketplace_if(name, |_, _, _| true)
    }

    /// Remove only the marketplace and exact installations confirmed in
    /// `/plugins`. A new member or a replacement of any member invalidates it.
    ///
    /// # Errors
    /// A stale confirmation, or any error from [`Self::remove_marketplace`].
    pub fn remove_marketplace_for_records(
        &self,
        name: &str,
        expected: &MarketplaceRecord,
        members: &BTreeMap<String, Arc<InstalledRecord>>,
    ) -> Result<RemovedPlugins, String> {
        self.remove_marketplace_if(name, |record, plugins, registry| {
            marketplace_input(record) == marketplace_input(expected)
                && plugins.len() == members.len()
                && plugins
                    .iter()
                    .all(|key| members.get(key).map(Arc::as_ref) == registry.plugins.get(key))
        })
    }

    fn remove_marketplace_if(
        &self,
        name: &str,
        matches: impl FnOnce(&MarketplaceRecord, &[String], &Registry) -> bool,
    ) -> Result<RemovedPlugins, String> {
        let (plugins, cleanup_warning) = self.commit_files(None, |registry, files| {
            let record = registry
                .marketplaces
                .remove(name)
                .ok_or_else(|| format!("no marketplace named `{name}` is added"))?;
            let plugins = registry.plugins_of(name);
            if !matches(&record, &plugins, registry) {
                return Err(format!(
                    "marketplace `{name}` changed — check it and try again"
                ));
            }
            for key in &plugins {
                if let Ok(id) = PluginId::parse(key) {
                    self.remove_files(files, &id, &registry.plugins[key])?;
                }
                registry.remove_plugin(key);
            }
            if record.source.is_git() {
                files.remove(self, &self.layout.marketplace_dir(name))?;
            }
            Ok(plugins)
        })?;
        Ok(RemovedPlugins {
            plugins,
            cleanup_warning,
        })
    }

    // ===== plugins =====

    /// Install the plugin `id` from its marketplace — or update it, when it
    /// is installed: fetch its source, read it, copy it into place, record
    /// it. Its data directory is created, and kept across updates.
    ///
    /// # Errors
    /// An unknown marketplace or plugin, a source this app does not fetch,
    /// a fetch that fails, a plugin its own format rejects, a copy past the
    /// bounds, or a registry that cannot be written.
    pub fn install(
        &self,
        id: &PluginId,
        cancel: &CancelToken,
        now: i64,
    ) -> Result<InstalledPlugin, String> {
        self.install_found(id, &[], cancel, now)
            .map(|(installed, _)| installed)
    }

    /// As [`Self::install`], also considering marketplaces found in the home
    /// directory and project (`docs/config/agents-dir.md`), in that order.
    /// An added marketplace keeps its name. A found one is recorded with
    /// the install, never separately: rollback must not remove a marketplace
    /// another chat has since adopted.
    ///
    /// # Errors
    /// What adding the marketplace or installing refuses.
    pub fn install_found(
        &self,
        id: &PluginId,
        found: &[FoundMarketplace],
        cancel: &CancelToken,
        now: i64,
    ) -> Result<(InstalledPlugin, Option<AddedMarketplace>), String> {
        self.install_from(&self.registry()?, id, found, cancel, now)
    }

    /// Start an install or update from a displayed catalog, including the
    /// case where there was no installation or the marketplace was found.
    /// [`Self::install_found`] has the same checks once staging begins.
    ///
    /// # Errors
    /// A stale selection, or any error from [`Self::install_found`].
    pub fn install_for_record(
        &self,
        id: &PluginId,
        expected: Option<&InstalledRecord>,
        market: &MarketplaceRecord,
        found: Option<&[FoundMarketplace]>,
        cancel: &CancelToken,
        now: i64,
    ) -> Result<(InstalledPlugin, Option<AddedMarketplace>), String> {
        let registry = self.registry()?;
        let same_market = match (registry.marketplaces.get(&id.marketplace), found) {
            (Some(current), None) => marketplace_input(current) == marketplace_input(market),
            (None, Some(found)) => {
                found_source(found, &id.marketplace).as_ref() == Some(&market.source)
            }
            _ => false,
        };
        if !same_market || registry.plugins.get(&id.key()) != expected {
            return Err(format!(
                "`{id}` or its marketplace changed — check it and try again"
            ));
        }
        self.install_from(&registry, id, found.unwrap_or_default(), cancel, now)
    }

    pub(super) fn install_from(
        &self,
        registry: &Registry,
        id: &PluginId,
        found: &[FoundMarketplace],
        cancel: &CancelToken,
        now: i64,
    ) -> Result<(InstalledPlugin, Option<AddedMarketplace>), String> {
        let existing = registry.marketplaces.get(&id.marketplace);
        let new;
        let record = if let Some(record) = existing {
            record
        } else {
            let source = found_source(found, &id.marketplace)
                .ok_or_else(|| format!("no marketplace named `{}` is added", id.marketplace))?;
            validate_name(&id.marketplace)?;
            check_reserved(&id.marketplace, &source)?;
            new = MarketplaceRecord {
                addition_id: Some(fresh_id()?),
                source,
                revision: None,
                updated_at: Some(now),
            };
            &new
        };
        // Even a failed marketplace update can put a different checkout
        // at the same path temporarily. Pin this one from the registry
        // recheck through staging its relative files, not just at commit.
        let mut checkout_guard = None;
        if record.source.is_git() {
            checkout_guard = Some(StoreLock::acquire(&self.layout, false, Some(cancel))?);
            let current = self.registry()?;
            if current
                .marketplaces
                .get(&id.marketplace)
                .map(marketplace_input)
                != Some(marketplace_input(record))
            {
                return Err(format!(
                    "`{id}` marketplace changed — check it and try again"
                ));
            }
        }
        let root = self.marketplace_root(&id.marketplace, record);
        let catalog = read_catalog(&root)?;
        if catalog.name != id.marketplace {
            return Err(format!(
                "marketplace `{}` is now named `{}` — try again",
                id.marketplace, catalog.name
            ));
        }
        let entry = catalog
            .plugins
            .iter()
            .find(|entry| entry.name == id.name)
            .ok_or_else(|| {
                format!(
                    "marketplace `{}` lists no plugin `{}`",
                    id.marketplace, id.name
                )
            })?;
        entry
            .source
            .installable()
            .map_err(|reason| format!("`{}` cannot be installed: {reason}", id.name))?;

        // The plugin's files, wherever its entry says they are.
        let fetched;
        let (source_dir, revision) = match &entry.source {
            PluginSource::Local { path } => {
                let dir = root.join(path);
                let resolved = dir
                    .canonicalize()
                    .map_err(|err| format!("{}: {err}", dir.display()))?;
                let base = root.canonicalize().map_err(|err| err.to_string())?;
                if !resolved.starts_with(&base) {
                    return Err(format!("`{}` leaves the marketplace", entry.source.label()));
                }
                (resolved, record.revision.clone())
            }
            PluginSource::Git {
                url,
                path,
                ref_name,
                sha,
            } => {
                // This entry has its own repository. The parsed catalog is
                // all we need from the marketplace while Git runs.
                drop(checkout_guard.take());
                fetched = self.stage("source-")?;
                let checkout = fetched.path().join("checkout");
                let revision = self.git(cancel).fetch_commit(
                    url,
                    ref_name.as_deref(),
                    sha.as_deref(),
                    path.as_deref(),
                    &checkout,
                )?;
                let dir = match path {
                    Some(path) => checkout.join(path),
                    None => checkout,
                };
                if !dir.is_dir() {
                    return Err(format!(
                        "the repository has no directory `{}`",
                        path.as_deref().unwrap_or_default()
                    ));
                }
                (dir, Some(revision))
            }
            PluginSource::Unsupported { reason, .. } => return Err(reason.clone()),
        };

        // A plugin kept in a marketplace that is itself a directory loads in
        // place (Claude Code's rule): its folder is the plugin, edits and
        // all — nothing is copied, and there is never an update to fetch.
        let data = self.layout.data_dir(id);
        let in_place =
            !record.source.is_git() && matches!(entry.source, PluginSource::Local { .. });
        let assembly;
        let (prepared, digest, notes) = if in_place {
            (source_dir, None, Vec::new())
        } else {
            // Reject an invalid package before copying. Do the tree walk and
            // copy outside the commit; only the final rename needs the lock.
            read_plugin(id, &source_dir, &data, Some(entry))?;
            let digest = tree_digest(&source_dir).ok();
            assembly = self.stage("install-")?;
            let copy = assembly.path().join(&id.name);
            let notes = copy_tree(&source_dir, &copy)?;
            if find_manifest(&copy)?.is_none() {
                write_entry_manifest(&copy, entry)?;
            }
            (copy, digest, notes)
        };

        // Never try to upgrade a shared lock. The commit independently
        // checks whether the staged copy still belongs here.
        drop(checkout_guard);
        let ((package, replaced, added), cleanup_warning) =
            self.commit_files(Some(cancel), |current, files| {
                let key = id.key();
                if current
                    .marketplaces
                    .get(&id.marketplace)
                    .map(marketplace_input)
                    != existing.map(marketplace_input)
                    || current.plugins.get(&key) != registry.plugins.get(&key)
                {
                    return Err(format!(
                        "`{id}` or its marketplace changed during installation — try again"
                    ));
                }
                let mut install_id = fresh_id()?;
                if let Some(old) = current.plugins.get(&key).filter(|old| old.root.is_none()) {
                    files.superseded = Some(self.plugin_root(id, old));
                }
                let mut package = if in_place {
                    read_plugin(id, &prepared, &data, Some(entry))?
                } else {
                    install_id.insert_str(0, COPY_PREFIX);
                    let dest = self.layout.managed_dir(id, Some(&install_id));
                    // Reserve a new parent exclusively. Never replace a tree
                    // another session might still refer to, even on collision.
                    files.create_dir(dest.parent().expect("managed plugin parent"), false)?;
                    files.place(self, &prepared, &dest)?;
                    read_plugin(id, &dest, &data, None)?
                };
                files.create_dir(&data, true)?;
                let version = package
                    .manifest
                    .version
                    .clone()
                    .or_else(|| entry.version.clone());
                let added = existing.is_none().then(|| {
                    current
                        .marketplaces
                        .insert(id.marketplace.clone(), record.clone());
                    AddedMarketplace {
                        name: id.marketplace.clone(),
                        already: false,
                        plugins: catalog.plugins.len(),
                        cleanup_warning: None,
                    }
                });
                let installed = InstalledRecord {
                    install_id: Some(install_id),
                    version,
                    revision,
                    installed_at: Some(now),
                    digest,
                    root: in_place.then(|| prepared.display().to_string()),
                    offered: entry.version.clone(),
                };
                // Capture our own commit. A replacement may already be live
                // by the time we finish cleaning up the retired files.
                package.installation = Some(Arc::new(installed.clone()));
                let replaced = current.plugins.insert(key, installed).is_some();
                Ok((package, replaced, added))
            })?;
        Ok((
            InstalledPlugin {
                package,
                replaced,
                notes,
                cleanup_warning,
            },
            added,
        ))
    }

    /// Uninstall `id`: its copy and its data directory go, and the registry
    /// forgets it everywhere.
    ///
    /// # Errors
    /// A plugin that is not installed, or a registry that cannot be written.
    pub fn uninstall(&self, id: &PluginId) -> Result<RemovedPlugins, String> {
        self.commit_uninstall(id, None)
    }

    /// Uninstall only the copy confirmed in `/plugins`.
    ///
    /// # Errors
    /// A stale confirmation, or any error from [`Self::uninstall`].
    pub fn uninstall_for_install(
        &self,
        id: &PluginId,
        expected: &InstalledRecord,
    ) -> Result<RemovedPlugins, String> {
        self.commit_uninstall(id, Some(expected))
    }

    fn commit_uninstall(
        &self,
        id: &PluginId,
        expected: Option<&InstalledRecord>,
    ) -> Result<RemovedPlugins, String> {
        let (key, cleanup_warning) = self.commit_files(None, |registry, files| {
            let key = id.key();
            if expected.is_some() && registry.plugins.get(&key) != expected {
                return Err(format!("`{id}` changed — check the plugin and try again"));
            }
            let record = registry
                .plugins
                .get(&key)
                .ok_or_else(|| format!("`{id}` is not installed"))?;
            self.remove_files(files, id, record)?;
            registry.remove_plugin(&key);
            Ok(key)
        })?;
        Ok(RemovedPlugins {
            plugins: vec![key],
            cleanup_warning,
        })
    }

    /// Only managed paths: never move the source of an in-place install.
    fn remove_files(
        &self,
        files: &mut FileChanges,
        id: &PluginId,
        record: &InstalledRecord,
    ) -> Result<(), String> {
        if record.root.is_none() {
            files.remove(self, &self.plugin_root(id, record))?;
        }
        files.remove(self, &self.layout.data_dir(id))
    }

    /// Turn `id` on or off in the directory `project`.
    ///
    /// # Errors
    /// A plugin that is not installed, or a registry that cannot be written.
    pub fn set_enabled(&self, project: &str, id: &PluginId, enabled: bool) -> Result<(), String> {
        self.commit_enabled(project, id, enabled, None)
    }

    /// Apply a queued `/plugins` toggle only to the copy and switch the
    /// user saw. Unlike the CLI, the page inverts the displayed state.
    ///
    /// # Errors
    /// The installation or switch changed, or the registry cannot be written.
    pub fn set_enabled_for_install(
        &self,
        project: &str,
        id: &PluginId,
        enabled: bool,
        expected: &InstalledRecord,
    ) -> Result<(), String> {
        self.commit_enabled(project, id, enabled, Some(expected))
    }

    fn commit_enabled(
        &self,
        project: &str,
        id: &PluginId,
        enabled: bool,
        expected: Option<&InstalledRecord>,
    ) -> Result<(), String> {
        self.commit(|registry| {
            let key = id.key();
            let Some(current) = registry.plugins.get(&key) else {
                return Err(format!("`{id}` is not installed"));
            };
            // A second Enable of the same copy must not claim the first
            // chat's private review, even if neither has reloaded yet.
            if expected.is_some_and(|record| {
                record != current || registry.is_enabled(project, &key) == enabled
            }) {
                return Err(format!("`{id}` changed — check the plugin and try again"));
            }
            registry.set_enabled(project, &key, enabled);
            Ok(())
        })
    }
}

/// The directory name a git source's checkout is made under: the last
/// segment of its URL or path, `.git` dropped, cut to a plain name — or
/// `marketplace` when nothing of it is one.
#[must_use]
pub(crate) fn repository_name(url: &str) -> String {
    let last = url
        .trim_end_matches('/')
        .rsplit(['/', ':', '\\'])
        .next()
        .unwrap_or_default();
    let stem = last.strip_suffix(".git").unwrap_or(last);
    let plain: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let plain = plain.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    if validate_name(plain).is_ok() {
        plain.to_string()
    } else {
        "marketplace".to_string()
    }
}

/// Write `entry` as a Claude Code manifest into the plugin copy `dir`.
fn write_entry_manifest(dir: &Path, entry: &MarketplaceEntry) -> Result<(), String> {
    let text = match &entry.manifest_fields {
        Some(fields) => fields.clone(),
        None => {
            let mut object = serde_json::Map::new();
            object.insert("name".to_string(), entry.name.clone().into());
            for (key, value) in [
                ("displayName", &entry.display_name),
                ("description", &entry.description),
                ("version", &entry.version),
                ("category", &entry.category),
                ("homepage", &entry.homepage),
            ] {
                if let Some(value) = value {
                    object.insert(key.to_string(), value.clone().into());
                }
            }
            if let Some(author) = &entry.author {
                object.insert("author".to_string(), serde_json::json!({ "name": author }));
            }
            if !entry.keywords.is_empty() {
                object.insert("keywords".to_string(), entry.keywords.clone().into());
            }
            serde_json::Value::Object(object).to_string()
        }
    };
    let path = dir.join(CLAUDE_MANIFEST);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    std::fs::write(&path, text).map_err(|err| format!("{}: {err}", path.display()))
}

fn marketplace_updates(
    registry: &Registry,
    name: &str,
    catalog: &Marketplace,
    root: &Path,
) -> Vec<String> {
    registry
        .installed()
        .into_iter()
        .filter(|id| id.marketplace == name)
        .filter_map(|id| {
            let key = id.key();
            let installed = registry.plugins.get(&key)?;
            let entry = catalog.plugins.iter().find(|entry| entry.name == id.name)?;
            update_available(installed, entry, root).then_some(key)
        })
        .collect()
}

/// Does the catalog `entry` (of the marketplace at `root`) offer a newer copy
/// of the plugin `installed`? Each kind of source by what it can tell: a
/// plugin kept in the marketplace by its files (a version bump among them),
/// one pinned to a commit by the commit, one fetched from a repository of
/// its own by the entry's version against the one it offered at install —
/// never against the manifest's, which may say another version (the
/// manifest wins, Claude Code's rule) and would read as an update forever.
/// One loaded in place is what the marketplace has: never.
#[must_use]
pub fn update_available(
    installed: &InstalledRecord,
    entry: &MarketplaceEntry,
    root: &Path,
) -> bool {
    if installed.root.is_some() {
        return false;
    }
    match &entry.source {
        PluginSource::Local { path } => match (&installed.digest, tree_digest(&root.join(path))) {
            (Some(have), Ok(now)) => *have != now,
            _ => false,
        },
        PluginSource::Git { sha: Some(sha), .. } => installed
            .revision
            .as_deref()
            .is_some_and(|revision| !revision.starts_with(sha.as_str())),
        PluginSource::Git { sha: None, .. } => {
            let had = installed.offered.as_ref().or(installed.version.as_ref());
            matches!((had, &entry.version), (Some(had), Some(offered)) if had != offered)
        }
        PluginSource::Unsupported { .. } => false,
    }
}
