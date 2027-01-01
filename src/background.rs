//! Background shell processes — the boundary registry behind
//! `run_in_background`, Ctrl+B, and the ↓ manager (see `docs/tools/background.md`).
//!
//! A [`BackgroundRegistry`] is a cloneable handle shared by the event loop,
//! the model-tool executor ([`crate::llm::exec`]), and the `!` shell runner
//! (`main.rs`). Launching (or adopting, for Ctrl+B) a command spawns a
//! **monitor thread** that owns the child: it merges the stdout/stderr pipes
//! in arrival order, streams completed lines — folded the way a terminal
//! would show them ([`crate::pty::fold`]) — as [`BgEvent::Output`], tees
//! every byte to the task's `{id}.output` file under the session's `tasks`
//! directory ([`crate::scratchpad::tasks_dir`], so the model can `read` interim
//! output), and reports [`BgEvent::Exited`] when the child dies. A monitor
//! looks less often the longer its shell stays quiet
//! (`docs/performance/idle-cpu.md`).
//! Events ride their own tokio channel — a dedicated `select!` source —
//! because background shells outlive turns: the reply channel is swapped on
//! every interrupt/`/clear`, and these events must survive that.
//!
//! Boundary code like `term.rs`: the process/file I/O is verified by the
//! process-spawning tests below (real `sh`, like `llm::exec`'s) and
//! `scripts/smoke.sh`; the pure state it feeds lives in [`crate::app`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
#[cfg(unix)]
use std::process::Command;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::Waker;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedSender;

use crate::agents::AgentStatus;
use crate::app::BgKind;
use crate::pty::keys::InputChunk;
use crate::pty::session::{Finish, SessionIo};
use crate::stream::CancelToken;
#[cfg(unix)]
use crate::subprocess::{Over, forward_terminal};
use crate::subprocess::{ShellChild, read_output, rest_of_output};
use crate::wake::{Armed, Wakes};

/// Where a background shell was launched from, when not the main
/// conversation: the launching **subagent**'s registry id (so the boundary
/// can route the completion note back into that agent's running loop) and
/// its type label (for display — the `from the {type} agent` both the
/// manager and the notice cell say). `None` everywhere = the main
/// conversation, the pre-feature shape. See `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgOrigin {
    /// The launching subagent's registry id (`a7k2m9x4q`).
    pub agent_id: String,
    /// Its subagent type (`general-purpose`, `explore`).
    pub agent_type: String,
}

/// What the registry reports to the event loop about its shells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BgEvent {
    /// A shell was launched (or adopted via Ctrl+B) and is now running.
    Started {
        id: String,
        command: String,
        /// The model-supplied `description` argument, if any.
        description: Option<String>,
        /// Whether the model launched it — its completion auto-starts a
        /// follow-up turn (`docs/tools/background.md`).
        from_model: bool,
        /// The launching subagent, when one did (`None` = the main
        /// conversation).
        origin: Option<BgOrigin>,
        /// When the command started, which its runtime counts from. Well
        /// before this event for one that ran in the foreground first.
        started: std::time::Instant,
    },
    /// A running shell's completed lines — folded the way a terminal shows
    /// them, so a `\r` progress bar arrives once, finished, with no escapes
    /// (`docs/tools/interactive-shell.md`); a line too long to hold arrives in
    /// parts, and the one a command left unfinished at its exit.
    Output { id: String, chunk: String },
    /// A **TTY session's** screen as it now stands — the whole of it, not a
    /// delta: the ↓ manager shows what a terminal would
    /// (`docs/tools/interactive-shell.md`). Sent throttled while output flows, and
    /// once more when it goes quiet.
    Screen { id: String, text: String },
    /// The shell exited: its `code` (`None` when a signal killed it),
    /// whether it was stopped — by whom, [`BackgroundRegistry::ended`] says —
    /// and whether the conversation it belongs to already **observed** the
    /// exit — a call of its own reported it — in which case no completion
    /// notice is owed (`docs/tools/bash-tools.md` *One notice per exit*).
    Exited {
        id: String,
        code: Option<i32>,
        killed: bool,
        observed: bool,
    },
    /// A TTY session nobody is waiting on stopped to **ask for input** the
    /// model does not know of — quiet for [`WAITING_NOTICE_QUIET`] at a prompt
    /// printed since it last looked, or in a read of its terminal — and runs
    /// on (`docs/tools/bash-tools.md`). Sent once, and not again until the model
    /// has looked at the session ([`SessionIo::take_unseen_prompt`]).
    Waiting { id: String },
}

/// A successfully launched background task, for the model-facing tool result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchedTask {
    /// The task id (`bvyo7tkbe`, …) — internal only; the launch text names
    /// the shell by its interim-output path instead.
    pub id: String,
    /// Where the interim output streams — the model can `read` it mid-run.
    pub output_path: PathBuf,
}

/// A command its foreground runner hands over mid-run
/// ([`BackgroundRegistry::adopt`]).
#[derive(Debug)]
pub struct Handoff {
    /// The running process, its pipes already taken by the runner's readers.
    pub child: ShellChild,
    /// Where those readers send what they read. They keep feeding it and end
    /// at EOF on their own.
    pub chunk_rx: mpsc::Receiver<Vec<u8>>,
    /// What the runner has read of the output so far.
    pub prior: Vec<u8>,
    /// When the command started: its runtime counts from there, not from the
    /// hand-over.
    pub started: std::time::Instant,
}

/// A launched TTY session: the task, and the session state its launching
/// call waits on — handed over directly, so the call never has to find it in
/// the registry (where a command that already exited may be gone).
#[derive(Debug)]
pub struct TtyLaunch {
    pub task: LaunchedTask,
    pub io: Arc<SessionIo>,
}

/// Why [`BackgroundRegistry::launch_tty`] started no session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TtyLaunchError {
    /// No terminal could be given to the command here — off Unix, or neither
    /// `setsid` nor the helper can make one its controlling terminal. The
    /// caller runs it on a pipe instead (`docs/tools/bash-tools.md`).
    NoTerminal(String),
    /// A session could have been started and was not: the model-facing
    /// reason (too many already running, listed).
    Refused(String),
}

/// [`BackgroundRegistry::register`]'s result — the task and, for a TTY
/// launch, the session state its launching call can wait on directly.
struct Registered {
    task: LaunchedTask,
    #[cfg(unix)]
    io: Arc<SessionIo>,
}

/// A completed shell's model-facing note on the registry's notice board,
/// waiting to be delivered: the event loop posts one the moment it handles a
/// shell's `Exited` event, and the **in-flight agent** takes the board before
/// each of its rounds — so a `kill`ed server is known to the model within the
/// same turn — while notes still on the board at a turn boundary (the model
/// never saw them) drive the automatic follow-up turn instead. See
/// `docs/tools/background.md`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PendingNotice {
    /// The note's number on the board, in posting order — what the in-flight
    /// agent's delivery echo names ([`StreamEvent::NoticeDelivered`]), so the
    /// loop records the held notice cell exactly where the model reads it
    /// (`docs/tools/background.md`).
    ///
    /// [`StreamEvent::NoticeDelivered`]: crate::stream::StreamEvent::NoticeDelivered
    pub seq: u64,
    /// The full context note (`BgCompletion::context_text` — the same text
    /// the settled notice replays into every later turn's derived context).
    pub context: String,
    /// Whether the model launched the shell (an untaken note from one is what
    /// warrants the automatic follow-up turn).
    pub from_model: bool,
    /// The subagent whose completion this is — `None` for anything else.
    /// What an `agentoutput` report retracts by, when it hands the lead the
    /// same answer first (`docs/agents/agent-tools.md` *One notice per answer*).
    pub agent: Option<String>,
    /// The session whose exit — or whose prompt — this note reports. What a
    /// companion call that reports the same first takes it back by
    /// (`docs/tools/bash-tools.md` *One notice per exit*).
    pub shell: Option<String>,
    /// The subagent whose run this note says the user started again —
    /// `None` for anything else. Kept apart from [`agent`](Self::agent):
    /// the note is stale once the lead is handed **that** run's end, while a
    /// report of the run before it leaves it be (`docs/agents/agent-tools.md` *A
    /// resume is news when it starts*).
    pub resumed: Option<String>,
    /// For an agent's note — [`agent`](Self::agent) or
    /// [`resumed`](Self::resumed) — the run it is about: the run a
    /// completion ends, or the run a resume starts. A report covers one run,
    /// so it takes back that run's completion and hands the earlier ones
    /// back to carry (`docs/agents/agent-tools.md` *One notice per answer*).
    pub run: Option<u64>,
    /// What the note says is over, for auto mode's reviewer.
    pub ended: Option<Ended>,
}

impl PendingNotice {
    /// What the model calls what the note is about.
    #[must_use]
    pub fn about(&self) -> Option<&str> {
        let about = [&self.shell, &self.agent, &self.resumed];
        about.into_iter().find_map(Option::as_deref)
    }
}

/// A note for the model, and what it says is over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    pub ended: Option<Ended>,
}

impl From<String> for Note {
    fn from(text: String) -> Self {
        Self { text, ended: None }
    }
}

impl From<&str> for Note {
    fn from(text: &str) -> Self {
        text.to_string().into()
    }
}

/// What a note says is over, and how it went: the app's own word, which is all
/// that auto mode's reviewer is told of the note
/// (`docs/tools/permissions.md` *The session so far*).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// What the notice calls it: a command nobody described, by its text.
    pub what: String,
    pub how: Ending,
}

/// How work ended that went on without the call that began it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// A command, or a call an MCP server kept as a task.
    Work {
        kind: BgKind,
        code: Option<i32>,
        stopper: Option<Stopper>,
    },
    /// A subagent's run.
    Agent(AgentStatus),
    /// That run is over, and the user has started the subagent's next.
    Resumed,
}

/// An exit no call reported — the monitor finalized it with nobody waiting,
/// or the call that was waiting reported something else — whose note may not
/// have reached a model yet. Kept, with the session's output, until that note
/// is read or a companion call naming the session reports the exit itself
/// ([`BackgroundRegistry::claim_exit`], `docs/tools/bash-tools.md` *One notice per
/// exit*): the session can end while the model is writing a call to it, and
/// the call would otherwise answer that nothing by its id exists.
struct UnreadExit {
    io: Arc<SessionIo>,
    command: String,
    code: Option<i32>,
    stopper: Option<Stopper>,
    /// The subagent that launched the session — `None` for the lead — whose
    /// queue the note is bound for until the loop posts or routes it.
    owner: Option<String>,
    note: ExitNote,
}

impl UnreadExit {
    /// Is the note `caller`'s to take back — its reader's? One unposted is
    /// bound for the launcher's queue; one posted sits on the lead's board.
    /// Anyone else claiming it would leave its reader never hearing how the
    /// command ended.
    fn claimable_by(&self, caller: Option<&str>) -> bool {
        match self.note {
            ExitNote::Unposted => self.owner.as_deref() == caller,
            ExitNote::Posted(_) => caller.is_none(),
            ExitNote::Claimed => false,
        }
    }
}

/// Where an [`UnreadExit`]'s note is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExitNote {
    /// The event loop has not posted it yet.
    Unposted,
    /// On the board as this [`PendingNotice::seq`], unread.
    Posted(u64),
    /// A companion call reported the exit before the loop posted its note:
    /// none is owed.
    Claimed,
}

/// An exit a companion call reports in its own result
/// ([`BackgroundRegistry::claim_exit`]): the session's output, for the look
/// that covers the exit, and how it ended.
#[derive(Debug, Clone)]
pub struct ClaimedExit {
    pub io: Arc<SessionIo>,
    /// The command the session ran — what the call's header names.
    pub command: String,
    /// The exit code — `None` when a signal ended it.
    pub code: Option<i32>,
    /// Who stopped it, when somebody did.
    pub stopper: Option<Stopper>,
}

/// Who stopped a shell that did not end by itself: the first to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopper {
    /// The user: `x` in the ↓ manager, or the sweep of a `/clear` or a quit
    /// ([`BackgroundRegistry::kill`], [`BackgroundRegistry::kill_all`]).
    User,
    /// An agent, the lead or a subagent, with `bashkill`
    /// ([`BackgroundRegistry::stopping`]).
    Agent,
}

/// How a shell ended, in the words its notice and a companion call naming it
/// share: `completed (exit code 0)`, `failed (exit code 2)`, `was terminated
/// by a signal` (no code) — or who stopped it, which says more than any code.
#[must_use]
pub fn exit_outcome(code: Option<i32>, stopper: Option<Stopper>) -> String {
    match (stopper, code) {
        (Some(Stopper::User), _) => "was stopped by the user".to_string(),
        (Some(Stopper::Agent), _) => "was stopped by an agent".to_string(),
        (None, Some(0)) => "completed (exit code 0)".to_string(),
        (None, Some(code)) => format!("failed (exit code {code})"),
        (None, None) => "was terminated by a signal".to_string(),
    }
}

/// A session that ended, remembered so a companion call still naming it can
/// say how — and whose it was — when it has no exit of its own to claim
/// ([`BackgroundRegistry::ended`], `docs/tools/bash-tools.md` *One notice per
/// exit*): its note already read, or another conversation's to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedSession {
    /// The exit code — `None` when a signal ended it.
    pub code: Option<i32>,
    /// Who stopped it, when somebody did.
    pub stopper: Option<Stopper>,
    /// The conversations a call of their own told of the end (`Exit code: N`
    /// in a `bashwait`), a subagent by its id and the lead as `None`.
    pub told: Vec<Option<String>>,
    /// Whose note it is: the launching subagent's, or `None` — the lead's,
    /// which a launcher that could no longer hear it also leaves to.
    pub reader: Option<String>,
    /// Did something it started still run as it ended, and stop with it
    /// ([`SessionIo::stranded`])?
    pub stranded: bool,
}

impl EndedSession {
    /// Does `caller` have the session's end — from a call of its own, or from
    /// the note, which was its to read?
    #[must_use]
    pub fn reported_to(&self, caller: Option<&str>) -> bool {
        self.reader.as_deref() == caller || self.told.iter().any(|told| told.as_deref() == caller)
    }
}

/// How many [`EndedSession`]s the registry keeps — the newest, a few times
/// [`MAX_TTY_SESSIONS`]: any session a model still names is one it remembers.
const ENDED_SESSIONS_KEPT: usize = 64;

/// Whether a session's note is still owed as it goes to the launching
/// subagent's own queue ([`BackgroundRegistry::take_shell_notice`]).
#[derive(Debug)]
pub enum ShellNotice {
    /// A companion call already reported what the note says: none is owed.
    Covered,
    /// Owed — as this note number, from the board's own count (what the loop
    /// holds the notice cell by), with, for an exit, what a claim needs: both
    /// travel with the note so the launcher's own call can take it back from
    /// its queue.
    Owed { seq: u64, exit: Option<ClaimedExit> },
}

/// The base36 alphabet task ids are drawn from.
const TASK_ID_ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// A Claude-Code-style task id — a `b` prefix + 8 lowercase base36 chars
/// (`bvyo7tkbe`). Deterministic in `seed` (pure, so the format is testable);
/// the registry feeds it fresh entropy per launch and re-rolls the rare
/// collision. See `docs/tools/background.md`.
fn task_id(seed: u64) -> String {
    id_after('b', seed)
}

/// An id nobody has: `kind`'s letter and 8 characters drawn afresh, like a
/// shell's. `counter` keeps two drawn at once apart.
pub(crate) fn fresh_id(kind: char, counter: u64) -> String {
    id_after(kind, entropy_seed(counter))
}

fn id_after(kind: char, seed: u64) -> String {
    let mut mixed = splitmix64(seed);
    let mut id = String::with_capacity(9);
    id.push(kind);
    for _ in 0..8 {
        id.push(TASK_ID_ALPHABET[(mixed % 36) as usize] as char);
        mixed /= 36;
    }
    id
}

/// Fresh entropy for one id roll: wall-clock nanos ⊕ pid ⊕ the launch
/// counter — the `session_id` pattern (unique-enough, no rand dependency);
/// the counter keeps two rolls inside one clock tick apart, and
/// [`splitmix64`] makes them look unrelated.
fn entropy_seed(counter: u64) -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let folded = (nanos as u64) ^ ((nanos >> 64) as u64);
    folded ^ (u64::from(std::process::id()) << 32) ^ counter
}

/// SplitMix64 — the classic one-shot mixer: consecutive seeds (the launch
/// counter) come out looking unrelated, so ids never read as a sequence.
fn splitmix64(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// How often a monitor thread wakes to poll its child / kill flag when no
/// output is arriving, while a call waits on the session or it has just been
/// busy — short enough that exits and kills surface promptly, and that the
/// waiting call's probe and line mode are fresh ([`monitor_poll_interval`]).
const MONITOR_POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The longest a monitor sleeps between polls of a session left quiet
/// ([`monitor_poll_interval`]): how late, at worst, it sees what nothing
/// announces — an exit behind a process that still holds the command's
/// output, a terminal mode switched without a word.
const MONITOR_POLL_MAX: Duration = Duration::from_secs(1);

/// How long a monitor sleeps before it next polls a session that has been
/// quiet for `quiet` — `None` while a call waits on it
/// ([`SessionIo::unwatched_quiet`]): [`MONITOR_POLL_INTERVAL`] while a call
/// waits or right after output or input, then an eighth of the quiet so far,
/// at most [`MONITOR_POLL_MAX`]. Whatever comes due at a quiet of T — a
/// question's notice ([`WAITING_NOTICE_QUIET`]) — is seen by 9T/8, and a
/// server left running all day costs a wakeup a second, not fifty
/// (`docs/performance/idle-cpu.md`). Output and a call that begins to wait
/// wake the monitor whatever it last chose.
fn monitor_poll_interval(quiet: Option<Duration>) -> Duration {
    quiet.map_or(MONITOR_POLL_INTERVAL, |quiet| {
        (quiet / 8).clamp(MONITOR_POLL_INTERVAL, MONITOR_POLL_MAX)
    })
}

/// The quiet a monitor goes by ([`monitor_poll_interval`]) once something
/// other than output has woken it: no longer than since then.
fn quiet_since_woken(quiet: Option<Duration>, woken: Option<Duration>) -> Option<Duration> {
    quiet.map(|quiet| woken.map_or(quiet, |woken| quiet.min(woken)))
}

/// What wakes a monitor blocked on `chunks`, its session's output channel
/// ([`SessionIo::wake_monitor`]): an empty chunk — a knock, not output. The
/// reader sends one of its own as the terminal is let go of
/// ([`forward_terminal`]). Through a weak handle, so the channel still ends
/// with the reader holding the one sender; a knock that finds the reader
/// gone, or the monitor with output queued to fold (the channel full), is
/// not needed. Only a terminal session is knocked, so only Unix has one.
#[cfg(unix)]
fn monitor_knock(chunks: &Arc<mpsc::SyncSender<Vec<u8>>>) -> Box<dyn Fn() + Send + Sync> {
    let chunks = Arc::downgrade(chunks);
    Box::new(move || {
        if let Some(chunks) = chunks.upgrade() {
            let _ = chunks.try_send(Vec::new());
        }
    })
}

/// How long a background session must sit quiet at a prompt before the
/// model is told it waits ([`BgEvent::Waiting`]) — a pure wait's own
/// patience ([`crate::pty::settle::WAIT_PROMPT_QUIET`]): long enough that a
/// program pausing mid-output is not taken for one asking.
pub const WAITING_NOTICE_QUIET: Duration = crate::pty::settle::WAIT_PROMPT_QUIET;

/// One registered task, as the shared state sees it (the child itself is
/// owned by its monitor thread).
struct Task {
    /// The child's process-group id (== its pid — it leads its own group), so
    /// a kill reaps the whole tree, exactly like `llm::exec`'s group kill.
    #[cfg(unix)]
    pgid: u32,
    /// The Windows tree's live stop handle, not a reusable process ID.
    #[cfg(windows)]
    job: Arc<windows_spawn::Job>,
    /// Tripped by [`BackgroundRegistry::kill`]; the monitor polls it and
    /// kills the group — the portable path beside the direct unix group kill.
    kill: CancelToken,
    /// Who asked it to stop first, set before the process dies, so its exit
    /// reads as a stop, not a failure.
    stopper: Option<Stopper>,
    /// The conversations whose calls told their model that it is over
    /// ([`Joined::tell_exit`]): the one it belongs to is owed no note.
    told: Vec<Option<String>>,
    /// The process has exited — its exit waiting to be finalized by a
    /// `bash_session` call — so no kill may target the (reusable) group id.
    exited: bool,
    /// What the monitor and the model's calls share: both views of the
    /// output, and the exit handshake (`pty::session`).
    io: Arc<SessionIo>,
    /// A TTY session's writer — the only way input reaches its terminal.
    /// `None` for a pipe task, whose stdin is `/dev/null`.
    input: Option<mpsc::Sender<WriteOp>>,
    /// A TTY session's terminal (a handle on its master), kept to read the
    /// program's [`LineMode`](crate::pty::spawn::LineMode) — whether what the
    /// model typed has reached it yet. Shared with whoever needs it past the
    /// registry lock, which a handle of their own could be refused.
    #[cfg(unix)]
    terminal: Option<Arc<File>>,
    /// How much of a line, in bytes, has been typed into a TTY session with
    /// no Enter after it, while its terminal keeps whole lines
    /// (`pty::keys::cut_long_lines`).
    #[cfg(unix)]
    on_line: usize,
    /// The launch facts, kept for an announcement made later (a `tty` call
    /// announces its session only once it outlives the call).
    launch: Launch,
}

impl Task {
    /// `chunks` as this session's terminal can take them: while it keeps
    /// whole lines it has room for only so much of one
    /// (`pty::keys::cut_long_lines`).
    #[cfg(unix)]
    fn cut_long_lines(&mut self, chunks: Vec<InputChunk>) -> Vec<InputChunk> {
        let mode = self
            .terminal
            .as_deref()
            .and_then(crate::pty::spawn::line_mode);
        if mode.is_some_and(|mode| mode.canonical) {
            crate::pty::keys::cut_long_lines(chunks, &mut self.on_line)
        } else {
            self.on_line = 0;
            chunks
        }
    }

    /// Where a stop request for this task goes — taken under the registry
    /// lock and carried out after it is let go.
    fn stop_target(&self) -> StopTarget {
        #[cfg(unix)]
        {
            match &self.terminal {
                Some(terminal) => StopTarget::Session {
                    sid: self.pgid,
                    terminal: Arc::clone(terminal),
                },
                None => StopTarget::Group(self.pgid),
            }
        }
        #[cfg(windows)]
        {
            StopTarget::Job(Arc::clone(&self.job))
        }
    }
}

/// Where a stop goes ([`BackgroundRegistry::kill`]).
enum StopTarget {
    /// A pipe task: the process group it leads, and with a kill what else
    /// runs in its session.
    #[cfg(unix)]
    Group(u32),
    /// A TTY session and a reference to its terminal while the stop runs.
    #[cfg(unix)]
    Session { sid: u32, terminal: Arc<File> },
    /// A captured Windows process tree.
    #[cfg(windows)]
    Job(Arc<windows_spawn::Job>),
}

impl StopTarget {
    #[cfg(unix)]
    fn signal(&self, signal: &str) {
        match self {
            Self::Group(pgid) => signal_group(*pgid, signal),
            Self::Session { sid, terminal } => signal_session(*sid, terminal, signal),
        }
    }

    fn kill(&self) {
        match self {
            #[cfg(unix)]
            Self::Group(leader) | Self::Session { sid: leader, .. } => {
                crate::subprocess::kill_whole_session(*leader);
            }
            #[cfg(windows)]
            Self::Job(job) => {
                let _ = job.terminate(1);
            }
        }
    }
}

/// What a [`BgEvent::Started`] says about a task.
#[derive(Clone)]
struct Launch {
    command: String,
    description: Option<String>,
    from_model: bool,
    origin: Option<BgOrigin>,
    /// When the command started: how long the ↓ manager and `bashlist` say
    /// it has run.
    started: std::time::Instant,
}

/// One write to a TTY session's terminal: bytes as they are (the terminal's
/// query replies), or a call's keys — typed the way a person types them
/// ([`type_keys`]), the session told once they are out
/// ([`SessionIo::typed`]).
#[derive(Debug)]
enum WriteOp {
    #[cfg(unix)]
    Bytes(Vec<u8>),
    #[cfg(unix)]
    Keys(Typing),
}

/// Keys a call typed, on their way to the program: still being typed for the
/// session ([`SessionIo::typing`]) until this is dropped — typed, or never to
/// be, with the terminal gone.
#[cfg(unix)]
#[derive(Debug)]
struct Typing {
    chunks: Vec<InputChunk>,
    io: Arc<SessionIo>,
}

#[cfg(unix)]
impl Typing {
    fn new(chunks: Vec<InputChunk>, io: Arc<SessionIo>) -> Self {
        io.typing();
        Self { chunks, io }
    }
}

#[cfg(unix)]
impl Drop for Typing {
    fn drop(&mut self) {
        self.io.typed();
    }
}

/// The most TTY sessions that may run at once. One more is refused with the
/// list of the running ones, rather than letting forgotten REPLs pile up
/// unseen (`docs/tools/interactive-shell.md`).
pub const MAX_TTY_SESSIONS: usize = 16;

/// How often, at most, a TTY session's screen is sent to the ↓ manager while
/// output flows — it is re-sent whole each time, so a flood costs ten a
/// second, not one per chunk.
const SCREEN_EVENT_INTERVAL: Duration = Duration::from_millis(100);

/// A running session as the model-tool executor reaches it
/// ([`BackgroundRegistry::session`]).
#[derive(Clone)]
pub struct SessionHandle {
    /// The shared output views and exit handshake.
    pub io: Arc<SessionIo>,
    /// The command it runs — what a permission prompt and an error name.
    pub command: String,
}

impl std::fmt::Debug for SessionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionHandle")
            .field("command", &self.command)
            .finish_non_exhaustive()
    }
}

/// A call's place among those waiting on a session
/// ([`BackgroundRegistry::join`]), until it drops: an exit that lands
/// meanwhile is this call's to report.
pub struct Joined {
    registry: BackgroundRegistry,
    id: String,
    /// Whose call it is: a subagent's, by its id, or the lead's (`None`).
    caller: Option<String>,
    /// The shared output views and exit handshake.
    pub io: Arc<SessionIo>,
    /// The command it runs — what the call's header names.
    pub command: String,
}

impl Joined {
    /// The call's result says that the session is over — that it exited, or
    /// that the call stopped it — so the conversation it goes to is owed no
    /// note of that (`docs/tools/bash-tools.md` *One notice per exit*). Every
    /// other one still is.
    pub fn tell_exit(&self) {
        let mut inner = self.registry.inner.lock().expect("registry lock");
        if let Some(task) = inner.tasks.get_mut(&self.id) {
            task.told.push(self.caller.clone());
        }
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        self.registry.leave(&self.id, &self.io);
    }
}

struct Inner {
    /// The launch counter — mixed into each id roll's entropy seed so two
    /// launches inside one clock tick still differ.
    next_id: u64,
    tasks: HashMap<String, Task>,
    /// The Ctrl+B latch: the loop raises it while a foreground command runs;
    /// the runner's poll loop consumes it (see `docs/tools/background.md`).
    background_request: bool,
    /// The completion notice board (see [`PendingNotice`]).
    pending_notices: Vec<PendingNotice>,
    /// The last [`PendingNotice::seq`] handed out.
    notice_seq: u64,
    /// Notes a report took back off the board before any model read them
    /// ([`retract_agent_notice`](BackgroundRegistry::retract_agent_notice)):
    /// the cells the loop holds for them are not owed either
    /// ([`take_retracted`](BackgroundRegistry::take_retracted)). By number,
    /// so a retraction can only ever cost the note it took back.
    retracted: HashSet<u64>,
    /// Exits no call reported, by session id, until their notes are read
    /// (see [`UnreadExit`]).
    unread_exits: HashMap<String, UnreadExit>,
    /// The newest ended sessions, oldest first (see [`EndedSession`]).
    ended: VecDeque<(String, EndedSession)>,
    /// Where the `{id}.output` interim files live.
    dir: PathBuf,
}

impl Inner {
    /// Number a note and put it on the board — `notice` as its poster
    /// tagged it, its [`seq`](PendingNotice::seq) assigned here.
    fn push_notice(&mut self, mut notice: PendingNotice) -> u64 {
        self.notice_seq += 1;
        notice.seq = self.notice_seq;
        self.pending_notices.push(notice);
        self.notice_seq
    }

    /// Take every untaken note `matches` off the board, remembering each
    /// one's number as retracted. Whether any was there.
    fn retract(&mut self, matches: impl Fn(&PendingNotice) -> bool) -> bool {
        let before = self.pending_notices.len();
        let retracted = &mut self.retracted;
        self.pending_notices.retain(|notice| {
            let take = matches(notice);
            if take {
                retracted.insert(notice.seq);
            }
            !take
        });
        self.pending_notices.len() != before
    }

    /// Remember how session `id` ended, forgetting the oldest past
    /// [`ENDED_SESSIONS_KEPT`].
    fn remember_ended(&mut self, id: &str, ended: EndedSession) {
        if self.ended.len() == ENDED_SESSIONS_KEPT {
            self.ended.pop_front();
        }
        self.ended.push_back((id.to_string(), ended));
    }

    /// Drop session `id`, which has ended. What its exit is still owed is
    /// kept: a note, unless a call of the conversation it belongs to told it
    /// ([`Joined::tell_exit`]). Returns its `Exited`, to be sent once the lock
    /// is let go of; none when the event loop never knew of the session.
    fn finalize(&mut self, id: &str) -> Option<BgEvent> {
        let task = self.tasks.remove(id).filter(|task| task.io.announced())?;
        let code = task.io.exit().flatten();
        let stopper = task.stopper;
        let owner = task.launch.origin.map(|origin| origin.agent_id);
        let observed = task.told.contains(&owner);
        self.remember_ended(
            id,
            EndedSession {
                code,
                stopper,
                told: task.told,
                reader: owner.clone(),
                stranded: task.io.stranded(),
            },
        );
        if !observed {
            self.unread_exits.insert(
                id.to_string(),
                UnreadExit {
                    io: task.io,
                    command: task.launch.command,
                    code,
                    stopper,
                    owner,
                    note: ExitNote::Unposted,
                },
            );
        }
        Some(BgEvent::Exited {
            id: id.to_string(),
            code,
            killed: stopper.is_some(),
            observed,
        })
    }

    /// [`retract`](Self::retract) every note of session `id`'s.
    fn retract_shell(&mut self, id: &str) -> bool {
        self.retract(|notice| notice.shell.as_deref() == Some(id))
    }
}

/// The shared background-shell registry (see the module docs).
#[derive(Clone)]
pub struct BackgroundRegistry {
    inner: Arc<Mutex<Inner>>,
    events: UnboundedSender<BgEvent>,
    /// The terminal-detach helper (`crate::subprocess`), threaded from `main.rs`.
    /// The registry is the shell-infrastructure handle every runner already
    /// shares, so it also carries the helper: [`launch`] spawns through it,
    /// and the executor / `!` runner read it back via [`detach_helper`].
    ///
    /// [`launch`]: BackgroundRegistry::launch
    /// [`detach_helper`]: BackgroundRegistry::detach_helper
    detach: Option<PathBuf>,
    /// Whether a command may be given a terminal of its own — on by default
    /// (`docs/tools/bash-tools.md`); off, every command runs on a pipe
    /// ([`without_terminals`](BackgroundRegistry::without_terminals)).
    terminals: bool,
    /// The user's secrets (`docs/slash-commands/secrets.md`), when attached: what a task
    /// reports is redacted before it leaves the registry
    /// ([`with_secrets`](BackgroundRegistry::with_secrets)).
    secrets: Option<crate::secrets::SecretRegistry>,
    /// The session's subagents, when attached: a subagent's shell reports
    /// its exit to that agent's own queue, so that is where the agent's own
    /// call claims it ([`claim_exit`](BackgroundRegistry::claim_exit),
    /// [`with_agents`](BackgroundRegistry::with_agents)).
    agents: Option<crate::agents::AgentRegistry>,
    /// The wakers of the waits that end on the Ctrl+B latch, woken when it
    /// is raised ([`on_background_request`](BackgroundRegistry::on_background_request)).
    requests: Wakes,
    /// The wakers of the waits that end on a note going up on the board
    /// ([`on_notice`](BackgroundRegistry::on_notice)).
    notices: Wakes,
}

impl std::fmt::Debug for BackgroundRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackgroundRegistry").finish_non_exhaustive()
    }
}

impl BackgroundRegistry {
    /// A registry that reports on `events` and tees output files into `dir`
    /// (created lazily on the first launch; a failure just skips the file).
    #[must_use]
    pub fn new(events: UnboundedSender<BgEvent>, dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                next_id: 0,
                tasks: HashMap::new(),
                background_request: false,
                pending_notices: Vec::new(),
                notice_seq: 0,
                retracted: HashSet::new(),
                unread_exits: HashMap::new(),
                ended: VecDeque::new(),
                dir,
            })),
            events,
            detach: None,
            terminals: true,
            secrets: None,
            agents: None,
            requests: Wakes::default(),
            notices: Wakes::default(),
        }
    }

    /// Attach the user's secrets (`docs/slash-commands/secrets.md`): a task's command is
    /// kept redacted — the list, the manager and the notices read the
    /// placeholder the model wrote — and its output and screen are redacted
    /// on their way to the event loop.
    #[must_use]
    pub fn with_secrets(mut self, secrets: crate::secrets::SecretRegistry) -> Self {
        self.secrets = Some(secrets);
        self
    }

    /// Attach the session's subagents: a subagent's shell reports to that
    /// agent's own queue, so a claim by the agent finds its exit there
    /// ([`claim_exit`](Self::claim_exit), `docs/tools/bash-tools.md` *One notice
    /// per exit*).
    #[must_use]
    pub fn with_agents(mut self, agents: crate::agents::AgentRegistry) -> Self {
        self.agents = Some(agents);
        self
    }

    /// The attached secrets — the shell-infrastructure handle every runner
    /// already shares carries them the way it carries the detach helper, so
    /// the executor, the `!` runner and every backend build reach the one
    /// store (`docs/slash-commands/secrets.md`).
    #[must_use]
    pub fn secrets(&self) -> Option<&crate::secrets::SecretRegistry> {
        self.secrets.as_ref()
    }

    /// `text` with the attached secrets' values redacted — itself without.
    fn redact(&self, text: String) -> String {
        match &self.secrets {
            Some(secrets) => secrets.redact(&text),
            None => text,
        }
    }

    /// A registry that gives no command a terminal: every command runs on a
    /// pipe, as it did before a terminal was the default
    /// (`docs/tools/bash-tools.md`) — for an embedder that wants that, and the
    /// fallback's own tests. [`launch_tty`](Self::launch_tty) then answers
    /// [`TtyLaunchError::NoTerminal`].
    #[must_use]
    pub fn without_terminals(mut self) -> Self {
        self.terminals = false;
        self
    }

    /// Install the terminal-detach helper — the TUI's own binary
    /// (`crate::subprocess`), the fallback tier that keeps a `/dev/tty`
    /// password prompt (`sudo`) failing fast even where the `setsid` binary
    /// is absent (macOS). `main.rs` resolves `current_exe` once at startup,
    /// and the tests install the binary cargo built beside them; without it
    /// the chain is just shorter.
    #[must_use]
    pub fn with_detach_helper(mut self, helper: Option<PathBuf>) -> Self {
        self.detach = helper;
        self
    }

    /// The terminal-detach helper this registry spawns through, for the other
    /// runners (the model-tool executor, the `!` shell) to spawn through too.
    #[must_use]
    pub fn detach_helper(&self) -> Option<PathBuf> {
        self.detach.clone()
    }

    /// Spawn `command` as a background task: the model's shell
    /// ([`crate::subprocess::tool_shell`]) in its own process group
    /// (so a kill reaps the whole tree), monitored on its own thread. Returns
    /// the interim-output path for the model-facing result.
    ///
    /// # Errors
    /// The spawn error text when the shell can't start.
    pub fn launch(
        &self,
        command: &str,
        description: Option<String>,
        from_model: bool,
    ) -> Result<LaunchedTask, String> {
        self.launch_from(command, description, from_model, None)
    }

    /// [`launch`](BackgroundRegistry::launch) with the launching subagent
    /// attributed: the `origin` rides the `Started` event into the shared
    /// shell list, so every session view shows where the shell came from and
    /// the boundary can route its completion note back to the launcher
    /// (`docs/tools/background.md`).
    ///
    /// # Errors
    /// The spawn error text when the shell can't start.
    pub fn launch_from(
        &self,
        command: &str,
        description: Option<String>,
        from_model: bool,
        origin: Option<BgOrigin>,
    ) -> Result<LaunchedTask, String> {
        // Group + terminal membership (and stdio) come from
        // `subprocess::spawn_detached_shell`: its own process group
        // (pgid == pid) so kill() reaps grandchildren too, and no controlling
        // terminal, so a `/dev/tty` prompt errors instead of wedging the task
        // (see `crate::subprocess`, the `llm::exec` pattern).
        let mut child = crate::subprocess::spawn_detached_in(
            self.detach.as_deref(),
            crate::subprocess::tool_shell(),
            command,
        )
        .map_err(|err| crate::subprocess::launch_error(&err, command))?;

        let chunk_rx = read_output(&mut child);
        Ok(self
            .register(
                Launch {
                    command: command.to_string(),
                    description,
                    from_model,
                    origin,
                    started: std::time::Instant::now(),
                },
                child,
                chunk_rx,
                Vec::new(),
                Terminal::Pipe,
                true,
            )
            .task)
    }

    /// Start `command` in a **pseudo-terminal of its own** — an interactive
    /// session the model types into with `bash_session`
    /// (`docs/tools/interactive-shell.md`). The session is registered at once but
    /// **announced** (`Started`) only when `announce` says so: a `tty` call
    /// waiting in the foreground announces it only if it outlives the call
    /// ([`announce`](Self::announce)), so a command that finishes inside its
    /// own call never shows up in the footer or the manager at all.
    ///
    /// # Errors
    /// [`TtyLaunchError::Refused`] with the model-facing reason — too many
    /// sessions already running, listed — or [`TtyLaunchError::NoTerminal`]
    /// when no terminal can be given to the command here.
    pub fn launch_tty(
        &self,
        command: &str,
        description: Option<String>,
        origin: Option<BgOrigin>,
        announce: bool,
    ) -> Result<TtyLaunch, TtyLaunchError> {
        if !self.terminals {
            return Err(TtyLaunchError::NoTerminal(
                "this registry gives no command a terminal".to_string(),
            ));
        }
        let running = self.running_ttys();
        if running.len() >= MAX_TTY_SESSIONS {
            let list: Vec<String> = running
                .iter()
                .map(|(id, command)| format!("{id} ({command})"))
                .collect();
            return Err(TtyLaunchError::Refused(format!(
                "{MAX_TTY_SESSIONS} sessions are already running — stop one with bashkill \
                 first: {}",
                list.join(", ")
            )));
        }
        #[cfg(unix)]
        {
            let no_terminal = |err: std::io::Error| {
                TtyLaunchError::NoTerminal(format!(
                    "failed to start the command in a terminal: {err}"
                ))
            };
            let mut session =
                crate::pty::spawn::spawn(self.detach.as_deref(), command).map_err(no_terminal)?;
            // A process outside the session may keep its terminal open
            // (`setsid server &`), so the threads on it hear from the session
            // that it is over. Only Linux needs telling: elsewhere a terminal
            // is taken from everyone who has it once its session's leader
            // exits.
            let over = if cfg!(target_os = "linux") {
                Over::of(&mut session.child)
            } else {
                Over::default()
            };
            let reader = session.master.try_clone().map_err(no_terminal)?;
            // The terminal's output: one stream (stdout and stderr share the
            // terminal), read until the session is over. A call that begins
            // to wait knocks on it ([`monitor_knock`]).
            let (chunk_tx, chunk_rx) = mpsc::sync_channel::<Vec<u8>>(OUTPUT_QUEUE_CHUNKS);
            let chunk_tx = Arc::new(chunk_tx);
            let knock = monitor_knock(&chunk_tx);
            std::thread::spawn({
                let over = over.clone();
                move || forward_terminal(&reader, &over, &chunk_tx)
            });
            // Its input: a writer thread, since a terminal write blocks while
            // the program is not reading, and no call may block holding state.
            let (input_tx, input_rx) = mpsc::channel::<WriteOp>();
            let probe = session.master.try_clone().map_err(no_terminal)?;
            let writer = session.master;
            std::thread::spawn(move || write_terminal(writer, &over, &input_rx));
            let registered = self.register(
                Launch {
                    command: command.to_string(),
                    description,
                    from_model: true,
                    origin,
                    started: std::time::Instant::now(),
                },
                session.child,
                chunk_rx,
                Vec::new(),
                Terminal::Tty {
                    input: input_tx,
                    terminal: Arc::new(probe),
                    knock,
                },
                announce,
            );
            Ok(TtyLaunch {
                task: registered.task,
                io: registered.io,
            })
        }
        #[cfg(not(unix))]
        {
            let _ = (command, description, origin, announce);
            Err(TtyLaunchError::NoTerminal(
                "a terminal needs a Unix pseudo-terminal".to_string(),
            ))
        }
    }

    /// Adopt a **running** foreground command (the Ctrl+B transfer): take
    /// ownership of its child and pipe channel mid-run, replaying the output
    /// read so far into the task's stream + file so nothing is lost. Always
    /// main-conversation-owned (only the main turn's foreground runners poll
    /// the Ctrl+B latch — a subagent's executor never hands off). See
    /// `docs/tools/background.md`.
    pub fn adopt(
        &self,
        command: &str,
        description: Option<String>,
        from_model: bool,
        running: Handoff,
    ) -> LaunchedTask {
        self.adopt_from(command, description, (from_model, None), running)
    }

    /// Adopt a command whose wait expired, keeping its launch ownership.
    pub(crate) fn adopt_from(
        &self,
        command: &str,
        description: Option<String>,
        owner: (bool, Option<BgOrigin>),
        running: Handoff,
    ) -> LaunchedTask {
        self.register(
            Launch {
                command: command.to_string(),
                description,
                from_model: owner.0,
                origin: owner.1,
                started: running.started,
            },
            running.child,
            running.chunk_rx,
            running.prior,
            Terminal::Pipe,
            true,
        )
        .task
    }

    /// The shared tail of [`launch_from`]/[`launch_tty`]/[`adopt`]: allocate
    /// the id, open the interim-output file, record the task, announce it
    /// (when asked to), and hand the child to its monitor thread.
    ///
    /// [`launch_from`]: BackgroundRegistry::launch_from
    /// [`launch_tty`]: BackgroundRegistry::launch_tty
    /// [`adopt`]: BackgroundRegistry::adopt
    fn register(
        &self,
        mut launch: Launch,
        child: ShellChild,
        chunk_rx: mpsc::Receiver<Vec<u8>>,
        prior: Vec<u8>,
        terminal: Terminal,
        announce: bool,
    ) -> Registered {
        // The command ran expanded, and so did its description (the executor
        // expands every string of the call); everything that names them from
        // here on — the list, the manager, a prompt's detail, the completion
        // notice and the model's note — reads the placeholder the model wrote
        // (docs/slash-commands/secrets.md).
        launch.command = self.redact(launch.command);
        launch.description = launch.description.map(|text| self.redact(text));
        let kill = CancelToken::new();
        #[cfg(unix)]
        let (input, terminal, knock, tty) = match terminal {
            Terminal::Pipe => (None, None, None, false),
            #[cfg(unix)]
            Terminal::Tty {
                input,
                terminal,
                knock,
            } => (Some(input), Some(terminal), Some(knock), true),
        };
        #[cfg(windows)]
        let (Terminal::Pipe, input, knock, tty) = (
            terminal,
            None::<mpsc::Sender<WriteOp>>,
            None::<Box<dyn Fn() + Send + Sync>>,
            false,
        );
        // The monitor reads the terminal's line mode as output arrives, and
        // never takes the registry lock to do it.
        #[cfg(unix)]
        let monitor_terminal = terminal.clone();
        // A TTY session its launching call waits on is a waiter from birth,
        // so an exit before the call reaches its wait is still the call's to
        // report (`pty::session`).
        let io = Arc::new(if tty && !announce {
            SessionIo::waited(tty)
        } else {
            SessionIo::new(tty)
        });
        // A pipe's monitor needs no knock: nothing a call waits for on a pipe
        // depends on its poll but an exit its pipes did not announce.
        if let Some(knock) = knock {
            io.set_monitor_wake(knock);
        }
        // An adopted command's output so far is in the session before anyone
        // can look at it: the call that handed it over reports it as what the
        // model has seen, and a look after that is only what is new
        // (docs/tools/bash-tools.md). The monitor replays it to the file and the
        // event loop, not to the session a second time.
        if !prior.is_empty() {
            let _ = io.absorb(&prior);
        }
        let (id, output_path) = {
            let mut inner = self.inner.lock().expect("registry lock");
            // Roll a fresh Claude-Code-style id, re-rolling the (vanishingly
            // rare) collision with a task that is still running.
            let id = loop {
                inner.next_id += 1;
                let candidate = task_id(entropy_seed(inner.next_id));
                if !inner.tasks.contains_key(&candidate) {
                    break candidate;
                }
            };
            let path = inner.dir.join(format!("{id}.output"));
            inner.tasks.insert(
                id.clone(),
                Task {
                    #[cfg(unix)]
                    pgid: child.id(),
                    #[cfg(windows)]
                    job: child.job(),
                    kill: kill.clone(),
                    stopper: None,
                    told: Vec::new(),
                    exited: false,
                    io: Arc::clone(&io),
                    input: input.clone(),
                    #[cfg(unix)]
                    terminal,
                    #[cfg(unix)]
                    on_line: 0,
                    launch: launch.clone(),
                },
            );
            (id, path)
        };
        // Best-effort tee file — a failure only loses the interim read path.
        if let Some(parent) = output_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        // Owner-only: the log is the output raw, and a command may print a
        // secret's value into it (docs/slash-commands/secrets.md) — under a temp dir, where
        // the default mode would let every user read it.
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&output_path).ok();
        // A report that has to cut the output names the file with all of it
        // (`pty::fold::HeadTail`, docs/tools/bash-tools.md).
        if file.is_some() {
            io.set_log(output_path.clone());
        }
        if announce {
            self.announce(&id);
        }
        let monitor = MonitorHandle {
            registry: self.clone(),
            id: id.clone(),
            io: Arc::clone(&io),
            input,
            #[cfg(unix)]
            terminal: monitor_terminal,
        };
        std::thread::spawn(move || monitor.run(child, prior, chunk_rx, kill, file));
        Registered {
            task: LaunchedTask { id, output_path },
            #[cfg(unix)]
            io,
        }
    }

    /// Tell the event loop about a task registered without announcement (a
    /// `tty` session that outlived its call): `Started`, then — for a TTY
    /// session — its screen as it stands. A task already announced, or
    /// already gone, sends nothing.
    pub fn announce(&self, id: &str) {
        let Some((io, launch)) = self
            .inner
            .lock()
            .expect("registry lock")
            .tasks
            .get(id)
            .map(|task| (Arc::clone(&task.io), task.launch.clone()))
        else {
            return;
        };
        if !io.announce() {
            return;
        }
        let _ = self.events.send(BgEvent::Started {
            id: id.to_string(),
            command: launch.command,
            description: launch.description,
            from_model: launch.from_model,
            origin: launch.origin,
            started: launch.started,
        });
        if let Some(text) = io.screen_text() {
            let _ = self.events.send(BgEvent::Screen {
                id: id.to_string(),
                text: self.redact(text),
            });
        }
    }

    /// Join the calls waiting on session `id`, for one of `caller`'s (a
    /// subagent's, by its id, or the lead's: `None`) about to act on it —
    /// `None` when no task has this id (it ended, or never existed). Found
    /// and joined under the lock its monitor records its exit under
    /// (`end`): an exit is either left to the call, however soon
    /// it lands, or there for it to claim ([`claim_exit`](Self::claim_exit)),
    /// and the model reads of it once (`docs/tools/bash-tools.md` *One notice
    /// per exit*).
    #[must_use]
    pub fn join(&self, id: &str, caller: Option<&str>) -> Option<Joined> {
        let inner = self.inner.lock().expect("registry lock");
        let task = inner.tasks.get(id)?;
        let _ = task.io.begin_wait();
        Some(Joined {
            registry: self.clone(),
            id: id.to_string(),
            caller: caller.map(str::to_string),
            io: Arc::clone(&task.io),
            command: task.launch.command.clone(),
        })
    }

    /// A call that waited on session `id` is done with it — one that
    /// [`join`](Self::join)ed, or the one that launched it, which waits from
    /// the start. An exit left to the calls is reported by the last one out
    /// (`pty::session::SessionIo::end_wait`).
    pub fn leave(&self, id: &str, io: &SessionIo) {
        let exited = {
            let mut inner = self.inner.lock().expect("registry lock");
            io.end_wait().then(|| inner.finalize(id)).flatten()
        };
        self.report_exit(exited);
    }

    /// The monitor of session `id` has seen it exit, its output drained: the
    /// exit is reported now when no call waits on it, and otherwise left to
    /// those that do ([`leave`](Self::leave)) — until then no kill may reach
    /// the group id, which the system may reuse.
    fn end(&self, id: &str, io: &SessionIo, code: Option<i32>) {
        let exited = {
            let mut inner = self.inner.lock().expect("registry lock");
            match io.finish(code) {
                Finish::Now => inner.finalize(id),
                Finish::Waiter => {
                    if let Some(task) = inner.tasks.get_mut(id) {
                        task.exited = true;
                    }
                    None
                }
            }
        };
        self.report_exit(exited);
    }

    /// Send the `Exited` of a session just dropped ([`Inner::finalize`]),
    /// where one is due.
    fn report_exit(&self, exited: Option<BgEvent>) {
        if let Some(exited) = exited {
            let _ = self.events.send(exited);
        }
    }

    /// A running session, to look at — `None` when no task has this id (it
    /// ended, or never existed). A call that acts on one, or waits on it,
    /// [`join`](Self::join)s it.
    #[must_use]
    pub fn session(&self, id: &str) -> Option<SessionHandle> {
        let inner = self.inner.lock().expect("registry lock");
        inner.tasks.get(id).map(|task| SessionHandle {
            io: Arc::clone(&task.io),
            command: task.launch.command.clone(),
        })
    }

    /// Ask the kernel anew what the programs of quiet sessions are blocked in
    /// — session `id`'s, or every one's — for a call about to say where they
    /// stand: [`running`](Self::running), or a wait's report. Takes `LOOK_SPAN`
    /// at most, so never on the event loop.
    pub fn look_again(&self, id: Option<&str>) {
        #[cfg(target_os = "linux")]
        {
            let sessions: Vec<(Prober, Arc<SessionIo>)> = {
                let inner = self.inner.lock().expect("registry lock");
                inner
                    .tasks
                    .iter()
                    .filter(|(named, task)| !task.exited && id.is_none_or(|id| id == *named))
                    .filter_map(|(_, task)| {
                        let prober = Prober::of(task.pgid, task.terminal.as_ref()?)?;
                        Some((prober, Arc::clone(&task.io)))
                    })
                    .collect()
            };
            look_again(sessions);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = id;
    }

    /// How a TTY session's program is reading its terminal
    /// (`pty::spawn::line_mode`) — `None` for a pipe task, or a session gone.
    #[must_use]
    pub fn line_mode(&self, id: &str) -> Option<crate::pty::spawn::LineMode> {
        #[cfg(unix)]
        {
            let inner = self.inner.lock().expect("registry lock");
            let terminal = inner.tasks.get(id)?.terminal.as_ref()?;
            crate::pty::spawn::line_mode(terminal)
        }
        #[cfg(not(unix))]
        {
            let _ = id;
            None
        }
    }

    /// Every running task as `(id, command)`, oldest id first — what an
    /// unknown-session error lists so the model can find the right one.
    #[must_use]
    pub fn sessions(&self) -> Vec<(String, String)> {
        let inner = self.inner.lock().expect("registry lock");
        let mut list: Vec<(String, String)> = inner
            .tasks
            .iter()
            .filter(|(_, task)| !task.exited)
            .map(|(id, task)| (id.clone(), task.launch.command.clone()))
            .collect();
        list.sort();
        list
    }

    /// The running TTY sessions that outlived their call, as `(id,
    /// command)` — what the session cap counts and lists. A command still
    /// inside its own `bash` call is not one: every command runs in a
    /// terminal (`docs/tools/bash-tools.md`), and a batch of subagents' ordinary
    /// commands must never be refused for the sessions they are not.
    fn running_ttys(&self) -> Vec<(String, String)> {
        let candidates: Vec<(String, String, Arc<SessionIo>)> = {
            let inner = self.inner.lock().expect("registry lock");
            inner
                .tasks
                .iter()
                .filter(|(_, task)| !task.exited && task.input.is_some())
                .map(|(id, task)| {
                    (
                        id.clone(),
                        task.launch.command.clone(),
                        Arc::clone(&task.io),
                    )
                })
                .collect()
        };
        let mut list: Vec<(String, String)> = candidates
            .into_iter()
            .filter(|(_, _, io)| io.announced())
            .map(|(id, command, _)| (id, command))
            .collect();
        list.sort();
        list
    }

    /// Every running task as `bashlist` names it (`docs/tools/bash-tools.md`): id,
    /// command, how long it has run, and whether it sits at a prompt, as it
    /// was last seen ([`look_again`](Self::look_again)) — oldest id first.
    #[must_use]
    pub fn running(&self) -> Vec<crate::pty::report::Listed> {
        use crate::pty::report::{Listed, Waiting};
        use crate::pty::settle::WaitKind;
        let tasks: Vec<(String, String, std::time::Instant, Arc<SessionIo>)> = {
            let inner = self.inner.lock().expect("registry lock");
            inner
                .tasks
                .iter()
                .filter(|(_, task)| !task.exited)
                .map(|(id, task)| {
                    (
                        id.clone(),
                        task.launch.command.clone(),
                        task.launch.started,
                        Arc::clone(&task.io),
                    )
                })
                .collect()
        };
        let mut list: Vec<Listed> = tasks
            .into_iter()
            .map(|(id, command, started, io)| Listed {
                id,
                command,
                running_for: started.elapsed(),
                waiting: Waiting::of(io.waiting(WaitKind::Input, io.mark()), io.password_prompt()),
            })
            .collect();
        list.sort_by(|a, b| b.running_for.cmp(&a.running_for));
        list
    }

    /// An agent's `bashkill` is about to stop session `id`, with `signal`
    /// (Unix only) and then [`kill`](Self::kill): its exit is that stop, not
    /// a failure, and not the user's doing (`docs/tools/bash-tools.md`).
    pub fn stopping(&self, id: &str) {
        let mut inner = self.inner.lock().expect("registry lock");
        if let Some(task) = inner.tasks.get_mut(id).filter(|task| !task.exited) {
            task.stopper.get_or_insert(Stopper::Agent);
        }
    }

    /// Ask every process of a running task to stop with `signal` (a name
    /// `kill -s` takes: `INT`, `TERM`, `HUP`) — a TTY session's whole session, a
    /// pipe task's Unix process group.
    #[cfg(unix)]
    pub fn signal(&self, id: &str, signal: &str) {
        let target = {
            let inner = self.inner.lock().expect("registry lock");
            match inner.tasks.get(id).filter(|task| !task.exited) {
                Some(task) => task.stop_target(),
                None => return,
            }
        };
        target.signal(signal);
    }

    /// Type into a TTY session: `chunks` in order, pausing where a chunk asks
    /// to, a line longer than the terminal holds in pieces (`pty::keys`).
    ///
    /// # Errors
    /// The model-facing reason when the session is gone or has no terminal.
    #[cfg(unix)]
    pub fn send_input(&self, id: &str, chunks: Vec<InputChunk>) -> Result<(), String> {
        let (input, io, terminal) = {
            let inner = self.inner.lock().expect("registry lock");
            let task = inner
                .tasks
                .get(id)
                .filter(|task| !task.exited)
                .ok_or_else(|| format!("session {id} is not running"))?;
            let input = task.input.clone().ok_or_else(|| {
                format!(
                    "session {id} has no terminal to type into — it runs on a pipe (its \
                     stdin is /dev/null); you can still wait on it with bashwait, send <C-c> \
                     with bashsend, or stop it with bashkill"
                )
            })?;
            (input, Arc::clone(&task.io), task.terminal.clone())
        };
        // Read off the process table, and so with no lock held.
        let node_repl = terminal
            .as_deref()
            .is_some_and(crate::pty::spawn::foreground_node_repl);
        let chunks = {
            let mut inner = self.inner.lock().expect("registry lock");
            match inner.tasks.get_mut(id) {
                Some(task) => task.cut_long_lines(chunks),
                None => chunks,
            }
        };
        // Input starts a new redraw epoch. Node's REPL holds a submitted
        // line until its next prompt (`pty::session`).
        let typed: Vec<u8> = chunks
            .iter()
            .flat_map(|chunk| chunk.bytes.clone())
            .collect();
        if node_repl {
            io.note_repl_input(&typed);
        } else {
            io.note_input(&typed);
        }
        input
            .send(WriteOp::Keys(Typing::new(chunks, io)))
            .map_err(|_| format!("session {id} is no longer accepting input"))
    }

    /// Captured Windows jobs have no terminal or input channel.
    ///
    /// # Errors
    /// Always returns an unsupported-session error.
    #[cfg(windows)]
    pub fn send_input(&self, id: &str, _chunks: Vec<InputChunk>) -> Result<(), String> {
        Err(format!("session {id} runs without interactive input"))
    }

    /// Who reads what is typed into session `id`: its terminal's foreground
    /// program (`pty::spawn::foreground_program`) — [`Reader::Unknown`]
    /// for a pipe task, a session gone, or a system that will not say.
    ///
    /// [`Reader::Unknown`]: crate::pty::keys::Reader::Unknown
    #[must_use]
    pub fn reader(&self, id: &str) -> crate::pty::keys::Reader {
        #[cfg(unix)]
        {
            let terminal = {
                let inner = self.inner.lock().expect("registry lock");
                inner.tasks.get(id).and_then(|task| task.terminal.clone())
            };
            // Read off the process table, and so with no lock held.
            terminal
                .as_deref()
                .and_then(crate::pty::spawn::foreground_program)
                .map_or(crate::pty::keys::Reader::Unknown, |program| {
                    crate::pty::keys::Reader::of(&program)
                })
        }
        #[cfg(not(unix))]
        {
            let _ = id;
            crate::pty::keys::Reader::Unknown
        }
    }

    /// Interrupt a task as Ctrl+C would — `SIGINT` to its process group. How
    /// `<C-c>` reaches a pipe task, which has no terminal to type it into.
    #[cfg(unix)]
    pub fn interrupt(&self, id: &str) {
        let pgid = {
            let inner = self.inner.lock().expect("registry lock");
            match inner.tasks.get(id).filter(|task| !task.exited) {
                Some(task) => task.pgid,
                None => return,
            }
        };
        signal_group(pgid, "INT");
    }

    /// Stop a background task: mark it stopped — by the user, unless an
    /// agent's [`stopping`](Self::stopping) came first — and SIGKILL its whole
    /// session synchronously, with the monitor's kill token as the portable
    /// backstop. The monitor then reports `Exited {killed: true}`.
    pub fn kill(&self, id: &str) {
        let (target, backstop) = {
            let mut inner = self.inner.lock().expect("registry lock");
            let Some(task) = inner.tasks.get_mut(id) else {
                return;
            };
            if task.exited {
                return;
            }
            task.stopper.get_or_insert(Stopper::User);
            (task.stop_target(), task.kill.clone())
        };
        target.kill();
        backstop.cancel();
    }

    /// Stop every running task — the quit and `/clear` sweep. Synchronous, so
    /// the quit path can't orphan a `ping`: nothing of the app runs on to look
    /// for what is left.
    pub fn kill_all(&self) {
        let targets: Vec<(StopTarget, CancelToken)> = {
            let mut inner = self.inner.lock().expect("registry lock");
            inner
                .tasks
                .values_mut()
                .filter(|task| !task.exited)
                .map(|task| {
                    task.stopper.get_or_insert(Stopper::User);
                    (task.stop_target(), task.kill.clone())
                })
                .collect()
        };
        for (target, backstop) in targets {
            target.kill();
            backstop.cancel();
        }
    }

    /// Raise the Ctrl+B latch: the running foreground command's poll loop
    /// consumes it via [`take_background_request`] and hands itself off. A
    /// wait that sleeps instead is woken
    /// ([`on_background_request`](Self::on_background_request)).
    ///
    /// [`take_background_request`]: BackgroundRegistry::take_background_request
    pub fn request_background(&self) {
        self.inner.lock().expect("registry lock").background_request = true;
        self.requests.ring();
    }

    /// Wake `waker` whenever the Ctrl+B latch is raised, until the guard
    /// drops: what lets a wait that ends on the key sleep rather than poll
    /// the latch (`docs/performance/idle-cpu.md`).
    #[must_use = "the waker is disarmed as soon as the guard drops"]
    pub fn on_background_request(&self, waker: &Waker) -> Armed {
        self.requests.arm(waker)
    }

    /// Consume the Ctrl+B latch (returns whether one was pending).
    #[must_use]
    pub fn take_background_request(&self) -> bool {
        let mut inner = self.inner.lock().expect("registry lock");
        std::mem::take(&mut inner.background_request)
    }

    /// Drop a stale Ctrl+B latch — every foreground command clears it as it
    /// starts, so a press that missed one command can't background the next.
    pub fn clear_background_request(&self) {
        self.inner.lock().expect("registry lock").background_request = false;
    }

    /// Wake `waker` whenever a note goes up on the board, until the guard
    /// drops: what ends a persistent turn's `sleep` when something it left
    /// running has news (`docs/llm/persistent-mode.md`).
    #[must_use = "the waker is disarmed as soon as the guard drops"]
    pub fn on_notice(&self, waker: &Waker) -> Armed {
        self.notices.arm(waker)
    }

    /// Is a note waiting on the board for the next round
    /// ([`take_pending_notices`](Self::take_pending_notices))?
    #[must_use]
    pub fn has_pending_notices(&self) -> bool {
        let inner = self.inner.lock().expect("registry lock");
        !inner.pending_notices.is_empty()
    }

    /// Put `notice` on the board of `inner`, let go of the registry, and wake
    /// what waits for one: never under the lock, which a woken wait takes to
    /// look at the board. Returns the note's [`seq`](PendingNotice::seq).
    fn put_up(&self, mut inner: MutexGuard<'_, Inner>, notice: PendingNotice) -> u64 {
        let seq = inner.push_notice(notice);
        drop(inner);
        self.notices.ring();
        seq
    }

    /// Post a model-facing note onto the notice board, tagged with nothing —
    /// no report can take it back. Returns the note's
    /// [`seq`](PendingNotice::seq).
    pub fn post_notice(&self, context: String, from_model: bool) -> u64 {
        let inner = self.inner.lock().expect("registry lock");
        let notice = PendingNotice {
            context,
            from_model,
            ..PendingNotice::default()
        };
        self.put_up(inner, notice)
    }

    /// Post a subagent's completion note, tagged with its id and `run`, the
    /// run it ended — named by that run's settle
    /// ([`AgentRegistry::post_notice`](crate::agents::AgentRegistry::post_notice))
    /// or by the user's stop. Returns the note's [`seq`](PendingNotice::seq).
    pub fn post_agent_notice(&self, note: Note, agent: &str, run: Option<u64>) -> u64 {
        let inner = self.inner.lock().expect("registry lock");
        let notice = PendingNotice {
            context: note.text,
            ended: note.ended,
            from_model: true,
            agent: Some(agent.to_string()),
            run,
            ..PendingNotice::default()
        };
        self.put_up(inner, notice)
    }

    /// Post the note that the user started settled agent `agent` again
    /// (`docs/agents/agent-tools.md`), tagged [`resumed`](PendingNotice::resumed)
    /// rather than with its completions and owing **no** automatic follow-up
    /// turn — there is nothing to answer until the run's own completion
    /// notice, which brings one ([`AgentRegistry::post_resume_notice`] is
    /// the one caller). Returns the note's [`seq`](PendingNotice::seq).
    ///
    /// [`AgentRegistry::post_resume_notice`]: crate::agents::AgentRegistry::post_resume_notice
    pub fn post_agent_resume_notice(&self, note: Note, agent: &str, run: u64) -> u64 {
        let inner = self.inner.lock().expect("registry lock");
        let notice = PendingNotice {
            context: note.text,
            ended: note.ended,
            resumed: Some(agent.to_string()),
            run: Some(run),
            ..PendingNotice::default()
        };
        self.put_up(inner, notice)
    }

    /// Post the note of session `id`'s exit — the event loop, as it handles
    /// the `Exited` event its conversation has not observed — tagged with the
    /// session, so a companion call that reports the exit first takes it back
    /// ([`claim_exit`](Self::claim_exit)). Its number, or `None` when the lead,
    /// who reads this board, has the exit from a call already: no note is
    /// owed, and no notice cell either. Under the registry lock, as the claim
    /// is, so the two never cross.
    ///
    /// A `from_model` note no agent reads starts a turn of its own, except
    /// where an agent stopped the session: whoever asked for that is not
    /// waiting to hear of it.
    pub fn post_exit_notice(&self, id: &str, note: Note, from_model: bool) -> Option<u64> {
        let mut guard = self.inner.lock().expect("registry lock");
        let inner = &mut *guard;
        let ended = inner.ended.iter_mut().rev().find(|(ended, _)| ended == id);
        let ended = ended.map(|(_, ended)| ended);
        // A subagent's session the lead waited on, its launcher gone: the
        // note comes here, and the lead's own call has said it.
        let told = ended
            .as_ref()
            .is_some_and(|ended| ended.told.contains(&None));
        let claimed = |exit: &UnreadExit| exit.note == ExitNote::Claimed;
        if told || inner.unread_exits.get(id).is_some_and(claimed) {
            inner.unread_exits.remove(id);
            return None;
        }
        let mut by_agent = false;
        if let Some(ended) = ended {
            // On the board, the lead reads it — a subagent's too, when its
            // launcher could no longer hear it.
            ended.reader = None;
            by_agent = ended.stopper == Some(Stopper::Agent);
        }
        let seq = inner.push_notice(PendingNotice {
            context: note.text,
            ended: note.ended,
            from_model: from_model && !by_agent,
            shell: Some(id.to_string()),
            ..PendingNotice::default()
        });
        if let Some(exit) = inner.unread_exits.get_mut(id) {
            exit.note = ExitNote::Posted(seq);
        }
        drop(guard);
        self.notices.ring();
        Some(seq)
    }

    /// Post the note that session `id` stopped to ask for input nobody saw,
    /// tagged with the session — a companion call that looks at it takes the
    /// note back ([`retract_shell_notices`](Self::retract_shell_notices)).
    /// Its number, or `None` when the model has looked at the session since
    /// the prompt was told of: it saw what the note would say.
    pub fn post_waiting_notice(&self, id: &str, context: String, from_model: bool) -> Option<u64> {
        let inner = self.inner.lock().expect("registry lock");
        if inner
            .tasks
            .get(id)
            .is_some_and(|task| task.io.prompt_seen())
        {
            return None;
        }
        let notice = PendingNotice {
            context,
            from_model,
            shell: Some(id.to_string()),
            ..PendingNotice::default()
        };
        Some(self.put_up(inner, notice))
    }

    /// Session `id`'s note is going to the launching subagent's own queue
    /// (`docs/agents/agent-tool.md`) — [`AgentRegistry::route_shell_note`] asks,
    /// holding that queue's lock: is it still owed? An exit a companion call
    /// already reported is not, nor a prompt the model has looked at since.
    /// An owed exit leaves this board with everything a claim needs, which
    /// travels with the note: the launcher's own call then claims it from its
    /// queue ([`claim_exit`](Self::claim_exit)).
    ///
    /// [`AgentRegistry::route_shell_note`]: crate::agents::AgentRegistry::route_shell_note
    pub fn take_shell_notice(&self, id: &str, waiting: bool) -> ShellNotice {
        let mut inner = self.inner.lock().expect("registry lock");
        let exit = if waiting {
            if inner
                .tasks
                .get(id)
                .is_some_and(|task| task.io.prompt_seen())
            {
                return ShellNotice::Covered;
            }
            None
        } else {
            match inner.unread_exits.remove(id) {
                Some(exit) if exit.note == ExitNote::Claimed => return ShellNotice::Covered,
                Some(exit) => Some(ClaimedExit {
                    io: exit.io,
                    command: exit.command,
                    code: exit.code,
                    stopper: exit.stopper,
                }),
                None => None,
            }
        };
        inner.notice_seq += 1;
        ShellNotice::Owed {
            seq: inner.notice_seq,
            exit,
        }
    }

    /// A companion call named session `id`, which is no longer running: if it
    /// ended with an exit no model has heard of — its note unposted, or posted
    /// and unread — the call reports the exit itself, so take that note back
    /// (any waiting note of the session's with it) and hand over what the
    /// report needs. `None` when there is nothing to report: the exit's note
    /// was read, a call already claimed it, or no session had this id
    /// (`docs/tools/bash-tools.md` *One notice per exit*).
    ///
    /// `caller` is the subagent making the call, `None` for the lead. Only
    /// the note's own reader claims it: the lead a note on its board, a
    /// subagent the note of a shell it launched — not yet posted, or already
    /// in its own queue. Anyone else taking the note back would leave its
    /// reader never hearing how the command ended.
    pub fn claim_exit(&self, id: &str, caller: Option<&str>) -> Option<ClaimedExit> {
        if let Some(claimed) = self.claim_board_exit(id, caller) {
            return claimed;
        }
        // Released from the board's lock first: the agents' lock is always
        // taken before this one, never inside it. The note's number joins the
        // board's retracted ones, so the cell held for it goes too.
        let (exit, seq) = self.agents.as_ref()?.claim_routed_exit(caller?, id)?;
        self.inner
            .lock()
            .expect("registry lock")
            .retracted
            .insert(seq);
        Some(exit)
    }

    /// [`claim_exit`](Self::claim_exit) on this board's own unread exits:
    /// `None` when the session has none here, else the claim's answer —
    /// nothing, when the note is not `caller`'s to take back.
    fn claim_board_exit(&self, id: &str, caller: Option<&str>) -> Option<Option<ClaimedExit>> {
        let mut guard = self.inner.lock().expect("registry lock");
        let inner = &mut *guard;
        let exit = inner.unread_exits.get_mut(id)?;
        if !exit.claimable_by(caller) {
            return Some(None);
        }
        let note = exit.note;
        let claimed = ClaimedExit {
            io: Arc::clone(&exit.io),
            command: exit.command.clone(),
            code: exit.code,
            stopper: exit.stopper,
        };
        if note == ExitNote::Unposted {
            // The loop posts later, finds it claimed, and posts nothing.
            exit.note = ExitNote::Claimed;
        } else {
            inner.unread_exits.remove(id);
        }
        inner.retract_shell(id);
        Some(Some(claimed))
    }

    /// How session `id` ended, when it is one of the newest that did — what a
    /// companion call with no exit to claim says instead of a bare "no such
    /// session" (`docs/tools/bash-tools.md` *One notice per exit*). `None` for one
    /// still running, one long gone, or an id that never was.
    #[must_use]
    pub fn ended(&self, id: &str) -> Option<EndedSession> {
        let inner = self.inner.lock().expect("registry lock");
        inner
            .ended
            .iter()
            .rev()
            .find(|(ended, _)| ended == id)
            .map(|(_, ended)| ended.clone())
    }

    /// Who stopped session `id`, if anybody did — for a call that is with it
    /// as it ends: once the last of those has left, [`ended`](Self::ended)
    /// says so.
    #[must_use]
    pub fn stopper(&self, id: &str) -> Option<Stopper> {
        let inner = self.inner.lock().expect("registry lock");
        inner.tasks.get(id).and_then(|task| task.stopper)
    }

    /// Forget session `id`'s unread exit: no note will ever be posted for it
    /// (`/clear` swept the shell before its exit arrived), so no claim may
    /// keep its output alive.
    pub fn forget_exit(&self, id: &str) {
        self.inner
            .lock()
            .expect("registry lock")
            .unread_exits
            .remove(id);
    }

    /// Take session `id`'s unread notes back — a companion call just looked
    /// at it, so a `… is waiting for input` note says nothing the model has
    /// not seen, and would reach it only after the answer. Their numbers are
    /// remembered as retracted, so the loop drops the cells it holds for them
    /// ([`take_retracted`](Self::take_retracted)).
    ///
    /// Only `caller`'s own notes — the board's for the lead (`None`), the
    /// ones routed to its queue for a subagent: whoever else reads a note
    /// about the session has not seen what this look showed.
    pub fn retract_shell_notices(&self, id: &str, caller: Option<&str>) {
        let Some(agent) = caller else {
            self.inner.lock().expect("registry lock").retract_shell(id);
            return;
        };
        // The agents' lock first, released before this board's is taken.
        let Some(agents) = self.agents.as_ref() else {
            return;
        };
        let seqs = agents.withdraw_routed_notes(agent, id);
        if !seqs.is_empty() {
            self.inner
                .lock()
                .expect("registry lock")
                .retracted
                .extend(seqs);
        }
    }

    /// Take the completion notes of `agent`'s run `run` back off the board,
    /// untaken — an `agentoutput` report already handed the lead what they
    /// say — and remember their numbers, so the loop drops the cells it
    /// holds for them ([`take_retracted`](Self::take_retracted)). Whether
    /// any was still there. Neither an earlier run's completion
    /// ([`take_earlier_agent_notices`](Self::take_earlier_agent_notices)) nor
    /// the note that the user started it again
    /// ([`retract_agent_resume_notice`](Self::retract_agent_resume_notice))
    /// is one of them.
    pub fn retract_agent_notice(&self, agent: &str, run: u64) -> bool {
        self.inner
            .lock()
            .expect("registry lock")
            .retract(|notice| notice.agent.as_deref() == Some(agent) && notice.run == Some(run))
    }

    /// Take the completion notes of `agent`'s runs before `run` off the
    /// board, untaken, and return what they say, oldest first — a report of
    /// `run` carries them, since each is an answer the lead has not read and
    /// came before the one it reports (`docs/agents/agent-tools.md` *One notice per
    /// answer*). Their numbers are remembered like
    /// [`retract_agent_notice`](Self::retract_agent_notice)'s, so their
    /// cells are dropped too.
    pub fn take_earlier_agent_notices(&self, agent: &str, run: u64) -> Vec<String> {
        let mut inner = self.inner.lock().expect("registry lock");
        let taken: Vec<PendingNotice> = inner
            .pending_notices
            .extract_if(.., |notice| {
                notice.agent.as_deref() == Some(agent) && notice.run.is_some_and(|of| of < run)
            })
            .collect();
        inner
            .retracted
            .extend(taken.iter().map(|notice| notice.seq));
        taken.into_iter().map(|notice| notice.context).collect()
    }

    /// Take the note that the user started `agent` again back off the board,
    /// untaken — the lead has been handed that run's end, so the note would
    /// tell it afterwards that the agent runs and that a notice will come —
    /// remembering its number like [`retract_agent_notice`]'s. Whether one
    /// was still there. The agent registry decides when, under its own lock
    /// (`docs/agents/agent-tools.md` *A resume is news when it starts*).
    ///
    /// [`retract_agent_notice`]: Self::retract_agent_notice
    pub fn retract_agent_resume_notice(&self, agent: &str) -> bool {
        self.inner
            .lock()
            .expect("registry lock")
            .retract(|notice| notice.resumed.as_deref() == Some(agent))
    }

    /// Was note `seq` taken back off the board before a model read it?
    /// Asked once per held notice cell as the loop settles it at a turn's
    /// end: `true` means the cell would record a notice nobody sent.
    #[must_use]
    pub fn take_retracted(&self, seq: u64) -> bool {
        self.inner
            .lock()
            .expect("registry lock")
            .retracted
            .remove(&seq)
    }

    /// Forget every note — posted, retracted — for `/clear`: a wiped
    /// conversation owes no notice and no follow-up turn.
    pub fn clear_notices(&self) {
        let mut inner = self.inner.lock().expect("registry lock");
        inner.pending_notices.clear();
        inner.retracted.clear();
        inner.unread_exits.clear();
    }

    /// Take every posted note, in arrival order, each delivered exactly once —
    /// the in-flight agent before each round, or the turn-boundary dispatch
    /// (whose untaken, model-launched notes warrant the automatic follow-up
    /// turn). An exit whose note is taken here has been heard of, so it is no
    /// longer claimable.
    #[must_use]
    pub fn take_pending_notices(&self) -> Vec<PendingNotice> {
        let mut guard = self.inner.lock().expect("registry lock");
        let inner = &mut *guard;
        let taken = std::mem::take(&mut inner.pending_notices);
        // An exit whose note is read now has been heard of: a call naming its
        // session after this reports nothing new.
        for note in &taken {
            if let Some(id) = &note.shell
                && inner
                    .unread_exits
                    .get(id)
                    .is_some_and(|exit| exit.note == ExitNote::Posted(note.seq))
            {
                inner.unread_exits.remove(id);
            }
        }
        taken
    }
}

/// How a task's process is wired: pipes (stdout/stderr, stdin on
/// `/dev/null`), or a terminal of its own with a writer for its input.
enum Terminal {
    Pipe,
    #[cfg(unix)]
    Tty {
        input: mpsc::Sender<WriteOp>,
        terminal: Arc<File>,
        /// Wakes the monitor ([`monitor_knock`]).
        knock: Box<dyn Fn() + Send + Sync>,
    },
}

/// The monitor thread's registry access, bundled.
struct MonitorHandle {
    registry: BackgroundRegistry,
    id: String,
    io: Arc<SessionIo>,
    /// A TTY session's writer — where the terminal's query replies go.
    input: Option<mpsc::Sender<WriteOp>>,
    /// A TTY session's terminal, to read how the program is reading it
    /// ([`MonitorHandle::refresh_line_mode`]).
    #[cfg(unix)]
    terminal: Option<Arc<File>>,
}

impl MonitorHandle {
    /// Own the child to its end: merge + forward output, poll the kill token,
    /// and report the exit. An adopted command's `prior` output — what the
    /// foreground runner read before the handoff — goes first, into the same
    /// fold as the rest. See the module docs.
    fn run(
        self,
        mut child: ShellChild,
        prior: Vec<u8>,
        chunk_rx: mpsc::Receiver<Vec<u8>>,
        kill: CancelToken,
        mut file: Option<File>,
    ) {
        let mut lines = OutputLines::default();
        let mut screen = ScreenPacer::default();
        let mut probe = self.prober(child.id());
        if !prior.is_empty() {
            self.replay(&prior, &mut lines, file.as_mut());
        }
        // When it was last woken with nothing printed: a call began to wait,
        // or everyone let go of the output, which an exit begins with. It
        // looks often again from there on.
        let mut woken: Option<std::time::Instant> = None;
        let mut closed = false;
        let status = loop {
            // A few chunks at a time: a printer faster than the fold would
            // keep the channel from ever emptying, and the kill and the exit
            // below must still be looked at.
            for chunk in chunk_rx.try_iter().take(OUTPUT_QUEUE_CHUNKS) {
                if chunk.is_empty() {
                    woken = Some(std::time::Instant::now());
                }
                self.absorb(&chunk, &mut lines, file.as_mut(), &mut screen);
            }
            let quiet = quiet_since_woken(self.io.unwatched_quiet(), woken.map(|at| at.elapsed()));
            if kill.is_cancelled() {
                #[cfg(unix)]
                kill_group(child.id());
                #[cfg(windows)]
                crate::subprocess::kill_process_group(&mut child);
            }
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => match chunk_rx.recv_timeout(monitor_poll_interval(quiet)) {
                    Ok(chunk) => {
                        if chunk.is_empty() {
                            woken = Some(std::time::Instant::now());
                        }
                        self.absorb(&chunk, &mut lines, file.as_mut(), &mut screen);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        self.refresh_line_mode();
                        self.send_screen(&mut screen, true);
                        if let Some(probe) = probe.as_mut() {
                            probe.refresh(&self.io);
                        }
                        // After the screen: the event loop reads the question
                        // off the screen it already has.
                        if self.input.is_some() && self.io.take_unseen_prompt(WAITING_NOTICE_QUIET)
                        {
                            let _ = self.registry.events.send(BgEvent::Waiting {
                                id: self.id.clone(),
                            });
                        }
                    }
                    // The output is over and the command runs on: about to
                    // exit, or a daemon that shut its output. Its exit is
                    // polled as a quiet session's is, the quiet counted from
                    // the close, so an exit right behind it is still seen
                    // at once.
                    Err(mpsc::RecvTimeoutError::Disconnected) if closed => {
                        std::thread::sleep(monitor_poll_interval(quiet));
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        closed = true;
                        woken = Some(std::time::Instant::now());
                    }
                },
                Err(_) => break None,
            }
        };
        // A process the command started and left running (`server & …`) stops
        // with it: the report tells the model how to keep one running
        // (docs/tools/bash-tools.md).
        if crate::subprocess::kill_process_group(&mut child) {
            self.io.set_stranded();
        }
        // What its readers have not handed over yet, and the line left
        // unfinished, before the exit is recorded.
        rest_of_output(chunk_rx, |chunk| {
            self.absorb(chunk, &mut lines, file.as_mut(), &mut screen);
        });
        self.send_rest(lines);
        if self.input.is_some() {
            let rest = self.io.end_output();
            if let Some(f) = file.as_mut() {
                let _ = f.write_all(rest.as_bytes());
            }
            self.send_screen(&mut screen, true);
        }
        let code = status.and_then(|s| s.code());
        self.registry.end(&self.id, &self.io, code);
    }

    /// An adopted command's output so far — already in the session
    /// ([`BackgroundRegistry::register`]) — to the tee file and the event
    /// loop's stream, as [`absorb`](Self::absorb) sends a pipe task's output.
    fn replay(&self, chunk: &[u8], lines: &mut OutputLines, file: Option<&mut File>) {
        if let Some(f) = file {
            let _ = f.write_all(chunk);
        }
        self.send_lines(chunk, lines);
    }

    /// Fold one chunk in: both views (answering the terminal's queries on a
    /// TTY), the tee file, and the event loop's stream.
    fn absorb(
        &self,
        chunk: &[u8],
        lines: &mut OutputLines,
        file: Option<&mut File>,
        screen: &mut ScreenPacer,
    ) {
        // A knock ([`monitor_knock`]): the loop looks at the session again,
        // and the session has not printed a thing.
        if chunk.is_empty() {
            return;
        }
        let (replies, committed) = self.io.absorb(chunk);
        let Some(input) = &self.input else {
            // A pipe task: the raw bytes to the file (the stream as written,
            // every byte of it), and to the event loop each line once it
            // ends, as a terminal would show it.
            if let Some(f) = file {
                let _ = f.write_all(chunk);
            }
            self.send_lines(chunk, lines);
            return;
        };
        // A TTY session: the terminal owes the program its query replies,
        // the file gets the transcript's finished lines (readable text, not
        // escape soup), and the event loop the screen.
        #[cfg(unix)]
        if !replies.is_empty() {
            let _ = input.send(WriteOp::Bytes(replies));
        }
        #[cfg(windows)]
        let _ = (input, replies);
        if let Some(f) = file {
            let _ = f.write_all(committed.as_bytes());
        }
        self.refresh_line_mode();
        screen.dirty = true;
        self.send_screen(screen, false);
    }

    /// Tell the session how its program is reading the terminal: key by key
    /// (a menu, an editor — not a relay holding it raw, see
    /// `LineMode::reads_keys`), which waits on keys wherever its cursor
    /// sits; a line with echo off (`LineMode::hides_input`), a password
    /// prompt; or whole lines at all, which no single key reaches — a
    /// display drawn on the alternate screen, `gh run watch` (all readable
    /// here even when the program runs as root and the probe is blind,
    /// `pty::session`). Read after each chunk of output and on every idle
    /// poll, so a mode switched without printing is seen within
    /// [`MONITOR_POLL_INTERVAL`] while a call waits on the session, and within
    /// an eighth of its quiet while none does ([`monitor_poll_interval`]).
    fn refresh_line_mode(&self) {
        #[cfg(unix)]
        if let Some(mode) = self
            .terminal
            .as_deref()
            .and_then(crate::pty::spawn::line_mode)
        {
            self.io.set_line_mode(mode);
        }
    }

    /// A TTY session's [`Prober`] — `None` for a pipe task, or a terminal with
    /// no path to name.
    fn prober(&self, pid: u32) -> Option<Prober> {
        #[cfg(unix)]
        {
            Prober::of(pid, self.terminal.as_ref()?)
        }
        #[cfg(not(unix))]
        {
            let _ = pid;
            None
        }
    }

    /// Send the session's screen to the event loop — if it changed, the
    /// session is announced, and (unless `now`) the last send was at least
    /// [`SCREEN_EVENT_INTERVAL`] ago.
    fn send_screen(&self, pacer: &mut ScreenPacer, now: bool) {
        if !pacer.dirty || self.input.is_none() {
            return;
        }
        if !self.io.announced() {
            // The announcement sends the screen as it stands
            // ([`BackgroundRegistry::announce`]), so a change seen before it
            // is not owed: sent again after it, it would be a second copy.
            pacer.dirty = false;
            return;
        }
        if !now
            && pacer
                .sent
                .is_some_and(|sent| sent.elapsed() < SCREEN_EVENT_INTERVAL)
        {
            return;
        }
        if let Some(text) = self.io.screen_text() {
            let _ = self.registry.events.send(BgEvent::Screen {
                id: self.id.clone(),
                text: self.registry.redact(text),
            });
        }
        pacer.dirty = false;
        pacer.sent = Some(std::time::Instant::now());
    }

    /// Fold a chunk of a pipe task's output in, and send the event loop the
    /// lines it ended.
    fn send_lines(&self, chunk: &[u8], lines: &mut OutputLines) {
        lines.fold.feed(chunk);
        let settled = lines.fold.take_settled();
        self.send_output(settled, &mut lines.held, false);
    }

    /// The output is over: the line left unfinished.
    fn send_rest(&self, mut lines: OutputLines) {
        self.send_output(lines.fold.finish(), &mut lines.held, true);
    }

    /// Send the event loop the next piece of the output, redacted. Its end is
    /// `held` back while a value may go on from there, in the next part of a
    /// long line or on the next line, until the output is `over`
    /// (docs/slash-commands/secrets.md). A line that merely ends in a letter
    /// or two of a value is not kept waiting for the next.
    fn send_output(&self, text: String, held: &mut crate::secrets::StreamRedactor, over: bool) {
        let chunk = match &self.registry.secrets {
            None => text,
            Some(secrets) => secrets.with(|store| {
                let mut chunk = held.push(store, &text);
                if over {
                    chunk.push_str(&held.finish(store));
                } else if text.ends_with('\n') {
                    chunk.push_str(&held.show_short());
                }
                chunk
            }),
        };
        if chunk.is_empty() || !self.io.announced() {
            return;
        }
        let _ = self.registry.events.send(BgEvent::Output {
            id: self.id.clone(),
            chunk,
        });
    }
}

/// A pipe task's output on its way to the event loop: its lines, each once it
/// ends, as a terminal would show it — one too long to hold in parts
/// ([`Fold::take_settled`]).
///
/// [`Fold::take_settled`]: crate::pty::fold::Fold::take_settled
#[derive(Default)]
struct OutputLines {
    fold: crate::pty::fold::Fold,
    /// The end of what was sent, where a secret's value may go on in the next.
    held: crate::secrets::StreamRedactor,
}

/// What it takes to ask the kernel what a TTY session's program is blocked in
/// (`docs/tools/interactive-shell.md`): for its monitor, which asks again and
/// again, or for a call that says where the session stands ([`look_again`]).
struct Prober {
    /// The session leader — the root of the process tree walked.
    pid: u32,
    /// The terminal's path (`/dev/pts/N`), as its processes hold it.
    terminal: PathBuf,
    /// When the last probe ran.
    last: Option<std::time::Instant>,
    /// The CPU each process had used at the last probe, which the next one
    /// measures work against ([`crate::pty::probe::Work`]).
    work: crate::pty::probe::Work,
}

impl Prober {
    /// Of the session that process `pid` leads in `terminal` — `None` when the
    /// system will not name the terminal.
    #[cfg(unix)]
    fn of(pid: u32, terminal: &File) -> Option<Self> {
        Some(Self {
            pid,
            terminal: crate::pty::spawn::terminal_path(terminal)?,
            last: None,
            work: crate::pty::probe::Work::default(),
        })
    }

    /// Probe, if the session wants it and the last probe is as old as it asks
    /// ([`SessionIo::probe_interval`]), and record what it saw.
    fn refresh(&mut self, io: &SessionIo) {
        let Some(interval) = io.probe_interval() else {
            return;
        };
        if self.last.is_some_and(|last| last.elapsed() < interval) {
            return;
        }
        self.probe(io);
    }

    /// Probe now, and record what it saw.
    fn probe(&mut self, io: &SessionIo) -> crate::pty::probe::Probe {
        self.last = Some(std::time::Instant::now());
        let epoch = io.probe_epoch();
        let probe = crate::pty::probe::probe(self.pid, &self.terminal, &mut self.work);
        io.set_probe_for(epoch, probe);
        probe
    }
}

/// How far apart a look's two probes of a session are ([`look_again`]): a
/// program at work uses the CPU meanwhile, counted in hundredths of a second.
#[cfg(target_os = "linux")]
const LOOK_SPAN: Duration = Duration::from_millis(100);

/// Ask what the programs of `sessions` are blocked in **now**, where one is
/// quiet enough for that to say where it stands ([`SessionIo::at_rest`]). With
/// nobody waiting on it a session's monitor asks less and less often, and
/// stops once the model knows that it waits for input: what it saw last can
/// be minutes old, and a program can begin to read, or give up reading,
/// without a word to say so (`docs/tools/interactive-shell.md`).
///
/// A wait that may be on the terminal is told from one on the work of another
/// by the CPU used between two probes, so those sessions are probed a second
/// time ([`LOOK_SPAN`]), all of them after one pause.
#[cfg(target_os = "linux")]
fn look_again(sessions: Vec<(Prober, Arc<SessionIo>)>) {
    use crate::pty::probe::Probe;
    let mut unsure: Vec<(Prober, Arc<SessionIo>)> = sessions
        .into_iter()
        .filter(|(_, io)| io.at_rest())
        .filter_map(|(mut prober, io)| {
            (prober.probe(&io) == Probe::Polling).then_some((prober, io))
        })
        .collect();
    if unsure.is_empty() {
        return;
    }
    std::thread::sleep(LOOK_SPAN);
    for (prober, io) in &mut unsure {
        prober.probe(io);
    }
}

/// When a TTY session's screen was last sent, and whether it changed since.
#[derive(Default)]
struct ScreenPacer {
    sent: Option<std::time::Instant>,
    dirty: bool,
}

/// A TTY session's writer thread: every [`WriteOp`] in order, until the
/// session's task is dropped (the channel closes) or the terminal refuses a
/// write (the session is gone, or as `over` hears it, over).
#[cfg(unix)]
fn write_terminal(mut terminal: File, over: &Over, ops: &mpsc::Receiver<WriteOp>) {
    while let Ok(op) = ops.recv() {
        let written = match op {
            WriteOp::Bytes(bytes) => {
                crate::pty::spawn::type_bytes(&mut terminal, over, &bytes).is_ok()
            }
            WriteOp::Keys(keys) => type_keys(&mut terminal, over, &keys.chunks),
        };
        if !written {
            break;
        }
    }
}

/// Type `chunks` into `terminal` the way a person types
/// (`pty::keys::Pace`): each write once the program has read the one before
/// — asked of the terminal's input queue (`pty::spawn::InputQueue`) — and
/// at least [`KEY_PAUSE`] after it where the queue cannot answer for the
/// program: it cannot be asked, or a relay holds the terminal
/// (`pty::spawn::LineMode::relays`), taking each key the moment it lands
/// and handing it to a program out of sight. A program that has not read a
/// write within [`KEY_READ_WAIT`] is not reading: the rest go as typeahead,
/// [`KEY_PAUSE`] apart. A lone Esc that more keys follow is held
/// [`ESC_PAUSE`] past its read. A piece of a long line is handed over as it
/// is typed (`pty::spawn::hand_over`), or the program could not read it.
/// `false` when the terminal refused a write — the session is gone.
///
/// [`KEY_PAUSE`]: crate::pty::keys::KEY_PAUSE
/// [`KEY_READ_WAIT`]: crate::pty::keys::KEY_READ_WAIT
/// [`ESC_PAUSE`]: crate::pty::keys::ESC_PAUSE
#[cfg(unix)]
fn type_keys(terminal: &mut File, over: &Over, chunks: &[InputChunk]) -> bool {
    use crate::pty::keys::{ESC_PAUSE, KEY_PAUSE, KEY_READ_WAIT, Pace};
    use crate::pty::spawn::{InputQueue, LineMode, hand_over, line_mode, type_bytes};
    let mut reads = true;
    for chunk in chunks {
        let typed = if chunk.then == Pace::HandOver {
            hand_over(terminal, over, &chunk.bytes)
        } else {
            type_bytes(terminal, over, &chunk.bytes)
        };
        if typed.is_err() {
            return false;
        }
        if chunk.then == Pace::Last {
            continue;
        }
        let written = std::time::Instant::now();
        // Asked anew each time: with the queue still open, the next write
        // would outlast a program that exits without reading it.
        reads =
            reads && InputQueue::of(terminal).is_some_and(|queue| queue.read_within(KEY_READ_WAIT));
        let seen = reads && !line_mode(terminal).is_some_and(LineMode::relays);
        if !seen {
            std::thread::sleep(KEY_PAUSE.saturating_sub(written.elapsed()));
        }
        if chunk.then == Pace::Esc {
            std::thread::sleep(ESC_PAUSE);
        }
    }
    true
}

/// How many chunks of a command's output may wait for the monitor that folds
/// them: the depth of the channel its reader threads feed, at most a
/// megabyte of 64 KB reads. A command printing faster than its output is
/// folded waits for room — the way a terminal holds back a program it cannot
/// draw fast enough — where an unbounded channel queued the difference: 240
/// MB of a 300 MB `yes` (`docs/performance/memory.md`, *A flood of output queued without
/// bound*). It is also how many a monitor folds before it looks at a kill or
/// the call's wait again, so a flood cannot keep it from looking.
pub const OUTPUT_QUEUE_CHUNKS: usize = 16;

/// SIGKILL the whole process group `pgid` — the `llm::exec` pattern (this
/// crate forbids `unsafe`, so the shell's POSIX `kill` builtin does it; the
/// helper `sh` starts in its own group and never signals itself). Best-effort.
#[cfg(unix)]
fn kill_group(pgid: u32) {
    signal_group(pgid, "KILL");
}

/// Send `signal` (a name `kill -s` accepts: `INT`, `KILL`) to the whole
/// process group `pgid`. Best-effort.
#[cfg(unix)]
fn signal_group(pgid: u32, signal: &str) {
    let _ = Command::new("sh")
        .arg("-c")
        .arg(format!("kill -{signal} -{pgid} 2>/dev/null"))
        .status();
}

/// Send `signal` to everything in the **session** `sid` — a stop request
/// reaching a TTY session's jobs too (`docs/tools/bash-tools.md`). `terminal` is a
/// handle on the session's terminal, which the caller holds until this
/// returns: while it is open, the name it goes by cannot pass to a terminal
/// another program opens.
#[cfg(unix)]
fn signal_session(sid: u32, terminal: &File, signal: &str) {
    let path = crate::pty::spawn::terminal_path(terminal);
    signal_session_with(PKILL, sid, path.as_deref().and_then(terminal_name), signal);
}

/// The command a stop runs as `pkill` — the one on `PATH`. A test passes a
/// stand-in to the `_with` forms instead.
#[cfg(unix)]
const PKILL: &[&str] = &["pkill"];

/// [`signal_session`] with `pkill` the command run as `pkill`, and the
/// session's terminal by the name `ps -t` takes (`pts/3`, `ttys003`).
///
/// `pkill -s` names the session where `pkill` can: procps, BusyBox and the
/// BSDs. macOS's cannot — Apple builds it without `-s`, so asked for a
/// session it exits 2 and signals nothing — and there the session's terminal
/// names it instead: while the leader lives, every process in the session
/// has that terminal as its controlling terminal, and no process outside the
/// session can. `ps -t` lists them ([`terminal_pids`]); macOS's `pkill -t`
/// would not do, since it matches nothing on macOS 26 though `ps -t` lists
/// the terminal's processes. Where neither answers (no `pkill`, no `ps`, a
/// leader already gone), the leader's process group takes the signal. Only
/// one of the three signals anything, so no process gets the signal twice —
/// a second `SIGINT` means *force quit* to many programs.
#[cfg(unix)]
fn signal_session_with(pkill: &[&str], sid: u32, terminal: Option<&str>, signal: &str) {
    let named = Command::new(pkill[0])
        .args(&pkill[1..])
        .arg(format!("-{signal}"))
        .args(["-s", &sid.to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if pkill_answered(named.ok().and_then(|status| status.code())) {
        return;
    }
    if let Some(pids) = terminal.and_then(terminal_pids)
        && !pids.is_empty()
    {
        signal_pids(&pids, signal);
        return;
    }
    signal_group(sid, signal);
}

/// The name `ps -t` takes for the terminal at `path`: the path under `/dev`
/// (`pts/3` on Linux, `ttys003` on macOS). `None` for a path outside it,
/// which no `ps` resolves.
#[cfg(unix)]
fn terminal_name(path: &std::path::Path) -> Option<&str> {
    path.strip_prefix("/dev")
        .ok()?
        .to_str()
        .filter(|name| !name.is_empty())
}

/// The processes whose controlling terminal is `terminal` (its
/// [`terminal_name`]) — every process of its session, while the session's
/// leader lives — as `ps -t` lists them: the kernel's own filter, which
/// procps and macOS answer alike. `None` when `ps` cannot say, or lists
/// nothing it could match.
#[cfg(unix)]
fn terminal_pids(terminal: &str) -> Option<Vec<u32>> {
    let listing = Command::new("ps")
        .args(["-t", terminal, "-o", "pid="])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    listing
        .status
        .success()
        .then(|| listed_pids(&String::from_utf8_lossy(&listing.stdout)))
}

/// The process ids a `ps -o pid=` listing names, one a line.
#[cfg(unix)]
fn listed_pids(listing: &str) -> Vec<u32> {
    listing
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

/// Send `signal` (a name `kill -s` takes) to each of `pids` — the shell's
/// `kill`, as [`signal_group`] sends it. A process that has exited since it
/// was listed is skipped by `kill` and does not stop the rest.
#[cfg(unix)]
fn signal_pids(pids: &[u32], signal: &str) {
    let _ = Command::new("sh")
        .arg("-c")
        .arg(format!("kill -{signal} \"$@\" 2>/dev/null"))
        .arg("sh")
        .args(pids.iter().map(u32::to_string))
        .status();
}

/// Did `pkill` take the request — signal what matched (exit 0), or find
/// nothing to signal (1)? Anything else leaves it undone: a usage error (2 —
/// macOS's `pkill` asked for `-s`), a failure (3), or no `pkill` to run.
#[cfg(unix)]
fn pkill_answered(code: Option<i32>) -> bool {
    matches!(code, Some(0 | 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::process::Stdio;

    fn registry() -> (
        BackgroundRegistry,
        tokio::sync::mpsc::UnboundedReceiver<BgEvent>,
    ) {
        // A unique dir per test: the suite runs in parallel, so give every
        // registry its own tee-file dir (ids are collision-rolled per
        // registry, not globally).
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let dir =
            std::env::temp_dir().join(format!("alter-zero-bg-test-{}-{seq}", std::process::id()));
        // The helper `main()` installs, so a terminal session starts where
        // there is no `setsid` binary too (macOS).
        let helper = crate::subprocess::test_detach_helper().map(std::path::Path::to_path_buf);
        (
            BackgroundRegistry::new(tx, dir).with_detach_helper(helper),
            rx,
        )
    }

    /// Wait (bounded) for the next event.
    #[cfg(unix)]
    fn next(rx: &mut tokio::sync::mpsc::UnboundedReceiver<BgEvent>) -> BgEvent {
        for _ in 0..500 {
            if let Ok(ev) = rx.try_recv() {
                return ev;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no BgEvent arrived in time");
    }

    #[test]
    fn a_quiet_sessions_monitor_polls_an_eighth_of_its_quiet_at_most_a_second_apart() {
        let ms = Duration::from_millis;
        // A call waits on the session, or it has just been busy: the brisk
        // poll.
        assert_eq!(monitor_poll_interval(None), MONITOR_POLL_INTERVAL);
        assert_eq!(
            monitor_poll_interval(Some(Duration::ZERO)),
            MONITOR_POLL_INTERVAL
        );
        assert_eq!(monitor_poll_interval(Some(ms(100))), MONITOR_POLL_INTERVAL);
        // Then an eighth of the quiet so far, so what comes due at a quiet
        // of T is seen by 9T/8…
        assert_eq!(monitor_poll_interval(Some(ms(1_000))), ms(125));
        assert_eq!(monitor_poll_interval(Some(ms(4_000))), ms(500));
        // …and a session quiet for minutes is looked in on once a second.
        assert_eq!(MONITOR_POLL_MAX, Duration::from_secs(1));
        assert_eq!(monitor_poll_interval(Some(ms(8_000))), MONITOR_POLL_MAX);
        assert_eq!(
            monitor_poll_interval(Some(Duration::from_secs(3_600))),
            MONITOR_POLL_MAX
        );
    }

    #[test]
    fn a_monitor_that_was_woken_looks_often_again() {
        // An exit begins with everyone letting go of the terminal, a moment
        // before the process is gone: seen by the next poll of a session
        // quiet for an hour, it would be told a second late.
        let (hour, moment) = (Duration::from_secs(3_600), Duration::from_millis(1));
        assert_eq!(quiet_since_woken(Some(hour), None), Some(hour));
        assert_eq!(quiet_since_woken(Some(hour), Some(moment)), Some(moment));
        // Output since then ends the quiet as ever, and a call watches.
        assert_eq!(quiet_since_woken(Some(moment), Some(hour)), Some(moment));
        assert_eq!(quiet_since_woken(None, Some(hour)), None);
    }

    #[test]
    fn task_id_is_a_deterministic_b_plus_eight_base36() {
        // Claude Code's id shape (`bvyo7tkbe`): a `b` prefix + 8 lowercase
        // base36 chars. Pure in the seed — the registry feeds it fresh
        // entropy per launch (docs/tools/background.md).
        assert_eq!(task_id(42), task_id(42), "pure in the seed");
        assert_ne!(task_id(1), task_id(2), "seeds differentiate");
        for seed in 0..64 {
            let id = task_id(seed);
            assert_eq!(id.len(), 9, "b + 8 chars: {id}");
            assert!(id.starts_with('b'), "the b prefix: {id}");
            assert!(
                id[1..]
                    .chars()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase()),
                "a base36 body: {id}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn launched_ids_are_claude_code_style_and_unique() {
        // A launch mints a `bvyo7tkbe`-style id (never a counter like the old
        // `bash_1`), a second launch never repeats it, and the interim file is
        // named after it (docs/tools/background.md).
        let (reg, _rx) = registry();
        let a = reg.launch("true", None, false).expect("launches");
        let b = reg.launch("true", None, false).expect("launches");
        assert_ne!(a.id, b.id, "two launches never share an id");
        for id in [&a.id, &b.id] {
            assert_eq!(id.len(), 9, "b + 8 chars: {id}");
            assert!(id.starts_with('b'), "the b prefix: {id}");
            assert!(
                id[1..]
                    .chars()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase()),
                "a base36 body: {id}"
            );
        }
        assert!(
            a.output_path.ends_with(format!("{}.output", a.id)),
            "the interim file is named after the id: {}",
            a.output_path.display()
        );
    }

    #[cfg(unix)]
    #[test]
    fn launch_streams_started_output_and_a_clean_exit() {
        let (reg, mut rx) = registry();
        let task = reg
            .launch("printf 'a\\nb\\n'", Some("print two lines".into()), true)
            .expect("launches");

        let event = next(&mut rx);
        let BgEvent::Started { started, .. } = event else {
            panic!("expected Started first");
        };
        assert_eq!(
            event,
            BgEvent::Started {
                id: task.id.clone(),
                command: "printf 'a\\nb\\n'".into(),
                description: Some("print two lines".into()),
                from_model: true,
                origin: None,
                started,
            }
        );
        // Output (possibly split across chunks) then a clean exit.
        let mut output = String::new();
        loop {
            match next(&mut rx) {
                BgEvent::Output { id, chunk } => {
                    assert_eq!(id, task.id);
                    output.push_str(&chunk);
                }
                BgEvent::Exited {
                    id,
                    code,
                    killed,
                    observed,
                } => {
                    assert_eq!(id, task.id);
                    assert_eq!(code, Some(0));
                    assert!(!killed);
                    assert!(!observed, "nobody was waiting on it");
                    break;
                }
                other => panic!("unexpected event {other:?}"),
            }
        }
        assert_eq!(output, "a\nb\n");
        // The interim file got the full output too.
        let teed = std::fs::read_to_string(&task.output_path).expect("tee file exists");
        assert_eq!(teed, "a\nb\n");
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    fn test_secrets() -> crate::secrets::SecretRegistry {
        let mut store = crate::secrets::SecretStore::new();
        store
            .apply(&crate::secrets::SecretDraft {
                original: None,
                name: "ROOT_PASSWORD".into(),
                value: Some(crate::secrets::SecretValue::new("hunter22")),
                context: String::new(),
            })
            .unwrap();
        crate::secrets::SecretRegistry::new(store)
    }

    #[cfg(unix)]
    #[test]
    fn a_registry_with_secrets_never_reports_a_value() {
        // The command and its description reached the registry already
        // expanded — the executor expands every string of the call — and its
        // output prints the value: the ↓ manager, the shell list, the
        // completion notice and the model's completion note all read the
        // placeholder (docs/slash-commands/secrets.md).
        let (reg, mut rx) = registry();
        let reg = reg.with_secrets(test_secrets());
        let task = reg
            .launch(
                "printf 'pw=%s\\n' hunter22; sleep 1",
                Some("Print hunter22".into()),
                true,
            )
            .expect("launches");
        let BgEvent::Started {
            command,
            description,
            ..
        } = next(&mut rx)
        else {
            panic!("expected Started first");
        };
        assert_eq!(command, "printf 'pw=%s\\n' <secret:ROOT_PASSWORD>; sleep 1");
        assert_eq!(description.as_deref(), Some("Print <secret:ROOT_PASSWORD>"));
        let listed = reg.running();
        assert!(
            listed
                .iter()
                .all(|shell| !shell.command.contains("hunter22")),
            "{listed:?}"
        );
        assert_eq!(output_until_exit(&mut rx), "pw=<secret:ROOT_PASSWORD>\n");
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_tasks_output_file_is_owner_only() {
        // The log holds a command's output raw — a secret's value included,
        // when a command prints one (docs/slash-commands/secrets.md) — under a temp dir, so
        // no other user may read it.
        use std::os::unix::fs::PermissionsExt;
        let (reg, mut rx) = registry();
        let task = reg.launch("printf 'x\\n'", None, true).expect("launches");
        let _ = output_until_exit(&mut rx);
        let mode = std::fs::metadata(&task.output_path)
            .expect("the tee file exists")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn launch_from_carries_the_subagent_origin_on_started() {
        // A subagent's `run_in_background` launch attributes itself: the
        // Started event carries the launcher's id + type so the shell list
        // (and the completion routing) know where it came from
        // (docs/tools/background.md).
        let (reg, mut rx) = registry();
        let origin = BgOrigin {
            agent_id: "a7k2m9x4q".into(),
            agent_type: "general-purpose".into(),
        };
        let task = reg
            .launch_from("true", Some("noop".into()), true, Some(origin.clone()))
            .expect("launches");
        match next(&mut rx) {
            BgEvent::Started {
                id, origin: got, ..
            } => {
                assert_eq!(id, task.id);
                assert_eq!(got, Some(origin));
            }
            other => panic!("expected Started, got {other:?}"),
        }
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_nonzero_exit_reports_its_code() {
        let (reg, mut rx) = registry();
        reg.launch("exit 3", None, false).expect("launches");
        loop {
            if let BgEvent::Exited { code, killed, .. } = next(&mut rx) {
                assert_eq!(code, Some(3));
                assert!(!killed);
                break;
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn kill_stops_the_task_and_reports_killed() {
        let (reg, mut rx) = registry();
        let task = reg.launch("sleep 30", None, true).expect("launches");
        assert!(matches!(next(&mut rx), BgEvent::Started { .. }));
        let start = std::time::Instant::now();
        reg.kill(&task.id);
        loop {
            if let BgEvent::Exited { id, killed, .. } = next(&mut rx) {
                assert_eq!(id, task.id);
                assert!(killed, "a registry kill reports killed: true");
                break;
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "the kill reaps promptly, not after the sleep"
        );
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn kill_reaps_a_backgrounded_grandchild_via_the_process_group() {
        // `sleep 30 &` puts a grandchild in the group; killing the group must
        // end the task promptly (the monitor would otherwise wait out the
        // grandchild holding the pipe).
        let (reg, mut rx) = registry();
        let task = reg
            .launch("sleep 30 & wait", None, false)
            .expect("launches");
        assert!(matches!(next(&mut rx), BgEvent::Started { .. }));
        let start = std::time::Instant::now();
        reg.kill(&task.id);
        loop {
            if let BgEvent::Exited { .. } = next(&mut rx) {
                break;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn kill_all_sweeps_every_running_task() {
        let (reg, mut rx) = registry();
        reg.launch("sleep 30", None, true).expect("launches");
        reg.launch("sleep 30", None, true).expect("launches");
        let start = std::time::Instant::now();
        reg.kill_all();
        let mut exits = 0;
        while exits < 2 {
            if let BgEvent::Exited { killed, .. } = next(&mut rx) {
                assert!(killed);
                exits += 1;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    /// macOS's `pkill`, as it behaves on macOS 26: no `-s` (Apple builds it
    /// without one, so asking for a session is a usage error, exit 2, that
    /// signals nothing), and a `-t` that matches nothing (exit 1) although
    /// `ps -t` lists the terminal's processes. Anything else is the real
    /// `pkill`'s. A script for `sh -c`, so there is no file to write and
    /// then exec.
    #[cfg(unix)]
    const SESSIONLESS_PKILL: &[&str] = &[
        "sh",
        "-c",
        "for arg do case $arg in -s) echo 'pkill: illegal option -- s' >&2; exit 2;; \
         -t) exit 1;; esac; done; exec pkill \"$@\"",
        "pkill",
    ];

    /// The output a terminal's master reads, chunk by chunk, until every
    /// process holding the terminal has let go of it.
    #[cfg(unix)]
    fn master_reader(master: &File) -> mpsc::Receiver<Vec<u8>> {
        use std::io::Read;
        let mut master = master.try_clone().expect("clones");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = master.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        rx
    }

    /// Collect a terminal's output until `done` says it has what it waits for.
    #[cfg(unix)]
    fn master_read_until(rx: &mpsc::Receiver<Vec<u8>>, done: impl Fn(&str) -> bool) -> String {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut out = Vec::new();
        while std::time::Instant::now() < deadline && !done(&String::from_utf8_lossy(&out)) {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(chunk) => out.extend_from_slice(&chunk),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// Is process `pid` gone within `limit` — no such process, or a zombie its
    /// new parent has yet to reap? Asked of `ps`, which both procps and BSD
    /// answer the same way: a session whose leader died lets go of its
    /// terminal on macOS even while a job of its lives on, so a released
    /// terminal proves nothing there.
    #[cfg(unix)]
    fn gone_within(pid: u32, limit: Duration) -> bool {
        let deadline = std::time::Instant::now() + limit;
        while std::time::Instant::now() < deadline {
            let stat = Command::new("ps")
                .args(["-o", "stat=", "-p", &pid.to_string()])
                .output()
                .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
            if stat.is_ok_and(|stat| stat.is_empty() || stat.starts_with('Z')) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// Wait up to `limit` for `child` to exit; one that does not is killed.
    #[cfg(unix)]
    fn exits_within(child: &mut ShellChild, limit: Duration) -> bool {
        let deadline = std::time::Instant::now() + limit;
        while std::time::Instant::now() < deadline {
            if let Ok(Some(_)) = child.try_wait() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        kill_group(child.id());
        let _ = child.wait();
        false
    }

    #[cfg(unix)]
    #[test]
    fn a_terminal_is_named_by_its_path_under_dev() {
        use std::path::Path;
        assert_eq!(terminal_name(Path::new("/dev/pts/3")), Some("pts/3"));
        assert_eq!(terminal_name(Path::new("/dev/ttys003")), Some("ttys003"));
        assert_eq!(
            terminal_name(Path::new("/tmp/pts/3")),
            None,
            "no ps resolves a terminal outside /dev"
        );
        assert_eq!(terminal_name(Path::new("/dev")), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_ps_listing_gives_the_pids_it_names() {
        // One pid a line, however `ps` pads it (procps right-aligns, BSD too).
        assert_eq!(listed_pids("  1005\n 1007\n1008\n"), vec![1005, 1007, 1008]);
        assert_eq!(listed_pids(""), Vec::<u32>::new());
        assert_eq!(
            listed_pids("  PID\n   12\n"),
            vec![12],
            "a header is no pid"
        );
    }

    #[cfg(unix)]
    #[test]
    fn only_a_pkill_that_took_the_request_settles_it() {
        assert!(pkill_answered(Some(0)), "it signalled what matched");
        assert!(
            pkill_answered(Some(1)),
            "nothing matched: nothing to signal"
        );
        assert!(
            !pkill_answered(Some(2)),
            "a usage error: macOS's pkill has no -s"
        );
        assert!(!pkill_answered(Some(3)), "pkill failed");
        assert!(!pkill_answered(None), "no pkill ran");
    }

    #[cfg(unix)]
    #[test]
    fn a_stop_reaches_a_session_whose_pkill_cannot_name_sessions() {
        // macOS's `pkill` has no `-s`: asked for a session it exits 2 and
        // signals nothing, so `bashkill`'s SIGINT and SIGTERM never reached
        // the command there and every stop was a SIGKILL (issue #4). The
        // session's terminal names it instead.
        let marker =
            std::env::temp_dir().join(format!("alter-zero-stopped-session-{}", std::process::id()));
        let mut session = crate::pty::spawn::spawn(
            crate::subprocess::test_detach_helper(),
            &format!(
                "trap 'echo cleaned > {}; exit 0' TERM; echo up; while :; do sleep 0.1; done",
                marker.display()
            ),
        )
        .expect("spawns");
        let rx = master_reader(&session.master);
        let out = master_read_until(&rx, |out| out.contains("up"));
        assert!(out.contains("up"), "{out:?}");
        let path = crate::pty::spawn::terminal_path(&session.master).expect("a terminal path");
        signal_session_with(
            SESSIONLESS_PKILL,
            session.child.id(),
            terminal_name(&path),
            "TERM",
        );
        let exited = exits_within(&mut session.child, Duration::from_secs(5));
        let cleaned = std::fs::read_to_string(&marker).unwrap_or_default();
        std::fs::remove_file(&marker).ok();
        assert!(exited, "SIGTERM ended the command");
        assert_eq!(cleaned.trim(), "cleaned", "and it cleaned up first");
    }

    #[cfg(unix)]
    #[test]
    fn a_session_that_left_a_job_running_is_remembered_with_it() {
        // Started by a script and deaf to the terminal's hangup: nothing in
        // the command's words says so, only what the monitor finds.
        let dir = tempfile::tempdir().expect("a temp dir");
        let script = dir.path().join("up.sh");
        std::fs::write(&script, "trap '' HUP\nsleep 300 &\n").expect("writes");
        let (reg, mut rx) = registry();
        let launch = |command: &str| reg.launch_tty(command, None, None, true);
        let left = launch(&format!("sh '{}'", script.display())).expect("launches");
        let alone = launch("sleep 0.1").expect("launches");
        let mut ended = 0;
        while ended < 2 {
            ended += usize::from(matches!(next(&mut rx), BgEvent::Exited { .. }));
        }
        let stranded = |id: &str| reg.ended(id).expect("remembered").stranded;
        assert!(stranded(&left.task.id));
        assert!(!stranded(&alone.task.id));
    }

    #[cfg(unix)]
    #[test]
    fn a_kill_reaches_the_jobs_of_a_session() {
        // The kill as `bashkill` and the quit sweep make it, monitor and all.
        // A shell with job control gives each job a process group of its own,
        // out of the reach of a kill of the leader's.
        let dir = tempfile::tempdir().expect("a temp dir");
        let job_file = dir.path().join("job");
        let (reg, _rx) = registry();
        let task = reg
            .launch_tty(
                &format!(
                    "set -m; sleep 300 & echo $! > '{}'; wait",
                    job_file.display()
                ),
                None,
                None,
                true,
            )
            .expect("launches")
            .task;
        let deadline = std::time::Instant::now() + LONG;
        let job: u32 = loop {
            if let Some(pid) = std::fs::read_to_string(&job_file)
                .ok()
                .and_then(|text| text.trim().parse().ok())
            {
                break pid;
            }
            assert!(std::time::Instant::now() < deadline, "the job started");
            std::thread::sleep(Duration::from_millis(20));
        };
        let its = i32::try_from(job)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .expect("the job's id");
        let group = rustix::process::getpgid(Some(its));
        reg.kill(&task.id);
        let gone = gone_within(job, Duration::from_secs(5));
        if !gone {
            let _ = rustix::process::kill_process(its, rustix::process::Signal::KILL);
        }
        assert_eq!(group, Ok(its), "it had a group of its own");
        assert!(gone, "the job was killed with its session");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_stop_leaves_nothing_of_a_command_on_a_pipe() {
        // `!bash start.sh` sent to the background: a job in a process group
        // of its own, which the kill of the command's group passes by, and
        // which has let go of the command's output, so nothing but the stop
        // itself would end it.
        let dir = tempfile::tempdir().expect("a temp dir");
        let job_file = dir.path().join("job");
        let (reg, _rx) = registry();
        reg.launch(
            &format!(
                "set -m; sleep 300 </dev/null >/dev/null 2>&1 & echo $! > '{}'; sleep 300",
                job_file.display()
            ),
            None,
            false,
        )
        .expect("launches");
        let written = || std::fs::read_to_string(&job_file).is_ok_and(|id| id.ends_with('\n'));
        assert!(crate::subprocess::within(LONG, written), "the job started");
        let job = crate::subprocess::Outsider::at(&job_file);
        // As a quit does it: nothing of the app runs on to look again.
        reg.kill_all();
        assert!(
            crate::subprocess::within(Duration::from_secs(3), || !job.runs()),
            "the job outlived the stop"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_stopped_sessions_writer_does_not_wait_for_a_process_outside_it() {
        use crate::subprocess::{Outsider, within};
        // More typed than the terminal holds, at a program that reads none of
        // it: the writer waits for room. The session is stopped, and a
        // process outside it keeps the terminal open, so that room never
        // comes — nor does the end of the terminal.
        let dir = tempfile::tempdir().expect("a temp dir");
        let pid_file = dir.path().join("outsider");
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty(
                &format!(
                    "stty raw -echo; {}; echo ready; exec sleep 60",
                    Outsider::start("sleep 60", &pid_file)
                ),
                None,
                None,
                true,
            )
            .expect("launches");
        let (id, io) = (launch.task.id, launch.io);
        assert!(
            within(LONG, || io
                .screen_text()
                .is_some_and(|text| text.contains("ready"))),
            "it never began"
        );
        let outsider = Outsider::at(&pid_file);
        type_into(&reg, &id, &"x".repeat(128 * 1024));
        let unread = || {
            let inner = reg.inner.lock().expect("registry lock");
            let queue = inner.tasks[&id].terminal.as_deref();
            queue
                .and_then(crate::pty::spawn::InputQueue::of)
                .and_then(|queue| queue.pending())
        };
        assert!(
            within(LONG, || unread().is_some_and(|bytes| bytes > 0)),
            "the writer never began"
        );
        reg.kill(&id);
        assert!(
            within(LONG, || reg.session(&id).is_none()),
            "the session never ended"
        );
        assert!(outsider.runs(), "it is not the session's to stop");
        assert!(
            within(Duration::from_secs(3), || !outsider.output_held_here()),
            "the reader or the writer still waits on the terminal"
        );
    }

    #[test]
    fn posted_notices_are_taken_once_in_order() {
        // The completion notice board (docs/tools/background.md): the loop posts a
        // finished shell's model-facing note the moment its Exited event is
        // handled; the in-flight agent (or the turn-boundary dispatch —
        // whoever gets there first) takes them, each exactly once, in
        // arrival order, with the from_model flag riding along for the
        // auto-follow-up-turn decision.
        let (reg, _rx) = registry();
        assert!(reg.take_pending_notices().is_empty(), "starts empty");
        // Each note is numbered as it is posted — the number the agent's
        // delivery echo names, so the loop knows which held cell the model
        // just read (`StreamEvent::NoticeDelivered`).
        let first = reg.post_notice("[background] a terminated".to_string(), true);
        let second = reg.post_notice("[background] b completed".to_string(), false);
        assert!(first < second, "numbered in posting order");
        assert_eq!(
            reg.take_pending_notices(),
            vec![
                PendingNotice {
                    seq: first,
                    context: "[background] a terminated".to_string(),
                    from_model: true,
                    agent: None,
                    shell: None,
                    resumed: None,
                    run: None,
                    ended: None,
                },
                PendingNotice {
                    seq: second,
                    context: "[background] b completed".to_string(),
                    from_model: false,
                    agent: None,
                    shell: None,
                    resumed: None,
                    run: None,
                    ended: None,
                },
            ]
        );
        assert!(
            reg.take_pending_notices().is_empty(),
            "a take drains the board — nothing is delivered twice"
        );
    }

    #[test]
    fn an_agents_resume_note_starts_no_follow_up_turn_of_its_own() {
        // The user started a settled agent again (docs/agents/agent-tools.md): the
        // lead must hear it, but there is nothing to answer yet — the run's
        // completion notice is what warrants a turn.
        let (reg, _rx) = registry();
        let seq = reg.post_agent_resume_notice("[background agent] resumed".into(), "a1", 1);
        assert_eq!(
            reg.take_pending_notices(),
            vec![PendingNotice {
                seq,
                context: "[background agent] resumed".into(),
                from_model: false,
                agent: None,
                shell: None,
                resumed: Some("a1".into()),
                run: Some(1),
                ended: None,
            }]
        );
    }

    #[test]
    fn a_resume_note_is_taken_back_apart_from_the_agents_completions() {
        // A report of the run before the resume takes back that run's
        // completion and leaves the note that the agent runs again, which is
        // about a run the lead has not heard of; only a report of the resumed
        // run's own end takes that note back (docs/agents/agent-tools.md *A resume
        // is news when it starts*).
        let (reg, _rx) = registry();
        let completion = reg.post_agent_notice("[background agent] failed".into(), "a1", Some(0));
        let resume = reg.post_agent_resume_notice("[background agent] resumed".into(), "a1", 1);
        let other = reg.post_agent_resume_notice("[background agent] resumed".into(), "a2", 0);
        assert!(reg.retract_agent_notice("a1", 0));
        assert!(reg.take_retracted(completion));
        assert!(!reg.take_retracted(resume), "the resume note stays");
        assert!(reg.retract_agent_resume_notice("a1"));
        assert!(reg.take_retracted(resume));
        assert!(
            !reg.retract_agent_resume_notice("a1"),
            "nothing of a1's is left"
        );
        let left = reg.take_pending_notices();
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(left[0].seq, other, "another agent's note stays");
    }

    #[test]
    fn an_agents_completion_is_taken_back_by_its_run() {
        // A report covers one run: it takes back that run's completion and
        // hands back the earlier runs' — still unread — for it to carry,
        // oldest first; another agent's notes and the shells' stay
        // (docs/agents/agent-tools.md *One notice per answer*).
        let (reg, _rx) = registry();
        let first = reg.post_agent_notice("first".into(), "a1", Some(0));
        let second = reg.post_agent_notice("second".into(), "a1", Some(1));
        let third = reg.post_agent_notice("third".into(), "a1", Some(2));
        let other = reg.post_agent_notice("other".into(), "a2", Some(0));
        let shell = reg.post_notice("[background] a shell".into(), true);
        assert!(reg.retract_agent_notice("a1", 2));
        assert!(!reg.retract_agent_notice("a1", 2), "once");
        assert_eq!(reg.take_earlier_agent_notices("a1", 2), ["first", "second"]);
        assert!(reg.take_earlier_agent_notices("a1", 2).is_empty(), "once");
        for seq in [first, second, third] {
            assert!(reg.take_retracted(seq), "note {seq} owes no cell");
        }
        let left: Vec<u64> = reg
            .take_pending_notices()
            .iter()
            .map(|notice| notice.seq)
            .collect();
        assert_eq!(left, [other, shell]);
    }

    #[cfg(unix)]
    #[test]
    fn launch_survives_a_stale_detach_helper() {
        // The helper is a fallback tier (`subprocess::tiers`): a path that no
        // longer exists (the TUI binary replaced mid-session) must not break
        // a launch — the chain lands on a working tier either way. The real
        // helper's conduct is covered by tests/detached_exec.rs and smoke.
        let (reg, mut rx) = registry();
        let reg = reg.with_detach_helper(Some(PathBuf::from(
            "/definitely/not/a/real/alter-zero-helper",
        )));
        let task = reg
            .launch("echo hi", None, true)
            .expect("the chain survives a stale helper");
        // The task runs to completion like any other launch.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            match rx.try_recv() {
                Ok(BgEvent::Exited { code, .. }) => {
                    assert_eq!(code, Some(0));
                    break;
                }
                Ok(_) => {}
                Err(_) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the launched task exits"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
        std::fs::remove_file(&task.output_path).ok();
    }

    #[test]
    fn the_background_request_latch_is_consumed_once() {
        let (reg, _rx) = registry();
        assert!(!reg.take_background_request(), "starts lowered");
        reg.request_background();
        assert!(reg.take_background_request(), "a raise is consumed");
        assert!(!reg.take_background_request(), "…exactly once");
        reg.request_background();
        reg.clear_background_request();
        assert!(
            !reg.take_background_request(),
            "a stale raise can be cleared"
        );
    }

    #[test]
    fn a_raised_latch_wakes_what_waits_on_it() {
        // The waits that sleep rather than poll — a foreground agent
        // group's, a waiting `agentoutput`'s — hear the key from the latch
        // itself (docs/performance/idle-cpu.md).
        let (reg, _rx) = registry();
        let bell = crate::wake::Bell::new();
        let _armed = reg.on_background_request(&bell.waker());
        assert!(!bell.wait(Some(Duration::ZERO)), "not before the key");
        reg.request_background();
        assert!(bell.wait(Some(Duration::ZERO)));
    }

    #[test]
    fn every_note_that_goes_up_wakes_what_waits_on_the_board() {
        // What ends a persistent turn's `sleep` early
        // (docs/llm/persistent-mode.md): each kind of note the next round
        // delivers, whoever posts it.
        let (reg, _rx) = registry();
        let bell = crate::wake::Bell::new();
        let _armed = reg.on_notice(&bell.waker());
        let rung = || bell.wait(Some(Duration::ZERO));
        assert!(!rung() && !reg.has_pending_notices(), "an empty board");
        let post: [(&str, &dyn Fn()); 5] = [
            ("a note", &|| {
                reg.post_notice("done".into(), true);
            }),
            ("an agent's", &|| {
                reg.post_agent_notice("done".into(), "agent-1", Some(1));
            }),
            ("a resumed agent's", &|| {
                reg.post_agent_resume_notice("resumed".into(), "agent-1", 2);
            }),
            ("a shell's exit", &|| {
                assert!(reg.post_exit_notice("b1", "exited".into(), true).is_some());
            }),
            ("a shell's question", &|| {
                assert!(reg.post_waiting_notice("b2", "asks".into(), true).is_some());
            }),
        ];
        for (whose, post) in post {
            post();
            assert!(rung(), "{whose} woke nobody");
            assert!(reg.has_pending_notices(), "{whose}");
            assert_eq!(reg.take_pending_notices().len(), 1, "{whose}");
            assert!(!reg.has_pending_notices(), "{whose} was read");
        }
    }

    #[cfg(unix)]
    #[test]
    fn adopt_replays_prior_output_then_keeps_streaming() {
        // Model a Ctrl+B transfer: a child mid-run, some output already read
        // by the foreground runner, the rest still coming through the pipes.
        let (reg, mut rx) = registry();
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg("sleep 0.3; printf 'later\\n'")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = cmd.spawn().expect("spawns");
        let chunk_rx = read_output(&mut child);

        // It ran in the foreground for a minute and a half first, and both
        // lists of what runs count from there: the ↓ manager's off the event,
        // `bashlist`'s off the registry.
        let started = std::time::Instant::now() - Duration::from_secs(90);
        let task = reg.adopt(
            "demo",
            None,
            false,
            Handoff {
                child,
                chunk_rx,
                prior: b"earlier\n".to_vec(),
                started,
            },
        );
        let listed: Vec<Duration> = reg.running().iter().map(|task| task.running_for).collect();
        let BgEvent::Started { started: said, .. } = next(&mut rx) else {
            panic!("expected Started first");
        };
        assert_eq!(
            said, started,
            "the command's own start, not the hand-over's"
        );
        assert!(
            matches!(listed[..], [ran] if ran >= Duration::from_secs(90)),
            "{listed:?}"
        );
        // The prior output replays first, then the still-streaming tail, then
        // the exit.
        let mut output = String::new();
        loop {
            match next(&mut rx) {
                BgEvent::Output { chunk, .. } => output.push_str(&chunk),
                BgEvent::Exited { code, .. } => {
                    assert_eq!(code, Some(0));
                    break;
                }
                other => panic!("unexpected event {other:?}"),
            }
        }
        assert_eq!(output, "earlier\nlater\n");
        let teed = std::fs::read_to_string(&task.output_path).expect("tee file");
        assert_eq!(teed, "earlier\nlater\n");
        std::fs::remove_file(&task.output_path).ok();
    }

    /// Every `Output` chunk until the task exits, joined.
    #[cfg(unix)]
    fn output_until_exit(rx: &mut tokio::sync::mpsc::UnboundedReceiver<BgEvent>) -> String {
        let mut output = String::new();
        loop {
            match next(rx) {
                BgEvent::Output { chunk, .. } => output.push_str(&chunk),
                BgEvent::Exited { .. } => return output,
                _ => {}
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_tasks_output_streams_folded_the_way_a_terminal_shows_it() {
        // curl or pip in the background: a `\r` progress bar reaches the
        // manager and the completion note once, in its final state, and
        // colour escapes never — while the tee file keeps the stream as
        // written (docs/tools/interactive-shell.md).
        let (reg, mut rx) = registry();
        let task = reg
            .launch_from(
                r"printf 'get\n'; for p in 10 60 100; do printf '\r%3d%%' $p; done; printf '\n\033[1mok\033[0m\n'",
                None,
                true,
                None,
            )
            .expect("launches");
        assert_eq!(output_until_exit(&mut rx), "get\n100%\nok\n");
        let teed = std::fs::read_to_string(&task.output_path).expect("tee file");
        assert!(
            teed.contains("\r 10%"),
            "the file is the raw stream: {teed:?}"
        );
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_tasks_unfinished_last_line_arrives_at_the_exit() {
        let (reg, mut rx) = registry();
        let task = reg
            .launch_from(r"printf 'a\n 50%%\r 99%%'", None, true, None)
            .expect("launches");
        assert_eq!(output_until_exit(&mut rx), "a\n 99%");
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn an_adopted_commands_replay_and_the_rest_fold_as_one_stream() {
        // Ctrl+B mid-bar: the foreground runner read the line up to its
        // 40% frame, the pipe still carries the rest of it — the background
        // stream shows the line once, finished.
        let (reg, mut rx) = registry();
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(r"sleep 0.2; printf '\r100%%\n'")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = cmd.spawn().expect("spawns");
        let chunk_rx = read_output(&mut child);
        let task = reg.adopt(
            "fetch",
            None,
            false,
            Handoff {
                child,
                chunk_rx,
                prior: b"get\n 10%\r 40%".to_vec(),
                started: std::time::Instant::now(),
            },
        );
        assert_eq!(output_until_exit(&mut rx), "get\n100%\n");
        std::fs::remove_file(&task.output_path).ok();
    }

    // --- TTY sessions (docs/tools/interactive-shell.md) ---

    #[cfg(unix)]
    use crate::pty::keys::{encode, parse_input};
    #[cfg(unix)]
    use crate::pty::report::{Status, Waiting};
    #[cfg(unix)]
    use crate::pty::session::WaitEnd;
    #[cfg(unix)]
    use crate::pty::settle::{Settle, WaitKind};

    #[cfg(unix)]
    const LONG: Duration = Duration::from_secs(10);

    #[cfg(unix)]
    fn never() -> bool {
        false
    }

    /// Type `input` (the `bash_session` notation) into session `id`.
    #[cfg(unix)]
    fn type_into(reg: &BackgroundRegistry, id: &str, input: &str) {
        let io = reg.session(id).expect("a running session").io;
        let chunks = encode(&parse_input(input), io.modes());
        reg.send_input(id, chunks).expect("types");
    }

    /// Drain every event that arrives within `window`.
    #[cfg(unix)]
    fn drain(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<BgEvent>,
        window: Duration,
    ) -> Vec<BgEvent> {
        let deadline = std::time::Instant::now() + window;
        let mut events = Vec::new();
        while std::time::Instant::now() < deadline {
            match rx.try_recv() {
                Ok(event) => events.push(event),
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        events
    }

    #[cfg(unix)]
    #[test]
    fn the_knock_that_wakes_a_quiet_sessions_monitor_is_not_output() {
        // A call that begins to wait knocks the monitor out of its backed-off
        // poll (`SessionIo::begin_wait`) with an empty chunk on the session's
        // output channel: a knock, not output, so the session stays exactly
        // as quiet as it was.
        let (chunk_tx, chunk_rx) = mpsc::sync_channel::<Vec<u8>>(OUTPUT_QUEUE_CHUNKS);
        let chunk_tx = Arc::new(chunk_tx);
        monitor_knock(&chunk_tx)();
        let knock = chunk_rx.try_recv().expect("the knock reaches the monitor");
        assert!(knock.is_empty(), "a knock carries no output");

        let (reg, _rx) = registry();
        let io = Arc::new(SessionIo::new(true));
        io.quiet_for(Duration::from_secs(5));
        let monitor = MonitorHandle {
            registry: reg,
            id: "knocked".into(),
            io: Arc::clone(&io),
            input: None,
            terminal: None,
        };
        let mut lines = OutputLines::default();
        let mut screen = ScreenPacer::default();
        monitor.absorb(&knock, &mut lines, None, &mut screen);
        let quiet = io.unwatched_quiet().expect("nobody waits");
        assert!(
            quiet >= Duration::from_secs(5),
            "the knock ended the quiet: {quiet:?}"
        );

        // What does end it: output.
        monitor.absorb(b"done\r\n", &mut lines, None, &mut screen);
        let quiet = io.unwatched_quiet().expect("nobody waits");
        assert!(quiet < Duration::from_secs(5), "output ends the quiet");
    }

    #[cfg(unix)]
    #[test]
    fn a_line_too_long_to_hold_is_sent_whole_and_redacted() {
        // One line of JSON from a task on a pipe: past 64 Ki characters its
        // end was dropped, and the ↓ manager and the notice showed its middle
        // for its end. It is sent in parts now, and a value that a part ends
        // in the middle of is hidden all the same.
        let (reg, mut rx) = registry();
        let io = Arc::new(SessionIo::new(false));
        io.announce();
        let monitor = MonitorHandle {
            registry: reg.with_secrets(test_secrets()),
            id: "long".into(),
            io,
            input: None,
            terminal: None,
        };
        let line = "-------hunter22".repeat(20_000);
        let (mut lines, mut screen) = (OutputLines::default(), ScreenPacer::default());
        for chunk in format!("one\n{line}\nlast hunt").as_bytes().chunks(9_999) {
            monitor.absorb(chunk, &mut lines, None, &mut screen);
        }
        monitor.send_rest(lines);
        let mut sent = String::new();
        let mut parts = 0;
        while let Ok(BgEvent::Output { chunk, .. }) = rx.try_recv() {
            sent.push_str(&chunk);
            parts += 1;
        }
        assert!(parts > 4, "in parts, as it came: {parts}");
        let hidden = line.replace("hunter22", "<secret:ROOT_PASSWORD>");
        assert!(sent == format!("one\n{hidden}\nlast hunt"));
    }

    #[cfg(unix)]
    #[test]
    fn a_value_over_two_lines_is_hidden_however_they_come() {
        // A script that prints a key line by line, on a pipe: each line comes
        // on its own, and neither holds the value.
        let mut secrets = test_secrets().snapshot();
        secrets
            .apply(&crate::secrets::SecretDraft {
                original: None,
                name: "KEY".into(),
                value: Some(crate::secrets::SecretValue::new("one-two-three-four")),
                context: String::new(),
            })
            .unwrap();
        let (reg, mut rx) = registry();
        let io = Arc::new(SessionIo::new(false));
        io.announce();
        let monitor = MonitorHandle {
            registry: reg.with_secrets(crate::secrets::SecretRegistry::new(secrets)),
            id: "lines".into(),
            io,
            input: None,
            terminal: None,
        };
        let (mut lines, mut screen) = (OutputLines::default(), ScreenPacer::default());
        let mut sent = |bytes: &[u8]| {
            monitor.absorb(bytes, &mut lines, None, &mut screen);
            let mut sent = String::new();
            while let Ok(BgEvent::Output { chunk, .. }) = rx.try_recv() {
                sent.push_str(&chunk);
            }
            sent
        };
        assert_eq!(sent(b"key:\none-two-\n"), "key:\n");
        assert_eq!(sent(b"three-four\nready\n"), "<secret:KEY>\nready\n");
        // Every other line comes as it ends, a letter like the value's first
        // at its end or not.
        assert_eq!(
            sent(b"listening on localhost:3000, no\n"),
            "listening on localhost:3000, no\n"
        );
        assert_eq!(sent(b"go\n"), "go\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_knock_on_a_session_whose_reader_let_go_is_not_needed() {
        // The knock holds the reader's sender weakly: once the reader lets go,
        // the channel closes as it always did — the monitor's sign that the
        // output is over — and a knock finds nothing to knock on.
        let (chunk_tx, chunk_rx) = mpsc::sync_channel::<Vec<u8>>(OUTPUT_QUEUE_CHUNKS);
        let chunk_tx = Arc::new(chunk_tx);
        let knock = monitor_knock(&chunk_tx);
        drop(chunk_tx);
        knock();
        assert_eq!(
            chunk_rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected),
            "the reader's sender was the channel's last"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_printing_to_a_terminal_it_opened_again_is_not_held_up() {
        // More than a terminal holds: with nobody reading it, the program
        // waited for room for good.
        let (reg, mut rx) = registry();
        reg.launch_tty(
            "exec </dev/null >/dev/null 2>&1; sleep 0.2; seq 1 20000 >/dev/tty; exit 7",
            None,
            None,
            true,
        )
        .expect("launches");
        let code = loop {
            if let BgEvent::Exited { code, .. } = next(&mut rx) {
                break code;
            }
        };
        assert_eq!(code, Some(7));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_list_sees_a_program_at_work_behind_a_relay() {
        // `script` passes keys on to a program in a terminal of its own, and
        // waits on both: a wait that may be on what is typed, unless the
        // program is at work — which the first look has to find out, with no
        // earlier one to measure against.
        let relays = Command::new("script").arg("--version").output();
        if !relays.is_ok_and(|output| output.status.success()) {
            return;
        }
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty(
                "exec script -qfec 'printf working; while :; do :; done' /dev/null",
                None,
                None,
                true,
            )
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        assert!(
            crate::subprocess::within(Duration::from_secs(10), || io
                .screen_text()
                .is_some_and(|text| text.contains("working"))),
            "it never began"
        );
        // Told of, so that its monitor leaves it be.
        let _ = io.look(
            &task.id,
            Status::Running {
                waiting: Waiting::No,
            },
        );
        io.quiet_for(Duration::from_secs(5));
        reg.look_again(None);
        let listed = reg.running();
        reg.kill_all();
        assert_eq!(listed[0].waiting, Waiting::No);
    }

    #[cfg(unix)]
    #[test]
    fn a_tty_session_answered_and_finished_inside_its_calls_is_never_announced() {
        // The whole life of a prompt, the way `bash` + `bash_session` drive
        // it: launch, settle at the prompt, type the answer, see the exit.
        // Nothing outlived a call, so the event loop never hears of it.
        let (reg, mut rx) = registry();
        let launch = reg
            .launch_tty("printf 'Name? '; read n; echo \"hi $n\"", None, None, false)
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        let end = io.wait(
            WaitKind::Launch,
            io.origin_mark(),
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert_eq!(
            io.look(
                &task.id,
                Status::Running {
                    waiting: Waiting::Input
                }
            ),
            format!("Running (session {}, waiting for input)\nName?", task.id)
        );
        assert!(!io.end_wait());

        let since = io.begin_wait();
        type_into(&reg, &task.id, "World\n");
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Exited));
        let code = io.exit().expect("finished");
        assert_eq!(
            io.look(&task.id, Status::Exited(code)),
            "Exit code: 0\nName? World\nhi World"
        );
        reg.leave(&task.id, &io);
        assert!(reg.session(&task.id).is_none(), "the task is gone");
        assert!(
            drain(&mut rx, Duration::from_millis(200)).is_empty(),
            "never announced, so never reported"
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_is_left_to_the_calls_that_joined_and_told_of_once() {
        // Two calls at once name a session, and it exits before either has
        // looked at it. The exit is theirs: the first one out leaves it to
        // the other, and nobody is told of it before then.
        for looked in [false, true] {
            let (reg, mut rx) = registry();
            let launch = reg
                .launch_tty("read -r line", None, None, true)
                .expect("launches");
            let id = launch.task.id;
            let join = || reg.join(&id, None).expect("runs");
            let (one, other) = (join(), join());
            assert_eq!(one.command, "read -r line");
            type_into(&reg, &id, "x\n");
            assert!(
                crate::subprocess::within(Duration::from_secs(10), || one.io.exit().is_some()),
                "it never exited"
            );
            if looked {
                one.tell_exit();
            }
            let told = |events: Vec<BgEvent>| {
                let exits = events.into_iter().filter_map(|event| match event {
                    BgEvent::Exited { observed, .. } => Some(observed),
                    _ => None,
                });
                exits.collect::<Vec<bool>>()
            };
            drop(one);
            assert!(told(drain(&mut rx, Duration::from_millis(100))).is_empty());
            assert!(reg.session(&id).is_some(), "a call is still on it");
            drop(other);
            assert_eq!(told(drain(&mut rx, Duration::from_millis(100))), [looked]);
            assert!(reg.join(&id, None).is_none(), "and then it is gone");
            assert_eq!(
                reg.claim_exit(&id, None).is_some(),
                !looked,
                "an exit no report covered is there to claim"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_session_is_stopped_through_the_handle_it_has() {
        // A handle opened for the stop took one descriptor more. With none
        // left there was no terminal to find the session's jobs by, where
        // `pkill` cannot name a session (macOS).
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty("sleep 30", None, None, true)
            .expect("launches");
        let shared = {
            let inner = reg.inner.lock().expect("registry lock");
            let task = &inner.tasks[&launch.task.id];
            let StopTarget::Session { terminal, .. } = task.stop_target() else {
                panic!("it has a terminal");
            };
            Arc::ptr_eq(&terminal, task.terminal.as_ref().expect("a terminal"))
        };
        reg.kill_all();
        assert!(shared);
    }

    #[cfg(unix)]
    #[test]
    fn a_background_session_that_stops_to_ask_is_reported_once() {
        // A session nobody waits on that stops at a question says so
        // (docs/tools/bash-tools.md); one printing a log line does not.
        let (reg, mut rx) = registry();
        let asking = reg
            .launch_tty(
                "printf 'Port 3000 is in use. Use another? (Y/n) '; read answer; sleep 30",
                None,
                None,
                true,
            )
            .expect("launches")
            .task;
        let logging = reg
            .launch_tty("echo 'listening on :3000'; sleep 30", None, None, true)
            .expect("launches")
            .task;
        let events = drain(&mut rx, WAITING_NOTICE_QUIET + Duration::from_secs(2));
        let waiting: Vec<&str> = events
            .iter()
            .filter_map(|event| match event {
                BgEvent::Waiting { id } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(waiting, [asking.id.as_str()], "{events:?}");
        reg.kill(&asking.id);
        reg.kill(&logging.id);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_background_session_that_reads_without_a_question_is_reported_too() {
        // A bare `read` prints nothing, and a label on a line of its own could
        // be any line of log: only the read says that they wait, and nobody
        // was looking for one (docs/tools/bash-tools.md).
        let (reg, mut rx) = registry();
        let launch = |command| {
            reg.launch_tty(command, None, None, true)
                .expect("launches")
                .task
                .id
        };
        let mut asking = [
            launch("read answer; sleep 30"),
            launch("echo 'Project settings'; read answer; sleep 30"),
        ];
        let working = launch("echo 'Project settings'; sleep 30");
        let events = drain(&mut rx, WAITING_NOTICE_QUIET + Duration::from_secs(2));
        let mut waiting: Vec<&str> = events
            .iter()
            .filter_map(|event| match event {
                BgEvent::Waiting { id } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        waiting.sort_unstable();
        asking.sort_unstable();
        assert_eq!(waiting, asking, "each once, and not {working}: {events:?}");
        reg.kill_all();
    }

    /// A stand-in for `gh run watch`: the alternate screen, redrawn after
    /// each long wait, and the terminal left reading whole lines — no key
    /// read. Its wait, a timed read of a pipe, blocks in `pselect6`, where
    /// the kernel probe cannot tell it from a wait on the terminal.
    #[cfg(unix)]
    const DISPLAY_LOOP: &str = "printf '\\033[?1049h'; while :; do \
        printf '\\033[H\\033[JRefreshing run status every 30 seconds. Press Ctrl+C to quit.\\n\\n\
        * v0.7.0 Release\\n'; read -t 30 -u 3 _ 3< <(sleep 60); done";

    /// The same screen over a menu: a program waiting on the terminal itself
    /// for a key, the terminal held key by key.
    #[cfg(unix)]
    const MENU_LOOP: &str = "stty -icanon -echo; printf '\\033[?1049h'; while :; do \
        printf '\\033[H\\033[JRefreshing run status every 30 seconds. Press Ctrl+C to quit.\\n\\n\
        * v0.7.0 Release\\n'; read -s -n 1 -t 30 _; done";

    #[cfg(unix)]
    #[test]
    fn a_background_display_that_reads_whole_lines_is_never_told_of() {
        // Nothing reads a key on a display left in line mode: the model is
        // told of no question — while the same screen over a program that
        // reads key by key is still one to tell of (docs/tools/bash-tools.md). A
        // display that holds the terminal key by key but waits on a pipe
        // asks nothing either: its wait, read off its memory, is on no
        // terminal (`pty::probe`). Only Linux lets the probe read that;
        // elsewhere the screen decides alone, and a screen held key by key
        // is one that asks (docs/tools/interactive-shell.md *Limits*).
        let (reg, mut rx) = registry();
        let display = reg
            .launch_tty(DISPLAY_LOOP, None, None, true)
            .expect("launches")
            .task;
        #[cfg(target_os = "linux")]
        let raw_display = reg
            .launch_tty(
                &format!("stty -icanon -echo; {DISPLAY_LOOP}"),
                None,
                None,
                true,
            )
            .expect("launches")
            .task;
        let menu = reg
            .launch_tty(MENU_LOOP, None, None, true)
            .expect("launches")
            .task;
        let events = drain(&mut rx, WAITING_NOTICE_QUIET + Duration::from_secs(2));
        let waiting: Vec<&str> = events
            .iter()
            .filter_map(|event| match event {
                BgEvent::Waiting { id } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(waiting, [menu.id.as_str()], "{events:?}");
        assert_ne!(display.id, menu.id);
        #[cfg(target_os = "linux")]
        assert_ne!(raw_display.id, menu.id);
        reg.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn announcing_a_session_that_outlived_its_call_lists_it_with_its_screen() {
        let (reg, mut rx) = registry();
        let launch = reg
            .launch_tty(
                "printf 'ready> '; sleep 30",
                Some("wait".into()),
                None,
                false,
            )
            .expect("launches");
        let launched = std::time::Instant::now();
        let (task, io) = (launch.task, launch.io);
        let _ = io.wait(
            WaitKind::Launch,
            io.origin_mark(),
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        let _ = io.end_wait();
        assert!(drain(&mut rx, Duration::from_millis(100)).is_empty());
        reg.announce(&task.id);
        // Past the monitor's next idle look (MONITOR_POLL_MAX at most): it saw
        // the prompt arrive before the announcement and could not send it
        // then, and the announcement has sent it since.
        let events = drain(&mut rx, MONITOR_POLL_MAX + Duration::from_millis(300));
        assert!(
            matches!(&events[0], BgEvent::Started { id, from_model: true, .. } if *id == task.id),
            "{events:?}"
        );
        assert!(
            matches!(&events[0], BgEvent::Started { started, .. } if *started <= launched),
            "it has run since its launch, not since it was announced: {events:?}"
        );
        let screens: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                BgEvent::Screen { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            screens,
            ["ready>"],
            "the screen as it stands, once: {events:?}"
        );
        reg.announce(&task.id);
        assert!(
            drain(&mut rx, Duration::from_millis(100)).is_empty(),
            "announced once"
        );
        reg.kill(&task.id);
        let events = drain(&mut rx, Duration::from_secs(2));
        assert!(
            events.iter().any(|e| matches!(
                e,
                BgEvent::Exited {
                    killed: true,
                    observed: false,
                    ..
                }
            )),
            "{events:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_a_waiting_call_reports_is_announced_as_observed() {
        let (reg, mut rx) = registry();
        let launch = reg
            .launch_tty("read line; echo got-$line", None, None, true)
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        let call = reg.join(&task.id, None).expect("runs");
        let since = io.mark();
        type_into(&reg, &task.id, "x\n");
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Exited));
        call.tell_exit();
        drop(call);
        let events = drain(&mut rx, Duration::from_millis(300));
        assert!(
            events.iter().any(|e| matches!(
                e,
                BgEvent::Exited {
                    observed: true,
                    code: Some(0),
                    ..
                }
            )),
            "{events:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_session_nobody_waits_on_reports_its_exit_unobserved() {
        let (reg, mut rx) = registry();
        reg.launch_tty("sleep 0.2; echo done", None, None, true)
            .expect("launches");
        let events = drain(&mut rx, Duration::from_secs(2));
        assert!(
            events.iter().any(|e| matches!(
                e,
                BgEvent::Exited {
                    observed: false,
                    code: Some(0),
                    ..
                }
            )),
            "{events:?}"
        );
    }

    /// Launch `command` as an announced pipe task and wait for the exit no
    /// call reported — what a background shell finishing on its own sends.
    #[cfg(unix)]
    fn exited_unread(command: &str) -> (BackgroundRegistry, String) {
        exited_unread_from(command, None)
    }

    /// [`exited_unread`] for a shell `agent` launched (`None`: the lead).
    #[cfg(unix)]
    fn exited_unread_from(command: &str, agent: Option<&str>) -> (BackgroundRegistry, String) {
        let (reg, mut rx) = registry();
        let origin = agent.map(|agent| BgOrigin {
            agent_id: agent.to_string(),
            agent_type: "general-purpose".to_string(),
        });
        let task = reg
            .launch_from(command, None, true, origin)
            .expect("launches");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            match rx.try_recv() {
                Ok(BgEvent::Exited {
                    id,
                    observed: false,
                    ..
                }) if id == task.id => return (reg, id),
                Ok(_) => {}
                Err(_) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the task never exited"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_companion_call_claims_an_exit_before_its_note_is_posted() {
        // The race behind a `bashsend` into a session that had just ended:
        // it exited while the model was writing the call, so no note had
        // reached the model. The call reports the exit itself — what the
        // command printed since the model's last look, under its exit code —
        // and the note that would have said the same is not owed (one notice
        // per exit, docs/tools/bash-tools.md).
        let (reg, id) = exited_unread("echo removed");
        let exit = reg.claim_exit(&id, None).expect("an exit no call reported");
        assert_eq!(exit.code, Some(0));
        assert_eq!(exit.stopper, None);
        let report = exit
            .io
            .look(&id, crate::pty::report::Status::Exited(exit.code));
        assert!(report.starts_with("Exit code: 0"), "{report}");
        assert!(report.contains("removed"), "{report}");
        assert_eq!(
            reg.post_exit_notice(&id, "[background] note".into(), true),
            None,
            "the model has it from the call: no note is owed"
        );
        assert!(reg.take_pending_notices().is_empty());
        assert!(reg.claim_exit(&id, None).is_none(), "reported once");
    }

    #[cfg(unix)]
    #[test]
    fn a_claim_takes_a_posted_exit_note_back_unread() {
        let (reg, id) = exited_unread("echo removed");
        let seq = reg
            .post_exit_notice(&id, "[background] note".into(), true)
            .expect("owed: nothing reported the exit");
        assert!(reg.claim_exit(&id, None).is_some());
        assert!(reg.take_pending_notices().is_empty(), "off the board");
        assert!(reg.take_retracted(seq), "and its held cell is not owed");
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_whose_note_a_model_read_is_not_claimed() {
        let (reg, id) = exited_unread("echo removed");
        let seq = reg
            .post_exit_notice(&id, "[background] note".into(), true)
            .expect("owed");
        let read: Vec<u64> = reg
            .take_pending_notices()
            .into_iter()
            .map(|note| note.seq)
            .collect();
        assert_eq!(read, [seq]);
        assert!(
            reg.claim_exit(&id, None).is_none(),
            "the model already read what a report would say"
        );
    }

    #[cfg(unix)]
    #[test]
    fn only_the_lead_claims_an_exit_whose_note_is_on_its_board() {
        // The board is the lead's: a subagent's call naming the lead's
        // session — it learned the id somehow — must not take the note back,
        // or the lead never hears how its own command ended.
        let (reg, id) = exited_unread("echo removed");
        assert!(
            reg.claim_exit(&id, Some("a1")).is_none(),
            "a subagent cannot claim the lead's unposted exit"
        );
        let seq = reg
            .post_exit_notice(&id, "[background] note".into(), true)
            .expect("still owed to the lead");
        assert!(
            reg.claim_exit(&id, Some("a1")).is_none(),
            "nor its posted note"
        );
        assert!(reg.claim_exit(&id, None).is_some(), "the lead can");
        assert!(reg.take_retracted(seq));
    }

    #[cfg(unix)]
    #[test]
    fn a_subagents_unposted_exit_is_its_own_to_claim() {
        // Its note is bound for that agent's own queue: the lead taking the
        // exit first would leave the agent never hearing of it.
        let (reg, id) = exited_unread_from("echo removed", Some("a1"));
        assert!(reg.claim_exit(&id, None).is_none(), "not the lead's");
        assert!(reg.claim_exit(&id, Some("a2")).is_none(), "nor another's");
        assert!(reg.claim_exit(&id, Some("a1")).is_some(), "its launcher's");
    }

    #[test]
    fn a_look_takes_back_the_waiting_notes_of_its_own_session() {
        // A call that looked at a session showed the model whatever it was
        // asking: a `… is waiting for input` note still on the board would
        // only reach it after the answer (docs/tools/bash-tools.md).
        let (reg, _rx) = registry();
        let mine = reg
            .post_waiting_notice("b1", "[background] b1 waits".into(), true)
            .expect("posted");
        let other = reg
            .post_waiting_notice("b2", "[background] b2 waits".into(), true)
            .expect("posted");
        reg.retract_shell_notices("b1", None);
        let left: Vec<u64> = reg
            .take_pending_notices()
            .into_iter()
            .map(|note| note.seq)
            .collect();
        assert_eq!(left, [other], "only its own session's notes");
        assert!(reg.take_retracted(mine));
        assert!(!reg.take_retracted(other));
    }

    #[test]
    fn a_subagents_look_leaves_the_leads_waiting_note() {
        // The note on the board is the lead's: a subagent that looked at the
        // lead's session saw the prompt, but the lead has not.
        let (reg, _rx) = registry();
        let seq = reg
            .post_waiting_notice("b1", "[background] b1 waits".into(), true)
            .expect("posted");
        reg.retract_shell_notices("b1", Some("a1"));
        assert!(!reg.take_retracted(seq), "still the lead's to read");
        assert_eq!(reg.take_pending_notices().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_nobody_will_report_is_forgotten() {
        // `/clear` swept the shell before its exit arrived: the loop owes no
        // note, so the registry must not hold the session's output for a
        // claim that can never come.
        let (reg, id) = exited_unread("echo swept");
        reg.forget_exit(&id);
        assert!(reg.claim_exit(&id, None).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_task_takes_no_typing_but_does_take_ctrl_c() {
        let (reg, mut rx) = registry();
        let task = reg.launch("sleep 30", None, true).expect("launches");
        let err = reg
            .send_input(&task.id, encode(&parse_input("y\n"), Default::default()))
            .unwrap_err();
        assert!(err.contains("runs on a pipe"), "{err}");
        assert!(
            err.contains("bashkill"),
            "what the model can do instead: {err}"
        );
        // Give the child its `setsid` first: until it leads its own group, a
        // group signal has no group to reach (the model's `<C-c>` comes long
        // after a launch; a test's comes at once).
        std::thread::sleep(Duration::from_millis(300));
        let start = std::time::Instant::now();
        reg.interrupt(&task.id);
        let events = drain(&mut rx, Duration::from_secs(2));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, BgEvent::Exited { killed: false, .. })),
            "SIGINT ends it without counting as a user stop: {events:?}"
        );
        assert!(start.elapsed() < Duration::from_secs(5));
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_session_answers_the_terminal_queries_its_program_sends() {
        // A raw-mode program asks where the cursor is and waits for the
        // answer — which only a terminal (here, the session's screen) gives.
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty(
                "python3 -c 'import os,sys,tty,termios\n\
                 fd=sys.stdin.fileno(); old=termios.tcgetattr(fd); tty.setraw(fd)\n\
                 os.write(1,b\"ab\\x1b[6n\"); r=b\"\"\n\
                 while not r.endswith(b\"R\"): r+=os.read(fd,1)\n\
                 termios.tcsetattr(fd,termios.TCSADRAIN,old); print(\"\\nreply\", r[2:].decode())'",
                None,
                None,
                false,
            )
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        let end = io.wait(
            WaitKind::Launch,
            io.origin_mark(),
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Exited));
        let look = io.look(&task.id, Status::Exited(io.exit().flatten()));
        assert!(look.contains("reply 1;3R"), "{look}");
        reg.leave(&task.id, &io);
    }

    #[cfg(unix)]
    #[test]
    fn a_tty_sessions_interim_file_holds_readable_text() {
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty(
                "printf '\\033[31mred\\033[0m 10%%\\r100%%\\r\\ndone\\r\\n'",
                None,
                None,
                false,
            )
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        let _ = io.wait(
            WaitKind::Launch,
            io.origin_mark(),
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        reg.leave(&task.id, &io);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let text = std::fs::read_to_string(&task.output_path).unwrap_or_default();
            if text.contains("done") {
                // `red 10%` overwritten from column 1 by `100%` reads `100%10%` —
                // the colour codes gone, the carriage return applied.
                assert_eq!(text, "100%10%\ndone\n");
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the file fills: {text:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_file(&task.output_path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn the_tty_session_cap_refuses_one_more_and_names_the_running_ones() {
        let (reg, _rx) = registry();
        for _ in 0..MAX_TTY_SESSIONS {
            reg.launch_tty("sleep 30", None, None, true)
                .expect("launches");
        }
        let Err(TtyLaunchError::Refused(err)) = reg.launch_tty("sleep 30", None, None, true) else {
            panic!("one too many is refused");
        };
        assert!(err.contains("already running"), "{err}");
        assert!(
            err.contains("(sleep 30)"),
            "the running ones are listed: {err}"
        );
        assert!(
            err.contains("bashkill"),
            "the tool that frees one, so the model can act on it: {err}"
        );
        assert!(
            reg.launch("sleep 0", None, true).is_ok(),
            "a background pipe task is not a session and is not capped"
        );
        reg.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_command_still_inside_its_call_is_not_counted_against_the_cap() {
        // Every command runs in a terminal (docs/tools/bash-tools.md): a batch of
        // subagents' ordinary commands, each still inside its own call, must
        // never be refused for the sessions they are not.
        let (reg, _rx) = registry();
        let mut launches = Vec::new();
        for _ in 0..MAX_TTY_SESSIONS {
            launches.push(
                reg.launch_tty("sleep 30", None, None, false)
                    .expect("launches"),
            );
        }
        assert!(
            reg.launch_tty("sleep 30", None, None, true).is_ok(),
            "none of them has outlived its call"
        );
        reg.kill_all();
        drop(launches);
    }

    #[cfg(unix)]
    #[test]
    fn a_tty_sessions_line_mode_is_read_off_its_terminal() {
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty("printf 'x? '; read x", None, None, true)
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        let _ = io.wait(
            WaitKind::Launch,
            io.origin_mark(),
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(
            reg.line_mode(&task.id),
            Some(crate::pty::spawn::LineMode {
                canonical: true,
                echo: true,
                processed_output: true,
            })
        );
        let pipe = reg.launch("sleep 30", None, true).expect("launches");
        assert_eq!(reg.line_mode(&pipe.id), None, "a pipe has no terminal");
        assert_eq!(reg.line_mode("bnope"), None);
        reg.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn each_key_goes_once_a_slow_program_has_read_the_last() {
        // Seen with a program taking 50 ms over each key: keys a fixed 20 ms
        // apart ran two and three into one read, which it took for no key.
        // Each read here comes 100 ms after the last and must hold one key.
        use crate::pty::keys::{InputChunk, Pace};
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty(
                "stty -icanon -echo; echo ready; for i in 1 2 3 4 5; do \
                 n=$(dd bs=64 count=1 2>/dev/null | wc -c); printf '%s ' $n; sleep 0.1; \
                 done; echo done",
                None,
                None,
                false,
            )
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        let _ = io.wait(
            WaitKind::Launch,
            io.origin_mark(),
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        let since = io.begin_wait();
        let chunks = ["a", "b", "c", "d", "e"]
            .iter()
            .enumerate()
            .map(|(i, key)| InputChunk {
                bytes: key.as_bytes().to_vec(),
                then: if i == 4 { Pace::Last } else { Pace::Read },
            })
            .collect();
        reg.send_input(&task.id, chunks).expect("types");
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Exited));
        let report = io.look(&task.id, Status::Exited(io.exit().flatten()));
        assert!(report.contains("1 1 1 1 1 done"), "{report}");
        reg.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn typing_ends_with_a_program_that_never_read_it() {
        // More than the terminal takes ahead (some 20 KB on Linux), typed at
        // a program that exited without reading it, waited for good. The
        // writer held the program's side of the terminal open besides, to ask
        // what had been read, so the thread reading it never saw it close.
        use crate::pty::keys::{InputChunk, Pace};
        use std::io::Read;
        let session =
            crate::pty::spawn::spawn(crate::subprocess::test_detach_helper(), "sleep 0.5")
                .expect("spawns");
        let (mut child, mut terminal) = (session.child, session.master);
        let mut output = terminal.try_clone().expect("a second handle");
        let (ended, threads) = mpsc::channel();
        let reader = ended.clone();
        std::thread::spawn(move || {
            let mut buf = [0; 4096];
            while matches!(output.read(&mut buf), Ok(read) if read > 0) {}
            let _ = reader.send("reader");
        });
        std::thread::spawn(move || {
            let chunk = InputChunk {
                bytes: "a line nobody reads\r".repeat(20_000).into_bytes(),
                then: Pace::Last,
            };
            type_keys(&mut terminal, &Over::default(), &[chunk]);
            let _ = ended.send("writer");
        });
        for _ in 0..2 {
            threads.recv_timeout(LONG).expect("both threads end");
        }
        let _ = child.wait();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_sessions_reader_is_its_terminals_foreground_program() {
        use crate::pty::keys::Reader;
        let (reg, _rx) = registry();
        let shell = reg
            .launch_tty("exec bash --norc --noprofile -i", None, None, false)
            .expect("launches");
        let program = reg
            .launch_tty("echo ready; cat", None, None, false)
            .expect("launches");
        for launch in [&shell, &program] {
            let _ = launch.io.wait(
                WaitKind::Launch,
                launch.io.origin_mark(),
                LONG,
                &never,
                &never,
                &mut |_, _| {},
            );
        }
        assert_eq!(reg.reader(&shell.task.id), Reader::Shell);
        assert_eq!(reg.reader(&program.task.id), Reader::Program);
        assert_eq!(reg.reader("bnope"), Reader::Unknown);
        reg.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_relay_holding_the_terminal_raw_makes_no_pause_a_prompt() {
        // sudo (ssh, `docker run -it`) holds the terminal raw — output
        // processing off too — for as long as its command runs: a pause
        // between two of the command's lines is still just a pause.
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty(
                "stty raw -echo; printf 'working\\r\\n'; sleep 0.8; \
                 printf 'still working\\r\\n'; sleep 0.8; printf 'done\\r\\n'",
                None,
                None,
                false,
            )
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        let end = io.wait(
            WaitKind::Launch,
            io.origin_mark(),
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Exited));
        reg.leave(&task.id, &io);
        reg.kill_all();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_picker_reading_its_terminal_waits_however_its_line_animated() {
        // A picker that animated its line before asking has the screen of a
        // progress bar — but the kernel sees it blocked reading the
        // terminal (`pty::probe`), and that is the word that counts; typed
        // into, it redraws and waits again. Linux only: elsewhere there is no
        // probe, and the screen of a progress bar is all there is to go on
        // (docs/tools/interactive-shell.md *Limits*).
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty(
                "stty -icanon -echo; printf 'Pick: Apple'; sleep 0.2; \
                 printf '\\rPick: Banana'; sleep 0.2; printf '\\rPick: Cherry'; \
                 dd bs=1 count=1 >/dev/null 2>&1; printf '\\rPick: Durian'; \
                 dd bs=1 count=1 >/dev/null 2>&1; sleep 30",
                None,
                None,
                false,
            )
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        let deadline = std::time::Instant::now() + LONG;
        while !io.screen_text().unwrap_or_default().contains("Cherry") {
            assert!(std::time::Instant::now() < deadline, "the picker drew");
            std::thread::sleep(Duration::from_millis(20));
        }
        let since = io.begin_wait();
        std::thread::sleep(crate::pty::settle::PROMPT_QUIET + Duration::from_millis(300));
        assert!(
            io.waiting(WaitKind::Input, io.origin_mark()),
            "a program reading its terminal is waiting, its line animated or not"
        );
        type_into(&reg, &task.id, "x");
        let started = std::time::Instant::now();
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(
            started.elapsed() < crate::pty::settle::LINE_QUIET,
            "{:?}",
            started.elapsed()
        );
        let _ = io.end_wait();
        let _ = io.end_wait();
        reg.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_menu_in_raw_mode_settles_as_waiting_for_input() {
        // An arrow-key menu leaves the cursor at the start of a fresh line
        // — no prompt by the cursor rule — but it reads key by key, which
        // the monitor reads off the terminal (`pty::spawn::line_mode`), and
        // the kernel sees it blocked in that read (`pty::probe`).
        let (reg, _rx) = registry();
        let launch = reg
            .launch_tty(
                "stty -icanon -echo; printf 'pick one\\r\\n> a\\r\\n  b\\r\\n'; \
                 dd bs=1 count=1 >/dev/null 2>&1; sleep 30",
                None,
                None,
                false,
            )
            .expect("launches");
        let (task, io) = (launch.task, launch.io);
        let started = std::time::Instant::now();
        let end = io.wait(
            WaitKind::Launch,
            io.origin_mark(),
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(
            started.elapsed() < crate::pty::settle::LINE_QUIET,
            "a prompt, not the line-quiet fallback: {:?}",
            started.elapsed()
        );
        reg.leave(&task.id, &io);
        reg.kill_all();
    }
}
