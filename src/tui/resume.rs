//! Finding recorded sessions on disk: the `/resume` picker's listing, the
//! names its rows go by (each file's thread title, read from its tail:
//! `docs/screen/thread-title.md`), its archiving and restoring, the reads
//! behind its expanded row and its transcript preview, and the
//! `--resume {id}` / `--continue` lookups (`docs/sessions/resume.md`,
//! `docs/cli/cli.md`) — and `/archive`'s move of the conversation being
//! recorded (`docs/sessions/archive.md`).
//!
//! The sessions root is a dated tree of rollout files
//! (`{root}/YYYY/MM/DD/rollout-*.jsonl`), and the only hard problem here is
//! **cost**: a listing must stay cheap however many sessions have piled up.
//! So the scan is layered — a readdir-only walk newest-first
//! ([`RESUME_WALK_CAP`] paths), an mtime sort, then head reads of only the
//! newest [`RESUME_SCAN_CAP`] candidates, each bounded by
//! [`RESUME_HEAD_LINES`]/[`RESUME_HEAD_BYTES`], and — while titles show — a
//! read of each listed one's last `session::TITLE_REACH` bytes for its name,
//! through the file its head scan opened, into one buffer the listing
//! reuses ([`title_in_tail`]). Nothing reads a whole file: that happens
//! once, when a session is actually chosen.
//!
//! Eligibility is codex's — a session lists only if its head yields both a
//! meta line and a first user message to preview, so a conversation that was
//! never typed into never shows up.
//!
//! The format and the picker's own display logic are pure and live in the
//! library's `session` module; this is the filesystem half. The handlers
//! that swap the conversation live here too: a pick, the open-elsewhere
//! notice's keys (`docs/sessions/session-lock.md`), and `/fork`'s
//! (`docs/sessions/fork.md`).
//! The agent command center shares the listing and locked moves, but reads
//! the inventory on a worker (`docs/agents/agent-center.md`).

use std::path::{Path, PathBuf};

use std::io::{Read, Seek, SeekFrom};

use alter_zero::app::{
    CHECKPOINT_RESTORED_NOTICE, FORKED_NOTICE, HistoryItem, ResumeDensity, ResumeExcerpt,
    ResumePreviewState, ResumeRepo, STILL_OPEN_ELSEWHERE_NOTICE, ToastKind, View,
};
use alter_zero::checkpoint;
use alter_zero::session::{self, Rollout, SessionSummary};
use alter_zero::stream::CancelToken;
use alter_zero::ui::{self, SessionTranscript, SessionTranscriptJob};

use super::session_lock::{self, OpenElsewhere, SessionLock};
use super::{Session, config};

/// How many candidate paths the `/resume` walk will collect before stopping —
/// codex's `MAX_SCAN_FILES` runaway bound (readdir only; cheap).
pub(crate) const RESUME_WALK_CAP: usize = 10_000;

/// How many of the newest-modified candidates get their heads read per
/// `/resume` open — the expensive per-file work (codex pages at 25 with the
/// same 10k scan bound; ours loads one capped page).
pub(crate) const RESUME_SCAN_CAP: usize = 200;

/// How many lines of a rollout file's head the scan reads while hunting for
/// the meta line + first-user-message preview — codex's 10-line head extended
/// by a 200-line user-message hunt.
pub(crate) const RESUME_HEAD_LINES: usize = 210;

/// A byte ceiling on the head read so a pathological no-newline file stays
/// bounded — generous, so a large pasted first message (expanded back to its
/// full text on send) still yields its preview. A line cut at the ceiling
/// fails to parse and is skipped — safe by construction.
pub(crate) const RESUME_HEAD_BYTES: u64 = 2 * 1024 * 1024;

/// How many of a session's newest message lines the expanded `/resume` row
/// asks for — about what it has room to show.
pub(crate) const RESUME_EXCERPT_LINES: usize = 6;

/// How much of a rollout's end the expanded row reads for them: a long
/// session's newest messages without the whole file. A tail that holds no
/// message text, one vast tool output, shows none.
pub(crate) const RESUME_TAIL_BYTES: u64 = 1024 * 1024;

/// A worker's answer tagged with the open picker that requested it.
pub(super) enum SessionRead {
    Excerpt(u64, PathBuf, ResumeExcerpt),
    Inventory(u64, Vec<SessionSummary>),
    #[cfg(unix)]
    Offers(u64, Vec<(PathBuf, String)>),
    #[cfg(unix)]
    Attachment(Box<super::attachment::Delivery>),
    Opened(
        (u64, u64),
        String,
        Result<Option<super::chats::Focus>, String>,
    ),
    /// No snapshot or destination crosses this wait; retry the current
    /// local open only if it still exists.
    StoreReady(u64, Result<(), String>),
    Follow(Box<super::follow::Update>),
}

/// A worker's answer for the transcript preview: the picker it was asked
/// for (its round), the session file, the width it rendered at, and what
/// came of it.
pub(crate) type PreviewResult = (u64, PathBuf, u16, PreviewRender);

/// What came of a transcript preview's read.
pub(crate) enum PreviewRender {
    /// The transcript — `None` when the file could not be read.
    Done(Option<SessionTranscript>),
    /// Stopped before the end, because nobody wanted it any more.
    Stopped,
}

/// The read the previews' one worker is out on: for which picker (its
/// round), which session at which width, and the token that stops it.
pub(crate) struct PreviewRead {
    round: u64,
    path: PathBuf,
    width: u16,
    cancel: CancelToken,
}

impl PreviewRead {
    /// Whether this read is still the one wanted: the open picker's (its
    /// `round`), and the read its preview wants (`wish`,
    /// [`PreviewPage::wanted`]).
    fn wanted(&self, round: u64, wish: Option<&(PathBuf, u16)>) -> bool {
        self.round == round
            && wish.is_some_and(|(path, width)| *path == self.path && *width == self.width)
    }
}

/// What the boundary holds for the picker's transcript preview: the rows the
/// app pages but never keeps, from Ctrl+T until the preview closes
/// (`docs/sessions/resume.md`).
pub(crate) struct PreviewPage {
    /// The session file asked for.
    path: PathBuf,
    /// The width last asked for: the transcript's own, or the one a worker
    /// is rendering it at since a resize.
    asked: u16,
    /// The transcript, once a worker has rendered one; an older width's
    /// shows until the new one comes.
    page: Option<SessionTranscript>,
}

impl PreviewPage {
    /// The read this preview still needs — its session at the width last
    /// asked — while it holds no transcript at that width and its file was
    /// not found `unreadable` (one is not read again).
    fn wanted(&self, unreadable: bool) -> Option<(PathBuf, u16)> {
        let held = self
            .page
            .as_ref()
            .is_some_and(|page| page.width() == self.asked);
        (!held && !unreadable).then(|| (self.path.clone(), self.asked))
    }

    /// The transcript held, if a worker has rendered one.
    pub(crate) fn page(&self) -> Option<&SessionTranscript> {
        self.page.as_ref()
    }
}

/// The folder under the sessions root that Ctrl+A in the `/resume` picker
/// puts sessions away in: not numeric, so neither the listing's date walk
/// nor the CLI id finder looks inside (`docs/sessions/resume.md`).
pub(crate) const RESUME_ARCHIVED_DIR: &str = "archived";

/// Scan the sessions root for resumable rollout files, newest-modified first
/// (codex's Updated sort): walk the `YYYY/MM/DD` date dirs newest-first,
/// head-read each `rollout-*.jsonl` for its meta line and first-user-message
/// preview — files without both never list (codex's eligibility) — and stop
/// considering files past [`RESUME_SCAN_CAP`]. `exclude` is the recorder's
/// active file; `titles` says whether each listed one is named by its thread
/// title. Ages are humanized here and frozen (codex freezes its reference
/// when the picker opens).
pub(crate) fn list_sessions(
    root: Option<&Path>,
    exclude: Option<&Path>,
    titles: Titles,
) -> Vec<SessionSummary> {
    let Some(root) = root else {
        return Vec::new();
    };
    summarize(rollout_candidates(root), exclude, Listing::Dated, titles)
}

/// Unlike `/resume`, the live list is searched again on each stream event.
/// Bound every preview as it is collected, not after accumulating the whole
/// scan's worth of potentially multi-megabyte pastes.
fn center_inventory(
    root: Option<&Path>,
    exclude: Option<&Path>,
    active: &str,
    titles: Titles,
) -> Vec<SessionSummary> {
    let Some(root) = root else { return Vec::new() };
    summarize(
        rollout_candidates(root),
        exclude,
        Listing::Center(active),
        titles,
    )
}

/// The sessions put away in the root's [`RESUME_ARCHIVED_DIR`], read the way
/// [`list_sessions`] reads the dated folders, under the same caps, and
/// marked archived — the `/resume` picker's `Archived` list.
pub(crate) fn list_archived(
    root: Option<&Path>,
    exclude: Option<&Path>,
    titles: Titles,
) -> Vec<SessionSummary> {
    let Some(root) = root else {
        return Vec::new();
    };
    let mut files = rollout_files_in(&root.join(RESUME_ARCHIVED_DIR));
    files.truncate(RESUME_WALK_CAP);
    summarize(files, exclude, Listing::Archived, titles)
}

enum Listing<'a> {
    Dated,
    Archived,
    Center(&'a str),
}

/// Whether a listing names each session it lists by the thread title its
/// file's tail records (`docs/screen/thread-title.md`): only one whose rows
/// show it, while the **Thread title** row is on, reads the tails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Titles {
    /// Read each listed file's tail for its title ([`title_in_tail`]).
    Read,
    /// Leave every title `None`: no row shows one, so no tail is read.
    Skip,
}

impl Titles {
    /// [`Titles::Read`] while the **Thread title** row is `on`, which is
    /// when the picker's rows go by titles.
    pub(crate) const fn shown(on: bool) -> Self {
        if on { Self::Read } else { Self::Skip }
    }
}

/// The listing's per-file work over candidate `files`, less `exclude`:
/// newest-modified first, the newest [`RESUME_SCAN_CAP`] head-read for a
/// meta line and a preview, each one summarized for the requested listing
/// — and, as `titles` says, named by the title its tail records, read
/// through the file the head scan opened into one buffer the whole listing
/// reuses ([`title_in_tail`]).
fn summarize(
    files: Vec<PathBuf>,
    exclude: Option<&Path>,
    listing: Listing<'_>,
    titles: Titles,
) -> Vec<SessionSummary> {
    // Order by mtime (newest-modified first — a resumed old session floats
    // back to the top, codex's Updated sort) BEFORE capping the expensive
    // head reads, so the cap can't cut a recently-touched old file.
    let mut stamped: Vec<(std::time::SystemTime, PathBuf)> = files
        .into_iter()
        .filter(|path| exclude.is_none_or(|active| active != path))
        .map(|path| {
            let modified = std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (modified, path)
        })
        .collect();
    stamped.sort_by(|a, b| b.0.cmp(&a.0));
    stamped.truncate(RESUME_SCAN_CAP);

    let now = std::time::SystemTime::now();
    let mut sessions = Vec::new();
    // One buffer for every file's tail, at most a tail long.
    let mut tail = Vec::new();
    for (modified, path) in stamped {
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        // Eligibility (codex's): a parseable meta line AND a user message to
        // preview, both within the head window — scanned a line at a time,
        // parsing only the records that can answer and stopping once both
        // have (docs/sessions/resume.md), where the whole head used to be read and
        // parsed into history for each of the files.
        let Some((meta, mut preview)) = session::scan_head(
            std::io::BufReader::new(&file),
            RESUME_HEAD_LINES,
            RESUME_HEAD_BYTES,
        ) else {
            continue;
        };
        if let Listing::Center(active) = listing {
            if meta.id == active {
                continue;
            }
            preview.truncate(preview.floor_char_boundary(4096));
            preview.shrink_to_fit();
        }
        let title = match titles {
            Titles::Read => title_in_tail(&file, &mut tail),
            Titles::Skip => None,
        };
        let updated_secs = now.duration_since(modified).map_or(0, |age| age.as_secs());
        // The Created sort key comes from the meta line's session-start
        // stamp; a foreign/unparseable stamp falls back to the mtime so the
        // row still sorts sanely under either key.
        let created_secs = chrono::DateTime::parse_from_rfc3339(&meta.timestamp)
            .ok()
            .map_or(updated_secs, |created| {
                let age = chrono::Utc::now() - created.with_timezone(&chrono::Utc);
                u64::try_from(age.num_seconds()).unwrap_or(0)
            });
        let (branch, repo) = meta.git.map_or((None, None), |git| (git.branch, git.repo));
        sessions.push(SessionSummary {
            path,
            updated_secs,
            created_secs,
            cwd: meta.cwd,
            preview,
            title,
            id: meta.id,
            branch,
            repo,
            archived: matches!(listing, Listing::Archived),
        });
    }
    sessions
}

/// Candidate rollout paths under `root`, newest-first by the date layout
/// (year desc / month desc / day desc / filename desc — the name embeds the
/// stamp), so the [`RESUME_WALK_CAP`] runaway bound keeps the newest files if
/// it ever bites. Readdir only — no file contents are touched. Shared by the
/// `/resume` listing and the CLI id finder (`docs/cli/cli.md`).
fn rollout_candidates(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    'walk: for year in numeric_dirs_desc(root) {
        for month in numeric_dirs_desc(&year) {
            for day in numeric_dirs_desc(&month) {
                files.extend(rollout_files_in(&day));
                if files.len() >= RESUME_WALK_CAP {
                    files.truncate(RESUME_WALK_CAP);
                    break 'walk;
                }
            }
        }
    }
    files
}

/// The `rollout-*.jsonl` files directly in `dir`, newest name (so newest
/// stamp) first; none for a folder that can't be read. Readdir only.
fn rollout_files_in(dir: &Path) -> Vec<PathBuf> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| {
                            name.starts_with("rollout-") && name.ends_with(".jsonl")
                        })
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names.reverse();
    names
}

/// Put the session at `path` away in the root's [`RESUME_ARCHIVED_DIR`]
/// (`docs/sessions/resume.md`): its new path, or why it stayed. A file not
/// named like a session stays: [`restore_session`] goes by the date in the
/// name, so it could not come back.
pub(crate) fn archive_session(root: &Path, path: &Path) -> Result<PathBuf, String> {
    restorable(path)?;
    move_session(path, &root.join(RESUME_ARCHIVED_DIR), "archive")
}

/// `/archive`'s move (`docs/sessions/archive.md`): put the conversation this
/// process records away in the root's [`RESUME_ARCHIVED_DIR`], as
/// [`archive_session`] puts a listed one away — but under the lock the
/// recorder already holds, which taking again from this process would
/// refuse. Its new path, or why it stayed. A file already in the archive
/// (opened with `--resume` and its path) is where the move would put it.
pub(crate) fn archive_held_session(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let archive = root.join(RESUME_ARCHIVED_DIR);
    if path.parent().is_some_and(|dir| same_dir(dir, &archive)) {
        return Ok(path.to_path_buf());
    }
    restorable(path)?;
    rename_into(path, &archive, "archive")
}

/// Whether two paths name one folder, however each is spelled: compared
/// resolved where both resolve, as written otherwise.
fn same_dir(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Whether the entry at `path` sits in a folder under the sessions `root`,
/// however either is spelled: the entry's folder and the root compared
/// resolved where both resolve, as written otherwise. The entry itself is
/// not resolved, since a link there leads out.
pub(crate) fn in_sessions_root(root: &Path, path: &Path) -> bool {
    let Some(dir) = path.parent() else {
        return false;
    };
    match (std::fs::canonicalize(dir), std::fs::canonicalize(root)) {
        (Ok(dir), Ok(root)) => dir.starts_with(root),
        _ => dir.starts_with(root),
    }
}

/// A file may be archived only if [`restore_session`] could put it back:
/// restoring goes by the date in its name.
fn restorable(path: &Path) -> Result<(), String> {
    let dated = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(session::rollout_day_dir)
        .is_some();
    if dated {
        Ok(())
    } else {
        Err(format!(
            "Can't archive: {} isn't named like a session, so it couldn't be restored",
            path.display()
        ))
    }
}

/// Put the archived session at `path` back in the dated folder its name says
/// the recorder filed it in ([`session::rollout_day_dir`]): its new path, or
/// why it stayed.
pub(crate) fn restore_session(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let day = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(session::rollout_day_dir)
        .ok_or_else(|| {
            format!(
                "Can't restore: {} isn't named like a session",
                path.display()
            )
        })?;
    move_session(path, &root.join(day), "restore")
}

/// Move the session at `path` into `dir`, keeping its name — for `verb`,
/// which a refusal names. Refused while another alter-zero has it open,
/// whose recorder would go on writing where the file no longer is: its lock
/// is taken for the move, so none can open it meanwhile. Never over a file
/// already there. A rename, so the file keeps its mtime: it sorts where it
/// did.
fn move_session(path: &Path, dir: &Path, verb: &str) -> Result<PathBuf, String> {
    let _lock = session_lock::acquire(path).map_err(|OpenElsewhere| {
        format!("Can't {verb}: this conversation is open in another app")
    })?;
    rename_into(path, dir, verb)
}

/// [`move_session`]'s move, its lock held by the caller: `path` into `dir`
/// under its own name, never over a file already there, and never a
/// relative link, whose target would then be read from `dir`.
fn rename_into(path: &Path, dir: &Path, verb: &str) -> Result<PathBuf, String> {
    let name = path
        .file_name()
        .ok_or_else(|| format!("Can't {verb}: {} isn't a file", path.display()))?;
    if std::fs::read_link(path).is_ok_and(|target| target.is_relative()) {
        return Err(format!(
            "Can't {verb}: {} is a relative link, which the move would break",
            path.display()
        ));
    }
    let to = dir.join(name);
    if to.symlink_metadata().is_ok() {
        return Err(format!("Can't {verb}: {} is already there", to.display()));
    }
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::rename(path, &to))
        .map_err(|err| format!("Can't {verb}: {err}"))?;
    Ok(to)
}

/// Resolve `--resume {id}` to a rollout path (`docs/cli/cli.md`), or say why
/// not — [`resolve_cli`] prints it and exits 1. Accepts, in
/// order: an existing **path** (the sessions dir is plain files), an exact
/// rollout **filename**, an exact **id** (the filename segment
/// [`session::rollout_file_id`] extracts — the exit hint prints it), then a
/// **unique id prefix**; several prefix matches are ambiguous, an error
/// rather than a guess.
pub(crate) fn find_session_by_id(root: Option<&Path>, id: &str) -> Result<PathBuf, String> {
    let as_path = Path::new(id);
    if as_path.is_file() {
        return Ok(as_path.to_path_buf());
    }
    let Some(root) = root else {
        return Err("No sessions directory (set HOME or ALTER_ZERO_SESSIONS_DIR)".to_string());
    };
    let mut exact = Vec::new();
    let mut prefixed = Vec::new();
    for path in rollout_candidates(root) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name == id {
            exact.push(path);
            continue;
        }
        let Some(file_id) = session::rollout_file_id(name) else {
            continue;
        };
        if file_id == id {
            exact.push(path);
        } else if file_id.starts_with(id) {
            prefixed.push(path);
        }
    }
    let mut matches = if exact.is_empty() { prefixed } else { exact };
    match matches.len() {
        1 => Ok(matches.remove(0)),
        0 => Err(format!(
            "No session found for id: {id}\nPick one interactively with: {} --resume",
            super::startup::bin_name(),
        )),
        n => Err(format!("Ambiguous session id: {id} matches {n} sessions")),
    }
}

/// The sessions root: `ALTER_ZERO_SESSIONS_DIR`, else `{config_home}/sessions`
/// — `~/.alter-zero/sessions` by default, and *inside* a moved
/// `ALTER_ZERO_CONFIG_DIR`, the way the checkpoints root resolves
/// (`config::checkpoints_root`); `None` disables recording (no HOME and no
/// override). Shared by the [`SessionRecorder`] and the CLI resolution in
/// `main` (`docs/cli/cli.md`). It used to fall back to `$HOME` regardless of the
/// config home, so every session the smoke suite recorded behind its throwaway
/// config dir landed in the developer's own `/resume` picker.
pub(crate) fn sessions_root() -> Option<PathBuf> {
    sessions_root_from(
        alter_zero::env_paths::var("ALTER_ZERO_SESSIONS_DIR"),
        super::config::config_home(),
    )
}

/// The pure half of [`sessions_root`]: the override wins, else the config
/// home's `sessions/`, else nothing.
fn sessions_root_from(
    override_dir: Option<PathBuf>,
    config_home: Option<PathBuf>,
) -> Option<PathBuf> {
    override_dir.or_else(|| config_home.map(|home| home.join("sessions")))
}

/// The numerically-named subdirectories of `dir`, sorted descending — the
/// `YYYY`/`MM`/`DD` walk visits newest first (codex's listing walk).
fn numeric_dirs_desc(dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| {
                    let number: u32 = entry.file_name().to_str()?.parse().ok()?;
                    entry
                        .file_type()
                        .ok()?
                        .is_dir()
                        .then(|| (number, entry.path()))
                })
                .collect()
        })
        .unwrap_or_default();
    dirs.sort_by(|a, b| b.0.cmp(&a.0));
    dirs.into_iter().map(|(_, path)| path).collect()
}

// ===== the loop's `/resume` + backtrack arms =====

/// What a resume found to say once the screen is repainted: whether the
/// working tree went back to the conversation's final checkpoint, and why
/// its model could not be restored.
struct Resumed {
    restored: bool,
    failure: Option<String>,
}

/// The checkout a picker opened in `cwd` belongs to, for its `Repo` filter
/// (`docs/sessions/resume.md`): the repository in the form the recorder
/// writes into each session's meta line, and the checkout's top in the form
/// it writes the cwd — so both compare as recorded. `None` outside one.
pub(crate) fn picker_repo(cwd: &Path) -> Option<ResumeRepo> {
    super::git_info::checkout(cwd).map(|checkout| ResumeRepo {
        repo: checkout.repo.display().to_string(),
        root: checkout.root.display().to_string(),
    })
}

/// The newest message lines of the rollout at `path`, from its last
/// [`RESUME_TAIL_BYTES`] — the expanded `/resume` row's read, run on a
/// worker (`docs/sessions/resume.md`).
pub(crate) fn read_excerpt(path: &Path) -> ResumeExcerpt {
    read_excerpt_within(path, RESUME_TAIL_BYTES)
}

/// [`read_excerpt`] within the last `tail` bytes. The read starts a byte
/// earlier, so a window that begins right at a line keeps it: the skip of
/// the fragment it starts in ends at that byte's newline. Bounded to what
/// the file held when it was opened, however much is appended meanwhile.
fn read_excerpt_within(path: &Path, tail: u64) -> ResumeExcerpt {
    let read = || -> std::io::Result<Vec<session::ExcerptLine>> {
        let mut file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        let start = len.saturating_sub(tail.saturating_add(1));
        file.seek(SeekFrom::Start(start))?;
        let reader = std::io::BufReader::new(file.take(len - start));
        session::recent_lines(reader, start > 0, RESUME_EXCERPT_LINES)
    };
    read().map_or(ResumeExcerpt::Unreadable, ResumeExcerpt::Read)
}

/// The thread title of the rollout open as `file`, from its last
/// `session::TITLE_REACH` bytes, where the recorder keeps the newest one
/// (`docs/screen/thread-title.md`): what the `/resume` picker lists a
/// titled session under. The tail is read into `buf`, one buffer a whole
/// listing reuses, and starts a byte earlier, so a title line starting
/// right at the reach is kept: the skip of the fragment it starts in ends
/// at that byte's newline ([`read_excerpt_within`]'s). `None` for a file
/// never named, one whose newest title lies further back — written before
/// the recorder kept it in reach — or one that cannot be read.
fn title_in_tail(mut file: &std::fs::File, buf: &mut Vec<u8>) -> Option<String> {
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(session::TITLE_REACH + 1);
    file.seek(SeekFrom::Start(start)).ok()?;
    buf.clear();
    file.take(len - start).read_to_end(buf).ok()?;
    session::newest_title(buf, start > 0)
}

/// [`title_in_tail`] of the rollout at `path`, for a reader with no listing
/// around it — the worktree browser's one conversation per checkout.
pub(crate) fn read_title(path: &Path) -> Option<String> {
    title_in_tail(&std::fs::File::open(path).ok()?, &mut Vec::new())
}

/// The whole conversation of the rollout at `path`, rendered by `job` — the
/// transcript preview's read, run on a worker (`docs/sessions/resume.md`).
/// A picture whose file is gone since reserves no rows
/// (`docs/rendering/images.md`). `Done(None)` for a file [`read_rollout`]
/// cannot read; `Stopped` once `cancel` says nobody wants it any more,
/// checked before the read and between the items it renders.
fn read_transcript(path: &Path, job: &SessionTranscriptJob, cancel: &CancelToken) -> PreviewRender {
    if cancel.is_cancelled() {
        return PreviewRender::Stopped;
    }
    let Some(rollout) = read_rollout(path) else {
        return PreviewRender::Done(None);
    };
    super::view::recheck_pictures(&rollout.items);
    job.render_until(&rollout.items, cancel)
        .map_or(PreviewRender::Stopped, |page| {
            PreviewRender::Done(Some(page))
        })
}

/// Read + parse the rollout at `path` in one pass, a line at a time
/// (docs/performance/memory.md): `None` for a file that cannot be read, is
/// not UTF-8, or is not a session file.
fn read_rollout(path: &Path) -> Option<Rollout> {
    std::fs::File::open(path)
        .ok()
        .and_then(|file| session::parse_rollout(std::io::BufReader::new(file)).ok())
        .flatten()
}

impl Session<'_> {
    /// Paint live rows immediately, even if the session store is slow.
    /// The recorder can create the active file while the scan is running:
    /// exclude both its current path and its stable conversation id.
    pub(crate) fn open_agent_center(&mut self) -> std::io::Result<()> {
        self.refresh_center_inventory();
        self.term.enter_overlay()?;
        self.draw_agent_center()
    }

    /// Returning from a shared chat may reveal a new recording after
    /// /clear. Rescan without reopening the page or losing the search.
    pub(super) fn refresh_center_inventory(&mut self) {
        self.resume_round = self.resume_round.wrapping_add(1);
        let round = self.resume_round;
        let root = self.recorder.root().map(Path::to_path_buf);
        let exclude = self
            .recorder
            .active_path()
            .or_else(|| self.recorder.read_only_path())
            .map(Path::to_path_buf);
        let active = self.recorder.conversation_id().to_owned();
        let titles = Titles::shown(self.app.settings().thread_title);
        let tx = self.session_read_tx.clone();
        std::thread::spawn(move || {
            let sessions = center_inventory(root.as_deref(), exclude.as_deref(), &active, titles);
            #[cfg(unix)]
            let offers = super::attachment::offered(&sessions);
            let _ = tx.send(SessionRead::Inventory(round, sessions));
            #[cfg(unix)]
            let _ = tx.send(SessionRead::Offers(round, offers));
        });
    }

    /// `/resume` from an idle composer (`docs/sessions/resume.md`): scan the sessions dir
    /// here at the boundary — excluding the file being written — then swap to the
    /// picker on the alternate screen, painted at once (the Ctrl+O
    /// no-black-flash pattern).
    pub(crate) fn open_resume_picker(&mut self) -> std::io::Result<()> {
        // Each under the name it had on the rule, while the row shows names
        // (docs/screen/thread-title.md). The archived ones wait for the
        // Status control's first turn to them (`list_archived_sessions`).
        let sessions = list_sessions(
            self.recorder.root(),
            self.recorder.active_path(),
            Titles::shown(self.app.settings().thread_title),
        );
        // The picker's cwd seeds its default Cwd filter — the same display
        // formatting the recorder writes into each session's meta line.
        let cwd = self.cwd.display().to_string();
        // The density last chosen for the directory the run started in,
        // which a `/worktree` switch leaves where it was, as it does every
        // per-directory choice (docs/config/per-directory-state.md) — read
        // here, when a picker opens, rather than at every launch.
        let density = config::adopt_look::<ResumeDensity>(
            config::resume_json_path().as_deref(),
            &self.started_in.display().to_string(),
        )
        .unwrap_or_default();
        let repo = picker_repo(&self.cwd);
        self.app.open_resume_picker(sessions, cwd);
        if let Some(picker) = self.app.resume_picker.as_mut() {
            picker.density = density;
            // The checkout the picker opened in, which its Repo filter
            // compares sessions against: read now, a few small reads.
            picker.repo = repo;
            // The scan's clock, which the expanded row dates the ages by.
            picker.now = chrono::Utc::now().timestamp();
        }
        // A new picker: an answer still out for an earlier one is dropped.
        self.resume_round = self.resume_round.wrapping_add(1);
        self.resume_preview = None;
        self.term.enter_overlay()?;
        self.draw_resume_picker()
    }

    /// The picker's Status control turned to Archived for the first time:
    /// list the archive here, as an open lists the dated folders, and hand
    /// it to the picker — whose expanded row may then need a read.
    pub(crate) fn list_archived_sessions(&mut self) {
        let sessions = list_archived(
            self.recorder.root(),
            self.recorder.active_path(),
            Titles::shown(self.app.settings().thread_title),
        );
        // The listing's clock, which its ages count back from.
        let scanned_at = chrono::Utc::now().timestamp();
        if let Some(next) = self.app.set_archived_sessions(sessions, scanned_at) {
            self.load_resume_excerpt(next);
        }
    }

    /// The expanded row needs the latest messages of the session at `path`:
    /// read the rollout's tail on a worker, which answers on the loop's
    /// channel with this picker's round ([`Session::on_session_read`]).
    pub(crate) fn load_resume_excerpt(&self, path: PathBuf) {
        let round = self.resume_round;
        let tx = self.session_read_tx.clone();
        std::thread::spawn(move || {
            let excerpt = read_excerpt(&path);
            let _ = tx.send(SessionRead::Excerpt(round, path, excerpt));
        });
    }

    /// Only the picker that asked may apply the answer. The `/resume`
    /// highlight may have moved on: start its next read if needed.
    pub(super) fn on_session_read(&mut self, read: SessionRead) -> std::io::Result<()> {
        match read {
            #[cfg(unix)]
            SessionRead::Attachment(event) => return self.on_attachment(*event),
            #[cfg(unix)]
            SessionRead::Offers(round, offers)
                if self.app.view == View::AgentCenter && round == self.resume_round =>
            {
                self.watch_offers(offers)
            }
            SessionRead::StoreReady(round, result) => self.on_chat_store_ready(round, result),
            SessionRead::Opened(round, id, result)
                if self.app.view == View::AgentCenter
                    && round == (self.resume_round, self.chat_open_round) =>
            {
                self.on_chat_open(id, result);
            }
            SessionRead::Follow(update) => self.on_follow_update(*update),
            SessionRead::Inventory(round, sessions)
                if self.app.view == View::AgentCenter && round == self.resume_round =>
            {
                self.app.set_center_sessions(sessions);
            }
            SessionRead::Excerpt(round, path, excerpt)
                if self.app.view == View::ResumePicker && round == self.resume_round =>
            {
                if let Some(next) = self.app.set_resume_excerpt(&path, excerpt) {
                    self.load_resume_excerpt(next);
                }
            }
            _ => return Ok(()),
        }
        self.frame.schedule_frame();
        Ok(())
    }

    /// Ctrl+T in the picker: the preview of the session at `path` needs its
    /// whole conversation, rendered at the preview's width on a worker.
    pub(crate) fn load_resume_transcript(&mut self, path: PathBuf) {
        let width = ui::resume_preview_width(self.term.screen().width);
        self.resume_preview = Some(PreviewPage {
            path,
            asked: width,
            page: None,
        });
        self.settle_resume_transcript();
    }

    /// Bring the previews' one worker in line with what the preview wants
    /// ([`PreviewPage::wanted`]). Out on a read nobody wants any more — an
    /// older picker's, a session or a width passed, a preview closed — it is
    /// stopped, and its answer, soon after, settles again. Free, it starts
    /// the wanted read: the rollout read and its transcript rendered, then
    /// answered on the loop's channel with this picker's round
    /// ([`Session::on_resume_preview`]). So a burst of Ctrl+T presses or
    /// resizes holds one conversation's render at a time, and the newest
    /// wish never waits on a passed one to finish. The theme and the link
    /// display are this thread's, taken now.
    fn settle_resume_transcript(&mut self) {
        let unreadable = self
            .app
            .resume_picker
            .as_ref()
            .and_then(|picker| picker.preview.as_ref())
            .is_some_and(|preview| preview.state == ResumePreviewState::Unreadable);
        let wish = self
            .resume_preview
            .as_ref()
            .and_then(|held| held.wanted(unreadable));
        if let Some(out) = &self.preview_read {
            if !out.wanted(self.resume_round, wish.as_ref()) {
                out.cancel.cancel();
            }
            return;
        }
        let Some((path, width)) = wish else {
            return;
        };
        let round = self.resume_round;
        let cancel = CancelToken::new();
        self.preview_read = Some(PreviewRead {
            round,
            path: path.clone(),
            width,
            cancel: cancel.clone(),
        });
        let tx = self.preview_tx.clone();
        let job = SessionTranscriptJob::new(width, self.app.path_display());
        std::thread::spawn(move || {
            // Always an answer, which frees the worker: a read that panicked
            // must not strand every later preview. It reads as unreadable.
            let render = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                read_transcript(&path, &job, &cancel)
            }))
            .unwrap_or(PreviewRender::Done(None));
            let _ = tx.send((round, path, width, render));
        });
    }

    /// The worker answered: a transcript is held, and shown, when it is the
    /// session the open preview asked for at the width last asked — any
    /// other answer (an older picker's, a preview closed or moved on since,
    /// a width a resize has passed, a read stopped) is dropped. Either way
    /// the worker is free, and what the preview wants now starts.
    pub(crate) fn on_resume_preview(&mut self, (round, path, width, render): PreviewResult) {
        self.preview_read = None;
        if let PreviewRender::Done(page) = render
            && round == self.resume_round
            && let Some(held) = self
                .resume_preview
                .as_mut()
                .filter(|held| held.path == path && held.asked == width)
        {
            let state = if page.is_some() {
                ResumePreviewState::Ready
            } else {
                ResumePreviewState::Unreadable
            };
            if self.app.set_resume_preview(&path, state) {
                held.page = page;
            } else {
                self.resume_preview = None;
            }
            self.frame.schedule_frame();
        }
        self.settle_resume_transcript();
    }

    /// Keep the held transcript in step with the picker, at its draw: let it
    /// go once the preview no longer shows its session (Esc went back to the
    /// list), and ask for it again when the screen's width has changed
    /// under it (the old one shows until then).
    pub(crate) fn follow_resume_preview(&mut self) {
        let width = ui::resume_preview_width(self.term.screen().width);
        if let Some(held) = self.resume_preview.as_mut() {
            let shown = self
                .app
                .resume_picker
                .as_ref()
                .and_then(|picker| picker.preview.as_ref())
                .filter(|preview| preview.path == held.path);
            match shown {
                None => self.resume_preview = None,
                Some(preview)
                    if held.asked != width && preview.state != ResumePreviewState::Unreadable =>
                {
                    held.asked = width;
                }
                Some(_) => {}
            }
        }
        self.settle_resume_transcript();
    }

    /// Ctrl+A in the picker: put the session at `path` away, or say in the
    /// picker why it stayed. The frame the key books repaints the picker.
    pub(crate) fn archive_picked_session(&mut self, path: &Path) {
        let Some(root) = self.recorder.root().map(Path::to_path_buf) else {
            return;
        };
        let result = archive_session(&root, path);
        if self.app.view == View::AgentCenter {
            self.app.center_archive_result(path, result.map(|_| ()));
            return;
        }
        match result {
            Ok(to) => self.picked_session_moved(path, to, true),
            Err(why) => self.app.set_resume_picker_error(&why),
        }
    }

    /// Ctrl+A or Enter on an archived session: put it back in its dated
    /// folder, then, for Enter (`resume`), resume it from there; or say in
    /// the picker why it stayed.
    pub(crate) fn unarchive_picked_session(
        &mut self,
        path: &Path,
        resume: bool,
    ) -> std::io::Result<()> {
        let Some(root) = self.recorder.root().map(Path::to_path_buf) else {
            return Ok(());
        };
        match restore_session(&root, path) {
            Ok(to) if resume => return self.resume_session(to),
            Ok(to) => self.picked_session_moved(path, to, false),
            Err(why) => self.app.set_resume_picker_error(&why),
        }
        Ok(())
    }

    /// The picker follows a session it listed to `to`, and the expanded row
    /// reads the one highlighted now if it needs to.
    fn picked_session_moved(&mut self, from: &Path, to: PathBuf, archived: bool) {
        if let Some(next) = self.app.session_moved(from, to, archived) {
            self.load_resume_excerpt(next);
        }
    }

    /// Ctrl+O switched the picker's rows: remember the density as the
    /// directory's the run started in (`Session::started_in`), and the last
    /// chosen anywhere (`config::save_look`).
    pub(crate) fn save_resume_density(&self, density: ResumeDensity) {
        config::save_look(
            config::resume_json_path().as_deref(),
            &self.started_in.display().to_string(),
            density,
        );
    }

    /// Esc/Ctrl+C dismissed the picker: the view is already back on the
    /// conversation — leave the overlay and catch up, the Ctrl+O return.
    pub(crate) fn close_resume_picker(&mut self) -> std::io::Result<()> {
        self.resume_preview = None;
        // A preview read still out is stopped.
        self.settle_resume_transcript();
        // A bare `--resume` boot held its `SessionStart` for the pick; with
        // none made, the fresh conversation it lands in is the one that
        // begins, so its `startup` fires now, in the background
        // (docs/extensions/hooks.md). A no-op when nothing is queued — a picker opened
        // mid-session closes on a conversation that already began.
        self.models.fire_session_start();
        self.term.exit_overlay()?;
        self.overlay_return_repaint()
    }

    /// Enter on a picker row: take the conversation, then read + parse its
    /// rollout here (the I/O). Taken, it swaps in and the file is adopted for
    /// further recording; held by another alter-zero, it swaps in read-only
    /// under the open-elsewhere notice (`docs/sessions/session-lock.md`); a
    /// failed read leaves the current conversation unharmed under a red notice
    /// (codex). Either way the overlay closes and the inline view catches up.
    pub(crate) fn resume_session(&mut self, path: PathBuf) -> std::io::Result<()> {
        // The picker closes either way, its preview with it, and a preview
        // read still out is stopped.
        self.resume_preview = None;
        self.settle_resume_transcript();
        // The lock before the read, so what is read is what this process will
        // extend: read first, and the holder could append and quit in between,
        // leaving a stale read whose next rewrite drops what it wrote.
        let lock = session_lock::acquire(&path);
        let Some(rollout) = read_rollout(&path) else {
            self.app.close_resume_picker();
            self.term.exit_overlay()?;
            self.overlay_return_repaint()?;
            self.commit_error_notice(&format!("Failed to load session: {}", path.display()));
            return Ok(());
        };
        // Both adoption and a read-only open release our previous lock.
        // Withdraw its name first, but only after a successful read.
        #[cfg(unix)]
        {
            self.attachments = Default::default();
        }
        let resumed = match lock {
            Ok(lock) => Some(self.take_conversation(path, rollout, lock)),
            Err(OpenElsewhere) => {
                self.show_read_only(path, rollout.items, rollout.title);
                None
            }
        };
        self.term.exit_overlay()?;
        // A resumed session REPLACES the whole conversation: purge-rebuild
        // (like /clear) so the loaded history fills scrollback — a plain
        // catch-up would leave the old chat above it, and the resumed
        // session's earlier turns were never committed in this run. The
        // loaded pictures — a paste's size, a file gone since the session was
        // recorded — are looked for by this rebuild, which is what lays the
        // history out (`docs/rendering/images.md`). An open agent session view
        // closes: the user picked a conversation, so the main screen is what
        // they land on (the roster keeps its agents). A resize that landed
        // under the picker is consumed by the purge.
        self.overlay_resized = false;
        self.app.close_agent_view();
        self.repaint_conversation()?;
        if let Some(resumed) = resumed {
            self.toast_resumed(resumed);
        }
        Ok(())
    }

    /// Make the conversation in `rollout` — read from `path` under `lock` —
    /// this process's own: the resume proper, shared by a `/resume` pick and
    /// a retry that took the lock (`docs/sessions/resume.md`). The caller
    /// repaints, then raises what it found ([`Session::toast_resumed`]).
    fn take_conversation(
        &mut self,
        path: PathBuf,
        rollout: Rollout,
        lock: Option<SessionLock>,
    ) -> Resumed {
        // One pass over the file read it, a line at a time: the transcript and
        // every sidecar came out of it together, and the file was never held
        // whole (docs/performance/memory.md).
        let Rollout {
            meta,
            items,
            checkpoints: session_checkpoints,
            usage,
            model: recorded_model,
            title,
            title_reach,
            torn,
        } = rollout;
        let count = items.len();
        // The conversation being replaced ends for the hooks — SessionEnd
        // (resume), Claude Code's reason for a switch — before anything of it
        // is swapped out, so the event names it (docs/extensions/hooks.md).
        self.end_shown_conversation("resume");
        // The code-reset side of resume (docs/sessions/checkpoint.md): restore the cwd to
        // the session's *final* checkpoint so the files match the transcript
        // being loaded. Back up the current tree first (recoverable via the
        // store's reflog); an unknown commit (a session from a different cwd) or
        // no checkpoints leave the code untouched.
        let restored = self.restore_final_checkpoint(&session_checkpoints);
        self.app.load_session(items);
        // …under the name its file records (docs/screen/thread-title.md).
        self.app.restore_thread_title(title.clone());
        // The checklist came back with the conversation (the last task
        // record's snapshot) — the shared registry follows, so the model's
        // next `tasklist` sees the resumed tasks (docs/tools/task-tools.md).
        self.sync_task_registry();
        // The model side of the resume (docs/sessions/session-model.md): the
        // conversation comes back on the model its file records — before the
        // recorder adopts the file, which is told whether that record is
        // what the session now runs.
        let model = self.restore_session_model(recorded_model.as_ref());
        // A file whose last line lost its newline (a torn write) must not have
        // the next append glued onto it — the recorder prefixes the repair. The
        // parsed checkpoints are adopted too so later turns extend the same chain
        // and a backtrack restores against them; the lock rides along, and the
        // conversation left is let go only now (docs/sessions/session-lock.md).
        self.recorder.adopt(
            path,
            meta,
            count,
            torn,
            session_checkpoints,
            // Each request's usage line stays where it sat
            // (docs/sessions/rollout-records.md).
            usage,
            self.app.history_generation(),
            recorded_model,
            model.honoured,
            title,
            title_reach,
            lock,
        );
        self.record_session_model(false);
        // …and the resumed one begins: SessionStart(resume), in the background
        // now that the recorder names its id (docs/extensions/hooks.md).
        self.models.begin_conversation("resume");
        Resumed {
            restored,
            failure: model.failure,
        }
    }

    /// What a resume found to say, raised once the screen is repainted.
    fn toast_resumed(&mut self, resumed: Resumed) {
        if resumed.restored {
            self.toast(CHECKPOINT_RESTORED_NOTICE, ToastKind::Info);
        }
        // Last, so the actionable failure outranks the confirmation.
        if let Some(failure) = resumed.failure {
            self.toast(failure, ToastKind::Error);
        }
    }

    /// Show `items` — the conversation at `path`, which another alter-zero
    /// holds — read-only under the open-elsewhere notice
    /// (`docs/sessions/session-lock.md`): loaded the way any resume loads a
    /// transcript, but with nothing restored (the working tree and the model
    /// are the other process's), nothing written, and nothing begun for the
    /// hooks — under the `title` its file records. The caller paints.
    pub(crate) fn show_read_only(
        &mut self,
        path: PathBuf,
        items: Vec<HistoryItem>,
        title: Option<String>,
    ) {
        // The conversation it replaces ends for the hooks; the one shown has
        // not begun in this process, so none begins.
        self.end_shown_conversation("resume");
        self.app.load_session(items);
        // Shown under its own name, which nothing here asks again
        // (docs/screen/thread-title.md).
        self.app.restore_thread_title(title);
        self.sync_task_registry();
        self.recorder.open_read_only(path);
        self.app.show_open_elsewhere();
    }

    /// `SessionEnd(reason)` for the conversation on screen — unless it is
    /// shown read-only: that one never began in this process
    /// (`docs/sessions/session-lock.md`), so it does not end either.
    pub(crate) fn end_shown_conversation(&self, reason: &str) {
        if self.app.open_elsewhere.is_none() {
            self.models.end_conversation(reason);
        }
    }

    /// `r` on the open-elsewhere notice (`docs/sessions/session-lock.md`):
    /// try the lock again. Taken, the conversation is resumed as a `/resume`
    /// pick resumes it, re-read, since its holder may have added turns since
    /// it was shown. Still held, the transcript is re-read and repainted
    /// under a toast saying so. The notice is on the main screen, so there is
    /// no overlay to leave.
    pub(crate) fn retry_session(&mut self) -> std::io::Result<()> {
        let Some(path) = self.recorder.read_only_path().map(Path::to_path_buf) else {
            return Ok(());
        };
        let lock = session_lock::acquire(&path);
        let Some(rollout) = read_rollout(&path) else {
            self.commit_error_notice(&format!("Failed to load session: {}", path.display()));
            return Ok(());
        };
        match lock {
            Ok(lock) => {
                let resumed = self.take_conversation(path, rollout, lock);
                self.repaint_conversation()?;
                self.toast_resumed(resumed);
            }
            Err(OpenElsewhere) => {
                self.show_read_only(path, rollout.items, rollout.title);
                self.repaint_conversation()?;
                self.toast(STILL_OPEN_ELSEWHERE_NOTICE, ToastKind::Info);
            }
        }
        Ok(())
    }

    /// `f` on the open-elsewhere notice (`docs/sessions/session-lock.md`):
    /// continue in a copy. The file is re-read and the conversation reloaded
    /// on its own model, and the recorder starts a conversation of its own,
    /// whose first sync writes the whole history to a new file under a new
    /// id; the original keeps its owner. Its pictures are given files of the
    /// fork's own ([`own_pictures`]). The working tree is left as it is —
    /// it is the other process's — and a checkpoint at the fork point lets a
    /// backtrack in the fork come back to it.
    pub(crate) fn fork_session(&mut self) -> std::io::Result<()> {
        let Some(path) = self.recorder.read_only_path().map(Path::to_path_buf) else {
            return Ok(());
        };
        let Some(rollout) = read_rollout(&path) else {
            self.commit_error_notice(&format!("Failed to load session: {}", path.display()));
            return Ok(());
        };
        self.install_fork(rollout);
        // The read-only conversation never began here, so nothing ends.
        self.models.begin_conversation("resume");
        self.repaint_conversation()
    }

    /// The notice installs the fork here; the center installs it into a
    /// fresh session whose startup owns the hook and first repaint.
    pub(super) fn install_fork(&mut self, rollout: Rollout) {
        let Rollout {
            meta,
            mut items,
            model: recorded_model,
            title,
            ..
        } = rollout;
        // The original keeps its pictures, and the fork gets its own: either
        // one's rewind deletes only its own files.
        own_pictures(&mut items, &self.paste_dir);
        self.app.load_session(items);
        // The copy goes by the original's name, which the fork's file takes
        // at its first sync (docs/screen/thread-title.md).
        self.app.restore_thread_title(title);
        self.sync_task_registry();
        let model = self.restore_session_model(recorded_model.as_ref());
        // The fork's file names the conversation it copies
        // (docs/sessions/fork.md).
        self.recorder.start_fork(Some(meta.id));
        self.record_session_model(false);
        if let Some(commit) = self.checkpoints.snapshot("fork") {
            self.recorder.record_checkpoint(checkpoint::Checkpoint {
                after: self.app.history.len(),
                commit,
            });
        }
        self.toast(FORKED_NOTICE, ToastKind::Info);
        if let Some(failure) = model.failure {
            self.toast(failure, ToastKind::Error);
        }
    }

    /// `/fork` (`docs/sessions/fork.md`): continue in a copy of the
    /// conversation on screen. The screen *is* the copy, so nothing on it
    /// changes — no repaint, and the request prefix the prompt cache holds
    /// stays byte-identical. The original is left on disk as it stood at the
    /// fork, with pictures of its own and its lock let go, for `/resume`
    /// ([`SessionRecorder::fork`](super::recorder::SessionRecorder::fork)).
    /// For the hooks the original ends and the fork begins, as a `/resume`
    /// switch and `f`'s fork do. Shells, agents and the task list carry on
    /// in the fork, which is the conversation they belong to.
    pub(crate) fn fork_conversation(&mut self) {
        self.end_shown_conversation("resume");
        // As on resume, release the old name before the recorder unlocks.
        #[cfg(unix)]
        {
            self.attachments = Default::default();
        }
        self.recorder.fork(
            &self.app.history,
            self.app.history_generation(),
            |picture| alter_zero::clipboard::own_image(&self.paste_dir, picture).ok(),
        );
        self.models.begin_conversation("resume");
        self.toast(FORKED_NOTICE, ToastKind::Info);
    }

    /// Restore the working directory to the latest checkpoint at or before
    /// `history_len` — the Esc-Esc backtrack's code reset, against the chain this
    /// session recorded (`docs/sessions/checkpoint.md`). The current tree is snapshotted
    /// first, so the rewind is recoverable through the store's reflog. `false`
    /// when there is nothing to restore to.
    pub(crate) fn restore_checkpoint_at(&self, history_len: usize) -> bool {
        self.restore_to(
            checkpoint::restore_target(self.recorder.checkpoints(), history_len),
            "before backtrack restore",
        )
    }

    /// Restore the working directory to a loaded session's **final** checkpoint —
    /// the `/resume` code reset, against the chain parsed out of that file.
    pub(crate) fn restore_final_checkpoint(&self, checkpoints: &[checkpoint::Checkpoint]) -> bool {
        self.restore_to(
            checkpoint::restore_target(checkpoints, usize::MAX),
            "before resume restore",
        )
    }

    /// Back up the current tree under `label`, then restore `target`. A missing
    /// target, an unknown commit, or a disabled store all leave the working
    /// directory untouched.
    fn restore_to(&self, target: Option<&str>, label: &str) -> bool {
        // All chats share the checkout. Neither /resume nor Esc Esc can
        // replace files while another chat still owns work here.
        if self.app.other_chat_busy() {
            return false;
        }
        match target {
            Some(commit) => {
                let commit = commit.to_string();
                let _ = self.checkpoints.snapshot(label);
                self.checkpoints.restore(&commit).unwrap_or(false)
            }
            None => false,
        }
    }
}

/// A fork's pictures, made its own (`docs/sessions/session-lock.md`): each
/// picture its messages carry gets a file in this process's paste folder
/// `dir` ([`alter_zero::clipboard::own_image`]), and the message is pointed
/// at it. Each conversation deletes the pictures its rewinds and edits let
/// go of (`docs/input/image-paste.md`), so with a file each, neither takes
/// the other's. A picture already gone keeps its path: the model is told it
/// is unavailable, as it would have been.
pub(crate) fn own_pictures(items: &mut [HistoryItem], dir: &Path) {
    for item in items {
        if let HistoryItem::Message(message) = item {
            for path in &mut message.images {
                if let Ok(owned) = alter_zero::clipboard::own_image(dir, path) {
                    *path = owned;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_root_follows_the_config_home_when_nothing_overrides_it() {
        // A moved `ALTER_ZERO_CONFIG_DIR` takes its rollouts with it, the way
        // the checkpoints root already does: recording into `$HOME/.alter-zero`
        // behind a redirected config home is how the smoke suite's throwaway
        // sessions leaked into the developer's own `/resume` picker.
        let home = PathBuf::from("/cfg-home");
        assert_eq!(
            sessions_root_from(None, Some(home.clone())),
            Some(home.join("sessions"))
        );
    }

    #[test]
    fn sessions_root_override_outranks_the_config_home() {
        assert_eq!(
            sessions_root_from(
                Some(PathBuf::from("/elsewhere")),
                Some(PathBuf::from("/cfg-home"))
            ),
            Some(PathBuf::from("/elsewhere"))
        );
    }

    #[test]
    fn sessions_root_is_none_without_an_override_or_a_config_home() {
        assert_eq!(sessions_root_from(None, None), None);
    }

    /// A listed session carries what its meta line recorded beyond the cwd:
    /// the id the search matches, and the branch its row shows.
    #[test]
    fn a_listed_session_carries_its_id_and_the_checkout_it_began_in() {
        use alter_zero::app::{Message, Role};

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir
            .path()
            .join(session::rollout_rel_path((2026, 12, 7), (9, 5, 0), "id-7"));
        std::fs::create_dir_all(path.parent().expect("a day folder")).expect("day folder");
        let meta = session::SessionMeta {
            id: "id-7".into(),
            timestamp: "2026-12-07T09:05:00Z".into(),
            cwd: "/repo".into(),
            model: "dummy".into(),
            originator: "alter-zero".into(),
            version: "0.0.0".into(),
            forked_from: None,
            git: Some(session::SessionGit {
                branch: Some("feat/picker".into()),
                repo: Some("/repo/.git".into()),
            }),
        };
        let message = HistoryItem::Message(Message {
            role: Role::User,
            text: "hello".into(),
            timestamp: String::new(),
            images: Vec::new(),
        });
        let stamp = "2026-12-07T09:05:00.000Z";
        let text = format!(
            "{}\n{}\n",
            session::meta_line(&meta, stamp),
            session::item_line(&message, stamp)
        );
        std::fs::write(&path, text).expect("rollout");
        let listed = list_sessions(Some(dir.path()), None, Titles::Skip);
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].id, "id-7");
        assert_eq!(listed[0].branch.as_deref(), Some("feat/picker"));
        assert_eq!(listed[0].repo.as_deref(), Some("/repo/.git"));
        assert_eq!(listed[0].preview, "hello");
    }

    /// A listing that reads titles names each session by the newest title
    /// its file's tail records — the name it had on the rule
    /// (docs/screen/thread-title.md) — in the dated folders and the archive
    /// alike, and what was asked stays its preview. One that skips them —
    /// the **Thread title** row off, `--continue`'s, the worktree
    /// browser's — names none.
    #[test]
    fn a_listed_session_is_named_by_the_title_in_its_tail() {
        let dir = tempfile::tempdir().expect("tempdir");
        let titled = |path: &Path, titles: &[&str]| {
            let mut text = std::fs::read_to_string(path).expect("read");
            for title in titles {
                text.push_str(&session::thread_title_line(title, "t"));
                text.push('\n');
            }
            std::fs::write(path, text).expect("titled");
        };
        let named = write_rollout(dir.path(), &dated("id-1"), "id-1");
        titled(&named, &["Say hello", "World chess champion"]);
        write_rollout(dir.path(), &dated("id-2"), "id-2");
        let away = write_rollout(dir.path(), &archived("id-3"), "id-3");
        titled(&away, &["Haiku about Rust"]);

        let listed = list_sessions(Some(dir.path()), None, Titles::Read);
        let names: Vec<&str> = listed.iter().map(SessionSummary::name).collect();
        assert_eq!(names, ["hello from id-2", "World chess champion"]);
        assert_eq!(listed[1].preview, "hello from id-1");
        let archive = list_archived(Some(dir.path()), None, Titles::Read);
        assert_eq!(archive.len(), 1, "{archive:?}");
        assert_eq!(archive[0].title.as_deref(), Some("Haiku about Rust"));

        let unnamed = list_sessions(Some(dir.path()), None, Titles::Skip);
        assert_eq!(unnamed.len(), 2, "{unnamed:?}");
        assert!(unnamed.iter().all(|session| session.title.is_none()));
        let archive = list_archived(Some(dir.path()), None, Titles::Skip);
        assert_eq!(archive.len(), 1, "{archive:?}");
        assert_eq!(archive[0].title, None);
    }

    /// The listing reads a title only as far back as the recorder keeps
    /// one: a line starting `session::TITLE_REACH` bytes from the end is
    /// read whole, and one a byte further back is a fragment the read
    /// starts inside.
    #[test]
    fn a_title_is_read_only_within_reach_of_the_files_end() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout.jsonl");
        let title = format!("{}\n", session::thread_title_line("Say hello", "t"));
        let reach = usize::try_from(session::TITLE_REACH).expect("a small reach");
        let filler = |len: usize| format!("{}\n", "x".repeat(len - 1));
        let file = |after: usize| format!("{}{title}{}", filler(100), filler(after));
        std::fs::write(&path, file(reach - title.len())).expect("write");
        assert_eq!(read_title(&path).as_deref(), Some("Say hello"));
        std::fs::write(&path, file(reach - title.len() + 1)).expect("write");
        assert_eq!(read_title(&path), None, "out of reach");
        // A file shorter than the reach is read whole.
        std::fs::write(&path, &title).expect("write");
        assert_eq!(read_title(&path).as_deref(), Some("Say hello"));
    }

    #[test]
    fn a_file_that_cannot_be_read_names_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(read_title(&dir.path().join("gone.jsonl")), None);
    }

    /// A resumable rollout under `root` at `rel`: a meta line for `id` and a
    /// user message to preview.
    fn write_rollout(root: &Path, rel: &Path, id: &str) -> PathBuf {
        use alter_zero::app::{Message, Role};

        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        let meta = session::SessionMeta {
            id: id.into(),
            timestamp: "2026-12-07T09:05:00Z".into(),
            cwd: "/repo".into(),
            model: "dummy".into(),
            originator: "alter-zero".into(),
            version: "0.0.0".into(),
            forked_from: None,
            git: None,
        };
        let message = HistoryItem::Message(Message {
            role: Role::User,
            text: format!("hello from {id}"),
            timestamp: String::new(),
            images: Vec::new(),
        });
        let stamp = "2026-12-07T09:05:00.000Z";
        let text = format!(
            "{}\n{}\n",
            session::meta_line(&meta, stamp),
            session::item_line(&message, stamp)
        );
        std::fs::write(&path, text).expect("rollout");
        path
    }

    #[test]
    fn center_scan_omits_the_active_id_and_bounds_each_prompt_before_collecting() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_rollout(root, &dated("active"), "active");
        let session = write_rollout(root, &dated("saved"), "saved");
        let raw = std::fs::read_to_string(&session).unwrap();
        let large = "星".repeat(8192);
        std::fs::write(&session, raw.replace("hello from saved", &large)).unwrap();
        let rows = center_inventory(Some(root), None, "active", Titles::Skip);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "saved");
        assert_eq!(rows[0].preview, "星".repeat(4096 / 3));
        assert!(rows[0].preview.capacity() <= 4096);
        assert_eq!(
            list_sessions(Some(root), Some(&root.join(dated("active"))), Titles::Skip)[0].preview,
            large
        );
    }

    /// The dated path the recorder gives the session `id`.
    fn dated(id: &str) -> PathBuf {
        session::rollout_rel_path((2026, 12, 7), (9, 5, 0), id)
    }

    /// The same session's name in the `archived/` folder.
    fn archived(id: &str) -> PathBuf {
        Path::new(RESUME_ARCHIVED_DIR).join(dated(id).file_name().expect("a name"))
    }

    #[test]
    fn archived_sessions_list_apart_from_the_dated_ones() {
        // `--continue` and the Active list see the dated folders; the
        // Archived list sees the `archived/` folder, less the file being
        // recorded.
        let dir = tempfile::tempdir().expect("tempdir");
        write_rollout(dir.path(), &dated("in-use"), "in-use");
        let put_away = write_rollout(dir.path(), &archived("put-away"), "put-away");
        let listed = list_sessions(Some(dir.path()), None, Titles::Skip);
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].id, "in-use");
        assert!(!listed[0].archived);
        let listed = list_archived(Some(dir.path()), None, Titles::Skip);
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].id, "put-away");
        assert!(listed[0].archived);
        assert_eq!(listed[0].path, put_away);
        assert!(list_archived(Some(dir.path()), Some(&put_away), Titles::Skip).is_empty());
        assert!(list_archived(None, None, Titles::Skip).is_empty());
    }

    #[test]
    fn archiving_puts_a_session_away_and_restoring_puts_it_back_where_it_was() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_rollout(dir.path(), &dated("s1"), "s1");
        let text = std::fs::read_to_string(&path).expect("the rollout");
        let away = archive_session(dir.path(), &path).expect("archived");
        assert_eq!(away, dir.path().join(archived("s1")));
        assert!(!path.exists(), "gone from its dated folder");
        assert_eq!(std::fs::read_to_string(&away).expect("moved"), text);
        let back = restore_session(dir.path(), &away).expect("restored");
        assert_eq!(back, path, "the folder its name dates it to");
        assert!(!away.exists());
        assert_eq!(std::fs::read_to_string(&back).expect("moved"), text);
    }

    #[test]
    fn a_session_open_in_another_app_stays_where_it_is() {
        // Moved from under an alter-zero that has it open, the conversation
        // would go on being written where it no longer is.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_rollout(dir.path(), &dated("held"), "held");
        let lock = session_lock::acquire(&path)
            .expect("nobody holds it yet")
            .expect("this filesystem has locks");
        let refused = archive_session(dir.path(), &path).expect_err("held elsewhere");
        assert!(refused.contains("open in another app"), "{refused}");
        assert!(path.exists());
        drop(lock);
        let away = archive_session(dir.path(), &path).expect("free once let go");
        let lock = session_lock::acquire(&away)
            .expect("nobody holds it yet")
            .expect("this filesystem has locks");
        let refused = restore_session(dir.path(), &away).expect_err("held elsewhere");
        assert!(refused.contains("open in another app"), "{refused}");
        assert!(away.exists());
        drop(lock);
    }

    #[test]
    fn the_conversation_held_here_is_archived_under_the_lock_it_holds() {
        // `/archive` moves the conversation this process records: its lock
        // is already held — by this process — so the move is made under it
        // rather than taking it again, which the hold would refuse.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_rollout(dir.path(), &dated("mine"), "mine");
        let text = std::fs::read_to_string(&path).expect("the rollout");
        let lock = session_lock::acquire(&path)
            .expect("nobody holds it yet")
            .expect("this filesystem has locks");
        let away = archive_held_session(dir.path(), &path).expect("archived");
        assert_eq!(away, dir.path().join(archived("mine")));
        assert!(!path.exists(), "gone from its dated folder");
        assert_eq!(std::fs::read_to_string(&away).expect("moved"), text);
        // The picker lists it under Archived, as Ctrl+A would have left it.
        let listed = list_archived(Some(dir.path()), None, Titles::Skip);
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].id, "mine");
        drop(lock);
    }

    #[test]
    fn a_conversation_already_in_the_archive_has_nothing_to_move() {
        // Opened with `--resume` and an archived file's path: it is where
        // `/archive` would put it.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_rollout(dir.path(), &archived("kept"), "kept");
        assert_eq!(archive_held_session(dir.path(), &path), Ok(path.clone()));
        assert!(path.exists());
    }

    #[test]
    fn a_held_conversation_named_unlike_a_session_is_not_put_away() {
        // The picker's rule holds for `/archive` too: restoring goes by the
        // date in the name, so without one it could not come back.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout-notes.jsonl");
        std::fs::write(&path, "{}\n").expect("a file");
        let why = archive_held_session(dir.path(), &path).expect_err("refused");
        assert!(why.starts_with("Can't archive:"), "{why}");
        assert!(why.contains("isn't named like a session"), "{why}");
        assert!(path.exists());
        assert!(!dir.path().join(RESUME_ARCHIVED_DIR).exists());
    }

    #[test]
    fn a_held_conversation_never_replaces_a_file_already_archived() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_rollout(dir.path(), &dated("twin"), "twin");
        let other = write_rollout(dir.path(), &archived("twin"), "other");
        let refused = archive_held_session(dir.path(), &path).expect_err("taken");
        assert!(refused.starts_with("Can't archive:"), "{refused}");
        assert!(refused.contains("already"), "{refused}");
        assert!(path.exists());
        assert!(
            std::fs::read_to_string(&other)
                .expect("kept")
                .contains("hello from other")
        );
    }

    #[test]
    fn a_move_never_replaces_a_file_already_there() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_rollout(dir.path(), &dated("twin"), "twin");
        let other = write_rollout(dir.path(), &archived("twin"), "other");
        let refused = archive_session(dir.path(), &path).expect_err("taken");
        assert!(refused.contains("already"), "{refused}");
        assert!(path.exists());
        assert!(
            std::fs::read_to_string(&other)
                .expect("kept")
                .contains("hello from other")
        );
        let refused = restore_session(dir.path(), &other).expect_err("taken");
        assert!(refused.contains("already"), "{refused}");
        assert!(other.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_relative_link_stays_where_it_is() {
        // A rollout reached through a link lists like any other. A relative
        // link's target is read from the folder it sits in: moved into
        // `archived/`, it would lead elsewhere, and the session would drop
        // out of both lists.
        let dir = tempfile::tempdir().expect("tempdir");
        write_rollout(dir.path(), Path::new("kept/linked.jsonl"), "linked");
        let link = dir.path().join(dated("linked"));
        std::fs::create_dir_all(link.parent().expect("a folder")).expect("folder");
        // Up from the dated folder (`YYYY/MM/DD`) to the root, then down.
        std::os::unix::fs::symlink("../../../kept/linked.jsonl", &link).expect("symlink");
        assert_eq!(
            list_sessions(Some(dir.path()), None, Titles::Skip).len(),
            1,
            "listed"
        );
        let refused = archive_session(dir.path(), &link).expect_err("a relative link");
        assert!(refused.contains("relative link"), "{refused}");
        assert_eq!(
            list_sessions(Some(dir.path()), None, Titles::Skip).len(),
            1,
            "still listed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_absolute_link_is_put_away_and_back_like_a_file() {
        // An absolute link leads to its file from any folder.
        let dir = tempfile::tempdir().expect("tempdir");
        let file = write_rollout(dir.path(), Path::new("kept/linked.jsonl"), "linked");
        let link = dir.path().join(dated("linked"));
        std::fs::create_dir_all(link.parent().expect("a folder")).expect("folder");
        std::os::unix::fs::symlink(&file, &link).expect("symlink");
        let away = archive_session(dir.path(), &link).expect("archived");
        assert_eq!(
            list_archived(Some(dir.path()), None, Titles::Skip).len(),
            1,
            "listed"
        );
        assert_eq!(restore_session(dir.path(), &away).expect("restored"), link);
        assert_eq!(
            list_sessions(Some(dir.path()), None, Titles::Skip).len(),
            1,
            "listed"
        );
    }

    #[test]
    fn a_file_named_unlike_a_session_has_no_folder_to_go_back_to() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir
            .path()
            .join(RESUME_ARCHIVED_DIR)
            .join("rollout-notes.jsonl");
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        std::fs::write(&path, "{}\n").expect("a file");
        assert!(restore_session(dir.path(), &path).is_err());
        assert!(path.exists());
    }

    #[test]
    fn a_file_named_unlike_a_session_is_not_put_away() {
        // Restoring goes by the date in the name: archived, a file without
        // one could not come back, so it stays where it is.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir
            .path()
            .join("2020")
            .join("01")
            .join("02")
            .join("rollout-notes.jsonl");
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        std::fs::write(&path, "{}\n").expect("a file");
        let why = archive_session(dir.path(), &path).expect_err("refused");
        assert!(why.starts_with("Can't archive:"), "{why}");
        assert!(path.exists());
        assert!(!dir.path().join(RESUME_ARCHIVED_DIR).exists());
    }

    #[test]
    fn the_picker_knows_the_checkout_it_opened_in() {
        // Its repository as sessions record it, and the checkout's top in
        // the meta-line format; outside a checkout, none.
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("project");
        std::fs::create_dir_all(root.join(".git")).expect("git dir");
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").expect("HEAD");
        std::fs::create_dir_all(root.join("src")).expect("a subdirectory");
        let repo = picker_repo(&root.join("src")).expect("inside a checkout");
        let git = root.join(".git").canonicalize().expect("the git dir");
        assert_eq!(repo.repo, git.display().to_string());
        assert_eq!(repo.root, root.display().to_string());
        assert_eq!(picker_repo(dir.path()), None);
    }

    /// A rollout of one message per line, each `{n}` an assistant line
    /// `reply {n}` — what the tail reads are measured against.
    fn replies(dir: &Path, count: usize) -> (PathBuf, Vec<String>) {
        use alter_zero::app::{Message, Role};

        let lines: Vec<String> = (1..=count)
            .map(|n| {
                session::item_line(
                    &HistoryItem::Message(Message {
                        role: Role::Assistant,
                        text: format!("reply {n}"),
                        timestamp: String::new(),
                        images: Vec::new(),
                    }),
                    "t",
                )
            })
            .collect();
        let path = dir.join("rollout.jsonl");
        std::fs::write(&path, lines.join("\n") + "\n").expect("rollout");
        (path, lines)
    }

    /// The texts of a read excerpt.
    fn texts(excerpt: &ResumeExcerpt) -> Vec<String> {
        let ResumeExcerpt::Read(lines) = excerpt else {
            panic!("unreadable: {excerpt:?}");
        };
        lines.iter().map(|line| line.text.clone()).collect()
    }

    #[test]
    fn the_expanded_row_reads_only_a_rollouts_tail() {
        // A window holding the last two lines and half the one before them
        // reads those two: the cut line is a fragment, never a record.
        let dir = tempfile::tempdir().expect("tempdir");
        let (path, lines) = replies(dir.path(), 5);
        let line = lines[0].len() as u64 + 1;
        let excerpt = read_excerpt_within(&path, 2 * line + line / 2);
        assert_eq!(texts(&excerpt), ["reply 4", "reply 5"]);
        // A window starting right at a line keeps that line whole.
        let excerpt = read_excerpt_within(&path, 3 * line);
        assert_eq!(texts(&excerpt), ["reply 3", "reply 4", "reply 5"]);
        // A window past the start reads the whole file.
        let excerpt = read_excerpt_within(&path, 100 * line);
        assert_eq!(texts(&excerpt).len(), RESUME_EXCERPT_LINES.min(5));
        assert_eq!(texts(&excerpt)[0], "reply 1");
    }

    #[test]
    fn a_rollout_that_cannot_be_read_says_so() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            read_excerpt(&dir.path().join("gone.jsonl")),
            ResumeExcerpt::Unreadable
        );
    }

    #[test]
    fn the_preview_renders_a_sessions_whole_conversation_or_says_it_cannot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_rollout(dir.path(), &dated("12345678"), "12345678");
        let job = SessionTranscriptJob::new(40, &alter_zero::app::PathDisplay::default());
        let wanted = CancelToken::new();
        let PreviewRender::Done(Some(page)) = read_transcript(&path, &job, &wanted) else {
            panic!("a readable session renders");
        };
        assert_eq!(page.width(), 40);
        assert_eq!(page.entry_starts(), [0], "one message, one entry");
        assert!(matches!(
            read_transcript(&dir.path().join("gone.jsonl"), &job, &wanted),
            PreviewRender::Done(None)
        ));
        // A read nobody wants any more stops, and says so rather than
        // calling the session unreadable.
        let unwanted = CancelToken::new();
        unwanted.cancel();
        assert!(matches!(
            read_transcript(&path, &job, &unwanted),
            PreviewRender::Stopped
        ));
    }

    /// The previews' worker out on `path` at `width` for picker `round`.
    fn read_out(round: u64, path: &str, width: u16) -> PreviewRead {
        PreviewRead {
            round,
            path: PathBuf::from(path),
            width,
            cancel: CancelToken::new(),
        }
    }

    #[test]
    fn the_worker_is_wanted_while_its_read_is_the_open_previews_wish() {
        let wish = (PathBuf::from("s"), 80);
        assert!(read_out(7, "s", 80).wanted(7, Some(&wish)));
        assert!(
            !read_out(6, "s", 80).wanted(7, Some(&wish)),
            "an older picker's"
        );
        assert!(
            !read_out(7, "s", 120).wanted(7, Some(&wish)),
            "a width passed"
        );
        assert!(
            !read_out(7, "t", 80).wanted(7, Some(&wish)),
            "another session"
        );
        assert!(!read_out(7, "s", 80).wanted(7, None), "a preview closed");
    }

    /// `f` copies a conversation another alter-zero holds, and each of the
    /// two deletes the pictures its rewinds and edits let go of
    /// (`docs/input/image-paste.md`): the fork's messages carry files of
    /// their own, so neither takes the other's.
    #[test]
    fn a_fork_carries_pictures_of_its_own() {
        use alter_zero::app::{Message, Role};

        let dir = tempfile::tempdir().expect("tempdir");
        let holder = dir.path().join("image-cache").join("holder");
        std::fs::create_dir_all(&holder).expect("the holder's paste folder");
        let pasted = holder.join("1.png");
        image::RgbaImage::new(2, 2)
            .save(&pasted)
            .expect("a picture");
        let gone = holder.join("2.png");
        let mut items = vec![HistoryItem::Message(Message {
            role: Role::User,
            text: "[Image #1] [Image #2]".to_string(),
            timestamp: String::new(),
            images: vec![pasted.clone(), gone.clone()],
        })];
        let fork = dir.path().join("image-cache").join("fork");
        own_pictures(&mut items, &fork);
        let HistoryItem::Message(message) = &items[0] else {
            unreachable!("a message stays a message");
        };
        assert!(message.images[0].starts_with(&fork), "{:?}", message.images);
        assert_eq!(
            message.images[1], gone,
            "a picture already gone keeps its path"
        );
        std::fs::remove_file(&pasted).expect("the holder's rewind");
        assert!(message.images[0].is_file(), "the fork lost its picture");
    }

    /// A preview of `path` asked at `asked` columns, holding a transcript
    /// rendered at `shown` columns, if any.
    fn preview_page(path: &str, asked: u16, shown: Option<u16>) -> PreviewPage {
        PreviewPage {
            path: PathBuf::from(path),
            asked,
            page: shown.map(|width| {
                SessionTranscriptJob::new(width, &alter_zero::app::PathDisplay::default())
                    .render(&[])
            }),
        }
    }

    #[test]
    fn a_preview_wants_its_session_at_the_width_last_asked() {
        // Until a transcript at that width is held: none yet, or an older
        // width's, which shows meanwhile.
        let wanted = Some((PathBuf::from("s"), 80));
        assert_eq!(preview_page("s", 80, None).wanted(false), wanted);
        assert_eq!(preview_page("s", 80, Some(120)).wanted(false), wanted);
        assert_eq!(preview_page("s", 80, Some(80)).wanted(false), None);
    }

    #[test]
    fn an_unreadable_session_is_not_read_again() {
        assert_eq!(preview_page("s", 80, None).wanted(true), None);
        assert_eq!(preview_page("s", 80, Some(120)).wanted(true), None);
    }
}
