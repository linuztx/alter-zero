//! Persisting the composer's input history across sessions — codex's
//! `history.jsonl`, sized down to this loop (`docs/input/history-persistence.md`).
//!
//! The ↑/↓ recall and the Ctrl+R search read `App::input_history`, which this
//! store seeds at startup ([`InputHistoryStore::load`], read on a thread of
//! its own so the first frame does not wait on it —
//! `docs/performance/startup.md`) and grows once per loop iteration
//! ([`InputHistoryStore::append`]) — so history spans past runs without the
//! pure core ever knowing there is a file.
//!
//! Three bounds keep it honest, since this file outlives every session:
//! entries are capped at [`HISTORY_MAX_ENTRIES`] (recall and search are
//! O(entries)), the file is compacted only once it passes the
//! [`HISTORY_COMPACT_AT`] hard cap, and a single entry over
//! [`HISTORY_MAX_ENTRY_BYTES`] is never written at all — an expanded
//! large paste would otherwise bloat the file without moving the entry count.
//!
//! The JSONL format is the pure `history` module's. Reads are lossy on
//! purpose: a torn append must cost one line, not the whole history. Writes
//! are owner-only (`0o600`) and best-effort — persistence never kills the TUI.

use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use alter_zero::history;

use super::config::config_home;
use super::host::{session_id, unix_secs};

/// Entries kept in memory (and the file's target after compaction). Recall and
/// Ctrl+R search are O(entries), so this bounds their cost no matter how big
/// the file grew — a shell-style HISTSIZE. See `docs/input/history-persistence.md`.
const HISTORY_MAX_ENTRIES: usize = 10_000;

/// Compact the file only once it exceeds this many entries (hard cap), trimming
/// back to [`HISTORY_MAX_ENTRIES`] (soft cap) — codex's hard-/soft-cap idea, so
/// we don't rewrite on every startup while hovering at the cap.
const HISTORY_COMPACT_AT: usize = HISTORY_MAX_ENTRIES + HISTORY_MAX_ENTRIES / 4;

/// Don't persist an input longer than this many bytes. A large paste is
/// **expanded** in the composer (`take_input` splices the payload back), so its
/// full text would otherwise be written — and the entry-*count* cap alone
/// wouldn't bound the file's byte size. A giant blob isn't a useful
/// reverse-search target anyway; it still recalls **this** session (it lives in
/// `InputHistory::entries`), it just isn't written to disk. codex bounds its
/// file by `max_bytes` for the same reason. See `docs/input/history-persistence.md`.
const HISTORY_MAX_ENTRY_BYTES: usize = 100 * 1024;

/// The compaction rewrite's buffer: a few writes for a whole file at the cap
/// (~1.5 MB), and below the allocator's mmap threshold, so it comes from the
/// heap and goes back to it.
const HISTORY_WRITE_BUFFER: usize = 64 * 1024;

/// Persists the composer's input history across sessions (codex's
/// `history.jsonl`, sized down to this loop — see `docs/input/history-persistence.md`).
///
/// The pure format lives in [`history`]; this owns the impurities: the path
/// from the environment, the clock for `ts`, and the file reads/appends/
/// compaction. Best-effort — every failure is swallowed (persistence must never
/// kill the TUI, like [`SessionRecorder`] and `save_settings`).
pub(crate) struct InputHistoryStore {
    /// The history file (`ALTER_ZERO_HISTORY_FILE`, else
    /// `{config_home}/history.jsonl` — beside `config.json`/`.env`, which
    /// `ALTER_ZERO_CONFIG_DIR` already redirects). `None` disables persistence
    /// (no HOME and no override).
    path: Option<PathBuf>,
    /// This process's id, stamped into each record's `session_id` field. The
    /// app never reads it back — it only labels who wrote the line.
    session_id: String,
}

impl InputHistoryStore {
    pub(crate) fn new() -> Self {
        let path = std::env::var_os("ALTER_ZERO_HISTORY_FILE")
            .map(PathBuf::from)
            .or_else(|| config_home().map(|dir| dir.join("history.jsonl")));
        Self {
            path,
            session_id: session_id(),
        }
    }

    /// Load the persisted entries (oldest first), capped to the last
    /// [`HISTORY_MAX_ENTRIES`]. When the file has grown past the hard cap,
    /// rewrite it down to the soft cap first (best-effort). A missing or
    /// unreadable file yields no entries — a first run just starts empty.
    pub(crate) fn load(&self) -> Vec<String> {
        let Some(path) = &self.path else {
            return Vec::new();
        };
        // A line at a time, keeping only the newest entries: reading the file
        // whole and parsing every entry before dropping all but the newest
        // put a file-sized buffer and a copy of every entry on the heap
        // before the first frame (docs/performance/memory.md). Each line is lossy-decoded
        // (not `read_to_string`): a torn/interleaved append can leave invalid
        // UTF-8 in the file, and `read_to_string` would error on it and
        // discard the WHOLE history. Lossy decoding turns only the bad bytes
        // into U+FFFD, so the parse skips just that one line (and the
        // compaction below can then repair the file). This mirrors the shell
        // reader's lossy decode. See `docs/input/history-persistence.md`.
        let Ok(file) = std::fs::File::open(path) else {
            return Vec::new();
        };
        let Ok(tail) =
            history::read_history_tail(std::io::BufReader::new(file), HISTORY_MAX_ENTRIES)
        else {
            return Vec::new();
        };
        if tail.total > HISTORY_COMPACT_AT {
            self.compact(path, &tail.texts);
        }
        tail.texts
    }

    /// [`load`](Self::load) on a thread of its own, so the first frame does
    /// not wait on it (`docs/performance/startup.md`): a long-time user's
    /// file, at the cap, takes milliseconds to read. [`HistoryLoad::wait`]
    /// gives the entries; where no thread can be started, the load runs here.
    pub(crate) fn load_in_background(&self) -> HistoryLoad {
        let store = Self {
            path: self.path.clone(),
            session_id: self.session_id.clone(),
        };
        std::thread::Builder::new()
            .name("history-load".into())
            .spawn(move || store.load())
            .map_or_else(|_| HistoryLoad::Done(self.load()), HistoryLoad::Running)
    }

    /// Append newly-recorded inputs as JSONL lines in a **single** `O_APPEND`
    /// `write_all` (atomic up to `PIPE_BUF`, so concurrent instances don't
    /// interleave), materializing the parent dir + a `0o600` file on the first
    /// write. Failures are dropped.
    pub(crate) fn append(&self, texts: &[String]) {
        if texts.is_empty() {
            return;
        }
        let Some(path) = &self.path else {
            return;
        };
        let ts = unix_secs();
        let mut buf = String::new();
        for text in texts {
            // Skip a giant (expanded large-paste) input — bounds the file's
            // bytes, which the entry-count cap can't. It still recalls this
            // session from `entries`.
            if text.len() > HISTORY_MAX_ENTRY_BYTES {
                continue;
            }
            buf.push_str(&history::history_line(&self.session_id, ts, text));
            buf.push('\n');
        }
        if buf.is_empty() {
            return; // every entry was skipped — nothing to write, don't touch the fs
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = append_history_bytes(path, buf.as_bytes());
    }

    /// Rewrite the file to just `texts` (the compaction tail), re-stamped with
    /// this session (the `ts`/`session_id` fields are unused by the app — only
    /// `text` is read back) — a line at a time through a buffer, never built
    /// whole first. Best-effort: a failure leaves the oversized file in place,
    /// to be retried next startup.
    fn compact(&self, path: &Path, texts: &[String]) {
        let ts = unix_secs();
        let _ = write_history_file(path, |out| {
            for text in texts {
                history::write_history_line(out, &self.session_id, ts, text)?;
            }
            Ok(())
        });
    }
}

/// The input history on its way in ([`InputHistoryStore::load_in_background`]).
pub(crate) enum HistoryLoad {
    /// Loading on its thread.
    Running(std::thread::JoinHandle<Vec<String>>),
    /// Loaded already: no thread could be started.
    Done(Vec<String>),
}

impl HistoryLoad {
    /// The entries, oldest first, waiting for whatever is left of the read.
    /// A read that panicked is no history, as an unreadable file is.
    pub(crate) fn wait(self) -> Vec<String> {
        match self {
            Self::Running(thread) => thread.join().unwrap_or_default(),
            Self::Done(entries) => entries,
        }
    }
}

/// Append `bytes` to the history file in one `O_APPEND` write, creating a
/// `0o600` file (the input may hold whatever the user typed — codex writes
/// `history.jsonl` owner-only too).
fn append_history_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)
}

/// Replace the history file, owner-only (`0o600` on unix) — the compaction
/// rewrite — with `write` filling it through a [`HISTORY_WRITE_BUFFER`]-byte
/// buffer, so the new contents are never built in memory first. They go to
/// a file beside it, created owner-only, and are renamed over it once whole:
/// emptying the history first and streaming into it would leave it cut off
/// for as long as the write takes, and for good if the process were killed
/// meanwhile. A failed write leaves the history as it was and nothing
/// beside it.
fn write_history_file(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<std::fs::File>) -> io::Result<()>,
) -> io::Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let beside = path.with_file_name(format!(".{name}.rewrite"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options.open(&beside).and_then(|file| {
        // A file left beside by an earlier run keeps the mode it was made
        // with, which `mode()` sets only at creation.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        let mut out = BufWriter::with_capacity(HISTORY_WRITE_BUFFER, file);
        write(&mut out)?;
        out.flush()?;
        std::fs::rename(&beside, path)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A compaction that fails part way leaves the history as it was: the
    /// new file is written beside it and takes its place only once whole,
    /// owner-only like the file it replaces, with nothing left beside it.
    #[test]
    fn a_compaction_that_fails_part_way_leaves_the_history_as_it_was() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("history.jsonl");
        std::fs::write(&path, "old\n").expect("write");
        let failed = write_history_file(&path, |out| {
            out.write_all(b"new\n")?;
            out.flush()?;
            Err(io::Error::other("the disk filled up"))
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "old\n");
        assert_eq!(std::fs::read_dir(dir.path()).expect("list").count(), 1);

        write_history_file(&path, |out| out.write_all(b"new\n")).expect("rewrites");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "new\n");
        assert_eq!(std::fs::read_dir(dir.path()).expect("list").count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("stat").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    /// The history read on its thread is the one `load` reads, compaction
    /// and all: the newest entries, oldest first, with the file trimmed to
    /// them by the time they are handed over (docs/performance/startup.md).
    #[test]
    fn a_history_read_on_its_thread_is_the_one_load_reads() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("history.jsonl");
        let mut body = String::new();
        for n in 0..=HISTORY_COMPACT_AT {
            body.push_str(&history::history_line("earlier", 1, &format!("entry {n}")));
            body.push('\n');
        }
        std::fs::write(&path, body).expect("write");
        let store = InputHistoryStore {
            path: Some(path.clone()),
            session_id: "this".to_string(),
        };

        let entries = store.load_in_background().wait();

        let oldest = HISTORY_COMPACT_AT + 1 - HISTORY_MAX_ENTRIES;
        assert_eq!(entries.len(), HISTORY_MAX_ENTRIES);
        assert_eq!(entries[0], format!("entry {oldest}"));
        assert_eq!(
            entries[HISTORY_MAX_ENTRIES - 1],
            format!("entry {HISTORY_COMPACT_AT}")
        );
        let file = std::fs::read_to_string(&path).expect("read");
        assert_eq!(history::parse_history(&file), entries, "compacted already");

        let nowhere = InputHistoryStore {
            path: None,
            session_id: "this".to_string(),
        };
        assert!(nowhere.load_in_background().wait().is_empty());
    }
}
