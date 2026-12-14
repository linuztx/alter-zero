//! The `/resume` session picker: its filter/status/sort toolbar state, the
//! search query, archiving, the transcript preview, and loading a rollout
//! file back into history. See `docs/sessions/resume.md`.

use std::collections::BTreeMap;
use std::path::Path;

use super::views::{TOOL_VIEW_PAGE, move_window, pager_move, replay_moves, settle_window, waits};
use super::*;
use crate::session::ExcerptLine;

/// The `/resume` picker's sort key — the toolbar's `Sort:` control.
/// `Updated` (the default) orders by file mtime, so a resumed old session
/// floats back up; `Created` by session start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResumeSort {
    /// Newest-modified first (the default).
    #[default]
    Updated,
    /// Newest-started first.
    Created,
}

/// The `/resume` picker's directory filter — the toolbar's `Filter:`
/// control. `Cwd` (the default) lists only sessions whose meta recorded the
/// picker's own working directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResumeFilter {
    /// Only sessions recorded in this working directory (the default).
    #[default]
    Cwd,
    /// Every session of this repository, from any of its directories and
    /// worktrees — offered only inside a checkout ([`ResumePicker::repo`]).
    Repo,
    /// Every saved session.
    All,
}

/// The git checkout the `/resume` picker opened in, for its `Repo` filter.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResumeRepo {
    /// The repository, as sessions record it ([`crate::session::SessionGit::repo`]):
    /// the path of its shared git directory, one for all its worktrees.
    pub repo: String,
    /// The top directory of the checkout, in the meta-line format: a session
    /// from before sessions recorded a repository counts as this one's when
    /// it ran under it.
    pub root: String,
}

/// Which sessions the `/resume` picker lists — the toolbar's `Status:`
/// control: the ones in use, or the ones put away with Ctrl+A.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResumeStatus {
    /// Sessions in the dated folders (the default).
    #[default]
    Active,
    /// Sessions in the sessions root's `archived/` folder.
    Archived,
}

/// Which toolbar control ←/→ act on, moved by Tab (forward) and BackTab,
/// round the toolbar's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResumeControl {
    /// The `Filter:` control (the initial focus).
    #[default]
    Filter,
    /// The `Status:` control.
    Status,
    /// The `Sort:` control.
    Sort,
}

impl ResumeControl {
    /// The controls in toolbar order.
    const ORDER: [Self; 3] = [Self::Filter, Self::Status, Self::Sort];

    /// The control `delta` steps round from this one.
    fn step(self, delta: isize) -> Self {
        let at = Self::ORDER
            .iter()
            .position(|control| *control == self)
            .unwrap_or(0);
        Self::ORDER[wrap_step(at, Self::ORDER.len(), delta)]
    }
}

/// How much of each session the `/resume` list shows — switched by Ctrl+O
/// and remembered per directory like the other looks (`resume.json`,
/// `docs/config/per-directory-state.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResumeDensity {
    /// Two lines a session: what it began with, then its age, directory and
    /// branch.
    Comfortable,
    /// One line a session — its age, then what it began with — so a screen
    /// holds about three times as many, and the ages read down one column
    /// (the default).
    #[default]
    Dense,
}

impl ResumeDensity {
    /// The lowercase name `resume.json` records.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Comfortable => "comfortable",
            Self::Dense => "dense",
        }
    }

    /// The density with this name (case-insensitive), if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Comfortable, Self::Dense]
            .into_iter()
            .find(|density| density.name().eq_ignore_ascii_case(name))
    }

    /// The other density — what Ctrl+O switches to.
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Comfortable => Self::Dense,
            Self::Dense => Self::Comfortable,
        }
    }
}

impl Look for ResumeDensity {
    const KEY: &'static str = "density";

    fn name(self) -> &'static str {
        Self::name(self)
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::from_name(name)
    }
}

/// What the expanded `/resume` row knows of a session's latest messages,
/// once the boundary has read them ([`App::set_resume_excerpt`]); a session
/// with no entry yet shows as loading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResumeExcerpt {
    /// Its newest message lines, oldest first ([`crate::session::recent_lines`])
    /// — none for a conversation whose tail holds no message text.
    Read(Vec<ExcerptLine>),
    /// The file could not be read.
    Unreadable,
}

/// How far the `/resume` picker's transcript preview has got with its
/// session ([`App::set_resume_preview`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumePreviewState {
    /// The boundary is reading and rendering the conversation.
    Loading,
    /// The boundary holds the rendered transcript; the preview pages it.
    Ready,
    /// The file could not be read.
    Unreadable,
}

/// The line that takes the `/resume` picker's search line until the next
/// key: what a Ctrl+A did, or why the boundary could not do it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeNotice {
    /// What happened, in a few words.
    pub text: String,
    /// Whether it says why a move failed (painted in the error colour)
    /// rather than what was done.
    pub failed: bool,
}

/// The `/resume` picker's transcript preview (Ctrl+T): the whole
/// conversation of one session, paged like the Ctrl+O transcript, over the
/// list it returns to. The rendered rows stay at the boundary, which draws
/// them; this is which session they are and the window over them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumePreview {
    /// The session file shown.
    pub path: PathBuf,
    /// Whether its transcript is there yet.
    pub state: ResumePreviewState,
    /// The window's top row.
    pub scroll: usize,
    /// Whether the window sits on the end — where it opens, on where the
    /// conversation left off; the draw's settle pins it there.
    pub follow: bool,
    /// ←/→ steps (and the scrolls pressed behind them) waiting for the draw,
    /// which knows where the entries start
    /// ([`App::resolve_resume_preview_moves`]).
    pub moves: Vec<PagerMove>,
}

impl ResumePreview {
    pub(super) fn loading(path: PathBuf) -> Self {
        Self {
            path,
            state: ResumePreviewState::Loading,
            scroll: 0,
            follow: true,
            moves: Vec::new(),
        }
    }

    pub(super) fn scroll_by_key(&mut self, code: KeyCode) {
        if self.state == ResumePreviewState::Ready
            && let Some(mv) = pager_move(code)
        {
            if waits(mv, &self.moves) {
                self.moves.push(mv);
            } else {
                move_window(mv, &mut self.scroll, &mut self.follow, &[], 0);
            }
        }
    }
}

/// The open `/resume` session picker ([`View::ResumePicker`]): the saved
/// sessions the boundary scanned when it opened, the highlighted row, the
/// type-to-search query, and the Filter/Sort toolbar (see
/// `docs/sessions/resume.md`). The filtered rows derive on demand
/// ([`matches`], the palette's `matching_commands` pattern); `selected`
/// indexes that filtered list.
///
/// [`matches`]: ResumePicker::matches
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResumePicker {
    /// Every eligible saved session, as scanned at open (mtime order; the
    /// active [`sort`] re-orders the derived rows). The seconds-ago values
    /// are frozen from that scan.
    ///
    /// [`sort`]: ResumePicker::sort
    pub sessions: Vec<SessionSummary>,
    /// Index of the highlighted row within the current filtered matches.
    pub selected: usize,
    /// The type-to-search query — any plain printable key appends, Backspace
    /// pops, Esc clears.
    pub query: String,
    /// The picker's own working directory, in the meta-line format — what
    /// the `Cwd` filter compares each session's recorded cwd against.
    pub cwd: String,
    /// The git checkout the picker opened in, which the boundary reads at
    /// open — `None` outside one, where the Filter control offers no `Repo`.
    pub repo: Option<ResumeRepo>,
    /// The active directory filter (`Cwd` by default).
    pub filter: ResumeFilter,
    /// Whether the active sessions are listed or the archived ones
    /// (`Active` by default).
    pub status: ResumeStatus,
    /// The active sort key (`Updated` by default).
    pub sort: ResumeSort,
    /// The toolbar control Tab focus is on (←/→ toggle its value).
    pub focus: ResumeControl,
    /// How much of each session the list shows (Ctrl+O switches it); the
    /// boundary seeds it from `resume.json` when the picker opens.
    pub density: ResumeDensity,
    /// Whether the highlighted session shows its details and latest messages
    /// under its title (Ctrl+E toggles it).
    pub expanded: bool,
    /// The latest messages read so far, by session file — kept while the
    /// picker is open, so a session read once shows at once.
    pub excerpts: BTreeMap<PathBuf, ResumeExcerpt>,
    /// The session file being read for the expanded row, if any: one read is
    /// out at a time, and only its answer is applied.
    pub reading: Option<PathBuf>,
    /// The wall clock (Unix seconds) when the boundary scanned the sessions —
    /// what the frozen ages count back from, so the expanded row can date
    /// them. Injected at open; `0` until then.
    pub now: i64,
    /// What Ctrl+A just did, or why the boundary could not do it, shown in
    /// the search line's place until the next key.
    pub notice: Option<ResumeNotice>,
    /// Whether the boundary was asked for the archived sessions, which an
    /// open does not list: on the Status control's first turn to
    /// `Archived` ([`Action::ListArchivedSessions`]), once a picker.
    pub archive_asked: bool,
    /// The transcript preview Ctrl+T opened over the list, if any.
    pub preview: Option<ResumePreview>,
    /// How many sessions PageUp/PageDown move: what the list shows at once,
    /// which the boundary measures at each draw (`RESUME_PAGE`, the tool
    /// view's ten, until the first).
    pub page: usize,
}

impl ResumePicker {
    /// The rows the picker shows: the sessions of the active [`status`]
    /// that pass the [`filter`] and match the query (`matches_query`;
    /// every session for an empty query), ordered by the active [`sort`]
    /// key, newest first.
    ///
    /// [`status`]: ResumePicker::status
    /// [`filter`]: ResumePicker::filter
    /// [`sort`]: ResumePicker::sort
    #[must_use]
    pub fn matches(&self) -> Vec<&SessionSummary> {
        let query = self.query.to_lowercase();
        let archived = self.status == ResumeStatus::Archived;
        let mut rows: Vec<&SessionSummary> = self
            .sessions
            .iter()
            .filter(|session| session.archived == archived)
            .filter(|session| self.passes_filter(session))
            .collect();
        if !query.is_empty() {
            let shared = shared_components(&rows);
            rows.retain(|session| matches_query(session, &query, shared));
        }
        // Seconds-ago ascending = newest first; the sort is stable, so
        // same-second ties keep the scan's mtime order.
        match self.sort {
            ResumeSort::Updated => rows.sort_by_key(|session| session.updated_secs),
            ResumeSort::Created => rows.sort_by_key(|session| session.created_secs),
        }
        rows
    }
}

impl ResumePicker {
    /// Does `session` pass the active filter: recorded right here (`Cwd`),
    /// in this repository (`Repo` — the one it recorded, or, from before
    /// sessions recorded one, a directory under this checkout), or at all.
    fn passes_filter(&self, session: &SessionSummary) -> bool {
        match (self.filter, &self.repo) {
            (ResumeFilter::All, _) => true,
            (ResumeFilter::Repo, Some(here)) => match &session.repo {
                Some(repo) => *repo == here.repo,
                None => Path::new(&session.cwd).starts_with(&here.root),
            },
            (ResumeFilter::Cwd | ResumeFilter::Repo, _) => session.cwd == self.cwd,
        }
    }

    /// Move the Filter control one value along (`forward`: →), wrapping,
    /// over the values it offers: `Repo` only inside a checkout.
    fn step_filter(&mut self, forward: bool) {
        let offered: &[ResumeFilter] = if self.repo.is_some() {
            &[ResumeFilter::Cwd, ResumeFilter::Repo, ResumeFilter::All]
        } else {
            &[ResumeFilter::Cwd, ResumeFilter::All]
        };
        let at = offered
            .iter()
            .position(|filter| *filter == self.filter)
            .unwrap_or(0);
        self.filter = offered[wrap_step(at, offered.len(), if forward { 1 } else { -1 })];
    }
}

/// The shortest query that finds a session by the start of its id. Ids
/// begin with the clock in hex (`docs/sessions/resume.md`), so most of them
/// share their first few characters.
const RESUME_ID_QUERY_MIN: usize = 4;

/// How many leading components every one of `rows`' directories shares:
/// the part of a directory that tells no row from another — all of it when
/// they ran in one directory, as under the `Cwd` filter.
fn shared_components(rows: &[&SessionSummary]) -> usize {
    let mut dirs = rows.iter().map(|session| Path::new(&session.cwd));
    let Some(first) = dirs.next() else {
        return 0;
    };
    dirs.fold(first.components().count(), |shared, dir| {
        first
            .components()
            .zip(dir.components())
            .take(shared)
            .take_while(|(a, b)| a == b)
            .count()
    })
}

/// Does `session` match the lowercased `query`, by what a user might
/// remember it by: a substring of its title, of what was asked — which a
/// titled row no longer shows, but which is what the user typed
/// (`docs/screen/thread-title.md`) — or of the branch; the start
/// of its id, from [`RESUME_ID_QUERY_MIN`] characters — a run of hex digits
/// inside one is chance; or a substring of its directory past the `shared`
/// components every listed row's directory begins with, which set no row
/// apart.
pub(super) fn matches_query(session: &SessionSummary, query: &str, shared: usize) -> bool {
    let has = |field: &str| field.to_lowercase().contains(query);
    let own_dir: PathBuf = Path::new(&session.cwd).components().skip(shared).collect();
    session.title.as_deref().is_some_and(has)
        || has(&session.preview)
        || session.branch.as_deref().is_some_and(has)
        || (query.chars().count() >= RESUME_ID_QUERY_MIN
            && session.id.to_lowercase().starts_with(query))
        || has(&own_dir.to_string_lossy())
}

/// How many rows PageUp/PageDown move the `/resume` picker until the
/// boundary has measured its list ([`ResumePicker::page`]): the tool view's
/// page stride.
const RESUME_PAGE: usize = TOOL_VIEW_PAGE;

impl App {
    /// Open the `/resume` picker over `sessions` (the boundary's scan of the
    /// sessions dir, newest first) — swaps to [`View::ResumePicker`] on the
    /// alternate screen. `cwd` (the meta-line format) seeds the default `Cwd`
    /// filter. Any `?` band or in-flight backtrack gesture is abandoned, like
    /// the Ctrl+O toggle. See `docs/sessions/resume.md`.
    pub fn open_resume_picker(&mut self, mut sessions: Vec<SessionSummary>, cwd: String) {
        self.omit_live_chats(&mut sessions);
        self.shortcuts_open = false;
        self.backtrack = Backtrack::default();
        self.resume_picker = Some(ResumePicker {
            sessions,
            cwd,
            page: RESUME_PAGE,
            ..ResumePicker::default()
        });
        self.view = View::ResumePicker;
    }

    /// Dismiss the `/resume` picker (Esc/Ctrl+C, a failed load, or right
    /// after a successful one): back to the conversation view. The loop
    /// leaves the alternate screen and repaints, the Ctrl+O return.
    pub fn close_resume_picker(&mut self) {
        self.resume_picker = None;
        self.view = View::Conversation;
    }

    /// Install a loaded session as the conversation — the `/resume` swap.
    /// The `/clear` reset shape (`clear_conversation`: wipe the streaming
    /// buffer/tool/status, drain the queue into discarded images) with
    /// `items` as the new history, and the picker closed. A turn can't be
    /// *active* here (`/resume` is rejected mid-task) — the wipes are
    /// belt-and-braces. The composer draft, its attachments, and the ↑-recall
    /// history survive, like `/clear`. See `docs/sessions/resume.md`.
    ///
    pub fn load_session(&mut self, items: Vec<HistoryItem>) {
        self.clear_conversation();
        self.history = items;
        // The task list comes back with the conversation: the last task
        // record's snapshot is the state it had (docs/tools/task-tools.md).
        self.reset_tasks_from_history();
        // A rollout cut short mid-turn ends with its user message; that tail
        // belongs to the resumed conversation, not to any new turn — fence it
        // off from the interrupt-undo (docs/input/interrupt.md).
        self.undo_floor = self.history.len();
        // The gauge re-seats on the loaded conversation (docs/context/compact.md).
        self.refresh_context_used();
        self.close_resume_picker();
    }

    /// Keys while the `/resume` session picker is showing: ↑/↓ (or the
    /// composer's Ctrl+P/Ctrl+N) move the highlight, wrapping at the ends,
    /// PageUp/PageDown jump by a page ([`ResumePicker::page`], clamped), Home/End jump to
    /// the ends, Enter resumes the highlighted session, and Esc clears a
    /// non-empty search — keeping the highlighted session highlighted —
    /// before it closes anything. Any plain printable character types into
    /// the search (Backspace pops): navigation lives on the non-printable
    /// keys. Ctrl+O switches the rows between two lines and one
    /// ([`ResumeDensity`]), Ctrl+E expands the highlighted session — whose
    /// latest messages, when it moves to one not read yet, are asked for
    /// ([`Action::LoadResumeExcerpt`]) — and Ctrl+T opens its whole
    /// conversation in the transcript preview, whose keys are its own
    /// ([`Action::LoadResumeTranscript`]); Ctrl+C is handled globally in
    /// [`on_key`] (close).
    ///
    /// [`on_key`]: App::on_key
    pub(super) fn on_key_resume_picker(&mut self, key: KeyEvent) -> Action {
        // Another keyboard can start a turn under this terminal's picker.
        // Recheck before both the list and preview paths, before even
        // moving an archived file back into place.
        if key.code == KeyCode::Enter && self.turn_active() {
            self.set_resume_picker_error(RESUME_BUSY_NOTICE);
            return Action::None;
        }
        let Some(picker) = self.resume_picker.as_mut() else {
            return Action::None;
        };
        // A notice shows until the next key, which then does its own work.
        picker.notice = None;
        if picker.preview.is_some() {
            return Self::on_key_resume_preview(picker, key);
        }
        let len = picker.matches().len();
        let last = len.saturating_sub(1);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let archived = picker.status == ResumeStatus::Archived;
        match key.code {
            KeyCode::Up => picker.selected = wrap_step(picker.selected, len, -1),
            KeyCode::Down => picker.selected = wrap_step(picker.selected, len, 1),
            KeyCode::Char('p') if ctrl => picker.selected = wrap_step(picker.selected, len, -1),
            KeyCode::Char('n') if ctrl => picker.selected = wrap_step(picker.selected, len, 1),
            KeyCode::Char('o') if ctrl => {
                picker.density = picker.density.toggled();
                return Action::SaveResumeDensity(picker.density);
            }
            KeyCode::Char('e') if ctrl => picker.expanded = !picker.expanded,
            // Ctrl+T shows the highlighted session's whole conversation; the
            // boundary reads and renders it.
            KeyCode::Char('t') if ctrl => {
                if let Some(selected) = picker.matches().get(picker.selected) {
                    let path = selected.path.clone();
                    picker.preview = Some(ResumePreview::loading(path.clone()));
                    return Action::LoadResumeTranscript(path);
                }
            }
            // Ctrl+A puts the highlighted session away, or, under Archived,
            // back; the boundary moves the file.
            KeyCode::Char('a') if ctrl => {
                if let Some(selected) = picker.matches().get(picker.selected) {
                    let path = selected.path.clone();
                    return if archived {
                        Action::UnarchiveSession {
                            path,
                            resume: false,
                        }
                    } else {
                        Action::ArchiveSession(path)
                    };
                }
            }
            KeyCode::PageUp => picker.selected = picker.selected.saturating_sub(picker.page.max(1)),
            KeyCode::PageDown => picker.selected = (picker.selected + picker.page.max(1)).min(last),
            KeyCode::Home => picker.selected = 0,
            KeyCode::End => picker.selected = last,
            KeyCode::Enter => {
                // Resume the highlighted (filtered) row — an archived one
                // once it is back; an empty list has nothing to resume and
                // the picker stays up.
                if let Some(selected) = picker.matches().get(picker.selected) {
                    let path = selected.path.clone();
                    return if archived {
                        Action::UnarchiveSession { path, resume: true }
                    } else {
                        Action::ResumeSession(path)
                    };
                }
            }
            KeyCode::Esc => {
                if picker.query.is_empty() {
                    self.close_resume_picker();
                    return Action::CloseResumePicker;
                }
                // Esc clears the search first — the next Esc closes — and
                // the session it had found stays the highlighted one.
                let found = picker
                    .matches()
                    .get(picker.selected)
                    .map(|session| session.path.clone());
                picker.query.clear();
                picker.selected = found
                    .and_then(|path| {
                        picker
                            .matches()
                            .iter()
                            .position(|session| session.path == path)
                    })
                    .unwrap_or(0);
            }
            KeyCode::Backspace => {
                picker.query.pop();
                picker.selected = 0;
            }
            // The Filter/Status/Sort toolbar: Tab moves the focus round the
            // three controls (BackTab the other way), and ←/→ step the
            // focused control's value, reseating the selection like a query
            // edit (the rows re-derive).
            KeyCode::Tab => picker.focus = picker.focus.step(1),
            KeyCode::BackTab => picker.focus = picker.focus.step(-1),
            KeyCode::Left | KeyCode::Right => {
                match picker.focus {
                    ResumeControl::Filter => picker.step_filter(key.code == KeyCode::Right),
                    ResumeControl::Status => {
                        picker.status = match picker.status {
                            ResumeStatus::Active => ResumeStatus::Archived,
                            ResumeStatus::Archived => ResumeStatus::Active,
                        };
                        // The archive is read the first time it is shown.
                        if picker.status == ResumeStatus::Archived && !picker.archive_asked {
                            picker.archive_asked = true;
                            picker.selected = 0;
                            return Action::ListArchivedSessions;
                        }
                    }
                    ResumeControl::Sort => {
                        picker.sort = match picker.sort {
                            ResumeSort::Updated => ResumeSort::Created,
                            ResumeSort::Created => ResumeSort::Updated,
                        };
                    }
                }
                picker.selected = 0;
            }
            // Plain printable characters are search input, never navigation
            // (so `q`/`j`/`k` filter instead of closing/moving).
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                picker.query.push(c);
                picker.selected = 0;
            }
            _ => {}
        }
        self.resume_excerpt_request()
            .map_or(Action::None, Action::LoadResumeExcerpt)
    }

    /// Keys while the `/resume` picker's transcript preview is up: the
    /// transcript pager's scroll set and ←/→ entry steps, once there is a
    /// transcript to move over; Enter resumes the session shown (an archived
    /// one put back first, as from its row); Esc, `q` or Ctrl+T go back to
    /// the list as it was. Everything else — typing, the row keys — rests.
    fn on_key_resume_preview(picker: &mut ResumePicker, key: KeyEvent) -> Action {
        let Some(preview) = picker.preview.as_mut() else {
            return Action::None;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => picker.preview = None,
            KeyCode::Char('q') if !ctrl => picker.preview = None,
            KeyCode::Char('t') if ctrl => picker.preview = None,
            KeyCode::Enter => {
                let path = preview.path.clone();
                let archived = picker
                    .sessions
                    .iter()
                    .any(|session| session.path == path && session.archived);
                return if archived {
                    Action::UnarchiveSession { path, resume: true }
                } else {
                    Action::ResumeSession(path)
                };
            }
            code => preview.scroll_by_key(code),
        }
        Action::None
    }

    /// The boundary read and rendered the session at `path` for the
    /// transcript preview — or could not read it (`state`). Applied, and
    /// `true`, when that is the session previewed: an answer for anything
    /// else (a preview or picker closed since) is dropped, and the boundary
    /// lets the rows it rendered go.
    pub fn set_resume_preview(&mut self, path: &Path, state: ResumePreviewState) -> bool {
        let Some(preview) = self
            .resume_picker
            .as_mut()
            .and_then(|picker| picker.preview.as_mut())
            .filter(|preview| preview.path == path)
        else {
            return false;
        };
        preview.state = state;
        true
    }

    /// Resolve the transcript preview's waiting moves, oldest first, against
    /// the rows its entries start on (`rows`, ascending) and its scroll
    /// ceiling (`max`) — the draw's call, before
    /// [`settle_resume_preview_scroll`](Self::settle_resume_preview_scroll),
    /// with the transcript as built: the Ctrl+O pager's rule
    /// ([`resolve_tool_moves`](Self::resolve_tool_moves)).
    pub fn resolve_resume_preview_moves(&mut self, rows: &[usize], max: usize) {
        if let Some(preview) = self
            .resume_picker
            .as_mut()
            .and_then(|picker| picker.preview.as_mut())
        {
            let waiting = std::mem::take(&mut preview.moves);
            replay_moves(waiting, &mut preview.scroll, &mut preview.follow, rows, max);
        }
    }

    /// How many sessions PageUp/PageDown move the picker: what its list
    /// shows at once, which the boundary measures at each draw.
    pub fn set_resume_page(&mut self, page: usize) {
        if let Some(picker) = self.resume_picker.as_mut() {
            picker.page = page.max(1);
        }
    }

    /// Settle the transcript preview's window for a draw whose scroll
    /// ceiling is `max`: on (or past) the end it sits on the end, else it is
    /// capped to `max` ([`settle_tool_scroll`](Self::settle_tool_scroll)).
    pub fn settle_resume_preview_scroll(&mut self, max: usize) {
        if let Some(preview) = self
            .resume_picker
            .as_mut()
            .and_then(|picker| picker.preview.as_mut())
        {
            settle_window(&mut preview.scroll, &mut preview.follow, max);
        }
    }

    /// The session file the expanded `/resume` row needs read next, marked as
    /// being read: the highlighted one, when the row is expanded, nothing of
    /// it has been read yet and no other read is out — else `None`. The keys
    /// ask this themselves ([`Action::LoadResumeExcerpt`]); the boundary asks
    /// after a paste, which can move the highlight too.
    pub fn resume_excerpt_request(&mut self) -> Option<PathBuf> {
        let picker = self.resume_picker.as_mut()?;
        if !picker.expanded || picker.reading.is_some() {
            return None;
        }
        let path = picker.matches().get(picker.selected)?.path.clone();
        if picker.excerpts.contains_key(&path) {
            return None;
        }
        picker.reading = Some(path.clone());
        Some(path)
    }

    /// The boundary read the latest messages of the session at `path`: kept
    /// when that is the read out, then the next read to start handed back —
    /// the highlight may have moved on meanwhile
    /// ([`resume_excerpt_request`]). An answer for anything else, a stray
    /// path or a picker closed since, is dropped.
    ///
    /// [`resume_excerpt_request`]: App::resume_excerpt_request
    pub fn set_resume_excerpt(&mut self, path: &Path, excerpt: ResumeExcerpt) -> Option<PathBuf> {
        let picker = self.resume_picker.as_mut()?;
        if picker.reading.as_deref() != Some(path) {
            return None;
        }
        picker.reading = None;
        picker.excerpts.insert(path.to_path_buf(), excerpt);
        self.resume_excerpt_request()
    }

    /// The boundary moved the session file at `from` to `to`: put away in
    /// the `archived/` folder (`archived`) or back in its dated one. The
    /// session changes lists under its new path and takes what was read of
    /// it along, the search line says where it went, by its title, until the
    /// next key ([`ResumePicker::notice`]); the highlight keeps its row,
    /// clamped to the list, and the
    /// read the expanded row needs next is handed back
    /// ([`resume_excerpt_request`]). A read still out for the old path is
    /// let go, its answer dropped. A path the picker doesn't list changes
    /// nothing.
    ///
    /// [`resume_excerpt_request`]: App::resume_excerpt_request
    pub fn session_moved(&mut self, from: &Path, to: PathBuf, archived: bool) -> Option<PathBuf> {
        let picker = self.resume_picker.as_mut()?;
        let session = picker
            .sessions
            .iter_mut()
            .find(|session| session.path == from)?;
        session.path.clone_from(&to);
        session.archived = archived;
        let done = if archived { "Archived" } else { "Restored" };
        picker.notice = Some(ResumeNotice {
            text: format!("{done} “{}”", session.name()),
            failed: false,
        });
        if let Some(excerpt) = picker.excerpts.remove(from) {
            picker.excerpts.insert(to, excerpt);
        }
        if picker.reading.as_deref() == Some(from) {
            picker.reading = None;
        }
        picker.selected = picker
            .selected
            .min(picker.matches().len().saturating_sub(1));
        self.resume_excerpt_request()
    }

    /// The boundary listed the sessions root's archive
    /// ([`Action::ListArchivedSessions`]) at `scanned_at` (Unix seconds):
    /// the sessions join the picker, their ages moved back to the open's
    /// scan ([`ResumePicker::now`]), which every other age counts from — one
    /// touched since is `now` — and one the picker already has, put away
    /// from it before the archive was listed, is not listed twice. Returns
    /// the session the expanded row needs read next, if any. Nothing when
    /// the picker has closed.
    pub fn set_archived_sessions(
        &mut self,
        sessions: Vec<SessionSummary>,
        scanned_at: i64,
    ) -> Option<PathBuf> {
        let picker = self.resume_picker.as_mut()?;
        let later = u64::try_from(scanned_at.saturating_sub(picker.now)).unwrap_or(0);
        for mut session in sessions {
            if picker
                .sessions
                .iter()
                .any(|known| known.path == session.path)
            {
                continue;
            }
            session.updated_secs = session.updated_secs.saturating_sub(later);
            session.created_secs = session.created_secs.saturating_sub(later);
            picker.sessions.push(session);
        }
        self.resume_excerpt_request()
    }

    /// The boundary could not archive or restore a session: say why in the
    /// picker, in the search line's place, until the next key. Nothing when
    /// the picker has closed.
    pub fn set_resume_picker_error(&mut self, message: &str) {
        if let Some(picker) = self.resume_picker.as_mut() {
            picker.notice = Some(ResumeNotice {
                text: message.to_string(),
                failed: true,
            });
        }
    }

    /// A bracketed paste while the `/resume` picker is up: the text joins the
    /// type-to-search query, whitespace runs collapsed to single spaces (so a
    /// multiline paste stays one query), a non-empty query gaining a
    /// separating space, and a whitespace-only paste ignored. Reseats the
    /// selection like typed input. Nothing while the transcript preview is
    /// up: it has no search.
    pub fn paste_into_resume_search(&mut self, pasted: &str) {
        let flat = pasted.split_whitespace().collect::<Vec<_>>().join(" ");
        if flat.is_empty() {
            return;
        }
        // The preview has no search: a paste there goes nowhere.
        let Some(picker) = self
            .resume_picker
            .as_mut()
            .filter(|picker| picker.preview.is_none())
        else {
            return;
        };
        if !picker.query.is_empty() {
            picker.query.push(' ');
        }
        picker.query.push_str(&flat);
        picker.selected = 0;
    }
}
