//! A minimal `.env` reader/writer for persisting provider API keys
//! (docs/llm/llm.md and docs/providers/logout.md).
//!
//! The `/login` onboarding flow collects an API key and saves it here so it
//! survives across runs; the boundary (`main.rs`) loads the file at startup and
//! consults it during key resolution (a real process env var still wins). This
//! parser is pure. Sign-in, sign-out and background refreshes share one
//! atomic file writer.
//! Every write holds a lock file beside the store across its read, its merge
//! and its rename, so two sessions sharing a config home never bring back a
//! value the other one replaced.
//!
//! The grammar is the common `.env` subset: `KEY=VALUE` lines, `#` comments,
//! blank lines, an optional `export ` prefix, and optional surrounding quotes
//! (double-quoted values honour `\"`/`\\`/`\n`/`\t` escapes; single-quoted are
//! verbatim). [`upsert`](EnvFile::upsert) rewrites one key **in place**, leaving
//! every other line — comments and all — untouched, so hand-edited files
//! round-trip.

/// The names [`EnvFile::remove`] took out of each store in this process
/// (docs/providers/logout.md). The sign-in may go on rotating in memory,
/// through a shell that still exports it, the shared key or a refresh
/// still in flight. Written back first, a rotation would recreate the
/// copy the user removed.
fn removed_names() -> &'static std::sync::Mutex<Vec<(std::path::PathBuf, String)>> {
    static REMOVED: std::sync::Mutex<Vec<(std::path::PathBuf, String)>> =
        std::sync::Mutex::new(Vec::new());
    &REMOVED
}

/// Remember each name once, so repeated sign-outs cannot grow the list.
fn note_removed(path: &std::path::Path, keys: &[&str]) {
    if let Ok(mut names) = removed_names().lock() {
        for key in keys {
            if !lists(&names, path, key) {
                names.push((path.to_path_buf(), (*key).to_owned()));
            }
        }
    }
}

fn was_removed(path: &std::path::Path, name: &str) -> bool {
    removed_names()
        .lock()
        .is_ok_and(|names| lists(&names, path, name))
}

fn lists(names: &[(std::path::PathBuf, String)], path: &std::path::Path, name: &str) -> bool {
    names
        .iter()
        .any(|(store, key)| store == path && key == name)
}

/// A parsed `.env` file: the `KEY=VALUE` pairs, in file order. Comments and
/// blank lines are dropped from the in-memory view (they're only preserved by
/// the text-level [`upsert`](EnvFile::upsert)).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvFile {
    entries: Vec<(String, String)>,
}

impl EnvFile {
    /// Update a persisted provider credential, returning the new file text.
    /// Read, merge and replacement are serialized across every process using
    /// the store — a lock file of its own beside it — so a sign-in and the
    /// refreshes of every session sharing a config home preserve each
    /// other's values. A private temporary file is synced before atomically
    /// replacing the store — the file a symlinked store names, so the link
    /// survives.
    ///
    /// # Errors
    /// Returns file-system errors without replacing an unreadable store or
    /// truncating the existing file when writing its replacement fails.
    pub fn update(path: &std::path::Path, key: &str, value: &str) -> std::io::Result<String> {
        // Unconditional: the predicate accepts every current value, so the
        // conditional core always writes.
        Self::update_if(path, key, value, |_| true).map(Option::unwrap_or_default)
    }

    /// [`update`](Self::update), but only when `replaces` accepts what the
    /// store holds for `key` right now — its parsed value, or `None` for a
    /// key (or a store) that does not exist yet. The check and the write are
    /// one read-modify-write, serialized across processes as `update`'s is,
    /// so a value another writer lands between the two — in this process or
    /// another — cannot be lost. Returns the new file text, or `None` when
    /// the current value was kept.
    ///
    /// # Errors
    /// As [`update`](Self::update).
    pub fn update_if(
        path: &std::path::Path,
        key: &str,
        value: &str,
        replaces: impl FnOnce(Option<&str>) -> bool,
    ) -> std::io::Result<Option<String>> {
        Self::edit(path, |text, store| {
            replaces(store.get(key)).then(|| Self::upsert(text, key, value))
        })
    }

    /// Remove all definitions of `keys` together. A confirmation covers the
    /// snapshot the user saw. A newer sign-in or rotation cancels it, while
    /// edits to unrelated lines survive byte for byte. Returns `None` if
    /// nothing was saved or the selected entries changed. For the rest of
    /// the process, no first rotation is written to one of `keys` here, nor
    /// from a shell that exports one, so the removed copy stays removed.
    ///
    /// # Errors
    /// As [`update`](Self::update), or `WouldBlock` if another writer
    /// holds the store. A user can retry a removal, unlike a rotation.
    pub fn remove(&self, path: &std::path::Path, keys: &[&str]) -> std::io::Result<Option<Self>> {
        // The interactive path never waits behind a refresh or proceeds
        // without the file lock. The lock covers other threads here too.
        let _store = lock_store(path, std::time::Duration::ZERO).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "couldn't lock the credential file — retry /logout",
            )
        })?;
        let updated = Self::edit_locked(path, |text, store| {
            let selected = |(name, _): &&(String, String)| keys.contains(&name.as_str());
            if !keys.iter().any(|key| self.has(key))
                || !self
                    .entries
                    .iter()
                    .filter(selected)
                    .eq(store.entries.iter().filter(selected))
            {
                return None;
            }
            Some(
                text.split_inclusive('\n')
                    .filter(|line| {
                        !split_key_value(line).is_some_and(|(name, _)| keys.contains(&name))
                    })
                    .collect(),
            )
        })?;
        if updated.is_some() {
            // Still under the lock, so no rotation lands in between.
            note_removed(path, keys);
        }
        Ok(updated.map(|text| Self::parse(&text)))
    }

    /// A missing token can mean either an exported credential or a logout.
    /// Only write the first rotation if the chain can still be resolved,
    /// and never to a name `/logout` removed here. Check the legacy ChatGPT
    /// name under the same lock as the write.
    pub(super) fn rotate(
        path: &std::path::Path,
        key: &str,
        value: &str,
        accepts: impl Fn(&str) -> bool,
        exported: impl Fn(&str) -> Option<String>,
    ) -> bool {
        Self::edit(path, |text, store| {
            // A shell copy whose saved one `/logout` removed keeps the
            // session signed in, but writing its rotation would undo that.
            let shell = |name: &str| {
                exported(name)
                    .filter(|v| !v.is_empty())
                    .filter(|_| !was_removed(path, name))
            };
            let source = |name: &str| {
                shell(name).or_else(|| store.get(name).filter(|v| !v.is_empty()).map(str::to_owned))
            };
            // A first write to a name `/logout` removed here would recreate
            // the removed sign-in, whatever its source.
            let first = || {
                if was_removed(path, key) {
                    return None;
                }
                shell(key)
                    .or_else(|| super::chatgpt::legacy_key_env(key).and_then(source))
                    .or_else(|| source("ALTER_ZERO_API_KEY"))
            };
            // A newer saved sign-in always wins over an exported old chain.
            let held = store
                .get(key)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .or_else(first);
            held.as_deref()
                .is_some_and(accepts)
                .then(|| Self::upsert(text, key, value))
        })
        .is_ok_and(|written| written.is_some())
    }

    fn edit(
        path: &std::path::Path,
        change: impl FnOnce(&str, &Self) -> Option<String>,
    ) -> std::io::Result<Option<String>> {
        static UPDATES: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _update = UPDATES.lock().unwrap_or_else(|error| error.into_inner());
        // Another process's write replaces the whole file, so it has to land
        // either before this read or after this rename. Without the lock —
        // the wait ran out, or no lock file could be made — the write goes
        // on, as before there was one: dropping it would lose a rotated
        // refresh token outright.
        let _store = lock_store(path, STORE_WRITE_WAIT);
        Self::edit_locked(path, change)
    }

    fn edit_locked(
        path: &std::path::Path,
        change: impl FnOnce(&str, &Self) -> Option<String>,
    ) -> std::io::Result<Option<String>> {
        use std::io::ErrorKind;
        let current = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };
        let Some(updated) = change(&current, &Self::parse(&current)) else {
            return Ok(None);
        };
        persist_private(path, &updated)?;
        Ok(Some(updated))
    }

    /// Parse `.env` text into its key/value pairs. Malformed lines (no `=`, an
    /// invalid key) are skipped rather than erroring — a partial file still
    /// yields whatever keys it can.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let entries = text
            .lines()
            .filter_map(|line| split_key_value(line).map(|(k, v)| (k.to_string(), unquote(v))))
            .collect();
        Self { entries }
    }

    /// The value for `key`, or `None` when it isn't set. The **first** definition
    /// wins (matching [`upsert`](Self::upsert), which rewrites the first
    /// occurrence), so a duplicated key reads consistently.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Is `key` present with a non-empty value?
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some_and(|v| !v.is_empty())
    }

    /// Rewrite `text` so `key` maps to `value`, returning the new file contents.
    /// If `key` already has a line it is replaced **in place** (its position,
    /// and every other line, preserved); otherwise a `KEY=VALUE` line is
    /// appended. The result always ends with a newline. A value needing it
    /// (whitespace, `#`, quotes, empty) is double-quoted and escaped; a plain
    /// API key is written bare.
    #[must_use]
    pub fn upsert(text: &str, key: &str, value: &str) -> String {
        let serialized = if needs_quote(value) {
            quote(value)
        } else {
            value.to_string()
        };
        let new_line = format!("{key}={serialized}");

        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        let mut replaced = false;
        for line in &mut lines {
            if split_key_value(line).map(|(k, _)| k) == Some(key) {
                // An exported line stays exported — the rewrite preserves the
                // file's shape, like the untouched comments around it.
                let exported = line.trim_start().starts_with("export ");
                *line = if exported {
                    format!("export {new_line}")
                } else {
                    new_line.clone()
                };
                replaced = true;
                break;
            }
        }
        if !replaced {
            lines.push(new_line);
        }

        let mut out = lines.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        out
    }
}

/// Split one line into `(key, raw_value)` when it is a `KEY=…` assignment (with
/// an optional `export ` prefix), else `None` for comments, blanks, and lines
/// whose key isn't a valid env-var name. `raw_value` is the unparsed remainder
/// after the first `=` (still quoted / whitespace-padded).
fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let trimmed = trimmed.strip_prefix("export ").unwrap_or(trimmed);
    let (key, value) = trimmed.split_once('=')?;
    let key = key.trim();
    if is_valid_key(key) {
        Some((key, value))
    } else {
        None
    }
}

/// A valid env-var name: a leading letter or `_`, then letters/digits/`_`.
fn is_valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Strip matching surrounding quotes from a raw value (trimming outer
/// whitespace first). Double-quoted values honour `\"`/`\\`/`\n`/`\t`; single
/// quotes are verbatim; unquoted values are returned trimmed.
fn unquote(raw: &str) -> String {
    let v = raw.trim();
    let bytes = v.as_bytes();
    if bytes.len() >= 2 {
        let (first, last) = (bytes[0], bytes[bytes.len() - 1]);
        if first == b'"' && last == b'"' {
            return unescape_double(&v[1..v.len() - 1]);
        }
        if first == b'\'' && last == b'\'' {
            return v[1..v.len() - 1].to_string();
        }
    }
    v.to_string()
}

/// Unescape the inside of a double-quoted value (`\"`, `\\`, `\n`, `\t`, `\r`;
/// an unknown escape keeps its backslash).
fn unescape_double(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Does `value` need to be quoted to survive a round-trip? (empty, or holding
/// whitespace / `#` / a quote character). Ordinary API keys don't.
fn needs_quote(value: &str) -> bool {
    value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || c == '#' || c == '"' || c == '\'')
}

/// Wrap `value` in double quotes, escaping backslashes, double quotes, and the
/// control characters [`unescape_double`] reads back (`\n`/`\t`/`\r`) — a
/// literal newline inside the quotes would tear the file into two
/// unparseable lines.
fn quote(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}

/// Read the secrets file (`docs/slash-commands/secrets.md`): the store, a missing file
/// being an empty one.
///
/// # Errors
/// A message naming the file, when it cannot be read or will not parse — a
/// guard file is loud, never silently empty.
pub fn load_secrets_file(path: &std::path::Path) -> Result<crate::secrets::SecretStore, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("Couldn't read {}: {error}", path.display())),
    };
    crate::secrets::parse_secrets_file(&text)
        .map_err(|error| format!("{} won't parse: {error}", path.display()))
}

/// Change the secrets file (`docs/slash-commands/secrets.md`) as one read-modify-write
/// under a process-wide lock — two sessions never drop each other's
/// secrets — written owner-only through a synced temporary file and a
/// rename, the `.env` store's write. A file that will not parse is
/// **refused, never overwritten**; `change` refusing (a taken name) writes
/// nothing. Returns the new store and what `change` returned.
///
/// # Errors
/// The message for the refusal: the file's own error, `change`'s, or the
/// write's.
pub fn update_secrets_file<R>(
    path: &std::path::Path,
    change: impl FnOnce(&mut crate::secrets::SecretStore) -> Result<R, String>,
) -> Result<(crate::secrets::SecretStore, R), String> {
    static UPDATES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _update = UPDATES.lock().unwrap_or_else(|error| error.into_inner());
    let mut store = load_secrets_file(path)
        .map_err(|error| format!("{error} — fix or move it, then try again"))?;
    let result = change(&mut store)?;
    persist_private(path, &crate::secrets::format_secrets_file(&store))
        .map_err(|error| format!("Couldn't write {}: {error}", path.display()))?;
    Ok((store, result))
}

/// How often a write or a refresh waiting on a lock beside the store asks
/// again.
const LOCK_POLL: std::time::Duration = std::time::Duration::from_millis(25);

/// How long a write of the store waits for another process's write of it
/// ([`EnvFile::update_if`]): a write takes milliseconds, so only a session
/// stopped in the middle of one holds the lock this long.
const STORE_WRITE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// An advisory keystore lock released when this guard is dropped.
#[derive(Debug)]
pub struct StoreLock(std::fs::File);

impl Drop for StoreLock {
    fn drop(&mut self) {
        // A concurrent fork can duplicate the descriptor until exec. Closing
        // our copy alone would leave the flock held until the child closes its.
        let _ = self.0.unlock();
    }
}

/// Take the lock on one credential of the store at `path` — the variable
/// `key` names — across every process using the store: an advisory lock on
/// a file of its own beside the store (the store is replaced by a rename on
/// every write, so a lock on the store itself would not outlive one), held
/// until the returned guard is dropped. A sign-in whose refresh token is
/// single-use takes it around reading the stored token, the refresh, and
/// writing back what the token rotated into, so a second session waits for
/// the first and then reads that instead of presenting the token the first
/// one spent (`docs/providers/xai.md`).
///
/// Waits at most `wait`, since a session stopped with Ctrl+Z while holding
/// it must not wedge every other one. `None` — the wait ran out, or the lock
/// file could not be made — means going on without it, as before there was
/// one.
#[must_use]
pub fn lock_credential(
    path: &std::path::Path,
    key: &str,
    wait: std::time::Duration,
) -> Option<StoreLock> {
    lock_beside(path, &format!("{key}.lock"), wait)
}

/// Take the lock on the store at `path` itself — what every write of it
/// holds across its read, its merge and its replacement, in every process
/// ([`EnvFile::update_if`]). A lock of its own beside the per-credential
/// ones, so a write never waits behind a refresh that is out.
fn lock_store(path: &std::path::Path, wait: std::time::Duration) -> Option<StoreLock> {
    lock_beside(path, "lock", wait)
}

/// An advisory lock on `{store}.{suffix}` beside the store at `path`, as
/// [`lock_credential`] describes.
fn lock_beside(
    path: &std::path::Path,
    suffix: &str,
    wait: std::time::Duration,
) -> Option<StoreLock> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let name = path.file_name()?.to_string_lossy();
    std::fs::create_dir_all(parent).ok()?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(parent.join(format!("{name}.{suffix}")))
        .ok()?;
    let until = std::time::Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Some(StoreLock(file)),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                std::thread::sleep(
                    LOCK_POLL.min(until.saturating_duration_since(std::time::Instant::now())),
                );
            }
            Err(_) => return None,
        }
    }
}

/// Replace the file at `path` with `text`, owner-only: a synced temporary
/// file beside it, renamed over it — never a truncate-and-write, so a
/// failure leaves the old file whole. Written *through* a link: a store
/// symlinked in from a dotfiles checkout keeps living there — the rename
/// replaces the file the link names, never the link. A file that does not
/// exist yet is created where it is named.
fn persist_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::{ErrorKind, Write};

    let target = match std::fs::canonicalize(path) {
        Ok(target) => target,
        Err(error) if error.kind() == ErrorKind::NotFound => path.to_path_buf(),
        Err(error) => return Err(error),
    };
    let path = target.as_path();
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(parent)?;
    // NamedTempFile creates with 0600 on Unix, before any secret bytes
    // are written. Replacement also tightens an older store's mode.
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(text.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    #[cfg(unix)]
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===== the secrets file (docs/slash-commands/secrets.md) =====

    fn add(name: &str, value: &str) -> crate::secrets::SecretDraft {
        crate::secrets::SecretDraft {
            original: None,
            name: name.into(),
            value: Some(crate::secrets::SecretValue::new(value)),
            context: String::new(),
        }
    }

    #[test]
    fn a_missing_secrets_file_is_an_empty_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = load_secrets_file(&dir.path().join("secrets.json")).unwrap();
        assert!(store.is_empty());
    }

    #[test]
    fn secrets_are_written_owner_only_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("secrets.json");
        let (store, name) = update_secrets_file(&path, |store| {
            store
                .apply(&add("TOKEN", "sk-live-1234"))
                .map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(name, "TOKEN");
        assert_eq!(store.names(), ["TOKEN"]);
        let (store, ()) = update_secrets_file(&path, |store| {
            store
                .apply(&add("PW", "hunter22"))
                .map(drop)
                .map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(
            store.names(),
            ["TOKEN", "PW"],
            "the second write kept the first"
        );
        assert_eq!(load_secrets_file(&path).unwrap(), store);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn an_unparseable_secrets_file_is_refused_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.json");
        std::fs::write(&path, "{ hand-edited, broken").unwrap();
        let error = load_secrets_file(&path).unwrap_err();
        assert!(error.contains("secrets.json"), "{error}");
        let refused = update_secrets_file(&path, |store| {
            store
                .apply(&add("TOKEN", "sk-live-1234"))
                .map(drop)
                .map_err(|e| e.to_string())
        })
        .unwrap_err();
        assert!(refused.contains("secrets.json"), "{refused}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{ hand-edited, broken",
            "the user's file survives"
        );
    }

    #[test]
    fn a_refused_change_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.json");
        let refused = update_secrets_file::<()>(&path, |_| Err("taken".to_string())).unwrap_err();
        assert_eq!(refused, "taken");
        assert!(!path.exists());
    }

    #[test]
    fn auth_cache_regression_updates_do_not_replace_an_unreadable_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        let existing = [0xff, 0xfe, 0xfd];
        std::fs::write(&path, existing).unwrap();
        assert!(EnvFile::update(&path, "TOKEN", "new").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), existing);
    }

    #[test]
    fn auth_cache_regression_parallel_credential_updates_preserve_every_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        std::fs::write(&path, "# existing comment\nUNCHANGED=keep\n").unwrap();
        let barrier = std::sync::Barrier::new(32);
        std::thread::scope(|scope| {
            for index in 0..32 {
                let path = &path;
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    let key = format!("PROVIDER_{index}");
                    for revision in 0..8 {
                        EnvFile::update(path, &key, &format!("revision-{revision}")).unwrap();
                    }
                });
            }
        });
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# existing comment\n"));
        let parsed = EnvFile::parse(&text);
        assert_eq!(parsed.get("UNCHANGED"), Some("keep"));
        for index in 0..32 {
            assert_eq!(parsed.get(&format!("PROVIDER_{index}")), Some("revision-7"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn auth_cache_regression_updated_credentials_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        std::fs::write(&path, "TOKEN=old\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let updated = EnvFile::update(&path, "TOKEN", "new").unwrap();
        assert_eq!(updated, "TOKEN=new\n");
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[cfg(unix)]
    #[test]
    fn auth_cache_regression_updates_write_through_a_symlinked_store() {
        // A store kept in a dotfiles checkout and symlinked into the config
        // home: the update lands in the file the link names, and the link
        // survives — replacing it with a plain file would quietly detach
        // the store from the checkout, which is exactly what the old
        // in-place write never did.
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("secrets").join("alter-zero.env");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "OTHER=keep\n").unwrap();
        let link = dir.path().join(".env");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let updated = EnvFile::update(&link, "TOKEN", "new").unwrap();
        assert_eq!(updated, "OTHER=keep\nTOKEN=new\n");
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "the link is still a link"
        );
        let text = std::fs::read_to_string(&target).unwrap();
        assert_eq!(
            text, updated,
            "the update landed in the file the link names"
        );
        assert!(
            std::fs::read_dir(dir.path())
                .unwrap()
                .all(|entry| entry.unwrap().file_name() != "alter-zero.env"),
            "nothing was written beside the link"
        );
    }

    #[test]
    fn auth_cache_regression_a_conditional_update_keeps_a_value_it_does_not_recognise() {
        // A rotation written back from a backend thread must not overwrite a
        // token a sign-in stored meanwhile: the write goes ahead only when the
        // predicate accepts what the store holds now — the parsed value, or
        // `None` for a key (or a store) that does not exist yet.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        std::fs::write(&path, "TOKEN='newer sign-in'\nOTHER=keep\n").unwrap();
        let kept = EnvFile::update_if(&path, "TOKEN", "rotated", |current| {
            current.is_none_or(|c| c == "old")
        })
        .unwrap();
        assert_eq!(kept, None, "a value outside the chain is kept");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "TOKEN='newer sign-in'\nOTHER=keep\n",
            "nothing was written"
        );
        let written = EnvFile::update_if(&path, "TOKEN", "rotated", |current| {
            current == Some("newer sign-in")
        })
        .unwrap();
        assert_eq!(
            written.as_deref(),
            Some("TOKEN=rotated\nOTHER=keep\n"),
            "the predicate sees the parsed value and a match replaces it in place"
        );
        let written =
            EnvFile::update_if(&path, "FRESH", "value", |current| current.is_none()).unwrap();
        assert_eq!(
            written.as_deref(),
            Some("TOKEN=rotated\nOTHER=keep\nFRESH=value\n"),
            "an absent key reads as None"
        );
        let missing = dir.path().join("missing").join(".env");
        let written =
            EnvFile::update_if(&missing, "TOKEN", "first", |current| current.is_none()).unwrap();
        assert_eq!(
            written.as_deref(),
            Some("TOKEN=first\n"),
            "so does a missing store"
        );
        assert_eq!(std::fs::read_to_string(&missing).unwrap(), "TOKEN=first\n");
    }

    #[test]
    fn parses_simple_pairs() {
        let env = EnvFile::parse("OPENROUTER_API_KEY=sk-abc123\nFOO=bar\n");
        assert_eq!(env.get("OPENROUTER_API_KEY"), Some("sk-abc123"));
        assert_eq!(env.get("FOO"), Some("bar"));
    }

    #[test]
    fn ignores_comments_and_blank_lines() {
        let env = EnvFile::parse("# a comment\n\n   \nKEY=value\n# trailing\n");
        assert_eq!(env.get("KEY"), Some("value"));
        // The comment lines produced no entries.
        assert!(env.get("# a comment").is_none());
    }

    #[test]
    fn strips_an_export_prefix() {
        let env = EnvFile::parse("export SAMBANOVA_API_KEY=xyz\n");
        assert_eq!(env.get("SAMBANOVA_API_KEY"), Some("xyz"));
    }

    #[test]
    fn strips_surrounding_double_quotes_and_unescapes() {
        let env = EnvFile::parse("KEY=\"a \\\"quoted\\\" val\"\n");
        assert_eq!(env.get("KEY"), Some("a \"quoted\" val"));
    }

    #[test]
    fn single_quotes_are_verbatim() {
        let env = EnvFile::parse("KEY='no \\n escape'\n");
        assert_eq!(env.get("KEY"), Some("no \\n escape"));
    }

    #[test]
    fn a_value_with_an_equals_sign_keeps_everything_after_the_first() {
        // Base64-ish keys can end with '='.
        let env = EnvFile::parse("KEY=abc==\n");
        assert_eq!(env.get("KEY"), Some("abc=="));
    }

    #[test]
    fn invalid_keys_are_skipped() {
        let env = EnvFile::parse("1BAD=x\nno-equals-here\nGOOD=y\n");
        assert_eq!(env.get("GOOD"), Some("y"));
        assert!(env.get("1BAD").is_none());
    }

    #[test]
    fn has_reports_non_empty() {
        let env = EnvFile::parse("SET=v\nEMPTY=\n");
        assert!(env.has("SET"));
        assert!(!env.has("EMPTY"));
        assert!(!env.has("MISSING"));
    }

    #[test]
    fn get_uses_the_first_occurrence() {
        let env = EnvFile::parse("K=first\nK=second\n");
        assert_eq!(env.get("K"), Some("first"));
    }

    #[test]
    fn upsert_appends_a_new_key_with_a_trailing_newline() {
        let out = EnvFile::upsert("EXISTING=1\n", "OPENROUTER_API_KEY", "sk-new");
        assert_eq!(out, "EXISTING=1\nOPENROUTER_API_KEY=sk-new\n");
    }

    #[test]
    fn upsert_into_empty_text_writes_one_line() {
        let out = EnvFile::upsert("", "K", "v");
        assert_eq!(out, "K=v\n");
    }

    #[test]
    fn upsert_replaces_a_key_in_place_preserving_other_lines() {
        let original = "# header comment\nA=1\nOPENROUTER_API_KEY=old\nB=2\n";
        let out = EnvFile::upsert(original, "OPENROUTER_API_KEY", "new");
        assert_eq!(out, "# header comment\nA=1\nOPENROUTER_API_KEY=new\nB=2\n");
    }

    #[test]
    fn upsert_preserves_blank_lines_and_comments_on_append() {
        let original = "A=1\n\n# note\n";
        let out = EnvFile::upsert(original, "B", "2");
        assert_eq!(out, "A=1\n\n# note\nB=2\n");
    }

    #[test]
    fn upsert_quotes_a_value_that_needs_it() {
        let out = EnvFile::upsert("", "K", "has space");
        assert_eq!(out, "K=\"has space\"\n");
    }

    #[test]
    fn upsert_is_idempotent_and_round_trips_through_parse() {
        let out = EnvFile::upsert("", "OPENROUTER_API_KEY", "sk-round-trip");
        let reparsed = EnvFile::parse(&out);
        assert_eq!(reparsed.get("OPENROUTER_API_KEY"), Some("sk-round-trip"));
        // A second upsert of the same value is a no-op on the file.
        let again = EnvFile::upsert(&out, "OPENROUTER_API_KEY", "sk-round-trip");
        assert_eq!(again, out);
    }

    #[test]
    fn upsert_recognises_an_exported_key_line() {
        // The existing exported line is replaced in place — keeping its
        // `export ` prefix, like every other preserved detail of the file.
        let out = EnvFile::upsert("export K=old\n", "K", "new");
        assert_eq!(out, "export K=new\n");
    }

    #[test]
    fn upsert_of_a_value_with_newlines_round_trips() {
        // quote() must escape control characters — a literal newline inside
        // the quotes tears the file into two unparseable lines.
        let out = EnvFile::upsert("", "K", "a\nb\tc\r");
        assert_eq!(out.lines().count(), 1, "one line, not a torn file: {out:?}");
        let env = EnvFile::parse(&out);
        assert_eq!(env.get("K"), Some("a\nb\tc\r"));
    }

    #[test]
    fn a_write_waits_for_another_process_s_write_of_the_store() {
        // Another process writing the store replaces the whole file, so a
        // write that read the file before that one landed would bring the
        // other's old values back — a rotated refresh token, a sign-in. The
        // other process is a thread here, its lock on a file description of
        // its own and its rewrite done by hand, as another process does it.
        use std::sync::Barrier;
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        std::fs::write(&path, "A_TOKEN=a0\nB_TOKEN=b0\n").unwrap();
        let locked = Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let held = lock_store(&path, Duration::ZERO).expect("the lock is free");
                let text = std::fs::read_to_string(&path).unwrap();
                locked.wait();
                std::thread::sleep(Duration::from_millis(300));
                std::fs::write(&path, EnvFile::upsert(&text, "B_TOKEN", "b1")).unwrap();
                drop(held);
            });
            locked.wait();
            EnvFile::update(&path, "A_TOKEN", "a1").unwrap();
        });
        let store = EnvFile::parse(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(store.get("A_TOKEN"), Some("a1"), "this write was undone");
        assert_eq!(
            store.get("B_TOKEN"),
            Some("b1"),
            "the other write was undone"
        );
    }

    #[test]
    fn a_credential_lock_is_held_until_dropped_and_a_waiter_gives_up() {
        // Another session's lock is a second open file description, which
        // `flock` keeps apart even within one process — so one test process
        // can play both sessions.
        use std::time::{Duration, Instant};

        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("not-made-yet").join(".env");
        let held = lock_credential(&store, "SOME_TOKEN", Duration::ZERO).expect("free");
        // A child forked by another thread can hold a copy until it execs.
        // Duplicate the descriptor to keep that window open deterministically.
        let inherited = held.0.try_clone().unwrap();
        let asked = Instant::now();
        assert!(lock_credential(&store, "SOME_TOKEN", Duration::from_millis(200)).is_none());
        assert!(
            asked.elapsed() >= Duration::from_millis(200),
            "gave up before its wait was out: {:?}",
            asked.elapsed()
        );
        // Another credential's lock is its own.
        assert!(lock_credential(&store, "OTHER_TOKEN", Duration::ZERO).is_some());
        drop(held);
        assert!(
            lock_credential(&store, "SOME_TOKEN", Duration::ZERO).is_some(),
            "the lock outlived its owner while a duplicate descriptor was still open"
        );
        drop(inherited);
        // Nothing was written into the store itself.
        assert!(!store.exists());
    }

    #[test]
    fn a_first_rotation_needs_an_exported_token_or_an_existing_chain() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fresh/.env");
        let rotate = |exported: &str| {
            EnvFile::rotate(
                &path,
                "TOKEN",
                "rotated",
                |held| held == "original",
                |key| (key == "TOKEN").then(|| exported.to_string()),
            )
        };
        assert!(!rotate("another-account"));
        assert!(!path.exists());
        assert!(rotate("original"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "TOKEN=rotated\n");
        std::fs::write(&path, "OTHER=keep\n").unwrap();
        assert!(rotate("original"));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "OTHER=keep\nTOKEN=rotated\n"
        );
        std::fs::write(&path, "TOKEN=newer\n").unwrap();
        assert!(!rotate("original"));

        // A legacy ChatGPT sign-in still migrates on its first refresh.
        use crate::llm::chatgpt::{LEGACY_REFRESH_ENV_VAR, REFRESH_ENV_VAR};
        std::fs::write(&path, format!("{LEGACY_REFRESH_ENV_VAR}=old\n")).unwrap();
        assert!(EnvFile::rotate(
            &path,
            REFRESH_ENV_VAR,
            "migrated",
            |held| held == "old",
            |_| None
        ));
    }

    #[test]
    fn a_removed_copy_is_not_saved_again_from_the_shell() {
        // `/logout` removed the saved copy of a sign-in the shell still
        // exports. The session keeps rotating it in memory, but a first
        // write from the shell would put the removed copy back
        // (docs/providers/logout.md).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        std::fs::write(&path, "TOKEN=saved\n").unwrap();
        let rotate = |value: &str, source: &str| {
            EnvFile::rotate(
                &path,
                "TOKEN",
                value,
                |held| held == source,
                |key| (key == "TOKEN").then(|| "shell".to_string()),
            )
        };
        let snapshot = EnvFile::parse("TOKEN=saved\n");
        assert!(snapshot.remove(&path, &["TOKEN"]).unwrap().is_some());
        assert!(!rotate("rotated", "shell"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        // A sign-in saved afterwards still keeps its rotations.
        std::fs::write(&path, "TOKEN=newer\n").unwrap();
        assert!(rotate("newest", "newer"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "TOKEN=newest\n");
        // A name is remembered once, however often it is removed.
        let snapshot = EnvFile::parse("TOKEN=newest\n");
        assert!(snapshot.remove(&path, &["TOKEN"]).unwrap().is_some());
        let remembered = removed_names()
            .lock()
            .unwrap()
            .iter()
            .filter(|(store, _)| *store == path)
            .count();
        assert_eq!(remembered, 1);
    }

    #[test]
    fn a_removed_key_is_not_written_first_from_the_shared_key() {
        // A sign-in that began as the shared key saved its first rotation
        // under the provider's own name. Once `/logout` removed that name,
        // a refresh still in flight must not write it back from the shared
        // key (docs/providers/logout.md).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        let before = "ALTER_ZERO_API_KEY=original\nTOKEN=rotated\n";
        std::fs::write(&path, before).unwrap();
        let rotate = |value: &str, source: &str| {
            EnvFile::rotate(&path, "TOKEN", value, |held| held == source, |_| None)
        };
        let snapshot = EnvFile::parse(before);
        assert!(snapshot.remove(&path, &["TOKEN"]).unwrap().is_some());
        assert!(!rotate("late", "original"));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "ALTER_ZERO_API_KEY=original\n"
        );
        // A sign-in saved afterwards still keeps its rotations.
        std::fs::write(&path, "ALTER_ZERO_API_KEY=original\nTOKEN=newer\n").unwrap();
        assert!(rotate("newest", "newer"));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "ALTER_ZERO_API_KEY=original\nTOKEN=newest\n"
        );
    }

    #[test]
    fn logout_refuses_a_busy_store_instead_of_writing_without_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        std::fs::write(&path, "TOKEN=keep\n").unwrap();
        let _other = lock_store(&path, std::time::Duration::ZERO).unwrap();
        let snapshot = EnvFile::parse("TOKEN=keep\n");
        assert!(snapshot.remove(&path, &["TOKEN"]).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "TOKEN=keep\n");
    }

    #[test]
    fn logout_removes_all_spellings_and_keeps_unrelated_edits_verbatim() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        let before =
            "# TOKEN=comment\r\n export TOKEN = 'one'\r\n\r\nTOKEN=two\nOLD=prior\nTOKEN_2=keep";
        let snapshot = EnvFile::parse(before);
        std::fs::write(&path, format!("OTHER=new\n{before}")).unwrap();
        let updated = snapshot.remove(&path, &["TOKEN", "OLD"]).unwrap().unwrap();
        let expected = "OTHER=new\n# TOKEN=comment\r\n\r\nTOKEN_2=keep";
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(updated, EnvFile::parse(expected));
        assert!(snapshot.remove(&path, &["TOKEN"]).unwrap().is_none());
    }

    #[test]
    fn logout_refuses_a_replaced_sign_in_or_an_unreadable_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        let snapshot = EnvFile::parse("TOKEN=one\n");
        assert!(snapshot.remove(&path, &["TOKEN"]).unwrap().is_none());
        assert!(!path.exists());
        for changed in [
            "TOKEN=two\n",
            "TOKEN=one\nOLD=added\n",
            "TOKEN=one\nTOKEN=added\n",
        ] {
            std::fs::write(&path, changed).unwrap();
            assert!(snapshot.remove(&path, &["TOKEN", "OLD"]).unwrap().is_none());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), changed);
        }
        std::fs::write(&path, [0xff]).unwrap();
        assert!(snapshot.remove(&path, &["TOKEN"]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), [0xff]);
    }
}
